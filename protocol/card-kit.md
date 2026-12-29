# DSC 卡片接口与发布说明

桌面预览、设备小卡和详情使用同一个 Lua 场景协议。新卡先按槽位选信息，再画图。请勿分别按横轴和纵轴把固定尺寸的稿子拉满。

## 如何接入

- 在 manifest 中声明需要的设置。参考 cards/system/manifest.json；脚本中通过 ctx.settings 读取，旧配置可能没有任何新增键。支持本规范的运行时在检测到源码含 DSC. 时加载 protocol/card-kit.lua，原有脚本继续使用旧入口。
- 小卡用 ctx.surface == "preview" 判断。DSC.layout(ctx) 返回 shape、aspect、scale、density 和 palette；DSC.canvas(ctx) 把两条轴按相同倍率换算到真实像素，d.w、d.h 为剩余逻辑空间。按 d.low、d.high、d.wide、d.tall、d.square 分支。面板极窄时优先保留主指标和异常，隐藏低优先级栏目后重新分配空间。
- 数据口径、编辑与服务权限保留在原卡脚本；DSC.bind(id, card) 在渲染前设置 ctx.dscStatus、ctx.dscCaption 并输出 scene.dataStatus。旧主机可使用 if DSC then return DSC.bind(... ) end 和旧版入口双路径；新卡如依赖该库需声明支持的运行时。
- 不要取代其他卡片 ID 来读取数据。主程序按授权构造数据，data.cardStatus 可选。给定的状态只能读到当前卡自己的键。没有键时由卡片按可用字段、更新时间与连接状态判断。未知或缺少的采样不要写成 0。原生事件、特权权限、编辑器和时间服务不依赖脚本刷新周期。

| 值 | 用途 |
| --- | --- |
| loading | 已有配置，正在等待首批数据 |
| ready | 有效数据；保留原本的标题摘要 |
| cached | 使用可读的历史数据，尽量留出采样时间 |
| stale | 已超过本卡的时效阈值 |
| offline | 采集源或连接不可用 |
| error | 有错误，具体异常优先于通用标签 |
| unconfigured | 未连接数据源或未完成首次设置 |

## 双层卡片

一张设备卡片必须交付同一份业务数据的 **小卡（preview）与详情（detail）**，两层分别审查。信息密度按 **精简 / 标准 / 详细** 排列，默认 **详细**；保留用户显式选择。三档调整信息量和层级，不按比例缩小字体，不用三种密度取代两种界面。 通过 `DSC.density(ctx)` 读取当前档位；未使用公共库时也要给出 `detailed` 的回退值。小卡以当前状态为主，详情使用相同对象和范围，提供明细和功能。精简减少辅助信息，不移除告警、主操作及返回。详细在实际可用空间内增加分项，保留用户主动隐藏的字段。

## 显示偏好

| 键 | 约定 |
| --- | --- |
| dscDensity | compact、standard、detailed；默认 detailed（详细）；缺省值回落到详细，不覆盖已保存的选择 |
| dscEvery | auto 或字符串 1、2、5、10、30、60、300（秒）；控制场景刷新，不改变物理刷新率和第三方数据源采集频率 |
| dscStart | last 或本卡支持的页面。仅主动进入时应用，不在每次重绘时跳回。电脑性能为小卡首要指标。 |
| dscAccent | auto、blue、teal、purple、amber、rose、slate；保留用户可识别的异常颜色 |
| dscField1 至 dscField3 | 三个布尔值，默认开；顺序见下表。只影响展示，不删除已保存的数据。 |

| 卡片 | 可选入口或首项 | 字段 1 / 2 / 3 |
| --- | --- | --- |
| printers | fleet、status、camera、ams、control、history、connection | 打印进度 / 打印温度 / 设备信息 |
| pc-monitor | cpu、gpu、memory、network | 显卡负载 / 内存占用 / 网络速率 |
| system | performance、connection、device | 内存占用 / 设备温度 / 运行时长 |
| ai-usage | overview、trends、sources | 今日用量 / 日均用量 / 用量构成 |
| clock | clock、timer、stopwatch、alarms | 日期 / 时区 / 下一次闹钟 |
| notes | all、pinned、tasks、archive | 便签内容 / 完成进度 / 便签数量 |
| weather | forecast、metrics、calendar | 体感温度 / 湿度与风力 / 逐小时预报 |

