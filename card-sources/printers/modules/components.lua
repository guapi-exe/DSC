local canvas_api = require("canvas")
local kinds = canvas_api.kinds
local number = canvas_api.number
local clip = canvas_api.clip
local key = canvas_api.key
local model_api = require("model")
local status = model_api.status
local live = model_api.live
local badge = model_api.badge
local error_or = model_api.error_or

local body={x=28,y=148,w=968,h=540,gap=16,r=16}
local function panel(d,id)
    d.box(id,body.x,body.y,body.w,d.h-228,d.p.panel,body.r)
end
local function empty_fleet(d,snapshot)
    local p=d.p
    panel(d,"content-surface")
    d.icon("fleet-empty-icon",490,250,44,"network",p.muted)
    d.text("fleet-empty",55,310,914,50,snapshot.available and "添加第一台打印机" or "打印机服务不可用",31,p.fg,"center")
    d.text("fleet-help",52,370,920,34,error_or(snapshot,"扫描局域网或手动添加设备"),20,p.muted,"center")
    if snapshot.available then d.button("open-connection-empty",427,438,170,"添加设备") end
end
local function temp(value)
    value = number(value)
    return value and string.format("%.0f °C",value) or "—"
end
local speeds={"静音","标准","运动","狂暴"}
local fans={{"fanPart","部件"},{"fanAux","辅助"},{"fanChamber","腔体"}}
local alerts={{"sound","有声"},{"silent","静默"},{"off","关闭"}}
local function alert_key(item)
    local pr=item.profile
    return pr.kind=="bambu" and pr.serial and pr.serial~="" and "b-"..pr.serial:sub(1,64):lower() or "l-"..pr.id
end
local function locked(snapshot,item)
    return not snapshot.available or (item.profile.source=="cloud" and (not snapshot.cloud or snapshot.cloud.busy))
        or (snapshot.pendingId and snapshot.pendingId~="")
end
local function metric(s,key) return live(s) and number(s[key]) or nil end
local function percent(n) return n and string.format("%.0f%%",n) or "—" end
local function speed_label(s)
    local level,pct=speeds[metric(s,"speed")],metric(s,"speedPercent")
    if not level then return percent(pct) end
    return pct and (level.."  "..percent(pct)) or level
end
local function job_name(s)
    return live(s) and clip(s.jobName,17,s.state=="idle" and "暂无打印任务" or "暂无任务名称") or "等待打印机上报"
end
local function machine_header(d,item,index,count)
    local p,pr,s=d.p,item.profile,status(item)
    local cloud=pr.source=="cloud"
    d.text("machine-name",28,82,332,49,clip(pr.name,9,"3D 打印机"),32)
    badge(d,"machine",372,90,132,s)
    local via=cloud and "云端" or "局域网"
    local signal=d.detailed and metric(s,"signalDbm")
    d.icon("transport-icon",508,95,22,"wifi",p.muted)
    d.text("transport",536,87,158,38,via..(signal and ("  "..signal.." dBm") or ""),17,p.muted)
    if count>1 then
        d.button("machine-prev",700,82,104,"上一台",nil,index>1)
        d.text("machine-count",804,90,88,32,index.." / "..count,19,p.muted,"center")
        d.button("machine-next",892,82,104,"下一台",nil,index<count)
    elseif not d.compact then
        d.text("transport-kind",784,87,212,38,clip(pr.model or kinds[pr.kind],10),18,p.muted,"right")
    end
end
local function heading(d,id,x,y,icon,label)
    d.icon(id.."-icon",x,y+5,25,icon,d.p.muted)
    d.text(id.."-title",x+35,y,180,36,label,22)
end
local function segment(d,id,x,y,w,label,selected,enabled)
    local p=d.p
    if selected then d.box(id.."-surface",x+3,y+3,w-6,42,d.nav.selected,9) end
    d.text(id.."-label",x+2,y+8,w-4,32,label,19,selected and d.nav.fg or d.nav.muted,"center")
    if enabled then d.action(id,x,y,w,48,label) end
end
local mediaWidth=676

return {
    body = body,
    panel = panel,
    empty_fleet = empty_fleet,
    temp = temp,
    speeds = speeds,
    fans = fans,
    alerts = alerts,
    alert_key = alert_key,
    locked = locked,
    metric = metric,
    percent = percent,
    speed_label = speed_label,
    job_name = job_name,
    machine_header = machine_header,
    heading = heading,
    segment = segment,
    mediaWidth = mediaWidth,
}
