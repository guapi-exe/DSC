local ui=require("ui")

-- Treat binary sensors as observations. A door is never a switch.
local function autoDevice(it,p)
 local id=it.id or "";local cls=it.class
 local kind=id:sub(1,(id:find(".",1,true) or 1)-1)
 if kind=="climate" then return "wind","空调",p.info,p.sky end
 if kind=="cover" then return "sun","窗帘",p.warn,p.gold end
 if kind=="media_player" then return "music","播放器",p.violet,p.iris end
 if kind=="humidifier" then return "droplet","加湿器",p.info,p.sky end
 if kind=="vacuum" then return "gauge","扫地机",p.good,p.mint end
 if kind=="weather" then return "cloud","天气",p.info,p.sky end
 if kind=="device_tracker" then return "wifi","设备位置",p.good,p.mint end
 if kind=="switch" or kind=="input_boolean" then return "plug","开关",p.info,p.sky end
 if id:sub(1,6)=="light." or it.dimmer then return "lightbulb","灯光",p.warn,p.gold end
 if id:sub(1,4)=="fan." then return "fan","风扇",p.good,p.mint end
 if it.control then return "plug","开关",p.info,p.sky end
 if cls=="temperature" or it.unit=="°C" or it.unit=="℃" then return "thermometer","温度",p.warn,p.gold end
 if cls=="humidity" then return "droplet","湿度",p.info,p.sky end
 if cls=="door" or cls=="window" or cls=="opening" then return "door-open",cls=="door" and "门磁" or "门窗",p.good,p.mint end
 if cls=="power" or cls=="energy" then return "power",cls=="power" and "功率" or "用电量",p.violet,p.iris end
 if cls=="motion" or cls=="occupancy" then return "activity","人体感应",p.violet,p.iris end
 return "activity","传感器",p.good,p.mint
end
local function device(it,p)
 local icon,kind,c,fill=autoDevice(it,p)
 return it.icon or icon,kind,c,fill
end
local function label(it) return (it.room and it.room.." · " or "")..(it.name or it.id or "未命名设备") end
local names={cool="制冷",heat="制热",auto="自动",heat_cool="冷暖",dry="除湿",fan_only="送风",on="开启",off="关闭",open="打开",closed="闭合",opening="开启中",closing="关闭中",idle="空闲",paused="已暂停",playing="播放中",standby="待机",cleaning="清洁中",returning="回充中",docked="已回充",home="在家",not_home="离开",sunny="晴",cloudy="多云",rainy="雨",partlycloudy="少云"}
local actuators={light=true,switch=true,fan=true,humidifier=true,input_boolean=true}
local function powered(it)
 local id=it.id or "";local kind=id:sub(1,(id:find(".",1,true) or 1)-1)
 return it.state=="on" and (it.control or actuators[kind])
end
local function state(it)
 if not it.available then return "不可用" end
 if not it.state then return it.display or "—" end
 if it.control then return it.state=="on" and "已开启" or "已关闭" end
 if it.class=="motion" or it.class=="occupancy" then return it.state=="on" and "有人" or "无人" end
 if it.class=="door" or it.class=="window" or it.class=="opening" then return it.state=="on" and "打开" or "闭合" end
 if it.current then return string.format("%.1f°",it.current).."  "..(names[it.state] or "") end
 if it.position then return "开合 "..ui.pct(it.position) end
 return names[it.state] or it.display or "—"
