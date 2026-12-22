# 第三方来源与许可

项目自有代码采用 [MIT](LICENSE)。第三方代码、图标和商标遵循各自的许可。

- 桌面客户端使用 Tauri、React、Vite、Lucide、mlua 等组件，具体依赖和版本见 [npm 锁文件](desktop/package-lock.json) 与 [Cargo 锁文件](desktop/src-tauri/Cargo.lock)。
- 使用量适配器为本项目实现，参考 CC Switch 和各工具的记录结构，不要求安装 CC Switch。
- 随应用保留 [whale-on-desk](vendor/whale-on-desk/LICENSE) 与 [Cortico](vendor/cortico-reference/LICENSE) 的 MIT 许可。硬件固件和原生副屏发送组件独立发行。

## 工具品牌标识

数据接入和账户额度列表使用静态 SVG，不从网络加载，也不引入完整图标运行时。
LobeHub Icons static-svg 1.107.0 的选用图标为 MIT，原始包及每个文件的来源和 SHA-256 见 `desktop/src/assets/brands/sources.json`。
Pi、Oh My Pi、Hermes Agent 的标识取自各自项目官方仓库（MIT）；Roo Code 标识来自官方项目（Apache-2.0）。完整许可在 `licenses/tool-icons/`。
这些标识只识别相应工具，项目商标及名称属于各自权利人。

## 时区和地名

[时区表](protocol/time-zones.json) 由 [生成脚本](tools/generate_time_zones.py) 从 IANA tzdb 2026f 提取。中文城市、地区名称和英文搜索词采用 Babel 2.19.0 提供的 Unicode CLDR 数据，见 [Unicode License v3](licenses/unicode-time-zones.txt)。
