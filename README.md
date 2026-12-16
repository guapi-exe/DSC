<img src="desktop/src-tauri/icons/128x128.png" width="72" alt="DSC">

# DSC 桌面屏

DSC 是桌面屏的管理软件。通过局域网配对设备，预览、编排和同步卡片，设置屏幕方向、亮度、时钟、便签和打印机，查看 AI 用量并管理固件。

[下载安装包](https://github.com/guapi-exe/DSC/releases) · [卡片开发](docs/CARD-SDK.md) · [打印机接入](docs/PRINTER-SETUP.md) · [构建与更新](docs/RELEASE.md)

## 第一次使用

1. 根据操作系统选择 Windows x64 安装程序、macOS Apple 芯片或 Intel 磁盘映像、Linux x64 AppImage 或 deb。Windows 完整版使用同名的 `.sha256` 文件校验，其他安装包对照本版 `SHA256SUMS`。
2. 从托盘或菜单栏打开 DSC，让电脑和屏幕连接同一局域网。在设备列表中选择屏幕，输入屏上显示的六位配对码。
3. 在「我的屏幕」中选卡片和显示选项，点击「同步到设备」。开机登录与托盘行为可在「设置」中修改。Windows 安装时注册当前用户登录项；macOS 和 Linux 首次运行正式版时注册。系统不提供托盘时直接打开窗口。

## 软件更新

在「设置 → 应用设置 → 软件更新」选择正式版或含预览版。DSC 在托盘中也会检查更新，默认自动下载。网络较慢时可以选择「国内加速」；选择「仅直连」会绕过第三方加速服务。修改后点击「保存应用设置」。

有新版本时，设置入口会出现提示点。Windows 完整版只接收带副屏组件的完整包。已验证签名的更新可以在应用内安装；手动安装版请打开下载文件夹运行对应安装包。详见[校验和签名说明](docs/RELEASE.md#软件更新)。

## 屏幕固件

连接已配对的屏幕，打开「设备工具 → 固件管理」，点击「检查更新」。新安装默认使用 DSC 官方稳定版。已有自定义更新源或已关闭固件检查的用户，可以在「更新源」中切换。

参加内测时，选择「DSC 官方 → 内测版」并保存，再输入与当前屏幕更新编号对应的授权码。授权码仅在本次页面中使用。下载后需单独确认安装，更新桌面软件不会改写屏幕固件。

## 开发

使用 Node.js 22、Rust stable（至少 1.92）与 [Tauri 2 系统依赖](https://v2.tauri.app/start/prerequisites/)。Windows 需要 MSVC 和 WebView2，macOS 需要 Xcode 命令行工具，Linux 需要 WebKitGTK 4.1、AppIndicator 和 D-Bus 开发包。Linux 保存凭据需可用的 Secret Service。

~~~sh
cd desktop
npm ci
npm run tauri:dev
~~~

只预览前端运行 `npm run dev`。构建前端运行 `npm run build`。进入 `desktop/src-tauri` 后运行 `cargo test --locked --lib`。安装包命令见 [发布流程](docs/RELEASE.md)。

## 自定义界面

- [cards](cards) 提供时钟、AI 用量、设备状态、便签和打印机。新卡片请使用独立 ID，参考 [示例](examples/hello-desk) 和 [设计 Skill](skills/dsc-card-design)。
- 在仓库根目录运行 `python tools/pack_card.py examples/hello-desk --output dist/hello.zip`，随后在卡片管理中导入并同步。
- 桌面扩展示例位于 [examples/extensions](examples/extensions)，协议与数据样例位于 [protocol](protocol)。

## 发布范围

上位机及本仓库自有卡片、设计规范和工具使用 [MIT](LICENSE)，第三方组件见 [许可说明](THIRD-PARTY-NOTICES.md)。设备核心固件、启动程序、生产密钥、虚拟显示驱动和原生副屏发送组件独立管理。源码构建可管理设备和卡片，电脑桌面串流需要另配 Windows 发送组件。无该组件时，可导入最长 15 秒的标准单声道 PCM WAV（24 kHz，16 位）。
