# DSC 卡片 SDK v1

卡片以 `manifest.json` 描述信息和权限，入口为 `card.lua`，可选 `modules/` 目录。上位机负责编辑、预览和同步，实体屏独立运行卡片，响应触摸与滚轮。

## 从示例开始

两个示例都声明 `preview` 和 `detail`，默认使用 `dscDensity: "detailed"`。小卡概括当前状态，详情保留同一对象并提供操作。通过 `ctx.surface` 选界面，通过 `ctx.settings.dscDensity` 选信息量。按精简、标准、详细三档分别检查这两个界面；保留用户选择和原有事件。具体尺寸、布局和验收要求见 [卡片规范](../protocol/card-kit.md)。

长列表、滑动手势及自定义主题见 [主页与连续滚动](DESK-FLOW.md)。

开发带滚轮、触屏和详情页的卡片，可直接用 [DSC UI 组件与卡片服务](CARD-SERVICES.md) 和 `examples/ui-starter/`。用 `python tools/pack_card.py examples/ui-starter --with-ui --output dist/ui-starter.t113card.zip` 打包，或复制 `protocol/card-ui.lua` 到自己的 `modules/ui.lua`。

复制 `examples/hello-desk/`，修改卡片 ID、名称和 Lua，再打包：

```powershell
python tools/pack_card.py examples/hello-desk --output dist/hello-desk.card.zip
```

在 Tauri 上位机的卡片管理中导入 ZIP，或者在界面工坊编辑后保存。连接设备后同步。这个示例只依赖本机时钟和状态存储，不需要网络或电脑。

Manifest 的机器可读规范在 `protocol/card.schema.json`，完整接口在 `protocol/types.ts`。ID 使用 2–48 个小写英文字母、数字和短横线，首字符必须是字母。入口固定为 `card.lua`。版本号由作者管理。

## 一个卡片用多个 Lua 文件

[今日进度](../examples/modular-day)把数据、配色、小卡片和详情分开。入口 `card.lua` 只负责组装：

```lua
local day = require("day")                 -- modules/day.lua
local preview = require("views.preview")   -- modules/views/preview.lua
local detail = require("views.detail")     -- modules/views/detail.lua
return {
  render = function(ctx)
    local view = ctx.surface == "detail" and detail or preview
    return view(ctx, day(ctx.now))
  end
}
```

在「卡片 → 卡片编辑器 → Lua」中新建模块，名称填 `views.detail`。文件选择器会显示路径。各模块可相互引用，建议返回函数或表。一次调用中相同模块只执行一次，跨调用的持久数据仍通过卡片状态保存。`require` 只识别包内声明过的模块，不能读磁盘、装系统库或循环依赖。

```sh
python tools/pack_card.py examples/modular-day --output dist/modular-day.t113card.zip
python tools/pack_card.py examples/modular-day --legacy --output dist/modular-day-legacy.zip
```

默认 ZIP 保留 `modules/` 目录，可导出再编辑。`--legacy` 只给需要双文件包的旧上位机。同步时上位机也会把入口和模块合成一段 Lua；设备不需要文件加载权限。请分别预览小卡片和详情再发布。MCP 扩展中的 `card.modules` 使用模块名到源码的映射，见[扩展与侧栏](EXTENSIONS.md)。

每个卡片最多 32 个模块。模块名最多 80 个字符、6 段，以点分隔；每段符合 `[a-z_][a-z0-9_]*`，避开 Windows 保留设备名。源码用 UTF-8。入口、模块和加载代码合计最多 128 KiB。目录内仅放常规 `.lua` 文件，不能使用路径跳转或符号链接。

## 维护内置卡片

打印机卡片的开发入口在 `card-sources/printers/card.lua`。公共绘图、状态处理和各个详情页分别放在 `modules/` 及 `modules/views/`。编辑后运行 `python tools/build_builtin_modules.py` 更新 `cards/printers/card.lua`，打包前用 `python tools/build_builtin_modules.py --check` 检查一致性。统一导航用 `python tools/sync_detail_navigation.py` 更新。