## 用量数据的精简输入

AI 用量卡在脚本首行声明 `-- dsc-feed: usage-history-v1`。仅当 `ctx.data.usage.history.daily` 是非空数组时，桌面与设备会在送入 Lua 前省去 `usage.daily` 和各个 `usage.windows[]` 的重复 `daily`，周期汇总、分项和原始快照都保留。需要读取这些独立数组的脚本请省略这行声明。旧版脚本、空历史、缺失历史均使用完整输入。

## 数字、图表和反馈

- d.metric(id,x,y,w,h,value,unit,size,color) 尽量传入纯数字字符串和独立单位。数字槽位右对齐，单位使用固定起点。更新同一数值要保留 id；文本编辑、切页、初次显示无需滚动。原始像素尺寸不必乘第二次 scale。
- DSC.trend(d.put,id,x,y,w,h,values,color,opts) 可传入 min、max、x、count、gap、fill、stroke、limit。x 以 [0,1] 表示时间位置；缺测用 false 或指定 count 后留空，超过 gap 的相邻点之间保持空白。每个独立段占用节点，limit 限制段数并优先保留新数据。CPU 百分比固定为 0–100，网络量级较大时先归一化再绘图。DSC.bars、d.meter、d.ring 分别用于柱形、进度条和 0–1 的环形进度。
- 交互采用统一节奏：按下 64 ms、松开 105 ms、选中 115 ms、换卡 211 ms、展开 210 ms、返回 180 ms。跨页和拖动接管按压状态，避免手指离开后残留。秒表和时间服务独立计时。

## 调优与发布

1. 修改源文件。打印机、GitHub、服务器、智能家居和动态卡片从各自的 `card-sources/<id>/` 目录生成，不要直接改生成的长脚本。在工程根目录执行 python tools/build_builtin_modules.py。固件仓修改 kit 或历史记录后另执行 python tools/build_card_kit.py 生成 C 内嵌资源；两条命令追加 --check 可检测过期文件。桌面工程由 Rust 直接嵌入同一份 Lua 和历史记录。
2. 发布前只将已经核准的旧随附脚本（UTF-8，CRLF 统一为 LF）的 SHA-256 和完整旧 manifest 加到 protocol/card-history.json，核对对应版本并复测迁移。不要从已安装的用户目录自动收录。指纹用于识别版本和冲突，不是签名。
3. 更新时保留兼容设置。内置卡的本机切版只供桌面预览，受保护的设备脚本通过固件发布；自定义脚本走正常同步。未知的本地内置卡修改单独保护，可导出后改用新 ID 安装；不会因此获得内置权限。本机历史常规上限每卡 5 份，总计 3 MiB；不自动淘汰受保护副本，空间不足会阻止替换。历史记录只含卡包，不是设备数据备份。
4. 连接已配对的设备，在卡片设置 → 性能查看最近一次场景类型。授权 GET /v1/cards/metrics 返回当前运行周期的逐卡节点数、生成耗时、Lua 分配峰值、刷新频率、采样次数、缓存命中和异常次数。场景耗时不含面板扫描，Lua 堆不含显存，脚本 Hz 不代表动画 FPS。多卡小卡按 48 节点，普通场景最多 256 节点，Lua 堆上限 4 MiB。小卡预览缓存最多保留六份场景（单份不超过 96 KiB，合计不超过 384 KiB）；设置、输入与状态变化可以使其提前失效。

## 内置用量历史的按需读取

内置 AI 用量脚本仅在头两行依次声明 `-- dsc-feed: usage-history-v1` 和 `-- dsc-days: selected-v1` 后，渲染时才可按需取得日记录。`history.daily` 可能是限本次调用使用的函数，按日期闭区间取数，需要跨日比较时额外取前一天：

```lua
local daily = history.daily
if type(daily) == "function" and first then
    daily = daily(iso(first - 1), iso(last))
end
```

旧脚本、非渲染调用与非内置卡仍按原约定接收数据，不保存回调。缓存上限和读数解释见[卡片个性化与性能读数](../docs/card-performance.md)。
