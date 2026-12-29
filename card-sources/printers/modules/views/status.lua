-- The current job stays in the same place as telemetry changes. No camera is
-- requested until the user explicitly starts playback in the monitor view.
local model=require("model")
local tools=require("components")
local canvas=require("canvas")
local eta=require("metrics").eta
local temp,measure,percent=tools.temp,tools.metric,tools.percent
local function job(d,ctx,s,x,y,w,h)
    local p=d.p
    local title,colour=model.state_label(s)
    local ink=p[colour];local value=model.progress(s);local live=model.live(s)
    local timed=live and (s.state=="printing" or s.state=="paused")
    local remaining=timed and measure(s,"remainingSeconds")
    local layer,total=measure(s,"currentLayer"),measure(s,"totalLayers")
    local layers=layer and math.floor(layer)..(total and total>0 and " / "..math.floor(total) or "") or "—"
    local issue=live and s.issue and s.issue~="" and s.issue
    d.box("task-surface",x,y,w,h,p.panel,20)
    d.icon("job-icon",x+24,y+25,24,"file-text",p.muted)
    d.text("job-heading",x+59,y+15,w-86,44,model.live(s) and canvas.clip(s.jobName,(w-102)/21,"暂无打印任务") or "等待打印机上报",21)
    d.text("job-percent",x+22,y+67,w*.56,92,percent(value),d.tall and 78 or 68,value and p.fg or p.muted)
    d.text("remaining-caption",x+w*.53,y+75,w*.47-26,30,remaining and "剩余时间" or "任务状态",17,p.muted,"right")
    d.text("remaining",x+w*.48,y+109,w*.52-26,49,remaining and model.duration(remaining) or title,26,remaining and p.fg or ink,"right")
    d.progress("job-progress",x+26,y+178,w-52,10,value,ink)
    local col=(w-48)/(d.compact and 2 or 3)
    for i,v in ipairs({{"layer","当前层数",layers},{"eta",s.state=="complete" and live and "完成进度" or "预计完成",s.state=="complete" and live and "已完成" or eta(ctx,s)},{"speed","打印速度",tools.speed_label(s)}}) do
        if d.compact and i==3 then break end
        local left=x+26+(i-1)*col
        d.text(v[1].."-caption",left,y+209,col-6,29,v[2],17,p.muted)
        d.text(v[1].."-value",left,y+239,col-4,43,v[3],d.tall and 27 or 21)
    end
    local base=y+h-65
    d.box("task-rule",x+24,base-10,w-48,1,p.line,0)
    d.icon("lamp-icon",x+25,base+10,24,issue and "circle-alert" or "sun",issue and p.red or p.muted)
    local lamp=live and type(s.lightOn)=="boolean" and (s.lightOn and "照明已开启" or "照明已关闭") or "照明状态未知"
    d.text("lamp-state",x+60,base,w-266,44,issue and canvas.clip(issue,(w-275)/18) or lamp,18,issue and p.red or p.muted)
    d.icon("job-watch",x+w-164,base+10,25,"circle-play",p.fg)
    d.text("job-watch-text",x+w-126,base,104,44,"查看监控",19)
    d.action("jump-camera",x+w-182,base-3,166,50,"查看监控")
end
local function temps(d,s,x,y,w,h)
    local p=d.p
    d.box("machine-surface",x,y,w,h,p.panel,20)
    d.icon("temp-icon",x+22,y+22,24,"thermometer",p.muted)
    d.text("temp-heading",x+54,y+14,w-210,40,"温度",22)
    d.text("temp-legend",x+w-180,y+16,154,36,"当前 / 目标  °C",17,p.muted,"right")
    local pitch=(h-79)/3
    for i,v in ipairs({{"nozzle","喷嘴"},{"bed","热床"},{"chamber","腔体"}}) do
        local data=model.live(s) and s[v[1]] or {}
        local actual,target=canvas.number(data.actual),canvas.number(data.target)
        local k="temp-"..v[1];local top=y+64+(i-1)*pitch
        if i>1 then d.box(k.."-line",x+24,top,w-48,1,p.line,0) end
        d.text(k.."-label",x+24,top,126,pitch,v[2],20,p.muted)
        d.text(k.."-actual",x+w-210,top,96,pitch,actual and string.format("%.0f",actual) or "—",26,actual and actual>=60 and p.amber or p.fg,"right")
        d.text(k.."-target",x+w-100,top,75,pitch,"/  "..(target and string.format("%.0f",target) or "—"),20,p.muted,"right")
    end
