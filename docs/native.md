# BiliDesk 0.7.0 · Windows x64

先在托盘退出旧版。启动后自动播放默认开启，开机启动默认关闭。需要登录 Windows 后自动播放时，请在「播放设置 → 系统与性能」同时开启这两项。安装版请双击文件名以 Setup.exe 结尾的安装程序，安装程序会识别当前用户已注册的 BiliDesk，原地升级。如果旧版和带编号的预览版并存，将合并到旧版的安装目录，保留新版资料。全新安装时可以选择盘符或父目录，遇到无法确认归属的同名目录会另建目录。安装后从桌面或开始菜单打开 BiliDesk。可在 Windows「已安装的应用」中卸载，保留个人数据。便携版则解压完整目录，运行 BiliDesk.exe。Windows x64 需要系统 WebView2。无需安装 Electron 或 Node.js。关闭面板会卸载界面并结束预览，托盘可暂停、切换、停止或重新打开面板。未提交的表单和搜索内容随面板关闭而清除。最小化会保留界面。

Windows 安装版优先沿用 %APPDATA%\BiliDesk Native 下的播放列表、设置和登录信息。若仅安装了旧版，会从 %APPDATA%\BiliDesk 复制播放列表和订阅，并通过旧版系统加密接口迁移有效登录，原始资料保留。会话过期或系统无法读取时需重新扫码。首次从旧版导入后请确认目标屏幕和自动同步设置。

Autoplay is on by default. Launch at login is a separate opt-in. Enable both under 播放设置 → 系统与性能 for automatic wallpaper playback after signing in to Windows.

Quit BiliDesk from the tray. Windows Setup detects existing per-user installations and upgrades in place. If both editions exist, Setup uses the original installation directory and keeps the newer profile. It imports playlists and valid saved sign-ins from an Electron-only installation while retaining the original data. An expired or unreadable session requires a fresh sign-in.

For a per-user installation, run the Windows x64 Setup.exe and choose a drive or parent folder. On a fresh install, Setup creates a BiliDesk subfolder and avoids unrelated directories. Launch BiliDesk from the desktop or Start menu. Uninstall through Windows Settings to keep your personal data. The Windows build command also requires NSIS 3. Run `npm run installer:rust:win` to package an existing native build.

## 遮挡暂停与唤醒 / Desktop visibility

Windows 版开启「桌面被遮挡时暂停」后，普通遮挡会暂停并保留播放器和画面。即使启动时桌面已被遮挡，也会先准备第一帧。遮挡暂停期间约每 250 毫秒检查一次，桌面露出后原地续播。相比旧版，暂停时占用更多内存和显存。锁屏或系统挂起后可释放播放器，解锁后重新加载。手动暂停不会因桌面露出而解除。

Windows keeps the paused player and its frame when the desktop is covered, including at startup. It checks for exposure about every 250 ms during an automatic coverage pause. Keeping the frame uses more memory and VRAM. Locking or suspending the session can release playback resources. Manual pause stays in effect when the desktop becomes visible.

## 断流恢复 / Stream recovery

Windows 版在视频传输中断时尝试从缺失的字节续传。播放器等待缓存且进度约 6 秒不变时，重新解析当前视频并从最近的播放位置继续。双增强管道等没有缓存提示的情况，进度停滞约 12 秒后触发恢复。手动暂停或自动暂停时不计时。连续恢复失败时可回退到普通播放，再按轮播模式跳过故障视频。单曲循环会停止并提示错误。

Windows retries incomplete transfers at the missing byte range. If playback stops advancing, it reopens the current stream at the last sampled position after about 6 seconds of buffering or 12 seconds without a buffering signal. Paused time is excluded. Repeated failures can fall back to normal playback and then advance the playlist. Single-video repeat stops with an error. Run `./scripts/test-stall.ps1` with the local GPU test fixture to simulate a stalled connection offscreen.

## 轮播换片 / Wallpaper transitions

Windows 版在视频播完时保留最后一帧，下一条视频开始播放且视频输出就绪后，再切换壁纸层并关闭旧播放器。手动切换和定时换片也会保留当前画面。换片时两个播放器会短暂共存，旧画面最多保留 30 秒。停止壁纸或进入自动休眠时会释放旧画面。若视频本身以黑画面结束，等待期间也会显示黑画面。

Windows holds the last frame while the next video loads. The new surface moves to the front once playback starts and video output is configured. The players briefly overlap during transitions, including manual skips and timed advances. The outgoing player is released on stop, automatic sleep or after 30 seconds. Run `./scripts/test-handoff.ps1` for offscreen EOF and layer-order tests.