end
local function adaptive(ctx,a,items,status,available,p)
 local d=DSC.canvas(ctx);local w,h=d.w,d.h
 local stale=a.error or a.stale or a.offline
 d.head("house","智能家居",status,(stale or available<#items) and p.warn or p.muted)
 if #items==0 then
  d.txt("empty",20,h/2-19,w-40,42,"选择常用设备",26,p.fg,"center")
  if not d.low then d.txt("guide",20,h/2+30,w-40,28,"在 DSC 的卡片服务中连接 Home Assistant",16,p.muted,"center") end
  return d.scene
 end
 local picks={};local limit=d.low and 1 or d.high and 4 or 2
 for pass=1,2 do
  for _,it in ipairs(items) do
   if #picks<limit and (not not it.favorite)==(pass==1) then picks[#picks+1]=it end
  end
 end
 local n=#picks;local cols=d.wide and n or (d.tall or h>=430) and 1 or math.min(2,n)
 local rows=math.ceil(n/cols);local gap=10
 local height=math.min(234,(h-70-gap*(rows-1))/rows)
 local start=54+(h-70-height*rows-gap*(rows-1))*.5
 for i,it in ipairs(picks) do
  local k="entity-"..i;local row=math.floor((i-1)/cols)
  local count=math.min(cols,n-row*cols);local width=(w-40-gap*(count-1))/count
  local x=20+(i-1)%cols*(width+gap);local y=start+row*(height+gap)
  local icon,kind,c,fill=device(it,p);local live=it.available and not stale
  local on=live and powered(it);local tint=live and (on or not it.control) and c or p.muted
  local extra=DSC.field(ctx,2) and not d.low and height>=123;local large=height>=145
  local ty=y+(height-(large and 86 or 62)-(extra and 30 or 0))*.5
  d.box(k,x,y,width,height,on and fill or p.soft,14)
  d.icon(k.."-icon",x+15,ty+3,20,live and icon or "wifi-off",tint)
  d.txt(k.."-name",x+44,ty,width-56,26,DSC.field(ctx,1) and label(it) or it.name or it.id or "未命名设备",16,p.fg)
  local value=live and state(it) or it.available and "等待刷新" or "不可用"
  local dim=DSC.field(ctx,2) and on and it.brightness and it.brightness*100/255
  local chart=DSC.field(ctx,3) and d.high and height>=123 and live and it.history and #it.history>1 and width>=350
  local size=large and (width>310 and 34 or 26) or 22
  local right=width-28-(chart and width*.43 or 0)
  if dim and d.high and not extra then value=value.."  "..ui.pct(dim) end
  d.txt(k.."-value",x+15,ty+27,right,large and 56 or 36,value,size,live and (on and c or p.fg) or p.muted)
  if chart then DSC.trend(d.put,k.."-trend",x+width*.57,ty+32,width*.43-16,43,it.history,c,{limit=3}) end
  if extra then
   local base=ty+(large and 87 or 63)
   local note=dim and "亮度  "..ui.pct(dim) or kind..(it.readOnly and " · 只读" or "")
   d.txt(k.."-kind",x+15,base,width-30,26,note,15,p.muted)
   if dim and d.high then d.meter(k.."-dim",x+122,base+10,width-137,dim/100,c)
   elseif d.high and live and it.changedAt and ctx.epochSeconds and width>=350 then
    d.txt(k.."-changed",x+width-154,base,139,26,ui.age(ctx.epochSeconds-it.changedAt),15,p.muted,"right")
   end
  end
 end
 return d.scene
end
local function switched(d,k,x,y,it,live,small)
 local p=d.p;local active=it.state=="on" and live
 local w=small and 40 or 58;local h=small and 23 or 33
 d.box(k.."-switch",x,y,w,h,active and p.good or p.fill,h/2)
 d.dot(k.."-thumb",x+(active and w-h/2 or h/2),y+h/2,h-6,active and p.bg or p.fg)
end
local function preview(d,a,items)
 local p=d.p;local n=math.min(#items,4)
 for i=1,n do
  local it=items[i];local k="entity-"..i
  local live=it.available and not a.error and not a.stale
  local icon,kind,c,fill=device(it,p)
  local on=live and powered(it)
  local wide=n<=2 or n==3 and i==3
  local y=65+(n==2 and i-1 or math.floor((i-1)/2))*122
  local x=24+(wide and 0 or (i-1)%2*255);local w=wide and 500 or 245
  local h=n==1 and 232 or 110
  d.box(k,x,y,w,h,on and fill or p.soft,16)
  local sy=y+h/2-38
  d.icon(k.."-icon",x+17,sy+1,22,(not live) and "wifi-off" or icon,live and (not it.control or on) and c or p.muted)
  d.text(k.."-name",x+49,sy-4,w-65,32,label(it),17,p.fg)
  local value=state(it)
  if live and on and it.brightness then value=value.."   "..ui.pct(it.brightness*100/255) end
  d.text(k.."-value",x+17,sy+33,w-(it.control and 82 or 32),45,value,(it.control or it.brightness) and 21 or 26,live and (on and c or p.fg) or p.muted)
  if it.control and live then switched(d,k,x+w-57,sy+43,it,live,true)
  elseif wide and live and it.history then d.plot(k.."-trend",x+282,sy+14,198,55,it.history,c) end
  if n==1 then
   d.text(k.."-kind",x+18,y+18,w-36,30,kind,16,p.muted)
   if it.brightness and live then d.meter(k.."-dim",x+18,y+185,w-36,it.brightness*100/255,c) end
  end
 end
 return d.finish()
end
local function confirmation(d,confirm)
 local p,w,h=d.p,d.w,d.h
 local width=math.min(w-80,570);local x=(w-width)/2;local y=(h-394)/2
 local icon,_,c,fill=device({id=confirm.id,control=true},p)
 d.box("sheet",x,y,width,394,p.panel,24)
 d.symbol("confirm-device",w/2-32,y+30,64,icon,c,fill)
 d.text("object",x+24,y+108,width-48,50,confirm.name,29,p.fg,"center")
 local target=confirm.target and "亮度调至 "..ui.pct(confirm.target*100/255) or "确认"..confirm.label.."？"
 d.text("operation",x+24,y+169,width-48,48,target,23,p.fg,"center")
 if confirm.room then d.text("confirm-room",x+28,y+8,width-56,24,confirm.room,16,p.muted,"center") end
 if confirm.current then d.text("before",x+24,y+221,width-48,36,"当前  "..confirm.current,18,p.muted,"center") end
 d.line("rule",x+24,y+281,width-48)
 d.button("cancel",x+26,y+306,width/2-33,60,"取消")
 d.button("apply-"..confirm.serial,w*.5+7,y+306,width/2-33,60,confirm.label,true)
 return d.finish()
end
local function readings(d,k,it,x,y,w,h,c)
 local p=d.p;local vals=it.history
 if not vals or #vals<2 then return false end
 local lo,hi=vals[1],vals[1]
 for i=2,#vals do lo=math.min(lo,vals[i]);hi=math.max(hi,vals[i]) end
 local padding=math.max((hi-lo)*.14,.01)
 d.plot(k.."-trend",x,y,w,h-36,vals,c,lo-padding,hi+padding,true)
 d.text(k.."-lo",x,y+h-30,w*.5,28,"最低  "..lo,15,p.muted)
 d.text(k.."-hi",x+w*.5,y+h-30,w*.5,28,"最高  "..hi,15,p.muted,"right")
 return true
end
-- At one or two controls per page give the state its own visual anchor.
-- Keep the whole switch target separate from the two dimming actions.
local function focusTile(d,it,k,tag,x,y,w,h,icon,kind,c,fill,age,control,pending)
 local p=d.p;local on=it.state=="on";local dim=on and it.dimmer and it.brightness
 local left=x+28;local right=x+w-28;local center=x+w/2
 local top=y+24;local foot=y+h-96
 d.box(k,x,y,w,h,p.panel,19)
 d.text(k.."-name",left,top,w-150,38,it.name,24)
 d.text(k.."-kind",left,top+37,w-105,30,kind..(d.high and age~="" and "   ·   "..age..(it.control and "切换" or "变化") or ""),17,p.muted)
 if it.control then switched(d,k,right-58,top+8,it,true,false) end
 local cy=(top+68+foot)/2
 local size=math.min(144,(h-238)*.5)
 local tint=on and c or p.muted
 d.symbol(k.."-symbol",center-size/2,cy-size/2-27,size,icon,tint,on and fill or p.soft)
 d.text(k.."-state",left,cy+size/2-18,w-56,60,state(it),36,on and c or p.fg,"center")
 if control then d.action("switch"..tag,x+6,y+6,w-12,foot-y-15,(on and "关闭" or "开启")..it.name) end
 d.line(k.."-rule",left,foot-4,w-56)
 if dim then
  local percent=it.brightness*100/255
  d.text(k.."-brightness",left+76,foot+6,w-208,36,"亮度   "..ui.pct(percent),18,p.fg,"center")
  d.meter(k.."-meter",left+76,foot+52,w-208,percent,c,10)
  for i,id in ipairs({"dim","raise"}) do
   local bx=i==1 and left or right-56
   d.box(k.."-step"..i,bx,foot+15,56,56,p.soft,16)
   d.icon(k.."-step-icon"..i,bx+15,foot+30,26,i==1 and "minus" or "plus",control and p.fg or p.muted)
   if control then d.action(id..tag,bx,foot+15,56,56,(i==1 and "调暗" or "调亮")..it.name) end
  end
 else
  d.text(k.."-hint",left,foot+17,w-56,48,pending and "正在确认设备状态" or not it.control and "只读传感器" or not control and "等待同步" or (on and "点按关闭" or "点按开启"),18,p.muted,"center")
 end
end
local function tile(d,ctx,a,it,n,x,y,w,h)
 local p=d.p;local k="device-"..n
 local live=it.available and not a.error and not a.stale and not a.offline
 local active=live and it.control and it.state=="on"
 local icon,kind,c,fill=device(it,p)
 if it.room and not (ctx.state or {}).room then kind=it.room.."  ·  "..kind end
 if it.readOnly then kind=kind.."  ·  只读" end
 local age=ui.age(it.changedAt and ctx.epochSeconds and ctx.epochSeconds-it.changedAt)
 if live and h>=363 and (it.control or (it.id or ""):sub(1,14)=="binary_sensor.") then
  return focusTile(d,it,k,"-"..n.."-"..(a.serial or 0),x,y,w,h,icon,kind,c,fill,age,it.control and not a.pending and a.serial~=nil,a.pending)
 end
 local spacious=h>=318;local wide=w>=430
 local inset=wide and 28 or 20
 local left=x+inset;local right=x+w-inset;local width=w-2*inset
 local head=y+(spacious and 29 or 19)
 d.box(k,x,y,w,h,p.panel,19)
 d.symbol(k.."-symbol",left,head,44,not live and "wifi-off" or icon,live and (active or not it.control) and c or p.muted,live and (active or not it.control) and fill or p.soft)
 d.text(k.."-name",left+56,head-4,width-56,32,it.name,wide and 23 or 21)
 d.text(k.."-kind",left+56,head+26,width-56,23,kind,15,p.muted)
 local ty=head+(spacious and 84 or 57)
 local control=live and it.control and not a.pending and a.serial~=nil
 local tag="-"..n.."-"..(a.serial or 0)
 local dimmer=active and it.dimmer
 local value=live and state(it) or it.available and "等待刷新" or "不可用"
 local valueSize=spacious and 40 or 28
 d.text(k.."-state",left,ty,width-(live and it.control and 86 or 0),spacious and 65 or 46,value,valueSize,not live and p.muted or active and c or p.fg)
 if live and it.control then
  local sy=ty+(spacious and 17 or 7)
  switched(d,k,right-60,sy,it,true,false)
  if control then d.action("switch"..tag,x,head-6,w,sy-head+55,(active and "关闭" or "开启")..it.name) end
 end
 local bottom=y+h-inset
 local extra=it.speed and "风速 "..ui.pct(it.speed) or it.humidity and "湿度 "..ui.pct(it.humidity) or it.target and string.format("设定 %.1f°",it.target)

 if not live then
  d.line(k.."-unavailable",left,bottom-47,width)
  d.text(k.."-reason",left,bottom-36,width,34,not it.available and "设备未响应" or "状态已过期，刷新后再试",16,p.muted)
 elseif it.control then
  if dimmer then
   local row=bottom-48
   local percent=it.brightness and it.brightness*100/255
   local mid=left+62
   d.text(k.."-brightness",mid,row-5,width-124,32,percent and ui.pct(percent) or "亮度",17,p.fg,"center")
   d.meter(k.."-meter",mid,row+33,width-124,percent,c)
   for i,id in ipairs({"dim","raise"}) do
    local endX=i==1 and left or right-48
    d.box(k.."-step"..i,endX,row,48,48,p.soft,14)
    d.icon(k.."-step-icon"..i,endX+13,row+13,22,i==1 and "minus" or "plus",control and p.fg or p.muted)
    if control then d.action(id..tag,endX,row,48,48,(i==1 and "调暗" or "调亮")..it.name) end
   end
  else
   d.line(k.."-rule",left,bottom-47,width)
   d.text(k.."-changed",left,bottom-36,width,34,a.pending and "正在确认设备状态" or not control and "等待同步" or extra or (d.high and age~="" and age.."切换" or (active and "点按关闭" or "点按开启")),16,p.muted)
  end
 else
  local start=ty+(spacious and 88 or 53)
  if d.low or not readings(d,k,it,left,start,width,bottom-start,c) then
   d.line(k.."-rule",left,bottom-47,width)
   d.text(k.."-changed",left,bottom-36,width,34,extra or age~="" and age.."变化" or (it.numeric and "等待下一次采样" or "只读状态"),16,p.muted)
  end
 end
 if d.high and h>390 then
  if it.control or not it.available then
   d.text(k.."-id",left,ty+93,width,34,it.id or "",18,p.muted)
   if dimmer and age~="" then d.text(k.."-changed",left,ty+132,width,32,age.."切换",16,p.muted) end
  end
 end
end
-- Devices keep their original array index for commands. Views only contain
-- indices, never copies that could silently target the first light in a room.
local function groups(items)
 local rooms,byName,favorites,all={},{},{},{};local on,named,available=0,0,0
 for i,it in ipairs(items) do
  local name=it.room or "未分房间";local r=byName[name]
  if not r then
   r={name=name,ids={},online=0,on=0,icons={}};rooms[#rooms+1]=r;byName[name]=r
  end
  r.ids[#r.ids+1]=i;all[i]=i
  if it.room then named=named+1 end
  if it.favorite then favorites[#favorites+1]=i end
  if it.available then
   r.online=r.online+1;available=available+1
   if powered(it) then r.on=r.on+1;on=on+1 end
   if it.class=="temperature" or it.unit=="°C" or it.unit=="℃" then r.temp=r.temp or it.display end
   if it.class=="humidity" then r.hum=r.hum or it.display end
  end
 end
 return rooms,byName,favorites,all,named,on,available
end
local function roomTile(d,items,r,id,x,y,w,h,stale)
 local p=d.p;local k="room-"..id;local live=not stale and r.online>0
 local warn=not live or r.online<#r.ids
 d.box(k,x,y,w,h,p.panel,18);d.action(k,x,y,w,h,r.name)
 x=x+20;w=w-40
 d.symbol(k.."-symbol",x,y+20,42,"house",live and p.good or p.muted,live and p.mint or p.soft)
 d.text(k.."-label",x+55,y+14,w-82,51,r.name,23)
 d.icon(k.."-enter",x+w-20,y+32,20,"chevron-right")
 local caption=stale and "等待刷新" or r.online.." / "..#r.ids.." 在线"
 d.text(k.."-subtitle",x,y+68,w*.59,30,caption,16,warn and p.warn or p.muted)
 if not stale then d.text(k.."-on",x+w*.58,y+68,w*.42,30,r.on.." 个开启",16,live and r.on>0 and p.good or p.muted,"right") end
 local expanded=h>335 and d.high
 local cy=expanded and y+137 or y+103+(h-173)/2
 if stale or d.low then
  d.text(k.."-count",x,y+103,w,h-118,#r.ids.." 个设备",22,p.muted)
  return
 end
 if expanded and not r.temp and not r.hum then
  local sensors,active=0,0
  for _,id in ipairs(r.ids) do
   local it=items[id]
   if (it.id or ""):sub(1,14)=="binary_sensor." or (it.id or ""):sub(1,7)=="sensor." then sensors=sensors+1 end
   if it.favorite then active=active+1 end
  end
  d.text(k.."-selected",x,cy-20,w*.55,40,"常用  "..active,19,p.fg)
  d.text(k.."-sensors",x+w*.55,cy-20,w*.45,40,"传感器  "..sensors,16,p.muted,"right")
 elseif r.temp or r.hum then
  d.text(k.."-temp",x,cy-21,w*.60,42,r.temp or r.hum,25,live and p.fg or p.muted)
  if r.temp and r.hum then d.text(k.."-hum",x+w*.6,cy-21,w*.4,42,r.hum,21,live and p.info or p.muted,"right") end
 else
  local sample=items[r.ids[1]]
  for _,i in ipairs(r.ids) do if items[i].available and items[i].state=="on" then sample=items[i];break end end
  d.text(k.."-main",x,cy-19,w*.6,38,sample.name,18)
  d.text(k.."-reading",x+w*.62,cy-19,w*.38,38,state(sample),17,p.muted,"right")
 end
 if expanded then
  local area=h-249;local n=math.min(#r.ids,math.floor(area/45),8)
  local rh=area/math.max(n,1)
  for j=1,n do
   local item=items[r.ids[j]];local row=y+177+(j-1)*rh;local child=k.."-dev-"..j
   local icon,_,col=device(item,p);local fg=live and item.available and col or p.muted
   d.line(child.."-row",x,row,w)
   d.icon(child.."-icon",x,row+rh*.5-11,22,icon,fg)
   d.text(child.."-name",x+34,row,w*.59-34,rh,item.name,18)
   d.text(child.."-state",x+w*.6,row,w*.4,rh,state(item),17,fg,"right")
  end
  d.line(k.."-rule",x,y+h-61,w)
  d.text(k.."-all",x,y+h-55,w,48,"查看房间  ·  "..#r.ids.." 个设备",16,p.muted)
  return
 end
 d.line(k.."-rule",x,y+h-61,w)
 for i=1,math.min(d.high and 5 or 3,#r.ids) do
  local item=items[r.ids[i]];local icon,_,col=device(item,p)
  d.icon(k.."-item-"..i,x+(i-1)*36,y+h-41,21,icon,live and item.available and (not item.control or item.state=="on") and col or p.muted)
 end
 local shown=d.high and 5 or 3
 if #r.ids>shown then d.text(k.."-more",x+w-60,y+h-52,60,42,"+"..(#r.ids-shown),17,p.muted,"right") end
end
local function render(ctx)
 local d=ui.new(ctx);local p,w,h=d.p,d.w,d.h;local st=ctx.state or {}
 local a=ctx.link or {};local items=a.items or {};local n=#items
 local rooms,map,favorites,all,named,on,available=groups(items)
 local selected=map[st.room or ""];local tab=ui.limit(st.tab or (named>0 and 1 or 3),3)
 local status=a.error or (a.offline and "离线") or (a.stale and "等待更新") or a.message or (a.pending and "正在确认设备状态")
 local summary=n==0 and "未添加" or on.." 个开启   ·   "..available.." / "..n.." 在线"
 if d.small and DSC then return adaptive(ctx,a,items,status or summary,available,p) end
 local mode=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed";d.low=mode=="compact";d.high=mode=="detailed"
 local confirm=a.confirm and not d.small
 if confirm then status="确认操作" end
 d.title(selected and not d.small and not confirm and selected.name or "智能家居",status or summary,(a.error or a.stale) and p.warn or p.muted,n>0 and not confirm,"house",selected and not confirm and "rooms" or nil)
 if n==0 then return d.empty("选择常用设备","在 DSC 的卡片服务中连接 Home Assistant") end
 if d.small then
  local picks={}
  for pass=1,2 do for _,v in ipairs(items) do if #picks<4 and (not not v.favorite)==(pass==1) then picks[#picks+1]=v end end end
  return preview(d,a,picks)
 end
 if confirm then return confirmation(d,a.confirm) end
 local district=not selected and tab==1
 local list=selected and selected.ids or district and rooms or tab==2 and favorites or all
 local pages=math.ceil(#list/6);local page=ui.limit(st.page,pages)
 local sub=selected and "房间设备" or district and "我的房间" or tab==2 and "常用设备" or "全部设备"
 if not selected then d.tabs({"房间","常用","全部设备"},tab) end
 if #list==0 then return d.empty("没有常用设备","在 DSC 中点亮设备旁的星标","star") end
 d.text("group-heading",28,76,w-324,46,sub.."   "..#list,20)
 local scrolling=pages>1 and d.canScroll
 if pages>1 and not scrolling then d.pager(page,pages,76)
 elseif d.high and not a.error then d.text("sample-age",w-304,76,276,46,ui.status(a),16,p.muted,"right") end
 if scrolling then
  local cols=d.portrait and 2 or 3;local gap=14;local pitch=d.portrait and 276 or 254
  local width=(w-56-gap*(cols-1))/cols
  local key="home-"..tab
  if selected then for idx,r in ipairs(rooms) do if r==selected then key="room-"..idx end end end
  local first,last,y=d.window(key,136,h-136-(selected and 28 or 88),math.ceil(#list/cols),pitch,gap,d.portrait and 5 or 4)
  for row=first,last do
   for col=1,cols do
    local idx=(row-1)*cols+col;local ref=list[idx];local x=28+(col-1)*(width+gap)
    if ref and district then roomTile(d,items,ref,idx,x,y,width,pitch-gap,a.error or a.stale or a.offline)
    elseif ref then tile(d,ctx,a,items[ref],ref,x,y,width,pitch-gap) end
   end
   y=y+pitch
  end
  d.endWindow();return d.finish()
 end
 local offset=(page-1)*6;local count=math.min(#list-offset,6)
 local cols=d.portrait and (count<=2 and 1 or 2) or count==1 and 1 or count<=4 and 2 or 3
 local rows=math.ceil(count/cols);local gap=14
 local height=(h-136-(selected and 28 or 88)-(rows-1)*gap)/rows
 for i=1,count do
  local row=math.floor((i-1)/cols);local column=(i-1)%cols
  local countInRow=math.min(cols,count-row*cols)
  local width=(w-56-gap*(countInRow-1))/countInRow
  local x=28+column*(width+gap);local y=136+row*(height+gap)
  local ref=list[offset+i]
  if district then roomTile(d,items,ref,offset+i,x,y,width,height,a.error or a.stale or a.offline)
  else tile(d,ctx,a,items[ref],ref,x,y,width,height) end
 end
 return d.finish()
end
local function event(ctx,e)
 if e.type~="action" then return end
 local id=e.id or "";local st=ctx.state or {};local tab=id:sub(1,4)=="tab-" and tonumber(id:sub(5))
 if tab then return {tab=tab,page=1} end
 local index=id:sub(1,5)=="room-" and tonumber(id:sub(6))
 if index then
  local rooms=groups((ctx.link or {}).items or {});local r=rooms[index]
  if r then return {tab=1,room=r.name,parent=st.page or 1,page=1} end
 elseif id=="rooms" then return {tab=1,page=st.parent or 1}
 elseif id=="page-next" or id=="page-prev" then
  return {tab=st.tab,room=st.room,parent=st.parent,page=math.max(1,(st.page or 1)+(id=="page-next" and 1 or -1))}
 end
end
local entry={render=render,on_event=event}
if DSC then return DSC.bind("smart-home",entry) end
return entry
