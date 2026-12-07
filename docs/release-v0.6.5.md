## 中文

Windows v0.6.5 修复随机播放总从列表第一项开始的问题，并改善媒体线路故障时的恢复与预览提示。

- **随机起播**：自动启动、点击「启用动态壁纸」和停止后重新启用时，随机模式从整个列表随机选择；播放失败后从剩余视频随机选择。下一视频仍避免立即重复，点击具体视频的播放按钮仍按指定视频点播。
- **备用线路**：保留 B 站返回的有效备用 CDN 地址；连接或 HTTP 请求失败时依次重试，并保留媒体 Range 请求。仍校验每个媒体地址及重定向目标，取消播放后不继续重试。
- **准确提示**：预览错误区分数据加载、解码失败、媒体源不可用或格式不支持，不再一律建议检查网络或重新登录。取消旧播放请求不会触发过期错误提示。
- 包含此前 v0.6.4 的平滑顶部进度线优化。

**验证通过**：66 项离线测试、TypeScript / Vite 构建、Windows x64 NSIS 打包。最终 v0.6.5 程序通过随机启动 / 重新启用 / 下一视频 / 失败跳过、指定点播、主线路 403 后备用线路解码、预览错误与重试；公开视频实测音视频请求均为 HTTP 206，视频推进到 2.0367 秒 / 63 帧。另通过播放列表编辑与保存、遮挡暂停恢复、进度线和竖屏联屏回归。安装包中的程序和 app.asar 哈希与实测产物一致。

下载 **BiliDesk-0.6.5-win-x64.exe**，附 **SHA256SUMS-v0.6.5.txt**。升级前请从托盘退出旧版，然后运行新安装包；本机列表、设置和登录数据会保留。

备用线路恢复覆盖建立请求时的连接 / HTTP 错误，不承诺自动恢复已开始传输后的所有中断。安装包未签名；未覆盖安装向导全流程、Windows 10、真实账号写入及多屏混合 DPI。

Mac v0.6.5 尚未构建或实机验证；[Mac Apple Silicon v0.6.0](https://github.com/Cance1ed/BiliDesk/releases/tag/v0.6.0) 下载保持不变。

## English

Windows v0.6.5 fixes shuffle always starting with the first playlist item and improves media fallback and preview diagnostics.

- Shuffle now chooses randomly on launch, enable/restart and failure skipping. Next avoids an immediate repeat; explicitly playing a video still honors that selection.
- Preserve valid Bilibili backup CDN URLs and try them after connection or HTTP failures, keeping byte ranges and host/redirect validation. Cancellation stops retries.
- Preview errors distinguish loading, decoding and unavailable/unsupported media instead of always blaming networking or login. Cancelled old playback requests no longer show stale errors.
- Includes the smooth top progress line improvements from v0.6.4.

**Passed:** 66 offline tests, production build and Windows x64 NSIS packaging. The packaged app passed shuffle start/restart/next/failure skipping, explicit selection, HTTP 403 backup recovery, preview error/retry, playlist persistence, visibility pause/resume, progress and portrait tiling checks. Live public video/audio requests returned HTTP 206; video reached 2.0367 seconds / 63 frames. Installer payload hashes match the tested executable and app.asar.

Download **BiliDesk-0.6.5-win-x64.exe** and verify **SHA256SUMS-v0.6.5.txt**. Quit the previous version from the tray before upgrading; local data is retained.

Fallback handles connection/HTTP failures when opening a media request, not every interruption after streaming begins. The installer is unsigned. The complete installation wizard, Windows 10, real-account writes, mixed-DPI monitors and Mac v0.6.5 were not tested.
