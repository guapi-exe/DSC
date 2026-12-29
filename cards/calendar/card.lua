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

-- Work with civil days in the device's configured zone, never UTC seconds.
local weekdays={"一","二","三","四","五","六","日"}
local starts={0,31,59,90,120,151,181,212,243,273,304,334,365}
local function leap(y) return y%4==0 and (y%100~=0 or y%400==0) end
local function length(y,m) return starts[m+1]-starts[m]+((m==2 and leap(y)) and 1 or 0) end
local function before(y)
    local n=y-1
    return n*365+n//4-n//100+n//400
end
local function date(y,m,d)
    if not y or y<1901 or y>2100 or not m or m<1 or m>12 or not d or d<1 or d>length(y,m) then return end
    local index=starts[m]+d+((m>2 and leap(y)) and 1 or 0)
    local days=before(y)+index
    return {y=y,m=m,d=d,index=index,days=days,wd=(days-1)%7+1,key=string.format("%04d-%02d-%02d",y,m,d)}
end
local function parse(s)
    if type(s)=="string" and #s>=10 and s:sub(5,5)=="-" and s:sub(8,8)=="-" then
        local y,m,d=math.tointeger(s:sub(1,4)),math.tointeger(s:sub(6,7)),math.tointeger(s:sub(9,10))
        if m and m>=1 and m<=12 then return date(y,m,d) end
    end
end
local function move(a,delta,preferred)
    local k=a.m-1+delta
    local y,m=a.y+k//12,k%12+1
    return date(y,m,math.min(preferred or a.d,length(y,m)))
end
local function slot(a,offset)
    local d=a.d+offset
    if d<1 then
        local prev=move(a,-1)
        if prev then return date(prev.y,prev.m,length(prev.y,prev.m)+d) end
    elseif d>length(a.y,a.m) then return move(a,1,d-length(a.y,a.m))
    else return date(a.y,a.m,d) end
end
local function week(a)
    local thursday=a.days+4-a.wd
    local year=thursday<=before(a.y) and a.y-1 or thursday>before(a.y+1) and a.y+1 or a.y
    return (thursday-before(year)-1)//7+1
end
local function month(a) return a.y.." 年 "..a.m.." 月" end
local function full(a) return a.y.."年"..a.m.."月"..a.d.."日" end
local function distance(n)
    if n==0 then return "今天" end
    return n>0 and ("还有 "..n.." 天") or ("已过 "..(-n).." 天")
end
local function eventName(settings)
    local s=settings.eventName
    if type(s)~="string" or s=="" then return "重要日期" end
    local endIndex=utf8.offset(s,8)
    return endIndex and s:sub(1,endIndex-1).."…" or s
end

