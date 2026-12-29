local canvas_api = require("canvas")
local number = canvas_api.number
local clip = canvas_api.clip
local model_api = require("model")
local status = model_api.status
local live = model_api.live
local components_api = require("components")
local panel = components_api.panel
local percent = components_api.percent

local function materials(d,item,state)
    local s,p=status(item),d.p
    local units=live(s) and s.ams or {}
    local page=math.min(#units,math.max(1,number(state.amsPage) or 1))
    local unit=units[page]
    panel(d,"ams-surface")
    if not unit then
        d.icon("ams-icon",488,354,48,"copy",p.muted)
        d.text("ams-empty",48,421,928,50,live(s) and "暂未收到 AMS 数据" or "等待设备连接",27,p.muted,"center")
        return
    end
    d.text("ams-unit",54,170,280,45,"AMS  "..unit.id,29)
    local humidity=number(unit.humidityPercent) and unit.humidityPercent.."%" or number(unit.humidity) and unit.humidity.." 级" or "—"
    d.text("ams-humidity",326,175,358,38,"湿度   "..humidity,21,p.muted,"center")
    if #units>1 then
        d.button("ams-prev",735,168,109,"上一个",nil,page>1)
        d.button("ams-next",859,168,109,"下一个",nil,page<#units)
    end
    for i=1,4 do
        local slot=(unit.slots or {})[i] or {}
        local x,id=52+(i-1)*235,"spool-"..i
        local ink=slot.active and p.green or p.muted
        d.box(id.."-bg",x,241,215,423,p.bg,15)
        d.text(id.."-index",x+19,257,60,35,"0"..i,21,ink)
        if slot.active then d.text(id.."-active",x+73,257,123,35,"使用中",18,ink,"right") end
        d.box(id.."-rim",x+37,319,140,140,p.line,70)
        d.box(id.."-ink",x+39,321,136,136,slot.color or p.rail,68)
        d.box(id.."-hub",x+86,368,42,42,p.bg,21)
        d.text(id.."-name",x+4,486,207,41,slot.empty and "空槽" or clip(slot.material,8,"未识别"),24,p.fg,"center")
        local n=not slot.empty and number(slot.remaining)
        d.text(id.."-remaining",x+9,545,197,36,n and "剩余 "..percent(n) or slot.empty and "" or "余量未知",19,p.muted,"center")
        if n and not d.compact then d.progress(id.."-bar",x+22,612,171,6,math.min(100,n),ink==p.green and p.green or p.fg) end
    end
end

return {
    materials = materials,
}
