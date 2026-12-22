# 版本发布与更新

## 桌面软件

合并请求会编译前端并运行原生测试。推送 main 或在 main 手动运行 DSC desktop 还会生成四套安装包，保存在 Actions 的 DSC-test-* 产物中 7 天，每套附 SHA256SUMS。送测构建不读取发布签名密钥，不更新 Releases。Windows 产物是管理版，测试电脑副屏请使用另行提供的完整版。

发布时从已验证的提交推送单个版本标签。以下仅为示例：

~~~sh
git tag -a v1.0.0 -m "DSC 1.0.0"
git push origin v1.0.0
~~~

[Actions](../.github/workflows/release.yml) 在临时检出中将版本写入 npm、Cargo、Tauri 配置和锁文件，原生构建四套包，再汇总校验文件，创建 GitHub Release。带后缀的标签如 `v1.0.0-beta.1` 会标为预发布。不要移动已发布标签。仅允许可信维护者创建 v* 标签和修改发布工作流。

| 系统 | 安装包 | 本地构建（在 desktop 目录） |
|---|---|---|
| Windows x64 | NSIS .exe | `npm run tauri -- build --bundles nsis -- --locked` |
| macOS Intel / Apple 芯片 | .dmg | `npm run tauri -- build --bundles app,dmg -- --locked` |
| Linux x64 | .deb、.AppImage | `npm run tauri -- build --bundles deb,appimage -- --locked` |

### 软件更新

打开「设置 → 应用设置 → 软件更新」。启动约 12 秒后首次检查，正常情况下每 6 小时检查一次，失败约 30 分钟后重试。检查和下载由托盘进程执行。关闭自动检查后可手动检查；仅关闭自动下载则只提示版本。

- 正式版默认只接受正式版，预览版默认也接收预发布。检查 GitHub Releases 最近 20 条记录，按语义版本选择高于本机的最新适配包，忽略草稿。切换通道不会降级。
- 「自动」优先直连查询版本，下载依次尝试 GHFast、GHProxy 和 GitHub。「国内加速」优先走 GHProxy，下载失败再试 GHFast、GitHub。「仅直连」只走 GitHub。第三方加速只请求公开 DSC 版本与文件，不转发账号、设备信息或登录令牌。
- Windows 完整版只匹配 `DSC-<版本>-windows-x86_64-full.exe`。构建完整版时单独上传同名追加 `.sha256` 的文件（SHA-256、两个空格、完整文件名），签名版同时上传对应的 `.exe.sig`。标准包使用工作流生成的 SHA256SUMS。
- 下载到应用数据目录的 `updates/`，先验证大小和 SHA-256，再原子写入。未内置公钥或没有签名时，校验值必须来自直连的 GitHub 资产摘要或发布校验文件；无法直连核对就停止。通过校验后需打开文件夹手动安装。已有公钥且发布附签名时，还须匹配本地公钥和签名中的版本，安装前会再次验证。不会在后台重启应用。

### 应用内安装更新

首次发布签名版前，在可信机器用 `npm run tauri -- signer generate -w <仓库外的私钥路径>` 建立升级签名密钥。备份私钥和口令。只在 GitHub 的 Actions 配置里填写：

| 类型 | 名称 | 值 |
|---|---|---|
| Secret | TAURI_SIGNING_PRIVATE_KEY | Tauri 升级私钥文件内容 |
| Secret | TAURI_SIGNING_PRIVATE_KEY_PASSWORD | 对应口令 |
| Variable | TAURI_SIGNING_PUBLIC_KEY | Tauri .pub 文件内容 |

未配置时只发布手动安装包和 SHA256SUMS。缺一侧密钥会中止发版。签名发布仍生成 latest.json。新客户端从同一版本的 Releases 附件读取签名；macOS 使用 .app.tar.gz 和对应签名，手动安装使用 .dmg。Linux 应用内安装限 AppImage。未内置公钥的旧版本需手动安装首次签名版。持续使用同一签名密钥。升级签名与 Windows 代码签名、macOS Developer ID 和公证是不同流程；本工作流未附带平台证书。

## 屏幕固件

固件独立于软件发布，打软件标签不会生成或写入固件。新安装默认选用 DSC 官方稳定版，保留现有自定义源和主动关闭设置。在「设备工具 → 固件管理 → 更新源」切换稳定版或内测版、选择下载域名，亦可关闭或设置自定义源。检查更新由用户发起。

- 默认域名 `dsc.mcschematic.top`，备选 `dsc.mcstool.com`。两者使用同一目录公钥，固定路径 `/v1/firmware/{stable|beta}/catalog.json`。按实际启用的域名选择，客户端不向第二个域名重试授权码。
- 官方源只接受已连接屏幕。更新编号为 SHA-256（UTF-8 字符串 `dsc-firmware-device-v1`、一个 LF、原始设备 ID）的前 32 位小写十六进制字符。请求通过 `X-DSC-Device` 提交编号。它用于匹配固件，不是授权凭据。内测码单独放在 Authorization 请求头中，仅当前固件页面使用，离开页面后重新输入。自定义源不发送这两项。目录与各文件逐次鉴权，下载不跟随重定向。
- 内测授权限制新下载，不会远程停用已安装的固件。板端核心依旧需要对应设备的密钥和厂商签名。

如需随构建预置其他 HTTPS 源，可同时配置以下两项 Actions Variables：

- `DSC_FIRMWARE_CATALOG_URL`：提供方的 HTTPS 目录直链，不含凭据、查询参数和片段。按设备分发时应在本机单独配置该设备的目录，勿将个体地址编入通用安装包。
- `DSC_FIRMWARE_PUBLIC_KEY`：目录验签用 Ed25519 公钥，64 位十六进制。不要放入设备对称密钥或任何私钥。

客户端核验目录签名、有效期、通道和防回放时间，再核验清单与归档的 SHA-256、版本、机型和解包内容。服务端应直接返回文件，下载不跟随重定向。在线核心更新仅接受独立的 DSCENC01 加密增量包，传输上限 8 MiB。下载和验证不会改动屏幕。设备在线、基础版本、保护模式、可用空间匹配后才能暂存，确认激活后由设备完成验签解密。开发机没有配置保护密钥时不能安装生产加密包。设备显示的保护模式描述升级策略，不代表整片存储已加密。
