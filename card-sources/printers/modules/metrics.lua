local number = require("canvas").number
local model_api = require("model")
local live = model_api.live
local state_label = model_api.state_label
local progress = model_api.progress
local duration = model_api.duration
local can_control = model_api.can_control
local components_api = require("components")
local body = components_api.body
local temp = components_api.temp
local fans = components_api.fans
local locked = components_api.locked
local metric = components_api.metric
local percent = components_api.percent
local speed_label = components_api.speed_label
local job_name = components_api.job_name
local heading = components_api.heading

local function eta(ctx,s)
    if not live(s) or s.state~="printing" or not number(s.remainingSeconds) then return "—" end
    local now=ctx.now or ""
    local h,m=tonumber(now:sub(12,13)),tonumber(now:sub(15,16))
    if not h or not m or now:sub(1,4)=="1970" then return "—" end
    local t=h*60+m+math.ceil(s.remainingSeconds/60)
    return string.format("%s%02d:%02d",t>=2880 and (t//1440).."天后 " or t>=1440 and "明天 " or "",t//60%24,t%60)
end
local function info(d,id,x,w,label,value)
    d.text(id.."-caption",x,393,w,32,label,18,d.p.muted)
    d.text(id.."-value",x,435,w,40,value,24)
end
local function task(d,ctx,s,compact)
    local p,value=d.p,progress(s)
    local _,tone=state_label(s)
    local ink=tone=="muted" and p.fg or p[tone]
    heading(d,"job",54,169,"file-text",s.state=="complete" and live(s) and "已完成任务" or "打印任务")
    d.text("job-name",54,227,441,43,job_name(s),25)
    d.text("job-percent",286,162,209,52,percent(value),40,value and ink or p.muted,"right")
    d.progress("job-progress",54,304,441,10,value,ink)
    local layer,total=metric(s,"currentLayer"),metric(s,"totalLayers")
    local line=layer and math.floor(layer)..(total and total>0 and " / "..math.floor(total) or "").." 层" or "—"
    d.text("layer-value",54,332,216,36,line,19,p.muted)
    local left=metric(s,"remainingSeconds")
    d.text("remaining",268,332,227,36,left and s.state~="complete" and s.state~="idle" and "剩余 "..duration(left) or "",19,p.muted,"right")
    if not compact then
        if live(s) and s.state=="complete" then
            info(d,"eta",54,224,"任务状态","打印完成")
        else info(d,"eta",54,224,"预计完成",eta(ctx,s)) end
        info(d,"speed",292,200,"打印速度",speed_label(s))
    end
end
local function readings(d,s)
    local p=d.p
    heading(d,"temp",562,169,"thermometer","温度")
    d.text("temp-actual",737,174,108,28,"当前",18,p.muted,"right")
    d.text("temp-target",858,174,110,28,"目标",18,p.muted,"right")
    for i,row in ipairs({{"nozzle","喷嘴"},{"bed","热床"},{"chamber","腔体"}}) do
        local y=226+(i-1)*66
        local measure=live(s) and s[row[1]] or {}
        local id="temp-"..row[1]
        d.text(id.."-label",562,y,120,39,row[2],21)
        d.text(id.."-actual",716,y,129,39,temp(measure.actual),23,number(measure.actual) and measure.actual>=60 and p.amber or p.fg,"right")
        d.text(id.."-target",853,y,115,39,temp(measure.target),21,p.muted,"right")
    end
end
local function fan_rows(d,s,item,snapshot)
    local p=d.p
    for i,row in ipairs(fans) do
        local id="fan-"..row[1]
        local y=499+(i-1)*59
        local v=metric(s,row[1])
        local enable=item and can_control(item,row[1]) and not locked(snapshot,item)
        d.text(id.."-name",562,y+7,86,34,row[2],20)
        d.progress(id,656,y+21,174,7,v,p.fg)
        d.text(id.."-value",834,y+5,enable and 92 or 134,39,percent(v),21,v and p.fg or p.muted,"right")
        if enable then
            d.text(id.."-arrow",935,y,37,46,"›",30,p.muted,"right")
            d.action(id,554,y,426,48,"调节"..row[2].."风扇")
        end
    end
end
local function panes(d)
    d.box("task-surface",28,148,493,body.h,d.p.panel,body.r)
    d.box("machine-surface",537,148,459,body.h,d.p.panel,body.r)
end

return {
    eta = eta,
    task = task,
    readings = readings,
    fan_rows = fan_rows,
    panes = panes,
}
