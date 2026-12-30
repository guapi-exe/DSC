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
    local wide=small and ctx.width>ctx.height*2.65
    local sx,sy=ctx.width/(wide and 956 or small and 548 or 1024),ctx.height/(wide and 245 or small and 322 or 768)
    local scale=math.min(sx,sy)
    local p=ctx.theme=="light" and light or dark
    local scene={width=ctx.width,height=ctx.height,background=small and p.panel or p.bg,nodes={},actions={}}
    local d={p=p,scene=scene,small=small,wide=wide}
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
        local side=size*scale
        scene.nodes[#scene.nodes+1]={id=id,type="icon",x=(x+size/2)*sx-side/2,y=(y+size/2)*sy-side/2,
            width=side,height=side,icon=name,color=color or p.fg}
    end
    local focus
    function d.action(id,x,y,w,h,label,command,nav)
        if not small and ctx.focused and ctx.actionFocus==#scene.actions then focus={x=x,y=y,w=w,h=h} end
        scene.actions[#scene.actions+1]={id=id,x=x*sx,y=y*sy,width=w*sx,height=h*sy,label=label,clock=command,navigation=nav}
        return scene.actions[#scene.actions]
    end
    function d.button(id,x,y,w,h,label,primary,command,enabled,accessible,glyph)
        local ink=enabled==false and p.muted or primary and p.bg or p.fg
        d.box(id.."-edge",x,y,w,h,primary and enabled~=false and p.fg or p.line,12)
        if not primary or enabled==false then d.box(id.."-fill",x+1,y+1,w-2,h-2,p.panel,11) end
        if glyph then d.icon(id.."-icon",x+(w-22)/2,y+(h-22)/2,22,glyph,ink)
        else
            local line=34*scale/sy
            d.text(id.."-text",x+3,y+(h-line)/2,w-6,line,label,22,ink,"center")
        end
        if enabled~=false then d.action(id,x,y,w,h,accessible or label,command) end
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
-- Date comes from the runtime in the configured local zone, including its offset.
local tabs={{"clock","时钟","clock"},{"timer","定时器","timer"},{"stopwatch","秒表","timer-reset"},{"alarms","闹钟","alarm-clock"}}
local weekdays={"一","二","三","四","五","六","日"}
local function zone_name(ctx,zone,now)
    if zone=="UTC" then return "UTC" end
    local city=ctx.timeZoneCity or ({["Asia/Tokyo"]="东京",["Asia/Shanghai"]="北京 / 上海"})[zone]
    local suffix=now:sub(-6)
    if now:sub(-1)=="Z" then suffix="+00:00" end
    if not city or (suffix:sub(1,1)~="+" and suffix:sub(1,1)~="-") then return clip(city or zone,14) end
    local hours=tonumber(suffix:sub(2,3)) or 0
    local minutes=suffix:sub(5,6)
    local delta=hours==0 and minutes=="00" and "" or suffix:sub(1,1)..hours..(minutes=="00" and "" or ":"..minutes)
    return "UTC"..delta.." · "..clip(city,7)
end
local labels={"提醒","起床","工作日","周末","专注","午休","睡前提醒"}
local function day_name(y,m,d)
    local t={0,3,2,5,0,3,5,1,4,6,2,4}
    if m<3 then y=y-1 end
    return weekdays[(y+y//4-y//100+y//400+t[m]+d+6)%7+1]
end
local function duration(ms,precision,countdown)
    if not number(ms) then return "—" end
    ms=math.max(0,math.floor(ms))
    local sec=countdown and math.ceil(ms/1000) or ms//1000
    local h,m,s=sec//3600,(sec//60)%60,sec%60
    local display=h>0 and string.format("%d:%02d:%02d",h,m,s) or string.format("%02d:%02d",m,s)
    return precision and display..string.format(".%02d",(ms%1000)//10) or display
end
local function repeat_text(mask)
    if mask==0 then return "仅一次" elseif mask==31 then return "周一至周五" elseif mask==96 then return "周六、周日" elseif mask==127 then return "每天" end
    local list={};for i,v in ipairs(weekdays) do if mask & (1<<(i-1))~=0 then list[#list+1]=v end end
    return "周"..table.concat(list,"、")
end
local function mask_from(days)
    local mask=0
    for _,day in ipairs(days or {}) do if number(day) and day>=0 and day<=6 then mask=mask | (1<<((day+6)%7)) end end
    return mask
end
local function days_from(mask)
    local days={};for day=0,6 do if mask & (1<<((day+6)%7))~=0 then days[#days+1]=day end end
    return days
end
local function next_alarm(alarms)
    local next
    for _,a in ipairs(alarms) do if a.enabled and type(a.nextAt)=="string" and (not next or a.nextAt<next.nextAt) then next=a end end
    return next
end
local function alarm_time(a) return string.format("%02d:%02d",a.hour,a.minute) end
local function next_text(a,now)
    if not a then return "暂无已安排的闹钟" end
    local today=now:sub(1,10)
    local next_day=a.nextAt:sub(1,10)
    local day=next_day==today and "今天" or a.nextAt:sub(6,10)
    local y,m,d=tonumber(today:sub(1,4)),tonumber(today:sub(6,7)),tonumber(today:sub(9,10))
    if y and m and d and m>=1 and m<=12 then
        local leap=y%4==0 and (y%100~=0 or y%400==0)
        local limit=({31,leap and 29 or 28,31,30,31,30,31,31,30,31,30,31})[m]
        d=d+1
        if d>limit then d=1;m=m+1;if m>12 then m=1;y=y+1 end end
        if next_day==string.format("%04d-%02d-%02d",y,m,d) then day="明天" end
    end
    return day.." "..a.nextAt:sub(12,16).." · "..clip(a.label,16)
end
local sounds={"beep","chime","silent"}
local sound_names={beep="短音",chime="钟声",silent="静音"}
local function sound_name(ctx,id)
    if sound_names[id] then return sound_names[id] end
    for _,v in ipairs((ctx.clock or {}).sounds or {}) do if v.id==id then return v.name end end
    return "自定义音效"
end
local function clamp(n,lo,hi) return math.max(lo,math.min(hi,n)) end
local function page_index(page,count,size) return clamp(tonumber(page) or 1,1,math.max(1,math.ceil(count/size))) end
local function clean_edit(s)
    for _,key in ipairs({"editor","editId","editHour","editMinute","editMask","editLabel","editSound","editVolume","editSnooze","editEnabled","editRevision","keyPage"}) do s[key]=nil end
end
local key_pages={"ABCDEFGHIJ","KLMNOPQRST","UVWXYZ0123","456789 -_."}
local function render(ctx)
    local d=canvas(ctx);local p=d.p;local state=ctx.state or {}
    local density=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed"
    local compact,detailed=density=="compact",density=="detailed"
    local c=ctx.clock or {};local available=ctx.clock~=nil
    local timer=c.timer or {};local watch=c.stopwatch or {};local alarms=c.alarms or {}
    local now=type(c.now)=="string" and c.now or (not available and ctx.now or "")
    local ys,mo,ds=tonumber(now:sub(1,4)),tonumber(now:sub(6,7)),tonumber(now:sub(9,10))
    local show=state.showSeconds;if show==nil then show=ctx.settings.showSeconds~=false end
    local time=now:sub(11,11)=="T" and now:sub(12,show and 19 or 16) or "—"
    local date="—";if ys and mo and ds and mo>=1 and mo<=12 and ds>=1 and ds<=31 then
        date=string.format("%d年%d月%d日  星期%s",ys,mo,ds,day_name(ys,mo,ds))
    end
    local zone=zone_name(ctx,c.timeZone or ctx.timeZone,now)
    local section=state.section or "clock"
    if section~="timer" and section~="stopwatch" and section~="alarms" then section="clock" end
    local edit=state.editor
    local function centered(id,y,h,val,sz,color) d.text(id,35,y,954,h,val,sz,color,"center") end
    local function run_button(id,x,y,w,h,label,primary,command)
        d.button(id,x,y,w,h,label,primary,command,available)
    end
    local function stepper(key,y,name,value)
        d.text(key.."-label",84,y+6,220,43,name,24,p.muted)
        d.button(key.."-minus",388,y,72,50,"减少",false,nil,true,"减少"..name,"minus")
        d.text(key.."-value",471,y+1,144,48,value,29,p.fg,"center")
        d.button(key.."-plus",627,y,72,50,"增加",false,nil,true,"增加"..name,"plus")
    end
    local next=next_alarm(alarms)
    local idle=timer.state==nil or timer.state=="idle"
    local function pager(prefix,y,page,total,size)
        local pages=math.ceil(total/size)
        if pages<=1 then return end
        d.button(prefix.."-prev",718,y,74,44,"上一页",false,nil,page>1)
        d.text(prefix.."-page",793,y+6,85,32,page.."/"..pages,19,p.muted,"center")
        d.button(prefix.."-next",882,y,83,44,"下一页",false,nil,page<pages)
    end
    local frozen=timer.state=="paused"
    local timer_label=idle and "尚未开始" or timer.state=="finished" and "已到时" or frozen and
        (timer.recoveredPaused and "重启后已暂停" or "已暂停") or "倒计时"
    local remaining=duration(timer.remainingMs,false,true)
    if d.small and DSC and DSC.adapt(ctx) then
        local q=DSC.canvas(ctx);local w,h=q.w,q.h;local a=q.p
        local dateOn,zoneOn,alarmOn=DSC.field(ctx,1),DSC.field(ctx,2),DSC.field(ctx,3)
        local watchOn,repeatOn=DSC.field(ctx,4),DSC.field(ctx,5)
        local alarm=available and next_text(next,now) or "服务不可用";local ticking=watchOn and watch.state and watch.state~="idle"
        local accent=frozen and a.warn or q.ink
        local fraction=not idle and number(timer.durationSeconds) and timer.durationSeconds>0 and number(timer.remainingMs) and (1-timer.remainingMs/(1000*timer.durationSeconds))
        local showAux=not q.low and (q.wide or h>=340) and (not idle or watchOn)
        local split=showAux and q.wide
        local span=split and w*.54 or w
        q.head("clock","时钟",q.caption(zoneOn and not q.low and zone or ""))
        if q.tall and h>=580 then
            local rows={}
            if not idle then
                local total=number(timer.durationSeconds) and timer.durationSeconds>0 and duration(timer.durationSeconds*1000)
                local label=timer.label and timer.label~="" and timer.label~="定时器" and timer.label
                rows[#rows+1]={id="timer",icon="hourglass",title=timer_label,value=remaining,ink=accent,
                    extra=total and ("总计 "..total) or label}
            end
            if ticking and (idle or q.high) then
                local laps=watch.laps or {};local paused=watch.state=="paused"
                local title=paused and (watch.recoveredPaused and "秒表 · 重启后已暂停" or "秒表 · 已暂停") or "秒表 · 计时中"
                rows[#rows+1]={id="watch",icon="timer-reset",title=title,value=duration(watch.elapsedMs,q.high),ink=paused and a.warn or a.fg,
                    extra=#laps>0 and ("计次 "..#laps.." 次") or nil}
            end
            if alarmOn and (next or q.high and available) and (not q.low or #rows==0) then
                rows[#rows+1]={id="next",icon="alarm-clock",title="下一次闹钟",value=alarm,ink=next and a.fg or a.sub,
                    extra=repeatOn and next and next.weekdays and repeat_text(mask_from(next.weekdays))}
            end
            local pitch=math.min(190,(h-244)/math.max(1,#rows))
            local top=h-18-pitch*#rows
            local size=show and 86 or 118
            local y=48+(top-48-size*1.24-(dateOn and 55 or 0))/2
            q.txt("time",14,y,w-28,size*1.24,time,size,a.fg,"center")
            if dateOn then q.txt("date",16,y+size*1.24+7,w-32,42,date,25,a.sub,"center") end
            for i,row in ipairs(rows) do
                local cy=top+(i-.5)*pitch;local key=row.id
                local extra=q.high and row.extra and pitch>=137
                local side=math.min(92,pitch*.58)
                local x=key=="timer" and fraction and 42+side or 87
                if #rows>1 and fraction then x=42+side end
                local cx=(20+x-16)/2
                q.rule(cy-pitch/2)
                if key=="timer" and fraction then
                    q.ring("timer-progress",cx-side/2,cy-side/2,side,fraction,row.ink,7)
                    q.icon("timer-icon",cx-15,cy-15,30,row.icon,row.ink)
                else q.icon(key.."-icon",cx-18,cy-18,36,row.icon,a.sub) end
                local base=cy-(extra and 56 or 42)
                q.txt(key.."-state",x,base,w-x-20,32,row.title,20,a.sub)
                local digits=key=="next" and 24 or math.min(40,math.floor((w-x-20)/(.62*#row.value)))
                q.txt(key=="next" and "next-alarm" or i==1 and "caption" or "watch-elapsed",x,base+32,w-x-20,52,row.value,digits,row.ink)
                if extra then q.txt(key.."-extra",x,base+86,w-x-20,28,row.extra,17,a.sub) end
            end
            return q.scene
        end
        if q.high and not showAux and (not idle or watchOn) then
            local base=h-63
            local size=math.min(show and 62 or 74,math.floor((base-44-(dateOn and 33 or 0))*.73))
            local yt=46+(base-46-size*1.24-(dateOn and 33 or 0))*.5
            q.txt("time",18,yt,w-36,size*1.24,time,size,a.fg,"center")
            if dateOn then q.txt("date",16,yt+size*1.24,w-32,29,date,18,a.sub,"center") end
            q.rule(base)
            local sw=alarmOn and w*.48 or w-20
            if not idle and fraction then q.ring("timer-progress",20,base+13,32,fraction,accent,4)
            else q.icon("watch-icon",23,base+16,25,"timer",accent) end
            local caption=not available and "服务不可用" or not idle and (timer_label.."  "..remaining) or ("秒表  "..(ticking and duration(watch.elapsedMs,false) or "00:00"))
            q.txt("caption",62,base+11,sw-66,36,caption,17,a.fg)
            if alarmOn then
                q.icon("next-icon",sw+7,base+16,25,"alarm-clock",a.sub)
                q.txt("next-alarm",sw+41,base+11,w-sw-55,36,alarm,17,next and a.fg or a.sub)
            end
            return q.scene
        end
        local reserve=showAux and not split and (alarmOn and 145 or 99) or 0
        local label=not idle and (timer_label.."   "..remaining) or ticking and ("秒表   "..duration(watch.elapsedMs,false))
            or (alarmOn and next and alarm) or ctx.settings.caption
        if label=="慢一点，也在向前。" then label=nil end
        local footer=not showAux and (not q.low or not idle) and label and label~=""
        if q.low and not idle and fraction then q.meter("timer-strip",30,h-17,w-60,fraction,accent,4) end
        local mainBottom=h-reserve-(footer and 46 or 10)
        local size=math.min(show and 78 or 96,math.floor((mainBottom-39-(dateOn and 36 or 0))*.74))
        local y=42+(mainBottom-42-size*1.24-(dateOn and 40 or 0))/2
        q.txt("time",14,y,span-28,size*1.24,time,size,a.fg,"center")
        if dateOn then q.txt("date",16,y+size*1.24+3,span-32,36,date,21,a.sub,"center") end
        if footer then q.txt("caption",21,h-(q.low and 53 or 44),w-42,32,label,17,idle and a.sub or accent,"center") end
        if showAux then
            local x=split and span+25 or 22;local y0=split and (alarmOn and 58 or 82) or h-reserve
            if split then q.box("clock-split",span,55,1,h-78,a.line) else q.rule(y0-10) end
            if not idle and fraction then q.ring("timer-progress",x,y0+6,58,fraction,accent,5)
            else q.icon("timer-icon",x+9,y0+16,32,ticking and "timer" or "clock",a.sub) end
            q.txt("timer-state",x+75,y0,w-x-96,25,not idle and timer_label or "秒表",16,a.sub)
            q.txt("caption",x+75,y0+23,w-x-96,46,not available and "服务不可用" or not idle and remaining or ticking and duration(watch.elapsedMs,false) or "尚未开始",27,not idle and accent or a.fg)
            if alarmOn then
                q.icon("next-icon",x+14,y0+90,24,"alarm-clock")
                q.txt("next-alarm",x+75,y0+83,w-x-96,38,alarm,19,next and a.fg or a.sub)
                if repeatOn and split and q.high and available and next and next.weekdays then
                    q.txt("next-extra",x+75,y0+123,w-x-96,28,repeat_text(mask_from(next.weekdays)),16,a.sub)
                end
            end
        end
        return q.scene
    end
    if d.wide then
        d.icon("card-icon",27,22,23,"clock")
        d.text("card-title",60,16,125,34,"时钟",21)
        d.text("zone",186,18,294,30,c.clockValid==false and "待校时" or zone,17,p.muted,"right")
        d.text("time",25,56,460,101,time,show and 73 or 85,p.fg,"center")
        d.text("date",25,166,460,40,date,22,p.muted,"center")
        d.box("clock-split",505,24,1,197,p.line)
        local ink=frozen and p.amber or p.green
        d.icon("timer-icon",536,27,23,"timer",idle and p.muted or ink)
        d.text("timer-title",570,22,145,34,"定时器",21)
        d.text("timer-state",716,22,212,34,not available and "服务不可用" or timer_label,18,idle and p.muted or ink,"right")
        if not idle then
            d.text("caption",535,58,240,53,remaining,34)
            d.text("timer-name",777,64,151,42,clip(timer.label or "",7),18,p.muted,"right")
            if number(timer.durationSeconds) and timer.durationSeconds>0 and number(timer.remainingMs) then
                local fraction=math.max(0,math.min(1,1-timer.remainingMs/(1000*timer.durationSeconds)))
                d.node({id="timer-progress",type="progress",x=537,y=118,width=391,height=5,radius=2,value=fraction,color=ink,background=p.line})
            end
        else
            local label=ctx.settings.caption
            if not label or label=="" or label=="慢一点，也在向前。" then label="秒表" end
            d.text("caption",536,69,224,44,clip(label,10),20,p.muted)
            d.text("elapsed",762,69,166,44,watch.state and watch.state~="idle" and duration(watch.elapsedMs,false) or "—",24,p.fg,"right")
        end
        d.icon("next-icon",536,150,23,"alarm-clock",p.muted)
        d.text("alarm-title",570,145,355,34,"下次闹钟",21)
        d.text("next-alarm",536,182,395,38,clip(next_text(next,now),17),21,next and p.fg or p.muted)
        return d.finish()
    end
    if d.small then
        d.icon("card-icon",25,25,26,"clock")
        d.text("card-title",62,20,260,38,"时钟",24)
        d.text("zone",291,24,231,33,zone,16,p.muted,"right")
        d.text("time",22,82,505,110,time,show and 69 or 84,p.fg,"center")
        d.text("date",22,191,505,40,date,23,p.muted,"center")
        local note=not idle and (timer_label.."  "..remaining) or next and next_text(next,now) or ctx.settings.caption
        if type(note)=="string" and note~="" and note~="慢一点，也在向前。" then d.text("caption",24,266,500,38,clip(note,30),16,p.muted,"center") end
        return d.finish()
    end
    local ring=(c.ringing or {})[1]
    d.header("时钟",edit and "设置" or ({timer="定时器",stopwatch="秒表"})[section],edit~=nil and not ring)
    local action_error=type(ctx.actionError)=="string" and ctx.actionError~=""
    if action_error then
        d.box("action-error-bg",400,19,521,53,p.panel,9)
        d.text("action-error",413,32,494,34,clip(ctx.actionError,26),18,p.amber,"center")
    end
    if ring then
        centered("ring-caption",144,52,ring.source=="timer" and "倒计时结束" or "闹钟提醒",30,p.amber)
        centered("ring-time",216,127,time,86)
        centered("ring-label",377,52,clip(ring.label,26),32,p.muted)
        if ring.canSnooze then
            run_button("ring-snooze",155,496,340,74,"稍后提醒",false,{type="ring.snooze",ringId=ring.id})
            run_button("ring-dismiss",526,496,340,74,"停止",true,{type="ring.dismiss",ringId=ring.id})
        else run_button("ring-dismiss",342,496,340,74,"结束",true,{type="ring.dismiss",ringId=ring.id}) end
        return d.finish()
    end
    if edit=="alarm" or edit=="delete" then
        local mask=state.editMask or 0
        if edit=="delete" then
            centered("delete-title",202,72,"删除这个闹钟？",37)
            centered("delete-info",286,48,clip(state.editLabel,24).."  "..alarm_time({hour=state.editHour,minute=state.editMinute}),24,p.muted)
            d.button("delete-back",191,455,292,69,"保留",false)
            run_button("delete-confirm",530,455,292,69,"删除",true,{type="alarm.remove",alarmId=state.editId,expectedRevision=state.editRevision})
        else
            d.text("edit-title",64,98,580,54,state.editExisting and "编辑闹钟" or "添加闹钟",35)
            stepper("hour",163,"小时",string.format("%02d",state.editHour or 7))
            stepper("minute",224,"分钟",string.format("%02d",state.editMinute or 0))
            d.text("repeat-label",84,309,231,35,"重复",24,p.muted)
            for i,day in ipairs(weekdays) do
                local x=296+(i-1)*80;local active=mask & (1<<(i-1))~=0
                d.button("weekday-"..i,x,296,68,50,day,active,nil,true,(active and "取消周" or "选择周")..day)
            end
            d.text("repeat-summary",302,355,620,30,repeat_text(mask),16,p.muted)
            d.button("label-edit",77,398,409,54,"标签 · "..clip(state.editLabel,12),false)
            d.button("sound-next",511,398,409,54,"铃声 · "..sound_name(ctx,state.editSound or "beep"),false)
            stepper("volume",474,"铃声音量",(state.editVolume or 0).."%")
            stepper("snooze",535,"稍后提醒",(state.editSnooze or 5).." 分钟")
            if state.editExisting then d.button("alarm-delete",77,654,175,62,"删除闹钟",false) end
            d.button("close-edit",351,654,210,62,"取消",false)
            local a={id=state.editId,hour=state.editHour,minute=state.editMinute,weekdays=days_from(mask),enabled=state.editEnabled~=false,label=state.editLabel or "提醒",sound=state.editSound or "beep",volume=state.editVolume or 0,snoozeMinutes=state.editSnooze or 5}
            run_button("alarm-save",587,654,335,62,"保存闹钟",true,{type="alarm.upsert",alarm=a,expectedRevision=state.editRevision})
        end
        return d.finish()
    elseif edit=="label" then
        centered("label-title",98,55,"闹钟标签",35)
        centered("label-value",161,59,clip(state.editLabel,24),31)
        for i,label in ipairs(labels) do d.button("label-preset-"..i,65+((i-1)%4)*228,244+((i-1)//4)*61,208,50,label,false) end
        local chars=key_pages[state.keyPage or 1] or key_pages[1]
        for i=1,#chars do
            local key=chars:sub(i,i);d.button("key-"..i,64+(i-1)*90,411,78,54,key==" " and "空格" or key,false)
        end
        d.button("key-page",65,490,208,50,"下一组字符",false)
        d.button("label-erase",292,490,208,50,"退格",false)
        d.button("label-done",600,609,317,65,"完成",true)
        return d.finish()
    elseif edit=="custom" then
        centered("custom-title",96,65,"自定义计时",37)
        stepper("duration-h",205,"小时",state.customHours or 0)
        stepper("duration-m",279,"分钟",state.customMinutes or 0)
        stepper("duration-s",353,"秒",state.customSeconds or 0)
        d.button("close-edit",188,505,288,65,"取消",false)
        local sec=(state.customHours or 0)*3600+(state.customMinutes or 0)*60+(state.customSeconds or 0)
        d.button("custom-accept",531,505,288,65,"使用此时长",true,nil,sec>0)
        return d.finish()
    elseif edit=="settings" then
        centered("pref-title",104,65,"时钟设置",37)
        d.button("show-seconds",133,206,757,60,show and "显示秒数 · 已开启" or "显示秒数 · 已关闭",false)
        d.button("default-sound",133,306,757,58,"默认提示音 · "..sound_name(ctx,state.defaultSound or "beep"),false)
        stepper("default-volume",408,"默认音量",(state.defaultVolume or 50).."%")
        centered("pref-note",499,53,"用于新的定时器和闹钟；已保存的闹钟可单独编辑。",19,p.muted)
        d.button("close-edit",350,601,324,62,"完成",true)
        return d.finish()
    end
    d.icon("settings-icon",949,20,28,"settings");d.action("settings",932,12,62,44,"时钟设置")
    if not action_error then
        if ctx.data.demo then d.text("demo",681,22,231,32,"示例数据",17,p.muted,"right")
        elseif not available then d.text("svc-unavailable",681,22,231,32,"后台计时服务不可用",17,p.muted,"right")
        elseif section=="clock" then d.text("clock-quality",681,22,230,32,c.clockValid and "本地时间" or "待校时",20,c.clockValid and p.muted or p.amber,"right") end
    end
    if section=="clock" then
        centered("time",95,210,time,show and 117 or 173)
        centered("date",compact and 331 or 309,56,date,34,p.muted)
        if not compact then centered("zone",368,40,zone,24,p.muted) end
        d.box("summary-edge",48,425,928,111,p.line,16);d.box("summary-panel",49,426,926,109,p.panel,15)
        d.box("summary-divider",511,433,1,95,p.line)
        for i,spec in ipairs({{"timer","hourglass","定时器",not available and "服务不可用" or idle and "尚未开始" or (frozen and "已暂停  " or timer.state=="finished" and "已到时  " or "剩余 ")..remaining},{"stopwatch","timer-reset","秒表",not available and "服务不可用" or watch.state=="idle" and "尚未开始" or duration(watch.elapsedMs,true)}}) do
            local x=60+(i-1)*460
            local quiet=compact and available and (i==1 and idle or i==2 and watch.state=="idle")
            d.icon("summary-icon-"..i,x+14,459,37,spec[2]);d.text("summary-title-"..i,x+77,quiet and 460 or 440,340,35,spec[3],23)
            if not quiet then d.text("summary-value-"..i,x+77,476,340,39,spec[4],24,p.muted) end
            d.action("open-"..spec[1],x,427,449,106,spec[3])
            if i==1 and not idle and number(timer.durationSeconds) and timer.durationSeconds>0 and number(timer.remainingMs) then
                d.node({id="summary-progress",type="progress",x=x+77,y=521,width=289,height=5,radius=2,color=p.amber,background=p.line,value=clamp(1-timer.remainingMs/(1000*timer.durationSeconds),0,1)})
            end
        end
        d.box("next-line",48,559,928,1,p.line);d.icon("next-icon",66,583,26,"alarm-clock")
        d.text("next-label",105,580,187,37,"下一次闹钟",23)
        local count=detailed and #alarms>0
        d.text("next-value",293,580,count and 537 or 662,38,available and next_text(next,now) or "服务不可用",22,p.muted)
        if count then d.text("alarm-count",837,580,117,38,"共 "..#alarms.." 个",18,p.muted,"right") end
        d.action("open-alarms",48,568,928,66,"查看闹钟")
    elseif section=="timer" then
        local secs=state.presetSeconds or 1500
        local total=(idle and secs or timer.durationSeconds or 0)*1000
        local remaining=idle and total or timer.remainingMs
        centered("timer-label",104,42,idle and "设置时长" or clip(timer.label~="" and timer.label or "定时器",24),25,p.muted)
        centered("timer-time",151,152,duration(remaining,false,true),(remaining or 0)>=3600000 and 100 or 126)
        centered("timer-state",302,39,idle and "准备开始" or timer.state=="paused" and (timer.recoveredPaused and "重启后已暂停" or "已暂停") or timer.state=="finished" and "已结束" or "剩余时间",24,p.muted)
        if idle then
            for i,v in ipairs({5,15,25,30}) do d.button("preset-"..v,131+(i-1)*153,374,135,53,v.." 分钟",secs==60*v) end
            d.button("custom",748,374,144,53,"自定义",secs%60~=0 or (secs~=300 and secs~=900 and secs~=1500 and secs~=1800))
            run_button("timer-start",339,480,346,78,"开始",true,{type="timer.start",durationSeconds=secs,label="定时器",sound=state.defaultSound or "beep",volume=state.defaultVolume or 50})
        else
            local elapsed=remaining and total>0 and math.max(0,total-remaining) or nil
            if elapsed then d.node({id="timer-progress",type="progress",x=190,y=357,width=644,height=13,radius=6,color=p.amber,background=p.line,value=clamp(elapsed/total,0,1)}) end
            if not compact then
                d.text("elapsed",190,383,310,37,"已进行 "..duration(elapsed),20,p.muted)
                d.text("total",520,383,314,37,"总计 "..duration(total>0 and total or nil),20,p.muted,"right")
            end
            run_button("timer-cancel",190,460,301,79,timer.state=="finished" and "完成" or "取消",false,{type="timer.cancel"})
            local op=timer.state=="running" and "pause" or timer.state=="paused" and "resume" or "start"
            local cmd={type="timer."..op};if op=="start" then cmd.durationSeconds=math.max(1,timer.durationSeconds or secs);cmd.label=timer.label;cmd.sound=timer.sound;cmd.volume=timer.volume end
            run_button("timer-primary",530,460,301,79,op=="pause" and "暂停" or op=="resume" and "继续" or "再来一次",true,cmd)
        end
        local snd=idle and (state.defaultSound or "beep") or timer.sound
        local vol=idle and (state.defaultVolume or 50) or timer.volume
        local audible=c.soundAvailable==true and snd~="silent" and (vol or 0)>0
        local audio=not available and "计时服务不可用" or audible and "结束后 · 屏幕提醒和提示音" or "结束后 · 屏幕提醒"
        if detailed and available and audible then audio=audio.."  ·  "..clip(sound_name(ctx,snd),18).."  "..vol.."%" end
        centered("timer-audio",576,40,audio,18,p.muted)
    elseif section=="stopwatch" then
        centered("watch-state",96,41,watch.state=="running" and "计时中" or watch.state=="paused" and (watch.recoveredPaused and "重启后已暂停" or "已暂停") or "准备开始",25,watch.state=="running" and p.green or p.muted)
        local digits=duration(watch.elapsedMs or (available and 0 or nil),true)
        if digits=="—" then centered("watch-time",139,130,digits,103)
        else
            local function cell(c) return c>="0" and c<="9" and 64 or 30 end
            local width=0
            for i=1,#digits do width=width+cell(digits:sub(i,i)) end
            local x=(1024-width)/2
            for i=1,#digits do
                local c=digits:sub(i,i)
                local w=cell(c)
                d.text("watch-digit-"..i,x,139,w,130,c,103,p.fg,"center")
                x=x+w
            end
        end
        local laps=watch.laps or {};local running=watch.state=="running";local paused=watch.state=="paused"
        d.button("watch-secondary",251,277,245,65,running and "计次" or "复位",false,{type=running and "stopwatch.lap" or "stopwatch.reset"},available and (paused or running and #laps<50))
        run_button("watch-primary",529,277,245,65,running and "暂停" or paused and "继续" or "开始",true,{type=running and "stopwatch.pause" or paused and "stopwatch.resume" or "stopwatch.start"})
        d.text("laps-title",44,364,550,42,"计次记录   "..#laps.." 次",23)
        local page=page_index(state.lapPage,#laps,3);pager("laps",354,page,#laps,3)
        if #laps>0 then for i,col in ipairs({"计次","分段用时","累计时间"}) do d.text("head-"..i,47+(i-1)*316,417,303,28,col,17,p.muted,"center") end end
        local fast,slow
        for _,v in ipairs(laps) do fast=math.min(fast or v.splitMs,v.splitMs);slow=math.max(slow or v.splitMs,v.splitMs) end
        if detailed and fast and fast~=slow then d.text("fastest",276,364,415,42,"最快分段  "..duration(fast,true),19,p.green,"right") end
        if #laps==0 then centered("no-laps",483,48,"尚无计次记录",23,p.muted) end
        for i=1,3 do local lap=laps[#laps-(page-1)*3-i+1];if lap then
            local y=452+(i-1)*53;d.box("lap-line-"..i,38,y,948,1,p.line)
            d.text("lap-index-"..i,47,y+6,303,40,string.format("%02d",lap.index),25,p.fg,"center")
            d.text("lap-split-"..i,363,y+6,303,40,duration(lap.splitMs,true),25,fast~=slow and (lap.splitMs==fast and p.green or lap.splitMs==slow and p.amber) or p.fg,"center")
            d.text("lap-total-"..i,679,y+6,303,40,duration(lap.elapsedMs,true),25,p.fg,"center")
        end end
    else
        d.text("alarms-title",45,96,515,59,"闹钟",39)
        d.text("alarms-next",47,157,630,37,"下一次 · "..(available and next_text(next,now) or "服务不可用"),21,p.muted)
        d.button("alarm-new",784,112,186,64,"添加闹钟",true,nil,available and #alarms<16)
        local page=page_index(state.alarmPage,#alarms,3)
        if #alarms==0 then centered("alarms-empty",308,58,available and "尚未添加闹钟" or "后台计时服务不可用",26,p.muted)
        else
            d.box("alarm-list-edge",40,203,944,303,p.line,13);d.box("alarm-list",41,204,942,301,p.panel,12)
            for i=1,3 do local a=alarms[(page-1)*3+i];if a then local y=204+(i-1)*100
                local ink=a.enabled and p.fg or p.muted
                if i>1 then d.box("alarm-rule-"..i,43,y,938,1,p.line) end
                d.text("alarm-time-"..i,63,y+15,218,62,alarm_time(a),43,ink)
                d.text("alarm-name-"..i,317,y+12,497,41,clip(a.label,18),25,ink)
                local repeatLabel=repeat_text(mask_from(a.weekdays))
                if detailed and a.volume then repeatLabel=repeatLabel.."   ·   "..((a.sound=="silent" or a.volume==0) and "静音" or "音量 "..a.volume.."%") end
                d.text("alarm-repeat-"..i,317,y+57,497,30,repeatLabel,19,p.muted)
                d.action("edit-"..a.id,42,y+2,785,96,"编辑 "..a.label)
                d.box("toggle-track-"..i,875,y+29,74,40,a.enabled and p.fg or p.line,20)
                d.box("toggle-knob-"..i,878+(a.enabled and 34 or 0),y+32,34,34,a.enabled and p.bg or p.muted,17)
                d.action("switch-"..a.id,838,y+4,143,92,a.enabled and "停用闹钟" or "启用闹钟",{type="alarm.set-enabled",alarmId=a.id,enabled=not a.enabled})
            end end
        end
        d.icon("volume-icon",53,558,30,"volume-2");d.text("vol-label",100,553,360,39,"默认铃声音量  "..(state.defaultVolume or 50).."%",23)
        if not compact then d.text("vol-note",102,595,580,28,"新闹钟使用此音量",17,p.muted) end
        d.action("settings-volume",40,541,635,90,"设置默认铃声音量")
        pager("alarms",562,page,#alarms,3)
    end
    detail_tabs(d,ctx.theme,tabs,section,"tab-","tab-selection")
    return d.finish()
end
local function on_event(ctx,event)
    if event.type~="action" then return nil end
    local id=event.id or "";local s={}
    for k,v in pairs(ctx.state or {}) do s[k]=v end
    local c=ctx.clock or {};local alarms=c.alarms or {}
    if id=="back" then
        if s.editor=="label" or s.editor=="delete" then s.editor="alarm" else clean_edit(s);s.editExisting=nil end
    elseif id=="close-edit" or id=="alarm-save" or id=="delete-confirm" then
        clean_edit(s);s.editExisting=nil
    elseif id=="settings" or id=="settings-volume" then s.editor="settings"
    elseif id=="show-seconds" then
        local show=s.showSeconds;if show==nil then show=ctx.settings.showSeconds~=false end;s.showSeconds=not show
    elseif id=="default-volume-plus" or id=="default-volume-minus" then
        s.defaultVolume=clamp((s.defaultVolume or 50)+(id=="default-volume-plus" and 5 or -5),0,100)
    elseif id=="default-sound" or id=="sound-next" then
        local field=id=="default-sound" and "defaultSound" or "editSound";local old=s[field] or "beep"
        local list={"beep","chime","silent"};for _,item in ipairs(c.sounds or {}) do if item.available then list[#list+1]=item.id end end
        s[field]="beep";for i,sound in ipairs(list) do if sound==old then s[field]=list[i%#list+1];break end end
    elseif id=="custom" then
        local sec=s.presetSeconds or 1500;s.customHours=sec//3600;s.customMinutes=sec//60%60;s.customSeconds=sec%60;s.editor="custom"
    elseif id:sub(1,9)=="duration-" then
        local field,limit=id:sub(10,10),id:sub(12)
        local key=({h="customHours",m="customMinutes",s="customSeconds"})[field]
        if not key then return nil end
        s[key]=clamp((s[key] or 0)+(limit=="plus" and 1 or -1),0,field=="h" and 167 or 59)
    elseif id=="custom-accept" then
        s.presetSeconds=clamp((s.customHours or 0)*3600+(s.customMinutes or 0)*60+(s.customSeconds or 0),1,604800);s.editor=nil
    elseif id:sub(1,7)=="preset-" then
        local n=tonumber(id:sub(8));if n~=5 and n~=15 and n~=25 and n~=30 then return nil end
        s.presetSeconds=n*60
    elseif id=="alarm-new" or id:sub(1,5)=="edit-" then
        local alarm
        if id=="alarm-new" then
            local used={};for _,a in ipairs(alarms) do used[a.id]=true end
            local n=1;while used["alarm-local-"..n] do n=n+1 end
            alarm={id="alarm-local-"..n,hour=7,minute=0,label="提醒",enabled=true,sound=s.defaultSound or "chime",volume=s.defaultVolume or 50,snoozeMinutes=5}
        else for _,a in ipairs(alarms) do if a.id==id:sub(6) then alarm=a;break end end end
        if not alarm then return nil end
        s.editor="alarm";s.editExisting=id~="alarm-new";s.editId=alarm.id;s.editHour=alarm.hour;s.editMinute=alarm.minute
        s.editMask=mask_from(alarm.weekdays);s.editLabel=alarm.label;s.editEnabled=alarm.enabled;s.editVolume=alarm.volume
        s.editSound=alarm.sound;s.editSnooze=alarm.snoozeMinutes;s.editRevision=c.revision
    elseif id=="alarm-delete" then s.editor="delete"
    elseif id=="delete-back" or id=="label-done" then s.editor="alarm"
    elseif id=="label-edit" then s.editor="label";s.keyPage=1
    elseif id:sub(1,13)=="label-preset-" then
        local name=labels[tonumber(id:sub(14))];if not name then return nil end;s.editLabel=name;s.editor="alarm"
    elseif id=="key-page" then s.keyPage=(s.keyPage or 1)%#key_pages+1
    elseif id=="label-erase" then
        local text=s.editLabel or "";local pos=#text>0 and utf8.offset(text,-1);s.editLabel=pos and text:sub(1,pos-1) or ""
    elseif id:sub(1,4)=="key-" then
        local n=tonumber(id:sub(5));local page=key_pages[s.keyPage or 1]
        if not page or not n or n<1 or n>#page then return nil end
        local value=(s.editLabel or "")..page:sub(n,n);if #value<=96 then s.editLabel=value end
    elseif id:sub(1,8)=="weekday-" then
        local n=tonumber(id:sub(9));if not n or n<1 or n>7 then return nil end
        s.editMask=(s.editMask or 0) ~ (1<<(n-1))
    elseif id:sub(-5)=="-plus" or id:sub(-6)=="-minus" then
        local join=id:find("-",1,true);local field=id:sub(1,join-1);local delta=id:sub(join+1)=="plus" and 1 or -1
        if field=="hour" then s.editHour=((s.editHour or 0)+delta)%24
        elseif field=="minute" then s.editMinute=((s.editMinute or 0)+delta)%60
        elseif field=="snooze" then s.editSnooze=clamp((s.editSnooze or 5)+delta,1,30)
        elseif field=="volume" then s.editVolume=clamp((s.editVolume or 50)+delta*5,0,100)
        else return nil end
    elseif id=="laps-next" or id=="laps-prev" then s.lapPage=page_index((s.lapPage or 1)+(id=="laps-next" and 1 or -1),#((c.stopwatch or {}).laps or {}),3)
    elseif id=="alarms-next" or id=="alarms-prev" then s.alarmPage=page_index((s.alarmPage or 1)+(id=="alarms-next" and 1 or -1),#alarms,3)
    elseif id=="watch-secondary" or id=="watch-primary" then s.lapPage=1
    else
        for _,tab in ipairs(tabs) do if id=="tab-"..tab[1] or id=="open-"..tab[1] then s.section=tab[1];return s end end
        return nil
    end
    return s
end
local function portrait(ctx,n,x,y)
    if y<64 or y>=700 then return end
    local state=ctx.state or {};local section=state.section or "clock"
    if state.editor or (ctx.clock and ctx.clock.ringing and ctx.clock.ringing[1]) then return end
    if section=="clock" then
        if y<415 then return 0,120,1 end
        if y<550 then return 0,348,1 end
        return 0,475,1
    elseif section=="timer" then
        return 0,y<348 and 130 or (y<460 and 235 or 348),1
    elseif section=="stopwatch" then
        return 0,y<350 and 124 or 350,1
    end
end
local entry={render=portrait_page(render,portrait),on_event=on_event}
if DSC then return DSC.bind("clock",entry) end
return entry
