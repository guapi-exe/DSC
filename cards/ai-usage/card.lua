-- dsc-feed: usage-history-v1
-- dsc-days: selected-v1
-- AI usage scenes use logical 548 × 322 and 1024 × 768 canvases.
local fields = {"inputTokens", "outputTokens", "cacheReadTokens", "cacheWriteTokens"}
local labels = {"未缓存输入", "输出", "缓存读取", "缓存写入"}
local names = {codex="Codex", claude="Claude Code", gemini="Gemini CLI", opencode="OpenCode",
    copilot="GitHub Copilot", deepseek="DeepSeek", openrouter="OpenRouter", kimi="Kimi", cursor="Cursor", pi="Pi"}
local statuses = {ok="已同步", stale="数据已过期", notInstalled="未安装", needsAuth="待授权",
    disabled="已停用", unsupported="暂不支持", noData="等待数据", error="读取失败"}
local source_names = {officialApi="官方 API", localLog="本地日志"}
local window_names = {["5h"]="5 小时额度",weekly="周额度",daily="日额度",monthly="月额度",
    primary="主要额度",secondary="次要额度",balance="余额",["sonnet weekly"]="Sonnet 周额度",["opus weekly"]="Opus 周额度",
    premium="高级请求",chat="聊天额度",completions="补全额度",["usage limit"]="用量额度",
    ["daily key limit"]="每日密钥限额",["weekly key limit"]="每周密钥限额",["monthly key limit"]="每月密钥限额",["api key limit"]="密钥限额"}
local function tool_name(key,label)
    return type(key)=="string" and (names[key:lower()] or label or key) or label or "—"
end
local function window_name(win)
    local label=win.label or win.id or ""
    local key=label:lower()
    if window_names[key] then return window_names[key] end
    if key:sub(-1)=="m" and tonumber(key:sub(1,-2)) then return key:sub(1,-2).." 分钟额度" end
    return label~="" and label or "剩余额度"
end
local ranges = {1,7,30,90,365}
local offsets = {UTC=0, ["Asia/Shanghai"]=480, ["Asia/Tokyo"]=540}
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
local light = {bg="#F3F3F4", surface="#FFFFFF", fg="#141518", muted="#56585F", line="#D4D5D8",
    dock="#E8E8EB", dockEdge="#D3D3D7", selected="#D1D1D6", focus="#25252A", disabled="#797B83", track="#E6E7EA",
    colors={"#235EA9","#7041AA","#126F58","#89580D","#A64260","#426D80"},
    heat={"#E1E5E8","#B7D6DF","#85B8C6","#4A92A6","#206778"}}
local dark = {bg="#18181B", surface="#222225", fg="#FAFAFB", muted="#ADADB5", line="#38383F",
    dock="#141416", dockEdge="#2C2C2F", selected="#323235", focus="#E4E4E8", disabled="#82828B", track="#313136",
    colors={"#82B7FF","#C2A2FF","#67D5B4","#F0BE70","#EB8FAE","#91B9C7"},
    heat={"#303035","#314851","#416C7D","#689DAE","#A4D9E2"}}
local function count(v) return type(v)=="number" and v>=0 and v<1e15 and v or nil end
local function number(v)
    if v==nil then return "—" end
    if v>=1e12 then return string.format("%.2fT",v/1e12) end
    if v>=1e9 then return string.format("%.2fB",v/1e9) end
    if v>=1e7 then return string.format("%.1fM",v/1e6) end
    if v>=1e6 then return string.format("%.2fM",v/1e6) end
    if v>=1e3 then return string.format("%.1fk",v/1e3) end
    return string.format("%.0f",v)
end
local function usd(v)
    local n=count(tonumber(v))
    if n==nil then return "—" end
    return string.format(n>0 and n<1 and "$%.4f" or "$%.2f",n)
end
local function clip(s,limit)
    s=tostring(s or "—")
    local pos=utf8.offset(s,limit+1)
    return pos and s:sub(1,pos-1).."…" or s
end
local function period(state)
    local saved=state.periodDays or state.period
    local n=tonumber(saved) or ({today=1,["7d"]=7,["30d"]=30,["90d"]=90,["365d"]=365})[saved]
    return (n==1 or n==7 or n==90 or n==365) and n or 30
end
local month_days={31,28,31,30,31,30,31,31,30,31,30,31}
local function md(y,m)
    if m==2 and y%4==0 and (y%100~=0 or y%400==0) then return 29 end
    return month_days[m]
end
-- Gregorian day number, with 1970-01-01 = 0. Both directions are constant time.
local function serial(y,m,d)
    if m<=2 then y=y-1 end
    local era=y//400
    local yr=y-era*400
    local day=(153*(m+(m>2 and -3 or 9))+2)//5+d-1
    return era*146097+yr*365+yr//4-yr//100+day-719468
