//! AppKit window operations are only called from the Tao main loop.
use crate::{library::Settings, ui, Proxy, Target};
use anyhow::{Context, Result};
use objc2::{
    msg_send,
    runtime::{AnyObject, Bool},
};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use serde_json::{json, Value as V};
use std::{ffi::c_void, fs, path::Path};
use tao::{
    monitor::MonitorHandle,
    platform::macos::WindowExtMacOS,
    window::{Window, WindowBuilder},
};
const SERVICE: &str = "app.bilidesk.native";
pub fn auth(_dir: &Path, save: Option<&str>) -> Result<String> {
    match save {
        None => match get_generic_password(SERVICE, "bilibili") {
            Ok(v) => return Ok(String::from_utf8(v)?),
            Err(e) if e.code() == -25300 => {}
            Err(e) => return Err(e.into()),
        },
        Some("") => {
            if let Err(e) = delete_generic_password(SERVICE, "bilibili") {
                if e.code() != -25300 {
                    return Err(e.into());
                }
            }
        }
        Some(s) => set_generic_password(SERVICE, "bilibili", s.as_bytes())?,
    }
    Ok(String::new())
}
pub fn login(enabled: bool) -> Result<()> {
    let dir = dirs::home_dir()
        .context("找不到用户目录")?
        .join("Library/LaunchAgents");
    let path = dir.join("app.bilidesk.native.plist");
    if !enabled {
        if path.try_exists()? {
            fs::remove_file(path)?
        }
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let exe = std::env::current_exe()?
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    crate::library::atomic(&path,format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>app.bilidesk.native</string><key>ProgramArguments</key><array><string>{exe}</string><string>--hidden</string></array><key>RunAtLoad</key><true/></dict></plist>"#).as_bytes())
}
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowLevelForKey(key: i32) -> i32;
}
#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> *const c_void;
    fn IOPSGetProvidingPowerSourceType(info: *const c_void) -> *const c_void;
}
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(obj: *const c_void);
    fn CFStringGetCString(s: *const c_void, buf: *mut u8, len: isize, encoding: u32) -> u8;
}
fn battery() -> bool {
    unsafe {
        let info = IOPSCopyPowerSourcesInfo();
        if info.is_null() {
            return false;
        }
        let kind = IOPSGetProvidingPowerSourceType(info);
        let mut buf = [0u8; 64];
        let value = !kind.is_null()
            && CFStringGetCString(kind, buf.as_mut_ptr(), 64, 0x08000100) != 0
            && buf.starts_with(b"Battery Power\0");
        CFRelease(info);
        value
    }
}
pub fn conditions(s: &Settings, p: &Player) -> crate::pause::Conditions {
    crate::pause::Conditions {
        locked: false,
        battery: s.pause_on_battery && battery(),
        covered: s.pause_when_desktop_hidden
            && unsafe {
                let w = p.win.ns_window().cast::<AnyObject>();
                let active: Bool = msg_send![w, isOnActiveSpace];
                let state: usize = msg_send![w, occlusionState];
                !active.as_bool() || state & 2 == 0
            },
    }
}
pub struct Player {
    view: wry::WebView,
    win: Window,
}
impl Player {
    pub fn new(
        target: &Target,
        m: &MonitorHandle,
        proxy: Proxy,
        run: u64,
        stream: &V,
        s: &Settings,
        paused: bool,
        base: &str,
    ) -> Result<Self> {
        let win = WindowBuilder::new()
            .with_title("BiliDesk Wallpaper")
            .with_position(m.position())
            .with_inner_size(m.size())
            .with_decorations(false)
            .with_visible(false)
            .with_focusable(false)
            .with_focused(false)
            .with_resizable(false)
            .with_visible_on_all_workspaces(true)
            .build(target)?;
        win.set_ignore_cursor_events(true)?;
        let load =
            json!({"type":"load","generation":run,"paused":paused,"stream":stream,"settings":s});
        let init = format!(
            r#"(()=>{{let cb,load={load};window.wallpaper={{ready:async()=>load,report:report=>window.ipc.postMessage(JSON.stringify({{report}})),onCommand:f=>{{cb=f;return()=>cb=null}}}};window.__bdCmd=c=>{{if(c.type==='settings')load.settings=c.settings;else load.paused=c.type==='pause';cb?.(c)}}}})();"#
        );
        let view = ui::web(&win, proxy, run, true, base, &init)?;
        unsafe {
            let w = win.ns_window().cast::<AnyObject>();
            let level = CGWindowLevelForKey(2) as isize + 1;
            let _: () = msg_send![w,setLevel:level];
            let _: () = msg_send![w,setHasShadow:Bool::NO];
            let _: () = msg_send![w, orderFrontRegardless];
        }
        Ok(Self { view, win })
    }
    pub fn pause(&mut self, paused: bool) -> Result<()> {
        let c = json!({"type":if paused{"pause"}else{"resume"}});
        self.view
            .evaluate_script(&format!("window.__bdCmd?.({c})"))?;
        Ok(())
    }
    pub fn settings(&mut self, s: &Settings) -> Result<()> {
        let c = json!({"type":"settings","settings":s});
        self.view
            .evaluate_script(&format!("window.__bdCmd?.({c})"))?;
        Ok(())
    }
    pub fn alive(&mut self) -> bool {
        true
    }
}
