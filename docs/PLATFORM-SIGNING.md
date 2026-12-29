# Android 与 macOS 发布签名

只有推送无后缀版本标签（如 `v1.0.0`）才走正式分发。先在仓库 **Settings → Secrets and variables → Actions** 填好下表，保护 `v*` 标签和发布工作流。两个 macOS 架构、Windows、Linux、Android 全部成功后，发布任务才会写 GitHub Release。首次配置请先在 `main` 运行下面的签名演练；推正式标签会公开发布。

| 构建 | Android | macOS |
| --- | --- | --- |
| main / 普通手动测试 | `mobile.yml` 构建 `.preview`，应用名“DSC 测试版”，调试证书 | 两种架构各自生成测试安装包，不使用 Developer ID |
| 带后缀标签 | 仅 Actions 测试产物，APK 不进 Release | 预发布 DMG，不使用 Developer ID，不作已公证分发 |
| 手动签名演练 | 验证安装证书与通用 APK，不上传 | 两种架构真实送 Apple 公证，只保留检查结果 |
| 正式标签 | 安装证书签名，三架构通用 APK，加入 SHA256SUMS | Developer ID Application、强化运行时、时间戳、应用与 DMG 公证、Gatekeeper 校验 |

## 发版前先跑一遍签名

1. 将工作流合入受保护的 `main`，在 **Actions → DSC signing check → Run workflow** 选择 `main`，输入待验证的版本号（例如 `v1.0.0`）。此时不必也不应创建标签。
2. `plan` 先做版本检查。Android 测试、构建、签名、核对证书及包名。Apple 芯片与 Intel 机器分别构建、签名，**实际将应用和 DMG 交给 Apple 公证**，检查票据、Gatekeeper 和发布包结构。任意一项失败请先查对应作业的日志。其他分支会跳过检查，跳过不能作为通过依据。
3. 仅当同一提交的 `plan`、`android` 和两项 `Verify darwin-*` 都是绿色，再按发布流程打标签。演练只有仓库读取权限，不创建标签或 Release，不上传安装包。正式发布会重新构建并验签，演练不会占用应用商店版本号。

## Android：直接安装的 APK

已发布过同包名时应延续原分发密钥。全新项目在受控机器的仓库外生成一次，交互输入口令，离线保留至少一份备份。不要把口令写进命令历史。

```sh
keytool -genkeypair -keystore dsc-release.p12 -storetype PKCS12 -alias dsc -keyalg RSA -keysize 3072 -validity 10950
keytool -list -v -keystore dsc-release.p12 -alias dsc
```

| 类型 | 名称 | 填写内容 |
| --- | --- | --- |
| Secret | `DSC_ANDROID_KEYSTORE_BASE64` | 上述密钥库文件的单行 Base64；只包含发行别名，勿提交到 Git |
| Secret | `DSC_ANDROID_STORE_PASSWORD` | 密钥库口令 |
| Secret | `DSC_ANDROID_KEY_ALIAS` | 示例为 `dsc` |
| Secret | `DSC_ANDROID_KEY_PASSWORD` | 密钥口令；同一口令也需填写 |
| Variable | `DSC_ANDROID_CERT_SHA256` | `keytool -list -v` 的**证书** SHA-256 指纹，允许冒号分隔，不是 APK 或密钥库文件的哈希 |

在 macOS 可用 `base64 < dsc-release.p12 | tr -d '\n' | pbcopy` 复制；Windows PowerShell 可用 `[Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path .\dsc-release.p12).Path)) | Set-Clipboard`。贴到 Secrets 后清空剪贴板，不要放进项目文件。Apple 证书与 API 私钥也按文件字节编码。

`versionCode = 1 + 主版本 × 1000000 + 次版本 × 1000 + 补丁号`，后两段各 0—999，结果须大于旧测试号 3 且不超过 2100000000。正式包固定为 `top.mcschematic.dsc_mobile`。旧调试签名已占用这个包名时，先保留所需配置再卸载旧包，重新配对；新测试版可以与正式版并存。调试密钥因构建机器而异。此流程适用于直接分发 APK，未代替 Play App Signing 或 AAB 上传签名。

在仓库根目录复现（JDK 21，Android SDK 36 / Build Tools 36.0.0，Flutter 3.44.2，Node 22；先设 `ANDROID_HOME`、`JAVA_HOME` 和上述环境变量）：

