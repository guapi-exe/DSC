# macOS 与 Linux 副屏：安装、授权与打包

GitHub 桌面工作流从本仓库的 `tools/streaming/` 编译发送器。Apple 芯片、Intel 和 Linux x64 分别使用本机编译器与依赖。三个目标都不需要配置 `DSC_STREAMING_RUNTIMES`。若构建、签名或成品检查失败，该目标不会上传安装包。

## 第一次连接

1. 先在 DSC 中配对桌面屏。首次初始化副屏通道或使用 USB 传输时，将数据线接到设备 DATA 口。发送器只连接已核对身份的设备；曾经配对的 Wi-Fi 通道可以在 USB 不可用时复用。
2. 在副屏页选择要共享的显示器。只有能确认身份的独立扩展屏才提供自动连接。镜像和需要系统选屏的模式手动开始。屏幕断开或用户取消授权时，不会切换到另一块显示器。
3. 按需开启触控回传或系统声音。触控需要额外的系统授权或桌面支持。声音来自电脑播放输出，不读取麦克风。
4. 在系统的共享菜单结束共享后，DSC 会暂停这块屏的自动重连。如需继续，在「副屏」页重新开始。其他屏幕和网络短暂中断时的重试不受影响。

### macOS 13 及以上

- **USB**：如电脑没有 ADB，安装 [Android SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools)，或使用 `brew install --cask android-platform-tools`。支持 `/opt/homebrew/bin/adb`、`/usr/local/bin/adb`、用户的 `~/platform-tools/adb`、`~/Library/Android/sdk/platform-tools/adb` 和绝对路径的 `ANDROID_HOME/platform-tools/adb`。若从 Finder 启动，终端设置的环境变量可能不可见。安装后重新检测。
- **画面和声音**：在「系统设置 → 隐私与安全性 → 屏幕录制」或「屏幕与系统音频录制」允许系统提示的 DSC 项。需要触控回传时，停止共享，在副屏页点「授权触控」，再在「辅助功能」中允许系统列出的 DSC 项。返回应用后点「重新检测」，确认「触控回传」开关已出现，再自行开启。根据系统提示退出重开应用后再连接。仅检查显示器列表不会请求权限。
- **扩展屏**：可用已有独立显示器。仅在系统提供所需运行时能力时，界面才提供「新建临时扩展屏」。该选项使用未公开的系统显示类，仅在手动选择时尝试，系统更新可能使它失效。无法确认新屏独立、非主屏且未镜像时会停止；可改选已有独立显示器。关闭会话时释放新屏。

### Linux x64

建议优先使用 `apt install ./安装包文件名.deb` 自动安装依赖。AppImage 也自带发送器和编解码器，但需要当前桌面的采集、输入和音频服务。Ubuntu 24.04 可用：

```sh
sudo apt install adb python3 python3-gi python3-gst-1.0 \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-x gstreamer1.0-pipewire \
  x11-xserver-utils libx11-6 libxrandr2 libxtst6 libpulse0 pulseaudio-utils xdg-desktop-portal
```

- Wayland 使用当前桌面的 ScreenCast 与 PipeWire，触控需要 RemoteDesktop 门户。请确认安装并运行桌面对应的门户后端。只有门户声明支持虚拟源才可尝试创建；最终由系统选屏窗口确认。
- X11 通过 XRandR 枚举输出，触控通过 XTEST。新建虚拟显示器需要 XRandR 1.5、可用帧缓冲空间和支持独立逻辑显示器的窗口管理器。系统输出监听需要 PulseAudio 或 PipeWire 的 Pulse 兼容服务、`parec`。
- 解压官方 Platform-Tools 的用户可将可执行文件放在 `~/platform-tools/adb`。USB 权限不足时检查发行版的 udev 规则、用户组和数据线，修正后重新登录、插接并检测。桌面程序应以普通用户运行。

## 原画、静态小字与硬件编码