## GPU 视频增强 / GPU video enhancement

在 Windows「播放设置 → 播放偏好 → GPU 视频增强」选择「超分 + 倍帧 · 自动」，或单独选择其中一项。只影响桌面壁纸，首次安装默认关闭。每次换片和切换画质时都按实际选中的视频流判断。等于门槛或无法确认参数时，跳过对应功能。

- RTX 超分使用独立的短边门槛，默认低于 1440p 且画面需要放大时启用。
- 光流倍帧要求分辨率和帧率同时低于所选值，默认低于 2160p 且低于 40 fps。旧版升级保留原帧率设置。按横竖屏通用的长短边判断，2160p 档要求长边小于 3840、短边小于 2160，因此 3840×2154 也会跳过。选择低于 4320p 可允许 4K 视频倍帧。
- 播放中连续两次检测到明显掉帧时，单独倍帧会撤掉插帧滤镜，双增强会从记录位置切回普通播放。下一条视频会重新判断。

双开模式通过 [FFmpeg 光流滤镜](https://ffmpeg.org/ffmpeg-filters.html#fruc_005fvulkan) 生成中间帧，再通过内存管道送入 mpv 的 D3D11 NVIDIA 超分滤镜，不保存中间视频。竖屏联屏按单列大小计算放大比例。双开比单项增强更耗显卡、内存带宽和电量。请在 NVIDIA 应用中开启 RTX 视频超分辨率。设置页显示检测到的滤镜输出和估算帧率，实际呈现受硬件与显示器刷新率影响。无法使用增强时尝试普通播放。

Windows supports automatic RTX upscaling and 2× optical flow together or individually. VSR uses its own short-side threshold (default 1440p) and requires enlargement. Frame generation requires both a lower resolution and a lower frame rate than the selected limits. Defaults are below 2160p and below 40 fps. The 2160p setting requires a long edge under 3840 pixels and a short edge under 2160, so cropped UHD such as 3840×2154 also skips interpolation. Select below 4320p to allow 4K. Upgrades keep existing frame-rate preferences. Equal or unknown values skip the corresponding effect. Sustained drops disable interpolation for the current clip or switch combined playback back to normal.

In combined mode, the bundled [FFmpeg LGPL build](https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-25-af4a2cd749) sends timed NV12 frames through a bounded pipe to mpv. This uses additional GPU and memory bandwidth. Run `./scripts/test-gpu.ps1 -Offscreen` on a compatible NVIDIA machine to verify both, each single mode, independent thresholds, cropped UHD bypass and portrait tiling without replacing the visible wallpaper.

## Windows memory / Windows 内存

### 0.7.0-alpha.7

在同一台 Windows 电脑上使用 946 条模拟记录、30 fps 的 H.264 样片、顶部进度条、RTX 超分和光流倍帧。每个版本每种分辨率测三轮，取启动后前 4.5 秒内最后四次有效采样的平均值，再比较三轮中位数。面板使用独立 WebView2 配置，加载但不显示。工作集之和可能重复计算共享页，不代表独占内存、显存或长时间播放占用。

| 样片 / Sample | 进程 / Processes | alpha.6 | alpha.7 |
| --- | --- | ---: | ---: |
| 720p | BiliDesk + mpv + FFmpeg | 420 MiB | 335 MiB |
| 720p | 含面板 / Including WebView2 | 778 MiB | 690 MiB |
| 1080p | BiliDesk + mpv + FFmpeg | 467 MiB | 361 MiB |
| 1080p | 含面板 / Including WebView2 | 820 MiB | 712 MiB |

上表记录的是历史版本。正式版在普通遮挡时保留播放器。最小化时请求挂起面板，关闭到托盘可释放面板。网络播放前向缓存目标 3 秒、上限 6 MiB，回退缓存 256 KiB。这些限制不包括解码器和显存。

Short startup tests used 946 synthetic items, 30 fps H.264 clips, the progress line and both GPU effects. Values are medians of three runs with a loaded, hidden panel in an isolated WebView2 profile. Shared pages can be counted twice. The table does not measure VRAM or long-term usage. Use PowerShell 7.4+ and `./scripts/profile-native.ps1 -Modes both -Runs 3 -Fixture <path>` with each build. These historical measurements predate frame retention during automatic coverage pauses. Minimizing requests WebView2 suspension and closing the panel unloads it.

### 早期预览版 / Earlier preview

同机短测使用 244 条记录、640×360 本地 WebM 循环样片、静音、顶部进度线。表中为一次运行的进程工作集之和，包含渲染器、WebView2 和播放器，跨进程共享页可能重复计数。旧版用 Electron 进程指标，新版用 Windows CIM。烟测的面板窗口不可见但加载真实界面。测的是工作集，不是独占内存或显存。不同视频、显卡、驱动及分辨率会改变结果。

| 场景 / Stage | Electron 0.6.5 | Rust preview |
| --- | ---: | ---: |
| 已加载面板 / Panel loaded | 423 MiB | 379 MiB |
| 面板与播放同时运行 / Panel and player | 642 MiB | 613 MiB |
| 托盘播放 / Tray playback | 642 MiB | 265 MiB |
| 托盘切换 10 次后 / After 10 switches | 766 MiB | 266 MiB |
| 暂停后 / Paused | 767 MiB | 30 MiB |
| 托盘停止 / Stopped in tray | 582 MiB | 30 MiB |

旧版在托盘隐藏面板并保留解码器。当时的预览版关闭面板时销毁 WebView，桌面被遮挡且自动暂停 30 秒后回收 mpv，恢复时重新解析媒体并按记录位置起播，可能有短暂等待。测试用模拟系统暂停并把等待缩短到 1 秒。手动暂停保留最后画面，不触发回收。仅播放时每路 mpv 解复用缓存目标为前向 8 MiB、回退 1 MiB，该数值不包含解码器或 GPU 缓冲。竖屏使用单路解码和着色器重复采样。大列表按可见区渲染，拖动期间临时渲染全部行。

These are short-run working-set sums, including child processes. Shared pages may be counted more than once. Both runs used 244 synthetic items, a muted 640×360 WebM fixture and the progress line. The legacy panel stays loaded while hidden. Rust drops it on close. The sleep test simulates a system block with a one-second delay. This earlier preview released mpv after 30 seconds of automatic pause while covered. Manual pause keeps the current frame. Reopening the stream can take a moment. These results do not establish long-term leak behavior or 4K memory usage.

## Build and verify / 构建与验证

Windows 构建需要 Rust MSVC、Visual Studio C++ 工具、Node.js、7-Zip 和 WebView2。脚本下载固定版本 mpv 并核对 SHA-256。源码位于 native/，控制面板复用 React/TypeScript。Windows 版由 Rust 驱动 WorkerW、托盘、API、播放列表、账号、同步、媒体代理及播放器生命周期。播放器仅接收带临时随机路径的本地回环地址，不接收账号 Cookie。

```powershell
npm ci
npm run dist:rust:win
npm run test:rust
cargo test --manifest-path native/Cargo.toml --release --locked -- --include-ignored
./scripts/test-gpu.ps1 -Offscreen
./scripts/memory-native.ps1 -Offscreen -Autoplay -Fixture release/gpu-both.mp4
./scripts/test-handoff.ps1
./scripts/test-stall.ps1
```

The Windows packaging script creates release/BiliDesk-win-x64 and a ZIP beside it. To supply a specific 7-Zip path, run scripts/build-native.ps1 with -SevenZip. The ignored tests require public Bilibili endpoints and an existing Windows wallpaper layer. The local smoke tests use disposable libraries, verify the last row is reachable, edit a temporary playlist copy and check that the panel and player processes exit. To reproduce the legacy measurement, copy scripts/memory-electron.cjs to scripts/startup-smoke.cjs **inside an empty temporary working directory**, set BILIDESK_FIXTURE to the absolute fixture path, then run the original unpacked v0.6.5 executable from that working directory with --smoke-test --smoke-startup=enabled.

On macOS run npm ci, npm run build:rust and then native/target/release/bilidesk-native. The macOS adapter uses AppKit and WKWebView and has not been compiled or measured on this Windows machine. Windows tests did not exercise real account writes, interactive QR confirmation, mixed DPI, or a long 4K session. The Windows build is unsigned.

Windows 播放器为独立的 [mpv](https://github.com/mpv-player/mpv/tree/af4a2cd749) 进程。所用 [Windows 构建及构建脚本](https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-25-af4a2cd749) 和 [上游许可说明](https://github.com/mpv-player/mpv/blob/af4a2cd749/Copyright) 独立于 BiliDesk 的 Apache-2.0 许可。The Windows build uses a separate mpv executable. Its upstream license and bundled library terms apply independently of BiliDesk.
