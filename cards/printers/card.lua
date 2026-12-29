-- DSC local modules v1. Each render/event receives a fresh, bounded sandbox.
local require, register = (function()
  local factories, loaded, loading = {}, {}, {}
  local function resolve(name)
    if type(name) ~= "string" or not factories[name] then
      error("Card module not found: " .. tostring(name), 2)
    end
    if loaded[name] ~= nil then return loaded[name] end
    if loading[name] then error("Circular card module: " .. name, 2) end
    loading[name] = true
    local value = factories[name](name)
    if value == nil then value = true end
    loaded[name], loading[name] = value, nil
    return value
  end
  return resolve, function(name, factory) factories[name] = factory end
end)()
register("canvas", function(...) -- 5196
local nav_themes = require("navigation").nav_themes

local light = {
    bg="#F6F6F5", panel="#FFFFFF", rail="#EBEBEA", select="#DADAD9",
    line="#CFCFCD", fg="#202020", muted="#626260",
    green="#366E54", amber="#895E20", red="#A23C37"
}
local dark = {
    bg="#19191B", panel="#232325", rail="#202023", select="#38383B",
    line="#424245", fg="#F3F3F2", muted="#ACACAD",
    green="#90C6A8", amber="#E4BB75", red="#F0A4A0"
}
local sections = {
    {"fleet", "总览", "network"}, {"status", "状态", "activity"},
    {"camera", "监控", "monitor"}, {"ams", "耗材", "copy"}, {"control", "控制", "settings"},
    {"history", "记录", "clock"}, {"connection", "连接", "wifi"}
}
local kinds = {bambu="Bambu Lab", moonraker="Klipper / Moonraker", octoprint="OctoPrint"}
local job_states = {
    printing={"打印中","green"}, paused={"已暂停","amber"}, idle={"空闲","muted"},
    complete={"已完成","green"}, error={"打印异常","red"}, unknown={"状态未知","muted"}
}
local page_size = 5

local function number(n)
    if type(n) == "number" and n == n and math.abs(n) < 1e15 then return n end
end

local function clip(value, width, fallback)
    if type(value) ~= "string" or value == "" then return fallback or "—" end
    if not utf8.len(value) then return fallback or "—" end
    local parts, used = {}, 0
    for _, cp in utf8.codes(value) do
        used = used + (cp < 128 and .63 or 1)
        if used > width then
            parts[#parts+1] = "…"
            break
        end
        parts[#parts+1] = (cp < 32 or cp == 127) and " " or utf8.char(cp)
    end
    return table.concat(parts)
end

local function key(id)
    if id:sub(1,3) == "bc/" and #id<=45 then return "cloud-"..id:sub(4) end
    if #id <= 48 then return id end
    local hash = 2166136261
    for i = 1, #id do hash = ((hash ~ id:byte(i)) * 16777619) & 0xffffffff end
    return string.format("id-%08x", hash)
end

local function canvas(ctx)
    local small = ctx.surface == "preview" or (ctx.surface == nil and not ctx.focused)
    local sx = ctx.width / (small and 548 or 1024)
    local logicalH=small and 322 or ctx.tall and 1360 or 768
    local sy = ctx.height / logicalH
    local scale = math.min(sx, sy)
    local p = ctx.theme == "light" and light or dark
    p.blue=ctx.theme=="light" and "#346BAA" or "#90B9F6"
    p.ink=ctx.theme=="light" and "#FFFFFF" or "#18201D"
    local scene = {width=ctx.width, height=ctx.height, background=small and p.panel or p.bg, nodes={}, actions={}}
    local d, focus = {p=p, small=small, nav=nav_themes[ctx.theme] or nav_themes.dark}

    d.h,d.tall=logicalH,ctx.tall
    ctx.attachScroll(d,ctx,scene,sy)
    local function node(n)
        if d.footer then n.y=n.y+logicalH-768 end
        n.x, n.y, n.width, n.height = n.x*sx, n.y*sy, n.width*sx, n.height*sy
        for _, k in ipairs({"fontSize","radius","focusInset"}) do
            if n[k] then n[k] = n[k]*scale end
        end
        scene.nodes[#scene.nodes+1] = n
    end
    function d.box(id,x,y,w,h,color,r,motion)
        node({id=id,type="rect",x=x,y=y,width=w,height=h,color=color,radius=r,motion=type(motion)=="string" and motion or nil,revision=type(motion)=="number" and motion or nil})
    end
    function d.text(id,x,y,w,h,value,size,color,align)
        node({id=id,type="text",x=x,y=y,width=w,height=h,text=value,fontSize=size,color=color or p.fg,align=align or "left"})
    end
    function d.icon(id,x,y,size,name,color)
        node({id=id,type="icon",x=x,y=y,width=size,height=size,icon=name,color=color or p.fg})
    end
    function d.action(id,x,y,w,h,label,command,navigation)
        if d.footer then y=y+logicalH-768 end
        if ctx.focused and ctx.actionFocus == #scene.actions then focus = {x=x,y=y,w=w,h=h} end
        local left, top = x*sx, y*sy
        scene.actions[#scene.actions+1] = {
            id=id,x=left,y=top,width=math.min(w*sx,ctx.width-left),height=d.canScroll and h*sy or math.min(h*sy,ctx.height-top),
            label=label,printer=command,navigation=navigation
        }
        return scene.actions[#scene.actions]
    end
    function d.button(id,x,y,w,label,command,enabled,color)
        d.box(id.."-button",x,y,w,48,p.select,10)
        d.text(id.."-label",x+4,y+8,w-8,32,label,21,enabled == false and p.muted or color,"center")
        if enabled ~= false then d.action(id,x,y,w,48,label,command) end
    end
    function d.progress(id,x,y,w,h,value,color)
        d.box(id.."-track",x,y,w,h,p.line,h/2)
        if value and value > 0 then d.box(id.."-fill",x,y,w*value/100,h,color,h/2) end
    end
    function d.finish()
        d.checkWindow();d.footer=false
        if not small then
            local a = focus or {x=18,y=12,w=96,h=44}
            node({id="printer-focus",type="rect",x=a.x+3,y=a.y+3,width=a.w-6,height=a.h-6,
                color=(nav_themes[ctx.theme] or nav_themes.dark).focus,radius=11,opacity=focus and .13 or 0,motion="action-focus",focusInset=3})
        end
        return scene
    end
    return d
end

return {
    sections = sections,
    kinds = kinds,
    job_states = job_states,
    page_size = page_size,
    number = number,
    clip = clip,
    key = key,
    canvas = canvas,
}

end)
register("components", function(...) -- 3958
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

end)
register("events", function(...) -- 7364
local canvas_api = require("canvas")
local number = canvas_api.number
local key = canvas_api.key
local model_api = require("model")
local status = model_api.status
local visible = model_api.visible
local page_index = model_api.page_index
local selection = model_api.selection
local can_control = model_api.can_control
local machine_page = model_api.machine_page
local components_api = require("components")
local alerts = components_api.alerts
local alert_key = components_api.alert_key
local locked = components_api.locked
local adjustment = require("views.control").adjustment
local views_fleet_api = require("views.fleet")
local groups = views_fleet_api.groups
local filtered = views_fleet_api.filtered
local wall_pages = views_fleet_api.wall_pages

local function on_event(ctx,event)
    if event.type ~= "action" then return nil end
    local prior = ctx.state or {}
    local s = {section=prior.section,selected=prior.selected,alerts=prior.alerts,fleetPage=prior.fleetPage,
        groups=prior.groups,cool=prior.cool,groupFilter=prior.groupFilter,onlyIssues=prior.onlyIssues,onlyRunning=prior.onlyRunning,
        discoveryPage=prior.discoveryPage,connectionDevice=prior.connectionDevice}
    local snapshot = ctx.printers or {}
    local items, id = visible(snapshot,s), event.id or ""
    local picked=selection(items,s.selected)
    if s.selected and picked and picked.profile.id~=s.selected then picked=nil end
    if id=="farm-filter" then
        s.groupFilter=((s.groupFilter or 0)+1)%6
        if s.groupFilter==0 then s.groupFilter=nil end
        s.fleetPage=1
    elseif id=="farm-alerts" then s.onlyIssues=not s.onlyIssues;s.onlyRunning=nil;s.fleetPage=1
    elseif id=="farm-running" then s.onlyRunning=not s.onlyRunning;s.onlyIssues=nil;s.fleetPage=1
    elseif id=="farm-all" then s.groupFilter,s.onlyIssues,s.onlyRunning,s.fleetPage=nil,nil,nil,1
    elseif id=="farm-edit" then s.managePage=1
    elseif id=="farm-done" then s.managePage=nil
    elseif id=="group-prev" or id=="group-next" then
        local page,pages=page_index(prior.managePage,#items)
        s.managePage=math.min(pages,math.max(1,page+(id=="group-next" and 1 or -1)))
    elseif id:sub(1,7)=="assign-" and prior.managePage then
        local j,row=tonumber(id:sub(8,8)),nil
        local page=page_index(prior.managePage,#items)
        for _,it in ipairs(items) do
            if key(alert_key(it))==id:sub(10) then row=it;break end
        end
        if not row or not groups[j] then return nil end
        s.groups=s.groups or {};s.groups[alert_key(row)]=j~=1 and j or nil
        s.managePage=page
    elseif id:sub(1,6)=="quick-" then
        local list=filtered(items,s)
        local page=wall_pages(s,#list)
        local first=(page-1)*4+1
        if first~=#list then return nil end
        s.section,s.selected=id:sub(7),list[first].profile.id
    elseif id=="view-camera" or id=="view-cover" then s.cover=id=="view-cover"
    elseif id=="refresh" then return nil
    elseif id=="log-next" or id=="log-prev" then s.logPage=math.max(1,(prior.logPage or 1)+(id=="log-next" and 1 or -1))
    elseif id=="ams-next" or id=="ams-prev" then s.amsPage=math.max(1,(prior.amsPage or 1)+(id=="ams-next" and 1 or -1))
    elseif id:sub(1,5)=="cool-" and picked then
        local t=tonumber(id:sub(6))
        if not t or (t~=0 and (t<30 or t>50 or t%5~=0)) then return nil end
        s.cool=s.cool or {};s.cool[alert_key(picked)]=t>0 and t or nil;s.logPage=prior.logPage
    elseif id=="return-fleet" then
        s.section,s.selected="fleet",nil
    elseif (id=="jump-camera" or id=="jump-ams" or id=="jump-history") and picked then
        s.section,s.selected=id:sub(6),picked.profile.id
    elseif id=="go-control" and picked then
        s.section,s.selected="control",picked.profile.id
    elseif id:sub(1,6)=="alert-" and picked then
        local mode=id:sub(7)
        if mode~="sound" and mode~="silent" and mode~="off" then return nil end
        s.alerts=s.alerts or {}
        if mode=="sound" then s.alerts[alert_key(picked)]=nil else s.alerts[alert_key(picked)]=mode end
        s.selected=picked.profile.id
    elseif (id:sub(1,6)=="speed-" or id:sub(1,4)=="fan-") and picked then
        local target=id:sub(1,6)=="speed-" and tonumber(id:sub(7)) or nil
        local kind=target and "speed" or id:sub(5)
        local job=status(picked).jobName
        if picked.profile.source=="cloud" or not number(ctx.epochSeconds) or locked(snapshot,picked)
            or not job or job=="" or not can_control(picked,kind) then return nil end
        s.selected=picked.profile.id
        s.adjust={id=s.selected,kind=kind,job=job,target=target,expires=ctx.epochSeconds+20}
    elseif id:sub(1,7)=="target-" then
        local a=adjustment(ctx,picked)
        local n=tonumber(id:sub(8))
        if not a or a.kind=="speed" or not n or n<0 or n>100 or n%25~=0 then return nil end
        s.adjust={id=a.id,kind=a.kind,job=a.job,target=n,expires=a.expires}
    elseif id=="adjust-dismiss" or id=="adjust-apply" then
        s.adjust=nil
    elseif id:sub(1,4) == "tab-" then
        s.section = id:sub(5)
        if machine_page(s.section) then
            if picked then s.selected=picked.profile.id end
        elseif s.section=="fleet" then s.selected=nil end
        s.connectionDevice = s.section == "connection"
    elseif id == "open-connection" or id == "open-connection-empty" then
        s.section,s.selected = "connection",nil
        s.connectionDevice = nil
    elseif id:sub(1,11) == "fleet-page-" then
        local page,pages = wall_pages(s,#filtered(items,s))
        s.fleetPage = math.min(pages,math.max(1,page+(id == "fleet-page-next" and 1 or -1)))
    elseif id:sub(1,15) == "discovery-page-" then
        local page,pages = page_index(s.discoveryPage,#(snapshot.candidates or {}))
        s.discoveryPage = math.min(pages,math.max(1,page+(id == "discovery-page-next" and 1 or -1)))
    elseif id:sub(1,7) == "device-" then
        for _, item in ipairs(items) do
            if id == "device-"..key(item.profile.id) then
                s.selected,s.section = item.profile.id,"status"
                return s
            end
        end
        return nil
    elseif id == "machine-prev" or id == "machine-next" then
        local _, index = selection(items,s.selected)
        local item = items[index+(id == "machine-next" and 1 or -1)]
        if item then s.selected = item.profile.id end
    elseif id == "cancel-open" or id == "remove-open" then
        local item = selection(items,s.selected)
        local time = number(ctx.epochSeconds)
        local action = id == "cancel-open" and "cancel" or "remove"
        if snapshot.available and time and item and (action == "remove" or can_control(item,"cancel")) then
            s.confirm = {action=action,id=item.profile.id,job=status(item).jobName or "",expires=time+20}
        end
    elseif id == "scan" then
        s.selected = nil
        s.discoveryPage = 1
        s.connectionDevice = nil
    elseif id == "show-discovery" then
        s.connectionDevice = nil
    elseif id == "show-connection-device" then
        s.connectionDevice = true
    elseif id ~= "cancel-dismiss" and id ~= "cancel-confirm" and id ~= "remove-dismiss"
        and id ~= "remove-confirm" and id ~= "back" then
        return nil
    end
    return s
end

return {
    on_event = on_event,
}

end)
register("metrics", function(...) -- 4061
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

end)
register("model", function(...) -- 5794
local canvas_api = require("canvas")
local kinds = canvas_api.kinds
local job_states = canvas_api.job_states
local page_size = canvas_api.page_size
local number = canvas_api.number
local clip = canvas_api.clip

local function status(item) return item.status or {} end
local function live(s) return s.connection == "online" and not s.stale end
local function route(profile)
    return profile.source == "cloud" and "云端" or kinds[profile.kind] or "局域网"
end
-- Keep the selected transport stable in a detail view. Only the overview may
-- prefer a live cloud report to a stale local connection for the same machine.
local function visible(snapshot,state)
    local lan, cloud = snapshot.printers or {}, snapshot.cloud
    if not cloud or not cloud.loggedIn then return lan end
    local items, serials = {}, {}
    local pinned = state.section ~= "fleet" and state.selected
    for _, row in ipairs(lan) do
        items[#items+1] = row
        local p = row.profile
        if p.kind == "bambu" and p.serial and p.serial ~= "" then serials[p.serial:lower()] = #items end
    end
    for _, row in ipairs(cloud.devices or {}) do
        local ix = serials[(row.profile.serial or ""):lower()]
        if not ix then items[#items+1] = row
        elseif pinned == row.profile.id or (pinned ~= items[ix].profile.id and not live(status(items[ix])) and live(status(row))) then
            items[ix] = row
        end
    end
    return items
end
local function state_label(s)
    if s.connection == "connecting" then return s.updatedAt and "正在重连" or "正在连接", "muted" end
    if s.connection == "offline" then return "离线", "amber" end
    if s.connection == "unconfigured" then return "未配对", "muted" end
    if s.connection ~= "online" then return "等待连接", "muted" end
    if s.stale then return "状态已过期", "amber" end
    local detail = job_states[s.state] or job_states.unknown
    return detail[1], detail[2]
end
local function badge(d,id,x,y,w,s)
    local label, color = state_label(s)
    d.box(id.."-dot",x,y+13,9,9,d.p[color],5)
    d.text(id.."-text",x+17,y,w-17,34,label,19,d.p[color])
end
local function progress(s)
    local n = live(s) and number(s.progress)
    if n then return math.max(0, math.min(100,n)) end
end
local function duration(n)
    n = number(n)
    if not n or n < 0 then return "—" end
    if n == 0 then return "0 分" end
    local minutes = math.ceil(n/60)
    if minutes < 60 then return minutes.." 分" end
    return (minutes//60).." 小时 "..(minutes%60).." 分"
end
local function summary(items)
    local printing, online = 0, 0
    for _, item in ipairs(items) do
        local s = status(item)
        if live(s) then online = online + 1 end
        if live(s) and s.state == "printing" then printing = printing + 1 end
    end
    return printing, online
end
local function page_index(value, count)
    local pages = math.max(1, math.ceil(count/page_size))
    return math.min(pages,math.max(1,math.floor(number(value) or 1))),pages
end
local function pager(d,id,page,pages)
    if pages == 1 then return end
    d.button(id.."-prev",645,607,108,"上一页",nil,page>1)
    d.text(id.."-count",760,613,101,35,page.." / "..pages,19,d.p.muted,"center")
    d.button(id.."-next",868,607,108,"下一页",nil,page<pages)
end
local function selection(items,id)
    for i, item in ipairs(items) do if item.profile.id == id then return item,i end end
    return items[1],1
end
local function has_capability(s,command)
    for _, capability in ipairs(s.capabilities or {}) do
        if capability == command then return true end
    end
    return false
end
local function can_control(item,command)
    if not item or not item.profile.allowControl then return false end
    local s = status(item)
    if not live(s) or not has_capability(s,command) then return false end
    if command~="lightOn" and command~="lightOff" then
        if item.profile.source=="cloud" or (item.profile.kind=="bambu" and s.controlAccess~="available") then return false end
    end
    if command=="speed" or command=="fanPart" or command=="fanAux" or command=="fanChamber" then
        return item.profile.kind=="bambu" and s.controlAccess~="signed-required" and s.state=="printing"
            and s.jobName and s.jobName~="" and number(s[command])~=nil
    end
    if command == "pause" then return s.state == "printing" end
    if command == "resume" then return s.state == "paused" end
    if command == "cancel" then return s.state == "printing" or s.state == "paused" end
    return true
end
local function confirm_is_current(ctx,item,action)
    local confirm = (ctx.state or {}).confirm
    local time = number(ctx.epochSeconds)
    return type(confirm) == "table" and time and number(confirm.expires) and time < confirm.expires
        and item and action == confirm.action and item.profile.id == confirm.id
        and (action == "remove" or can_control(item,"cancel") and (status(item).jobName or "") == confirm.job)
end
local function error_or(snapshot,fallback)
    return clip(snapshot.error,42,fallback)
end
local function has_error(snapshot)
    return type(snapshot.error) == "string" and snapshot.error ~= ""
end
local function machine_page(section)
    return section=="status" or section=="control" or section=="ams" or section=="camera" or section=="history"
end

return {
    status = status,
    live = live,
    route = route,
    visible = visible,
    state_label = state_label,
    badge = badge,
    progress = progress,
    duration = duration,
    summary = summary,
    page_index = page_index,
    pager = pager,
    selection = selection,
    can_control = can_control,
    confirm_is_current = confirm_is_current,
    error_or = error_or,
    has_error = has_error,
    machine_page = machine_page,
}

end)
register("navigation", function(...) -- 3075
-- BEGIN shared detail navigation (tools/sync_detail_navigation.py)
local nav_themes = {
    dark={rail="#141416",edge="#2C2C2F",selected="#323235",line="#38383F",fg="#FAFAFB",muted="#ADADB5",focus="#E4E4E8"},
    light={rail="#E8E8EB",edge="#D3D3D7",selected="#D1D1D6",line="#D4D5D8",fg="#141518",muted="#56585F",focus="#25252A"}
}
local function detail_back(d,theme,id,navigation)
    local p=nav_themes[theme] or nav_themes.dark
    d.box(id.."-fill",20,14,92,40,p.rail,11)
    d.text(id.."-label",20,22.5,92,25,"‹ 返回",16,p.muted,"center")
    d.action(id,18,12,96,44,"返回",nil,navigation)
end
local function detail_tabs(d,theme,items,section,prefix,marker)
    local p=nav_themes[theme] or nav_themes.dark
    local x,y,gap=28,714,5
    local width=1024-2*x
    local w=(width-(#items-1)*gap)/#items
    d.box("tabs-rule",x,704,width,1,p.line,0)
    d.box("usage-section-rail-edge",x,y,width,44,p.edge,13)
    d.box("usage-section-rail",x+1,y+1,width-2,42,p.rail,12)
    local selected=1
    for i,item in ipairs(items) do if item[1]==section then selected=i end end
    d.box(marker,x+(selected-1)*(w+gap)+4,y+4,w-8,36,p.selected,10,"selection")
    for i,item in ipairs(items) do
        local left=x+(i-1)*(w+gap)
        local id=prefix..item[1]
        d.text(id.."-label",left+2,y+10.5,w-4,25,item[2],16,i==selected and p.fg or p.muted,"center")
        d.action(id,left,y,w,44,item[2]).tabSelected=i==selected
    end
end
-- Portrait lays out the same controls in a 1024 x 1360 design space. Transforms
-- operate on both nodes and actions; a touched row and its focus never diverge.
local function portrait_page(draw,arrange)
    return function(ctx)
        local w,h=ctx.width,ctx.height
        if w>=h or ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused) then return draw(ctx) end
        ctx.width,ctx.height=1024,768
        local scene=draw(ctx)
        ctx.width,ctx.height=w,h
        local unit=math.min(w/1024,h/1360)
        local left,top=(w-unit*1024)/2,(h-unit*1360)/2
        local function place(n)
            local x,y=n.x,n.y
            local dx,dy,k
            if y<64 then dx,dy,k=0,18,1
            elseif y>=700 then dx,dy,k=0,576,1 end
            if arrange then
                local a,b,c=arrange(ctx,n,x,y)
                if a~=nil then dx,dy,k=a,b,c end
            end
            if dx==nil then dx,dy,k=0,260,1 end
            k=k or 1
            n.x,n.y=left+(dx+x*k)*unit,top+(dy+y*k)*unit
            n.width,n.height=n.width*k*unit,n.height*k*unit
            for _,key in ipairs({"fontSize","radius","focusInset","strokeWidth","knobRadius","cellGap"}) do
                if n[key] then n[key]=n[key]*k*unit end
            end
        end
        for _,n in ipairs(scene.nodes) do place(n) end
        for _,a in ipairs(scene.actions or {}) do place(a) end
        scene.width,scene.height=w,h
        return scene
    end
end
-- END shared detail navigation

return {
    nav_themes = nav_themes,
    detail_back = detail_back,
    detail_tabs = detail_tabs,
    portrait_page = portrait_page,
}

end)
register("portrait", function(...) -- 4068
local machine_page = require("model").machine_page
local components_api = require("components")
local body = components_api.body
local mediaWidth = components_api.mediaWidth

local function portrait(ctx,n,x,y)
    local page=(ctx.state or {}).section or "fleet"
    if y<64 or y>=700 then return end
    if y<body.y then return 0,24,1 end
    -- Stack wide panels in the space between the device row and the fixed rail.
    local top,pitch=172,body.h+body.gap
    if machine_page(page) and ctx.hasDevices then
        if page=="camera" then
            if x<body.x+mediaWidth then
                local k=body.w/mediaWidth
                return body.x*(1-k),top-body.y*k,k
            end
            local base=962
            if n.id=="media-side" then n.width,n.height=body.w,306;return body.x-x,base-y,1 end
            if y>=600 then return -150,base+231-620,1 end
            if y>=380 then return -150,base+12-383,1 end
            n.width=n.width*1.6
            return -675,base+20-body.y,1
        end
        if page=="ams" then
            if n.id=="ams-surface" then n.height=1096;return 0,24,1 end
            if n.id:sub(1,6)=="spool-" then
                local i=tonumber(n.id:sub(7,7))-1
                local k,a=1.12,52+i*235
                local dx=161+(i%2)*460-a*k
                if n.id:sub(-3)=="-bg" then n.width=380;dx=dx-82.5*k end
                return dx,274+(i//2)*492-241*k,k
            end
            return 0,y>260 and 306 or 24,1
        end
        if page=="status" or page=="control" then
            local left=x<530
            local a,w=left and 28 or 537,left and 493 or 459
            local ratio=body.w/w
            local nx=body.x+(x-a)*ratio
            if not n.type then
                -- Inset shared segment edges to keep adjacent targets disjoint at fractional scales.
                nx=nx+.25
                n.width=n.width*ratio-.5
            elseif n.type=="icon" then nx=nx+(ratio-1)*n.width/2
            else
                if n.fontSize then n.fontSize=n.fontSize*1.12 end
                n.width=n.width*ratio
            end
            return nx-x,top+(left and 0 or pitch)-body.y,1
        end
    end
    if page=="fleet" and ctx.wallCount and ctx.wallCount>0 and not (ctx.state or {}).managePage then
        local count=ctx.wallCount
        local second=y>=426
        local right=x>=520
        if count<=2 or (count==3 and second) then
            local base=second and 728 or top
            local rel=y-(second and 426 or body.y)
            if n.height>240 then n.height=540
            elseif n.height>=100 then n.height=n.height*2 end
            if n.fontSize then n.fontSize=n.fontSize*1.15 end
            return 0,base-y+rel*2+((rel>0 and n.height<100) and 18 or 0),1
        end
        local slot=(second and 2 or 0)+(right and 1 or 0)
        local ratio=body.w/476
        local nx=body.x+(x-(right and 520 or 28))*ratio
        if n.type=="icon" then nx=nx+(ratio-1)*n.width/2
        else
            if n.fontSize then n.fontSize=n.fontSize*1.14 end
            n.width=n.width*ratio
        end
        local dy=top+slot*278-(second and 426 or body.y)
        return nx-x,dy,1
    end
    if n.height==body.h then n.height=1096;return 0,24,1 end
    -- Move whole rows (including their touch targets) into the taller panel.
    if page=="history" then
        local row=n.id:sub(1,4)=="log-" and tonumber(n.id:sub(5,5))
        if y>=570 then return 0,580,1 end
        if row then return 0,108+(row-1)*108+(n.id:sub(-5)=="-rule" and 0 or 46),1 end
        if n.id=="log-empty" then return 0,278,1 end
        return 0,y>=220 and 86 or 24,1
    end
    if page=="connection" then
        if y>=555 then return 0,580,1 end
        if y<228 then return 0,24,1 end
        if ctx.showDevice then return 0,24+math.floor((y-180)*1.36),1 end
        return 0,82+math.floor((y-228)/72)*104,1
    end
    if page=="fleet" and (ctx.state or {}).managePage then
        return 0,56+math.floor((y-182)/101)*119,1
    end
    return 0,308,1
end

return {
    portrait = portrait,
}

end)
register("render", function(...) -- 6024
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

end)
register("ui", function(...) -- 11089
-- DSC Card UI / 1.3. Copy to modules/ui.lua in a portable card.
-- Coordinates, actions and focus share one transform. No network or storage access.
local ui={}
local palettes={
 dark={soft="#2C2E32",mint="#253C36",sky="#26364A",gold="#423525",iris="#373145",rose="#452E32",violet="#C7ABF9",bg="#18191B",panel="#222326",rail="#111214",fill="#333539",line="#393B40",fg="#F6F7F9",muted="#B5B9C0",good="#89CDB0",info="#99BBF0",warn="#F5BF7B",bad="#F89994"},
 light={soft="#F1F3F5",mint="#DEF2E9",sky="#E5EEFC",gold="#FDF0D6",iris="#F0E9FC",rose="#FFE7E5",violet="#7141AC",bg="#F1F2F4",panel="#FFFFFF",rail="#E6E8EB",fill="#CDD2D9",line="#DEE1E5",fg="#181A1F",muted="#565B64",good="#247454",info="#345FA4",warn="#92550E",bad="#B93B36"}
}
function ui.limit(i,n) return math.max(1,math.min(math.floor(tonumber(i) or 1),n)) end
function ui.pct(n) return type(n)=="number" and string.format("%.0f%%",n) or "—" end
function ui.age(n)
 if not n or n<0 then return "" end
 if n<60 then return "刚刚" end
 if n<3600 then return math.floor(n/60).." 分钟前" end
 if n<86400 then return math.floor(n/3600).." 小时前" end
 return math.floor(n/86400).." 天前"
end
-- The native and SVG renderers both position text from the top. Keep a
-- single text line within the touch box; shorten labels at UTF-8 boundaries.
local function single(value,ems)
 local label=tostring(value or "")
 if #label<=ems then return label end
 local width,cut=0,1
 for pos,code in utf8.codes(label) do
  if width<=ems-1.05 then cut=pos end
  width=width+(code>127 and 1.02 or code==32 and .33 or (code==87 or code==77) and .96 or .62)
  if width>ems then return label:sub(1,cut-1).."…" end
 end
 return label
end
function ui.compact(n)
 if type(n)~="number" then return "—" end
 if n>=1000000 then return string.format("%.1fM",n/1000000) end
 if n>=10000 then return string.format("%.1fk",n/1000) end
 return string.format("%.0f",n)
end
function ui.elapsed(seconds)
 if not seconds then return "—" end
 local n=math.floor(math.max(0,seconds))
 if n>=86400 then return math.floor(n/86400).." 天 "..math.floor(n/3600)%24 .." 小时" end
 if n>=3600 then return math.floor(n/3600).." 小时 "..math.floor(n/60)%60 .." 分" end
 if n>=60 then return math.floor(n/60).." 分 "..n%60 .." 秒" end
 return n.." 秒"
end
function ui.status(feed)
 if feed.error then return feed.error end
 if feed.loading then return "正在更新" end
 if feed.stale then return "上次数据" end
 if feed.age then return feed.age<60 and "刚刚更新" or ui.age(feed.age).."更新" end
 return "等待采集"
end
function ui.attachScroll(d,ctx,scene,sy)
 -- One clipped vertical lane, backed by a bounded set of complete rows.
 -- The host moves the lane inside [minOffset,maxOffset] without calling Lua.
 -- Indices in the wire format are zero-based, ends exclusive. Return Lua rows.
 local lane
 d.canScroll=type(ctx.scrollOffsets)=="table" and not d.small
 function d.window(key,top,height,rows,pitch,gap,budget)
  assert(d.canScroll and not lane and not scene.scroll and rows>=1 and pitch>0)
  local px=function(v) return math.floor(v*sy+.5) end
  local y=px(top);local vh=px(top+height)-y
  local extent=math.max(vh,px(rows*pitch-(gap or 0)))
  local offset=math.max(0,math.min(extent-vh,math.floor((ctx.scrollOffsets[key] or 0)+.5)))
  local visible=math.ceil(height/pitch)
  local size=math.min(rows,math.max(visible+1,budget or visible+2))
  local start=math.max(0,math.min(rows-size,math.floor((offset+vh/2)/(sy*pitch)-size/2+.5)))
  local finish=start+size
  lane={key=key,top=y,height=vh,extent=extent,offset=offset,
   minOffset=math.min(offset,px(start*pitch)),maxOffset=math.max(offset,math.min(extent,px(finish*pitch))-vh),
   nodeStart=#scene.nodes,actionStart=#scene.actions}
  return start+1,finish,(y-offset)/sy+start*pitch
 end
 function d.endWindow()
  assert(lane);lane.nodeEnd=#scene.nodes;lane.actionEnd=#scene.actions
  if lane.extent>lane.height then scene.scroll=lane end
  lane=nil
 end
 d.checkWindow=function() assert(not lane,"call endWindow before finish") end
end
function ui.new(ctx)
 local small=ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused)
 local portrait=not small and ctx.width<ctx.height
 local w,h=small and 548 or portrait and 768 or 1024,small and 322 or portrait and 1024 or 768
 local sx,sy=ctx.width/w,ctx.height/h
 local scale=math.min(sx,sy)
 local p=palettes[ctx.theme] or palettes.dark
 local scene={width=ctx.width,height=ctx.height,background=small and p.panel or p.bg,nodes={},actions={}}
 local d={p=p,w=w,h=h,small=small,portrait=portrait}
 local function put(node,id,x,y,a,b)
  node.id=id;node.x=x*sx;node.y=y*sy;node.width=a*sx;node.height=b*sy
  scene.nodes[#scene.nodes+1]=node
 end
 function d.text(id,x,y,a,b,label,size,c,align)
  local height=math.min(b,1.36*size*scale/sy)
  local text=single(label,a*sx/(size*scale))
  put({type="text",text=text,fontSize=size*scale,color=c or p.fg,align=align or "left"},id,x,y+(b-height)*.5,a,height)
 end
 function d.box(id,x,y,a,b,c,r,motion)
  put({type="rect",color=c or p.panel,radius=(r or 16)*scale,motion=motion},id,x,y,a,b)
 end
 function d.line(id,x,y,a) d.box(id,x,y,a,1,p.line,0) end
 function d.meter(id,x,y,a,percent,c,thickness)
  local t=thickness or 6
  if type(percent)~="number" then d.box(id,x,y,a,t,p.line,t/2);return end
  put({type="progress",radius=t/2*scale,value=math.max(0,math.min(1,percent/100)),background=p.line,color=c or p.good},id,x,y,a,t)
 end
 function d.icon(id,x,y,size,icon,c)
  put({type="icon",icon=icon,color=c or p.muted},id,x,y,size*scale/sx,size*scale/sy)
 end
 -- Geometric marks are kept round even on a wide preview tile.
 function d.dot(id,x,y,size,color)
  local a,b=size*scale/sx,size*scale/sy
  d.box(id,x-a/2,y-b/2,a,b,color,size/2)
 end
 function d.symbol(id,x,y,size,icon,color,fill)
  d.box(id.."-base",x,y,size,size,fill or p.soft,size*.31)
  local k=size*.54
  d.icon(id,x+(size-k*scale/sx)/2,y+(size-k*scale/sy)/2,k,icon,color or p.fg)
 end
 function d.tag(id,x,y,a,b,label,c,fill)
  d.box(id.."-base",x,y,a,b,fill or p.soft,b/2)
  d.text(id,x+5,y,a-10,b,label,b>30 and 16 or 14,c or p.fg,"center")
 end
 function d.plot(id,x,y,a,b,values,c,lo,hi,shade)
  if values and #values>1 then
   -- The protocol bounds geometry (including the axes) at 8192. Retain
   -- proportions for large data counters without losing the displayed units.
   if lo and hi and hi>lo and (math.abs(lo)>8192 or math.abs(hi)>8192) then
    local out={}
    for i,v in ipairs(values) do out[i]=(v-lo)/(hi-lo) end
    values=out;lo=0;hi=1
   end
   put({type="sparkline",values=values,strokeWidth=2.5*scale,color=c or p.info,
    rangeMin=lo,rangeMax=hi,background=shade and p.panel or nil},id,x,y,a,b)
  end
 end
 function d.section(id,x,y,a,icon,title,accent,caption)
  d.icon(id.."-mark",x,y+5,22,icon,accent or p.muted)
  d.text(id.."-title",x+32,y,a*.60-32,32,title,20)
  if caption then d.text(id.."-caption",x+a*.60,y,a*.40,32,caption,16,p.muted,"right") end
 end
 function d.action(id,x,y,a,b,label,nav)
  local item={id=id,x=x*sx,y=y*sy,width=a*sx,height=b*sy,label=label,navigation=nav}
  scene.actions[#scene.actions+1]=item;return item
 end
 function d.button(id,x,y,a,b,label,primary,nav)
  d.box(id.."-box",x,y,a,b,primary and p.fg or p.fill,12)
  d.text(id.."-title",x+6,y,a-12,b,label,18,primary and p.bg or p.fg,"center")
  return d.action(id,x,y,a,b,label,nav)
 end
 local identity
 function d.title(title,status,color,refresh,icon,backId)
  identity=icon
  if small then
   if icon then d.icon("title-mark",24,22,24,icon,p.fg) end
   local x=icon and 58 or 24
   d.text("title",x,15,288-x,38,title,21)
   d.text("status",290,17,w-314,34,status,15,color or p.muted,"right")
  else
   d.box("back-box",24,14,48,48,p.panel,24)
   d.icon("back-arrow",35,25,26,"chevron-left",p.fg)
   if backId then d.action(backId,24,14,48,48,"返回") else d.action("back",24,14,48,48,"返回","home") end
   d.text("title",90,12,262,52,title,28)
   local right=w-(refresh and 156 or 28)
   d.text("status",356,15,right-356,46,status,17,color or p.muted,"right")
   if refresh then
    d.box("refresh-box",w-136,14,108,48,p.panel,14)
    d.icon("refresh-mark",w-118,28,20,"refresh-cw",p.fg)
    d.text("refresh-label",w-86,14,54,48,"刷新",18)
    d.action("refresh",w-136,14,108,48,"刷新")
   end
  end
 end
 function d.avatar(id,x,y,size,parts)
  if type(parts)=="table" and #parts==4 then
   put({type="avatar",palette=parts},id,x,y,size*scale/sx,size*scale/sy)
  else d.symbol(id,x,y,size,"github",p.fg,p.soft) end
 end
 function d.calendar(id,x,y,a,b,cal)
  local colors=ctx.theme=="light" and {"#E4EBE8","#AAE4BE","#61CA92","#27A369","#11754C"} or {"#363B3C","#19513F","#287D57","#45B77A","#8FE6A6"}
  local gap=(small and 1.8 or 3)*scale
  put({type="heatmap",values=cal.levels,palette=colors,color=p.muted,cellGap=math.min(gap,32),startWeekday=cal.weekday or 0},id,x,y,a,b)
  return colors
 end
 ui.attachScroll(d,ctx,scene,sy)
 -- Fixed width navigation, independent of the number of objects in the list.
 function d.pager(page,pages,y)
  if pages<=1 then return end
  local x=w-216
  d.text("paging",x+49,y,90,46,page.." / "..pages,17,p.muted,"center")
  for _,side in ipairs({-1,1}) do
   local left=side<0;local ax=left and x or x+142
   local enabled=page+side>=1 and page+side<=pages
   local id=left and "page-prev" or "page-next"
   d.box(id.."-box",ax,y,46,46,enabled and p.panel or p.bg,14)
   d.icon(id.."-arrow",ax+12,y+12,22,left and "chevron-left" or "chevron-right",enabled and p.fg or p.fill)
   if enabled then d.action(id,ax,y,46,46,left and "上一页" or "下一页") end
  end
 end
 function d.empty(label,help,icon)
  local k=small and 54 or 88;local y=small and 90 or h*.5-100
  d.symbol("empty-symbol",(w-k)/2,y,k,icon or identity or "info",p.muted,small and p.soft or p.panel)
  d.text("empty",24,y+k+13,w-48,small and 38 or 54,label,small and 23 or 31,p.fg,"center")
  d.text("guide",24,y+k+(small and 54 or 76),w-48,34,help,small and 16 or 19,p.muted,"center")
  return d.finish()
 end
 function d.tabs(labels,index)
  if #labels<2 then return end
  local y=h-60;local width=(w-56)/#labels
  d.line("tabs-rule",28,h-72,w-56);d.box("tabs-rail",28,y,w-56,48,p.rail,13)
  d.box("tabs-selected",32+(index-1)*width,y+4,width-8,40,p.fill,10,"selection")
  for i,label in ipairs(labels) do
   local x=28+(i-1)*width
   d.text("tab-label-"..i,x+4,y,width-8,48,label,17,i==index and p.fg or p.muted,"center")
   d.action("tab-"..i,x,y,width,48,label).tabSelected=i==index
  end
 end
 function d.finish()
  d.checkWindow()
  local a=ctx.focused and scene.actions[(ctx.actionFocus or -1)+1]
  if a then
   local inset=3*scale
   scene.nodes[#scene.nodes+1]={type="rect",id="encoder-focus",x=a.x+inset,y=a.y+inset,width=a.width-2*inset,height=a.height-2*inset,
    color=p.fg,radius=10*scale,motion="action-focus",focusInset=inset,opacity=.13}
  end
  return scene
 end
 return d
end
function ui.page(ctx,event)
 if event.type=="action" and string.sub(event.id or "",1,4)=="tab-" then return {page=tonumber(string.sub(event.id,5)) or 1} end
end
return ui

end)
register("views.connection", function(...) -- 4298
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

end)
register("views.control", function(...) -- 6964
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

end)
register("views.fleet", function(...) -- 10893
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

end)
register("views.history", function(...) -- 3897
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

end)
register("views.materials", function(...) -- 2235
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

end)
register("views.media", function(...) -- 3866
local clip = require("canvas").clip
local model_api = require("model")
local status = model_api.status
local live = model_api.live
local progress = model_api.progress
local duration = model_api.duration
local components_api = require("components")
local body = components_api.body
local temp = components_api.temp
local metric = components_api.metric
local percent = components_api.percent
local segment = components_api.segment
local mediaWidth = components_api.mediaWidth

local function media_view(d,item,ctx)
    local p,s=d.p,status(item)
    local cover=(ctx.state or {}).cover
    local m=ctx.printers.media or {}
    local active=m.id==item.profile.id and m.kind==(cover and "cover" or "camera")
    local ready=active and m.ready and live(s)
    local mainW,pad=mediaWidth,20
    local x,y=body.x+pad,body.y+pad
    local w,h=mainW-2*pad,body.h-2*pad-64
    d.box("media-panel",body.x,body.y,mainW,body.h,p.panel,body.r)
    d.box("media-tabs",x,y,w,48,d.nav.rail,11)
    segment(d,"view-camera",x,y,w/2,"实时监控",not cover,true)
    segment(d,"view-cover",x+w/2,y,w/2,"模型预览",cover,true)
    y=y+64
    local cx,cy=x+w/2,y+h/2
    local playable=live(s) and item.profile.kind=="bambu" and ctx.printers.available
    if ready then
        d.box("printer-media",x,y,w,h,p.bg,0,m.frame)
    else
        d.box("media-viewport",x,y,w,h,p.bg,12)
        if not cover and playable and not active then
            d.icon("media-play",cx-32,cy-32,64,"circle-play",p.fg)
        else
            d.icon("media-icon",cx-24,cy-52,48,cover and "file-text" or "monitor",p.muted)
            local msg=not live(s) and "等待设备连接" or active and m.message
                or cover and "正在加载模型…" or "当前设备无法预览"
            d.text("media-off",x,cy+6,w,44,clip(msg,24),21,p.muted,"center")
        end
    end
    if not cover and playable then
        d.action("media-toggle",x,y,w,h,active and "暂停监控" or "播放监控",
            {type=active and "camera.stop" or "camera.play",printerId=item.profile.id})
    end
    local side=body.x+mainW+body.gap
    x,w=side+pad,body.w-mainW-body.gap-2*pad
    d.box("media-side",side,body.y,w+2*pad,body.h,p.panel,body.r)
    local label=live(s) and s.jobName or nil
    local title=clip(label,21,live(s) and (s.state=="idle" and "暂无打印任务" or "当前任务") or "等待打印机上报")
    local head=clip(title,10)
    if head~=title then
        local pos=utf8.offset(head,-1)
        -- Prefer breaking at the last filename separator rather than splitting a word.
        for i=pos-1,math.max(1,pos-5),-1 do
            local c=head:sub(i,i)
            if c=="_" or c=="-" or c==" " then pos=i+1;break end
        end
        d.text("media-label",x,170,w,32,title:sub(1,pos-1),20)
        d.text("media-tail",x,201,w,32,clip(title:sub(pos),10),20)
    else d.text("media-label",x,170,w,45,title,20) end
    d.text("media-progress",x,244,w,78,percent(progress(s)),52,p.fg)
    d.progress("media-bar",x,340,w,8,progress(s),p.green)
    local function row(id,top,caption,text)
        d.text(id.."-caption",x,top,60,40,caption,19,p.muted)
        d.text(id,x+60,top,w-60,40,text,20,p.fg,"right")
    end
    local layer=metric(s,"currentLayer")
    if not d.compact then row("media-layer",383,"层数",layer and layer.." / "..(metric(s,"totalLayers") or "—") or "—") end
    local remaining=metric(s,"remainingSeconds")
    if remaining and (s.state=="printing" or s.state=="paused") then
        row("media-time",455,"剩余",duration(remaining))
    else
        row("media-nozzle",455,"喷嘴",temp(live(s) and (s.nozzle or {}).actual))
    end
    if d.detailed then row("media-bed",527,"热床",temp(live(s) and (s.bed or {}).actual)) end
    d.button("go-control",x,body.y+body.h-pad-48,w,"打开控制")
end

return {
    media_view = media_view,
}

end)
register("views.preview", function(...) -- 10098
local canvas_api = require("canvas")
local number = canvas_api.number
local clip = canvas_api.clip
local key = canvas_api.key
local model_api = require("model")
local status = model_api.status
local live = model_api.live
local route = model_api.route
local state_label = model_api.state_label
local badge = model_api.badge
local progress = model_api.progress
local duration = model_api.duration
local summary = model_api.summary
local error_or = model_api.error_or

local function adaptive(ctx,snapshot,items)
    local q=DSC.canvas(ctx);local w,h,p=q.w,q.h,q.p
    local showProgress,showTemp,showInfo=DSC.field(ctx,1),DSC.field(ctx,2),DSC.field(ctx,3)
    local printing,online=summary(items);local sorted={};local bad,paused=0,0
    for i,item in ipairs(items) do
        local s=status(item);local priority=not live(s) and 4 or (s.state=="error" or (s.issue and s.issue~="")) and 1 or s.state=="paused" and 2 or s.state=="printing" and 3 or 5
        if priority==1 then bad=bad+1 elseif priority==2 then paused=paused+1 end
        sorted[i]={i=i,rank=priority,item=item}
    end
    table.sort(sorted,function(a,b) if a.rank==b.rank then return a.i<b.i end;return a.rank<b.rank end)
    local caption,tone=q.caption(online.." / "..#items.." 在线")
    if bad>0 then caption,tone=bad.." 台异常",p.bad elseif paused>0 then caption,tone=paused.." 台暂停",p.warn end
    q.head("printer-3d","3D 打印机",caption,tone)
    if #items==0 then
        q.txt("preview-empty",20,h*.43,w-40,46,snapshot.scanning and "正在扫描局域网" or "暂无打印机",29)
        q.txt("preview-help",20,h*.43+50,w-40,30,error_or(snapshot,"打开详情添加设备"),17,p.sub)
        return q.scene
    end
    local columns=q.wide and (#items==3 and 3 or math.min(2,#items)) or 1
    local lines=math.min(math.ceil(#items/columns),q.low and 1 or math.max(1,math.floor((h-53)/58)),math.floor(5/columns))
    local step=(h-60)/lines;local col=(w-40)/columns
    for i=1,math.min(#items,lines*columns) do
        local item=sorted[i].item;local s=status(item);local prefix="preview-"..key(item.profile.id)
        local x=20+((i-1)%columns)*col;local y=50+math.floor((i-1)/columns)*step;local ww=col-(columns>1 and 18 or 0)
        local pct=showProgress and progress(s);local label=state_label(s);local color=(sorted[i].rank==1 and p.bad or sorted[i].rank==2 and p.warn or not live(s) and p.muted or p.good)
        local function temp(k) local a=live(s) and number((s[k] or {}).actual);return a and string.format("%.0f°",a) or "—" end
        local narrow=ww<328
        local issue=live(s) and s.issue and s.issue~="" and s.issue
        local detail=issue or (showInfo and (live(s) and clip(s.jobName,28,route(item.profile)) or route(item.profile)) or "")
        if showTemp and live(s) and not issue then
            local t="喷嘴 "..temp("nozzle").."   热床 "..temp("bed")
            if step>=151 and not q.low then q.txt(prefix.."-temp",x,y+step-34,ww,25,t,16,p.sub)
            elseif not q.low and q.high and showInfo and ww>=412 then
                q.txt(prefix.."-temp",x+ww-265,y+step/2+1,154,24,t,14,p.sub,"right")
            elseif not q.low then detail=t end
        end
        if step>=151 or q.low then
            local a=math.min(110,step*.48,ww*.31);local room=(pct and not narrow) and ww-a-14 or ww
            local mid=y+math.max(65,math.min(122,step*(narrow and .37 or .42)))
            q.txt(prefix.."-name",x,mid-63,room,40,clip(item.profile.name,room/25-1),25)
            local layers=DSC.field(ctx,4) and q.high and columns==3 and ww>=260 and pct and not issue and sorted[i].rank~=1
                and number(s.currentLayer) and number(s.totalLayers) and s.totalLayers>0
                and string.format("%.0f / %.0f 层",s.currentLayer,s.totalLayers)
            if layers and (utf8.len(layers)-1)*10+15>ww-164 then layers=nil end
            q.txt(prefix.."-state",x,mid-21,layers and 92 or room,29,label,18,color)
            if layers then q.txt(prefix.."-layers",x+94,mid-19,ww-164,25,layers,15,p.sub,"center") end
            if detail~="" then q.txt(prefix.."-job",x,mid+13,room,27,clip(detail,room/16-1),16,issue and p.bad or p.sub) end
            if DSC.field(ctx,4) and q.high and live(s) and showProgress and step>=248 then
                local layers=number(s.currentLayer) and number(s.totalLayers) and s.totalLayers>0 and string.format("%.0f / %.0f 层",s.currentLayer,s.totalLayers)
                local timed=(s.state=="printing" or s.state=="paused") and number(s.remainingSeconds)
                if layers or timed then q.txt(prefix.."-eta",x,mid+70,ww,27,(layers and layers.."    " or "")..(timed and ("剩余 "..duration(timed)) or ""),16,p.sub) end
            end
            if pct and narrow then
                q.txt(prefix.."-pct",x+ww-70,mid-21,70,29,string.format("%.0f%%",pct),18,p.fg,"right")
                q.meter(prefix.."-meter",x,mid+50,ww,pct/100,q.ink,5)
            elseif pct then
                q.ring(prefix.."-ring",x+ww-a,mid-a/2,a,pct/100,q.ink,6)
                q.txt(prefix.."-pct",x+ww-a,mid-19,a,38,string.format("%.0f%%",pct),math.min(24,a*.26),p.fg,"center")
            end
        else
            local base=y+(step-54)/2
            q.txt(prefix.."-name",x,base,ww-183,29,clip(item.profile.name,(ww-183)/20-1),20)
            q.txt(prefix.."-state",x+ww-179,base,108,29,label,16,color,"right")
            local room=ww-(showTemp and live(s) and not issue and q.high and showInfo and ww>=412 and 270 or 123)
            if detail~="" then q.txt(prefix.."-job",x,base+28,room,24,clip(detail,room/15-1),15,issue and p.bad or p.sub) end
            if pct then
                q.txt(prefix.."-pct",x+ww-67,base,67,29,string.format("%.0f%%",pct),18,p.fg,"right")
                q.meter(prefix.."-meter",x+ww-101,base+37,101,pct/100,q.ink,5)
            end
        end
        if i>columns then q.box(prefix.."-rule",x,y,ww,1,p.line) end
    end
    if columns==2 then q.box("divider",w/2-10,60,1,h-88,p.line) end
    return q.scene
end
local function preview(d,snapshot,items)
    local p = d.p
    local printing, online = summary(items)
    d.icon("preview-icon",25,24,26,"printer-3d")
    d.text("preview-title",64,17,275,42,"3D 打印机",26)
    d.text("preview-count",367,21,155,37,#items.." 台设备",20,p.muted,"right")
    d.box("preview-header-rule",26,69,496,1,p.line)
    if #items == 0 then
        local label = "暂无打印机"
        if not snapshot.available then label = "打印机服务不可用"
        elseif snapshot.scanning then label = "正在扫描局域网" end
        d.text("preview-empty",26,111,496,50,label,31)
        d.text("preview-help",26,174,496,36,error_or(snapshot,"打开详情添加设备"),20,p.muted)
    elseif #items==1 then
        local it=items[1];local s=status(it);local value=progress(s);local _,tone=state_label(s)
        d.text("preview-machine",26,80,355,45,clip(it.profile.name,13),26)
        badge(d,"preview-badge",391,87,139,s)
        d.text("preview-job",26,130,340,32,live(s) and clip(s.jobName,16,"暂无打印任务") or "等待设备连接",19,p.muted)
        d.text("preview-pct",364,122,158,55,value and string.format("%.0f%%",value) or "—",39,p.fg,"right")
        d.progress("preview-progress",26,188,496,9,value,p[tone])
        local layer=live(s) and number(s.currentLayer)
        d.text("preview-layer",26,208,260,42,layer and (layer..(number(s.totalLayers) and " / "..s.totalLayers or "").." 层") or "",20,p.muted)
        local eta=live(s) and (s.state=="printing" or s.state=="paused") and number(s.remainingSeconds)
        d.text("preview-time",275,208,247,42,eta and "剩余 "..duration(eta) or route(it.profile),20,p.muted,"right")
    else
        -- Rank the overview only. Never change selection or the order of the device list.
        local groups={{},{},{},{},{}}
        for _,item in ipairs(items) do
            local s=status(item)
            local rank=not live(s) and 4 or s.state=="error" and 1 or s.state=="paused" and 2
                or s.state=="printing" and 3 or 5
            groups[rank][#groups[rank]+1]=item
        end
        local top={}
        for _,group in ipairs(groups) do
            for _,entry in ipairs(group) do if #top<3 then top[#top+1]=entry end end
        end
        for i,item in ipairs(top) do
            local s, id = status(item), "preview-"..key(item.profile.id)
            local y = 77+(i-1)*63
            local value = progress(s)
            d.text(id.."-name",26,y,206,32,clip(item.profile.name,9),23)
            local extra = live(s) and clip(s.jobName,12,route(item.profile)) or route(item.profile)
            d.text(id.."-job",26,y+30,206,25,extra,17,p.muted)
            badge(d,id.."-state",239,y+9,127,s)
            if value then
                local _, color = state_label(s)
                d.text(id.."-pct",449,y+1,73,28,string.format("%.0f%%",value),21,p.fg,"right")
                d.progress(id.."-progress",377,y+15,67,6,value,p[color])
                if number(s.remainingSeconds) then
                    d.text(id.."-remaining",375,y+32,147,26,duration(s.remainingSeconds),16,p.muted,"right")
                end
            end
            if i < 3 and i < #items then d.box(id.."-rule",26,y+60,496,1,p.line) end
        end
    end
    d.box("preview-footer-rule",26,265,496,1,p.line)
    local errors,paused=0,0
    for _,entry in ipairs(items) do
        local s=status(entry)
        if live(s) and s.state=="error" then errors=errors+1
        elseif live(s) and s.state=="paused" then paused=paused+1 end
    end
    local foot=errors>0 and (errors.." 台异常") or paused>0 and (paused.." 台暂停") or printing.." 台打印中"
    d.text("preview-summary",26,275,310,35,foot.."  ·  "..online.." 台在线",19,errors>0 and p.red or paused>0 and p.amber or p.muted)
    d.text("preview-open",337,275,185,35,#items == 0 and "添加设备" or "查看全部",20,p.fg,"right")
end

-- All seven pages share the same bounds, including when there is only one device.

return {
    preview = preview, adaptive=adaptive,
}

end)
register("views.status", function(...) -- 6799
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

end)
register = nil
-- card.lua
local portrait_page = require("navigation").portrait_page
local render = require("render").render
local on_event = require("events").on_event
local portrait = require("portrait").portrait

local ui = require("ui")
local standard=portrait_page(render,portrait)
local function responsive(ctx)
    ctx.attachScroll=ui.attachScroll
    local state,feed=ctx.state or {},ctx.printers or {}
    local page=state.section or "fleet"
    local tall=ctx.height>ctx.width and (ctx.surface=="detail" or (not ctx.surface and ctx.focused))
    ctx.tall=nil
    -- Position virtual rows in native portrait coordinates. Projecting each
    -- row by its moving y-coordinate would reclassify rows as headers/tabs.
    if tall and (page=="status" or ctx.scrollOffsets and ((page=="fleet" and (#(feed.printers or {})>0 or #(feed.cloud and feed.cloud.devices or {})>0))
      or page=="history" or (page=="connection" and not state.connectionDevice and #(feed.candidates or {})>0))) then
        ctx.tall=true;return render(ctx)
    end
    return standard(ctx)
end
local entry={render=responsive,on_event=on_event}
if DSC then return DSC.bind("printers",entry) end
return entry
