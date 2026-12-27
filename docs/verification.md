# 验证记录

## v0.7.0 · Windows 11 x64

本次发布使用 Rust、WebView2 和独立的 mpv、FFmpeg 播放进程。以下为 Windows 正式构建的验证范围，旧版 Electron 记录单独保留。

| 项目 / Check                     | 结果 / Result                                                                                                                                                                                                                 |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| TypeScript、Vite、Rust、Clippy   | 生产构建通过，Clippy 无警告 / Release builds passed                                                                                                                                                                           |
| Node.js / Rust                   | 67 项 Node.js 测试、20 项 Rust 离线测试通过 / 67 Node.js and 20 offline Rust tests passed                                                                                                                                     |
| 只读集成 / Read-only integration | 匿名解析与 1 KiB 视频区间请求、公开收藏夹与合集、Windows 桌面层定位通过 / Anonymous range request, public folder and collection, desktop layer lookup passed                                                                  |
| GPU                              | 单独超分、单独倍帧、双增强、跳过、竖屏、独立分辨率门槛、裁切 4K 共 7 组通过 / Seven offscreen modes and threshold checks passed                                                                                               |
| 轮播 / Transitions               | 5 种模式各完成两次自然换片，验证换片前后图层顺序 / Two EOF transitions per mode in five modes                                                                                                                                 |
| 断流 / Stalls                    | 回环模拟断流后从约 4.67 秒恢复，旧播放器退出 / Playback resumed near 4.67 s with one player                                                                                                                                   |
| 暂停与恢复 / Visibility          | 946 条模拟记录，快速切换 10 次，模拟长期遮挡、恢复、锁屏、解锁与停止 / 946 synthetic entries, ten skips, simulated coverage, lock, resume and stop passed                                                                     |
| 分发 / Distribution              | 核对安装包版本和 ZIP 完整性，解包后 9 个应用文件逐一比对通过 / Nine shared payload files matched byte for byte                                                                                                                |
| 安装器 / Installer               | 隔离测试包模拟旧版单独安装及新旧并存，两种情况下各原地升级两次，卸载保留无关文件 / Isolated NSIS test builds passed two upgrade cycles each for legacy-only and coexisting installations. Unrelated files survived uninstall. |

普通 720p 样片本机单次测量的进程工作集之和为托盘播放 174 MiB、快速切换后 179 MiB、遮挡暂停 165 MiB、模拟锁屏后 30 MiB。换片期间会短暂同时保留两个播放器。共享页可能重复计算。这组数据不代表独占内存、显存、长时间或 4K 播放表现。

The 720p offscreen run measured summed working sets of 174 MiB in tray playback, 179 MiB after switching, 165 MiB while covered and 30 MiB after simulated lock. Shared pages may be counted twice. These are short-run figures, excluding VRAM. Tests did not change real favorites or complete QR login. Mixed DPI, sustained 4K playback, physical lock/unlock and macOS were outside this release run. See [native build and test instructions](native.md).

## 历史版本 / Earlier releases

日期：2026-11-08。环境：Windows 11 x64，Node.js 24，Electron 45。

## 0.6.5 Windows：随机起播、备用线路与预览诊断

日期：2026-12-07。Windows 11 x64，Node.js 24.15.0，Electron 45.2.3。全部桌面测试使用隔离临时数据，未改动个人账号或配置。

