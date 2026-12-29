# 在已安装的 DSC 中增加入口

打开「设置 → MCP 与 Skill」，复制 MCP 配置给本机 AI 客户端。它会以 `--mcp` 参数启动 DSC，通过标准输入输出调用工具。保留导出的 `DSC_DATA_DIR`（如有），以便两个进程操作同一工作区。使用与桌面窗口相同版本的程序。

## 例：把打印工作台放在打印机下方

[完整示例](../examples/extensions/print-desk.dsc.json)显示时间与屏幕负载。页头可直接打开「打印机」和「设备工具」。页面由看板组件组成，读取的是桌面屏指标，打印机控制仍由原页面处理。

1. 调用 `dsc_capabilities`，查看 `dsc://schemas/extension-package-v1`。可以直接使用示例，或通过 `dsc_template_get` 创建 `desktop.page` 草稿。
2. 把完整包作为 `extension` 传给 `dsc_extension_validate` 和 `dsc_extension_preview`。预览使用样例数据。
3. 用 `dsc_extensions_list` 读当前 `revision`，再调用 `dsc_extension_save`，参数为 `{extension, expectedRevision}`。已有同名项时先读取 `dsc://extensions/{id}` 合并更改。
4. 新建的扩展默认禁用。调用 `dsc_extension_set_enabled`，传入 `id`、`enabled: true` 并把保存后返回的 `revision` 填入 `expectedRevision`。可见窗口通常在两秒内更新，后台窗口再次显示时读取变更。

如果已有页面，只改位置或图标即可。下面是调用 `dsc_sidebar_set` 的参数，用实际修订号替换 `7`：

```json
{
  "id": "print-desk",
  "expectedRevision": 7,
  "sidebar": {
    "after": "printers",
    "label": "打印工作台",
    "icon": "Printer3D",
    "order": 10,
    "shortcuts": ["printers", "device-status"]
  }
}
```

`sidebar` 位于扩展包顶层。`after`、`shortcuts` 使用内置页面 ID；最多三个不同快捷入口。标签 1–16 字，图标和位置见 schema。同一位置先按 `order`（0–255）再按 ID 排序。`dsc_sidebar_reset` 只需 `{id, expectedRevision}`，把页面放回默认扩展分组。可用 `dsc_extension_history` 和 `dsc_extension_restore` 恢复旧版本；发生修订冲突时重新读取再合并。

## 设备卡片

`device.card` 不占上位机侧栏。在 `card.source` 放入口，`card.modules` 放模块名到 Lua 源码的映射，如 `{"style":"return { accent = '#82A5FF' }"}`。入口可调用 `require("style")`。用 `surface: "preview"` 和 `surface: "detail"` 分别预览，再通过卡片库安装、同步。见[卡片 SDK](CARD-SDK.md)。

扩展保存在本机用户数据目录。新增页面不涉及修改 EXE、加载任意网页或执行 Shell。新增原生控件或新的数据权限仍需更新客户端。
