-- Build with --with-ui or copy protocol/card-ui.lua to modules/ui.lua.
local ui=require("ui")

-- The card uses local wall time and the Gregorian calendar, without networking.
local function periods(now,p)
 local year,month,day=tonumber(now:sub(1,4)),tonumber(now:sub(6,7)),tonumber(now:sub(9,10))
 local hour,minute=tonumber(now:sub(12,13)),tonumber(now:sub(15,16))
 if not (year and month and day and hour and minute) then return end
 local leap=year%400==0 or (year%4==0 and year%100~=0)
 local months={31,leap and 29 or 28,31,30,31,30,31,31,30,31,30,31}
 if not months[month] then return end
 local elapsed=hour*60+minute;local fraction=elapsed/1440
 local days=day-1+fraction;local annual=days
 for m=1,month-1 do annual=annual+months[m] end
 local yearDays=leap and 366 or 365
 return {
  {name="今天",icon="clock",color=p.good,ratio=fraction,marks=24,left="00:00",right="24:00",part=now:sub(12,16),remain=string.format("%d 小时 %02d 分钟",(1440-elapsed)//60,(1440-elapsed)%60)},
  {name="本月",icon="hourglass",color=p.info,ratio=days/months[month],marks=months[month],left="1 日",right=months[month].." 日",part=month.." 月 "..day.." 日",remain="还有 "..(months[month]-day).." 个整天"},
  {name="今年",icon="sun",color=p.warn,ratio=annual/yearDays,marks=12,left="1 月",right="12 月",part=year.." 年 · 第 "..(math.floor(annual)+1).." 天",remain="还有 "..(yearDays-1-math.floor(annual)).." 个整天"}
 }
end
local function render(ctx)
 local d=ui.new(ctx);local p,w,h=d.p,d.w,d.h
 local mode=(ctx.settings or {}).dscDensity or "detailed"
 local compact=mode=="compact";local full=not compact and mode~="standard"
 local now=ctx.now or "";local list=periods(now,p)
 d.title("时光刻度",now:sub(1,10),nil,false,"clock")
 if not list then return d.empty("等待校时","同步时间后自动更新") end
 if d.small then
  d.text("time",24,compact and 92 or 62,compact and 500 or 218,79,list[1].part,55,p.fg,compact and "center" or "left")
  if not compact then d.text("remaining",246,78,278,50,"剩余 "..list[1].remain,17,p.muted,"right") end
  local count=compact and 1 or full and 3 or 2
  for i=1,count do
   local v=list[i]
   local y=compact and 196 or full and 148+(i-1)*51 or 161+(i-1)*68
   d.text("name"..i,24,y,64,40,v.name,17)
   d.meter("bar"..i,94,y+16,352,v.ratio*100,v.color,8)
   d.text("n"..i,458,y,66,40,ui.pct(v.ratio*100),17,p.fg,"right")
  end
  return d.finish()
 end
 local index=ui.limit((ctx.state or {}).page,#list);local v=list[index]
 local pad=28;local inner=w-56;local hero=d.portrait and 420 or 360
 d.box("focus",pad,84,inner,hero)
 d.section("period",56,110,inner-56,v.icon,v.name.."已过",v.color,v.part)
 d.text("ratio",56,146,inner-56,146,string.format("%.1f%%",v.ratio*100),94)
 local x=56;local step=(w-112)/v.marks;local y=84+hero-118
 for i=1,v.marks do
  local completed=math.min(1,math.max(0,v.ratio*v.marks-i+1))
  d.box("tick-"..i,x,y,step-5,48,p.fill,5)
  if completed>0 then d.box("done-"..i,x,y,math.max(1,(step-5)*completed),48,v.color,5) end
  x=x+step
 end
 if not compact then
  d.text("begin",56,y+58,112,34,v.left,16,p.muted)
  d.text("end",w-168,y+58,112,34,v.right,16,p.muted,"right")
 end
 d.text("remaining",168,y+58,w-336,34,v.remain,18,p.fg,"center")
 local top=100+hero;local col=d.portrait and inner or (inner-16)/2
 local height=d.portrait and (h-104-top)/2 or h-88-top
 local j=0
 for i,t in ipairs(list) do
  if i~=index then
   local left=28+(d.portrait and 0 or j*(col+16));local ty=top+(d.portrait and j*(height+16) or 0)
   local id="other-"..i
   d.box(id,left,ty,col,height)
   d.section(id,left+24,ty+19,col-48,t.icon,t.name,t.color,full and t.part or nil)
   d.text(id.."-amt",left+24,ty+61,148,69,ui.pct(t.ratio*100),42)
   if not compact then d.text(id.."-left",left+174,ty+79,col-198,42,t.remain,17,p.muted,"right") end
   d.meter(id.."-bar",left+24,ty+height-40,col-48,t.ratio*100,t.color,10)
   d.action("period-"..i,left,ty,col,height,"查看"..t.name)
   j=j+1
  end
 end
 d.tabs({"今天","本月","今年"},index)
 return d.finish()
end
local function input(ctx,event)
 if event.type=="action" and (event.id or ""):sub(1,7)=="period-" then return {page=tonumber(event.id:sub(8))} end
 return ui.page(ctx,event)
end
return {render=render,on_event=input}