- `npm test`：66 项通过。新增覆盖随机首次选择、备用 CDN 的连接失败及 HTTP 403 / 404 / 503、Range 与响应头、重定向主机校验、重定向上限、全部失败和取消请求。
- `npm run dist:win -- --publish never` 完成生产构建；最终 `npx --no-install electron-builder --win --publish never` 打包包含完整回归入口。确认 `app.asar` 内版本为 0.6.5，四个相关主进程模块与本地源码逐字节一致。
- `node scripts/smoke.mjs --packaged --preview` 通过真实 Electron UI / IPC / 协议 / 解码器：主线路 403 后备用线路出画；损坏媒体显示格式或源错误、不误报登录；重试恢复；主按钮随机启动、停止后重新随机、下一视频、指定点播及失败随机跳过均通过。页面标题、非空内容、无框架浮层和成功预览时无应用控制台错误均已断言。
- `node scripts/smoke.mjs --packaged --startup=shuffle` 通过：以固定随机输入 0.8 启动五项列表，实际选择第五项并解码，推进至 0.6479 秒 / 18 帧。固定输入仅用于测试；产品使用正常随机输入。
- 设置 `BILIDESK_PREVIEW_VIDEO` 为公开视频 BV 号后运行最终包预览烟测，访客会话的真实视频 / 音频请求均返回 HTTP 206，视频推进至 2.0367 秒 / 63 帧，音频 readyState=4。未复现原有瞬时预览失败，不能确认其历史原因，也没有验证账号受限画质。
- `node scripts/smoke.mjs --packaged --visibility --portrait` 通过：列表复制 / 切换 / 保存、批量删除和拖动；最大化 / 全屏暂停、最小化后原进度恢复、手动暂停保护、停止保护及组合阻塞；平滑进度线、联屏和关闭。预期的非法 IPC 场景被拒绝并有日志，不是未处理的产品失败。
- 从最终 NSIS 提取 `BiliDesk.exe` 和 `resources/app.asar`，与实测目录哈希一致。安装包为 124,779,003 字节；SHA-256：`1ee7d9ee866c722e632fa2571e26ee8387d9571432ff3c08e5011e441963be90`。
- 限制：备用线路恢复覆盖请求建立时的连接 / HTTP 失败，不覆盖所有流传输中途错误。安装包未签名；本次未覆盖安装向导全流程、Windows 10、真实账号写入、多屏混合 DPI 或 Mac v0.6.5 构建与实机运行。

## 0.6.4 Windows：顶部进度线平滑刷新

日期：2026-11-10。Windows 11 x64，Node.js 24.15.0，Electron 45.2.3。使用隔离数据。

- 原实现仅在视频 `timeupdate` 通知时更新，实际 500 ms 采样只出现 3 个进度位置（2 次时间通知）。新增回归在旧实现上确认失败。
- 进度线改为独立组件，播放时通过 `requestAnimationFrame` 读取真实媒体时间并只更新线条 transform；不逐帧更新 React 播放器状态，不按墙钟外推进度。暂停、缓冲、跳转等待及结束时取消刷新；关闭或卸载组件会释放监听和待执行帧。
- `npm test` 56 项全部通过，`npm run dist:win` 的 TypeScript / Vite 生产构建及 Windows x64 NSIS 打包通过。
- 最终包 `node scripts/smoke.mjs --packaged --visibility` 通过。500 ms 场景采样 181 帧、181 个不同进度位置，仅 2 次时间通知；数字反映本次测试刷新节奏，不是固定帧率承诺。暂停时 transform 完全不变，跳转比例、换片归零、遮挡暂停 / 恢复、手动暂停保护、联屏与关闭均通过。原生遮挡场景只纳入测试窗口，避免个人桌面环境干扰。
- 最终包 `--packaged --subscriptions --playback --portrait` 通过：导入 28 个公开订阅视频，真实播放推进至 2.0466 秒 / 33 帧，原生客户区覆盖 2560×1440。三联采样一致，四联、关闭、暂停恢复及横屏回退通过。
- 最终包三种启动场景通过：开启自动播放达到 2.051 秒 / 33 帧；关闭和空列表不创建壁纸窗口。基础播放回归关闭遮挡选项，新功能由独立场景验证。
- Playwright 使用同版本 Electron 加载最终 `app.asar` 并断言版本 0.6.4，1366×1000 和 940×700 下开关默认值、切换、重启持久化通过；无横向溢出、空白页、框架浮层或应用控制台错误。
- 从安装包提取 `BiliDesk.exe` 与 `resources/app.asar`，哈希均与实测产物一致。`BiliDesk-0.6.4-win-x64.exe`：124,778,384 字节；SHA-256：`ce1e8f275fb749dd66dee6bc36a40a6289b4bc14ff9d3207125f146987f262f2`。
- 烟测目录增加随机后缀，避免 Windows 复用进程号时读取失败测试的残留数据。未修改个人配置。Windows 包未签名；未覆盖安装向导全流程、Windows 10、真实账号写入、macOS 新版本、多屏混合 DPI、独占全屏游戏或虚拟桌面切换。

