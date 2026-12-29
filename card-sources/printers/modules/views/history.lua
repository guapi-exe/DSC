local canvas_api = require("canvas")
local number = canvas_api.number
local clip = canvas_api.clip
local key = canvas_api.key
local duration = require("model").duration
local components_api = require("components")
local panel = components_api.panel
local alert_key = components_api.alert_key
local percent = components_api.percent
local segment = components_api.segment

local function filament(r)
    if number(r.grams) then return string.format("%.1f g",r.grams) end
    if number(r.mm) then return string.format("%.2f m",r.mm/1000) end
    return "—"
end
local function logbook(d,item,ctx)
    local p,state=d.p,ctx.state or {}
    local key=alert_key(item)
    local rows,good={},0
    for _,r in ipairs(ctx.printers.history or {}) do
        if r.key==key then
            rows[#rows+1]=r
            if r.success then good=good+1 end
        end
    end
    local pages=math.max(1,math.ceil(#rows/4))
    local page=math.min(pages,math.max(1,number(state.logPage) or 1))
    panel(d,"log-panel")
    d.text("log-title",53,171,375,40,ctx.printers.saveError and "记录保存失败" or "打印记录   "..#rows,26,ctx.printers.saveError and p.red or p.fg)
    if #rows>0 and not d.compact then d.text("log-ratio",436,173,251,38,"成功率   "..percent(100*good/#rows),21,good==#rows and p.green or p.fg,"right") end
    local scrolling=d.canScroll and pages>1
    if d.detailed and (scrolling or pages==1) then
        local total,known,partial=0,false,false
        for _,r in ipairs(rows) do
            if number(r.elapsed) then total=total+r.elapsed;known=true end
            if r.partial or not number(r.elapsed) then partial=true end
        end
        if known then d.text("sum-time",696,173,276,38,(partial and "累计 ≥ " or "累计  ")..duration(total),19,p.muted,"right") end
    elseif not scrolling and pages>1 then
        d.button("log-prev",729,164,108,"上一页",nil,page>1)
        d.button("log-next",859,164,108,"下一页",nil,page<pages)
    end
    if #rows==0 then
        d.text("log-empty",55,357,914,44,"还没有打印记录",24,p.muted,"center")
    else
        for i,label in ipairs({"完成时间","任务","耗时","耗材","结果"}) do
            if i~=4 or not d.compact then d.text("log-heading-"..i,({53,224,d.compact and 644 or 504,724,871})[i],225,120,29,label,18,p.muted) end
        end
    end
    local pitch=d.tall and 90 or 74
    local first,last,top=(page-1)*4+1,page*4,266
    if scrolling then
        local token=0;for i=1,#key do token=(token*31+key:byte(i))%2147483647 end
        first,last,top=d.window("log-"..token,266,d.h-464,#rows,pitch,0,math.ceil((d.h-464)/pitch)+5)
    end
    for i=first,last do
        local r=rows[i]
        if r then
            local id,y="log-"..i,top+(i-first)*pitch
            d.box(id.."-rule",52,y,920,1,p.rail)
            d.text(id.."-date",53,y+20,167,34,r.date or "—",18,p.muted)
            d.text(id.."-name",224,y+19,d.compact and 407 or 267,36,clip(r.title,d.compact and 19 or 11),20)
            d.text(id.."-duration",d.compact and 644 or 504,y+19,207,36,(r.partial and number(r.elapsed) and "≥ " or "")..duration(r.elapsed),19)
            if not d.compact then d.text(id.."-weight",724,y+19,144,36,filament(r),19) end
            d.text(id.."-result",871,y+19,105,36,r.success and "完成" or "中止",19,r.success and p.green or p.red)
        end
    end
    if scrolling then d.endWindow() end
    local footer=d.h-768
    d.box("log-divider",52,footer+570,920,1,p.line)
    d.icon("cool-icon",54,footer+618,25,"thermometer",p.muted)
    d.text("cool-title",92,footer+610,286,39,"取件提醒",23)
    local t=(state.cool or {})[key] or 0
    d.box("cool-rail",362,footer+606,610,48,p.rail,11)
    for i,v in ipairs({0,30,35,40,45,50}) do segment(d,"cool-"..v,362+(i-1)*101,footer+606,101,v==0 and "关闭" or v.." °C",t==v,true) end
end

return {
    logbook = logbook,
}