```sh
export GITHUB_REF_NAME=v1.0.0
node scripts/sign-android.mjs version
(cd mobile && flutter pub get --enforce-lockfile && flutter build apk --release --no-pub --build-name 1.0.0 --build-number 1000001)
node scripts/sign-android.mjs sign
"$ANDROID_HOME/build-tools/36.0.0/apksigner" verify --verbose --print-certs artifacts/DSC-1.0.0-android-universal.apk
```

不得设置 `DSC_ANDROID_TEST_BUILD`。`sign` 可选传入 APK 路径和空的产物目录；先验版本、ABI 与 16 KiB 对齐，再在临时目录签名并检查 v2/v3 签名、证书指纹和产物。如果输入包不符合要求、指纹不对或同名产物存在，会中止。

## macOS：站外分发

开发者团队在 Apple Developer 创建 **Developer ID Application** 证书，从签发请求所在 Mac 的钥匙串把证书及配套私钥一起导出为加密 `.p12`。用 `security find-identity -v -p codesigning` 复制完整签名身份。在 App Store Connect 的“用户和访问 → 集成”创建允许公证的团队 API 密钥，保存只能下载一次的 `.p8`，记录 Key ID 和 Issuer ID。

| 类型 | 名称 | 填写内容 |
| --- | --- | --- |
| Secret | `APPLE_CERTIFICATE` | 含私钥的 `.p12` 的单行 Base64 |
| Secret | `APPLE_CERTIFICATE_PASSWORD` | `.p12` 导出口令 |
| Secret | `APPLE_API_KEY` | 团队 API Key ID（10 位） |
| Secret | `APPLE_API_ISSUER` | Issuer ID（UUID） |
| Secret | `APPLE_API_PRIVATE_KEY_BASE64` | `AuthKey_….p8` 文件的单行 Base64 |
| Variable | `APPLE_SIGNING_IDENTITY` | 形如 `Developer ID Application: 公司名 (ABCDEFGHIJ)`，不带引号 |
| Variable | `APPLE_TEAM_ID` | 与证书一致的团队 ID，例如 `ABCDEFGHIJ` |

1. 两个 macOS 任务先在各自架构用 `tauri build --ci --no-bundle -- --locked` 编译。Apple 凭据只在下一步签名时注入。
2. `node scripts/sign-macos.mjs` 在临时钥匙串导入证书，Tauri 为 `io.t113.desk` 应用启用强化运行时、签名、公证并附加票据。先验应用，再单独给 DMG 签名、提交公证并附加票据。脚本最终恢复原钥匙串搜索列表，删除临时钥匙串及材料。建议使用一次性 macOS runner。
3. 首次公证可能耗时较长。超时先查 Apple 提交记录，记录中有拒绝项可使用 `xcrun notarytool log <提交ID> --key <p8路径> --key-id <KeyID> --issuer <IssuerID>`。不要跳过校验发布。
4. 下载发布页的两套包，分别在 Intel、Apple 芯片的干净 Mac 上打开。核对拖入应用程序后的首启、访问本地网络、屏幕录制授权、从已安装版更新。以下命令可离线检查票据和签名；Gatekeeper 的最终评估还取决于系统策略。

```sh
xcrun stapler validate DSC-1.0.0-darwin-aarch64.dmg
codesign --verify --deep --strict --verbose=2 /Applications/DSC.app
xcrun stapler validate /Applications/DSC.app
spctl --assess --type execute -vv /Applications/DSC.app
```

## 如何复查

在仓库根运行 `node --test scripts/release.test.mjs scripts/platform-signing.test.mjs`。脚本测试覆盖输入检查、拒绝错误签名、分发条件和失败清理。本地用临时证书签名只验证流程；只有正式证书与对应的公证服务都通过，才能把 macOS 包标为已签名并已公证。不要上传证书到源码库、Release 附件或工单。

- [Android：应用签名与安装更新](https://developer.android.com/studio/publish/app-signing) · [apksigner](https://developer.android.com/tools/apksigner)
- [Tauri：macOS 签名](https://v2.tauri.app/distribute/sign/macos/) · [Apple：公证、装订和故障诊断](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)