## 0.6.3 Windows：桌面遮挡暂停与顶部进度条

日期：2026-11-10。Windows 11 x64，Electron 45.2.3。测试均使用隔离数据。

- 56 项测试、TypeScript / Vite 生产构建与 Windows x64 NSIS 打包通过。遮挡暂停默认 true，进度条默认 false；旧配置迁移、非法类型、设置持久化已验证。几何测试覆盖最大化 / 全屏、多个窗口拼合、重叠但未全覆盖、负坐标副屏与物理 DPI 大小。
- 最终包 `node scripts/smoke.mjs --packaged --visibility` 通过：创建真实 Windows 窗口，使用原生可见性与边界；为避免用户其他窗口干扰，覆盖计算仅纳入测试窗口。最大化 / 全屏暂停、最小化后原进度继续、小窗口不暂停、关闭选项恢复、手动暂停与停止不被可见性变化解除、与模拟锁屏条件叠加均通过。桌面被覆盖时加载新视频保持暂停。
- 进度条真实渲染为顶部 2 CSS px、全宽 2560、pointer-events none，暂停时进度冻结；跳转后进度为 58%，与视频时间 / 时长一致；换视频归零、竖屏三联仅一条、关闭后移除均通过。
- Playwright 使用同版本 Electron 45.2.3 载入最终 `app.asar`，断言版本为 0.6.3：1366×1000、940×700 下两个开关默认值正确，改变后重启可恢复选择，无横向溢出、空白页、框架浮层或应用控制台错误。Browser 插件不可用，使用已有 Playwright。
- 最终包 `--packaged --subscriptions --playback --portrait` 回归通过：公开订阅导入 28 个视频，真实公开视频推进至 2.1448 秒 / 35 帧，2560×1440 完整覆盖，三联 / 四联、暂停恢复与横屏回退正常。启动开启 / 关闭 / 空列表三场景通过，最终包开启场景推进至 2.1218 秒 / 34 帧。这些基础回归显式关闭遮挡暂停，避免宿主桌面影响；新选项由独立原生窗口场景覆盖。
- 实现参考：[Windows DWM 可见边界与 Cloaked 属性](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute)、[Apple 窗口遮挡状态](https://developer.apple.com/documentation/appkit/nswindow/occlusionstate-swift.property)、[CGWindowListCopyWindowInfo](<https://developer.apple.com/documentation/coregraphics/cgwindowlistcopywindowinfo(_:_:)>)。只读取窗口状态、范围及透明度，不读取窗口标题或截图。
- 从最终安装包提取 `BiliDesk.exe` 与 `resources/app.asar`，哈希均与实测 `win-unpacked` 一致。`BiliDesk-0.6.3-win-x64.exe` 为 124,778,335 字节，SHA-256：`b2b62fe1a826b95855621a43fba3a08f83c68e7d8d387ce587a8aa27f64ce827`。新开关截图见 `docs/screenshot-visibility-windows.png`。
- Windows 包未签名；未测试安装向导全流程、Windows 10、真实账号写入、macOS 新逻辑、多显示器混合 DPI 实机、独占全屏游戏和真实虚拟桌面切换。透明 / 异形窗口按系统几何及透明度判断，不做逐像素遮挡检测。

## 0.6.2 Windows：多选删除与拖动排序

日期：2026-11-10。Windows 11 x64，Node.js 24.15.0，Electron 45.2.3，独立测试目录。

- `npm test` 全部 51 项通过，`npm run dist:win` 的 TypeScript / Vite 生产构建与 Windows x64 NSIS 打包通过。覆盖前后插入、首尾移动、无效目标、批量删除、重新读取顺序及其他列表 / 同步目标不变。
- 最终打包程序 `node scripts/smoke.mjs --packaged --subscriptions --playback --portrait` 通过：批量删除、移动保留播放状态、删除当前播放项停止、拒绝过期列表 ID、磁盘持久化一致。删除场景的暂停状态为合成状态；同次回归另行验证真实联网播放。
- 公开订阅导入 28 个视频；真实视频推进至 2.0757 秒 / 34 帧；原生客户区完整覆盖 2560×1440。竖屏自动三联采样均为 `[80,203,175,255]`，仅一个 video 元素；手动四联、关闭、暂停恢复与横屏回退通过。
- 最终包 `--packaged --startup=enabled` 通过：缺少开关字段的旧配置默认自动播放第一项，无需手动调用 Play，推进至 2.1629 秒 / 35 帧。`--startup=disabled`、`--startup=empty` 均保持停止且不创建壁纸窗口。
- Browser 插件不可用，使用已有 Playwright 和同版本 Electron 45.2.3 载入最终 `app.asar`，断言包版本为 0.6.2。1366×1000 和最小 940×700 窗口通过双向指针拖放、多选半选状态、取消 / 确认删除、搜索后仅选择当前结果、自定义列表隔离、全删空状态与重启恢复；无横向溢出、空白页、框架浮层或应用控制台错误。截图：`docs/screenshot-playlist-edit-windows.png`。
- 从最终 NSIS 安装包提取 `BiliDesk.exe`、`resources/app.asar`，SHA-256 与实测 `win-unpacked` 产物完全一致。安装包 `BiliDesk-0.6.2-win-x64.exe`：124,775,172 字节，SHA-256 `dc3c0ea1681f6431ed5873a4ef38c1a8fc9a84a67dbc6ba1961bfc6e1c28cc98`。
- 未操作个人账号。未覆盖：安装 / 卸载向导全流程、Windows 10、多屏混合 DPI、真实账号写入、macOS 0.6.2 构建和实机拖放。Windows 包未签名，Mac 0.6.0 发布附件保持不变。

## 0.6.1 默认启动自动播放

日期：2026-11-10。环境：Windows 11 x64，Node.js 24.15.0，Electron 45.2.3。

- 新增默认开启的 `autoPlayOnLaunch`，旧配置缺少该字段时也默认开启；显式关闭可保存并恢复。「开机启动」仍独立且默认关闭。
- 应用完成本地数据及凭据恢复、窗口和电源事件注册后，仅自动播放一次当前列表的第一个视频。初始化过程中手动停止、播放、切换列表优先；空列表不创建壁纸窗口。开关不触发系统登录项变更。
- 48 项离线测试、生产构建及 Windows NSIS 打包通过。新增默认值 / 迁移 / 类型校验和持久化检查。
- 最终安装包通过 `--packaged --startup=enabled`：载入缺少新字段的旧配置后，无需手动调用播放，视频推进至 2.1741 秒 / 35 帧，且播放的是当前列表第一项。`--startup=disabled` 和 `--startup=empty` 均保持停止，未创建壁纸窗口。
- 最终安装包通过 `--packaged --subscriptions --playback --portrait`：公开订阅导入 28 个；真实视频推进至 2.0652 秒 / 34 帧；客户区完整覆盖 2560×1440。三联像素一致、四联、关闭、暂停恢复及横屏回退通过。
- CUA 原生窗口验证「启动后自动播放」默认开启，可切换关闭，磁盘配置确认保存为 false；恢复开启后截图见 `docs/screenshot-autoplay-windows.png`。测试使用独立数据目录，未操作个人账号收藏夹；未发现空白页或应用控制台错误。
- Mac 0.6.1 尚未构建或实机验证；已有 Mac 0.6.0 附件保持原样，不包含自动播放功能。安装向导全流程、Windows 10、多屏混合 DPI、真实账号登录与收藏写入仍未覆盖。

## 0.6.0 Windows 补充验收

日期：2026-11-10。源码提交 `86df4505bb95645f67581676c448b6a5cabb7905`（v0.6.0 标签）；环境：Windows 11 x64，Node.js 24.15.0，Electron 45.2.3。

- `npm ci`、47 项离线测试、TypeScript / Vite 构建及 Windows NSIS 打包通过；`app.asar` 为 3,630,106 字节，Windows 安装包为 124,772,473 字节。
- 最终 Windows 包通过 `node scripts/smoke.mjs --packaged --subscriptions --playback --portrait`：公开收藏夹导入 28 个视频，持久化、取消订阅及合集读取通过；真实视频播放推进至 2.0447 秒 / 33 帧，原生客户区完整覆盖 2560×1440。
- 竖屏三联只有 1 个 video 元素，三列采样均为 `[80,203,175,255]`；四联、关闭、暂停恢复及横屏回退通过。
- 使用独立测试数据目录，通过 CUA 检查打包后的 Windows 页面：浅色 / 深色外观、新建列表弹窗、列表保存、重新启动后恢复和设置导航正常；未发现空白页或应用报错。未操作个人账号收藏夹。
- `BiliDesk-0.6.0-win-x64.exe` SHA-256：`e9d2d6a29f5c57ebc684871e3a94d19985c42317e039d7464c985921bb2d5048`。
- 未覆盖：安装 / 卸载向导全流程、多屏混合 DPI、Windows 10、真实账号登录与收藏写入。原始 0.6.0 Windows 包不包含后续 0.6.1 的启动自动播放功能。

## 0.6.0 macOS 支持与界面重设计

日期：2026-11-09。环境：macOS（Apple 芯片，arm64），Node.js 26，Electron 45.2.3。

- 播放修复：Bilibili 主地址为带端口的 PCDN（如 `*.mcdn.bilivideo.cn:8082`）时改用 `backupUrl` 镜像；此前该网络环境下所有视频均无法播放。新增回归测试。
- macOS 壁纸层级修复：原先使用 `CGWindowLevelForKey(20)`（辅助功能最高层，1500），壁纸覆盖所有窗口和程序坞。改为桌面层 +1。播放冒烟测试读取真实 `NSWindow` 层级并断言位于桌面与桌面图标之间：旧代码失败（1501），修复后通过（−2147483622）。实机窗口列表顺序：系统墙纸 < BiliDesk < Finder 桌面图标 < 普通窗口 < 程序坞。
- 安装包体积：渲染层依赖改为 devDependencies（已由 Vite 打包），`app.asar` 由 34 MB 降至 3.4 MB；第三方许可声明输出逐字节一致。
- 界面：macOS 风格浅色 / 深色语义色、半透明侧栏（vibrancy）、内嵌红绿灯、按压反馈及可打断的过渡动效；遵循减弱动态效果、降低透明度和增强对比度。Electron 窗口内通过 DevTools 实测动效时序、深色模式和减弱动态效果。
- 发布包从 `git archive` 导出的干净源码树构建（`node_modules` 为真实目录），ad-hoc 签名，`codesign --verify --deep --strict` 通过，`koffi.node` 位于 `app.asar.unpacked`。
- 将 DMG 中的 App 复制安装后运行 `node scripts/smoke.mjs --packaged --subscriptions --playback --portrait` 通过：收藏夹订阅导入 28 个；真实视频播放 2.08 秒 / 34 帧；壁纸层级断言通过；竖屏三联像素一致、四联 / 关闭 / 恢复 / 横屏回退通过。`npm test` 47 项通过。
- `BiliDesk-0.6.0-mac-arm64.dmg` SHA-256：`99a095d844171029ba6827c608c5b038f03a8583f37323e3c22a1cc29310bc05`。
- 尚未验证：原生侧栏材质与红绿灯的实际观感（无屏幕录制权限，仅能截取网页层）、Spaces / 全屏 App、锁屏 / 睡眠 / 电池暂停、Intel Mac、Windows 版 0.6.0、真实账号登录与收藏写入。

## 0.5.1 托盘图标

- 托盘直接复用应用的 `dist/icon.png` 彩色资源，Windows 缩放为 24×24，macOS 为 22×22，不再使用另绘的线框图标。
- 生产构建和 Windows 安装包构建通过；从最终 `app.asar` 加载实际托盘函数，验证非空 24×24 图像及 Windows Tray 创建成功，导出图像确认粉色底与白色显示器/播放标识。打包启动及播放列表 IPC 冒烟检查通过。macOS 未实机验证。

## 0.5.0 多播放列表与新建收藏夹

- 46 项离线测试通过，生产 TypeScript / Vite 构建通过。新增 244 条旧列表迁移及原始备份、多个列表重载后隔离、复制不继承订阅/同步、同名收藏夹拦截、创建隐私参数、切换账号/列表取消待处理写入等检查。
- Electron 隔离数据 IPC 检查覆盖创建、复制、重命名、切换、删除、至少保留一个列表、持久化、过期导入目标拒绝和匿名新建收藏夹拒绝。
- 最终 Windows 0.5.0 包通过 `node scripts/smoke.mjs --packaged --subscriptions --playback --portrait`：公开订阅导入 28 个视频并持久化；真实视频推进到 2.0295 秒 / 33 帧；客户区完整覆盖 2560×1440。单解码器竖屏三联像素一致、四联、关闭、暂停恢复及横屏回退通过。
- CUA 通过开发测试页验证新建空列表、复制视频、切换后独立同步目标、同名提示、新建默认私密收藏夹及追加保存。界面截图 `docs/screenshot-playlists.png` 明确带有测试数据提示；模拟原有收藏夹的 12 个内容保持不变。
- 创建仅调用 `/x/v3/fav/folder/add`；收藏仅调用 `/x/v3/fav/resource/deal` 的 `add_media_ids`，不发送删除参数，不调用收藏夹编辑或删除接口。创建失败不自动重复提交。
- 真实账号的新建收藏夹及收藏写入尚未验收，以上账号写入验证使用模拟传输；测试未操作个人账号收藏夹。

## 0.4.0 竖屏联屏

- 新增默认自动竖屏识别与联屏，可关闭或指定 2～8 列；旧设置文件迁移自动补充默认值，保存和恢复通过测试。
- 36 项离线测试通过。新增 16:9 三联、3440×1440 四联、竖向显示器单列、横屏/正方形不触发、关闭模式、未读取元数据、不同物理像素宽度无缝覆盖与等比裁剪验证。
- 使用 `scripts/make-portrait-fixture.cjs` 原创生成 360×640 竖屏和 640×360 横屏 WebM 测试片，位于 `tests/fixtures`，不下载或使用用户视频，不打包进产品。
- 原生 Windows 桌面实测：2560×1440 画布自动三联，只存在 1 个 video 元素；三列相同位置采样均为 `[80,203,175,255]`，证明各列来自相同已解码画面。验证暂停时源视频时间不推进、暂停时切换四联/关闭/自动、继续播放、切换横屏恢复单列。
- 最终 0.4.0 安装包通过 `node scripts/smoke.mjs --packaged --playback --portrait`：真实 Bilibili 视频播放到 2.182 秒 / 35 帧，客户区仍完整覆盖 2560×1440；打包后竖屏像素一致性、暂停、四联/关闭/自动、恢复和横屏回退均通过。
- CUA 浏览器检查同一播放器组件：三联视觉、暂停、切换四联、横屏回归普通播放，控制台无错误；截图 `docs/screenshot-portrait-tiling.png` 明确标注为原创测试视频。
- 每个视频帧通过 requestVideoFrameCallback 绘制同一个视频到多个列，暂停时取消回调；无多份网络请求和音轨，合成开销仍随画布分辨率/列数增加。未对不同 GPU 做性能基准。
- 此功能未在 macOS 真机验证。只检测实际视频宽高，不检测横屏视频里的黑边嵌入内容。

## 0.3.0 更新验收

- 桌面缝隙复现：窗口外框为 2560×1440，但客户区起点为 `(8, 0)`，尺寸为 2544×1432。清除 Windows 非客户区样式并设置 `thickFrame: false` 后，实际视频客户区为 `(0, 0, 2560, 1440)`。测试比较原生 `GetClientRect` 映射到屏幕后的坐标与物理显示器边界，修复前失败、修复后通过。
- `npm test`：33 项通过。新增收藏夹订阅的归属校验、分页完整读取、增量去重、手动删除后不重复导入、失败重试、定时与暂停、运行中取消、容量限制和持久化；合集类型筛选与分页；账号收藏写入格式与 CSRF、禁止删除字段、显式开启、账号隔离、分 P 去重、部分失败恢复、取消和旧视频元数据兼容。
- TypeScript + Vite 构建通过，Windows NSIS 安装包版本为 0.3.0。
- 公开接口只读验证：订阅合集列表使用 `platform=web`，实测返回混合收藏类型；按 type=21 提取合集，保留原始分页信号。公开合集内容接口返回有序视频与分页信息。
- 0.2.0 打包测试已通过真实 preload/IPC：匿名订阅示例收藏夹，导入 28 个视频，修改同步间隔、暂停、持久化、取消订阅后保留列表。视频播放 `time=2.0362`、33 帧，客户区完整覆盖 2560×1440。
- 最终 0.3.0 安装包生成后，再运行 `node scripts/smoke.mjs --packaged --subscriptions --playback` 通过：合集返回 1 个视频；未登录的账号写入请求被拒绝（日志中的“请先登录 Bilibili”为预期断言）；收藏夹导入 28 个并验证保存/取消；视频 `time=2.0442`、33 帧；原生客户区与屏幕边界均为 `(0, 0, 2560, 1440)`。
- 交互测试使用独立 `tests/ui-fixture.html`，明确显示“交互测试数据，不连接账号”，不会包含在生产包中。CUA 验证：侧栏订阅合集入口；跨两页选 2 个视频导入；整合集再导入只新增 1 个、跳过 2 个重复项；选择账号收藏夹、开启自动同步、保存并同步、关闭自动同步。控制台无错误。截图：`docs/screenshot-collections-fixture.png`。
- 收藏夹订阅空状态、来源切换和浏览器不支持原生接口的错误提示已检查，截图：`docs/screenshot-subscriptions.png`。
- 账号收藏写入使用注入的模拟传输验证，**未登录真实账号，也未向真实账号收藏夹写入**。真实账号的订阅合集清单、收藏写入及平台风控仍需账号验收；公开只读请求不等同于完整登录验证。

下面保留初版验证记录作为历史基线。

## 功能

- `npm test`：13 项通过。覆盖 BV/av/分 P/短链、伪造域名与私网重定向拒绝、WBI 公开向量、顺序与随机与单曲、输入设置边界、媒体域名、会话凭据请求、API 权限错误、收藏夹分页、清晰度选择、文件原子写入及禁止凭据明文降级。
- `npm run build`：TypeScript 和 Vite 生产构建通过。
- `npm run test:smoke`：真实 Electron preload 可用、主页面渲染、renderer 无 require。
- `npm run test:live`：匿名 nav、二维码生成、av170001 元数据、H.264 DASH 取流、CDN Range 请求 HTTP 206 / 1024 bytes 均通过。Bilibili 返回 360P；原 HTTP 媒体地址已升级为 HTTPS。
- `npm run test:playback`：Windows 原生桌面层挂载成功；真实视频尺寸 512×288，播放时间超过 2 秒，视频帧超过 30 帧；暂停到达实际 video 元素。测试结束销毁壁纸窗口。
- Windows NSIS 构建完成：`release/BiliDesk-0.1.0-win-x64.exe`。最终打包程序再次通过启动与真实播放测试，原生模块从 asar 打包环境正确加载：`status=playing`、`desktopAttached=true`、`time=2.027`、`frames=33`。通过实际 preload/IPC 完成批量添加（1 个新增、1 个重复、1 个错误链接）、设置保存、播放、暂停、停止、删除及磁盘持久化验证。
- `npm audit --omit=dev`：运行依赖无已报告漏洞。构建依赖树中保留 6 项 moderate（minimatch 传递依赖），非破坏性的 audit fix 已应用；未使用 force 回退打包器版本。

## 视觉与交互

设计依据：`docs/design-concept.png`。生成图只是设计参考，应用全部文字、控件和状态均为代码实现；独立山景素材位于 `public/alpine.png`。

内置浏览器通过 CUA 验证。原 using-codex-browser 技能中旧运行时路径不存在，使用当前内置浏览器接口完成，无需 Playwright 替代。本机预览服务仅监听 127.0.0.1。

检查 1488×1058 设计原尺寸、实际默认视口和 390×844 窄屏。桌面/设置/窄屏截图保存在 docs。检查项目：

| 对比点               | 处理                                                              |
| -------------------- | ----------------------------------------------------------------- |
| 左侧栏与主内容比例   | 校正桌面侧栏为 248px，主区边距 28px                               |
| 标题和控件字号       | 修正初稿偏小的字号，匹配标题、控制区和播放列表层级                |
| 色彩                 | 保持白色主画布、冷灰侧栏与珊瑚粉强调色                            |
| 预览与控制面板       | 匹配双栏比例；图片无额外遮罩，真实视频替换封面                    |
| 空列表、输入框和 CTA | 匹配间距、细边框和留白；无种子视频与伪造进度                      |
| 图标                 | 原生 SVG 图标，调整尺寸、笔画与基线；音量条移除浏览器默认黑色轨道 |
| 窄屏                 | 控制区纵向排列，侧栏变为紧凑导航，设置不横向溢出                  |
| 文案与状态           | 首屏核心文案一致；空列表禁用启用按钮与解析按钮是有意的功能性偏离  |

刻意差异：独立生成的同主题山景（不裁切概念图作为 UI）；使用系统原生窗口标题栏；补充平台提示、真实运行状态及错误信息；空列表按钮明确禁用。首屏没有添加宣传标签或虚构视频。已使用 view_image 同次查看设计图、最终桌面截图和窄屏截图，复核布局、字号、配色、图标、间距和素材处理，设计方向一致，没有阻塞使用的视觉问题。

已检查添加弹窗、输入后启用按钮、浏览器缺少原生功能时的明确错误、收藏夹登录引导、登录错误恢复、设置导航。浏览器只验证界面，真实媒体和系统挂载使用 Electron 集成测试。

## 尚未验证

- macOS 原生窗口、DMG、Apple Silicon / Intel，Finder 图标及 Spaces 行为。
- 真实账号扫码确认、私有收藏夹及 VIP 内容。测试未使用个人凭据。
- 双屏混合 DPI、Windows 10、Explorer 崩溃恢复、系统锁屏和电池切换的完整实机覆盖。
- 安装向导的完整安装/卸载及代码签名与 macOS 公证。
