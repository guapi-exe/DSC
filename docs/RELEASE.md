# 版本发布与更新

## 桌面软件

推送 main 和创建合并请求会编译前端并运行原生测试。发布时从已验证的提交推送单个版本标签。以下仅为示例：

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

### 应用内安装更新

首次发布前，在可信机器用 `npm run tauri -- signer generate -w <仓库外的私钥路径>` 建立升级签名密钥。备份私钥和口令。只在 GitHub 的 Actions 配置里填写：

| 类型 | 名称 | 值 |
|---|---|---|
| Secret | TAURI_SIGNING_PRIVATE_KEY | Tauri 升级私钥文件内容 |
| Secret | TAURI_SIGNING_PRIVATE_KEY_PASSWORD | 对应口令 |
| Variable | TAURI_SIGNING_PUBLIC_KEY | Tauri .pub 文件内容 |

未配置时只发布手动安装包和 SHA256SUMS。缺一侧密钥会中止发版。签名版生成 latest.json；设置页从 GitHub 最新正式版检查更新，确认后验证签名、安装并重启。Linux 应用内安装限 AppImage。未内置公钥的旧版本需手动安装首次签名版。持续使用同一签名密钥。升级签名与 Windows 代码签名、macOS Developer ID 和公证是不同流程；本工作流未附带平台证书。

## 屏幕固件

固件独立于软件发布，打软件标签不会生成或写入固件。配置以下两项 Actions Variables 可给新安装预置公共源；也可以直接在设备工具的固件页设置可信提供方的地址及公钥。

- `DSC_FIRMWARE_CATALOG_URL`：提供方的 HTTPS 目录直链，不含凭据、查询参数和片段。按设备分发时应在本机单独配置该设备的目录，勿将个体地址编入通用安装包。
- `DSC_FIRMWARE_PUBLIC_KEY`：目录验签用 Ed25519 公钥，64 位十六进制。不要放入设备对称密钥或任何私钥。

客户端核验目录签名、有效期、通道和防回放时间，再核验清单与归档的 SHA-256、版本、机型和解包内容。服务端应直接返回文件，下载不跟随重定向。在线核心更新仅接受独立的 DSCENC01 加密增量包，传输上限 8 MiB。下载和验证不会改动屏幕。设备在线、基础版本、保护模式、可用空间匹配后才能暂存，确认激活后由设备完成验签解密。开发机没有配置保护密钥时不能安装生产加密包。设备显示的保护模式描述升级策略，不代表整片存储已加密。
