-- DSC scene helpers for both sandbox hosts. All coordinates are in actual surface pixels.
local K={}
local light={fg="#202124",sub="#575C61",muted="#696E74",line="#D9DCE0",panel="#FFFFFF",good="#28745D",warn="#9C5909",bad="#B63A39",blue="#316FB6",teal="#167861",purple="#7352B0",amber="#9C5909",rose="#AE455F",slate="#536573"}
local dark={fg="#F4F4F5",sub="#C1C3C8",muted="#A4A7AE",line="#414246",panel="#232325",good="#94D4B7",warn="#F0BE70",bad="#FF9992",blue="#87BBFF",teal="#67D8BE",purple="#C3A4FF",amber="#F0BE70",rose="#F296B1",slate="#B8C6D8"}
local function num(x) return type(x)=="number" and x==x and math.abs(x)<1e30 end
local function clamp(x,a,b) return math.max(a,math.min(b,x)) end
K.number=num
function K.density(c)
 local mode=(c.settings or {}).dscDensity
 if mode=="compact" or mode=="standard" then return mode end
 return "detailed"
end
function K.layout(c)
 local w,h=math.max(1,c.width),math.max(1,c.height)
 local asp=w/h
 local shape=asp>=2.65 and "wide" or asp<=.79 and "tall" or asp<1.42 and "square" or "regular"
 local scale=math.min(w/471,h/245)
 return {w=w,h=h,shape=shape,aspect=asp,scale=scale,density=K.density(c),palette=c.theme=="light" and light or dark}
end
local labels={loading="加载中",ready="正常",cached="缓存",stale="已过期",offline="离线",error="异常",unconfigured="未配置"}
function K.status(feed)
 feed=feed or {}
 local v=feed.status
 if not labels[v] then
  if feed.error and feed.error~="" and feed.error~=0 then v="error"
  elseif feed.configured==false then v="unconfigured"
  elseif feed.offline or feed.online==false then v="offline"
  elseif feed.stale or (num(feed.age) and num(feed.ttl) and feed.age>=feed.ttl) then v="stale"
  elseif feed.cached then v="cached"
  elseif feed.loading or (feed.pending and feed.pending~=0) then v="loading"
  else v="ready" end
 end
 return v,labels[v]
end
function K.ink(c,default)
 local p=c.theme=="light" and light or dark
 return p[(c.settings or {}).dscAccent] or default or p.blue
end
function K.field(c,i) return (c.settings or {})["dscField"..i]~=false end
function K.metricInk(c,i)
 if not i then return nil end -- dashboards saved before per-metric accents
 local palette=c.theme=="light" and light or dark
 return palette[(c.settings or {})["dscAccent"..i]]