end
local function cooling(d,s,x,y,w,h)
    local p=d.p
    d.box("cooling",x,y,w,h,p.panel,20)
    d.icon("fans-icon",x+22,y+22,24,"fan",p.muted)
    d.text("fans-heading",x+56,y+12,w-85,44,"风扇转速",22)
    local pitch=(h-138)/3
    for i,v in ipairs(tools.fans) do
        local top=y+57+(i-1)*pitch;local value=measure(s,v[1]);local k="fan-"..v[1]
        d.text(k.."-name",x+24,top,65,pitch,v[2],18,p.muted)
        if not d.compact then d.progress(k,x+98,top+pitch/2-3,w-215,6,value and math.min(100,value),p.blue) end
        d.text(k.."-value",x+w-108,top,84,pitch,percent(value),20,p.fg,"right")
    end
    d.button("go-control",x+22,y+h-65,w-44,"打开控制")
end
local function spools(d,s,x,y,w,h)
    local p=d.p;local units=model.live(s) and s.ams or {};local unit=units[1];local n=0
    for _,u in ipairs(units) do for _,slot in ipairs(u.slots or {}) do if slot.active then unit=u end end end
    d.box("supply",x,y,w,h,p.panel,20)
    d.icon("supply-icon",x+24,y+19,23,"layers",p.muted)
    d.text("supply-title",x+56,y+9,w-238,42,unit and "AMS  "..(unit.id or 1) or "耗材",21)
    local humidity=unit and (canvas.number(unit.humidityPercent) and unit.humidityPercent.."%" or canvas.number(unit.humidity) and unit.humidity.." 级")
    d.text("humidity",x+w-232,y+10,176,40,humidity and "湿度  "..humidity or "查看耗材",17,p.muted,"right")
    d.icon("supply-more",x+w-43,y+20,20,"chevron-right",p.muted)
    if unit then
        local col=(w-48)/4;local middle=y+(h+49)/2
        for i=1,4 do
            local slot=(unit.slots or {})[i] or {};local left=x+24+(i-1)*col
            local k="material-"..i;local size=d.tall and 55 or 33
            local top=middle-size/2
            d.box(k.."-rim",left,top,size,size,slot.color or p.line,size/2)
            d.box(k.."-hole",left+size*.34,top+size*.34,size*.32,size*.32,p.panel,size*.16)
            d.text(k.."-name",left+size+10,middle-(d.detailed and 30 or 15),col-size-14,30,slot.empty and "空槽" or canvas.clip(slot.material,d.tall and 7 or 4),d.tall and 22 or 17,slot.active and p.green or p.fg)
            if d.detailed then d.text(k.."-fill",left+size+10,middle,col-size-14,28,slot.empty and "" or percent(canvas.number(slot.remaining)),d.tall and 19 or 16,p.muted) end
            if slot.active then d.box(k.."-active",left,y+h-9,col-14,3,p.green,2) end
        end
    else
        d.text("material-none",x+25,y+49,w-50,h-61,model.live(s) and "未收到 AMS 数据" or "等待设备连接",20,p.muted)
    end
    d.action("jump-ams",x,y,w,h,"查看耗材")
end
local function single_status(d,ctx,item)
    local s=model.status(item)
    if d.tall then
        job(d,ctx,s,28,148,968,385)
        temps(d,s,28,549,476,405)
        cooling(d,s,520,549,476,405)
        spools(d,s,28,970,968,216)
        d.button("jump-history",28,1210,968,"打印记录与取件提醒")
    else
        job(d,ctx,s,28,148,550,378)
        spools(d,s,28,542,550,146)
        temps(d,s,594,148,402,256)
        cooling(d,s,594,420,402,268)
    end
end
return {single_status=single_status}
