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
-- Each card is independently installable; drawing and hit testing use one logical canvas.
local light={bg="#F6F6F5",panel="#FFFFFF",rail="#EBEBEA",select="#DADAD9",line="#CFCFCD",fg="#202020",muted="#626260",blue="#306A99",green="#366E54",amber="#895E20"}
local dark={bg="#19191B",panel="#232325",rail="#202023",select="#38383B",line="#424245",fg="#F3F3F2",muted="#ACACAD",blue="#8DBADE",green="#90C6A8",amber="#E4BB75"}
local function canvas(ctx)
    local small=ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused)
    local sx,sy=ctx.width/(small and 548 or 1024),ctx.height/(small and 322 or 768)
    local scale=math.min(sx,sy)
    local p=ctx.theme=="light" and light or dark
    local scene={width=ctx.width,height=ctx.height,background=small and p.panel or p.bg,nodes={},actions={}}
    local d={p=p,scene=scene,small=small}
    function d.node(n)
        n.x,n.y,n.width,n.height=n.x*sx,n.y*sy,n.width*sx,n.height*sy
        for _,key in ipairs({"fontSize","radius","focusInset","strokeWidth"}) do if n[key] then n[key]=n[key]*scale end end
        scene.nodes[#scene.nodes+1]=n
    end
    function d.text(id,x,y,w,h,value,size,color,align)
        d.node({id=id,type="text",x=x,y=y,width=w,height=h,text=tostring(value or "—"),fontSize=size,color=color or p.fg,align=align or "left"})
    end
    function d.box(id,x,y,w,h,color,r,motion)
        d.node({id=id,type="rect",x=x,y=y,width=w,height=h,color=color,radius=r or 0,motion=motion})
    end
    function d.icon(id,x,y,size,name,color)
        d.node({id=id,type="icon",x=x,y=y,width=size,height=size,icon=name,color=color or p.fg})
    end
    local focus
    function d.action(id,x,y,w,h,label,command,nav)
        if not small and ctx.focused and ctx.actionFocus==#scene.actions then focus={x=x,y=y,w=w,h=h} end
        scene.actions[#scene.actions+1]={id=id,x=x*sx,y=y*sy,width=w*sx,height=h*sy,label=label,clock=command,navigation=nav}
        return scene.actions[#scene.actions]
    end
    function d.header(title,sub,editor)
        local navigation
        if not editor then navigation="home" end
        detail_back(d,ctx.theme,"back",navigation)
        d.text("title",133,15,240,40,title,27)
        if sub then d.text("subtitle",297,23,220,25,sub,16,p.muted) end
    end
    function d.finish()
        if not small then
            local a=focus or {x=18,y=12,w=96,h=44}
            d.node({id="encoder-focus",type="rect",x=a.x+3,y=a.y+3,width=a.w-6,height=a.h-6,color=(nav_themes[ctx.theme] or nav_themes.dark).focus,radius=11,opacity=focus and .13 or 0,motion="action-focus",focusInset=3})
        end
        return scene
    end
    return d
end
local function number(n) return type(n)=="number" and n==n and math.abs(n)<1e15 and n or nil end
local function fmt(n,format) return number(n) and string.format(format,n) or "—" end
local function clip(s,n)
    if type(s)~="string" or s=="" then return "—" end
    local at=utf8.offset(s,n+1);return at and s:sub(1,at-1).."…" or s
end
local tabs={{"performance","性能","activity"},{"connection","连接","network"},{"device","设备","monitor"}}
local metrics={{"cpu","CPU","cpu","CPU 占用"},{"memory","内存","memory-stick","内存占用"},{"temperature","温度","thermometer","设备温度"}}
local function resources(s)
    local used,total=number(s.memoryUsedMb),number(s.memoryTotalMb)
    return {cpu=number(s.cpuPercent),memory=used and total and total>0 and used/total*100 or nil,temperature=number(s.temperatureC)}
end
local function metric_value(k,n) return fmt(n,k=="temperature" and "%.0f°C" or "%.0f%%") end
local function uptime(seconds)
    if not number(seconds) then return "—" end
    local hours=math.floor(seconds/3600)
    if hours>=24 then return string.format("%d 天 %d 小时",hours//24,hours%24) end
    return string.format("%d 小时 %d 分",hours,math.floor(seconds/60)%60)
end
local function space(used,total)
    return number(used) and number(total) and total>0 and string.format("%.1f / %.1f MiB",used,total) or "—"
end
local function host(s)
    if s.hostConnected==nil then return "状态未知" end
    if not s.hostConnected then return "未连接" end
    return ({usb="USB 已连接",lan="局域网已连接"})[s.hostTransport] or "已连接"
end
local function screen(s)
    if not number(s.displayWidth) or not number(s.displayHeight) then return "—" end
    local label=string.format("%d × %d",s.displayWidth,s.displayHeight)
    return number(s.refreshHz) and s.refreshHz>0 and label..string.format(" · %.0f Hz",s.refreshHz) or label
end
local function samples(s,k)
    local name=({cpu="cpuHistory",memory="memoryHistory",temperature="temperatureHistory"})[k]
    local out={}
    for _,point in ipairs(s[name] or {}) do
        local age=number(point.ageSeconds)
        local val=number(point[k=="temperature" and "temperatureC" or "percent"])
        if age and age>=0 and age<=60 and val then out[#out+1]={age=age,v=val} end
    end
    table.sort(out,function(a,b) return a.age>b.age end)
    return out
end
local function draw_plot(d,points,metric,x,y,w,h,show_axis)
    local p=d.p
    local low,high,sum=nil,nil,0
    for _,pt in ipairs(points) do
        low=math.min(low or pt.v,pt.v);high=math.max(high or pt.v,pt.v);sum=sum+pt.v
    end
    local min,max=0,100
    if metric=="temperature" and low then
        min=math.floor(low/10)*10;max=math.max(min+10,math.ceil(high/10)*10)
    end
    for i=0,2 do
        local gy=y+h*i/2
        d.box("grid-"..i,x,gy,w,1,p.line)
        if show_axis and (metric~="temperature" or low) then d.text("axis-"..i,x-54,gy-12,48,25,metric_value(metric,max-(max-min)*i/2),15,p.muted,"right") end
    end
    local series,xs,previous,idx={},{},nil,0
    local function segment()
        if #series>=2 then
            idx=idx+1
            d.node({id="plot-"..idx,type="sparkline",x=x,y=y,width=w,height=h,values=series,xValues=xs,rangeMin=min,rangeMax=max,color=d.plotInk or p.blue,strokeWidth=2})
        end
        series,xs={},{}
    end
    for _,pt in ipairs(points) do
        if previous and previous-pt.age>3 then segment() end
        series[#series+1]=pt.v;xs[#xs+1]=1-pt.age/60;previous=pt.age
    end
    segment()
    if idx==0 then d.text("plot-empty",x,y+h/2-14,w,30,#points==0 and "等待采样" or "正在采集趋势",17,p.muted,"center") end
    return low,high,#points>0 and sum/#points or nil
end
local function render(ctx)
    local d=canvas(ctx);local p=d.p
    local s=ctx.data.system or {};local state=ctx.state or {}
    local values=resources(s)
    local density=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed"
    local compact,detailed=density=="compact",density=="detailed"
    if d.small and DSC then
        local byField={}
        for i,m in ipairs(metrics) do
            local field=i==1 and 4 or i-1
            if DSC.field(ctx,field) then
                local k=m[1];local a=values[k];local vs,xs,peak={},{},nil
                for j,pt in ipairs(samples(s,k)) do
                    vs[j]=pt.v;xs[j]=1-pt.age/60
                    if not peak or pt.v>peak then peak=pt.v end
                end
                byField[field]={field=field,key=k,title=m[2],value=fmt(a,"%.0f"),unit=i==3 and "°C" or "%",series=vs,xs=xs,gap=3.001/60,
                    peakLabel=peak and (fmt(peak,"%.0f")..(i==3 and "°C" or "%")),
                    historyKey=i==1 and "plot" or nil,ratio=a and a/100,ink=({p.blue,p.green,p.amber})[i] or p.blue}
            end
        end
        return DSC.dashboard(ctx,"cpu","设备状态",host(s),DSC.ordered(ctx,byField,{4,1,2}),
            not compact and DSC.field(ctx,3) and "已运行  "..uptime(s.uptimeSeconds),DSC.field(ctx,5) and screen(s),nil,true)
    end
    if d.small then
        d.text("card-title",22,14,300,36,"设备状态",25)
        if ctx.data.demo then d.text("demo",370,18,152,24,"示例数据",14,p.muted,"right") end
        for i,m in ipairs(metrics) do
            local x=24+(i-1)*176
            d.text("name-"..m[1],x,66,150,23,m[2],16,p.muted)
            d.text("value-"..m[1],x,93,154,48,metric_value(m[1],values[m[1]]),37)
        end
        d.text("trend-label",24,160,260,28,"CPU · 最近 60 秒",16,p.muted)
        draw_plot(d,samples(s,"cpu"),"cpu",24,199,500,63,false)
        d.text("uptime",24,282,500,29,"已运行  "..uptime(s.uptimeSeconds),16,p.muted)
        return d.finish()
    end
    local section=state.section or "performance"
    if section~="connection" and section~="device" then section="performance" end
    d.header("设备状态")
    if ctx.dscCaption and ctx.dscStatus~="ready" then d.text("card-status",380,23,220,25,ctx.dscCaption,16,p.muted) end
    if ctx.data.demo then d.text("demo",790,29,191,29,"示例数据",17,p.muted,"right") end
    d.box("header-rule",28,77,968,1,p.line)
    local storage=space(s.dataUsedMiB,s.dataTotalMiB)
    if section=="performance" then
        local selected=state.metric;local index=selected=="memory" and 2 or selected=="temperature" and 3 or 1
        local k=metrics[index][1]
        d.plotInk=DSC and DSC.metricInk and (DSC.metricInk(ctx,index==1 and 4 or index-1) or DSC.ink(ctx,p.blue)) or p.blue
        d.box("metric-selection",28,107+(index-1)*91,244,82,p.select,11,"selection")
        d.box("metric-indicator",28,116+(index-1)*91,4,64,d.plotInk,2,"selection")
        for i,m in ipairs(metrics) do
            local y=107+(i-1)*91
            d.icon("icon-"..m[1],42,y+27,28,m[3])
            local caption=detailed and i==2 and number(s.memoryTotalMb) and number(s.memoryUsedMb)
            d.text("label-"..m[1],87,y+(caption and 13 or 23),79,37,m[2],21)
            d.text("metric-"..m[1],164,y+18,94,41,metric_value(m[1],values[m[1]]),26,p.fg,"right")
            if caption then
                d.text("memory-caption",87,y+49,172,25,string.format("%.0f / %.0f MiB",s.memoryUsedMb,s.memoryTotalMb),15,p.muted)
            end
            d.action("select-"..m[1],28,y,244,82,m[2])
        end
        d.box("divider",292,100,1,410,p.line)
        d.box("uptime-line",28,391,244,1,p.line)
        d.text("uptime-label",31,415,76,30,"已运行",18,p.muted)
        d.text("uptime",101,414,164,36,uptime(s.uptimeSeconds),21,p.fg,"right")
        d.text("metric-title",318,96,330,40,metrics[index][4],25)
        local points=samples(s,k)
        local window=detailed and #points>0 and ("最近 60 秒  ·  "..#points.." 个样本") or "最近 60 秒"
        d.text("window",666,98,321,30,window,17,p.muted,"right")
        d.text("current",315,135,658,76,metric_value(k,values[k]),58)
        local axis=compact and 478 or 399
        local low,high,avg=draw_plot(d,points,k,376,226,608,axis-235,true)
        d.text("axis-start",357,axis,150,28,"60 秒前",15,p.muted)
        if not compact then d.text("axis-middle",602,axis,156,28,"30 秒前",15,p.muted,"center") end
        d.text("axis-end",849,axis,140,28,"现在",15,p.muted,"right")
        local stats
        if k=="cpu" then stats={{"当前频率",number(s.cpuFrequencyMhz) and string.format("%.3f GHz",s.cpuFrequencyMhz/1000) or "—"},{"平均负载",metric_value(k,avg)},{"峰值负载",metric_value(k,high)}}
        elseif k=="memory" then stats={{"已用内存",fmt(s.memoryUsedMb,"%.0f MiB")},{"可用内存",number(s.memoryUsedMb) and number(s.memoryTotalMb) and fmt(math.max(0,s.memoryTotalMb-s.memoryUsedMb),"%.0f MiB") or "—"},{"内存总量",fmt(s.memoryTotalMb,"%.0f MiB")}}
        else stats={{"最低温度",metric_value(k,low)},{"平均温度",metric_value(k,avg)},{"最高温度",metric_value(k,high)}} end
        for i,row in ipairs(compact and {} or stats) do local x=319+(i-1)*227
            d.text("stat-label-"..i,x,444,220,28,row[1],17,p.muted)
            d.text("stat-"..i,x,473,220,36,row[2],25)
        end
    else
        local network=({wifi="无线局域网",ethernet="有线局域网"})[s.connectionType] or "—"
        local rows=section=="connection" and {{"电脑连接",host(s)},{"网络接口",network},{"网络名称",clip(s.networkName,30)},{"本机 IP",clip(s.ipAddress,42)},{"无线信号",fmt(s.wifiRssiDbm,"%.0f dBm")},{"USB 线缆",s.usbConnected==true and "已接入" or s.usbConnected==false and "未接入" or "—"}} or
            {{"屏幕",screen(s)},{"已运行",uptime(s.uptimeSeconds)},{"数据分区",storage},{"内存总量",fmt(s.memoryTotalMb,"%.0f MiB")},{"CPU 频率",fmt(s.cpuFrequencyMhz,"%.0f MHz")},{"设备温度",metric_value("temperature",values.temperature)}}
        d.text("section-heading",38,96,932,58,section=="connection" and "连接状态" or "设备信息",35)
        if compact then rows={rows[1],rows[2],rows[3],rows[4]} end
        for i,row in ipairs(rows) do local y=164+(i-1)*(compact and 86 or 58)
            d.box("row-rule-"..i,39,y,946,1,p.line);d.text("row-label-"..i,46,y+12,327,40,row[1],21,p.muted)
            d.text("row-value-"..i,381,y+11,592,42,row[2],23)
        end
    end
    d.box("summary-rule",28,536,968,1,p.line)
    local function left(used,total)
        if not number(used) or not number(total) or used<0 or total<=0 or used>total then return "—" end
        return string.format("%.1f MiB",total-used)
    end
    local free={"分区可用",left(s.dataUsedMiB,s.dataTotalMiB)}
    local info=section=="connection" and {{"已运行",uptime(s.uptimeSeconds)},{"设备温度",metric_value("temperature",values.temperature)},free}
        or section=="device" and {{"内存可用",left(s.memoryUsedMb,s.memoryTotalMb)},{"电脑连接",host(s)},free}
        or {{"屏幕",screen(s)},{"电脑连接",host(s)},{"数据分区",storage}}
    for i,row in ipairs(info) do local x=52+(i-1)*322
        if i>1 then d.box("summary-divider-"..i,x-22,564,1,69,p.line) end
        d.text("summary-title-"..i,x,553,275,30,row[1],18,p.muted)
        local connected=section~="connection" and i==2 and s.hostConnected==true
        if connected then d.box("online",x,598,10,10,p.green,5) end
        d.text("summary-value-"..i,x+(connected and 20 or 0),587,286,40,row[2],20)
        if detailed and section~="connection" and i==2 and s.ipAddress then d.text("summary-ip",x,624,285,25,clip(s.ipAddress,28),14,p.muted) end
    end
    detail_tabs(d,ctx.theme,tabs,section,"tab-","tab-selection")
    return d.finish()
end
local function on_event(ctx,event)
    if event.type~="action" then return nil end
    local state={};for k,v in pairs(ctx.state or {}) do state[k]=v end
    for _,t in ipairs(tabs) do if event.id=="tab-"..t[1] then state.section=t[1];return state end end
    for _,m in ipairs(metrics) do if event.id=="select-"..m[1] then state.metric=m[1];return state end end
end
local function portrait(ctx,n,x,y)
    local page=(ctx.state or {}).section or "performance"
    if y<86 or y>=700 then return end
    if y>=530 then return 0,530,1 end
    if page=="performance" then
        if x<282 and y>=102 and y<383 then
            local i=math.max(0,math.min(2,math.floor((y-102)/91)))
            return 30+i*327-28*1.24,150-(107+i*91)*1.24,1.24
        elseif x<282 then return 6,-98,1 end
        if n.id=="divider" then n.opacity=0;return 0,0,1 end
        return 28-310*1.43,409-95*1.43,1.43
    end
    if y<164 then return 0,80,1 end
    local compact=(ctx.settings or {}).dscDensity=="compact"
    local row=math.max(0,math.floor((y-164)/(compact and 86 or 58)))
    return 0,112+row*(compact and 66 or 43),1
end
local entry={render=portrait_page(render,portrait),on_event=on_event}
if DSC then return DSC.bind("system",entry) end
return entry
