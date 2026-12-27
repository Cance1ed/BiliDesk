use crate::{
    enhance::Source,
    library::{atomic, Enhancement, Settings},
    Event, Proxy,
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value as V};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    mem::size_of,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    rc::Rc,
    sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender},
    thread,
    time::{Duration, Instant},
};
use tao::monitor::MonitorHandle;
use uuid::Uuid;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::DwmGetWindowAttribute, Gdi::*},
        Security::Cryptography::*,
        System::{JobObjects::*, Power::*, StationsAndDesktops::*},
        UI::WindowsAndMessaging::*,
    },
};
pub fn alert(message: &str) {
    let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(null_mut(), message.as_ptr(), w!("BiliDesk"), MB_ICONERROR);
    }
}
pub fn login(enable: bool) -> Result<()> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?
        .0;
    if enable {
        key.set_value(
            "BiliDeskNative",
            &format!("\"{}\" --hidden", std::env::current_exe()?.display()),
        )?
    } else if let Err(e) = key.delete_value("BiliDeskNative") {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into());
        }
    }
    Ok(())
}
fn protect(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_ptr() as _,
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if encrypt {
            CryptProtectData(&input, null(), null(), null(), null(), 1, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), 1, &mut out)
        };
        ensure!(ok != 0 && !out.pbData.is_null(), "系统凭据加密不可用");
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}
pub fn auth(dir: &Path, save: Option<&str>) -> Result<String> {
    let path = dir.join("account.enc");
    if let Some(s) = save {
        if s.is_empty() {
            if path.try_exists()? {
                fs::remove_file(path)?
            }
        } else {
            atomic(&path, &protect(s.as_bytes(), true)?)?
        }
        return Ok(String::new());
    }
    if !path.try_exists()? {
        return Ok(String::new());
    }
    Ok(String::from_utf8(protect(&fs::read(path)?, false)?)?)
}
struct DesktopLayer {
    shell_pid: u32,
    monitor: RECT,
    worker: HWND,
}

fn contains_monitor(layer: &RECT, monitor: &RECT) -> bool {
    layer.left <= monitor.left
        && layer.top <= monitor.top
        && layer.right >= monitor.right
        && layer.bottom >= monitor.bottom
}

impl DesktopLayer {
    unsafe fn belongs_to_shell(&self, h: HWND) -> bool {
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        pid != 0 && pid == self.shell_pid
    }

    unsafe fn find_after(&mut self, parent: HWND, mut after: HWND) -> bool {
        // Explorer also creates hidden WorkerW helpers. Never attach to the
        // first name match: it may be tiny or owned by a different process.
        loop {
            let h = FindWindowExW(parent, after, w!("WorkerW"), null());
            if h.is_null() || h == after {
                return false;
            }
            after = h;
            let mut bounds = RECT::default();
            if self.belongs_to_shell(h)
                && IsWindowVisible(h) != 0
                && !cloaked(h)
                && FindWindowExW(h, null_mut(), w!("SHELLDLL_DefView"), null()).is_null()
                && GetWindowRect(h, &mut bounds) != 0
                && contains_monitor(&bounds, &self.monitor)
            {
                self.worker = h;
                return true;
            }
        }
    }

    unsafe fn locate(prog: HWND, monitor: RECT) -> HWND {
        let mut layer = Self {
            shell_pid: 0,
            monitor,
            worker: null_mut(),
        };
        GetWindowThreadProcessId(prog, &mut layer.shell_pid);
        // Prefer the nested Windows 11 desktop over unrelated top-level windows.
        if !layer.find_after(prog, null_mut()) {
            EnumWindows(Some(find_worker), (&mut layer as *mut Self) as isize);
        }
        layer.worker
    }
}

