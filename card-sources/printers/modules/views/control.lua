local number = require("canvas").number
local model_api = require("model")
local status = model_api.status
local live = model_api.live
local can_control = model_api.can_control
local confirm_is_current = model_api.confirm_is_current
local components_api = require("components")
local speeds = components_api.speeds
local fans = components_api.fans
local alerts = components_api.alerts
local alert_key = components_api.alert_key
local locked = components_api.locked
local metric = components_api.metric
local percent = components_api.percent
local speed_label = components_api.speed_label
local heading = components_api.heading
local segment = components_api.segment
local metrics_api = require("metrics")
local task = metrics_api.task
local fan_rows = metrics_api.fan_rows
local panes = metrics_api.panes

local function peripherals(d,ctx,item,snapshot)
    local p,s=d.p,status(item)
    local can=not locked(snapshot,item)
    heading(d,"lamp",562,172,"sun","机箱照明")
    local known=live(s) and type(s.lightOn)=="boolean"
    local light=known and s.lightOn
    local action=light and "lightOff" or "lightOn"
    local operable=known and can_control(item,action)
    d.text("light-state",562,225,213,34,known and (light and "已开启" or "已关闭") or "暂无状态",19,light and p.green or p.muted)
    if operable then
        d.button(light and "light-off" or "light-on",805,193,163,light and "关闭照明" or "打开照明",{type=action,printerId=item.profile.id},can)
    else d.text("light-readonly",800,202,169,34,known and "仅查看" or "—",20,p.muted,"right") end
    d.box("lamp-rule",562,285,408,1,p.rail)
    heading(d,"alert",562,312,"volume-2","打印通知")
    local mode=((ctx.state or {}).alerts or {})[alert_key(item)] or "sound"
    d.box("alert-options",562,369,408,48,p.rail,11)
    for i,o in ipairs(alerts) do segment(d,"alert-"..o[1],562+(i-1)*136,369,136,o[2],o[1]==mode,true) end
    heading(d,"fans",562,446,"activity","风扇转速")
    fan_rows(d,s,item,snapshot)
end
local function adjustment(ctx,item)
    local a=(ctx.state or {}).adjust
    if type(a)~="table" or not item or not number(a.expires) or not number(ctx.epochSeconds)
       or ctx.epochSeconds>=a.expires or a.id~=item.profile.id or item.profile.source=="cloud"
       or not a.job or a.job=="" or a.job~=status(item).jobName or not can_control(item,a.kind) then return end
    if a.kind=="speed" and speeds[number(a.target)] then return a,"打印速度" end
    for _,row in ipairs(fans) do
        if row[1]==a.kind and (a.target==nil or (number(a.target) and a.target>=0 and a.target<=100 and a.target%25==0)) then
            return a,row[2].."风扇"
        end
    end
end
local function adjust_editor(d,item,a,name)
    local p,s=d.p,status(item)
    local speed=a.kind=="speed"
    local name_now=speed and speed_label(s) or percent(metric(s,a.kind))
    local choice=speed and speeds[a.target] or percent(a.target)
    d.text("adjust-title",54,390,254,40,name,24)
    d.text("adjust-current",310,391,185,38,"当前 "..name_now,18,p.muted,"right")
    d.box("adjust-options",54,459,440,48,p.rail,11)
    if speed then
        for i,label in ipairs(speeds) do segment(d,"speed-"..i,54+(i-1)*110,459,110,label,i==a.target,true) end
    else
        for i=0,4 do segment(d,"target-"..i*25,54+i*88,459,88,(i*25).."%",i*25==a.target,true) end
    end
    d.text("adjust-info",54,527,441,37,speed and "应用到当前打印任务" or "后续打印指令可能改变转速",18,p.muted)
    d.button("adjust-dismiss",54,596,165,"返回")
    d.button("adjust-apply",234,596,261,a.target and ("确认设为 "..choice) or "选择转速",a.target and
        {type=a.kind,target=a.target,confirmed=true,jobName=a.job,printerId=a.id} or nil,a.target~=nil)
end
local function reason(item)
    local pr,s=item.profile,status(item)
    if not live(s) then return "等待最新状态" end
    if s.state=="complete" or s.state=="idle" then return "当前没有进行中的任务" end
    if pr.source=="cloud" then return "云端任务仅可查看" end
    if not pr.allowControl then return "此设备未开启控制" end
    if s.controlAccess=="signed-required" then return "打印机仅允许监控任务" end
    if s.controlAccess=="unknown" then return "尚未确认任务控制权限" end
    return "当前任务不支持控制"
end
local function control(d,ctx,item,snapshot)
    local p,s,pr=d.p,status(item),item.profile
    local enabled=not locked(snapshot,item)
    local function cmd(kind) return {type=kind,printerId=pr.id,jobName=s.jobName or ""} end
    panes(d)
    task(d,ctx,s,true)
    peripherals(d,ctx,item,snapshot)
    local a,name=adjustment(ctx,item)
    if enabled and a then adjust_editor(d,item,a,name);return end
    if enabled and confirm_is_current(ctx,item,"cancel") then
        d.text("cancel-title",54,423,440,45,"取消当前打印？",27)
        d.text("cancel-help",54,486,440,38,"打印将停止，无法继续当前任务。",20,p.muted)
        d.button("cancel-dismiss",54,584,201,"返回")
        d.button("cancel-confirm",269,584,226,"确认取消",{type="cancel",printerId=pr.id,confirmed=true,jobName=s.jobName or ""},true,p.red)
        return
    end
    local kind=can_control(item,"pause") and "pause" or can_control(item,"resume") and "resume"
    if kind or can_control(item,"cancel") then
        if kind then d.button(kind,54,402,213,kind=="pause" and "暂停打印" or "继续打印",cmd(kind),enabled) end
        if can_control(item,"cancel") then d.button("cancel-open",282,402,213,"取消打印",nil,enabled,p.red) end
    else
        local settings=pr.source~="cloud" and snapshot.available and not pr.allowControl
        d.text("control-blocked",54,405,settings and 266 or 441,42,reason(item),19,p.muted)
        if settings then d.button("control-settings",325,401,170,"控制设置",{type="edit.open",printerId=pr.id},enabled) end
    end
    d.box("speed-rule",54,490,441,1,p.rail)
    heading(d,"speed",54,518,"timer","打印速度")
    d.text("speed-current",286,519,209,34,speed_label(s),19,p.muted,"right")
    if can_control(item,"speed") then
        d.box("speed-options",54,590,440,48,p.rail,11)
        for i,label in ipairs(speeds) do segment(d,"speed-"..i,54+(i-1)*110,590,110,label,i==s.speed,enabled and i~=s.speed) end
    else
        local message=not live(s) and "等待打印机上线" or pr.source=="cloud" and "调速与风扇控制需要局域网连接"
            or s.controlAccess=="signed-required" and "当前仅显示打印速度"
            or pr.kind~="bambu" and "此连接仅显示设备上报的速度"
            or (s.state=="idle" or s.state=="complete") and "打印中可按设备权限调节"
            or s.state=="paused" and "恢复打印后可按设备权限调节" or "当前设备未开放调速"
        d.text("speed-help",54,589,441,43,message,20,p.muted)
    end
end

return {
    adjustment = adjustment,
    control = control,
}
