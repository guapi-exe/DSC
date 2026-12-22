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
local dark={bg="#19191B",tile="#222225",soft="#2C2C2F",sel="#373739",rail="#141416",line="#38383C",fg="#F5F5F6",sub="#B2B2B9",dim="#9A9BA5",gold="#FFBD52",amber="#FAC77D",blue="#83B9F4",mint="#85CFB1",pink="#E99089",cloud="#CEDDEF",moon="#F0D9A2"}
local light={bg="#F5F5F6",tile="#FFFFFF",soft="#E8E8EB",sel="#D7D8DD",rail="#E8E8EB",line="#DCDDE1",fg="#1B1E23",sub="#565960",dim="#666B73",gold="#ED9819",amber="#9B5D06",blue="#2869A8",mint="#287965",pink="#B34646",cloud="#8299B2",moon="#B88B36"}
local tabs={{"forecast","天气预报"},{"metrics","气象指标"},{"calendar","月历"}}
local function num(x,u)
    if type(x)~="number" then return "—" end
    local v=math.floor(math.abs(x)+.5)
    return (x<0 and v>0 and "-" or "")..v..(u or "")
end
local function dec(x,u) return x and string.format("%.1f",x)..(u or "") or "—" end
local function deg(x) return num(x,"°") end
local function trim(s,n)
    if not s then return "—" end
    local i=utf8.offset(s,n+1);if i and i<=#s then return s:sub(1,i-1).."…" end
    return s
end
local function conditions(c,day)
    if not c then return "—",nil,"dim" end
    if c==0 then return "晴",day==0 and "moon" or "sun",day==0 and "moon" or "gold" end
    if c==1 then return "晴间多云",day==0 and "cloud-moon" or "cloud-sun",day==0 and "moon" or "gold" end
    if c==2 or c==3 then return c==2 and "多云" or "阴","cloud","cloud" end
    if c<=48 then return "雾","cloud-fog","sub" end
    if c>=95 then return "雷雨","cloud-lightning","amber" end
    if c>=71 and c<=77 or c==85 or c==86 then return "雪","cloud-snow","blue" end
    return (c==65 or c==82) and "大雨" or (c==63 or c==81) and "中雨" or "小雨","cloud-rain","blue"
end
local function wind(x)
    if not x then return "风速" end
    return ({"北","东北","东","东南","南","西南","西","西北"})[math.floor(x/45+.5)%8+1].."风"
end
local function cnWind(x)
    if not x then return "—" end
    for i,n in ipairs({1,6,12,20,29,39,50,62,75,89,103,118}) do if x<n then return (i-1).." 级" end end
    return "12 级以上"
