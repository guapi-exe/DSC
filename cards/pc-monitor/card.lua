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
local light={bg="#F6F6F5",panel="#FFFFFF",rail="#EBEBEA",select="#DADAD9",line="#CFCFCD",fg="#202020",muted="#626260",blue="#235EA9",green="#126F58",amber="#89580D",purple="#7041AA",cyan="#16687C",grid="#E6E7E8"}
local dark={bg="#19191B",panel="#232325",rail="#202023",select="#38383B",line="#424245",fg="#F3F3F2",muted="#ACACAD",blue="#82B7FF",green="#67D5B4",amber="#F0BE70",purple="#C2A2FF",cyan="#7AC9DF",grid="#37383C"}
local function canvas(ctx)
    local small=ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused)
    local wide=small and ctx.width>ctx.height*2.65
    local tall=not small and ctx.width<ctx.height
    local sx,sy=ctx.width/(wide and 956 or small and 548 or 1024),ctx.height/(wide and 245 or small and 322 or tall and 1360 or 768)
    local scale=math.min(sx,sy)
    local p=ctx.theme=="light" and light or dark
    local scene={width=ctx.width,height=ctx.height,background=small and p.panel or p.bg,nodes={},actions={}}
    local d={p=p,scene=scene,small=small,wide=wide}
    function d.node(n)
        n.x,n.y,n.width,n.height=n.x*sx,(n.y+(d.footer or 0))*sy,n.width*sx,n.height*sy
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
        local side=size*scale
        d.node({id=id,type="icon",x=x+(size-side/sx)/2,y=y+(size-side/sy)/2,width=side/sx,height=side/sy,icon=name,color=color or p.fg})
    end
    local focus
    function d.action(id,x,y,w,h,label,command,nav)
        y=y+(d.footer or 0)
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
            d.footer=0
            local a=focus or {x=18,y=12,w=96,h=44}
            d.node({id="encoder-focus",type="rect",x=a.x+3,y=a.y+3,width=a.w-6,height=a.h-6,color=(nav_themes[ctx.theme] or nav_themes.dark).focus,radius=11,opacity=focus and .13 or 0,motion="action-focus",focusInset=3})
        end
        return scene
    end
    return d
end
local function number(n)
    if type(n)=="number" and n>=0 and n<1e15 then return n end
end
local function percent(n) return number(n) and string.format("%.0f%%",n) or "—" end
local function capacity(a,b)
    if not number(a) or not number(b) or b==0 then return "—" end
    return string.format("%.1f / %.1f GiB",a/1024,b/1024)
end
local function rate(n)
    if not number(n) then return "—" end
    local units={"B/s","KB/s","MB/s","GB/s","TB/s"}
    local i=1
    while n>=1024 and i<#units do i=i+1;n=n/1024 end
    return string.format(i>1 and n<10 and "%.1f %s" or "%.0f %s",n,units[i])