end
local function civil(n)
    n=n+719468
    local era=n//146097
    local day=n-era*146097
    local yr=(day-day//1460+day//36524-day//146096)//365
    local doy=day-(365*yr+yr//4-yr//100)
    local mp=(5*doy+2)//153
    local m=mp+(mp<10 and 3 or -9)
    return era*400+yr+(m<=2 and 1 or 0),m,doy-(153*mp+2)//5+1
end
local function parse_day(s)
    if type(s)~="string" then return nil end
    local y,m,d=tonumber(s:sub(1,4)),tonumber(s:sub(6,7)),tonumber(s:sub(9,10))
    if y and y>=1970 and m and m>=1 and m<=12 and d and d>=1 and d<=md(y,m) then return serial(y,m,d) end
end
local function date_time(s,offset)
    local day=parse_day(s)
    if day==nil then return nil end
    if #s<=10 then return day end
    local z=s:sub(-6)
    local sign=z:sub(1,1)
    local origin=0
    if sign=="+" or sign=="-" then origin=((tonumber(z:sub(2,3)) or 0)*60+(tonumber(z:sub(5,6)) or 0))*(sign=="-" and -1 or 1) end
    local minutes=(tonumber(s:sub(12,13)) or 0)*60+(tonumber(s:sub(15,16)) or 0)-origin
    if type(offset)=="table" then
        local utc=day*1440+minutes
        local delta=offset[2] or 0
        for i=3,#offset,2 do
            if utc<offset[i] then break end
            delta=offset[i+1]
        end
        offset=delta
    end
    minutes=minutes+offset
    return day+minutes//1440,minutes%1440
end
local function short(n)
    if n==nil then return "—" end
    local _,m,d=civil(n)
    return string.format("%02d.%02d",m,d)
end
local function iso(n) return string.format("%04d-%02d-%02d",civil(n)) end
local function stamp(day,minutes)
    if day==nil then return "尚未同步" end
    return short(day)..(minutes and string.format(" %02d:%02d",minutes//60,minutes%60) or "")
end
local function sum_split(v,total)
    if type(v)~="table" then return nil end
    local sum=0
    for _,f in ipairs(fields) do if not count(v[f]) then return nil end;sum=sum+v[f] end
    return sum==total and v or nil
end
local function clamp_page(p,max)
    return math.max(0,math.min(math.max(0,max-1),math.floor(tonumber(p) or 0)))
end
local function summary(ctx,days)
    local u=ctx.data.usage or {}
    local offset=offsets[u.timeZone] or ctx.usageTimeOffsets or offsets[ctx.timeZone] or 0
    local now=date_time(ctx.now,offset)
    local sync,minutes=date_time(u.collectedAt,offset)
    local ready=sync~=nil and u.freshness~="unconfigured" and u.coverage~="unknown"
    local key=days==1 and "today" or days.."d"
    local w
    for _,v in ipairs(u.windows or {}) do if v.period==key then w=v;break end end
    local last=(w and parse_day(w.to)) or (u.history and parse_day(u.history.to)) or now or sync
    local first=last and last-days+1
    local declared=({today=1,["7d"]=7,["30d"]=30,["90d"]=90,["365d"]=365,all=36500})[u.period] or 0
    local complete=ready and u.coverage~="partial" and u.freshness~="stale" and sync==now and (w~=nil or declared>=days)
    local daily=(u.history and u.history.daily) or (w and w.daily) or u.daily or {}
    if type(daily)=="function" and first then daily=daily(iso(first-1),iso(last)) end
    local bins,records={},{}
    local total,active,seen,peak,requests=0,0,0,0,0
    local parts={inputTokens=0,outputTokens=0,cacheReadTokens=0,cacheWriteTokens=0}
    local previous
    if first then
        for _,row in ipairs(daily) do
            local d=parse_day(row.date)
            local n=count(row.totalTokens) or count(row.tokens)
            if n and d and d>=first and d<=last then
                local i=d-first+1
                if bins[i]==nil then seen=seen+1 end
                bins[i]=(bins[i] or 0)+n
                if n>0 and bins[i]==n then active=active+1 end
                peak=math.max(peak,bins[i])
                total=total+n
                local calls=count(row.requests)
                requests=requests and calls and requests+calls or nil
                if records[i] then
                    local old,cost=count(tonumber(records[i].costUsd)),count(tonumber(row.costUsd))
                    records[i]={costUsd=old and cost and old+cost or nil}
                else records[i]=row end
                if not w and parts then
                    local r=sum_split(row.split,n)
                    if r then for _,f in ipairs(fields) do parts[f]=parts[f]+r[f] end else parts=nil end
                end
            elseif d and n and d==first-1 then previous=(previous or 0)+n end
        end
    end
    if w then total=count(w.totalTokens);requests=count(w.requests);parts=sum_split(w.split,total)
    elseif seen==0 then
        total=ready and declared==days and count(u.totalTokens) or (complete and 0 or nil)
        requests=ready and declared==days and count(u.requests) or nil
        parts=total and sum_split(u,total) or nil
    elseif not parts and declared<=days and total==u.totalTokens then parts=sum_split(u,total) end
    if not ready or (not complete and seen==0 and total==0) then parts,total,requests=nil,nil,nil end
    local exact=w~=nil or (ready and declared>0 and declared<=days and total==u.totalTokens)
    local coverage=not ready and "在上位机同步用量" or u.freshness=="stale" and "数据已过期" or sync~=now and "等待今日同步" or
        u.coverage=="partial" and "部分数据" or u.freshness=="cached" and "缓存数据" or
        not complete and ("已同步 "..declared.." 天范围") or seen==0 and total and total>0 and "暂无每日明细" or "完整统计"
    local dailyComplete=complete and (seen>0 or total==0)
    return {u=u,offset=offset,now=now,ready=ready,sync=stamp(sync,minutes),last=last,first=first,days=days,
        total=total,parts=parts,requests=requests,active=active,seen=seen,peak=peak,bins=bins,records=records,previous=previous,
        complete=dailyComplete,coverage=coverage,today=ready and last==now and (bins[days] or (days==1 and total) or (dailyComplete and 0)) or nil,
        average=complete and total and total/days or nil,tools=exact and ((w or u).tools or {}) or {},
        models=exact and ((w or u).models or {}) or {}}
end
local function quota_selection(u,state)
    local rows=u.quotas or {}
    local wanted=state.quotaTool or state.quotatool
    for i,q in ipairs(rows) do if q.tool==wanted or i==wanted then return rows,i,q end end
    for i,q in ipairs(rows) do if #(q.windows or {})>0 then return rows,i,q end end
    return rows,1,rows[1]
end
local function observed(s)
    local rows={}
    if s.ready then for i=s.days,1,-1 do if s.records[i] then rows[#rows+1]=i end end end
    return rows
end
local function top_tool(s,i)
    local history=s.u.history
    local start=history and parse_day(history.from)
    if not start or not s.first then return "—" end
    local idx=s.first+i-start
    local best,top=0,nil
    for _,group in ipairs(history.toolSeries or {}) do
        local v=group.values and count(group.values[idx])
        if v and v>best then best,top=v,group end
    end
    if top and top.key=="__other__" then return "未分项" end
    return top and tool_name(top.key,top.label) or "—"
end
local function nice_scale(peak,money)
    if peak<=0 then return money and 1 or 4 end
    if not money and peak<4 then return 4 end
    local power=10^math.floor(math.log(peak,10))
    local ratio=peak/power
    return (ratio<=1 and 1 or ratio<=2 and 2 or ratio<=4 and 4 or ratio<=8 and 8 or 10)*power
end
local function trend_series(s,state,colors,money)
    local history=s.u.history
    local groups=history and (state.group=="model" and history.modelSeries or history.toolSeries)
    local from=history and parse_day(history.from)
    local rows,sums={},{}
    local peak,valid=0,0
    local candles=state.chart=="candles"
    local function append(label,values,color)
        local result={}
        local any=false
        for i=1,s.days do
            local v=values(i)
            if v~=nil then
                any=true
                result[i]=v
                sums[i]=(sums[i] or 0)+v
                peak=math.max(peak,candles and v or sums[i])
            else result[i]=-1 end
        end
        if any then rows[#rows+1]={label=label,color=color,values=result};valid=valid+1 end
    end
    if s.ready and s.first then
        if money then
            append("成本 · USD",function(i) return s.records[i] and count(tonumber(s.records[i].costUsd)) end,colors[4])
        elseif groups and #groups>0 and from then
            local delta=s.first-from
            for j=1,math.min(6,#groups) do
                local g=groups[j]
                append(state.group=="model" and (g.label or g.key) or tool_name(g.key,g.label),function(i)
                    local value=g.values[delta+i]
                    return type(value)=="number" and value>=0 and value or nil
                end,colors[j])
            end
        elseif s.seen>0 then
            append("总 Token",function(i) return s.bins[i] or (s.complete and 0 or nil) end,colors[1])
        end
    end
    local scale=nice_scale(peak,money)
    for _,row in ipairs(rows) do
        for i=1,s.days do local n=row.values[i];if n>=0 then row.values[i]=n/scale end end
    end
    return rows,scale,valid>0
end

local function render(ctx)
    local s=summary(ctx,period(ctx.state))
    local density=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed"
    local low,high=density=="compact",density=="detailed"
    local small=ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused)
    local sx,sy=ctx.width/(small and 548 or 1024),ctx.height/(small and 322 or 768)
    local sc=math.min(sx,sy)
    local p=ctx.theme=="light" and light or dark
    local todayInk=DSC and DSC.metricInk and DSC.metricInk(ctx,1)
    local averageInk=DSC and DSC.metricInk and DSC.metricInk(ctx,2)
    local scene={width=ctx.width,height=ctx.height,background=small and p.surface or p.bg,nodes={},actions={}}
    local function add(node)
        node.x,node.y=node.x*sx,node.y*sy
        node.width,node.height=node.width*sx,node.height*sy
        if node.fontSize then node.fontSize=node.fontSize*sc end
        if node.radius then node.radius=node.radius*sc end
        if node.cellGap then node.cellGap=node.cellGap*sc end
        scene.nodes[#scene.nodes+1]=node
    end
    local function text(id,x,y,w,h,v,size,color,align)
        if small then size=math.max(size,16.5) end
        add({id=id,type="text",x=x,y=y,width=w,height=h,text=tostring(v),fontSize=size,color=color or p.fg,align=align or "left"})
    end
    local function rect(id,x,y,w,h,color,r)
        if w>0 and h>0 then add({id=id,type="rect",x=x,y=y,width=w,height=h,color=color,radius=r or 0}) end
    end
    local function panel(id,x,y,w,h)
        rect(id.."-edge",x,y,w,h,p.line,15)
        rect(id.."-fill",x+1,y+1,w-2,h-2,p.surface,14)
    end
    local focus_box
    local function action(id,x,y,w,h,label,nav)
        if ctx.focused and not small and (ctx.actionFocus or 0)==#scene.actions then
            focus_box={x=x,y=y,width=w,height=h}
        end
        scene.actions[#scene.actions+1]={id=id,x=x*sx,y=y*sy,width=w*sx,height=h*sy,label=label,navigation=nav}
        return scene.actions[#scene.actions]
    end
    local function selection(id,x,y,w,h,color,r,opacity)
        add({id=id,type="rect",x=x,y=y,width=w,height=h,color=color,radius=r,opacity=opacity,motion="selection"})
    end
    -- LVGL positions the top of a line, not its ink centre. Keep the text
    -- line centred in the control, independently of the 44-unit tap target.
    local function chip_label(draw,id,x,cy,w,label,size,ink,ratio)
        local line=size*(small and 1.60 or 1.54)*(ratio or 1)
        draw(id.."-label",x+2,cy-line/2,w-4,line,label,size,ink,"center")
    end
    local function button(id,x,y,w,h,label,nav,disabled)
        rect(id.."-fill",x+2,y+2,w-4,h-4,p.dock,11)
        chip_label(text,id,x,y+h/2,w,label,16,disabled and p.disabled or p.muted,sc/sy)
        if not disabled then action(id,x,y,w,h,label,nav) end
    end
    -- Each item keeps its touch rectangle. Only the shared inset changes position.
    -- Item fields are action id, label, width and optionally disabled.
    local function segments(name,x,y,gap,selected,items)
        local at,active_x,active_w=x,x,items[1][3]
        for _,item in ipairs(items) do
            if item[1]==selected then active_x,active_w=at,item[3] end
            at=at+item[3]+gap
        end
        local width=at-x-gap
        local id="usage-"..name
        rect(id.."-rail-edge",x,y,width,44,p.dockEdge,13)
        rect(id.."-rail",x+1,y+1,width-2,42,p.dock,12)
        selection(id.."-selection",active_x+4,y+4,active_w-8,36,p.selected,10,selected and 1 or 0)
        at=x
        for _,item in ipairs(items) do
            local key,label,w,disabled=item[1],item[2],item[3],item[4]
            chip_label(text,key,at,y+22,w,label,small and 16.5 or 16,
                disabled and p.disabled or key==selected and p.fg or p.muted,sc/sy)
            if not disabled then action(key,at,y,w,44,label) end
            at=at+w+gap
        end
    end
    local function composition(x,y,w,h)
        rect("usage-composition-track",x,y,w,h,p.track,2)
        if s.parts and s.total and s.total>0 then
            local used=0
            for i,f in ipairs(fields) do
                local n=w*s.parts[f]/s.total
                rect("usage-composition-"..i,x+used,y,n,h,p.colors[i]);used=used+n
            end
        end
    end
    local function columns(x,y,w,size)
        for i,f in ipairs(fields) do
            local at=x+(i-1)*w/4
            rect("usage-swatch-"..i,at,y+6,6,6,p.colors[i],2)
            text("usage-split-label-"..i,at+12,y,w/4-14,22,labels[i],small and 12 or 14,p.muted)
            text("usage-split-"..i,at,y+22,w/4-4,34,number(s.parts and s.parts[f]),size,p.colors[i])
        end
    end
    local function sync_text()
        if ctx.data.demo then return "示例数据" end
        if not s.ready then return "待同步" end
        return (s.u.freshness=="cached" and "缓存 " or s.u.freshness=="stale" and "已过期 " or "同步 ")..s.sync
    end
    if small and DSC and (DSC.adapt(ctx) or DSC.order(ctx,{1,2})[1]==2) then
        local q=DSC.canvas(ctx);local w,h,u=q.w,q.h,q.scale
        local a,b,parts=DSC.field(ctx,1),DSC.field(ctx,2),DSC.field(ctx,3)
        local detailed=q.high or (not q.low and h>=325);local wide=q.wide
        if q.low then b=false end
        local cap=q.caption(sync_text());q.txt("usage-title",20,12,97,31,"AI 用量",21)
        local quick={{1,"今日"},{7,"7 天"},{30,"30 天"}}
        if s.days>30 then quick[4]={s.days,s.days==365 and "1 年" or "90 天"} end
        local x,cell,cy=110,#quick==4 and 51 or 59,28
        q.box("usage-period-rail",x,cy-19,cell*#quick,38,p.dock,11)
        for _,v in ipairs(quick) do
            local key="period-"..v[1]
            if v[1]==s.days then q.box("usage-period-selection",x+3,cy-16,cell-6,32,p.selected,9,"selection") end
            chip_label(q.txt,key,x,cy,cell,v[2],15,v[1]==s.days and p.fg or p.muted)
            q.scene.actions[#q.scene.actions+1]={id=key,x=x*u,y=(cy-22)*u,width=cell*u,height=44*u,label=v[2]};x=x+cell
        end
        q.txt("usage-status",x+4,cy-11,w-x-22,22,cap,14,p.muted,"right")
        local col=wide and w*.49 or w;local right=wide and col+14 or 19
        local gap=(w-right-18)/4
        q.txt("usage-total",19,54,col-183,56,number(s.total),42,q.ink)
        q.txt("usage-period",20,106,col-185,25,(s.days==1 and "今日" or "近 "..s.days.." 天").." · Token",15,p.muted)
        local y=a and b and 58 or 74
        local summaries={{a,"今日",s.today,"today",todayInk},{b,"日均",s.average,"average",averageInk}}
        for _,v in ipairs(DSC.ordered(ctx,summaries,{1,2})) do
            if v[1] then
                q.txt("usage-"..v[4].."-label",col-167,y,41,27,v[2],15,p.muted)
                q.txt("usage-"..v[4],col-126,y-2,105,31,number(v[3]),20,v[5] or p.fg,"right");y=y+34
            end
        end
        local top=wide and 61 or 137
        if parts and not q.low then
            for i,key in ipairs(fields) do
                local x0=right+(i-1)*gap
                q.txt("usage-split-label-"..i,x0,top,gap-3,22,labels[i],14,p.muted)
                q.txt("usage-split-"..i,x0,top+19,gap-3,29,number(s.parts and s.parts[key]),18,p.colors[i])
            end
            top=top+54
        end
        local bucket=s.days==365 and 14 or s.days==90 and 3 or 1
        local values={}
        local peak,active,maximum=0,0,0
        for i=1,s.days do
            local j=(i-1)//bucket+1
            local value=s.ready and s.bins[i]
            if value then
                if value>0 then active=active+1 end
                maximum=math.max(maximum,value)
                values[j]=math.max(0,values[j] or 0)+value
            elseif values[j]==nil then values[j]=s.complete and 0 or -1 end
            peak=math.max(peak,values[j])
        end
        if peak>0 then for i,v in ipairs(values) do if v>=0 then values[i]=v/peak end end end
        local showActive,showPeak=DSC.field(ctx,4),q.high and DSC.field(ctx,5)
        local facts=not q.low and (wide or h>=385) and (showActive or showPeak)
        if facts or q.high or (q.low and parts) then
            local x0=wide and 20 or right;local span=wide and col-41 or (w-x0-20)
            local y0=wide and 150 or top+1
            if parts and s.parts and s.total and s.total>0 then
                q.box("usage-composition-track",x0,y0,span,6,p.track,2)
                local used=0
                for i,f in ipairs(fields) do
                    local dw=math.min(span-used,span*(s.parts[f] or 0)/s.total)
                    if dw*u>=1 then q.box("usage-composition-"..i,x0+used,y0,dw,6,p.colors[i]);used=used+dw end
                end
                y0=y0+14
            end
            if facts then
                local days=s.ready and (s.complete or active>0) and ((s.complete and "" or "≥ ")..active.." 天") or "—"
                if showActive then q.txt("usage-active-days",x0,y0+4,span*.5,28,"活跃 "..days,16,p.muted) end
                if showPeak then
                    q.txt("usage-peak",x0+span*.5,y0+4,span*.5,28,"单日峰值  "..number(s.ready and (s.complete or maximum>0) and maximum or nil),16,p.muted,"right")
                end
                y0=y0+43
            end
            if not wide then top=y0 end
        end
        local endY=h-(detailed and h>=276 and 46 or 15)
        local chart=(ctx.settings or {}).dscChart
        if #values>1 and (chart=="line" or chart=="area") then
            local count=#values
            for i=1,count do if values[i]<0 then values[i]=nil end end
            DSC.trend(q.put,"usage-series",right,top,w-right-20,endY-top,values,q.ink,{count=count,min=0,max=1,limit=5,fill=chart=="area"})
        else
            DSC.bars(q.put,"usage-series",right,top,w-right-20,endY-top,values,q.ink,2)
        end
        q.box("usage-baseline",right,endY,w-right-20,1,p.line)
        if endY<h-20 then
            local foot,span=endY+6,w-right-20
            q.txt("usage-date-first",right,foot,55,26,short(s.first),14,p.muted)
            q.txt("usage-date-sep",right+55,foot,19,26,"–",14,p.muted,"center")
            q.txt("usage-date-last",right+78,foot,55,26,short(s.last),14,p.muted)
            if not facts and showActive then
                local days=s.ready and (s.complete or active>0) and ((s.complete and "" or "≥ ")..active.." 天") or "— 天"
                q.txt("usage-active-days",right+135,foot,span-284,26,"活跃 "..days,14,p.muted,"center")
            end
            q.txt("usage-coverage",right+span-147,foot,147,26,s.coverage,14,p.muted,"right")
        end
        return q.scene
    end
    if small then
        text("usage-title",22,16,114,36,"AI 用量",23)
        local cell=s.days>30 and 56 or 72
        local quick={{"period-1","今日",cell},{"period-7","7 天",cell},{"period-30","30 天",cell}}
        if s.days>30 then quick[4]={"period-"..s.days,s.days==365 and "1 年" or "90 天",cell} end
        segments("period",126,12,1,"period-"..s.days,quick)
        text("usage-status",357,21,168,26,sync_text(),12,p.muted,"right")
        text("usage-total",22,59,285,63,number(s.total),48)
        text("usage-period",24,123,284,25,(s.days==1 and "今日" or "近 "..s.days.." 天").." · Token",15,p.muted)
        text("usage-today-label",340,69,51,25,"今日",15,p.muted)
        text("usage-today",391,65,134,34,number(s.today),22,todayInk or p.fg,"right")
        text("usage-average-label",340,105,51,25,"日均",15,p.muted)
        text("usage-average",391,101,134,34,number(s.average),22,averageInk or p.fg,"right")
        columns(22,158,504,20);composition(22,210,504,5)
        -- The home renderer creates one widget per preview bar. Retain all days
        -- in long periods by grouping the miniature into at most thirty bars.
        local bucket=s.days==365 and 14 or s.days==90 and 3 or 1
        local values={}
        local peak=0
        for i=1,s.days do
            local j=(i-1)//bucket+1
            local value=s.ready and s.bins[i]
            if value then values[j]=math.max(0,values[j] or 0)+value
            elseif values[j]==nil then values[j]=s.complete and 0 or -1 end
            peak=math.max(peak,values[j])
        end
        if peak>0 then for i,v in ipairs(values) do if v>=0 then values[i]=v/peak end end end
        add({id="usage-series",type="bars",x=24,y=229,width=500,height=46,values=values,color=p.colors[1],radius=2})
        rect("usage-baseline",24,276,500,1,p.line)
        text("usage-date-first",24,280,100,19,short(s.first),12,p.muted)
        if bucket>1 then text("usage-date-middle",154,280,240,19,"每 "..bucket.." 天合计",12,p.muted,"center") end
        text("usage-date-last",424,280,100,19,short(s.last),12,p.muted,"right")
        text("usage-active-days",22,301,220,20,(s.complete or s.seen>0) and s.ready and ("活跃 "..s.active.." 天") or "活跃 — 天",12,p.muted)
        text("usage-coverage",246,301,278,20,s.coverage,12,p.muted,"right")
        return scene
    end
    local st=ctx.state
    local section=st.section or "overview"
    local nav={
        text=text,
        box=function(id,x,y,w,h,color,r,motion)
            add({id=id,type="rect",x=x,y=y,width=w,height=h,color=color,radius=r,motion=motion})
        end,
        action=function(id,x,y,w,h,label,_,navigation) return action(id,x,y,w,h,label,navigation) end
    }
    detail_back(nav,ctx.theme,"home","home")
    text("usage-title",133,15,196,40,"AI 用量",27)
    text("usage-status",346,23,263,24,sync_text(),14,p.muted,"right")
    segments("period",618,12,5,"period-"..s.days,{
        {"period-1","今日",74},{"period-7","7 天",74},{"period-30","30 天",74},
        {"period-90","90 天",74},{"period-365","1 年",74}})
    local function ranking(kind,x,y,w,h,compact)
        local rows=s[kind]
        local title=kind=="tools" and "按工具" or "按模型"
        local page=clamp_page(st[kind.."Page"],math.ceil(#rows/3))
        panel(kind,x,y,w,h)
        text(kind.."-heading",x+20,y+13,w-170,30,title,20)
        if compact then page=0
        else
            text(kind.."-page",x+w-188,y+20,56,22,(page+1).." / "..math.max(1,math.ceil(#rows/3)),13,p.muted,"center")
            button(kind.."-prev",x+w-124,y+7,49,44,"‹",nil,page==0)
            button(kind.."-next",x+w-68,y+7,49,44,"›",nil,(page+1)*3>=#rows)
        end
        local limit=compact and (low and 1 or high and 3 or 2) or 3
        local row_h=compact and 96/limit or 68
        for i=1,limit do
            local row=rows[page*3+i]
            if row then
                local ry=y+(compact and 35+row_h/2 or 65)+(i-1)*row_h
                local label=kind=="tools" and tool_name(row.tool) or row.model
                rect(kind.."-dot-"..i,x+20,ry+7,8,8,p.colors[i],2)
                local size=compact and high and 15 or 17
                text(kind.."-name-"..i,x+38,ry,w-194,28,clip(label,label and utf8.len(label)~=#label and 16 or 28),size)
                text(kind.."-total-"..i,x+w-137,ry-1,117,30,number(row.totalTokens),compact and high and 16 or 20,p.fg,"right")
                if not compact and not low and count(row.totalTokens) then
                    rect(kind.."-track-"..i,x+21,ry+36,w-42,4,p.track,2)
                    if s.total and s.total>0 then rect(kind.."-bar-"..i,x+21,ry+36,(w-42)*math.min(1,(row.totalTokens or 0)/s.total),4,p.colors[i],2) end
                end
            end
        end
        if #rows==0 then text(kind.."-empty",x+20,y+(compact and 66 or 111),w-40,32,"暂无此范围的来源明细",16,p.muted) end
    end
    local function activity()
        local a=s.u.activityYear
        local y=(a and a.year) or (s.now and civil(s.now))
        panel("activity",18,244,646,284)
        text("activity-title",38,258,248,31,"年度 Token 活动",21)
        text("heat-year",462,263,181,24,y and y.." 年" or "—",16,p.muted,"right")
        if not y then text("heat-empty",38,353,604,34,"等待年度活动数据",18,p.muted,"center");return end
        local first=serial(y,1,1)
        local len=serial(y+1,1,1)-first
        local weekday=(first+3)%7
        local latest=s.now or s.last
        local raw=(a and s.ready and a.values) or {}
        local values,peak,active,known={},0,0,0
        for i=1,len do
            local value=count(raw[i])
            if latest and first+i-1>latest then values[i]=-2
            elseif value then
                peak=math.max(peak,value);known=known+1
                if value>0 then active=active+1 end
                values[i]=value
            else values[i]=-1 end
        end
        if peak>0 then for i=1,len do if values[i]>0 then values[i]=values[i]/peak end end end
        if not low then text("heat-peak",38,296,454,24,"峰值单日   "..number(known>0 and peak or nil),15,p.muted) end
        if high and known>0 then text("heat-known",415,296,228,24,"已记录 "..known.." 天",15,p.muted,"right") end
        local hx,hy,hw,hh=62,336,580,83
        text("heat-mon",37,hy-2,22,18,"一",12,p.muted)
        text("heat-wed",37,hy+22,22,18,"三",12,p.muted)
        text("heat-fri",37,hy+45,22,18,"五",12,p.muted)
        text("heat-sun",37,hy+68,22,18,"日",12,p.muted)
        add({id="usage-year-heatmap",type="heatmap",x=hx,y=hy,width=hw,height=hh,values=values,
            startWeekday=weekday,cellGap=2,palette=p.heat,background=p.surface,color=p.line})
        local cols=math.ceil((weekday+len)/7)
        for m=1,12 do
            local col=(weekday+serial(y,m,1)-first)//7
            text("heat-month-"..m,hx+col*(hw+2)/cols,hy+hh+7,37,19,m.."月",12,p.muted)
        end
        rect("heat-divider",38,456,605,1,p.line)
        local coverage=(not a or known==0) and "等待数据" or a.coverage=="complete" and "完整记录" or "部分记录"
        text("usage-active-days",38,476,274,27,(known>0 and ("活跃 "..active.." 天") or "活跃 — 天").." · "..coverage,15,p.muted)
        rect("heat-key-unknown-outline",291,482,12,12,p.line,2)
        rect("heat-key-unknown-inner",292,483,10,10,p.surface,1)
        text("heat-key-unknown-text",309,479,44,20,"未知",12,p.muted)
        rect("heat-key-future",360,486,4,4,p.muted,2)
        text("heat-key-future-text",372,479,44,20,"未来",12,p.muted)
        text("heat-legend-low",472,480,24,20,"少",12,p.muted)
        for i,color in ipairs(p.heat) do rect("heat-key-"..i,492+(i-1)*24,481,17,13,color,3) end
        text("heat-legend-high",619,480,24,20,"多",12,p.muted)
    end
    local function quota()
        local rows,index,q=quota_selection(s.u,st)
        panel("quota",678,244,328,284)
        text("quota-title",698,258,162,32,"账户额度",21)
        local wins=q and q.windows or {}
        local page=clamp_page(st.quotaPage,math.ceil(#wins/2))
        if #rows>1 then
            text("quota-index",853,269,31,20,index.."/"..#rows,12,p.muted,"right")
            button("quota-prev",890,252,45,44,"‹")
            button("quota-next",941,252,45,44,"›")
        end
        if not q then
            text("quota-empty",698,348,288,35,"尚未连接额度来源",20,p.fg,"center")
            text("quota-note",698,393,288,32,"在上位机连接账户后同步",15,p.muted,"center")
            return
        end
        text("quota-tool",698,305,192,28,clip(tool_name(q.tool),18),18)
        text("quota-status",880,307,106,25,statuses[q.status] or "状态未知",14,q.status=="ok" and p.colors[3] or p.muted,"right")
        for j=1,2 do
            local win=wins[page*2+j]
            if win then
                local yy=344+(j-1)*64
                local label=window_name(win)
                local pct=count(win.remainingPercent)
                local val=pct and string.format("剩余 %.0f%%",pct) or "—"
                if win.status=="unlimited" then val="无限制"
                elseif win.unit=="currency" and type(win.remaining)=="number" then val=(win.currency or "").." "..string.format("%.2f",win.remaining)
                elseif win.unit=="count" and count(win.remaining) then val=number(win.remaining)..(count(win.limit) and (" / "..number(win.limit)) or "") end
                local tone=(q.status~="ok" or win.status=="stale" or val=="—") and p.muted or pct and pct<=10 and p.colors[4] or p.colors[3]
                text("quota-window-"..j,698,yy,133,22,clip(label,9),14,p.muted)
                text("quota-value-"..j,832,yy-3,154,27,val,#val>14 and 15 or 18,tone,"right")
                if pct then
                    rect("quota-track-"..j,698,yy+25,288,4,p.track,2)
                    rect("quota-bar-"..j,698,yy+25,288*math.min(1,pct/100),4,tone,2)
                end
                local day,mins=date_time(win.resetAt,s.offset)
                local note=day and ("重置 "..stamp(day,mins)) or win.status=="stale" and "上次快照" or nil
                if note then text("quota-reset-"..j,698,yy+32,288,21,note,12,p.muted) end
            end
        end
        if #wins==0 then
            text("quota-empty",698,360,288,34,statuses[q.status] or "暂无额度记录",21,p.fg,"center")
            local notes={needsAuth="在上位机授权此账户",disabled="在上位机启用此来源",unsupported="此工具暂未提供额度接口",
                notInstalled="上位机未检测到此工具",error="在上位机查看连接状态",noData="等待来源返回额度"}
            text("quota-note",698,400,288,26,notes[q.status] or "等待上位机同步",14,p.muted,"center")
        end
        rect("quota-divider",698,471,288,1,p.line)
        local d,m=date_time(q.updatedAt,s.offset)
        local meta=source_names[q.source] or "额度快照"
        if high and q.plan then meta=meta.." · "..clip(q.plan,14) end
        if not low then text("quota-meta",698,478,#wins>2 and 187 or 288,20,meta,12,p.muted) end
        if d and (high or q.status=="stale") then text("quota-updated",698,499,183,19,"更新 "..stamp(d,m),12,p.muted) end
        if #wins>2 then button("quota-windows",887,476,99,44,"更多 "..(page+1).."/"..math.ceil(#wins/2)) end
    end
    local function overview()
        panel("total",18,72,988,158)
        text("usage-heading",38,88,260,24,"总 Token",16,p.muted)
        text("usage-total",36,112,285,66,number(s.total),47)
        local range=s.days==1 and "今日" or "近 "..s.days.." 天"
        if high and s.first and s.last then range=short(s.first).." – "..short(s.last) end
        text("usage-period",39,187,282,28,range.." · "..s.coverage,14,p.muted)
        rect("total-divider",326,93,1,113,p.line)
        columns(352,low and 111 or 94,642,26);composition(352,low and 177 or 154,630,7)
        local rate=s.u.rate
        local now=ctx.epochSeconds or 0
        local age=rate and type(rate.updatedAtEpoch)=="number" and now-rate.updatedAtEpoch
        local tpm=nil
        -- The rate rolls independently of the slower full history snapshot.
        if rate and rate.windowSeconds==60 and age and age>=0 and age<60
           and count(rate.outputTokensPerMinute) and (rate.tokensPerMinute==0 or type(rate.samples)=="table") then
            tpm=0
            for _,row in ipairs(rate.samples or {}) do
                if type(row)=="table" and count(row[1]) and row[1]>now-60 and row[1]<=now then tpm=tpm+(count(row[3]) or 0) end
            end
        end
        if not low then
            text("rate-value",352,183,208,25,"实时输出  "..number(tpm).." TPM",14,p.muted)
            if high then text("usage-requests",562,183,180,25,"请求  "..number(s.requests),14,p.muted,"center") end
            if not DSC or DSC.field(ctx,2) then text("usage-average",746,183,236,25,"日均  "..number(s.average),14,averageInk or p.muted,"right") end
        end
        activity();quota()
        ranking("tools",18,542,488,153,true);ranking("models",518,542,488,153,true)
    end

    local function trends()
        local rows=observed(s)
        local priced=false
        for _,i in ipairs(rows) do if count(tonumber(s.records[i].costUsd)) then priced=true;break end end
        local money=st.metric=="cost" and priced
        local candles=st.chart=="candles"
        local model=st.group=="model"
        panel("trend",18,72,988,363)
        text("trend-heading",38,91,160,34,"用量趋势",21)
        segments("chart",207,83,3,candles and "chart-candles" or "chart-stacked",
            {{"chart-stacked","柱状图",82},{"chart-candles","K 线",72}})
        segments("metric",391,83,3,money and "metric-cost" or "metric-tokens",
            {{"metric-tokens","Token",81},{"metric-cost","成本",70,not priced}})
        segments("group",574,83,3,not money and (model and "group-model" or "group-tool"),
            {{"group-tool","按工具",86,money},{"group-model","按模型",86,money}})
        text("trend-note",762,97,222,25,not priced and "费用暂无数据" or money and "单位 · USD" or "单位 · Token",14,p.muted,"right")
        local series,scale,has=trend_series(s,st,p.colors,money)
        local x,y,w,h=100,152,877,168
        for i=0,4 do
            local yy=y+i*h/4
            rect("trend-line-"..i,x,yy,w,1,p.line)
            local value=scale*(4-i)/4
            local label=money and usd(value) or (value<10 and value%1~=0 and string.format("%.1f",value) or number(value))
            text("trend-axis-"..i,32,yy-9,57,22,label,13,p.muted,"right")
        end
        local bucket=s.days<=7 and 2 or s.days<=30 and 3 or s.days<=90 and 7 or 14
        if has then
            add({id="usage-trend-chart",type="usage-chart",x=x,y=y,width=w,height=h,
                variant=candles and "candles" or "stacked",bucketSize=bucket,series=series})
        else text("trend-empty",x,y+62,w,34,"暂无此范围的每日记录",18,p.muted,"center") end
        if s.first then
            local ticks=math.min(6,s.days)
            for j=1,ticks do
                local ratio=ticks==1 and 0.5 or (j-1)/(ticks-1)
                local at=x+ratio*w
                local align=j==1 and "left" or j==ticks and "right" or "center"
                text("trend-date-"..j,at-(align=="left" and 0 or align=="right" and 69 or 34),328,69,21,
                    short(s.first+math.floor((s.days-1)*ratio+.5)),13,p.muted,align)
            end
        end
        for i,row in ipairs(series) do
            local xx=39+(i-1)*159
            rect("trend-legend-dot-"..i,xx,364,10,10,row.color,3)
            text("trend-legend-"..i,xx+16,359,141,24,clip(row.label,15),14)
        end
        text("trend-definition",38,396,947,25,candles and ("每 "..bucket.." 天一组 · 首个与末个观测日、组内最高与最低"..(money and "成本" or "用量")) or
            (money and "每日已记录成本 · 空缺日期不计价" or "每日 Token · 按日堆叠"),14,p.muted)
        panel("daily",18,449,988,246)
        text("daily-heading",38,463,170,29,"每日明细",21)
        text("daily-count",170,469,251,22,#rows.." 个观测日",14,p.muted)
        local pages=math.max(1,math.ceil(#rows/4))
        local page=clamp_page(st.dayPage or st.daypage,pages)
        text("daily-page",760,470,100,22,(page+1).." / "..pages,14,p.muted,"right")
        button("day-prev",884,454,46,44,"‹",nil,page==0)
        button("day-next",939,454,46,44,"›",nil,page+1>=pages)
        local function cells(id,yy,vals,size,head)
            text(id.."-date",39,yy,106,24,vals[1],size,head and p.muted or p.fg)
            text(id.."-tool",166,yy,288,24,clip(vals[2],25),size,head and p.muted or p.fg)
            text(id.."-tokens",457,yy,188,24,vals[3],size,head and p.muted or p.fg,"right")
            text(id.."-cost",650,yy,167,24,vals[4],size,p.muted,"right")
            if high then text(id.."-delta",822,yy,160,24,vals[5],size,head and p.muted or (vals[5]:sub(1,1)=="+" and p.colors[3] or p.muted),"right") end
        end
        cells("day-head",512,{"日期","主要工具","Token","成本 · USD","较前一日"},14,true)
        rect("daily-rule",39,539,946,1,p.line)
        for j=1,4 do
            local i=rows[page*4+j]
            if i then
                local prev=(i==1 and s.previous) or s.bins[i-1]
                local delta=prev and prev>0 and string.format("%+.1f%%",(s.bins[i]/prev-1)*100) or "—"
                cells("day-"..j,550+(j-1)*34,{short(s.first+i-1),top_tool(s,i),number(s.bins[i]),usd(s.records[i].costUsd),delta},16,false)
            end
        end
        if #rows==0 then text("daily-empty",38,584,946,30,"同步用量后可查看逐日记录",16,p.muted,"center") end
    end
    local function sources()
        local list=s.u.quotas or {}
        local pages=math.max(1,math.ceil(#list/6))
        local page=clamp_page(st.sourcePage,pages)
        panel("quota-sources",18,72,483,623)
        text("sources-heading",39,87,229,30,"工具状态",21)
        text("sources-page",273,97,81,23,(page+1).." / "..pages,14,p.muted,"right")
        button("sources-prev",373,79,46,44,"‹",nil,page==0)
        button("sources-next",434,79,46,44,"›",nil,page+1>=pages)
        for j=1,6 do
            local idx=page*6+j
            local q=list[idx]
            if q then
                local yy=142+(j-1)*83
                local label=tool_name(q.tool)
                rect("source-dot-"..j,40,yy+10,9,9,q.status=="ok" and p.colors[3] or q.status=="error" and p.colors[4] or p.muted,4)
                text("source-name-"..j,60,yy,229,31,clip(label,20),19)
                local meta=q.source=="none" and "额度" or (source_names[q.source] or "额度快照")
                if high and q.plan then meta=meta.." · "..clip(q.plan,16) end
                if not low then text("source-origin-"..j,60,yy+34,308,22,meta,14,p.muted) end
                text("source-status-"..j,291,yy+4,164,30,statuses[q.status] or "状态未知",16,q.status=="ok" and p.colors[3] or p.muted,"right")
                text("source-more-"..j,458,yy+1,23,28,"›",19,p.muted,"right")
                rect("source-rule-"..j,40,yy+70,440,1,p.line)
                action("source-select-"..idx,30,yy-5,459,73,label)
            end
        end
        if #list==0 then text("source-empty",39,311,441,42,"尚未同步工具状态",19,p.muted,"center") end
        text("source-note",39,653,438,23,"选择工具查看额度与重置时间",14,p.muted)
        ranking("tools",516,72,490,305,false)
        ranking("models",516,390,490,305,false)
    end
    if section=="trends" then trends() elseif section=="sources" then sources() else overview() end
    detail_tabs(nav,ctx.theme,{{"overview","概览"},{"trends","趋势"},{"sources","来源"}},section,"section-","usage-section-selection")
    local f=focus_box or {x=18,y=12,width=96,height=44}
    selection("usage-encoder-focus",f.x+3,f.y+3,f.width-6,f.height-6,p.focus,11,focus_box and 0.13 or 0)
    scene.nodes[#scene.nodes].motion="action-focus"
    scene.nodes[#scene.nodes].focusInset=3*sc
    return scene
end
local function on_event(ctx,event)
    local state={}
    for k,v in pairs(ctx.state) do state[k]=v end
    local id=event.id or ""
    local function range(n)
        for _,v in ipairs(ranges) do
            if v==n then
                state.periodDays=n;state.period=n;state.toolsPage=0;state.modelsPage=0;state.dayPage=0;state.daypage=0
                return state
            end
        end
    end
    if event.type=="set_period" then return range(event.days) end
    if event.type=="click" or event.type=="rotate" then
        local step=event.type=="click" and 1 or math.tointeger(event.delta or 0)
        if not step or step%3==0 then return nil end
        local at=({[1]=1,[7]=2,[30]=3})[period(state)] or 3
        return range(ranges[(at-1+step)%3+1])
    end
    if event.type~="action" then return nil end
    if id:sub(1,7)=="period-" then return range(tonumber(id:sub(8))) end
    for _,section in ipairs({"overview","trends","sources"}) do
        if id=="section-"..section or (section=="sources" and id=="section-sources-quota") then state.section=section;return state end
    end
    if id=="group-model" or id=="group-tool" then state.group=id:sub(7);return state end
    if id=="chart-stacked" or id=="chart-candles" then state.chart=id:sub(7);return state end
    if id=="metric-tokens" or id=="metric-cost" then state.metric=id:sub(8);return state end
    local u=ctx.data.usage or {}
    local rows,idx,q=quota_selection(u,state)
    if id=="quota-next" or id=="quota-prev" then
        if #rows==0 then return nil end
        idx=((idx-1+(id=="quota-next" and 1 or -1))%#rows)+1
        state.quotaTool=rows[idx].tool;state.quotatool=state.quotaTool;state.quotaPage=0;return state
    end
    if id=="quota-windows" and q and #(q.windows or {})>2 then
        state.quotaPage=((tonumber(state.quotaPage) or 0)+1)%math.ceil(#q.windows/2);return state
    end
    if id:sub(1,14)=="source-select-" then
        local entry=rows[tonumber(id:sub(15))]
        if entry then state.quotaTool=entry.tool;state.quotatool=entry.tool;state.quotaPage=0;state.section="overview";return state end
    end
    local function turn(key,n,page_size,old)
        local pages=math.ceil(n/page_size)
        state[key]=clamp_page(clamp_page(state[key] or old,pages)+(id:sub(-4)=="next" and 1 or -1),pages)
        return state
    end
    if id=="sources-next" or id=="sources-prev" then return turn("sourcePage",#rows,6) end
    if id=="day-next" or id=="day-prev" then
        -- Desktop preview handles the event and renders under a single instruction
        -- budget. Count only distinct in-range dates here; the renderer totals them.
        local n=period(state)
        local key=n==1 and "today" or n.."d"
        local window
        for _,w in ipairs(u.windows or {}) do if w.period==key then window=w;break end end
        local last=(window and parse_day(window.to)) or (u.history and parse_day(u.history.to)) or
            date_time(ctx.now,offsets[u.timeZone] or ctx.usageTimeOffsets or offsets[ctx.timeZone] or 0)
        local count_days=0
        if last then
            local first,to=iso(last-n+1),iso(last)
            local seen={}
            for _,row in ipairs((u.history and u.history.daily) or (window and window.daily) or u.daily or {}) do
                if type(row.date)=="string" and row.date>=first and row.date<=to and not seen[row.date]
                    and (count(row.totalTokens) or count(row.tokens)) then
                    seen[row.date]=true;count_days=count_days+1
                end
            end
        end
        turn("dayPage",count_days,4,state.daypage)
        state.daypage=state.dayPage;return state
    end
    for _,kind in ipairs({"tools","models"}) do
        if id==kind.."-next" or id==kind.."-prev" then return turn(kind.."Page",#summary(ctx,period(state))[kind],3) end
    end
    return nil
end
local function portrait(ctx,n,x,y)
    local page=(ctx.state or {}).section or "overview"
    if y<64 and x>=615 then return -296,80,1 end -- time range gets its own line
    if y<64 or y>=700 then return end
    if page=="overview" then
        if y<238 then return 0,85,1 end
        if y<537 then
            if x<670 then return 20-18*1.50,340-244*1.50,1.50 end
            return 24-678*1.25,803-244*1.25,1.25
        end
        local start=x<513 and 18 or 518
        return 460-start*1.10,(x<513 and 803 or 995)-542*1.10,1.10
    elseif page=="trends" then
        return 0,y<446 and 115 or 390,1
    elseif page=="sources" then
        -- Three panels keep a common baseline in a two-column directory.
        return 0,170,1
    end
end
local entry={render=portrait_page(render,portrait),on_event=on_event}
if DSC then return DSC.bind("ai-usage",entry) end
return entry