`cards/printers/card.lua` 是提供给安装程序和固件的兼容文件，不要直接编辑。自制卡片请使用上述普通项目目录；内置打印机控制权限只属于原卡片。

## Lua 接口

```lua
return {
  render = function(ctx)
    return {
      width=ctx.width, height=ctx.height, background="#0B1117",
      nodes={
        {id="message", type="text", x=24, y=24,
         width=ctx.width-48, height=80,
         text="你好，桌面。", fontSize=32, color="#E9F0F4"}
      }
    }
  end,
  on_event = function(ctx, event)
    if event.type == "click" then
      return {count=(ctx.state.count or 0)+1}
    end
    return nil
  end
}
```

`render(ctx)` 必须返回场景。`on_event(ctx, event)` 可选，返回新的状态对象；返回 `nil` 表示状态不变。每次执行使用一个新的 Lua VM，不能依靠全局变量跨帧保存数据。需要持久化时声明 `storage.state`，将状态放入返回值，下一次由 `ctx.state` 读取。

`ctx` 包含：

| 字段 | 含义 |
| --- | --- |
| `width`, `height` | 当前卡片画布像素尺寸；网格模式可能小于屏幕尺寸 |
| `now` | 已按设备时区转换的 ISO 时间字符串 |
| `epochSeconds` | UTC Unix 秒 |
| `timeZone` | 设备选择的 IANA 时区名（如 `Asia/Shanghai`、`America/New_York`）或 `UTC`。可选值见 [时区表](../protocol/time-zones.json) 的 `zones` 字段 |
| `timeZoneCity` | 城市的中文显示名。旧版固件没有这个字段时，可显示 `timeZone` |
| `usageTimeOffsets` | 仅提供给有 `ai.usage` 权限的卡片。按统计时区列出当前时间前后 400 天的偏移变化，格式为交替排列的 UTC Unix 分钟数和新偏移分钟数（东为正）。第一对为窗口起点有效的规则 |
| `theme`, `locale` | `dark` / `light` 与界面语言 |
| `settings` | Manifest 中设置的当前值 |
| `state` | 此卡片上次返回的本地状态 |
| `data` | 根据卡片权限过滤的数据快照 |
| `focused` | 当前卡片是否接收交互 |
| `surface` | `preview` 首页小卡、`detail` 内部详情；不要把屏幕分辨率当作页面类型 |
| `actionFocus` | 当前滚轮选中的动作序号，从 0 开始；可绘制选中边框 |

**竖屏排版。** 首页预览由宿主按卡片原比例绘制；进入详情后，`ctx.width`、`ctx.height` 是用户面对画面时的逻辑尺寸。这块屏的横屏是 2048×1536，竖屏是 1536×2048。卡片不用自行读取重力或旋转触点。用 `ctx.height > ctx.width` 选择竖排布局，节点和 `actions` 共用位置和大小；图标用单一比例，避免横纵分别缩放。内置卡片中的 `portrait_page` 把横排内容分组重排，顶部返回和底部分栏保持固定。新增分栏时，可运行 `python device/tests/portrait_layout.py <本机原生运行时路径>`，检查左右两个竖屏方向的触摸和返回。

事件类型为 `rotate`、`click`、`back`、`tick`。旋转事件的 `delta` 是有符号增量。外层桌面未进入卡片时使用滚轮选择卡片，单击进入，长按返回；进入卡片后才把相应事件交给脚本。`tick` 不应反复写入不变状态。

## 首页与详情共用一个卡片核心

新卡片可在 manifest 声明 `"surfaces": ["preview", "detail"]`。两种界面共用数据权限、设置和本地状态，在 `render(ctx)` 内根据 `ctx.surface` 选择布局。当前 AI 用量卡片提供了完整参考：小卡显示总量与输入、输出、缓存构成；详情展示时间范围、每日趋势和来源。旧卡片不声明此字段仍可运行。

触摸热点放在场景的 `actions` 数组中，坐标与 `nodes` 使用同一画布，运行时负责旋转和比例映射：

```lua
actions = {
  { id="period-30", label="30 天", x=24, y=20, width=96, height=44 },
  { id="home", label="返回首页", x=24, y=704, width=120, height=44,
    navigation="home" }
}
```

