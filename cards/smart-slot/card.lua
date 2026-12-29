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
register = nil
-- card.lua
local ui=require("ui")
local names={printers="3D 打印",servers="主机告警",timer="定时器",music="正在播放",github="GitHub 动态",clock="时钟"}
local icons={printers="printer-3d",servers="server",timer="timer",music="music",github="github",clock="clock"}
local function style(it,p)
 local k=it.key;local icon=icons[k] or "layers"
 if it.alert then return icon,p.bad,p.rose end
 if k=="github" or k=="music" then return icon,p.violet,p.iris end
 if k=="timer" then return icon,p.warn,p.gold end
 if k=="clock" or k=="servers" then return icon,p.info,p.sky end
 return icon,p.good,p.mint
end
local function duration(s)
 if not s then return "—" end
 s=math.floor(s)
 if s>=3600 then return string.format("%d:%02d:%02d",math.floor(s/3600),math.floor(s/60)%60,s%60) end
 return string.format("%02d:%02d",math.floor(s/60),s%60)
end
local function details(it,a,ctx)
 local data={};local fraction=it.progress
 local function add(k,v)
  if v and v~="" then data[#data+1]={k,v} end
 end
 if it.key=="printers" then
  add("任务",it.job)
  add("剩余时间",it.remainingSeconds and ui.elapsed(it.remainingSeconds))
  add("当前层",it.currentLayer and it.totalLayers and it.currentLayer.." / "..it.totalLayers)
  if it.bed and it.nozzle then add("喷头 / 热床",string.format("%.0f°C  /  %.0f°C",it.nozzle,it.bed)) end
 elseif it.key=="music" or it.key=="timer" then
  add(it.key=="timer" and "计时长度" or "歌曲时长",it.durationSeconds and duration(it.durationSeconds))
  add("已播放",it.positionSeconds and duration(it.positionSeconds))
  add("已计时",it.durationSeconds and it.remainingSeconds and duration(it.durationSeconds-it.remainingSeconds))
  add("剩余时间",it.durationSeconds and it.positionSeconds and duration(math.max(0,it.durationSeconds-it.positionSeconds)))
 elseif it.key=="github" then
  add("内容",it.subject)
  add("活动时间",ui.age(ctx.epochSeconds and it.time and ctx.epochSeconds-it.time))
 elseif it.key=="servers" then
  add("告警类型",it.progress and "资源占用过高" or "主机连接异常")
  add("受影响主机",it.affected and it.affected.." 台")
  add("连接方式",it.via)
  if it.cpu then add("处理器",ui.pct(it.cpu)) end
 elseif it.key=="clock" then
  local t=it.value or "";local hh=tonumber(t:sub(1,2));local mm=tonumber(t:sub(4,5))
  if hh and mm then
   local minutes=hh*60+mm;fraction=minutes/14.4
   add("今日已过",ui.pct(fraction))
   add("今日剩余",math.floor((1440-minutes)/60).." 小时 "..(1440-minutes)%60 .." 分")
  end
 end
 if #data<3 and a.hold and not a.pinned then add("最短停留",a.hold<60 and a.hold.." 秒" or math.floor(a.hold/60).." 分钟") end
 if #data<3 and a.sources then add("已选来源",#a.sources.." 个") end
 return data,fraction
end
local function sources(a,items,omit)
 local rows,live={},{}
 for _,it in ipairs(items) do
  live[it.key]=true
  if it.key~=omit then rows[#rows+1]=it end
 end
 for _,key in ipairs(a.sources or {}) do
  if not live[key] then
   local reason=a.pin==key and "等待固定来源" or (a.inactive or {})[key] or "暂无活动"
   rows[#rows+1]={key=key,title=names[key] or key,value=reason,idle=true}
  end
 end
 return rows,#items-(live.clock and 1 or 0)
end
local function adaptive(ctx,a,it,items,p)
 local d=DSC.canvas(ctx);local w,h=d.w,d.h
 local icon,c=style(it,p);local data,percent=details(it,a,ctx)
 local alerts=(a.alerts or 0)>0 and a.alerts.." 条异常" or it.alert and "需要关注"
 local mode=a.waiting and "等待固定项" or a.pinned and "已固定" or "自动"
 d.icon("mark",20,17,23,icon,c)
 d.txt("source",53,12,w-248,34,it.title,20)
 d.txt("mode",w-193,13,173,32,alerts and alerts.." · "..mode or mode,16,alerts and p.bad or p.muted,"right")
 local queue=d.high and DSC.field(ctx,3)
 local split=d.wide and queue;local width=split and w*.54-40 or w-40
 if not DSC.field(ctx,1) then data={} end
 local top=(d.low or d.tall or split) and math.max(56,(h-115)*.5) or 51
 if d.tall and not d.low then top=95 end
 local value=it.value or "";local big=it.key=="music" or #value>14
 local size=big and 30 or #value>=8 and 41 or 50
 local extra=not d.low and not big and data[1]
 local detail=it.remainingSeconds and it.key=="printers" and "剩余 "..duration(it.remainingSeconds) or extra and extra[1].."  "..extra[2]
 local side=detail and extra and utf8.len(value)*size*.69<width*.58 and not d.tall
 d.txt("value",20,top,side and width*.60 or width,63,value,size,it.alert and c or p.fg)
 if side then d.txt("main-detail",20+width*.60,top+9,width*.40,45,detail,17,p.muted,"right") end
 d.txt("label",20,top+64,width,32,it.line,18,p.muted)
 if d.low then return d.scene end
 if percent and DSC.field(ctx,2) then d.meter("progress",20,top+108,width,percent/100,c,8) end
 if d.tall then
  local count=math.min(#data,d.high and 4 or 2)
  for i=1,count do d.pair("detail-"..i,top+152+(i-1)*49,data[i][1],data[i][2]) end
 end
 if queue then
  local queued={}
  if d.tall then queued=sources(a,items,it.key)
  else
   for _,v in ipairs(items) do
    if v.key~=it.key and v.key~="clock" then queued[#queued+1]=v end
   end
  end
  local x=split and w*.54+20 or 20;local right=w-x-20
  local y=split and 57 or d.tall and math.min(h-75,top+179+math.min(4,#data)*49) or h-61
  if split then d.box("rule",x-20,52,1,h-72,p.line) else d.rule(y-5) end
  if d.tall and #queued>0 and h-y>=100 then
   d.txt("queue-title",x,y+10,right,28,"其他来源",17,p.muted)
   y=y+40
  end
  local rows=math.min(#queued,math.max(1,math.floor((h-y)/55)))
  local step=d.tall and math.min(73,(h-y)/math.max(rows,1)) or 55
  for i=1,rows do
   local nextItem=queued[i];local nextIcon,tint=style(nextItem,p)
   local k=i==1 and "" or "-"..i;local yy=y+(i-1)*step+step*.5-11
   local more=i==rows and #queued>rows
   d.icon("next-icon"..k,x,yy,21,nextIcon,nextItem.idle and p.muted or tint)
   d.txt("queued"..k,x+33,yy,145,25,nextItem.title,16,p.muted)
   d.txt("other"..k,x+181,yy-1,right-181-(more and 45 or 0),26,nextItem.value,18,nextItem.idle and p.muted or nextItem.alert and p.bad or p.fg,"right")
   if more then d.txt("more",w-62,yy,42,25,"+"..(#queued-rows),16,p.muted,"right") end
  end
  if rows==0 then
   local sources=a.sources or {};local text=a.waiting and "等待固定来源恢复" or #sources>0 and "关注中的来源" or "暂无其他活动"
   d.txt("monitoring",x,y,right-176,52,text,16,p.muted)
   for i=1,math.min(5,#sources) do d.icon("watched"..i,w-40-(math.min(5,#sources)-i)*34,y+16,20,icons[sources[i]] or "layers",p.muted) end
  end
 end
 return d.scene
end
local function preview(d,ctx,a,it,items)
 local p=d.p;local icon,c,fill=style(it,p)
 local data,percent=details(it,a,ctx);local nextItem;local count=0
 for _,v in ipairs(items) do
  if v.key~=it.key and v.key~="clock" then count=count+1;nextItem=nextItem or v end
 end
 local name=it.key=="printers" and it.job or it.line
 d.symbol("mark",24,24,44,icon,c,fill)
 d.text("source",82,20,229,49,it.title,21)
 local mode=it.alert and "需要关注" or a.waiting and "等待固定项" or a.pinned and "已固定" or "自动"
 d.tag("mode",412,25,112,37,mode,c,fill)
 local text=it.value or "";local big=it.key=="music" or it.key=="github" or #text>11
 d.text("value",24,75,big and 500 or 294,70,text,big and 31 or #text>=8 and 43 or 54,it.alert and c or p.fg)
 d.text("label",24,145,500,34,name or it.line,18,p.muted)
 if not big then
  local second=it.key=="printers" and it.remainingSeconds and "剩余 "..duration(it.remainingSeconds) or data[1] and data[1][2] or ""
  d.text("main-detail",300,89,224,48,second,18,p.muted,"right")
 end
 if percent then d.meter("progress",24,195,500,percent,c,9)
 else d.line("rule",24,201,500) end
 if nextItem then
  d.box("next",24,228,500,69,p.soft,15)
  local nextIcon,nextColor=style(nextItem,p)
  d.icon("next-icon",42,250,23,nextIcon,nextColor)
  d.text("queued",79,228,158,69,nextItem.title,17,p.muted)
  d.text("other",239,228,count>1 and 204 or 264,69,nextItem.value,19,p.fg,"right")
  if count>1 then d.tag("more",452,245,49,34,"+"..(count-1),p.fg,p.panel) end
 else
  local sources=a.sources or {}
  d.text("monitoring",24,242,270,46,a.waiting and "等待固定来源恢复" or (#sources>0 and "关注中的来源" or "暂无其他活动"),17,p.muted)
  for i,name in ipairs(sources) do d.icon("watched"..i,500-(#sources-i)*41,255,21,icons[name] or "layers",p.muted) end
 end
 return d.finish()
end
local function hero(d,ctx,a,it,peek,x,y,w,h)
 local p=d.p;local icon,c,fill=style(it,p);local tall=not d.portrait
 local data,percent=details(it,a,ctx);local left=x+26;local width=w-52
 d.box("hero",x,y,w,h,p.panel,22)
 d.symbol("current-icon",left,y+24,54,icon,c,fill)
 d.text("current-title",left+71,y+27,width-206,48,it.title,22)
 d.tag("current-mode",left+width-117,y+32,117,36,peek and "预览" or it.alert and "需要关注" or a.waiting and "等待固定项" or a.pinned and "已固定" or "当前活动",c,fill)
 local text=it.value or "";local big=it.key=="music" or #text>12
 local area=(tall or d.low) and width or width*.51
 local font=big and 32 or #text>=8 and (tall and 55 or 43) or (tall and 72 or 57)
 d.text("active-value",left,y+97,area,94,text,font,it.alert and c or p.fg)
 d.text("active-subtitle",left,y+195,area,42,it.line,21,p.muted)
 local rule=y+(tall and 258 or 255)
 if percent then d.meter("progress",left,rule,width,percent,c,10) else d.line("rule",left,rule,width) end
 local dx=tall and left or left+width*.54;local dw=tall and width or width*.46
 local top=y+(tall and 294 or 86);local step=tall and 58 or 39
 local count=math.min(#data,d.low and (tall and 1 or 0) or d.high and 4 or 2)
 for i=1,count do
  local pair=data[i]
  local row=top+(i-1)*step
  d.text("key"..i,dx,row,104,step,pair[1],16,p.muted)
  d.text("value"..i,dx+106,row,dw-106,step,pair[2],tall and 18 or 17,p.fg,"right")
  if i>1 and tall then d.line("metric-line"..i,dx,row,dw) end
 end
 if d.high and tall and it.key=="servers" and it.history and #it.history>=2 then d.plot("cpu-plot",left,top+step*count,width,40,it.history,c,0,100,true) end
 local button=it.open and (width-12)/2 or width;local bottom=y+h-83
 local cancel=a.pinned and not peek
 d.button(cancel and "automatic" or "pin-"..it.key,left,bottom,button,56,cancel and "恢复自动" or "固定此项",true)
 if it.open then d.button("open-"..it.key,left+button+12,bottom,button,56,"查看详情") end
end
local function queue(d,a,current,view,items,x,y,w,h)
 local p=d.p;local rows,active=sources(a,items)
 d.section("queue",x+4,y+5,w-8,"layers","活动来源",p.muted,active.." 项活跃")
 local top=y+54;local gap=9;local height=math.min((h-54-gap*(#rows-1))/#rows,d.portrait and 105 or 121)
 for i,it in ipairs(rows) do
  local k="row-"..it.key;local ty=top+(i-1)*(height+gap);local center=ty+height/2
  local icon,c,fill=style(it,p);local chosen=it.key==view.key;local idle=it.idle
  d.box(k,x,ty,w,height,chosen and fill or p.panel,18)
  d.symbol(k.."-icon",x+20,center-21,42,icon,idle and p.muted or c,chosen and p.panel or idle and p.soft or fill)
  local concise=d.low and not idle and not it.alert
  d.text(k.."-name",x+78,center-(concise and 14 or 26),w-200,28,it.title,18,idle and p.muted or p.fg)
  if not concise then d.text(k.."-v",x+78,center+2,w-186,27,it.value,16,it.alert and p.bad or p.muted) end
  if it.key==current.key then
   d.tag(k.."-state",x+w-103,center-17,84,34,a.pinned and not a.waiting and "已固定" or "当前",c,chosen and p.panel or fill)
  elseif chosen then d.icon(k.."-eye",x+w-50,center-11,22,"eye",c)
  elseif not idle then d.icon(k.."-arrow",x+w-46,center-10,20,"chevron-right") end
  if not idle then d.action("peek-"..it.key,x,ty,w,height,"预览"..it.title) end
 end
end
local function render(ctx)
 local d=ui.new(ctx);local p,w,h=d.p,d.w,d.h
 local a=ctx.link or {};local items=a.items or {}
 if #items==0 then items={{key="clock",title="时钟",value=(ctx.now or ""):sub(12,16),line=(ctx.now or ""):sub(1,10)}} end
 local current=items[ui.limit(a.selected,#items)]
 if d.small and DSC then return adaptive(ctx,a,current,items,p) end
 if d.small then return preview(d,ctx,a,current,items) end
 local density=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed";d.low=density=="compact";d.high=density=="detailed"
 local view=current;local st=ctx.state or {}
 for _,it in ipairs(items) do if it.key==st.peek and st.when==current.key then view=it end end
 local peek=view.key~=current.key
 local mode=a.waiting and "等待固定项" or a.pinned and "已固定" or "自动切换"
 if a.alerts and a.alerts>0 then mode=a.alerts.." 条异常   ·   "..mode end
 d.title("动态卡片",mode,a.alerts and a.alerts>0 and p.bad or p.muted,false,"layers",peek and "follow" or nil)
 if d.portrait then
  hero(d,ctx,a,view,peek,28,84,w-56,374)
  queue(d,a,current,view,items,28,474,w-56,h-502)
 else
  hero(d,ctx,a,view,peek,28,84,498,h-112)
  queue(d,a,current,view,items,548,84,w-576,h-112)
 end
 return d.finish()
end
local function event(ctx,e)
 if e.type~="action" then return end
 if e.id=="follow" then return {peek=""} end
 local id=(e.id or ""):sub(1,5)=="peek-" and e.id:sub(6)
 local a=ctx.link or {};local list=a.items or {};local current=list[ui.limit(a.selected,#list)]
 if id and current then return {peek=id,when=current.key} end
end
local entry={render=render,on_event=event}
if DSC then return DSC.bind("smart-slot",entry) end
return entry
