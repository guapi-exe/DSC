local navigation_api = require("navigation")
local detail_back = navigation_api.detail_back
local detail_tabs = navigation_api.detail_tabs
local canvas_api = require("canvas")
local sections = canvas_api.sections
local clip = canvas_api.clip
local canvas = canvas_api.canvas
local model_api = require("model")
local status = model_api.status
local live = model_api.live
local visible = model_api.visible
local summary = model_api.summary
local selection = model_api.selection
local has_error = model_api.has_error
local machine_page = model_api.machine_page
local preview = require("views.preview").preview
local components_api = require("components")
local panel = components_api.panel
local empty_fleet = components_api.empty_fleet
local locked = components_api.locked
local machine_header = components_api.machine_header
local single_status = require("views.status").single_status
local control = require("views.control").control
local connection = require("views.connection").connection
local views_fleet_api = require("views.fleet")
local wall = views_fleet_api.wall
local farm_editor = views_fleet_api.farm_editor
local materials = require("views.materials").materials
local media_view = require("views.media").media_view
local logbook = require("views.history").logbook

local function render(ctx)
    local d = canvas(ctx)
    local density=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed"
    d.compact,d.detailed=density=="compact",density=="detailed"
    local p = d.p
    local snapshot, state = ctx.printers or {}, ctx.state or {}
    local items = visible(snapshot,d.small and {} or state)
    ctx.hasDevices = #items > 0
    ctx.wallCount=nil
    if d.small then
        if DSC and DSC.adapt(ctx) then return require("views.preview").adaptive(ctx,snapshot,items) end
        preview(d,snapshot,items)
        return d.finish()
    end
    local item, index = selection(items,state.selected)
    local section = state.section or "fleet"
    local detail=machine_page(section)
    if detail and item and state.selected and item.profile.id~=state.selected then item=nil end
    if detail then ctx.hasDevices=item~=nil end
    local printing, online = summary(items)
    detail_back(d,ctx.theme,"back","home")
    d.text("title",133,15,180,40,"3D 打印机",27)
    local subtitle=#items.." 台设备  ·  "..online.." 台在线"..(d.compact and "" or "  ·  "..printing.." 台打印中")
    local subtitleId,subtitleInk="subtitle",p.muted
    if detail and item then
        d.button("refresh",820,12,176,"刷新状态",{type="refresh",printerId=item.profile.id},not locked(snapshot,item))
    elseif section ~= "connection" then d.button("open-connection",820,12,176,"添加设备",nil,snapshot.available) end
    if detail then
        if item then
            machine_header(d,item,index,#items)
            if section == "status" then single_status(d,ctx,item)
            elseif section=="ams" then materials(d,item,state)
            elseif section=="camera" then media_view(d,item,ctx)
            elseif section=="history" then logbook(d,item,ctx)
            else control(d,ctx,item,snapshot) end
            local error = has_error(snapshot)
            local message
            if item.profile.source == "cloud" then
                local cloud=snapshot.cloud or {}
                error = cloud.blocked
                message = cloud.message
                if not live(status(item)) and (not message or message == "") then message = status(item).message end
            elseif error then
                message = snapshot.error
            elseif not live(status(item)) then
                message = status(item).message
            end
            if snapshot.pendingId==item.profile.id or (item.profile.source=="cloud" and snapshot.cloud and snapshot.cloud.busy) then
                message="等待打印机响应…"
            elseif not message and live(status(item)) then
                local replies={
                    ["Printer reported requested state"]="打印机已确认",
                    ["Command accepted; awaiting printer state"]="等待设备更新状态",
                    ["Command transport accepted; printer outcome unconfirmed"]="已发送，等待设备确认",
                    ["Command sent; outcome unknown; not retried"]="尚未收到设备确认，请刷新状态",
                    ["打印机未允许本次操作，请检查当前任务和权限"]="打印机未允许本次操作，请检查当前任务和权限"}
                message=replies[status(item).message]
            end
            if message and message ~= "" then
                subtitleId,subtitle,subtitleInk="status-message",clip(message,28,""),error and p.red or p.muted
            end
        else
            panel(d,"content-surface")
            d.text("no-active-device",52,302,920,53,state.selected and "请选择在线设备" or "暂无打印机",31,p.fg,"center")
            if state.selected then d.button("return-fleet",429,389,166,"返回总览")
            elseif snapshot.available then d.button("open-connection-empty",429,389,166,"添加设备") end
        end
    elseif section == "connection" then
        connection(d,ctx,snapshot,item,state)
    else
        if #items==0 then empty_fleet(d,snapshot)
        elseif state.managePage then farm_editor(d,items,state)
        else wall(d,snapshot,items,state,ctx) end
        if has_error(snapshot) and #items > 0 then
            subtitleId,subtitle,subtitleInk="fleet-error",clip(snapshot.error,28),p.red
        end
    end
    if subtitleId=="subtitle" and ctx.dscCaption and ctx.dscStatus~="ready" then
        d.text("card-status",316,23,90,26,ctx.dscCaption,16,p.muted)
        d.text(subtitleId,414,23,390,26,subtitle,16,subtitleInk)
    else d.text(subtitleId,316,23,488,26,subtitle,16,subtitleInk) end
    d.footer=true
    detail_tabs(d,ctx.theme,sections,section,"tab-","dock-selection")
    return d.finish()
end

return {
    render = render,
}