每场景最多 32 个热点，ID 唯一，矩形必须完全位于画布内。建议在 1024×768 逻辑稿中保留至少 44 像素高的点击区域。首页点击卡片空白处进入详情；点击小卡内部热点直接执行对应动作。详情中的滚轮依热点排列顺序选中，短按执行，长按返回。无热点的旧卡片继续接收原有事件。

普通热点触发 `on_event(ctx, {type="action", id="period-30"})`，由脚本返回新状态。`navigation="home"` 由运行时完成返回，不要求每张卡片重复编写导航逻辑。不要在 Lua 中轮询触摸硬件或硬编码滚轮专用的点击坐标。

上位机的 `render_card_preview` 命令支持可选参数 `surface: "preview" | "detail"`，可在同一尺寸下分别预览两种布局；省略时保留旧尺寸判定兼容。`dispatch_card_event` 使用详情模式。设备的真实触摸控制器仍需完成 evdev 驱动与接线验证；HTTP 注入触摸事件只验证输入分发、布局和行为。

## 绘制元素

所有节点必须有唯一 `id`、`type`、`x`、`y`。坐标以画布左上角为原点；颜色使用 `#RRGGBB`。

| 类型 | 主要字段 |
| --- | --- |
| `text` | `text`, `width`, `height`, `fontSize`, `color`, `align` |
| `rect` | `width`, `height`, `color`, `radius`, `opacity` |
| `line` | `width`, `height`, `color`, `strokeWidth`；从 `(x,y)` 到 `(x+width,y+height)` |
| `progress` | `width`, `height`, `value`（0–1）, `color`, `background`, `radius` |
| `sparkline` | `width`, `height`, `values`, `color`, `strokeWidth`；自动按数据范围缩放 |
| `bars` | `width`, `height`, `values`（每项 0–1）, `color`, `background` |
| `heatmap` | `width`, `height`, `values`（最多 366 项）, `palette`（5 色）, `startWeekday`（周一 0 至周日 6）, `cellGap` |
| `usage-chart` | `width`, `height`, `series`（最多 6 组）, `variant`（`stacked` / `candles`）, `bucketSize` |

文本 `x/y` 是区域左上角，`align` 是区域内的 `left`、`center` 或 `right`。建议把字体、边距和图形按画布大小缩放。设备使用 FreeType 中文字体；桌面预览使用浏览器字体，两端字形排版可能有少量差异。

选项组可给一个固定 ID 的 `rect` 添加 `motion: "selection"`。运行时以主页底栏相同的阻尼缓动改变它的位置、尺寸和透明度，快速反向选择时保留当前位置与速度。轨道和文字不需要每帧重建；每个场景最多 12 个移动矩形。第一次展示直接落在当前选项，进入详情后再执行选择过渡。

若卡片只通过一个矩形标记滚轮焦点，可将其声明为 `motion: "action-focus"`，并提供画布坐标单位的 `focusInset`（0–64）。旋转时运行时直接将矩形目标设为 `actions[actionFocus]` 的内缩区域，不再为了移动焦点重算整张 Lua 卡片。点击仍正常分发给 `on_event`；依赖焦点改变其他内容的卡片应继续使用普通 `selection`。上位机预览支持相同位置和尺寸过渡，并遵守系统减少动态效果偏好。

热图使用按日期排列的 0–1 数值，`-1` 表示未知、`-2` 表示未来；0 表示已确认无活动，不应拿未知数据补零。`usage-chart.series` 每组有 `label`、`color`、`values`，组长一致且最多 366 天；数值是共用纵轴归一化后的 0–1，`-1` 表示未知。堆叠图各组同日相加不超过 1。蜡烛图按工具／模型分别绘制，从末日向前按 `bucketSize` 将每日用量分桶，取首日、最高、最低、末日；未知日跳过，真实 0 参与。它不是日内 OHLC。两种密集图各由一个 LVGL 对象绘制，避免为每个日期创建控件。

当前 SDK 不执行 HTML、CSS、React 或浏览器 JavaScript，也不提供任意图片、视频和网页嵌入。自定义界面使用本机绘图元素。需要新增组件时可扩展场景协议和两端渲染器。