-- Generated from System.Globalization.ChineseLunisolarCalendar. For each lunar
-- year 1901..2100: new-year day of year * 2^17 + leap index * 2^13 + month
-- flags (bit i-1 is 1 for a 30-day month). No timezone or network dependency.
local years = {
    6555474,5115557,3855946,6161995,4590235,3323222,5768554,4328281,2914130,5375826,
    3996453,6425381,4852299,3462315,5898925,4457835,3042153,5508521,4267410,6688402,
    5115173,3725901,6163030,4719286,3192245,5768916,4329129,3047058,5377682,3992870,
    6292779,4852311,3461814,5901146,4589268,3182281,5506889,4134547,6556307,5113131,
    3598939,6032045,4719978,3324757,5770148,4328265,2914963,5376661,3872045,6292790,
    4852397,3593642,5899698,4459941,3185994,5639498,4139669,6425239,5113174,3730101,
    6032085,4720338,3321509,5770917,4326986,2788503,5245595,4003162,6292842,4852585,
    3594066,6032210,4459301,3061323,5507659,4142251,6423213,4982125,3730281,6163881,
    4722066,3325221,5770533,4422221,6687318,5243574,3859893,6293205,4853417,3595922,
    6033042,4590886,3050070,5376599,4142294,6554458,4982485,3725001,6162249,4720275,
    3192107,5637419,4196955,2913626,5244266,3873621,6425508,4983625,3463827,5900949,
    4457773,3058349,5376693,4150698,6555090,5115301,3734858,6163786,4721813,3323182,
    5637462,4197045,2913714,5375698,3862181,6293285,4851275,3460247,5770411,4457818,
    3050198,5507945,4167506,6556498,5114661,3734091,6031947,4588715,3196251,5637549,
    4197226,2915154,5377426,4005157,6294821,4852309,3462317,5899446,4326837,3050922,
    5508809,4275858,6557330,5115174,3730006,6031959,4588758,3188437,5637973,4327241,
    2789011,5244563,3872043,6292779,4721243,3462490,5899626,4459365,3061578,5507914,
    4143765,6556309,4982061,3599021,6032053,4720042,3189669,5639589,4328778,2923669,
    5246102,3873102,6292822,4852405,3462578,5899986,4460197,3190346,5375563,4009111,
    6423723,4982107,3599062,6032234,4720466,3323685,5638949,4197003,2782363,5244075,
}
local months={"正","二","三","四","五","六","七","八","九","十","冬","腊"}
local numbers={"一","二","三","四","五","六","七","八","九","十"}
local festivals={[101]="春节",[115]="元宵",[505]="端午",[707]="七夕",[815]="中秋",[909]="重阳",[1208]="腊八"}
local function lunar(a)
    local y=a.y
    local data=years[y-1900]
    if a.index<data//131072 then y=y-1;data=years[y-1900] end
    if not data then return end
    local day=a.days-before(y)-data//131072+1
    local extra=(data//8192)%16
    for i=1,13 do
        local count=29+((data>>(i-1))&1)
        if day<=count then
            local m=(extra>0 and i>=extra) and i-1 or i
            local name=(i==extra and "闰" or "")..months[m].."月"
            local label=day==10 and "初十" or day==20 and "二十" or day==30 and "三十" or
                ((day<10 and "初" or day<20 and "十" or "廿")..numbers[day%10])
            local festival=i~=extra and festivals[m*100+day]
            if i==(extra>0 and 13 or 12) and day==count then festival="除夕" end
            return name..label,festival or (day==1 and name or label),festival
        end
        day=day-count
    end
end


local function model(ctx)
    local today=parse(ctx.now)
    if not today then return end
    local state=ctx.state or {}
    local browsing=state.anchor==today.key
    local selected=browsing and parse(state.selected) or today
    local preferred=browsing and math.tointeger(state.preferred) or nil
    if not preferred or preferred<1 or preferred>31 then preferred=selected.d end
    return today,selected,parse(state.pinned),browsing and state.months==true,preferred
end
local function on_event(ctx,event)
    if event.type~="action" then return end
    local today,a,pin,picking,want=model(ctx)
    if not today then return end
    local id=event.id or ""
    if id=="today" then a=today;picking=false;want=today.d
    elseif id=="back" then picking=false
    elseif id=="month-menu" then picking=not picking
    elseif id=="previous" or id=="next" then
        a=move(a,(id=="previous" and -1 or 1)*(picking and 12 or 1),want) or a
    elseif id:sub(1,6)=="month-" and picking then
        local m=math.tointeger(id:sub(7))
        if not m or m<1 or m>12 then return end
        a=move(a,m-a.m,want);picking=false
    elseif id:sub(1,4)=="day-" and not picking then
        a=parse(id:sub(5));if not a then return end
        want=a.d
    elseif id=="pin" then
        if pin and pin.key==a.key then pin=nil else pin=a end
    elseif id=="jump" and pin then a=pin;want=a.d;picking=false
    else return end
    -- The desktop card always follows today. Browsing expires at local midnight.
    local result={pinned=pin and pin.key or nil}
    if picking or a.key~=today.key or want~=a.d then
        result.anchor=today.key;result.selected=a.key;result.months=picking;result.preferred=want
    end
    return result
end

local dark={bg="#19191B",panel="#232325",line="#38383D",soft="#323235",fg="#F4F4F5",muted="#AFB0B7",dim="#787980",mint="#93D9BE",tint="#304D44",warm="#ECC18B"}
local light={bg="#F5F5F6",panel="#FFFFFF",line="#E6E6E9",soft="#EEEEF1",fg="#202125",muted="#65666F",dim="#989AA2",mint="#176D57",tint="#DBF1E9",warm="#98551B"}
local function canvas(ctx,small,portrait)
    local sx,sy=ctx.width/(small and 471 or portrait and 768 or 1024),ctx.height/(small and 245 or portrait and 1024 or 768)
    local scale=math.min(sx,sy)
    if small then sx,sy=scale,scale end
    local p=ctx.theme=="light" and light or dark
    local scene={width=ctx.width,height=ctx.height,background=small and p.panel or p.bg,nodes={},actions={}}
    local mode=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed"
    local d={p=p,scene=scene,w=ctx.width/sx,h=ctx.height/sy,low=mode=='compact',high=mode=='detailed'}
    local function add(n)
        n.x,n.y,n.width,n.height=n.x*sx,n.y*sy,n.width*sx,n.height*sy
        if n.fontSize then n.fontSize=n.fontSize*scale end
        if n.radius then n.radius=n.radius*scale end
        scene.nodes[#scene.nodes+1]=n
    end
    function d.text(id,x,y,w,h,label,size,color,align)
        add({type="text",id=id,x=x,y=y,width=w,height=h,text=tostring(label),fontSize=size,color=color or p.fg,align=align or "left"})
    end
    function d.box(id,x,y,w,h,color,r,motion)
        add({type="rect",id=id,x=x,y=y,width=w,height=h,color=color,radius=r or 0,motion=motion})
    end
    function d.line(id,x,y,w,fraction)
        add({type="progress",id=id,x=x,y=y,width=w,height=5,radius=2.5,value=fraction,background=p.line,color=p.mint})
    end
    function d.icon(id,x,y,size,icon,color)
        add({type="icon",id=id,x=x,y=y,width=size,height=size,icon=icon,color=color or p.fg})
    end
    function d.action(id,x,y,w,h,label,_,navigation)
        local action={id=id,x=x*sx,y=y*sy,width=w*sx,height=h*sy,label=label,navigation=navigation}
        scene.actions[#scene.actions+1]=action
        return action
    end
    function d.finish()
        local a=ctx.focused and scene.actions[(ctx.actionFocus or -1)+1]
        if a then
            local inset=scale*3
            scene.nodes[#scene.nodes+1]={id="encoder-focus",type="rect",x=a.x+inset,y=a.y+inset,width=a.width-2*inset,height=a.height-2*inset,
                color=(nav_themes[ctx.theme] or nav_themes.dark).focus,radius=11*scale,opacity=.13,motion="action-focus",focusInset=inset}
        end
        return scene
    end
    return d
end


local function preview(d,settings,a,pin)
    local p,w,h=d.p,d.w,d.h
    local stack=h>=410
    local annual=d.high and settings.dscField1~=false
    local endY=h-((pin or annual) and 48 or 12)
    local head=stack and not d.low and endY*.42 or endY
    local split=math.min(340,w*.36)
    local center=d.low or stack
    local x=center and 20 or split
    local col=(w-x-20)/7
    local align=center and "center" or "left"
    local width=center and w-40 or split-22
    local size=math.min(d.low and 124 or 103,(head-(d.low and 61 or 86))*.78)
    local top=(head-size*1.24-(d.low and 56 or 82))/2+5
    d.text("month",20,top,width,28,month(a),19,p.muted,align)
    d.text("date",20,top+28,width,size*1.24,a.d,size,p.fg,align)
    local y=top+28+size*1.24
    d.text("weekday",20,y,width,29,"星期"..weekdays[a.wd],21,p.fg,align)
    if not d.low and settings.showLunar~=false then
        local lunarDate,_,festival=lunar(a)
        if lunarDate then d.text("lunar",20,y+31,width,24,festival or ("农历"..lunarDate),16,festival and p.warm or p.muted,align) end
    end
    if pin or annual then d.box("divider",20,endY,w-40,1,p.line) end
    if pin then
        d.box("pin-marker",20,endY+20,8,8,p.warm,4)
        local label=settings.dscField2==false and full(pin) or eventName(settings)..(d.high and "   "..full(pin) or "")
        d.text("pin-name",36,endY+9,w-200,28,label,15,p.muted)
        d.text("remaining",w-160,endY+8,140,30,distance(pin.days-a.days),17,p.warm,"right")
    elseif annual then
        local days=leap(a.y) and 366 or 365
        d.text("week",20,endY+9,98,28,"第 "..week(a).." 周",16,p.muted)
        d.line("progress",122,endY+21,w-270,a.index/days)
        d.text("elapsed",w-140,endY+9,120,28,a.index.." / "..days.." 天",16,p.muted,"right")
    end
    if d.low then return d.scene end
    local first=settings.sundayFirst and 7 or 1
    local offset=(a.wd-a.d+1-first)%7
    local count=length(a.y,a.m)
    local rows=d.high and (offset+count+6)//7 or 1
    local start=stack and head or 10
    local row=math.min(d.high and 62 or 70,(endY-start-32)/rows)
    local base=start+(endY-start-row*rows-24)/2
    for i=0,6 do
        local wd=(first+i-1)%7+1
        d.text("weekday-"..i,x+i*col,base,col,24,weekdays[wd],16,wd>=6 and p.mint or p.muted,"center")
    end
    local radius=math.min(21,col*.44,row*.49)
    for i=1,d.high and count or 7 do
        local day=d.high and date(a.y,a.m,i) or slot(a,i-1-(a.wd-first)%7)
        if day then
            local k=(d.high and offset or 0)+i-1
            local cx,cy=x+(k%7+.5)*col,base+24+(k//7+.5)*row
            local today=day.key==a.key
            if today then d.box("today-fill",cx-radius,cy-radius,radius*2,radius*2,p.mint,radius)
            elseif pin and pin.key==day.key then d.box("pin-dot",cx+11,cy-10,5,5,p.warm,3) end
            d.text("day-"..day.d,cx-col/2,cy-12,col,24,day.d,math.min(21,radius*1.31),today and p.panel or day.m~=a.m and p.dim or p.fg,"center")
        end
    end
    return d.scene
end


local function summary(d,settings,today,a,pin,portrait)
    local p=d.p
    local hasPin=pin and pin.key==a.key
    local name=month(a)
    local lunarDate,_,festival=lunar(a)
    local subtitle=distance(a.days-today.days)
    if settings.showLunar~=false and lunarDate then
        subtitle="农历"..lunarDate..(festival and "  ·  "..festival or "")
    end
    local yearDays=leap(a.y) and 366 or 365
    local left=portrait and 351 or 52
    local width=portrait and 364 or 246
    local top=portrait and 96 or 405
    d.box("info",24,80,portrait and 720 or 302,portrait and 278 or 664,p.panel,20)
    d.text("summary-month",52,portrait and 104 or 112,246,39,name,23,p.muted)
    d.text("summary-day",45,portrait and 140 or 155,255,portrait and 117 or 155,a.d,portrait and 87 or 118)
    d.text("summary-weekday",52,portrait and 256 or 314,103,40,"星期"..weekdays[a.wd],25)
    if settings.showLunar~=false and lunarDate and not hasPin then
        d.text("summary-distance",167,portrait and 260 or 317,131,32,distance(a.days-today.days),17,p.mint,"right")
    end
    d.text("summary-lunar",52,portrait and 300 or 359,245,34,subtitle,19,p.muted)
    if portrait then d.box("divider",324,106,1,226,p.line)
    else d.box("divider",left,top,width,1,p.line) end
    if d.high or (not d.low and not pin) then
        d.text("year-week",left,top+20,100,31,"第 "..week(a).." 周",18)
        d.text("year-days",left+101,top+20,width-101,31,a.index.." / "..yearDays.." 天",18,p.muted,"right")
        d.line("year-progress",left,top+65,width,a.index/yearDays)
    end
    local y=portrait and 194 or 519
    if pin then
        if not d.high then y=portrait and 140 or 478 end
        d.box("mark",left,y+1,8,8,p.warm,4)
        d.text("pin-name",left+17,y-7,width-52,28,eventName(settings),18,p.muted)
        d.text("pin-date",left,y+27,width-28,33,full(pin),21)
        d.icon("jump-icon",left+width-21,y+29,20,"chevron-right",p.muted)
        d.text("pin-distance",left,y+64,width,31,distance(pin.days-today.days),18,p.warm)
        d.action("jump",left-6,y-10,width+12,106,"查看"..full(pin))
    elseif d.high then
        d.text("pin-name",left,y-7,width,30,"本月进度",18,p.muted)
        d.text("pin-date",left,y+25,width,42,a.d.." / "..length(a.y,a.m).." 天",24)
        d.line("month-progress",left,y+78,width,a.d/length(a.y,a.m))
    end
    local bottom=portrait and 292 or 654
    if not pin and not d.high then bottom=portrait and (d.low and 194 or 236) or (d.low and 495 or 566) end
    local label=hasPin and "取消标记" or pin and "更换重要日期" or "设为重要日期"
    local height=portrait and 48 or 60
    d.box("pin-fill",left,bottom,width,height,p.soft,13)
    d.text("pin-label",left,bottom+(height-30)/2,width,30,label,19,p.fg,"center")
    d.action("pin",left,bottom,width,height,label)
end

local function grid(d,settings,today,a,pin,picking,portrait)
    local p=d.p
    local x,y,w,h=346,80,654,664
    if portrait then x,y,w,h=24,378,720,622 end
    d.box("calendar",x,y,w,h,p.panel,20)
    local heading=picking and (a.y.." 年") or month(a)
    local labelWidth=picking and 112 or 202
    d.text("heading",x+26,y+24,labelWidth,40,heading,25)
    d.icon("heading-arrow",x+labelWidth+30,y+33,20,"chevron-down",p.muted)
    d.action("month-menu",x+14,y+12,labelWidth+54,58,picking and "返回月历" or "选择年份和月份")
    for i,dir in ipairs({-1,1}) do
        local id=dir<0 and "previous" or "next"
        local bx=x+w-234+(i-1)*158
        local enabled=move(a,dir*(picking and 12 or 1))
        d.box(id.."-bg",bx,y+16,52,50,p.soft,13)
        d.icon(id.."-icon",bx+14,y+29,24,dir<0 and "chevron-left" or "chevron-right",enabled and p.fg or p.dim)
        if enabled then d.action(id,bx,y+16,52,50,(dir<0 and "上一" or "下一")..(picking and "年" or "月")) end
    end
    d.box("today-bg",x+w-174,y+16,90,50,p.soft,13)
    d.text("today-text",x+w-174,y+26,90,30,"今天",19,p.fg,"center")
    d.action("today",x+w-174,y+16,90,50,"回到今天")
    local left=x+18
    if picking then
        local cw,ch=(w-36)/3,(h-102)/4
        for i=1,12 do
            local cx,cy=left+(i-1)%3*cw,y+84+((i-1)//3)*ch
            local id="month-"..i
            local current=a.y==today.y and i==today.m
            d.box(id.."-bg",cx+5,cy+5,cw-10,ch-10,a.m==i and p.tint or p.soft,15)
            local hint=current or d.high
            d.text(id.."-text",cx,cy+ch/2-(hint and 31 or 20),cw,41,i.." 月",26,(a.m==i or current) and p.mint or p.fg,"center")
            if hint then d.text(id.."-hint",cx,cy+ch/2+10,cw,27,current and "本月" or length(a.y,i).." 天",17,p.muted,"center") end
            d.action(id,cx,cy,cw,ch,a.y.."年"..i.."月")
        end
        return
    end
    local first=settings.sundayFirst and 7 or 1
    local start=date(a.y,a.m,1)
    local offset=(start.wd-first)%7
    local rows=math.max(5,(length(a.y,a.m)+offset+6)//7)
    local cw,ch=(w-36)/7,(h-144)/rows
    for i=0,6 do
        local wd=(first+i-1)%7+1
        d.text("weekday-"..i,left+cw*i,y+83,cw,32,"周"..weekdays[wd],17,wd>=6 and p.mint or p.muted,"center")
    end
    d.box("grid-rule",x+25,y+116,w-50,1,p.line)
    for k=0,rows*7-1 do
        local day=slot(start,k-offset)
        if day then
            local cx,cy=left+(k%7)*cw,y+126+(k//7)*ch
            local id="day-"..day.key
            local selected,isToday=day.key==a.key,day.key==today.key
            local marked=pin and pin.key==day.key
            local outside=day.m~=a.m
            local ink=isToday and p.mint or outside and p.dim or p.fg
            if selected then d.box("selected",cx+4,cy+3,cw-8,ch-6,p.tint,15,"selection") end
            if isToday and not selected then d.box("today-line",cx+cw/2-9,cy+ch-7,18,3,p.mint,2) end
            if marked then d.box("pinned-dot",cx+cw-18,cy+12,7,7,p.warm,4) end
            local short,festival
            if not d.low and settings.showLunar~=false then
                local _,label,holiday=lunar(day)
                short,festival=label,holiday
            end
            d.text(id.."-date",cx,cy+ch/2-(short and 31 or 18),cw,36,day.d,24,ink,"center")
            if short then
                d.text(id.."-lunar",cx,cy+ch/2+5,cw,24,short,15,outside and p.dim or festival and p.warm or selected and p.mint or p.muted,"center")
            end
            d.action(id,cx,cy,cw,ch,full(day).." 星期"..weekdays[day.wd])
        end
    end
end

local function render(ctx)
    local small=ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused)
    local portrait=not small and ctx.width<ctx.height
    local d=canvas(ctx,small,portrait)
    local today,a,pin,picking=model(ctx)
    local settings=ctx.settings or {}
    if not small then
        detail_back(d,ctx.theme,"back",not picking and "home" or nil)
        d.text("title",133,15,155,40,"日历",27)
        d.text("header-date",portrait and 348 or 604,22,390,33,today and ("今天   "..full(today).."   星期"..weekdays[today.wd]) or "",17,d.p.muted,"right")
    end
    if not today then
        d.text("no-time",0,d.h/2-22,d.w,44,"请先校准设备时间",small and 18 or 25,d.p.muted,"center")
        return d.finish()
    end
    if small then return preview(d,settings,today,pin) end
    grid(d,settings,today,a,pin,picking,portrait)
    summary(d,settings,today,a,pin,portrait)
    return d.finish()
end
local entry={render=render,on_event=on_event}
if DSC then return DSC.bind("calendar",entry) end
return entry