unsafe extern "system" fn find_worker(h: HWND, arg: LPARAM) -> i32 {
    let layer = &mut *(arg as *mut DesktopLayer);
    let found = layer.belongs_to_shell(h)
        && !FindWindowExW(h, null_mut(), w!("SHELLDLL_DefView"), null()).is_null()
        && layer.find_after(null_mut(), h);
    i32::from(!found)
}
struct Host(HWND, Option<Rc<Host>>);
impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
impl Host {
    // Isolate GPU smoke tests from the user's active wallpaper and Explorer.
    fn test_parent(m: &MonitorHandle) -> Result<Self> {
        let size = m.size();
        let h = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("Static"),
                null(),
                WS_POPUP,
                -32000,
                -32000,
                size.width as i32,
                size.height as i32,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        ensure!(!h.is_null(), "无法创建离屏测试窗口");
        Ok(Self(h, None))
    }
    fn new(m: &MonitorHandle, previous: Option<&Self>, offscreen: bool) -> Result<Self> {
        let pos = m.position();
        let size = m.size();
        if offscreen {
            let parent = match previous.and_then(|old| old.1.clone()) {
                Some(parent) => parent,
                None => Rc::new(Self::test_parent(m)?),
            };
            return Self::child(m, parent.0, POINT::default(), previous, Some(parent));
        }
        unsafe {
            let prog = FindWindowW(w!("Progman"), null());
            ensure!(!prog.is_null(), "未检测到桌面");
            let bounds = RECT {
                left: pos.x,
                top: pos.y,
                right: pos.x + size.width as i32,
                bottom: pos.y + size.height as i32,
            };
            // Reuse the established Explorer layer during a handoff. Asking the
            // shell to recreate it here could briefly uncover the wallpaper.
            let mut worker = DesktopLayer::locate(prog, bounds);
            if worker.is_null() {
                for state in [0, 1] {
                    SendMessageTimeoutW(
                        prog,
                        0x052c,
                        13,
                        state,
                        SMTO_ABORTIFHUNG,
                        1000,
                        null_mut(),
                    );
                }
                worker = DesktopLayer::locate(prog, bounds);
            }
            ensure!(
                !worker.is_null(),
                "未找到覆盖目标显示器的可见 Windows 桌面层"
            );
            let mut point = POINT { x: pos.x, y: pos.y };
            MapWindowPoints(null_mut(), worker, &mut point, 1);
            Self::child(m, worker, point, previous, None)
        }
    }
    fn child(
        m: &MonitorHandle,
        worker: HWND,
        point: POINT,
        previous: Option<&Self>,
        parent: Option<Rc<Host>>,
    ) -> Result<Self> {
        let size = m.size();
        unsafe {
            let h = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                w!("Static"),
                w!("BiliDesk Wallpaper"),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                point.x,
                point.y,
                size.width as i32,
                size.height as i32,
                worker,
                null_mut(),
                null_mut(),
                null(),
            );
            ensure!(!h.is_null(), "无法挂载桌面窗口");
            let host = Self(h, parent);
            // Never show a blank incoming surface over the outgoing frame.
            // The incoming child must be visible to render and pass pause checks.
            let after = previous
                .filter(|old| GetParent(old.0) == worker)
                .map_or(HWND_TOP, |old| old.0);
            ensure!(
                SetWindowPos(
                    h,
                    after,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW
                ) != 0,
                "无法设置壁纸层顺序"
            );
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            ensure!(
                r.right == size.width as i32 && r.bottom == size.height as i32,
                "壁纸未覆盖显示器"
            );
            Ok(host)
        }
    }
}
unsafe fn cloaked(h: HWND) -> bool {
    let mut c = 0u32;
    DwmGetWindowAttribute(h, 14, (&mut c as *mut u32).cast(), 4) == 0 && c != 0
}
struct Coverage {
    remaining: HRGN,
    cut: HRGN,
    desktop: HWND,
}
unsafe extern "system" fn subtract(h: HWND, arg: LPARAM) -> i32 {
    let state = &*(arg as *const Coverage);
    // Show Desktop can move the shell in front of an application instead
    // of minimizing it. A window below the desktop cannot cover it.
    if h == state.desktop {
        return 0;
    }
    if IsWindowVisible(h) == 0 || IsIconic(h) != 0 || cloaked(h) {
        return 1;
    }
    let mut name = [0u16; 128];
    let n = GetClassNameW(h, name.as_mut_ptr(), 128);
    if [
        "Progman",
        "WorkerW",
        "SHELLDLL_DefView",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "XamlExplorerHostIslandWindow",
    ]
    .iter()
    .any(|class| name[..n as usize].iter().copied().eq(class.encode_utf16()))
    {
        return 1;
    }
    if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED != 0 {
        let (mut a, mut f) = (0u8, 0u32);
        if GetLayeredWindowAttributes(h, null_mut(), &mut a, &mut f) == 0
            || f != LWA_ALPHA
            || a != 255
        {
            return 1;
        }
    }
    let mut r = RECT::default();
    if DwmGetWindowAttribute(h, 9, (&mut r as *mut RECT).cast(), 16) != 0
        && GetWindowRect(h, &mut r) == 0
    {
        return 1;
    }
    let (region, cut) = (state.remaining, state.cut);
    if RectInRegion(region, &r) == 0 || SetRectRgn(cut, r.left, r.top, r.right, r.bottom) == 0 {
        return 1;
    }
    let left = CombineRgn(region, region, cut, RGN_DIFF);
    i32::from(left != NULLREGION)
}
unsafe fn desktop_exposed(desktop: HWND, r: RECT) -> bool {
    // Bounds can overestimate opaque content (shaped windows, overlays).
    // A shell hit inside the work area is positive evidence of exposure.
    for (x, y) in [(1, 1), (5, 5), (9, 9), (1, 9), (9, 1)] {
        let p = POINT {
            x: r.left + (r.right - r.left) * x / 10,
            y: r.top + (r.bottom - r.top) * y / 10,
        };
        let hit = WindowFromPoint(p);
        if !hit.is_null() && GetAncestor(hit, GA_ROOT) == desktop {
            return true;
        }
    }
    false
}
fn covered(h: HWND) -> bool {
    unsafe {
        if IsWindowVisible(h) == 0 || cloaked(h) {
            return true;
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            return false;
        }
        let r = info.rcWork;
        let region = CreateRectRgn(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1);
        if region.is_null() {
            return false;
        }
        let cut = CreateRectRgn(0, 0, 0, 0);
        if cut.is_null() {
            DeleteObject(region);
            return false;
        }
        let desktop = GetAncestor(h, GA_ROOT);
        let regions = Coverage {
            remaining: region,
            cut,
            desktop,
        };
        EnumWindows(Some(subtract), (&regions as *const Coverage) as isize);
        DeleteObject(cut);
        let mut rect = RECT::default();
        let empty = GetRgnBox(region, &mut rect) == NULLREGION;
        DeleteObject(region);
        empty && !desktop_exposed(desktop, r)
    }
}
pub fn desktop_locked() -> bool {
    unsafe {
        let desk = OpenInputDesktop(0, 0, DESKTOP_SWITCHDESKTOP);
        if !desk.is_null() {
            CloseDesktop(desk);
        }
        desk.is_null()
    }
}
pub fn conditions(s: &Settings, p: &Player) -> crate::pause::Conditions {
    unsafe {
        let mut b = SYSTEM_POWER_STATUS::default();
        crate::pause::Conditions {
            locked: desktop_locked(),
            battery: s.pause_on_battery && GetSystemPowerStatus(&mut b) != 0 && b.ACLineStatus == 0,
            covered: s.pause_when_desktop_hidden && covered(p.host.0),
        }
    }
}
struct Job(HANDLE);
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Job {
    fn new(child: &Child) -> Result<Self> {
        unsafe {
            let job = Self(CreateJobObjectW(null(), null()));
            ensure!(!job.0.is_null(), "无法创建播放任务");
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            ensure!(
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of_val(&info) as u32
                ) != 0
                    && AssignProcessToJobObject(job.0, child.as_raw_handle()) != 0,
                "无法管理播放器生命周期"
            );
            Ok(job)
        }
    }
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
// DASH usually carries all three values. Probe only incomplete manifests and
// local test clips, on the backend worker, before any filter changes the input.
pub fn complete_source(stream: &mut V) {
    let src = Source::read(&stream["source"]);
    if src.width > 0 && src.height > 0 && src.fps > 0. {
        return;
    }
    let Some(input) = stream["video"].as_str() else {
        return;
    };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(base) = exe.parent() else { return };
    let Ok(child) = Command::new(base.join("mpv/mpv.exe"))
        .creation_flags(0x08000000)
        .args([
            "--no-config",
            "--terminal=yes",
            "--no-input-terminal",
            "--no-audio",
            "--no-osc",
            "--no-ytdl",
            "--load-scripts=no",
            "--vo=null",
            "--frames=1",
            "--no-term-osd",
            "--network-timeout=4",
            "--term-playing-msg=BD:${width}:${height}:${container-fps}:${=duration}",
            "--",
            input,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let mut child = Process(child);
    let started = Instant::now();
    while matches!(child.0.try_wait(), Ok(None)) {
        if started.elapsed() > Duration::from_secs(6) {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    let mut output = String::new();
    if let Some(out) = child.0.stdout.take() {
        let _ = out.take(16384).read_to_string(&mut output);
    }
    if let Some(line) = output.lines().find_map(|line| line.strip_prefix("BD:")) {
        let mut values = line.split(':');
        for k in ["width", "height", "fps", "duration"] {
            let Some(value) = values.next() else { break };
            if let Ok(n) = value.parse::<u32>() {
                stream["source"][k] = json!(n)
            } else if let Ok(n) = value.parse::<f64>() {
                stream["source"][k] = json!(n)
            }
        }
    }
}

// Vulkan optical flow and D3D11 VSR require different graphics devices.
// Transfer timed NV12 frames via a bounded OS pipe, without writing video
// to disk or running a second decoder. Audio shares the same seek and clock.
fn flow_pipe(base: &Path, stream: &V, position: f64, volume: u8) -> Result<(Process, Job, Stdio)> {
    let mut ff = Command::new(base.join("mpv/ffmpeg.exe"));
    ff.creation_flags(0x08000000).current_dir(base).args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-init_hw_device",
        "vulkan=vk:NVIDIA,limit_queues=1",
        "-filter_threads",
        "1",
        "-threads:v",
        "2",
        "-filter_hw_device",
        "vk",
        "-hwaccel",
        "vulkan",
        "-hwaccel_device",
        "vk",
        "-hwaccel_output_format",
        "vulkan",
    ]);
    let input = |ff: &mut Command, url: &str| {
        if position > 0.0 {
            ff.args(["-ss", &format!("{position:.3}")]);
        }
        ff.args(["-i", url]);
    };
    input(&mut ff, stream["video"].as_str().context("视频地址无效")?);
    let audio = stream["audio"].as_str().filter(|_| volume > 0);
    if let Some(url) = audio {
        input(&mut ff, url);
    }
    ff.args(["-map", "0:v:0"]);
    if volume > 0 {
        ff.args([
            "-map",
            if audio.is_some() { "1:a:0?" } else { "0:a:0?" },
            "-c:a",
            "copy",
        ]);
    } else {
        ff.arg("-an");
    }
    ff.args([
        "-vf",
        "fruc_vulkan=fps=source_fps*2:perf=medium,hwdownload,format=nv12",
        "-c:v",
        "rawvideo",
        "-threads:v",
        "1",
        "-fps_mode",
        "passthrough",
        "-thread_queue_size",
        "2",
        "-f",
        "nut",
        "pipe:1",
    ]);
    // A default anonymous pipe is only a few KiB. Bound it to 512 KiB so
    // multi-MiB raw frames need fewer reader/writer handoffs without queuing frames.
    let (mut read, mut write) = (null_mut(), null_mut());
    if unsafe {
        windows_sys::Win32::System::Pipes::CreatePipe(&mut read, &mut write, null(), 512 * 1024)
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    // Both handles are newly owned. Command duplicates only the requested end.
    let (read, write) = unsafe {
        (
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        )
    };
    let process = Process(
        ff.stdin(Stdio::null())
            .stdout(Stdio::from(write))
            .stderr(Stdio::null())
            .spawn()?,
    );
    let job = Job::new(&process.0)?;
    Ok((process, job, Stdio::from(read)))
}
pub struct Player {
    process: Option<Process>,
    flow: Option<(Process, Job)>,
    job: Option<Job>,
    host: Host,
    commands: Option<SyncSender<V>>,
    presented: bool,
}
pub struct Start {
    pub bench: bool,
    pub position: f64,
}
impl Player {
    // A covered desktop only needs its small native window for visibility checks.
    pub fn dormant(m: &MonitorHandle, offscreen: bool, previous: Option<&Self>) -> Result<Self> {
        Ok(Self {
            host: Host::new(m, previous.map(|p| &p.host), offscreen)?,
            process: None,
            flow: None,
            job: None,
            commands: None,
            presented: false,
        })
    }
    pub fn present(&mut self) -> Result<()> {
        if self.presented {
            return Ok(());
        }
        // The incoming surface has already rendered below the previous one.
        ensure!(
            unsafe {
                SetWindowPos(
                    self.host.0,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                ) != 0
            },
            "无法切换壁纸层"
        );
        self.presented = true;
        Ok(())
    }
    pub fn above(&self, other: &Self) -> bool {
        unsafe { GetWindow(other.host.0, GW_HWNDPREV) == self.host.0 }
    }
    pub fn hold(mut self) -> Option<Self> {
        if !self.presented || !self.alive() {
            return None;
        }
        // keep-open already pauses at EOF. Timed and manual skips need this too.
        self.send(json!(["set_property", "pause", true])).ok()?;
        // No more commands or events are needed from the outgoing mpv. Its
        // IPC connection is independent of the process and the frame it owns.
        self.commands.take();
        self.flow.take();
        Some(self)
    }
    pub fn has_frame(&self) -> bool {
        self.presented && self.process.is_some()
    }
    fn commands(&self) -> Result<&SyncSender<V>> {
        self.commands.as_ref().context("播放器正在休眠")
    }
    pub fn start(
        mut self,
        m: &MonitorHandle,
        proxy: Proxy,
        run: u64,
        stream: &V,
        s: &Settings,
        start: Start,
    ) -> Result<Self> {
        let Start { bench, position } = start;
        let base = std::env::current_exe()?.parent().unwrap().to_owned();
        let exe = base.join("mpv/mpv.exe");
        ensure!(exe.is_file(), "请将 mpv/mpv.exe 放在 BiliDesk 同级目录");
        let pipe = format!(r"\\.\pipe\bilidesk-{}", Uuid::new_v4());
        let mut cmd = Command::new(exe);
        cmd.current_dir(&base);
        let mut flow = None;
        let mut stdin = Stdio::null();
        let combined = s.enhancement == Enhancement::Both;
        let source = Source::read(&stream["source"]);
        cmd.args([
            "--no-config",
            "--no-terminal",
            "--no-input-default-bindings",
            "--no-input-terminal",
            "--no-osc",
            "--no-ytdl",
            "--load-scripts=no",
            "--load-auto-profiles=no",
            "--load-stats-overlay=no",
            "--load-select=no",
            "--load-positioning=no",
            "--load-console=no",
            "--load-commands=no",
            "--no-input-media-keys",
            "--no-input-vo-keyboard",
            "--no-input-cursor",
            "--no-autoload-files",
            "--sid=no",
            "--osd-font-provider=none",
            "--hwdec-extra-frames=4",
            "--hwdec-threads=2",
            "--curl-buffer-size=256KiB",
            "--no-sub-auto",
            "--audio-file-auto=no",
            "--no-resume-playback",
            "--no-save-position-on-quit",
            "--osd-level=0",
            "--vd-lavc-threads=2",
            "--cache=yes",
            "--cache-secs=3",
            "--demuxer-readahead-secs=1",
            "--demuxer-max-bytes=6MiB",
            "--demuxer-max-back-bytes=256KiB",
            "--network-timeout=15",
            "--idle=yes",
            "--keep-open=yes",
            "--keep-open-pause=yes",
            "--pause=yes",
        ]);
        let mode = match s.enhancement {
            Enhancement::Off => {
                cmd.args([
                    "--vo=gpu",
                    "--gpu-api=d3d11",
                    "--hwdec=auto-safe",
                    "--d3d11va-zero-copy",
                ]);
                "off"
            }
            Enhancement::RtxVsr => {
                cmd.args([
                    "--vo=gpu",
                    "--gpu-api=d3d11",
                    "--hwdec=d3d11va",
                    "--d3d11va-zero-copy",
                ]);
                "vsr"
            }
            Enhancement::OpticalFlow => {
                cmd.args([
                    "--vo=gpu-next",
                    "--gpu-api=vulkan",
                    "--hwdec=vulkan",
                    "--vf=fruc_vulkan=fps=source_fps*2:perf=medium",
                ]);
                "flow"
            }
            Enhancement::Both => {
                let (child, job, pipe) = flow_pipe(&base, stream, position, s.volume)?;
                flow = Some((child, job));
                stdin = pipe;
                cmd.args([
                    "--vo=gpu",
                    "--gpu-api=d3d11",
                    "--hwdec=no",
                    "--vf=format=fmt=d3d11",
                    "--demuxer-lavf-format=nut",
                    "--demuxer-lavf-probe-info=no",
                    "--demuxer-lavf-buffersize=256KiB",
                    "--stream-buffer-size=512KiB",
                    "--vd-lavc-threads=1",
                    "--cache=no",
                    "--demuxer-readahead-secs=0",
                    "--demuxer-max-back-bytes=0",
                    "--demuxer-max-bytes=4MiB",
                ]);
                "both"
            }
        };
        cmd.arg(format!("--wid={}", self.host.0 as usize))
            .arg(format!("--input-ipc-server={pipe}"))
            .arg(format!("--script={}", base.join("wallpaper.lua").display()))
            .arg(format!("--volume={}", s.volume))
            .arg(format!("--panscan={}", u8::from(s.fit == "cover")));
        let progress = if s.show_progress_bar { "yes" } else { "no" };
        cmd.arg(format!(
            "--script-opts=wallpaper-columns={},wallpaper-progress={progress},wallpaper-width={},wallpaper-height={},wallpaper-enhance={mode},wallpaper-sourcefps={},wallpaper-duration={},wallpaper-offset={position}",
            s.portrait_columns, m.size().width, m.size().height,source.fps,source.duration
        ));
        if s.volume == 0 {
            cmd.arg("--no-audio");
        } else if let Some(audio) = stream["audio"].as_str().filter(|_| !combined) {
            cmd.arg(format!("--audio-file={audio}"));
        }
        if bench && !combined {
            cmd.arg("--loop-file=inf");
        }
        if position > 0.0 && !combined {
            cmd.arg(format!("--start={position:.3}"));
        }
        cmd.arg("--swapchain-depth=1");
        let mut process = Process(
            cmd.creation_flags(0x08000000)
                .stdin(stdin)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?,
        );
        let job = Job::new(&process.0)?;
        let mut conn = None;
        for _ in 0..150 {
            if let Ok(f) = OpenOptions::new().read(true).write(true).open(&pipe) {
                conn = Some(f);
                break;
            }
            ensure!(process.0.try_wait()?.is_none(), "mpv 启动失败，请检查版本");
            thread::sleep(Duration::from_millis(10))
        }
        let mut pipe = conn.context("播放器连接超时")?;
        let (commands, rx) = sync_channel::<V>(32);
        // One owner for both directions. A blocking read on a duplicated synchronous
        // Windows pipe can serialize a pause/write behind a read that never completes.
        thread::spawn(move || {
            let mut buffer = Vec::with_capacity(4096);
            let mut chunk = [0u8; 8192];
            let mut poll_ms = 50;
            let mut sent_end = false;
            'ipc: loop {
                match rx.recv_timeout(Duration::from_millis(poll_ms)) {
                    Ok(cmd) => {
                        // Control messages wake the channel immediately, even while paused.
                        let args = &cmd["command"];
                        if args[0] == "set_property" && args[1] == "pause" {
                            poll_ms = if args[2] == true { 250 } else { 50 };
                        }
                        if writeln!(pipe, "{cmd}").is_err() {
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                let Ok(available) = pending(&pipe) else { break };
                if available == 0 {
                    continue;
                }
                let limit = available.min(chunk.len());
                let Ok(n) = pipe.read(&mut chunk[..limit]) else {
                    break;
                };
                if n == 0 || buffer.len() > 1024 * 1024 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..n]);
                let mut consumed = 0;
                while let Some(len) = buffer[consumed..].iter().position(|b| *b == b'\n') {
                    let line = &buffer[consumed..consumed + len];
                    consumed += len + 1;
                    let Ok(msg) = serde_json::from_slice::<V>(line) else {
                        continue;
                    };
                    if msg["request_id"] == 27
                        || (msg["event"] == "property-change" && msg["id"] == 27)
                    {
                        if let Some(t) = msg["data"].as_f64() {
                            let time = if combined { position + t } else { t };
                            let _ = proxy.send_event(Event::Report(run, format!("pos:{time}")));
                        }
                        continue;
                    }
                    // With keep-open mpv pauses on the final frame instead of
                    // unloading the file. Some streams still send end-file.
                    let event = match msg["event"].as_str() {
                        Some("property-change") if msg["id"] == 30 => {
                            if msg["data"] == true {
                                "buffering"
                            } else {
                                "buffered"
                            }
                        }
                        Some("property-change") if msg["id"] == 28 && msg["data"] == true => {
                            "ended"
                        }
                        Some("client-message") if msg["args"][0] == "bilidesk-enhancement" => {
                            if let Some(value) = msg["args"][1].as_str() {
                                let _ =
                                    proxy.send_event(Event::Report(run, format!("gpu:{value}")));
                            }
                            continue;
                        }
                        Some("playback-restart") => {
                            // file-loaded only indicates metadata. Wait for the renderer
                            // after playback starts before releasing the old surface.
                            if writeln!(
                                pipe,
                                "{}",
                                json!({"command":["get_property","vo-configured"],"request_id":29})
                            )
                            .is_err()
                            {
                                break 'ipc;
                            }
                            continue;
                        }
                        None if msg["request_id"] == 29 && msg["data"] == true => "playing",
                        Some("end-file") if msg["reason"] == "eof" => "ended",
                        Some("end-file") if msg["reason"] == "error" => "error",
                        Some("client-message") if msg["args"][0] == "bilidesk-ready" => "ready",
                        _ => continue,
                    };
                    if event == "ended" && std::mem::replace(&mut sent_end, true) {
                        continue;
                    }
                    let _ = proxy.send_event(Event::Report(run, event.into()));
                }
                buffer.drain(..consumed);
            }
            let _ = proxy.send_event(Event::Report(run, "exit".into()));
        });
        // mpv starts paused. The app applies the policy once the desktop host
        // exists, including any user override carried through a decoder restart.
        self.process = Some(process);
        self.flow = flow;
        self.job = Some(job);
        self.commands = Some(commands);
        self.send(json!(["observe_property", 28, "eof-reached"]))?;
        self.send(json!(["observe_property", 30, "paused-for-cache"]))?;
        if bench {
            self.send(json!(["observe_property", 27, "time-pos"]))?;
        }
        let input = if combined {
            json!("fd://0")
        } else {
            stream["video"].clone()
        };
        self.send(json!(["loadfile", input, "replace"]))?;
        Ok(self)
    }
    fn send(&mut self, cmd: V) -> Result<()> {
        self.commands()?
            .try_send(json!({"command":cmd}))
            .context("播放器通信中断")?;
        Ok(())
    }
    pub fn pause(&mut self, paused: bool) -> Result<()> {
        self.send(json!(["set_property", "pause", paused]))?;
        if paused {
            self.sample_position()?;
        }
        Ok(())
    }
    pub fn sample_position(&mut self) -> Result<()> {
        self.commands()?
            .try_send(json!({"command":["get_property","time-pos"],"request_id":27}))
            .context("无法读取播放位置")?;
        Ok(())
    }
    pub fn sleep(&mut self) {
        self.presented = false;
        self.commands.take();
        self.flow.take();
        self.process.take();
        self.job.take();
    }
    pub fn settings(&mut self, s: &Settings) -> Result<()> {
        self.send(json!(["set_property", "volume", s.volume]))?;
        self.send(json!([
            "set_property",
            "panscan",
            u8::from(s.fit == "cover")
        ]))?;
        self.send(json!([
            "script-message",
            "bilidesk-settings",
            s.portrait_columns.to_string(),
            if s.show_progress_bar { "yes" } else { "no" }
        ]))
    }
    pub fn flow_failed(&mut self) -> bool {
        self.flow.as_mut().is_some_and(
            |(worker, _)| matches!(worker.0.try_wait(),Ok(Some(status)) if !status.success()),
        )
    }
    pub fn alive(&mut self) -> bool {
        !self.flow_failed()
            && (unsafe { IsWindow(self.host.0) != 0 })
            && self
                .process
                .as_mut()
                .is_none_or(|p| p.0.try_wait().is_ok_and(|s| s.is_none()))
    }
}
fn pending(pipe: &File) -> std::io::Result<usize> {
    let mut available = 0;
    let ok = unsafe {
        windows_sys::Win32::System::Pipes::PeekNamedPipe(
            pipe.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut available,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(available as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_must_cover_the_entire_target_in_desktop_coordinates() {
        let primary = RECT {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        };
        let left = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let helper = RECT {
            right: 136,
            bottom: 39,
            ..primary
        };
        let spanning = RECT {
            left: -1920,
            ..primary
        };
        assert!(!contains_monitor(&helper, &primary));
        assert!(!contains_monitor(&primary, &left));
        assert!(contains_monitor(&primary, &primary));
        assert!(contains_monitor(&spanning, &left));
        assert!(contains_monitor(&spanning, &primary));
    }

    #[test]
    #[ignore = "requires a running Windows desktop with a wallpaper layer"]
    fn check_existing_desktop_layer_without_attaching() {
        unsafe {
            let prog = FindWindowW(w!("Progman"), null());
            assert!(!prog.is_null());
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let primary = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            assert_ne!(GetMonitorInfoW(primary, &mut info), 0);
            let h = DesktopLayer::locate(prog, info.rcMonitor);
            assert!(!h.is_null() && IsWindowVisible(h) != 0 && !cloaked(h));
            let mut bounds = RECT::default();
            assert_ne!(GetWindowRect(h, &mut bounds), 0);
            assert!(contains_monitor(&bounds, &info.rcMonitor));
            println!(
                "visible layer {}x{}, nested={}",
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                GetParent(h) == prog
            );
        }
    }
}
