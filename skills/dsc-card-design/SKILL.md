---
name: dsc-card-design
description: 为 DSC 的公开 SDK 设计上位机页面、可拼接看板和独立运行的 Lua 卡片。用于编写预览与详情、适配触摸与滚轮、校对双主题和 Token 数据展示。
---

# DSC 页面与卡片

先确定成品运行在 Windows 还是桌面屏。桌面扩展从 examples/extensions 复制看板模板；实体屏从 examples/hello-desk 复制到新的目录，换 ID，在 manifest.json 和 card.lua 中实现。项目中 docs/CARD-SDK.md 与 protocol 下的 schema 定义接口。

## 选择界面

- 上位机沿用 desktop/src/shell.css 和 desktop-v2.css。优先检查目标页旁的组件。已有导航组能容纳的功能放组内标签；一个页面只留一个最主要的操作。表单用行和分隔线，诊断信息放折叠区。
- 实体屏 preview 只展示一个重点并保留宿主标题与底栏空间。detail 提供完整信息与可返回的操作。用 ctx.width、ctx.height 重新排布横竖屏。时钟、AI 用量、设备状态、便签、打印机示例分别在 cards 下。
- 内置卡片的系统权限不因复制代码自动授予。新卡只声明实际使用的公开权限。页面数据从宿主上下文取，空值显示「—」；页面不得索取账号、访问码、签名材料或调用系统命令。

## 视觉和交互

- 色板和尺寸见 [设计参考](references/style.md)。图标用已支持的标准名字，避免用符号模拟按钮或拉伸图形。字号按最终显示尺寸检查。
- 触摸和滚轮触发同一动作。按下、拖动与松手是一次交互，滑动结束后不额外触发点击。面板覆盖原内容，打开前后不改变上方布局。减少动态效果时关闭非必要位移。
- 看板用 examples/extensions/studio-overview.dsc.json，独立卡片扩展用 counter-card.dsc.json。先预览后导入。检查浅色、深色、空数据、离线、长中文标题及关闭后重新进入。公开 SDK 能验证桌面预览，实体屏帧率与触摸要另行实测。
