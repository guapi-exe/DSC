local canvas_api = require("canvas")
local kinds = canvas_api.kinds
local page_size = canvas_api.page_size
local clip = canvas_api.clip
local key = canvas_api.key
local model_api = require("model")
local status = model_api.status
local badge = model_api.badge
local page_index = model_api.page_index
local pager = model_api.pager
local confirm_is_current = model_api.confirm_is_current
local has_error = model_api.has_error
local components_api = require("components")
local panel = components_api.panel
local locked = components_api.locked

local function connection(d,ctx,snapshot,item,state)
    local p, candidates = d.p, snapshot.candidates or {}
    local page,pages = page_index(state.discoveryPage,#candidates)
    local show_device = item and (#candidates == 0 or state.connectionDevice)
    ctx.showDevice=show_device
    panel(d,"connection-panel")
    d.text("discovery-heading",28,84,440,44,"设备连接",29)
    d.button("scan",632,82,172,snapshot.scanning and "正在扫描" or "扫描局域网",{type="scan"},snapshot.available and not snapshot.scanning)
    d.button("manual-open",820,82,176,"手动添加",{type="manual.open"},snapshot.available)
    if has_error(snapshot) then
        d.text("discovery-error",52,172,917,38,clip(snapshot.error,40),21,p.red)
    elseif #candidates > 0 and not show_device then
        d.text("discovery-count",52,172,917,38,#candidates.." 台可配对设备",20,p.muted)
    elseif not show_device or snapshot.scanning then
        local msg = "未找到可配对设备"
        if not snapshot.available then msg = "打印机服务不可用"
        elseif snapshot.scanning then msg = "正在查找附近的打印机…" end
        d.text("discovery-empty",52,172,917,38,msg,21,p.muted)
    end
    local scroll=d.canScroll and not show_device and pages>1
    local first,last,top=(page-1)*page_size+1,page*page_size,228
    if scroll then first,last,top=d.window("discovery",223,d.h-406,#candidates,78,0) end
    for i = first,last do
        local candidate = not show_device and candidates[i]
        if candidate then
            local id, y = "pair-"..key(candidate.id), top+(i-first)*(scroll and 78 or 72)
            d.text(id.."-name",52,y+4,351,45,clip(candidate.name,13,kinds[candidate.kind] or "3D 打印机"),24)
            d.text(id.."-address",423,y+8,357,39,clip(candidate.address,18),20,p.muted)
            d.button(id,819,y+3,156,"配对",{type="pair.open",candidateId=candidate.id},snapshot.available)
            d.box(id.."-rule",48,y+62,928,1,p.line)
        end
    end
    if scroll then d.endWindow() end
    if show_device then
        local profile, s = item.profile, status(item)
        local dy=(has_error(snapshot) or snapshot.scanning) and 0 or -80
        d.box("connection-device-rule",52,555,920,1,p.line)
        d.text("connection-device-title",52,261+dy,870,40,"当前设备",22,p.muted)
        d.text("connection-device",52,328+dy,527,48,clip(profile.name,17),29)
        badge(d,"connection-state",618,335+dy,338,s)
        d.text("connection-address",52,401+dy,896,38,clip(profile.address,35),22)
        local message = clip(s.message,39,"")
        if message ~= "" then d.text("connection-message",52,467+dy,919,39,message,22,p.muted) end
        if profile.source == "cloud" then
            d.button("refresh",762,607,213,"刷新状态",{type="refresh",printerId=profile.id},not locked(snapshot,item))
        elseif snapshot.available and confirm_is_current(ctx,item,"remove") then
            d.text("remove-heading",52,613,422,36,"移除此设备及连接凭据？",23,p.red)
            d.button("remove-dismiss",613,607,168,"保留设备")
            d.button("remove-confirm",795,607,180,"确认移除",{type="remove",printerId=profile.id},true,p.red)
        elseif snapshot.available then
            d.button("edit-open",613,607,168,"编辑连接",{type="edit.open",printerId=profile.id})
            d.button("remove-open",795,607,180,"移除设备")
        end
        if #candidates > 0 then d.button("show-discovery",51,607,190,"返回发现列表") end
        return
    end
    if item then d.button("show-connection-device",51,d.h-161,190,"当前设备设置") end
    if not scroll then pager(d,"discovery-page",page,pages) end
end

return {
    connection = connection,
}
