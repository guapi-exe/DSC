---
name: dsc-card-design
description: 为 DSC 的公开 SDK 设计上位机页面、可拼接看板和独立运行的 Lua 卡片。用于编写预览与详情、适配触摸与滚轮、校对双主题和 Token 数据展示。
---

# DSC 页面与卡片

先确定运行位置。`desktop.page` 由上位机展示，`device.card` 安装到卡片库后同步到实体屏。需要屏幕脱离电脑工作的功能选后者。独立 Lua 项目也可复制 examples/hello-desk 到新目录，换 ID，在 manifest.json 和 card.lua 中实现。项目中 docs/CARD-SDK.md 与 protocol 下的 schema 定义接口。

一张设备卡片必须交付同一份业务数据的 **小卡（preview）与详情（detail）**，两层分别审查。信息密度按 **精简 / 标准 / 详细** 排列，默认 **详细**；保留用户显式选择。三档调整信息量和层级，不按比例缩小字体，不用三种密度取代两种界面。 详见[密度和成对验收](references/style.md)。

## 选择界面

- 上位机沿用 desktop/src/shell.css 和 desktop-v2.css。优先检查目标页旁的组件。已有导航组能容纳的功能放组内标签；一个页面只留一个最主要的操作。表单用行和分隔线，诊断信息放折叠区。
- 实体屏 preview 只展示一个重点并保留宿主标题与底栏空间。detail 提供完整信息与可返回的操作。用 ctx.width、ctx.height 重新排布横竖屏。时钟、AI 用量、设备状态、便签、打印机示例分别在 cards 下。
- 内置卡片的系统权限不因复制代码自动授予。新卡只声明实际使用的公开权限。页面数据从宿主上下文取，空值显示「—」；页面不得索取账号、访问码、签名材料或调用系统命令。

## 接入宿主

- 新设置先选归属：当前屏幕、当前电脑或扩展本身。设备设置复用现有分组、共享草稿与顶部同步入口；在 `SettingsFinder.tsx` 同步登记可见标题和搜索词，显示条件与实际控件一致。桌面能力从 `bridge.ts` 和设备能力表判断。
- 使用实时数据的页面区分有效零值、静止、等待确认和掉线。回执过期时撤下旧速率；切换设备时清空上台设备的数据。重新连接只读状态，不重放输入或控制命令。

## 视觉和交互

- 色板和尺寸见 [设计参考](references/style.md)。图标用已支持的标准名字，避免用符号模拟按钮或拉伸图形。字号按最终显示尺寸检查。
- 触摸和滚轮触发同一动作。按下、拖动与松手是一次交互，滑动结束后不额外触发点击。面板覆盖原内容，打开前后不改变上方布局。减少动态效果时关闭非必要位移。
- 在 examples/extensions 中选最接近的 `.dsc.json`：趋势用 `token-stats`，设备指标用 `panel-health`，组合页面用 `studio-overview`，本地时间用 `day-clock`，滚轮与状态用 `counter-card`。通过「扩展中心」导入为草稿，先校验并核对使用范围，再预览。保存、启用和同步是独立动作。检查浅色、深色、空数据、离线、长中文标题及关闭后重新进入。公开 SDK 能验证桌面预览，实体屏帧率与触摸要另行实测。

## 复杂页面与卡片

- 优先复用 `protocol/card-ui.lua`，参考 `examples/ui-starter/` 和 `docs/CARD-SERVICES.md`。用 `--with-ui` 打包；编辑器或 MCP 项目则以 `modules.ui` 内嵌库源码。`ui.new(ctx)` 提供双主题、两种界面和横竖屏坐标；标题、按钮、分页、进度和曲线共用控件。长列表按 [滚动与主题](../../docs/DESK-FLOW.md) 使用 `d.canScroll`、`d.window(key,top,height,rows,pitch,gap,budget)`、`d.endWindow()`，不把对象名塞成标签。标题和操作栏固定，横竖屏分别算列数；列表只画可视行与少量预取行，按真实数据 ID 命名，单场景最多一个窗口。旧固件分页用 `storage.state`、`ui.page`，不要在重新渲染时改状态。内置卡片专用 `ctx.link` 不对导入脚本开放，不要在 Lua 或 manifest 中写令牌、私钥或运行网络请求。
- 长列表实现参考 `examples/scroll-lab`。对同一方向使用 1,000 行离线数据验证末项、返回和滚轮焦点；用 `tools/scroll_report.py` 观察移动与补行的 P95，避免仅凭平均帧率判断。
- 多对象监控用「总览 → 详情」：标签切换视图，主机、房间和活动用可分页的小卡片。保留过滤条件、页码和稳定身份；刷新时避免按实时值重排。返回键先回原列表。年活动图用 `d.calendar`，头像用 `d.avatar`，分页用 `d.pager`。案例见 `docs/CARD-FLEET-DESIGN.md`。
- 列表让名称靠左、单位和读数右对齐。优先用 `d.section`、`d.symbol`、`d.tag`、`d.dot`；图标不拉伸。告警同时给出文字，历史不足两点不画假趋势。采集失败、数据过期时关闭控制热区。
- 预览不分配动作，最多 48 个绘制节点。详情的控制热区建议至少 48 × 48 设计像素，不能和相邻热区相交；触摸与滚轮复用同一动作。分别检查无数据、单项、满页、最后一页、长中文和离线状态。注意 `d.section` 会生成 `-mark`、`-title`、`-caption` 等 ID，避免和其他元素同名。

- 已安装软件增加侧栏入口：用 `desktop.page.sidebar`（扩展包顶层 `sidebar` 字段），通过 MCP `dsc_sidebar_set` 设置位置、标签、图标及快捷入口。先查 `dsc_extensions_list`，以最新 `expectedRevision` 写入。保留原页面内容和启用状态；新建页面需单独启用。示例见 `examples/extensions/print-desk.dsc.json` 和 `docs/EXTENSIONS.md`。
- 复杂卡片以 `card.lua` 组合 `modules/` 下的本地模块，参考 `examples/modular-day/`。MCP 使用 `card.source` 和 `card.modules`，键如 `views.detail`。预览 `surface: preview` 和 `surface: detail`，分别检查明暗两种主题。不要把模块拼回单个手写文件。

## 同一张卡的两层界面

- 默认详细，分别验证精简、标准、详细的小卡与详情，检查窄卡、四卡和明暗模式。桌面可隐藏字段，详情保留关键操作和异常状态。
- 排序、数值、图例与局部强调色以稳定指标 ID 关联，告警色优先。换图、移除背景或调整遮罩时，检查两层文字对比度。
- 展开中返回、收起中重入应从当前位置接续；拖动时冻结数值和趋势，松手后续播。按[采样说明](../../docs/card-performance.md)分开核对 Lua 和共享页面开销。