选择「原画」后，若桌面屏也确认使用 2048×1536 且支持 24 位全彩，画面静止约 0.32 秒后，发送器会尝试用视频转换前的 BGR 像素补清细字和色边。自动编码和原画高画质模式均可使用，沿用现有视频连接，不会切换到已停用的独立无损模式。缩放、留黑边和源本身的分辨率仍会影响细节。

- 仅在 0° 或 180°、屏上键盘关闭时回填。先压缩并核对预算，再向隐藏画面逐段发送；整张收到确认才显示。画面变化、键盘打开或暂存超过 1.25 秒时放弃本次回填，发送新关键帧。静止时仍有连接心跳，输入授权和超时检查继续生效。
- Wi-Fi 单段不超过 24 KiB、总量不超过 768 KiB；USB 分别为 48 KiB 和 1.5 MiB。照片、持续动画、16 位屏或不符合条件的档位继续使用视频。Linux 在兼容的原画连接上保留 BGR 帧，静止时过滤重复帧；运动时主机进程间传输量比 I420 更大。
- macOS 尝试 VideoToolbox H.265 或 H.264。Linux 在当前编解码库和设备支持时尝试 NVIDIA NVENC H.265/H.264 或 Intel Quick Sync H.264。系统权限、驱动、硬件和实际分辨率都可能影响结果。H.265 无法工作时重新协商 H.264；H.264 硬件编码失败时回退软件 x264。

**实机检查**：显示纯色背景的细小彩字，静止后观察颜色边缘；拖动窗口、打开屏上键盘，再静置两秒后直接拖动。核对画面恢复时没有旧帧闪回或首次拖动中断。分别复测 USB、Wi-Fi、180° 和非原画档位；硬件编码器能否工作以目标主机实际连接为准。

## 从源码制作包含副屏的安装包

在全新的打包检出中运行，根目录放置的编译中间产物不应提交。使用 CPython 3.11 和与目标一致的主机，另安装[桌面构建依赖](RELEASE.md)。Mac 需 Xcode；Linux 构建还需要 `libpulse-dev`，测试需要 `xvfb xauth gstreamer1.0-tools`。

```sh
# 按本机选择 darwin-aarch64、darwin-x86_64 或 linux-x86_64
platform=linux-x86_64
bash scripts/build-unix-streaming.sh "$platform"
# 接着按 RELEASE.md 在 desktop/ 中执行对应平台的 Tauri 打包命令。
# 回到仓库根目录后检查实际成品：
python -B scripts/verify-unix-streaming.py installers --platform "$platform"
```

- 构建脚本使用临时 Python 环境运行离线协议测试，编译帮助程序，生成 `.build/streaming-<平台>/` 和清单，随后为当前打包检出更新 Tauri 的资源映射。Mac 使用独立的 libpython 和兼容 macOS 13 的预编译库；Linux 系统采集助手使用 `/usr/bin/python3 -I -B`。固件、Windows 驱动、配对数据和 SDK 工具都不是构建输入。
- Mac 稳定标签沿用 [Developer ID 签名](PLATFORM-SIGNING.md)，先为内嵌可执行文件、Python 扩展与动态库签名，重新记录启动文件摘要，再签名并公证整个应用。测试构建不会读取发行签名密钥。
- Linux 使用 `/usr/libexec/DSC/streaming` 隔离发送器，避免 AppImage 打包工具改写嵌入式解释器。应用资源中的入口通过相对路径执行发送器，安装目录和挂载点都不依赖当前工作目录。
- 产物检查在上传前运行：测试 `.app`、只读挂载的 DMG、已启用的更新归档，或解出的 Deb 和 AppImage。验证可执行权限、处理器架构、启动文件摘要、视频转换、LZ4 原始块往返与离线 RPC。Linux 额外验证 PipeWire 插件、Xvfb 枚举与 I420、BGR 两种采集路径。真实屏幕、门户授权、USB、触控和音频仍需按[实物验收步骤](STREAMING.md)确认。