## 权限与数据源

| 权限 | 对应数据 |
| --- | --- |
| `clock` | 时间信息 |
| `ai.usage` | `ctx.data.usage`：请求数、Token 分类、来源金额与时间 |
| `conversations.summary` | `ctx.data.conversations`：标题和授权摘要 |
| `stocks.quote` | `ctx.data.stocks`：行情、交易时间及缓存状态 |
| `audio.level` | `ctx.data.audio`：可用状态、RMS、峰值、频带 |
| `system.info` | `ctx.data.system`：设备 CPU、内存、温度等 |
| `storage.state` | 卡片自己的持久状态 |

没有数据时显示待配置或未知，不能把缺失值当作真实 0。`freshness` 为 `current`、`cached`、`unconfigured` 或 `error`。时间字段明确记录源数据时间和采集时间，不能把缓存显示成实时数据。`data.demo == true` 时必须在卡片可见位置标注“演示数据”。

AI Token 统计与账户余额不是同一数据。上位机参考 CC Switch 的统计口径读取本地 SQLite，并同步快照；电脑关机后卡片继续显示已缓存数据，新增的电脑会话无法凭空更新。股票由设备已配置的提供商更新，或显示已同步缓存。拾音器从设备 ALSA 输入采样，不依赖电脑麦克风。

AI 用量的 `windows` 包含今日、7/30/90/365 天；`activityYear` 包含当前自然年 365/366 个日期槽，`history` 包含最近 365 天的日汇总和紧凑工具/模型序列。缺失值用 JSON `null` 表示，Lua 中会成为数组空洞，因此按已知日期长度迭代，不用 `ipairs` 或 `#values` 推断完整日历。`quotas` 仅包含来源、时间、状态和服务返回的额度窗口，不含凭据。新详情页可通过本地动作状态切换分区/时间范围，运行时用轻量内容过渡保留固定页眉与导航。

API Key、配对令牌、文件系统和任意网络访问不向 Lua 开放。增加外部数据源应在设备原生 provider 或上位机适配器中完成，再以稳定字段提供给卡片。

## 运行限制

整包 Lua 源码不超过 128 KiB；每次 Lua 调用最多 4 MiB 分配和约 20 万条 Lua 指令；场景最多 256 个节点，每个图表最多 512 个样本；持久状态不超过 64 KiB。`refreshMs` 最小 33 ms，实际还受设备全局 FPS 上限约束。

只允许基础库、`math`、`string`、`table`、`utf8` 的安全部分。无 `io`、`os`、`package`、`debug`、任意 `require`、`dofile`、`loadfile`、`load`。为了确保预算错误能终止调用，不提供 `pcall`、`xpcall` 和协程。不要用无限循环模拟计时器。

`string.find`、`match`、`gmatch`、`gsub` 在 v1 中只接受字面量搜索模式，输入最多 64 KiB、模式最多 256 字节；不接受 `^$()%.[]*+-?` 等模式元字符。`find` 第四参数为真时可按纯文本搜索这些字符。`gsub("T", " ")` 这类普通替换可以使用。这是为了防止 C 层的模式回溯绕过 Lua 指令预算。

保留渲染函数为纯函数：同一输入应生成同一场景。不要把全量历史、原始音频、密钥或大块数据放入状态。使用 `utf8.offset` 截断中文，避免按字节截断产生非法 UTF-8。

## 预览与校验

设备运行时可以在电脑上编译成模拟器，用同一份原生代码渲染：

```sh
t113-desk --cards cards --state /tmp/desk-preview --scene clock --width 1024 --height 768
t113-desk --cards cards --state /tmp/desk-preview --render ai-usage --output ai.ppm --snapshot protocol/demo-snapshot.json --font assets/fonts/NotoSansCJKsc-Regular.otf
```

第一条输出真实 Lua 场景 JSON；第二条生成 LVGL 像素结果。示例快照仅为演示。上位机正常启动默认不加载它。

## 卡片设置与诊断

[卡片个性化与性能读数](card-performance.md)：小卡与详情预览、指标排序、背景图片、图表样式及逐卡实机采样。
