# DSC 桌面屏

DSC 是一块能独立运行的触控桌面屏，也可以用作 Windows 的第二块屏幕。原型用全志 T113-S3 搭配 **2048 × 1536 的 iPad 拆机屏**，运行 Linux。

画 PCB 时，用 USB 或 Wi-Fi 扩展桌面，把芯片手册拖到旁边。电脑关机后，仍能在屏上设闹钟、记待办。连上 Wi-Fi，还能查天气、看 3D 打印进度。

[下载桌面客户端](https://github.com/guapi-exe/DSC/releases) · [手机版（测试中）](mobile/README.md) · [打印机接入](docs/PRINTER-SETUP.md) · [自定义卡片](docs/CARD-SDK.md) · [构建与更新](docs/RELEASE.md)

<p>
  <img src="docs/images/card-home.png" width="49%" alt="DSC 单卡桌面，时钟两侧为 3D 打印机和设备状态">
  <img src="docs/images/pc-monitor.png" width="49%" alt="电脑性能卡片详情，显示 CPU、GPU、风扇和内存">
</p>

## 屏上能做什么

- **安排桌面**：一页放一张大卡或最多四张小卡。滑动或转滚轮换卡，轻点看详情，长按调整大小和位置。晚上可以换成低亮时钟屏保。
- **看打印进度**：屏幕可直连拓竹、Klipper / Moonraker 和 OctoPrint，查看多台打印机的进度、剩余时间和温度。拓竹也可通过云端接入。
- **看电脑数据**：桌面客户端在后台运行时，屏上能看 CPU、GPU、内存和网速，也能按天查看 Codex、Claude Code 等工具的 Token 用量，区分输入、输出和缓存。
- **做自己的卡片**：卡片用 Lua 编写，在屏上运行。可以从[示例](examples/hello-desk)改起，也能搭配[设计 Skill](skills/dsc-card-design) 和 MCP，让 AI 帮你制作、预览卡片。

**开发中：** DSC Pocket 正在测试掌机游戏、USB 手柄和带截图的即时存档，尚未随公开版发布。

## 第一次使用

从 [Releases](https://github.com/guapi-exe/DSC/releases) 选择安装包。Windows 两个版本选一个即可，升级时沿用原来的版本。

| 想做什么 | 选哪个版本 |
| --- | --- |
| 把 DSC 当作 Windows 扩展屏 | Windows x64 **完整版**，另装配套虚拟显示驱动 |
| 在电脑上编排卡片、管理屏幕、更新固件 | Windows x64 管理版、macOS（Apple 芯片或 Intel）或 Linux x64（AppImage 或 deb） |
| 用手机调设置、编排卡片或投屏 | [手机版](mobile/README.md)。Android 提供[测试构建](https://github.com/guapi-exe/DSC/actions/workflows/mobile.yml)，iOS 需要自行签名 |

**电脑首次配对**

1. 让电脑和屏幕连到同一局域网，从系统托盘或菜单栏打开 DSC。没有托盘的系统会直接打开窗口。
2. 在设备列表中选择屏幕，输入屏上显示的六位配对码。
3. 在「我的屏幕」选卡片、调布局，预览后点「同步到设备」。想用扩展桌面，打开「副屏」，选择「自动」「有线」或「无线」，点「切换到副屏」。

Windows 安装时会注册当前用户登录项；macOS 和 Linux 首次运行正式版时注册。想改为手动启动，可在「设置」中调整。

<details>
<summary>临时借用 Windows 电脑，只想共享窗口或屏幕</summary>

从 [Releases](https://github.com/guapi-exe/DSC/releases) 下载 `DSC-USB.html`，用 Chrome 或 Edge 打开。让 DSC 停在卡片主页，用数据线将 DATA 口接到电脑。点「连接屏幕」，选中 DSC，输入屏上的六位码，再选要共享的窗口或屏幕。点「停止共享」或轻触 DSC 即可结束，电脑不会加入配对列表。

需要屏幕固件支持 USB 临时投屏，且 Windows 已为对应接口加载 WinUSB。设备可能显示为 Tina ADB、Android 或 ADB。接口被占用时，请先退出占用它的客户端。

此方式只传画面，按原比例缩放到 1280 × 960 以内，最高 30 帧/秒。优先使用 H.264，兼容模式使用 JPEG。需要独立扩展桌面或触摸回传，请使用 Windows 完整版。

</details>

<details>
<summary>用手机或平板直接连接</summary>

[DSC 手机版](mobile/README.md) 可直接配对桌面屏。先让手机和屏幕连到同一局域网。Android 支持扫描或输入 IP，iPhone 和 iPad 默认输入 IP。输入屏幕上的六位码后，即可调整亮度、音量、方向和外观，编排卡片、设置轮播和屏保，或升级屏幕固件。可以保存和切换多块桌面屏。云升级需要支持加密更新并已配置单机密钥的基础固件。

- **系统投屏**：支持 Miracast 的 Android 手机可从应用打开系统设备列表，在桌面屏确认连接。桌面客户端的「副屏」页也可以打开接收页。
- **DSC 投屏**：新版 Android 客户端配合适配固件提供自动、清晰、流畅和兼容四档。Android 12L 及以上按画面比例适配，长边最高 2048 像素。Android 8 及以上可授权本次整屏投屏的触摸反控；iPhone 和 iPad 只分享画面。

</details>

## 桌面布局与实时预览

在「我的屏幕 → 布局」选「多卡」，拖动卡片或用上下箭头排序。横屏每页最多四张小卡，整行占两格，整页独占一页，竖屏自动改为单列。选中要先看的那一页，点「应用布局」，再点「同步到设备」。点「查看实机」可以对照屏幕当前的主页；屏幕进入详情或设置时，返回主页后会继续刷新。

屏幕上也能直接调整：长按卡片约半秒，出现边框后松手切换尺寸，拖到同页另一张卡上松手交换位置。左右滑动翻页，轻点打开详情。点顶栏的「通知」或「控制中心」，或从屏幕顶部左半边、右半边分别下拉。通知中心保留本次开机最近 32 条记录。勿扰模式下普通通知只记入列表，闹钟和定时器照常提醒。

<details>
<summary>电脑性能与设备状态有什么区别？</summary>

「电脑性能」用一页显示配对电脑的 CPU、GPU、内存、磁盘和网速。「设备状态」显示屏幕自身的负载。

点击「电脑性能」可查看最近的负载曲线、频率和温度。Windows 版按设备提供的传感器显示风扇转速、显卡功耗、显存等数据。macOS 和 Linux 版可读取处理器型号、运行时间与系统盘用量。Linux 还会尝试读取 CPU 频率和温度。没有转速读数时，左下区域改为磁盘读写或系统概况。在「卡片 → 电脑性能」中可以调整这个区域、隐藏型号或关闭磁盘容量显示。

打开卡片，点上方指标或底部标签可查看最近 30 次采样的趋势、平均值和峰值。新版屏幕按实际采样间隔绘图。DSC 在托盘运行即可；卡片可见时约每秒推送一次，进入屏保后暂停，停用卡片后停止发送。超过 9 秒没有新数据时，屏幕会显示等待连接。

</details>

## 软件更新

在「设置 → 应用设置 → 软件更新」选择正式版或含预览版。DSC 在托盘中也会检查更新，默认自动下载。网络较慢时可以选择「国内加速」；选择「仅直连」会绕过第三方加速服务。修改后点击「保存应用设置」。

有新版本时，设置入口会出现提示点。Windows 完整版只接收带副屏组件的完整包。已验证签名的更新可以在应用内安装；手动安装版请打开下载文件夹运行对应安装包。详见[校验和签名说明](docs/RELEASE.md#软件更新)。

手动校验安装包时，Windows 完整版对照同名的 `.sha256` 文件，其他版本对照本次发布的 `SHA256SUMS`。

## 屏幕固件

连接已配对的屏幕，打开「设备工具 → 固件管理」，点击「检查更新」。新安装默认使用 DSC 官方稳定版。已有自定义更新源或已关闭固件检查的用户，可以在「更新源」中切换。

参加内测时，选择「DSC 官方 → 内测版」并保存，再输入与当前屏幕更新编号对应的授权码。授权码仅在本次页面中使用。下载后需单独确认安装，更新桌面软件不会改写屏幕固件。

## 自定义卡片与扩展

公开仓库包含[桌面客户端](desktop)、[手机客户端](mobile)、[内置卡片](cards)和[卡片 SDK](docs/CARD-SDK.md)。设备核心固件单独发布。

- **自己写**：复制 [hello-desk](examples/hello-desk)，修改卡片 ID、名称和 Lua 脚本。在仓库根目录运行 `python tools/pack_card.py examples/hello-desk --output dist/hello.zip`，再在客户端导入并同步。
- **用 AI 辅助**：打开「设置 → MCP 与 Skill」，将 MCP 启动配置添加到 AI 客户端，并参考[卡片设计 Skill](skills/dsc-card-design)。先用示例数据预览，再启用卡片、同步到屏幕。
- **参考实现**：[时钟](cards/clock) · [天气](cards/weather) · [便签](cards/notes) · [设备状态](cards/system) · [电脑性能](cards/pc-monitor) · [AI 用量](cards/ai-usage) · [3D 打印机](cards/printers) · [桌面扩展](examples/extensions) · [协议](protocol)

## 开发

使用 Node.js 22、Rust stable（至少 1.92）与 [Tauri 2 系统依赖](https://v2.tauri.app/start/prerequisites/)。Windows 需要 MSVC 和 WebView2，macOS 需要 Xcode 命令行工具，Linux 需要 WebKitGTK 4.1、AppIndicator 和 D-Bus 开发包。Linux 保存凭据需可用的 Secret Service。

~~~sh
cd desktop
npm ci
npm run tauri:dev
~~~

只预览前端运行 `npm run dev`。构建前端运行 `npm run build`。进入 `desktop/src-tauri` 后运行 `cargo test --locked --lib`。安装包命令见 [发布流程](docs/RELEASE.md)。

## 发布范围

上位机及本仓库自有卡片、设计规范和工具使用 [MIT](LICENSE)，第三方组件见 [许可说明](THIRD-PARTY-NOTICES.md)。设备核心固件、启动程序、生产密钥、虚拟显示驱动和原生副屏发送组件独立管理。源码构建可管理设备和卡片，电脑桌面串流需要另配 Windows 发送组件。无该组件时，可导入最长 15 秒的标准单声道 PCM WAV（24 kHz，16 位）。