end
local function metrics(s,p)
    local memory=number(s.memoryUsedMiB) and number(s.memoryTotalMiB) and s.memoryTotalMiB>0 and
        100*s.memoryUsedMiB/s.memoryTotalMiB or nil
    local hasGPU=(s.sensors or {}).gpuName or number(s.gpuPercent) or number(s.vramTotalMiB) or number(s.gpuTempC)
    local list={}
    local function add(key,title,n,color,format)
        local series=s[key.."History"] or {}
        local sum,peak=0,0
        for _,v in ipairs(series) do sum=sum+v;peak=math.max(peak,v) end
        local age=s.sampleAgeMs or {}
        local start=#age-#series+1
        local ms=start>=1 and age[start] or nil
        local xs
        if number(ms) and ms>0 then
            xs={};for j=1,#series do xs[j]=1-age[start+j-1]/ms end
        end
        list[#list+1]={key,title,value=format(n),series=series,format=format,color=color,xs=xs,
            ms=ms,mean=#series>0 and sum/#series or nil,peak=#series>0 and peak or nil}
    end
    add("cpu","CPU",s.cpuPercent,p.blue,percent)
    if hasGPU then add("gpu","GPU",s.gpuPercent,p.purple,percent) end
    add("memory","内存",memory,p.green,percent)
    add("rx","下载",s.rxBps,p.cyan,rate)
    add("tx","上传",s.txBps,p.amber,rate)
    return list
end
-- Round network ceilings upwards, so tiny fluctuations don't rescale every frame.
local function ceiling(t)
    if t.format==percent then return 100 end
    local n=math.max(t.peak or 0,2)
    local base=1
    while base*1024<=n do base=base*1024 end
    while base<n do base=base*2 end
    return base
end
local function line(d,t,id,x,y,w,h,stroke,area)
    if #t.series<2 then return end
    local top=ceiling(t)
    -- Split real time gaps, keeping all segments on the same time axis. Keep the
    -- last segment id stable for animation; limit preview nodes for the grid.
    local first,segments=#t.series,0
    while first>0 and segments<(d.small and 3 or 15) do
        local last=first
        while first>1 and (not t.xs or (t.xs[first]-t.xs[first-1])*t.ms<=3000.01) do first=first-1 end
        if last>first then
            local ys,xs={},t.xs and {} or nil
            for i=first,last do
                ys[#ys+1]=100*t.series[i]/top
                if xs then xs[#xs+1]=t.xs[i] end
            end
            d.node({id=segments==0 and id or id.."-part-"..segments,type="sparkline",x=x,y=y,width=w,height=h,values=ys,xValues=xs,
                rangeMin=0,rangeMax=100,color=t.color,strokeWidth=stroke,background=area and t.color or nil})
            segments=segments+1
        end
        first=first-1
    end
end
local function meter(d,id,x,y,w,r,progress,color)
    d.node({id=id,type="progress",x=x,y=y,width=w,height=r,radius=r/2,value=math.min(1,math.max(0,progress)),color=color,background=d.p.line})
end
local function preview(d,items,s,status,online)
    local p=d.p;local wide=d.wide;local width=wide and 956 or 548
    d.icon("pc-icon",24,22,24,"monitor",p.fg)
    d.text("pc-name",58,18,201,36,"电脑性能",22)
    d.text("pc-status",width-273,21,249,32,status,17,online and p.green or p.muted,"right")
    if not online then
        local y=wide and 85 or 121
        d.text("offline",24,y,width-48,51,"打开电脑端 DSC",28,p.fg,"center")
        d.text("connect",24,y+50,width-48,32,"连接后显示电脑负载和网速",18,p.muted,"center")
        return d.finish()
    end
    local n=wide and #items or #items-2
    local gap=wide and 28 or 23;local col=(width-48+gap)/n
    for i=1,n do
        local t=items[i];local x=24+(i-1)*col;local w=col-gap
        local net=t.format==rate
        d.text("label-"..t[1],x,wide and 68 or 78,w,30,t[2],18,p.muted)
        local temp=t[1]=="gpu" and s.gpuTempC or t[1]=="cpu" and (s.sensors or {}).cpuTempC
        if number(temp) then
            d.text(t[1].."-temp",x+52,wide and 69 or 79,w-52,28,string.format("%.0f°C",temp),16,p.muted)
        end
        d.text("value-"..t[1],x,wide and 99 or 108,w,62,t.value,net and 24 or wide and 36 or 44,p.fg)
        if t[1]=="memory" then
            local used=number(s.memoryUsedMiB) and number(s.memoryTotalMiB) and s.memoryTotalMiB>0
            if used then
                local label=capacity(s.memoryUsedMiB,s.memoryTotalMiB)
                if #label>16 then label=string.format("%.0f / %.0f GiB",s.memoryUsedMiB/1024,s.memoryTotalMiB/1024) end
                d.text("mem-capacity",x,wide and 171 or 185,w,29,label,16,p.muted)
                meter(d,"mem-bar",x,wide and 211 or 226,w,7,s.memoryUsedMiB/s.memoryTotalMiB,t.color)
            end
        else
            local y=wide and 163 or 174
            d.box("base-"..t[1],x,y+56,w,1,p.grid)
            line(d,t,"plot-"..t[1],x+1,y,w-2,55,2.5)
        end
    end
    if not wide then
        d.box("traffic-rule",24,255,500,1,p.line)
        for j=1,2 do
            local t=items[n+j];local x=24+(j-1)*263
            d.text("label-"..t[1],x,274,52,30,t[2],17,p.muted)
            d.text("value-"..t[1],x+52,270,185,36,t.value,21,p.fg,"right")
        end
    end
    return d.finish()
end
-- Detail keeps the same chart scale and baselines for both processors.
local function unit(n,label) return number(n) and string.format("%.0f %s",n,label) end
local function power(n) return number(n) and string.format("%.1f W",n/1000) end
local function uptime(n)
    if not number(n) then return nil end
    return string.format("%d 小时 %02d 分",math.floor(n/3600),math.floor(n/60)%60)
end
local function heading(d,id,x,y,name,label,color,tall)
    local size=tall and 33 or 26
    d.icon(id.."-icon",x,y+4,size,name,color)
    d.text(id.."-title",x+size+10,y,215,48,label,tall and 29 or 23)
end
local function columns(d,rows,x,y,tall)
    local widths=#rows==4 and {83,116,107,138} or nil
    local left=x
    for i,row in ipairs(rows) do
        local width=widths and widths[i] or 444/#rows
        if i>1 then d.box(row[1].."-divider",left,y+6,1,tall and 62 or 44,d.p.line) end
        d.text(row[1].."-name",left+2,y,width-4,34,row[2],tall and (#rows==4 and 19 or 21) or 16,d.p.muted,"center")
        local size=widths and (tall and 21 or 20) or (tall and 24 or 22)
        d.text(row[1],left+2,y+(tall and 34 or 24),width-4,46,row[3],size,d.p.fg,"center")
        left=left+width
    end
end
local function processor(d,t,s,z,settings,left,y,h,tall,hasGPU)
    local p,k=d.p,t[1];local mem=k=="memory"
    local x=left+21
    d.box(k.."-panel",left,y,486,h,p.panel,21)
    heading(d,k,x,y+(tall and 26 or 15),mem and "memory-stick" or k,t[2],t.color,tall)
    local model=z[k.."Name"]
    if d.detailed and settings.showModels~=false and type(model)=="string" and model~="" then
        local used=0
        for i,c in utf8.codes(model) do
            used=used+(c<128 and 1 or 2)
            if used>32 then model=model:sub(1,i-1).."…";break end
        end
        d.text(k.."-model",x+122,y+(tall and 32 or 20),322,34,model,#model>25 and 15 or tall and 20 or 17,p.muted,"right")
    end
    local large=y+(tall and 91 or 50)
    d.text("value-"..k,x-1,large,194,105,t.value,tall and 66 or 55)
    local stats=settings.processorRows=="负载统计" and not mem
    local temp=k=="cpu" and number(z.cpuTempC) or k=="gpu" and number(s.gpuTempC)
    local degrees=temp and string.format("%.0f°C",temp) or "—"
    local average,peak=percent(t.mean),percent(t.peak)
    if (stats or d.compact) and temp then
        d.icon(k.."-thermo",x+311,large+23,32,"thermometer",p.muted)
        d.text(k.."-temp",x+326,large+11,118,59,degrees,34,p.fg,"right")
    elseif not stats and not d.compact then
        for i,v in ipairs({average,peak}) do
            local id=k..(i==1 and "-mean" or "-peak")
            local xx=x+196+(i-1)*132
            d.text(id.."-name",xx,large+(tall and 6 or 9),116,32,i==1 and "平均" or "峰值",tall and 21 or 16,p.muted,"right")
            d.text(id,xx,large+(tall and 38 or 31),116,49,v,tall and 32 or 24,p.fg,"right")
        end
    end
    local top=y+(tall and 206 or 137)
    local bottom=y+h-(d.compact and not mem and 30 or tall and 137 or 90)
    for i=0,2 do d.box(k.."-rule-"..i,x,top+(bottom-top)*i/2,444,1,p.grid) end
    if #t.series>=2 then
        line(d,t,"plot-"..k,x+1,top,442,bottom-top,tall and 4 or 3,true)
    else
        d.text(k.."-waiting",x,(top+bottom)/2-16,444,36,t.value=="—" and "暂无数据" or "正在采样",19,p.muted,"center")
    end
    if d.compact and not mem then return end
    local rows={}
    local function add(id,label,v)
        rows[#rows+1]={k..id,label,v or "—"}
    end
    if mem then
        local used,total=number(s.memoryUsedMiB),number(s.memoryTotalMiB)
        if used and total and total>0 then
            add("-used","已用",string.format("%.1f GiB",used/1024))
            add("-free","可用",string.format("%.1f GiB",math.max(0,total-used)/1024))
            add("-total","总容量",string.format("%.1f GiB",total/1024))
        end
    elseif stats then
        add("-row-1","核心频率",unit(z[k.."MHz"],"MHz"))
        add("-mean","平均负载",average)
        add("-peak","峰值负载",peak)
    else
        -- Share column boundaries even if only one device exposes a sensor.
        if number(z.cpuTempC) or (hasGPU and number(s.gpuTempC)) then add("-temp","温度",degrees) end
        if number(z.cpuMHz) or (hasGPU and number(z.gpuMHz)) then add("-row-1","核心频率",unit(z[k.."MHz"],"MHz")) end
        if number(z.cpuPowerMW) or number(z.cpuVoltageMV) or (hasGPU and number(z.gpuPowerMW)) then
            if k=="cpu" and not number(z.cpuPowerMW) and number(z.cpuVoltageMV) then
                add("-voltage","核心电压",unit(z.cpuVoltageMV,"mV"))
            else add("-row-2","功耗",power(z[k.."PowerMW"])) end
        end
        if number(z.memoryMTs) or (hasGPU and number(z.gpuMemoryMHz)) then
            if k=="cpu" then add("-memory","内存速率",unit(z.memoryMTs,"MT/s"))
            else add("-memory","显存频率",unit(z.gpuMemoryMHz,"MHz")) end
        end
    end
    if #rows>0 then columns(d,rows,x,bottom+(tall and 28 or 15),tall)
    else d.text(k.."-no-sensor",x,bottom+(tall and 42 or 30),444,36,"暂无硬件参数",18,p.muted,"center") end
end
-- Compact secondary sensors into pairs. Zero RPM is a real reading.
local function sensors(z,settings)
    local groups={}
    local function pair(icon,title,id,a,b)
        if a[3] or b[3] then groups[#groups+1]={icon,title,id,a,b} end
    end
    if settings.lowerPanel~="系统概况" then
        if settings.lowerPanel~="磁盘读写" then
            pair("fan","风扇转速","fans",{"cpu-fan","CPU",unit(z.cpuFanRPM,"RPM")},{"gpu-fan","GPU",unit(z.gpuFanRPM,"RPM")})
        end
        pair("activity","磁盘读写","io",{"disk-read","读取",number(z.diskReadBps) and rate(z.diskReadBps)},
            {"disk-write","写入",number(z.diskWriteBps) and rate(z.diskWriteBps)})
    end
    if #groups<2 then
        pair("clock","系统概况","system",{"uptime","运行时间",uptime(z.uptimeSeconds)},{"ram-rate","内存速率",unit(z.memoryMTs,"MT/s")})
    end
    return groups
end
local function secondary(d,groups,x,y,w,h,tall)
    local p=d.p
    d.box("secondary-panel",x,y,w,h,p.panel,21)
    for i,g in ipairs(groups) do
        local step=h/#groups;local yy=y+(i-1)*step
        if i>1 then d.box("secondary-divider",x+21,yy,w-42,1,p.grid) end
        heading(d,g[3],x+21,yy+(#groups==1 and step*.13 or tall and 26 or 12),g[1],g[2],p.fg,tall)
        for j=1,2 do
            local v=g[j+3];local left=x+21+(j-1)*(w/2-6)
            if #groups==1 or tall then
                d.text(v[1].."-name",left,yy+step*.45,w/2-36,37,v[2],tall and 22 or 19,p.muted)
                d.text(v[1],left,yy+step*.45+(tall and 38 or 32),w/2-36,56,v[3],tall and 29 or 27)
            else
                local label=#v[2]>6 and 79 or 53
                d.text(v[1].."-name",left,yy+62,label,33,v[2],17,p.muted)
                d.text(v[1],left+label,yy+57,w/2-33-label,44,v[3],label>60 and 18 or 22)
            end
        end
    end
end
local function capacities(s,z,settings,hasGPU)
    local rows={}
    local function add(k,label,used,total,accent)
        if not number(total) or total<=0 or not number(used) then return end
        local value=capacity(used,total)
        if total>=1048576 then value=string.format("%.2f / %.2f TiB",used/1048576,total/1048576) end
        rows[#rows+1]={k,label,value,accent,math.min(1,used/total)}
    end
    if hasGPU then add("ram","内存",s.memoryUsedMiB,s.memoryTotalMiB,"green") end
    add("vram","显存",s.vramUsedMiB,s.vramTotalMiB,"purple")
    if settings.showDisk~=false then add("disk","磁盘",z.diskUsedMiB,z.diskTotalMiB,"blue") end
    return rows
end
local function storage(d,rows,x,y,w,h,tall)
    local p=d.p
    d.box("storage-panel",x,y,w,h,p.panel,21)
    heading(d,"storage",x+21,y+(tall and 25 or 12),"memory-stick",#rows==1 and rows[1][2].."容量" or "内存与存储",p.fg,tall)
    d.text("storage-hint",x+w-206,y+(tall and 32 or 16),185,37,"已用 / 总量",tall and 21 or 16,p.muted,"right")
    local head=tall and 80 or 53
    local step=(h-head-(tall and 20 or 7))/#rows
    for i,row in ipairs(rows) do
        local id=row[1];local yy=y+head+step*(i-.5)-(tall and 32 or 23)
        local size=tall and 24 or 18
        d.text(id.."-name",x+21,yy,66,40,row[2],size,p.muted)
        d.text(id.."-ratio",x+(tall and 92 or 80),yy,90,40,percent(100*row[5]),size)
        d.text(id.."-capacity",x+w-291,yy,270,40,row[3],size,p.fg,"right")
        meter(d,id.."-bar",x+21,yy+(tall and 46 or 31),w-42,tall and 9 or 6,row[5],d.storageInk and d.storageInk[id] or p[row[4]])
    end
end
local function network(d,t,x,y,h,tall)
    local id=t[1]
    local yy=y+(tall and 24 or h/2-18)
    d.icon(id.."-arrow",x,yy+4,27,id=="rx" and "arrow-down" or "arrow-up",t.color)
    d.text(id.."-name",x+36,yy+3,58,39,t[2],tall and 25 or 20,d.p.muted)
    d.text("value-"..id,x+(tall and 115 or 96),yy-3,tall and 329 or 185,58,t.value,tall and 33 or 26,d.p.fg,tall and "right" or "left")
    if tall then line(d,t,"plot-"..id,x+1,y+101,442,h-130,3,true)
    else line(d,t,"plot-"..id,x+288,y+20,155,h-40,2.4,true) end
end
local function render(ctx)
    local d=canvas(ctx);local p=d.p;local settings=ctx.settings or {}
    local density=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed"
    d.compact,d.detailed=density=="compact",density=="detailed"
    local s=ctx.computer or {};local z=s.sensors or {}
    local online=number(s.memoryTotalMiB) or number(s.cpuPercent) or number(s.gpuPercent) or number(s.rxBps) or number(s.txBps)
    local status=online and (ctx.computerLocal and "本机" or "已连接") or "等待电脑连接"
    local items=metrics(s,p)
    local fields={cpu=4,gpu=1,memory=2,rx=3,tx=3}
    if not d.small and DSC and DSC.metricInk then
        for _,m in ipairs(items) do
            local field=fields[m[1]]
            m.color=DSC.metricInk(ctx,field) or (field==4 and DSC.ink(ctx,m.color)) or m.color
        end
        d.storageInk={ram=DSC.metricInk(ctx,2),vram=DSC.metricInk(ctx,1)}
    end
    if d.small and DSC then
        local out={};local first=(settings.dscStart=="network" and "rx" or settings.dscStart)
        local order=DSC.order(ctx,{4,1,2,3})
        local custom=order[1]~=4 or order[2]~=1 or order[3]~=2
        local groups={{},{},{},{}}
        if custom then first=nil end
        if first=="rx" and not number(s.rxBps) then first=number(s.txBps) and "tx" or "cpu" end
        for _,m in ipairs(items) do
            local k=m[1];local field=fields[k];local net=m.format==rate
            if online and DSC.field(ctx,field) then
                local n=m.value;local unit=""
                if net then
                    local a=n:find(" ",1,true);if a then n,unit=n:sub(1,a-1),n:sub(a+1) end
                elseif n~="—" then n,unit=n:sub(1,-2),"%" end
                local item={field=field,key=k,title=m[2],value=n,unit=unit,ink=m.color,series=m.series,xs=m.xs,hi=ceiling(m),
                    peakLabel=m.peak and m.format(m.peak),
                    gap=m.ms and 3000.01/m.ms,label=m.ms and string.format("近 %.0f 秒",m.ms/1000) or "近期",ratio=not net and tonumber(n) and tonumber(n)/100}
                table.insert(groups[field],item)
            end
        end
        for _,field in ipairs(order) do
            for _,item in ipairs(groups[field]) do table.insert(out,item.key==first and 1 or #out+1,item) end
        end
        local tight=ctx.width<ctx.height*2.65 and ctx.width>ctx.height*1.34
        local rateLine
        if not custom and out[1] and out[1].value=="—" then
            for i=2,#out do
                if out[i].value~="—" then table.insert(out,1,table.remove(out,i));break end
            end
        end
        local primary=out[1] and out[1].key
        if tight and order[4]==3 and DSC.field(ctx,3) and primary~="rx" and primary~="tx" and online then
            for i=#out,1,-1 do if out[i].key=="rx" or out[i].key=="tx" then table.remove(out,i) end end
            if settings.dscDensity~="compact" then rateLine={rate(s.rxBps),rate(s.txBps)} end
        end
        local temp=settings.dscDensity~="compact" and DSC.field(ctx,5) and online and number(z.cpuTempC) and string.format("CPU 温度  %.0f°C",z.cpuTempC)
        local extra=online and DSC.field(ctx,2) and capacity(s.memoryUsedMiB,s.memoryTotalMiB)
        return DSC.dashboard(ctx,"monitor","电脑性能",status,out,temp,extra,rateLine,online)
    end
    if d.small then return preview(d,items,s,status,online) end
    local list={};for _,item in ipairs(items) do list[item[1]]=item end
    local tall=ctx.height>ctx.width
    d.header("电脑性能")
    d.text("pc-status",online and 901 or 798,17,online and 93 or 196,36,status,20,online and ctx.dscStatus=="ready" and p.green or p.muted,"right")
    if not online then
        local mid=tall and 652 or 352
        d.icon("offline-icon",480,mid-92,64,"monitor",p.muted)
        d.text("offline",40,mid,944,56,"打开电脑端 DSC",33,p.fg,"center")
        d.text("connect",40,mid+60,944,40,"连接后自动显示电脑性能",21,p.muted,"center")
        return d.finish()
    end
    local start=(s.sampleAgeMs or {})[1]
    local window=number(start) and start>=1000 and string.format("近 %.0f 秒",start/1000) or "实时"
    if d.detailed and #(s.sampleAgeMs or {})>1 then window=window.."  ·  "..#s.sampleAgeMs.." 个样本" end
    d.text("window",556,19,302,32,window,18,p.muted,"right")
    d.box("status-rule",876,23,1,23,p.line)
    if not ctx.dscStatus or ctx.dscStatus=="ready" then d.box("online",896,28,12,12,p.green,6) end
    local groups=d.compact and {} or sensors(z,settings)
    if not d.detailed then groups[2]=nil end
    local rows=capacities(s,z,settings,list.gpu)
    local gap=tall and 18 or 12
    local netY=tall and 1110 or 662
    local middle=(#groups+#rows>0) and (tall and 680 or 425) or netY
    local top=tall and 90 or 76
    processor(d,list.cpu,s,z,settings,20,top,middle-top-gap,tall,list.gpu)
    processor(d,list.gpu or list.memory,s,z,settings,518,top,middle-top-gap,tall,list.gpu)
    local mh=netY-middle-gap
    if #groups>0 then secondary(d,groups,20,middle,#rows>0 and 486 or 984,mh,tall) end
    if #rows>0 then storage(d,rows,#groups>0 and 518 or 20,middle,#groups>0 and 486 or 984,mh,tall) end
    local nh=tall and 230 or 86
    d.box("network-panel",20,netY,984,nh,p.panel,21)
    d.box("network-divider",512,netY+20,1,nh-40,p.line)
    network(d,list.rx,41,netY,nh,tall)
    network(d,list.tx,539,netY,nh,tall)
    return d.finish()
end
local entry={render=render}
if DSC then return DSC.bind("pc-monitor",entry) end
return entry
