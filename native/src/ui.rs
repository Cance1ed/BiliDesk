use crate::{backend::Request, Event, Proxy, Target};
use anyhow::Result;
use include_dir::{include_dir, Dir};
use serde_json::{json, Value as V};
use std::borrow::Cow;
use tao::{
    dpi::LogicalSize,
    window::{Window, WindowBuilder},
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use wry::{http::Response, NewWindowResponse, WebView, WebViewBuilder};
static DIST: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../dist");
fn icon() -> Result<(Vec<u8>, u32, u32)> {
    let mut reader = png::Decoder::new(&include_bytes!("../../public/icon.png")[..]).read_info()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    Ok((buf, info.width, info.height))
}
pub fn tray(proxy: Proxy) -> Result<TrayIcon> {
    let menu = Menu::new();
    for (id, name) in [
        ("show", "打开 BiliDesk"),
        ("pause", "暂停 / 继续"),
        ("next", "下一视频"),
        ("stop", "停止壁纸"),
        ("quit", "退出 BiliDesk"),
    ] {
        menu.append(&MenuItem::with_id(id, name, true, None))?;
    }
    let p = proxy.clone();
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        let _ = p.send_event(Event::Action(e.id.0));
    }));
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if matches!(e, TrayIconEvent::DoubleClick { .. }) {
            let _ = proxy.send_event(Event::Action("show".into()));
        }
    }));
    let (data, w, h) = icon()?;
    Ok(TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("BiliDesk")
        .with_icon(tray_icon::Icon::from_rgba(data, w, h)?)
        .build()?)
}
pub fn web(
    win: &Window,
    proxy: Proxy,
    epoch: u64,
    wall: bool,
    base: &str,
    init: &str,
) -> Result<WebView> {
    let url = if wall {
        "bdesk://localhost/index.html?wallpaper=1"
    } else {
        "bdesk://localhost/index.html"
    };
    let base = base.to_owned();
    let mut context =
        wry::WebContext::new(dirs::cache_dir().map(|d| d.join("BiliDesk Native/WebView")));
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_custom_protocol("bdesk".into(), move |_, req| {
            let path = req.uri().path().trim_start_matches('/');
            let Some(file) = DIST.get_file(path) else {
                return Response::builder()
                    .status(404)
                    .body(Cow::Borrowed(&[][..]))
                    .unwrap();
            };
            let mime = match path.rsplit('.').next().unwrap_or_default() {
                "html" => "text/html; charset=utf-8",
                "js" => "text/javascript",
                "css" => "text/css",
                "png" => "image/png",
                "svg" => "image/svg+xml",
                _ => "application/octet-stream",
            };
            let bytes = if path == "index.html" {
                Cow::Owned(
                    file.contents_utf8()
                        .unwrap()
                        .replace("bilimedia:", &base)
                        .into_bytes(),
                )
            } else {
                Cow::Borrowed(file.contents())
            };
            Response::builder()
                .header("Content-Type", mime)
                .header("X-Content-Type-Options", "nosniff")
                .body(bytes)
                .unwrap()
        })
        .with_initialization_script(init)
        .with_autoplay(true)
        .with_navigation_handler(|s| {
            [
                "bdesk://localhost/index.html",
                "http://bdesk.localhost/index.html",
                "https://bdesk.localhost/index.html",
            ]
            .iter()
            .any(|u| s.split('?').next() == Some(*u))
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if req.body().len() > 500000 {
                return;
            }
            let Ok(m) = serde_json::from_str::<V>(req.body()) else {
                return;
            };
            if wall {
                if let Some(kind) = m["report"].as_str() {
                    let _ = proxy.send_event(Event::Report(epoch, kind.into()));
                }
                return;
            }
            if let (Some(seq), Some(op)) = (m["id"].as_u64(), m["op"].as_str()) {
                let _ = proxy.send_event(Event::Request(Request {
                    seq,
                    window: epoch,
                    op: op.into(),
                    args: m["args"].clone(),
                }));
            }
        })
        .with_url(url);
    #[cfg(target_os = "macos")]
    let builder = if wall {
        builder.with_background_throttling(wry::BackgroundThrottlingPolicy::Disabled)
    } else {
        builder
    };
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder.with_additional_browser_args("--autoplay-policy=no-user-gesture-required --disable-extensions --disable-background-networking --js-flags=--optimize-for-size --disk-cache-size=33554432 --media-cache-size=8388608")
    };
    let view = builder.build(win)?;
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        };
        use windows_core::Interface;
        use wry::WebViewExtWindows;
        // Older WebView2 installations can still run without the memory hint.
        if let Ok(core) = view.webview().cast::<ICoreWebView2_19>() {
            unsafe {
                let _ = core.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            }
        }
    }
    Ok(view)
}
pub struct Panel {
    view: WebView,
    pub win: Window,
    pub epoch: u64,
    #[cfg(windows)]
    minimized: bool,
    #[cfg(windows)]
    pending_state: std::cell::RefCell<Option<V>>,
}
impl Panel {
    pub fn new(target: &Target, p: Proxy, epoch: u64, base: &str, bench: bool) -> Result<Self> {
        let (rgba, w, h) = icon()?;
        let win = WindowBuilder::new()
            .with_title("BiliDesk")
            .with_inner_size(LogicalSize::new(1380, 940))
            .with_min_inner_size(LogicalSize::new(940, 700))
            .with_visible(false)
            .with_window_icon(Some(tao::window::Icon::from_rgba(rgba, w, h)?))
            .build(target)?;
        let view = web(&win, p, epoch, false, base, include_str!("bridge.js"))?;
        if !bench {
            win.set_visible(true)
        }
        Ok(Self {
            view,
            win,
            epoch,
            #[cfg(windows)]
            minimized: false,
            #[cfg(windows)]
            pending_state: Default::default(),
        })
    }
    #[cfg(windows)]
    pub fn update_visibility(&mut self) {
        use webview2_com::{
            Microsoft::Web::WebView2::Win32::ICoreWebView2_3, TrySuspendCompletedHandler,
        };
        use windows_core::Interface;
        use wry::WebViewExtWindows;
        let minimized = self.win.is_minimized();
        if self.minimized == minimized {
            return;
        }
        self.minimized = minimized;
        // WebView2 can drop renderer resources while hidden without losing forms.
        // Keep the Native window alive so taskbar restore still works.
        unsafe {
            let controller = self.view.controller();
            if minimized {
                let _ = controller.SetIsVisible(false);
                if let Ok(core) = self.view.webview().cast::<ICoreWebView2_3>() {
                    let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                    let _ = core.TrySuspend(&handler);
                }
            } else {
                if let Ok(core) = self.view.webview().cast::<ICoreWebView2_3>() {
                    let _ = core.Resume();
                }
                let _ = controller.SetIsVisible(true);
                if let Some(state) = self.pending_state.take() {
                    self.state(state)
                }
            }
        }
    }
    pub fn reply(&self, seq: u64, result: Result<V, String>) {
        let (value, error) = match result {
            Ok(v) => (v, V::Null),
            Err(e) => (V::Null, json!(e)),
        };
        let _ = self
            .view
            .evaluate_script(&format!("window.__bdReply?.({seq},{value},{error})"));
    }
    pub fn state(&self, state: V) {
        #[cfg(windows)]
        if self.minimized {
            // Coalesce independent patches instead of waking the renderer for each track.
            if let V::Object(fields) = state {
                let mut pending = self.pending_state.borrow_mut();
                let value = pending.get_or_insert_with(|| json!({}));
                if let Some(map) = value.as_object_mut() {
                    map.extend(fields)
                }
            }
            return;
        }
        let _ = self
            .view
            .evaluate_script(&format!("window.__bdState?.({state})"));
    }
    pub fn check(&self) {
        let _ = self.view.evaluate_script(include_str!("check-panel.js"));
    }
}