end
-- Only literal string searches are available in both Lua sandboxes. Retain
-- newly added fields and ignore duplicate, unknown or stale persisted keys.
function K.order(c,defaults)
 local order=(c.settings or {}).dscOrder
 if type(order)~="string" or order=="" or #order>128 then return defaults end
 local allowed,out={},{}
 for _,id in ipairs(defaults) do allowed[id]=true end
 local start=1
 while start<=#order do
  local stop=order:find(",",start,true) or #order+1
  local id=tonumber(order:sub(start,stop-1))
  if allowed[id] then out[#out+1]=id;allowed[id]=nil end
  start=stop+1
 end
 for _,id in ipairs(defaults) do if allowed[id] then out[#out+1]=id end end
 return out
end
function K.ordered(c,items,defaults)
 local out={}
 for _,i in ipairs(K.order(c,defaults)) do
  if items[i] and K.field(c,i) then out[#out+1]=items[i] end
 end
 return out
end
function K.opted(c)
 local s=c.settings or {}
 return K.density(c)~="standard" or s.dscField1==false or s.dscField2==false or s.dscField3==false
  or s.dscField4==false or s.dscField5==false or (s.dscChart and s.dscChart~="auto")
end
-- A chart gap is a missing sample, not a zero. Keep the original abscissas across segments.
function K.trend(push,id,x,y,w,h,series,color,opts)
 local o=opts or {};local n=o.count or #series
 if n<2 or w<=0 or h<=0 then return end
 local lo,hi,any=math.huge,-math.huge,false
 for i=1,n do local v=series[i];if num(v) then any=true;lo=math.min(lo,v);hi=math.max(hi,v) end end
 if not any then return end
 lo=o.min or lo;hi=o.max or hi
 if hi<=lo then lo=lo-1;hi=lo+2 end
 -- Walk back from the newest observation; old gaps must never crowd out the live tail.
 local first,groups,nextX=n,0,nil
 local limit=math.max(1,math.floor(o.limit or 6))
 for i=n,1,-1 do
  local t=o.x and o.x[i] or (i-1)/(n-1)
  if num(t) and num(series[i]) then
   t=clamp(t,0,1)
   if not nextX or nextX<=t or (o.gap and nextX-t>o.gap) then groups=groups+1 end
   if groups>limit then break end
   first=i;nextX=t
  else nextX=nil end
 end
 local values,xs={},{};local segments=0
 local normalized=lo< -8192 or hi>8192
 local axisLow,axisHigh=normalized and 0 or lo,normalized and 100 or hi
 local function flush()
  if #values>0 and segments<limit then
   segments=segments+1
   local key=o.indexed and (id.."-"..segments) or (segments==1 and id or id.."-gap"..segments)
   if #values==1 then
    local a=math.min(o.stroke or 3,w,h)
    push({id=key,type="rect",x=x+(w-a)*xs[1],y=y+(h-a)*(1-clamp((values[1]-axisLow)/(axisHigh-axisLow),0,1)),width=a,height=a,radius=a/2,color=color})
   else
    push({id=key,type="sparkline",x=x,y=y,width=w,height=h,values=values,xValues=xs,rangeMin=axisLow,rangeMax=axisHigh,color=color,background=o.fill and color or nil,strokeWidth=o.stroke or 2})
   end
  end
  values,xs={},{}
 end
 for i=first,n do
  local t=o.x and o.x[i] or (i-1)/(n-1)
  if not num(series[i]) or not num(t) then flush()
  else
   t=clamp(t,0,1)
   if #xs>0 and (t<=xs[#xs] or (o.gap and t-xs[#xs]>o.gap)) then flush() end
   values[#values+1],xs[#xs+1]=normalized and 100*clamp((series[i]-lo)/(hi-lo),0,1) or series[i],t
  end
 end
 flush()
end
function K.bars(push,id,x,y,w,h,values,color,r)
 if #values>0 and w>0 and h>0 then push({type="bars",id=id,x=x,y=y,width=w,height=h,values=values,color=color,radius=r or 2}) end
end
function K.ring(push,id,x,y,size,fraction,ink,base,stroke)
 if not num(fraction) or size<=0 then return end
 push({type="progress",variant="ring",id=id,x=x,y=y,width=size,height=size,value=clamp(fraction,0,1),color=ink,background=base,strokeWidth=clamp(stroke or size*.09,1,size/2)})
end
-- One scale for both axes; lay content out in the remaining space instead of distorting a template.
function K.canvas(c)
 local t=K.layout(c);local u=t.scale;local p=t.palette
 local scene={width=c.width,height=c.height,background=p.panel,nodes={},actions={}}
 local d={p=p,w=c.width/u,h=c.height/u,scale=u,scene=scene,ink=K.ink(c),
   low=t.density=="compact",high=t.density=="detailed",wide=t.shape=="wide",tall=t.shape=="tall",square=t.shape=="square"}
 function d.put(n)
  n.x,n.y,n.width,n.height=n.x*u,n.y*u,n.width*u,n.height*u
  for _,k in ipairs({"fontSize","strokeWidth","radius"}) do if n[k] then n[k]=n[k]*u end end
  scene.nodes[#scene.nodes+1]=n
 end
 function d.txt(id,x,y,w,h,value,size,col,align)
  if w<=0 or h<=0 then return end
  local text=tostring(value or "—");local len=0;local last
  for b,cp in utf8.codes(text) do
   if cp==10 or cp==13 then last=b;break end
   len=len+(cp<128 and (cp==32 and .32 or .61) or 1)
   if len*size>w+.4 then last=b;break end
  end
  if last then
   local i=utf8.offset(text,-1,last) or 1
   if i>1 then i=utf8.offset(text,-1,i) or 1 end
   text=text:sub(1,i-1).."…"
  end
  d.put({type="text",id=id,x=x,y=y,width=w,height=h,text=text,fontSize=size,color=col or p.fg,align=align or "left"})
 end
 function d.box(id,x,y,w,h,col,r,move)
  d.put({type="rect",id=id,x=x,y=y,width=w,height=h,color=col or p.line,radius=r or 0,motion=move})
 end
 function d.icon(id,x,y,a,name,col)
  d.put({type="icon",id=id,x=x,y=y,width=a,height=a,color=col or p.sub,icon=name})
 end
 function d.meter(id,x,y,w,f,col,h)
  if not num(f) then return end
  h=h or 5
  d.put({type="progress",id=id,x=x,y=y,width=w,height=h,value=clamp(f,0,1),color=col or d.ink,background=p.line,radius=h/2})
 end
 function d.metric(id,x,y,w,h,value,unit,size,col)
  local text=tostring(value or "—")
  if not unit or unit=="" or text=="—" then d.txt(id,x,y,w,h,text,size,col);return end
  local small=math.floor(size*.58+.5);local em=0
  for _,cp in utf8.codes(unit) do em=em+(cp<128 and .66 or 1) end
  local reserve=math.ceil(math.max(small*1.15,em*small+1))
  local slots=(unit=="%" or unit=="°C") and 3 or (unit:find("/s",1,true) and 4 or 5)
  local left=math.min(w-reserve-3,math.ceil(size*.62*slots))
  local digits=math.min(size,left/(.62*math.max(utf8.len(text),1)))
  d.txt(id,x,y,left,h,text,digits,col,"right")
  d.txt(id.."-unit",x+left+3,y+size*.12,w-left-3,h,unit,small,col or p.sub)
 end
 function d.caption(normal)
  if not c.dscStatus or c.dscStatus=="ready" then
   if c.data and c.data.demo then return "示例数据",p.muted end
   return normal or "",p.sub
  end
  return c.dscCaption,c.dscStatus=="error" and p.bad or p.warn
 end
 function d.ring(id,x,y,a,f,col,stroke) K.ring(d.put,id,x,y,a,f,col or d.ink,p.line,stroke) end
 function d.rule(y) d.box("separator-"..math.floor(y),20,y,d.w-40,1,p.line) end
 function d.head(icon,title,caption,ink)
  if icon then d.icon("card-mark",20,18,20,icon,d.ink) end
  d.txt("card-title",icon and 48 or 20,12,d.w-244,32,title,20)
  d.txt("card-status",d.w-198,15,178,26,caption or "",15,ink or p.sub,"right")
 end
 function d.pair(id,y,k,v,col)
  d.txt(id.."-key",20,y,d.w*.47,30,k,17,p.sub)
  d.txt(id.."-value",d.w*.5,y-2,d.w*.5-20,32,v,19,col,"right")
 end
 return d
end

local function feed_for(id,c)
 local data=c.data or {}
 if id=="ai-usage" then
  local u=data.usage or {}
  return {status=u.freshness,configured=u.freshness~="unconfigured",loading=not u.collectedAt or u.coverage=="unknown",error=u.error}
 elseif id=="weather" then
  local v=c.weather or {};local pending=v.pending==true or (num(v.pending) and v.pending>0)
  return {configured=v.data~=nil or pending or v.configured==true,stale=v.stale,cached=v.cached or (v.data and pending),loading=pending,offline=v.offline,error=v.error}
 elseif id=="pc-monitor" then
  local v=c.computer or {};local a=v.sampleAgeMs or {}
  return {offline=not (num(v.cpuPercent) or num(v.memoryTotalMiB) or num(v.gpuPercent) or num(v.rxBps) or num(v.txBps)),age=v.receivedAgeMs or a[#a],ttl=7000,cached=v.cached,error=v.error}
 elseif id=="clock" then
  local v=c.clock or {};return {loading=not (v.now or c.now),stale=v.clockValid==false,error=v.error}
 elseif id=="notes" then
  local v=c.notes or {};return {loading=v.notes==nil,cached=v.cached,error=v.error}
 elseif id=="calendar" then
  return {loading=type(c.now)~="string" or #c.now<10}
 elseif id=="music" then
  local m=c.music or {}
  return {offline=m.remote and not m.connected,loading=m.buffering or m.searching or (not m.remote and not m.online and m.scanned==false and not m.playing),error=m.error}
 elseif id=="pocket" then
  -- The library itself is available even before the first game was played.
  return {}
 elseif id=="github" or id=="smart-home" then
  local v=c.link or {};local rows=v.items or {}
  local configured=(id=="github" and type(v.login)=="string" and v.login~="") or (id=="smart-home" and #rows>0)
  local live=false
  if id=="smart-home" then for _,a in ipairs(rows) do live=live or a.available==true end end
  local waiting=v.loading and not v.age
  return {configured=configured or waiting==true,offline=v.offline or (id=="smart-home" and #rows>0 and v.age and not live and not v.stale),
          stale=v.stale,cached=v.cached,loading=waiting,error=v.error}
 elseif id=="servers" then
  local v=c.link or {};local rows=v.items or {};local live,old,failed,offline=false,false,false,false
  for _,host in ipairs(rows) do
   local problem=host.error and host.error~=""
   failed=failed or problem;old=old or host.stale;offline=offline or host.offline
   live=live or (num(host.age) and not host.stale and not problem and not host.offline)
  end
  -- A partial outage is reported on the affected host, not as a fleet outage.
  return {configured=#rows>0 or v.loading==true,offline=v.offline or (not live and offline),stale=not live and old,
          loading=not live and #rows>0,error=(not live and failed) or v.error}
 elseif id=="smart-slot" then
  local v=c.link or {}
  return {loading=v.waiting,stale=v.stale,cached=v.cached,offline=v.offline,error=(num(v.alerts) and v.alerts>0) or v.error}
 elseif id=="printers" then
  local v=c.printers or {};local count,any,old,problem=0,false,false,false
  local function inspect(list)
   for _,it in ipairs(list or {}) do
    count=count+1
    local s=it.status or {};local live=s.connection=="online" and not s.stale
    any=any or live;old=old or s.stale
    problem=problem or (live and (s.state=="failed" or s.state=="error"))
   end
  end
  inspect(v.printers);if v.cloud and v.cloud.loggedIn then inspect(v.cloud.devices) end
  return {configured=count>0 or v.scanning==true,loading=v.scanning and count==0,offline=count>0 and not any and not old,stale=not any and old,error=v.available==false or problem or v.error}
 else
  local v=data.system or {};return {loading=not (v.cpuPercent or v.uptimeSeconds or v.displayWidth or v.memoryTotalMb),stale=v.stale,error=v.error}
 end
end
-- Keep warning text, state badges and primary action contrast independent of
-- the user's accent. Detail screens retain their complete set of controls.
local detailAccent={printers="fleet-title",notes="detail-title",calendar="heading",github="handle",
 ["smart-home"]="group-heading",["smart-slot"]="current-title",music="song",pocket="pocket-pad",
 system="current",["pc-monitor"]="value-cpu",weather="graph1"}
function K.bind(id,card)
 local draw=card.render
 function card.render(c)
  local feed=feed_for(id,c);local input=c.data and c.data.cardStatus
  if type(input)=="table" and labels[input[id]] then feed.status=input[id] end
  c.dscStatus,c.dscCaption=K.status(feed)
  local scene=draw(c)
  scene.dataStatus=scene.dataStatus or c.dscStatus
  -- Surface status in the existing caption slot. Do not cover user controls or
  -- change the position of a chart when a feed changes from live to cached.
  if scene.dataStatus~="ready" then
   local normal=labels[scene.dataStatus]
   local palette=c.theme=="light" and light or dark
   local small=c.surface=="preview" or (not c.surface and not c.focused)
   -- Honour per-card overrides in the normal caption; keep local error
   -- explanations, active alerts and two-step control confirmations intact.
   local supplied=type(input)=="table" and labels[input[id]]~=nil
   local linked=id=="github" or id=="servers" or id=="smart-slot" or id=="smart-home"
   local summary=supplied or scene.dataStatus=="cached" or scene.dataStatus=="stale"
   for _,n in ipairs(scene.nodes or {}) do
    local key=n.id
    local replace=summary and (
     (linked and key=="status" and not (id=="smart-home" and (c.link or {}).confirm)) or
     (id=="music" and (key=="playing" or key=="status")) or
     (id=="smart-slot" and key=="mode" and not ((c.link or {}).alerts and (c.link or {}).alerts>0)) or
     (id=="calendar" and (key=="header-date" or key=="month")) or
     (id=="pocket" and key=="kicker"))
    if n.type=="text" and (replace or key=="card-status" or key=="stamp" or key=="pc-status" or key=="usage-status" or key=="clock-quality" or
      (small and (key=="zone" or key=="preview-count" or key=="preview-total" or key=="notes-count"))) then
     local age=scene.dataStatus=="stale" or scene.dataStatus=="cached"
     local keep=(key=="stamp" or key=="usage-status") and age and type(n.text)=="string" and n.text:find(":",1,true)
     keep=keep and keep>=3 and n.text:sub(keep-2,keep+2)
     if not (id=="printers" and n.text:find("台异常",1,true)) then n.text=keep and (normal.."  "..keep) or normal end
     n.color=scene.dataStatus=="error" and palette.bad or age and palette.warn or palette.sub
     break
    end
   end
  end
  local settings=c.settings or {}
  local accent,chart=settings.dscAccent,settings.dscChart
  if chart=="area" or chart=="line" then
   for _,n in ipairs(scene.nodes or {}) do
    if n.type=="sparkline" and n.id~="m11-arc" then n.background=chart=="area" and n.color or nil end
   end
  end
  if accent and accent~="auto" then
   local small=c.surface=="preview" or (not c.surface and not c.focused)
   for _,n in ipairs(scene.nodes or {}) do
    local key=n.id or ""
    if (not small and key==detailAccent[id])
     or (small and ((id=="smart-slot" and key=="source") or (id=="calendar" and key=="date") or (id=="music" and (key=="note" or key=="song")) or (id=="pocket" and key=="pocket-pad")))
     or (n.type=="icon" and (key=="pin" or key=="card-mark" or key=="preview-icon" or key=="card-icon"))
     or (n.type=="bars" and id=="ai-usage") or (n.type=="sparkline" and not small and id~="servers" and id~="pc-monitor" and (key:find("cpu",1,true) or key:find("temp-plot",1,true)))
     or (n.type=="text" and (key=="time" or key=="usage-total" or key=="card-title" or key=="preview-title" or key=="temperature" or key=="notes-title" or key=="pc-title")) then
     if n.background==n.color then n.background=K.ink(c) end
     n.color=K.ink(c)
    end
   end
  end
  return scene
 end
 return card
end

function K.adapt(c,ratio)
 if K.opted(c) then return true end
 local s=c.settings or {}
 return math.abs(c.width/c.height-(ratio or 548/322))>.04 or (s.dscAccent and s.dscAccent~="auto")
end

-- A dashboard keeps the main trace continuous in time and reallocates space after hiding metrics.
function K.dashboard(c,icon,title,caption,items,foot,extra,rateLine,online)
 local d=K.canvas(c);local p=d.p;local w,h=d.w,d.h
 d.head(icon,title,d.caption(caption))
 if #items==0 then
  if online then
   d.txt("no-metrics",18,h*.45-15,w-36,42,foot or extra or "未选择指标",25,p.fg,"center")
   if foot and extra then d.txt("extra",20,h*.45+30,w-40,32,extra,17,p.sub,"center") end
   return d.scene
  end
  d.txt("offline",18,h*.45-15,w-36,42,"等待电脑连接",27,p.fg,"center")
  d.txt("connect",18,h*.45+31,w-36,30,"打开电脑端 DSC 即可同步",16,p.muted,"center")
  return d.scene
 end
 local function trend(t,x,y,ww,hh,lim)
  if ww<=0 or hh<=0 then return end
  local series=t.series or {}
  if #series>1 then
   K.trend(d.put,t.historyKey or ("plot-"..t.key),x,y,ww,hh,series,t.ink,{indexed=t.historyKey~=nil,x=t.xs,min=t.lo or 0,max=t.hi or 100,gap=t.gap,fill=true,stroke=2.3,limit=lim})
  elseif t.historyKey then
   d.txt(t.historyKey.."-empty",x,y+hh/2-12,ww,24,#series==0 and "等待采样" or "正在采集趋势",math.min(17,ww/6),p.muted,"center")
  elseif t.ratio then d.meter("bar-"..t.key,x,y+hh/2-3,ww,t.ratio,t.ink,6) end
 end
 local main=items[1];main.ink=d.ink
 for _,t in ipairs(items) do
  t.custom=K.metricInk(c,t.field)
  t.ink=t.custom or t.ink
 end
 local showExtra=rateLine or (d.high or (h>356 and not d.low)) and extra
 local rateDetails=rateLine and d.high and extra
 local bottom=h-15
 if rateDetails then
  bottom=bottom-27
  d.txt("extra",20,bottom,w-40,27,"已用内存   "..extra,15,p.sub)
 end
 if foot or showExtra then
  bottom=bottom-30
  if foot then d.txt("uptime",20,bottom,showExtra and (w-40)*.44 or w-40,29,foot,15,p.sub) end
  if rateLine then
   local step=math.min(115,w*.26)
   for i,key in ipairs({"rx","tx"}) do
    local left=w-20-(3-i)*step
    local tint=K.metricInk(c,3) or p.sub
    d.txt("prefix-"..key,left,bottom,18,27,i==1 and "↓" or "↑",15,tint)
    d.txt("value-"..key,left+18,bottom,step-20,27,rateLine[i],15,tint)
   end
  elseif showExtra then d.txt("extra",foot and w*.45 or 20,bottom,foot and w*.55-20 or w-40,29,showExtra,15,p.sub,foot and "right" or "left") end
 end
 local n=#items;local col=(w-40)/n
 if h>=340 and n>1 and not d.low then
  local line=(bottom-53)/n
  for i,t in ipairs(items) do
   local y=53+(i-1)*line
   if i>1 then d.rule(y) end
   d.txt("key-"..t.key,20,y+line*.5-32,146,26,t.title,17,p.sub)
   d.metric("value-"..t.key,18,y+line*.5-7,150,42,t.value,t.unit,31,t.custom)
   local showPeak=d.high and line>=120 and t.peakLabel and #(t.series or {})>1
   if showPeak then
    d.txt("range-"..t.key,181,y+line*.09,w-203,23,(t.label or "近 60 秒").."  ·  峰值 "..t.peakLabel,15,p.sub,"right")
    trend(t,181,y+line*.09+29,w-203,line*.78-29,3)
   else
    trend(t,181,y+line*.15,w-203,line*.70,3)
   end
  end
 elseif (d.wide and not d.low) or ((d.high or rateLine) and n<=3 and col>=139) then
  for i,t in ipairs(items) do
   local x=20+col*(i-1);local ww=col-14
   d.txt("key-"..t.key,x,54,ww,26,t.title,17,p.sub)
   d.metric("value-"..t.key,x,80,ww,48,t.value,t.unit,math.min(38,ww*.286),t.custom)
   if i>1 then d.box("divider-"..i,x-10,63,1,bottom-74,p.line) end
   trend(t,x,140,ww,bottom-142,3)
  end
 else
  local txtSize=math.min(d.low and 48 or 38,col*.276)
  local top=d.low and math.max(56,(bottom-60)*.41) or 56
  for i,t in ipairs(items) do
   local x=20+col*(i-1)
   d.txt("key-"..t.key,x,top,col-6,25,t.title,16,p.sub)
   d.metric("value-"..t.key,x,top+24,col-6,txtSize+13,t.value,t.unit,txtSize,t.custom)
  end
  if not d.low then
   local y=top+txtSize+50
   if bottom-y>80 then
    d.txt("trend-label",20,y,w-40,23,main.title.." · "..(main.label or "最近 60 秒"),15,p.sub);y=y+31
   end
   trend(main,20,y,w-40,bottom-y,6)
  end
 end
 return d.scene
end
return K
