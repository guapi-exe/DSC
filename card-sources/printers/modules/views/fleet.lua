local canvas_api = require("canvas")
local kinds = canvas_api.kinds
local page_size = canvas_api.page_size
local number = canvas_api.number
local clip = canvas_api.clip
local key = canvas_api.key
local model_api = require("model")
local status = model_api.status
local live = model_api.live
local state_label = model_api.state_label
local progress = model_api.progress
local duration = model_api.duration
local page_index = model_api.page_index
local components_api = require("components")
local body = components_api.body
local panel = components_api.panel
local temp = components_api.temp
local alert_key = components_api.alert_key
local metric = components_api.metric
local segment = components_api.segment
local eta = require("metrics").eta

local groups={"未分组","A 组","B 组","C 组","D 组"}
local function group(item,state) return (state.groups or {})[alert_key(item)] or 1 end
local function issue(s)
    if s.connection=="offline" then return "离线" end
    if s.stale then return "状态已过期" end
    if not live(s) then return nil end
    return s.issue and s.issue~="" and s.issue or (s.state=="paused" and "暂停" or s.state=="error" and "故障" or nil)
end
local function filtered(items,state)
    local list,alarms,running={},0,0
    for _,item in ipairs(items) do
        if not state.groupFilter or state.groupFilter==group(item,state) then
            local alarm=issue(status(item))
            if alarm then alarms=alarms+1 end
            local active=live(status(item)) and status(item).state=="printing"
            if active then running=running+1 end
            if (alarm or not state.onlyIssues) and (active or not state.onlyRunning) then list[#list+1]=item end
        end
    end
    return list,alarms,running
end
local function wall_pages(state,count)
    local pages=math.max(1,math.ceil(count/4))
    return math.min(pages,math.max(1,math.floor(number(state.fleetPage) or 1))),pages
end
local function wall(d,snapshot,items,state,ctx)
    local p=d.p
    local list,alarms,running=filtered(items,state)
    local page,pages=wall_pages(state,#list)
    local first=(page-1)*4+1
    local count=math.min(#list-first+1,4)
    local scroll=d.canScroll and #list>(d.tall and 8 or 4)
    local base=body.y
    local stride=d.tall and 282 or 255
    ctx.wallCount=count
    local tileH=(body.h-body.gap)/2
    local half=(body.w-body.gap)/2
    d.text("fleet-title",28,84,136,44,"设备总览",27)
    d.button("farm-filter",454,82,130,groups[state.groupFilter] or "全部分组")
    d.button("farm-running",594,82,135,state.onlyRunning and "显示全部" or "打印中 "..running,nil,true,state.onlyRunning and p.green or p.fg)
    d.button("farm-alerts",739,82,121,state.onlyIssues and "显示全部" or "异常 "..alarms,nil,true,alarms>0 and p.red or p.fg)
    d.button("farm-edit",870,82,126,"管理分组")
    if #list==0 then
        panel(d,"wall-surface")
        d.text("wall-empty",80,333,864,48,state.onlyIssues and "没有异常设备" or state.onlyRunning and "没有正在打印的设备" or "此分组暂无设备",28,p.muted,"center")
        d.button("farm-all",428,412,168,"查看全部")
    end
    if scroll then
        local k="fleet-"..(state.groupFilter or 0)..(state.onlyRunning and "-running" or state.onlyIssues and "-alarm" or "-all")
        local a,b,y=d.window(k,base,d.h-228,math.ceil(#list/2),stride,body.gap,d.tall and 7 or 5)
        base=y;first=2*a-1;count=math.min(#list,b*2)-first+1;tileH=stride-body.gap
    elseif d.tall then
        first=1;count=#list;tileH=(d.h-228+body.gap)/math.max(2,math.ceil(count/2))-body.gap
    end
    for i=0,count-1 do
        local item=list[first+i]
        local pr,s=item.profile,status(item)
        local full=not scroll and (count<=2 or (count==3 and i==2))
        local w=full and body.w or half
        local x=body.x+(full and 0 or i%2)*(half+body.gap)
        local y=base+((not scroll and count==2) and i or i//2)*(tileH+body.gap)
        local id="device-"..key(pr.id)
        local alarm,value=issue(s),progress(s)
        local tone=alarm and (s.state=="paused" and p.amber or p.red) or live(s) and (s.state=="printing" or s.state=="complete") and p.green or p.muted
        local bed=temp(live(s) and (s.bed or {}).actual)
        local nozzle=temp(live(s) and (s.nozzle or {}).actual)
        local layer,total=metric(s,"currentLayer"),metric(s,"totalLayers")
        local layers=layer and (layer..(total and " / "..total or "").." 层") or "—"
        local eta=live(s) and (s.state=="printing" or s.state=="paused") and number(s.remainingSeconds)
        local time=eta and "剩余 "..duration(eta) or live(s) and s.state=="complete" and "打印完成" or "—"
        local src=(pr.source=="cloud" and "云端" or "局域网")..(group(item,state)>1 and "  ·  "..groups[group(item,state)] or "")
        d.box(id.."-panel",x,y,w,tileH,p.panel,body.r)
        d.text(id.."-name",x+24,y+17,w-192,39,clip(pr.name,full and 28 or 10),25)
        d.text(id.."-state",x+w-166,y+20,142,32,clip(alarm or state_label(s),6),20,tone,"right")
        d.text(id.."-job",x+24,y+66,w-175,36,live(s) and clip(s.jobName,full and 36 or 14,"暂无任务") or "等待连接",20,p.muted)
        d.text(id.."-percent",x+w-147,y+58,123,50,value and string.format("%.0f%%",value) or "—",33,p.fg,"right")
        d.progress(id.."-progress",x+24,y+122,w-48,8,value,tone)
        d.text(id.."-remaining",x+24,y+145,w/2,33,time,19,p.fg)
        if not d.compact then d.text(id.."-layers",x+w/2+24,y+145,w/2-48,33,layers,19,p.fg,"right") end
        d.box(id.."-rule",x+24,y+190,w-48,1,p.line,0)
        if d.compact and tileH<=330 then
            d.text(id.."-kind",x+24,y+205,w-48,36,src,18,p.muted)
        elseif tileH>330 then
            local tall=tileH>430
            local dy=tall and 93 or 62
            local readings={{"nozzle","喷嘴"},{"bed","热床"},{"chamber","腔体"}}
            local pitch=(w-48)/3
            for j,v in ipairs(readings) do
                local sensor=live(s) and s[v[1]] or {}; local target=number(sensor.target)
                local left=x+24+(j-1)*pitch;local k=id.."-"..v[1]
                d.text(k.."-label",left,y+197,pitch-6,dy*.64,v[2],tall and 22 or 18,p.muted)
                d.text(k,left,y+197+dy*.60,pitch-5,dy*.75,temp(sensor.actual),tall and 34 or 25)
                if tall and d.detailed then d.text(k.."-target",left,y+328,pitch-5,34,target and "目标 "..temp(target) or "—",18,p.muted) end
            end
            if tall and not d.compact then
                d.box(id.."-floor",x+24,y+388,w-48,1,p.line,0)
                d.text(id.."-speed",x+24,y+405,w-48,43,"打印速度  "..components_api.speed_label(s),21)
            end
            if d.detailed then d.text(id.."-model",x+24,y+tileH-66,w-210,45,clip(pr.model or kinds[pr.kind],full and 32 or 11,""),19,p.muted) end
            d.text(id.."-kind",x+w-186,y+tileH-66,162,45,src,18,p.muted,"right")
        else
            local by=y+math.min(205,tileH-43)
            d.text(id.."-nozzle",x+24,by,133,36,"喷嘴  "..nozzle,18,p.muted)
            d.text(id.."-bed",x+(full and 269 or 165),by,132,36,"热床  "..bed,18,p.muted)
            if d.detailed then d.text(id.."-kind",x+w-178,by,154,36,src,17,p.muted,"right") end
            if full and d.detailed then d.text(id.."-model",x+511,by,240,36,clip(pr.model or kinds[pr.kind],12,""),18,p.muted) end
        end
        d.action(id,x,y,w,tileH,clip(pr.name,18))
        if count==1 then
            local units=live(s) and s.ams or {}
            local slots=0
            for _,unit in ipairs(units) do for _,slot in ipairs(unit.slots or {}) do if not slot.empty and (slot.material or slot.color or number(slot.remaining)) then slots=slots+1 end end end
            local signal=metric(s,"signalDbm")
            local stats={{"status",signal and "无线信号" or "任务状态",signal and (signal.." dBm") or state_label(s)},{"camera","摄像头","查看画面"},{"ams","AMS 已装耗材",#units>0 and slots.." 卷" or "—"},{"history","打印记录","查看历史"}}
            local by=body.y+tileH+body.gap
            d.box("farm-summary",body.x,by,body.w,tileH,p.panel,body.r)
            d.text("farm-overview",52,by+22,800,40,"设备详情",23)
            for j,v in ipairs(stats) do
                local col=d.tall and (j-1)%2 or j-1
                local cw=d.tall and (body.w-24)/2 or 236
                local bx=body.x+12+col*cw
                local yy=by+74+(d.tall and (j-1)//2*226 or 0)
                if col>0 then d.box("summary-rule-"..j,bx,yy+18,1,d.tall and 180 or 116,p.line,0) end
                if d.tall then
                    d.icon("summary-icon-"..j,bx+26,yy+26,32,({"printer-3d","circle-play","layers","file-text"})[j],p.muted)
                    d.icon("summary-open-"..j,bx+cw-57,yy+35,22,"chevron-right",p.muted)
                end
                d.text("summary-label-"..j,bx+22,yy+(d.tall and 77 or 20),cw-42,33,v[2],d.tall and 22 or 19,p.muted)
                d.text("summary-value-"..j,bx+22,yy+(d.tall and 122 or 70),cw-42,53,v[3],d.tall and 32 or 25)
                d.action("quick-"..v[1],bx,yy,cw,d.tall and 210 or 154,v[2])
            end
        end
    end
    if scroll then d.endWindow() end
    if pages>1 and not d.canScroll then
        d.button("fleet-page-prev",164,82,102,"上一页",nil,page>1)
        d.text("fleet-page-count",266,90,86,32,page.." / "..pages,19,p.muted,"center")
        d.button("fleet-page-next",352,82,92,"下一页",nil,page<pages)
    end
end

local function farm_editor(d,items,state)
    local p=d.p
    local page,pages=page_index(state.managePage,#items)
    d.text("fleet-title",28,84,300,44,"管理分组",29)
    d.button("farm-done",820,82,176,"完成")
    panel(d,"group-panel")
    local scrolling=d.canScroll and pages>1
    local first,last,top=(page-1)*page_size+1,page*page_size,182
    local pitch=d.tall and 142 or 101
    if scrolling then first,last,top=d.window("printer-groups",166,d.h-264,#items,pitch,0) end
    for i=first,last do
        local it=items[i]
        if it then
            local y=top+(i-first)*pitch+(scrolling and (pitch-48)/2 or 0)
            d.text("group-name-"..i,52,y,336,48,clip(it.profile.name,13),22)
            d.box("group-rail-"..i,398,y,575,48,p.rail,12)
            for j,v in ipairs(groups) do segment(d,"assign-"..j.."-"..key(alert_key(it)),398+(j-1)*115,y,115,v,group(it,state)==j,true) end
        end
    end
    if scrolling then d.endWindow()
    elseif pages>1 then
        d.button("group-prev",464,82,108,"上一页",nil,page>1)
        d.text("group-count",576,90,108,32,page.." / "..pages,19,p.muted,"center")
        d.button("group-next",688,82,108,"下一页",nil,page<pages)
    end
end

return {
    groups = groups,
    filtered = filtered,
    wall_pages = wall_pages,
    wall = wall,
    farm_editor = farm_editor,
}