end
local function dateKey(date) return tonumber(date:sub(1,4))*12+tonumber(date:sub(6,7))-1 end
local function monthKey(k) return string.format("%04d-%02d",k//12,k%12+1) end
local function weekday(s)
    local y,m,d=tonumber(s:sub(1,4)),tonumber(s:sub(6,7)),tonumber(s:sub(9,10));if m<3 then y=y-1 end
    return (y+y//4-y//100+y//400+({0,3,2,5,0,3,5,1,4,6,2,4})[m]+d+6)%7+1
end
local week={"一","二","三","四","五","六","日"}
local function canvas(ctx,W,H,small)
    local p=ctx.theme=="light" and light or dark
    local sx,sy=ctx.width/W,ctx.height/H;local z=math.min(sx,sy)
    local scene={width=ctx.width,height=ctx.height,background=small and p.tile or p.bg,nodes={},actions={}}
    local d={p=p};local focus
    function d.add(id,t,x,y,w,h,color,params)
        local n=params or {};n.id=id;n.type=t;n.x=x*sx;n.y=y*sy;n.width=w*sx;n.height=h*sy;n.color=color or p.fg
        scene.nodes[#scene.nodes+1]=n;return n
    end
    function d.box(id,x,y,w,h,color,r,motion)
        return d.add(id,"rect",x,y,w,h,color,{radius=(r or 0)*z,motion=motion})
    end
    function d.text(id,x,y,w,h,t,size,color,align)
        d.add(id,"text",x,y,w,h,t and (color or p.fg) or p.dim,{text=tostring(t or "—"),fontSize=size*z,align=align or "left"})
    end
    function d.icon(id,x,y,size,key,col)
        d.add(id,"icon",x+size*(1-z/sx)/2,y+size*(1-z/sy)/2,size*z/sx,size*z/sy,col,{icon=key})
    end
    function d.sky(id,x,y,size,v)
        local _,key,col=conditions(v.code,v.day)
        if not key then return end
        if key=="sun" then d.box(id,x+size*.14,y+size*.14,size*.72,size*.72,p.gold,size*.36)
        else d.icon(id,x,y,size,key,p[col]) end
    end
    function d.art(id,x,y,w,h,v)
        if v.site and v.site.lat>35.5 and v.site.lat<37.1 and v.site.lon>119.5 and v.site.lon<121.2 and v.day==1 and v.code and v.code<=1 then
            d.add(id,"icon",x,y,w,h,p.fg,{icon="wx-coast"})
        else local side=math.min(w,h)*.83;d.sky(id,x+(w-side)/2,y+(h-side)/2,side,v) end
    end
    function d.action(id,x,y,w,h,label,_,nav)
        local a={id=id,x=x*sx,y=y*sy,width=w*sx,height=h*sy,label=label,navigation=nav}
        if ctx.focused and ctx.actionFocus==#scene.actions then focus=a end
        scene.actions[#scene.actions+1]=a;return a
    end
    function d.btn(id,x,y,w,h,t,selected)
        if selected~=nil then d.box(id.."-bg",x,y,w,h,selected and p.sel or p.soft,10) end
        d.text(id.."-txt",x,y+(h-22)/2,w,26,t,17,selected==false and p.sub or p.fg,"center");d.action(id,x,y,w,h,t)
    end
    function d.finish()
        if not small then
            local a=focus or scene.actions[1];local inset=3*z
            if a then scene.nodes[#scene.nodes+1]={id="encoder-focus",type="rect",x=a.x+inset,y=a.y+inset,width=a.width-2*inset,height=a.height-2*inset,color=p.fg,radius=10*z,opacity=.14,motion="action-focus",focusInset=inset} end
        end
        return scene
    end
    function d.curve(id,x,y,w,h,values,count,col,dots,selected)
        local lo,hi=1e9,-1e9
        for i=1,count do local v=values[i];if v then lo=math.min(lo,v);hi=math.max(hi,v) end end
        if lo>hi then return end
        if lo==hi then lo=lo-.5;hi=hi+.5 end
        local k=1;while k<=count do
            local start=k;local s={};while k<=count and values[k] do
                if k>start then local prev=values[k-1];for j=1,5 do local t=j/6;s[#s+1]=prev+(values[k]-prev)*t*t*(3-2*t) end end
                s[#s+1]=values[k];k=k+1
            end
            if #s>1 then d.add(id..start,"sparkline",x+(start-1)*w/(count-1),y,(k-start-1)*w/(count-1),h,col,{rangeMin=lo,rangeMax=hi,values=s,strokeWidth=2.4*z,background=p.tile}) end
            k=k+1
        end
        if dots then for i=1,count do if values[i] then
            local r=i==selected and 5 or 3;local cx=x+(i-1)*w/(count-1);local cy=y+h*(1-(values[i]-lo)/(hi-lo))
            d.box(id.."-pt"..i,cx-r,cy-r,2*r,2*r,col,r)
        end end end
    end
    return d
end
local function stamp(wx)
    local v=wx.data
    if wx.pending==3 then return "更新中…" end
    if not v then return "选择城市" end
    return (wx.stale and "上次 "..v.time:sub(6,10).." " or "")..v.time:sub(12,16)..(wx.stale and "" or " 更新")
end
local function large_preview(ctx,wx)
    local v=wx.data;local pSize=956;local d=canvas(ctx,pSize,504,true);local p=d.p;local today=v.today or v.days[v.index+1]
    d.icon("pin",36,28,23,"map-pin",p.sub)
    d.text("city",71,23,602,42,trim(v.site.city,19),25)
    d.text("stamp",652,27,266,34,stamp(wx),19,p.sub,"right")
    local w=math.min(240,103+64*(#num(v.temp)-1))
    d.text("temperature",33,73,w+45,140,deg(v.temp),w>170 and 95 or 116)
    local x=57+w
    d.text("condition",x,95,207,48,conditions(v.code),31)
    d.text("feels",x,154,194,38,"体感 "..deg(v.feels),22,p.sub)
    d.icon("up",39,218,22,"arrow-up",p.sub);d.text("high",68,214,77,36,deg(today.hi),22)
    d.icon("down",143,218,22,"arrow-down",p.sub);d.text("low",171,214,94,36,deg(today.lo),22)
    d.art("sky",468,32,454,208,v)
    local entries={{"wind",wind(v.direction),cnWind(v.wind)},{"droplet","湿度",num(v.humidity,"%")},{"umbrella","降水概率",num(v.hours[1].pop,"%")},{"waves","US AQI",num(v.aqi)}}
    for i,row in ipairs(entries) do local left=39+226*(i-1)
        d.icon("metric-i"..i,left,284,21,row[1],p.sub);d.text("metric-k"..i,left+30,279,97,34,row[2],19,p.sub)
        d.text("metric-v"..i,left+109,275,84,39,row[3],23,p.fg,"right")
    end
    d.box("rule",36,335,884,1,p.line)
    for i=1,7 do local h=v.hours[i];local cx=89+(i-1)*129.5
        d.text("hour"..i,cx-55,359,110,30,i==1 and "现在" or h.time,19,p.sub,"center")
        d.sky("sky"..i,cx-19,399,38,i==1 and v or h)
        d.text("value"..i,cx-55,446,110,35,deg(i==1 and v.temp or h.temp),22,p.fg,"center")
    end
    return d.finish()
end
local function preview(ctx,wx)
    if wx.data and ctx.width>=1340 and ctx.width/ctx.height<2.65 then return large_preview(ctx,wx) end
    local wide=ctx.width/ctx.height>2.65
    local W=wide and 956 or 471
    local d=canvas(ctx,W,245,true);local p=d.p;local v=wx.data
    d.icon("pin",20,17,18,"map-pin",p.sub)
    d.text("city",44,15,W-198,28,v and trim(v.site.city,12) or "天气",17)
    d.text("stamp",W-184,17,165,25,stamp(wx),14,p.dim,"right")
    if not v then
        d.icon("cloud",W-148,77,90,"cloud-sun",p.amber)
        d.text("empty",24,88,W-160,44,wx.pending==3 and "正在更新天气" or "选择天气城市",26)
        d.text("hint",24,138,W-165,60,wx.notice or "点开卡片手动选城或通过网络定位",15,p.sub)
        return d.finish()
    end
    local today=v.today or v.days[v.index+1];local tw=math.min(137,46+31*(#num(v.temp)-1))
    d.text("temperature",18,42,tw+30,81,deg(v.temp),tw>95 and 51 or 64)
    d.text("condition",34+tw,56,130,29,conditions(v.code),20)
    d.text("feels",34+tw,90,115,24,"体感 "..deg(v.feels),15,p.sub)
    d.icon("up",21,126,15,"arrow-up",p.sub);d.text("high",38,124,43,23,deg(today.hi),14,p.sub)
    d.icon("down",76,126,15,"arrow-down",p.sub);d.text("low",91,124,40,23,deg(today.lo),14,p.sub)
    d.text("humid",137,124,91,23,"湿度 "..num(v.humidity,"%"),14,p.sub)
    d.art("sky",217,40,246,109,v)
    if wide then
        for i,pair in ipairs({{wind(v.direction),cnWind(v.wind)},{"US AQI",num(v.aqi)},{"降水概率",num(v.hours[1].pop,"%")}}) do
            local x=477+(i-1)*150;d.text("k"..i,x,61,144,24,pair[1],16,p.sub,"center");d.text("v"..i,x,92,144,41,pair[2],25,p.fg,"center")
        end
    end
    d.box("rule",20,152,W-40,1,p.line)
    for i=1,7 do local h=v.hours[i];local x=37+(i-1)*(W-74)/6
        d.text("hour"..i,x-35,161,70,21,i==1 and "现在" or h.time,14,p.sub,"center")
        d.sky("sky"..i,x-12,184,24,i==1 and v or h)
        d.text("value"..i,x-35,212,70,25,deg(i==1 and v.temp or h.temp),16,p.fg,"center")
    end
    return d.finish()
end
local function header(d,ctx,wx,loc)
    local p=d.p;local v=wx.data
    local navigation="home";if loc and (v or ctx.state.section=="keys") then navigation=nil end
    detail_back(d,ctx.theme,"back",navigation)
    d.text("title",130,15,186,42,loc and "天气位置" or "天气",27)
    if not loc and v then
        d.icon("pin",210,24,19,"map-pin",p.sub);d.text("city",239,21,272,34,trim(v.site.city,13),19,p.sub)
        d.icon("down",239+math.min(260,20*utf8.len(trim(v.site.city,13))),27,15,"chevron-down",p.sub)
        d.action("location",199,12,335,44,"天气位置")
        local note=wx.notice or (v.time:sub(6,7).." 月 "..v.time:sub(9,10).." 日    "..stamp(wx))
        d.text("stamp",538,23,390,28,note,16,wx.notice and p.amber or p.sub,"right")
        d.box("refresh-bg",952,12,44,44,p.tile,11);d.icon("refresh-icon",964,24,20,"refresh-cw",p.sub);d.action("refresh",952,12,44,44,"刷新天气")
    else d.text("source",468,23,525,28,"Open-Meteo  ·  CAMS  ·  GeoNames",15,p.dim,"right") end
end
local measures={{"temp","气温","°","gold"},{"feels","体感","°","amber"},{"pop","降水","%","blue"},{"wind","风速","","mint"},{"humidity","湿度","%","blue"}}
local function forecast(d,v,s)
    local p=d.p;local today=v.days[v.index+1];local measure=measures[s.metric] or measures[1];local off=s.later and 12 or 0
    d.box("now",28,78,532,226,p.tile,18)
    local tw=math.min(154,63+39*(#num(v.temp)-1))
    d.text("temperature",50,95,tw+35,112,deg(v.temp),tw>112 and 65 or 88)
    d.text("condition",74+tw,108,142,36,conditions(v.code),23)
    d.text("feels",74+tw,143,125,27,"体感 "..deg(v.feels),17,p.sub)
    d.text("range",74+tw,170,148,26,deg(today.hi).."  /  "..deg(today.lo),17,p.sub)
    d.art("coast",288,82,260,131,v)
    d.box("now-rule",52,218,484,1,p.line)
    for i,item in ipairs({{"wind",wind(v.direction),cnWind(v.wind)},{"droplet","湿度",num(v.humidity,"%")},{"waves","US AQI",num(v.aqi)}}) do
        local x=52+175*(i-1);if i>1 then d.box("vline"..i,x-23,235,1,53,p.line) end
        d.icon("stat-i"..i,x,236,17,item[1],p.sub);d.text("stat-k"..i,x+23,233,108,25,item[2],15,p.sub);d.text("stat-v"..i,x,258,127,34,item[3],23)
    end
    d.box("outlook",574,78,422,226,p.tile,18)
    local layer=s.layer or 1;local k=({3,1,4})[layer];local m=measures[k]
    d.box("layer-rail",589,92,138,44,p.rail,12);d.box("layer-marker",591+46*(layer-1),94,42,40,p.sel,10,"selection")
    for i,n in ipairs({"droplet","thermometer","wind"}) do
        local x=589+(i-1)*46;d.icon("layer-ico"..i,x+13,104,20,n,i==layer and p.blue or p.sub)
        d.action("layer"..i,x,92,46,44,({"降水","气温","风速"})[i])
    end
    local hi,lo=-1e9,1e9;local values={};local wet=nil;local data_count=0
    for i=1,12 do
        local n=v.hours[i][m[1]];values[i]=n
        if n then hi=math.max(hi,n);lo=math.min(lo,n);data_count=data_count+1 end
        if i<3 and v.hours[i].pop then wet=math.max(wet or 0,v.hours[i].pop) end
    end
    local dry=layer==1 and hi==0 and data_count==12
    local units=k==4 and " km/h" or m[3]
    local title=dry and "未来 12 小时预计无降水" or hi<lo and "暂缺数据" or m[2].."   "..num(lo,units).." – "..num(hi,units)
    d.text("outlook-label",731,103,244,30,title,16,p.fg,"right")
    if dry then
        for i,j in ipairs({1,4,7,10,12}) do
            local x=615+85*(i-1);d.sky("look-ico"..i,x-16,157,32,v.hours[j]);d.text("look-time"..i,x-33,200,66,25,v.hours[j].time,15,p.sub,"center")
        end
    else
        for i,j in ipairs({1,5,9,12}) do local x=619+(i-1)*111;d.text("look-time"..i,x-35,146,70,24,v.hours[j].time,15,p.sub,"center") end
        if layer==1 then for i,n in pairs(values) do local h=2+60*n/100;d.box("rain-bar"..i,600+31*(i-1),237-h,19,h,n==0 and p.line or p.blue,3) end
        else d.curve("look-curve",605,180,359,57,values,12,p[m[4]],true,1) end
    end
    d.box("look-rule",592,251,386,1,p.line);d.icon("rain-i",594,268,18,"umbrella",p.blue)
    d.text("rain-note",620,266,346,28,wet==0 and "未来 2 小时预计无降水" or "未来 2 小时降水概率最高 "..num(wet,"%"),16)
    d.box("week",28,318,968,101,p.tile,18);d.box("week-now",35,325,133,87,p.sel,13)
    for i=1,7 do
        local day=v.days[v.index+i];local x=35+136.5*(i-1);local label=i==1 and "今天" or i==2 and "明天" or "周"..week[weekday(day.date)]
        d.text("date"..i,x,337,133,26,label,16,i==1 and p.fg or p.sub,"center")
        d.sky("day-ico"..i,x+9,367,30,day);d.text("hi"..i,x+40,371,41,27,deg(day.hi),17,p.fg,"center");d.text("lo"..i,x+81,371,47,27,deg(day.lo),17,p.sub,"center")
        d.action("day"..i,x,325,133,87,label)
    end
    d.box("hourly",28,433,968,257,p.tile,18);d.text("hours",49,455,94,34,"逐小时",21)
    d.box("measure-rail",140,445,380,44,p.rail,12);d.box("measure-pick",142+((s.metric or 1)-1)*76,447,72,40,p.sel,10,"selection")
    for i,n in ipairs(measures) do d.btn("metric"..i,140+76*(i-1),445,76,44,n[2]) end
    local selected=s.hour or (off==0 and 1 or 0);local unit=measure[1]=="wind" and "km/h" or ""
    local sub=s.hour and (conditions(v.hours[off+selected].code).." · 降水 "..num(v.hours[off+selected].pop,"%")) or (off==0 and "前 12 小时" or "后 12 小时")
    d.text("period",539,456,331,28,unit.."   "..sub,15,p.sub,"right")
    for i,n in ipairs({"chevron-left","chevron-right"}) do local x=876+(i-1)*48;local active=(i==1)==(off==12)
        d.icon("period"..i,x+11,456,22,n,active and p.fg or p.line);if active then d.action("toggle-hours",x,445,44,44,"切换时段") end end
    -- Keep moving backgrounds below every label, including during a long jump.
    if selected>0 then d.box("hour-pick",51+(selected-1)*77,497,75,181,p.soft,11,"selection") end
    values={};for i=1,12 do
        local x=50+(i-1)*77;local h=v.hours[off+i];local z=h[measure[1]];values[i]=z
        d.text("hour"..i,x,506,77,23,i+off==1 and "现在" or h.time,15,p.sub,"center")
        d.sky("icon"..i,x+25,534,27,h);d.text("val"..i,x,569,77,27,num(z,measure[3]),18,p.fg,"center")
        d.action("hour"..i,x,497,77,181,h.time)
    end
    if measure[1]=="pop" then for i,n in pairs(values) do local h=3+.6*n;d.box("bars"..i,69+77*(i-1),664-h,39,h,n>0 and p.blue or p.line,4) end
    else d.curve("graph",88,606,847,58,values,12,p[measure[4]],true,selected) end
end
local function metrics(d,v)
    local p=d.p;local today=v.days[v.index+1];local nextH=v.hours
    local panels={{"thermometer","气温"},{"thermometer-sun","体感温度"},{"cloud","云量"},{"cloud-rain","24 小时降水"},{"wind","风速"},{"droplet","相对湿度"},{"sun","紫外线指数"},{"waves","空气质量"},{"eye","能见度"},{"gauge","海平面气压"},{"sunrise","日出与日落"},{"moon","月相"}}
    for i,info in ipairs(panels) do
        local x,y=28+(i-1)%4*245,78+((i-1)//4)*208
        local id="m"..i.."-";local sub="";local n,u,curve,col,limit
        d.box(id.."bg",x,y,233,196,p.tile,18);d.icon(id.."ico",x+17,y+18,20,info[1],p.sub);d.text(id.."label",x+45,y+16,181,27,info[2],17)
        if i==1 then n,u,curve,col=v.temp,"°C","temp",p.gold;sub="最高 "..deg(today.hi).."    最低 "..deg(today.lo)
        elseif i==2 then n,u,curve,col=v.feels,"°C","feels",p.pink;sub=n and "比气温"..(n>v.temp and "高 " or "低 ")..deg(math.abs(n-v.temp)) or "暂无数据"
        elseif i==3 then n,u,col,limit=v.cloud,"%",p.blue,100;sub=conditions(v.code)
        elseif i==4 then
            local total,max,count=0,nil,0
            for _,h in ipairs(nextH) do if h.mm then total=total+h.mm;count=count+1 end;if h.pop then max=math.max(max or 0,h.pop) end end
            n=count==24 and total or nil;u="mm";sub="最高降水概率 "..num(max,"%")
            d.icon(id.."rain",x+151,y+68,54,"cloud-rain",p.blue)
        elseif i==5 then
            n,u=v.wind,"km/h";sub=wind(v.direction).."    阵风 "..num(v.gust," km/h")
            d.box(id.."compass",x+139,y+64,72,72,p.line,36);d.box(id.."inner",x+142,y+67,66,66,p.tile,33)
            d.text(id.."north",x+155,y+45,40,19,"北",13,p.sub,"center")
            if v.direction then local a=math.rad(v.direction);d.add(id.."arrow","line",x+175,y+100,29*math.sin(a),-29*math.cos(a),p.mint,{strokeWidth=5});d.box(id.."pivot",x+171,y+96,8,8,p.mint,4) end
        elseif i==6 then n,u,col,limit=v.humidity,"%",p.blue,100;sub="露点 "..deg(v.dew)
        elseif i==7 then n,u,limit=v.uv,"",11;col=(n or 0)<3 and p.mint or n<6 and p.gold or p.pink;sub=not n and "暂无数据" or n<3 and "低" or n<6 and "中等" or n<8 and "高" or n<11 and "很高" or "极高"
        elseif i==8 then n,u,limit=v.aqi,"",300;col=(n or 0)<=50 and p.mint or n<=100 and p.gold or p.pink;sub="US AQI · "..(not n and "暂缺" or n<=50 and "优" or n<=100 and "良" or n<=150 and "敏感人群不健康" or n<=200 and "不健康" or n<=300 and "非常不健康" or "危险")
        elseif i==9 then n,u,col,limit=v.visibility,"km",p.mint,50;sub="0 – 50 km"
        elseif i==10 then n,u,curve,col=v.pressure,"hPa","pressure",p.blue;sub="未来 12 小时"
        elseif i==11 then
            local function mins(t) return tonumber(t:sub(1,2))*60+tonumber(t:sub(4,5)) end
            local len=v.rise and v.set and mins(v.set)-mins(v.rise)
            if len and len>0 then
                local pts={};for j=0,24 do pts[j+1]=1-((j-12)/12)^2 end
                d.box(id.."base",x+16,y+114,201,1,p.line)
                d.add(id.."arc","sparkline",x+26,y+62,181,52,p.gold,{values=pts,rangeMin=0,rangeMax=1,strokeWidth=4})
                local t=math.max(0,math.min(1,(mins(v.time:sub(12))-mins(v.rise))/len))
                d.box(id.."sun",x+19+t*181,y+55+52*(2*t-1)^2,14,14,p.gold,7)
                d.text(id.."rise",x+18,y+122,75,25,v.rise,18);d.text(id.."set",x+139,y+122,76,25,v.set,18,p.fg,"right")
                sub="白昼 "..(len//60).." 小时 "..(len%60).." 分"
            else sub="暂无日照时间" end
        elseif i==12 then
            local age=(((v.savedAt or 0)-947182440)/86400/29.53058885)%1
            local cycle=math.floor(age*8+.5)%8+1;local fraction=.5-.5*math.cos(age*math.pi*2)
            local name=({"新月","蛾眉月","上弦月","盈凸月","满月","亏凸月","下弦月","残月"})[cycle]
            d.text(id.."phase",x+18,y+83,105,37,name,22);d.box(id.."disk",x+136,y+60,76,76,p.line,38)
            for j=0,47 do local half=38*math.sqrt(1-((j-23.5)/24)^2);local z=2*half*fraction
                if z>.4 then d.box(id.."lit"..j,x+174+(age<.5 and half-z or -half),y+60+j*76/48,z,76/48+.4,p.moon,1) end end
            sub="约 "..num(100*fraction,"%").." 受光"
        end
        if i<=10 then
            local flat=curve or i==6 or i==9;local main=(i==7 or i==9 or i==4 and n and n>0) and dec(n) or num(n)
            local size=#main>4 and 27 or 33
            d.text(id.."value",x+17,y+(flat and 51 or 77),136,51,main,size)
            local dx=math.min(107,math.ceil(#main*size*.56)+11)
            if n then d.text(id.."unit",x+17+dx,y+(flat and 66 or 92),70,25,u,16,p.sub) end
            if curve then local a={};for j=1,12 do a[j]=nextH[j][curve] end;d.curve(id.."plot",x+21,y+106,190,35,a,12,col)
            elseif limit and flat then
                for j=1,12 do d.box(id.."bar"..j,x+18+(j-1)*16.7,y+109,12,31,n and (j-.5)*limit/12<=n and col or p.line,4) end
            elseif limit then
                for j=0,16 do local a=math.rad(-135+j*270/16);d.box(id.."ring"..j,x+168+37*math.sin(a),y+94-37*math.cos(a),6,6,n and j/16<=n/limit and col or p.line,3) end
            end
        end
        d.text(id.."sub",x+18,y+156,205,28,sub,15,p.sub)
    end
end
local function calendar(d,v,s)
    local p=d.p;local today=v.time:sub(1,10);local mm=s.month or dateKey(today)
    if mm<dateKey(v.days[1].date) or mm>dateKey(v.days[#v.days].date) then mm=dateKey(today) end
    local first=monthKey(mm).."-01";local mon=mm%12+1;local y=mm//12;local leap=y%4==0 and (y%100~=0 or y%400==0)
    local count=({31,leap and 29 or 28,31,30,31,30,31,31,30,31,30,31})[mon]
    local offset=weekday(first)-1;local H=394/math.max(5,math.ceil((offset+count)/7));local W=936/7
    d.box("month",28,78,968,504,p.tile,18);d.text("month-label",83,98,172,36,y.." 年 "..mon.." 月",22,p.fg,"center")
    for i,b in ipairs({{"prev",46,"chevron-left",mm>dateKey(v.days[1].date)},{"next",254,"chevron-right",mm<dateKey(v.days[#v.days].date)}}) do
        d.icon(b[1].."-i",b[2]+11,103,22,b[3],b[4] and p.fg or p.line);if b[4] then d.action(b[1],b[2],92,44,44,"切换月份") end
    end
    d.text("old",630,103,85,27,"历史",16,p.sub,"center");d.text("new",705,103,85,27,"预报",16,p.blue,"center");d.text("missing",788,103,80,27,"— 暂缺",16,p.dim,"center")
    d.btn("today",889,91,86,44,"今天",false)
    for i=1,7 do d.text("wd"..i,44+(i-1)*W,148,W,26,"周"..week[i],16,p.sub,"center") end
    local days={};local n,rain,high,low=0,0,0,0;local pick
    for _,entry in ipairs(v.days) do if dateKey(entry.date)==mm then
        days[tonumber(entry.date:sub(9))]=entry
        if not pick or entry.date==(s.date or today) then pick=entry end
        if entry.date<today and entry.hi and entry.lo then n=n+1;high=high+entry.hi;low=low+entry.lo;if (entry.rain or 0)>0 then rain=rain+1 end end
    end end
    for row=0,(count+offset-1)//7 do d.box("sep"..row,46,178+row*H,932,1,p.line) end
    if pick then
        local k=tonumber(pick.date:sub(9))+offset-1
        local x,top=44+k%7*W,178+(k//7)*H
        d.box("selected",x+2,top+2,W-4,H-4,p.gold,12,"selection")
        d.box("select-in",x+3.5,top+3.5,W-7,H-7,p.soft,11,"selection")
    end
    for i=1,count do local k=i+offset-1;local x=44+k%7*W;local row=math.floor(k/7);local top=178+row*H
        local a=days[i]
        local col=not a and p.dim or a.date==today and p.amber or a.date>today and p.blue or p.sub
        d.text("date"..i,x+6,top+11,30,26,i,16,col,"center")
        if a then
            d.sky("sky"..i,x+43,top+H/2-15,30,a)
            d.text("hi"..i,x+72,top+H/2-23,48,26,deg(a.hi),17,p.fg,"right");d.text("lo"..i,x+72,top+H/2+1,48,26,deg(a.lo),16,p.sub,"right")
            d.action("pick"..i,x,top,W,H,a.date)
        else d.text("dash"..i,x+70,top+H/2-12,43,25,"—",16,p.dim,"right") end
    end
    d.box("summary",28,596,968,94,p.tile,18)
    if pick then
        d.sky("picked-sky",46,619,45,pick)
        d.text("chosen",110,614,352,31,mon.." 月 "..tonumber(pick.date:sub(9)).." 日 · "..conditions(pick.code),19)
        d.text("picked-info",110,649,423,27,(pick.date==today and "今天" or pick.date<today and "历史" or "预报").."   "..deg(pick.hi).." / "..deg(pick.lo).."    降水 "..dec(pick.rain," mm"),16,p.sub)
    end
    if n>0 then
        d.box("split",500,616,1,55,p.line)
        for i,b in ipairs({{"记录天数",n.." 天"},{"降水日",rain.." 天"},{"平均高温",dec(high/n,"°")},{"平均低温",dec(low/n,"°")}}) do
            local x=520+114*(i-1);d.text("sum-k"..i,x,614,112,27,b[1],15,p.sub,"center");d.text("sum-v"..i,x,643,112,34,b[2],21,p.fg,"center")
        end
    else d.text("no-stats",552,632,392,32,"本月暂无历史记录",16,p.dim,"right") end
end
local cities={
    {"青岛","山东 · 城阳区",36.307,120.396,"城阳区"},{"青岛","山东 · 市南区",36.069,120.382,"市南区"},{"北京","北京 · 朝阳区",39.92,116.44,"朝阳区"},
    {"上海","上海 · 浦东新区",31.22,121.54,"浦东新区"},{"深圳","广东 · 南山区",22.53,113.93,"南山区"},{"杭州","浙江 · 西湖区",30.26,120.13,"西湖区"},
    {"广州","广东 · 天河区",23.13,113.36,"天河区"},{"成都","四川 · 武侯区",30.64,104.045,"武侯区"},{"武汉","湖北 · 武昌区",30.55,114.315,"武昌区"},
    {"济南","山东 · 历下区",36.66,117.07,"历下区"},{"东京","日本",35.69,139.69},{"纽约","美国",40.71,-74}}
local function site(c)
    return {type="set",source="manual",city=c[1]..(c[5] and " · "..c[5] or ""),region=c[2],lat=c[3],lon=c[4]}
end
local function placeName(s) return s and trim(s.city,15) or "暂未选择" end

local function keyboard(d,s)
    local p=d.p;local q=s.query or ""
    d.text("tip",68,122,800,44,"输入城市拼音或英文名",25)
    d.box("field",68,193,888,82,p.rail,14)
    d.text("q",91,216,695,48,#q>0 and q or "例如 qingdao",#q>23 and 22 or 26,#q>0 and p.fg or p.dim)
    d.btn("clear",833,208,100,52,"清空",false)
    for i,row in ipairs({"qwertyuiop","asdfghjkl","zxcvbnm"}) do
        for j=1,#row do local key=row:sub(j,j);d.btn("key-"..key,512-48*#row+4+(j-1)*96,306+(i-1)*88,88,78,key:upper(),false) end
    end
    d.btn("key--",36,578,135,78,"-",false);d.btn("space",180,578,420,78,"空格",false)
    d.btn("erase",610,578,170,78,"退格",false);d.btn("search",790,578,198,78,"搜索",#q>=2)
end
local function choice(s,wx,i)
    if s.results then
        local a=(wx.places or {})[i];if a and a.source=="manual" then return a end
    elseif cities[i] then return site(cities[i]) end
end
local function location(d,ctx,wx,s)
    local p=d.p;local sec=s.section;local v=wx.data
    d.box("left",28,78,300,660,p.tile,18);d.box("right",344,78,652,660,p.tile,18)
    d.text("current",53,107,249,35,"当前城市",17,p.sub)
    d.text("place",53,153,260,48,v and trim(v.site.city,10) or "尚未设置",24)
    d.box("div",52,225,252,1,p.line)
    for i,row in ipairs({{"location","手动选城"},{"computer","电脑同步"},{"network","Wi-Fi 定位"}}) do
        d.btn(row[1],49,253+77*(i-1),258,62,row[2],sec==row[1] or (row[1]=="location" and sec~="network" and sec~="computer"))
    end
    local prompt=({"正在查找城市…","正在估算位置…","正在更新天气…"})[wx.pending] or wx.notice
    d.text("notice",52,584,250,80,prompt or "",16,wx.notice and p.amber or p.sub)
    d.text("saved",52,678,249,32,"每 30 分钟更新",16,p.dim)
    local pick=s.pick
    if sec=="computer" then
        d.icon("computer-i",610,200,112,"monitor",p.sub)
        local synced=v and v.site.source=="computer"
        d.text("sync",361,356,620,52,synced and "已从电脑同步" or "等待电脑发送城市",27,synced and p.mint or p.fg,"center")
        d.text("help",361,420,620,44,"收到后，本屏会自动保存并独立更新天气。",17,p.sub,"center")
        return
    elseif sec=="network" then
        d.icon("wifi-i",616,180,108,"wifi",p.sub)
        d.text("guess",365,319,610,56,"根据网络估算城市",27,p.fg,"center")
        d.text("explain",366,387,608,50,"通过公网 IP 估算，可能与实际所在城市不同。",17,p.sub,"center")
        d.btn("locate",526,471,288,62,"获取位置",true)
        pick=(wx.places or {})[1];if pick and pick.source~="network" then pick=nil end
    else
        d.btn("keys",371,106,598,62,"搜索城市拼音或英文名",false)
        d.text("popular",372,196,440,35,s.results and ("搜索结果  ·  "..trim(s.query or "",17)) or "常用城市",19)
        if s.results then d.btn("popular-list",852,185,116,47,"常用城市",false) end
        for i=1,12 do local a=choice(s,wx,i)
            if a then
                local x=371+((i-1)%3)*202;local y=252+((i-1)//3)*93;local id="place"..i
                local active=pick and a.lat==pick.lat and a.lon==pick.lon
                d.box(id.."-bg",x,y,193,82,active and p.sel or p.soft,12)
                d.text(id.."-name",x+13,y+11,170,32,trim(s.results and a.city or cities[i][1],8),19,active and p.mint or p.fg)
                d.text(id.."-region",x+13,y+47,170,27,trim(a.region or "",10),14,p.sub)
                d.action(id,x,y,193,82,a.city)
            end
        end
    end
    d.box("footer",372,639,596,1,p.line)
    d.text("selection",372,670,390,40,placeName(pick),21,pick and p.fg or p.dim)
    if pick and wx.pending==0 then d.btn("apply",798,657,170,60,"使用此城市",true) end
end

local function render(ctx)
    local wx=ctx.weather or {};ctx.state=ctx.state or {};local s=ctx.state
    if ctx.surface=="preview" or (not ctx.surface and not ctx.focused) then return preview(ctx,wx) end
    local d=canvas(ctx,1024,768,false);local sec=s.section or "forecast";local v=wx.data
    local loc=not v or sec=="location" or sec=="network" or sec=="keys" or sec=="computer"
    header(d,ctx,wx,loc)
    if sec=="keys" then keyboard(d,s)
    elseif loc then location(d,ctx,wx,s)
    else
        if sec=="metrics" then metrics(d,v) elseif sec=="calendar" then calendar(d,v,s) else forecast(d,v,s) end
        detail_tabs(d,ctx.theme,tabs,sec,"tab-","weather-tabs-marker")
    end
    return d.finish()
end
local function on_event(ctx,event)
    if event.type~="action" then return nil end
    local id=event.id or "";local s=ctx.state or {};local wx=ctx.weather or {};local v=wx.data
    local function index(prefix,max)
        if id:sub(1,#prefix)~=prefix then return nil end
        local j=tonumber(id:sub(#prefix+1));if j and j%1==0 and j>0 and j<=max then return j end
    end
    if id=="tab-forecast" or id=="tab-metrics" or id=="tab-calendar" then s.section=id:sub(5)
    elseif id=="refresh" then s._request={type="refresh"}
    elseif id=="back" then
        if s.section=="keys" then s.section="location" else s.section=s.from or "forecast";s.pick=nil;s.from=nil;s.results=nil end
    elseif id=="location" or id=="computer" or id=="network" then
        if s.section=="forecast" or s.section=="metrics" or s.section=="calendar" then s.from=s.section end
        s.section=id;s.pick=nil;s.results=nil
    elseif id=="locate" then s._request={type="locate"}
    elseif id=="keys" then s.section=id;s.query=s.query or ""
    elseif id=="clear" then s.query=""
    elseif id=="erase" then s.query=(s.query or ""):sub(1,-2)
    elseif id=="space" or id:sub(1,4)=="key-" then
        local q=s.query or "";if #q<28 then s.query=q..(id=="space" and " " or id:sub(5,5)) end
    elseif id=="search" and #(s.query or "")>=2 then
        s._request={type="search",query=s.query};s.section="location";s.results=true;s.pick=nil
    elseif id=="popular-list" then s.results=nil;s.pick=nil
    elseif index("place",12) then s.pick=choice(s,wx,index("place",12))
    elseif id=="apply" then
        local a=s.section=="network" and (wx.places or {})[1] or s.pick
        if not a then return nil end
        s={section="forecast",_request={type="set",city=a.city,region=a.region,source=a.source,lat=a.lat,lon=a.lon}}
    elseif index("layer",3) then s.layer=index("layer",3)
    elseif index("metric",5) then s.metric=index("metric",5)
    elseif index("hour",12) then s.hour=index("hour",12)
    elseif id=="toggle-hours" then s.later=not s.later;s.hour=nil
    elseif v and index("day",7) then
        s.section="calendar";s.date=v.days[v.index+index("day",7)].date;s.month=dateKey(s.date)
    elseif v and index("pick",31) then s.date=monthKey(s.month or dateKey(v.time))..string.format("-%02d",index("pick",31))
    elseif v and (id=="prev" or id=="next") then
        s.month=(s.month or dateKey(v.time))+(id=="prev" and -1 or 1);s.date=nil
    elseif id=="today" then s.month=nil;s.date=nil
    else return nil end
    return s
end
local function portrait(ctx,n,x,y)
    local sec=ctx.state.section
    if y<64 then return end
    if not (ctx.weather and ctx.weather.data) or sec=="location" or sec=="network" or sec=="computer" or sec=="keys" then return 0,260,1 end
    if y>=700 then return end
    if sec=="metrics" then return 0,106+math.floor((y-78)/208)*143,1 end
    if sec=="calendar" then return 0,y>=590 and 370 or 156,1 end
    return 0,y<312 and 108 or (y<423 and 264 or 415),1
end
return {render=portrait_page(render,portrait),on_event=on_event}
