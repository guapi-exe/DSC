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
register("tasks", function(...) -- 2942
-- The desktop sends a bounded list of turns in attention order. Never keep titles in card state.
local M={}
local phases={running={"运行中","info","sky","activity"},input={"待处理","warn","gold","message-square"},
 done={"已完成","good","mint","check"},error={"遇到错误","bad","rose","circle-alert"},
 stopped={"已停止","muted","soft","clock"},unknown={"待更新","muted","soft","clock"}}
M.tabs={"全部","待处理","运行中","已结束"}
function M.look(t,p,ink)
 local a=phases[t.phase] or phases.unknown
 return a[1],a[2]=="info" and ink or p[a[2]],p[a[3]],a[4]
end
local function elapsed(s)
 s=math.max(0,math.floor(s))
 if s<60 then return s.." 秒" end
 if s<3600 then return math.floor(s/60).." 分" end
 return math.floor(s/3600).." 时 "..math.floor(s/60%60).." 分"
end
function M.age(t,now)
 if t.phase=="input" then return "等待 "..elapsed(now-t.changed) end
 if t.phase=="running" then return elapsed(now-t.start) end
 return elapsed(now-t.last).."前"
end
function M.duration(t,now)
 return elapsed(((t.phase=="input" or t.phase=="running") and now or t.last)-t.start)
end
function M.read(c)
 local b=c.agentTasks or {};local age=b.age or 0;local st=c.state or {}
 local live=(b.status=="ok" or b.status=="partial")
 local caption=({disabled="未开启",unavailable="来源不可用",partial="部分来源可用"})[b.status]
 local status=not b.status and "offline" or b.status=="disabled" and "unconfigured" or not live and "error" or age>75 and "stale" or age>25 and "cached" or "ready"
 if ((c.data or {}).cardStatus or {})["ai-tasks"] then status=c.dscStatus end
 if status=="cached" then caption="缓存" elseif status=="stale" then caption="已过期" end
 local first=({all=1,input=2,running=3,closed=4})[(c.settings or {}).dscStart]
 local tab=st.tab or first or 1
 local s={items=b.items or {},groups={{},{},{},{}},tab=tab,status=status,now=(b.now or 0)+math.min(age,25),
  caption=caption or (live and (#(b.sources or {}).." 个来源") or "电脑未连接"),sources=b.sources or {},live=live}
 for _,t in ipairs(s.items) do
  table.insert(s.groups[1],t)
  local group=t.phase=="input" and 2 or t.phase=="running" and 3 or t.phase~="unknown" and 4
  if group then table.insert(s.groups[group],t) end
  if st.selected==t.id then s.selected=t end
 end
 s.rows=s.groups[tab];return s
end
function M.empty(s)
 if s.status=="unconfigured" then return "尚未开启任务检测","在电脑的 AI 用量中启用任务来源" end
 if s.status=="offline" then return "等待电脑连接","打开电脑上的 DSC 并连接这块屏幕" end
 if s.status=="error" then return "暂时读不到任务","请在电脑上检查本机会话目录" end
 if s.tab~=1 and #s.items>0 then return ({"","没有待处理任务","当前没有运行中的任务","还没有结束的任务"})[s.tab],"切换到全部查看其他任务" end
 return "暂无任务","电脑开始新任务后会在这里显示"
end
return M

end)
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
local M=require("tasks")
local function preview(c,s)
 local d=DSC.canvas(c);local p,w,h=d.p,d.w,d.h
 d.head("layers","AI 任务",s.caption,s.live and p.sub or p.muted)
 if #s.items==0 then
  local title,help=M.empty(s)
  d.txt("empty",20,h*.49-24,w-40,46,title,29,p.fg,"center")
  d.txt("help",20,h*.49+26,w-40,32,help,17,p.muted,"center")
 else
  local wide=d.wide;local statW=wide and math.min(418,w*.47) or w-40
  local top=wide and 56 or math.min(75,h*.21);local band=wide and h-78 or math.min(132,h*.32)
  for i,k in ipairs({3,2,4}) do
   local left=20+(i-1)*statW/3;local cw=statW/3
   local col=({d.ink,p.warn,p.good})[i]
   d.txt("metric-key-"..i,left,top+band*.06,cw,24,M.tabs[k],16,p.sub)
   d.txt("metric-num-"..i,left,top+band*.32,cw,band*.66,#s.groups[k],math.min(48,band*.46),col)
  end
  local origin=wide and statW+36 or 20;local y=wide and 52 or top+band+15
  if wide then d.box("divider",origin-18,56,1,h-78,p.line,0) else d.rule(y-9) end
  local n=math.min(#s.items,d.low and 1 or d.high and 6 or 3,math.max(1,math.floor((h-y-10)/34)))
  local pitch=math.min(52,(h-y-8)/n)
  for i=1,n do
   local t=s.items[i];local key="item-"..i;local label,ink=M.look(t,p,d.ink);local ly=y+(i-1)*pitch
   d.box(key.."-dot",origin,ly+pitch/2-4,8,8,ink,4)
   d.txt(key.."-tool",origin+17,ly,109,pitch,t.agent,16,p.sub)
   d.txt(key.."-title",origin+129,ly,w-origin-246,pitch,t.title,17,p.fg)
   d.txt(key.."-phase",w-119,ly,99,pitch,label,16,ink,"right")
  end
 end
 return d.scene
end
local function one(d,s,t,ink)
 local p,w,h=d.p,d.w,d.h;local label,col,fill,mark=M.look(t,p,ink)
 local left=32;local cw=w-64;local y=96;local body=math.min(268,h*.32)
 d.box("heading",left,y,cw,body,p.panel,24)
 d.symbol("phase-mark",left+28,y+28,54,mark,col,fill)
 d.text("agent",left+102,y+28,cw-282,54,t.agent,24,p.fg)
 d.text("phase",left+cw-180,y+28,150,54,label,23,col,"right")
 local title=t.title or "";local chars=math.max(12,math.floor((cw-60)/27))
 for i=1,2 do
  local pos=utf8.offset(title,1+(i-1)*chars)
  if pos and pos<=#title then
   local stop=i<2 and (utf8.offset(title,1+i*chars) or #title+1) or #title+1
   d.text("row-"..i,left+30,y+101+(i-1)*46,cw-60,46,title:sub(pos,stop-1),27,p.fg)
  end
 end
 y=y+body+18
 local measures={{"当前阶段",t.step},{"持续时间",M.duration(t,s.now)},{"最近活动",M.age({phase="done",last=t.last},s.now)}}
 d.box("steps",left,y,cw,222,p.panel,24)
 for i,a in ipairs(measures) do
  local yy=y+(i-1)*74
  if i>1 then d.line("rule-"..i,left+28,yy,cw-56) end
  d.text("name-"..i,left+28,yy,170,74,a[1],20,p.muted)
  d.text("value-"..i,left+204,yy,cw-232,74,a[2],22,p.fg,"right")
 end
 if t.phase=="input" and s.status=="ready" then
  d.symbol("notice",left+6,y+246,40,"message-square",p.warn,p.gold)
  d.text("hint",left+58,y+246,cw-64,40,"请在电脑上的 "..t.agent.." 中处理",21,p.warn)
 end
 return d.finish()
end
local function detail(c,s)
 local d=ui.new(c);local p,w,h=d.p,d.w,d.h;local ink=DSC.ink(c,p.info)
 d.title("AI 任务",s.caption,(s.status=="cached" or s.status=="stale") and p.warn or p.muted,false,"layers",s.selected and "dismiss" or nil)
 if s.selected then return one(d,s,s.selected,ink) end
 d.tabs(M.tabs,s.tab)
 if #s.rows==0 then local a,b=M.empty(s);return d.empty(a,b,"layers") end
 local cw=(w-88)/3
 for i,k in ipairs({3,2,4}) do
  local x=28+(i-1)*(cw+16);local col=({ink,p.warn,p.good})[i]
  d.box("summary-"..i,x,88,cw,98,p.panel,18)
  d.text("sum-key-"..i,x+20,88,cw-98,98,M.tabs[k],20,p.muted)
  d.text("sum-value-"..i,x+cw-88,88,68,98,#s.groups[k],36,col,"right")
  d.action("group-"..k,x,88,cw,98,M.tabs[k])
 end
 local top,available=205,h-205-86;local pitch=94
 local first,last,y=1,#s.rows,top
 if d.canScroll then
  first,last,y=d.window("tasks-"..s.tab,top,available,#s.rows,pitch,10,11)
 else
  local qty=math.floor(available/pitch)
  if last>qty then
   qty=math.floor((available-50)/pitch)
   local pages=math.ceil(last/qty);local page=math.min((c.state or {}).page or 1,pages)
   d.pager(page,pages,h-134);first=(page-1)*qty+1;last=math.min(last,page*qty)
  end
 end
 for i=first,last do
  local t=s.rows[i];local id="job-"..t.id;local label,col,fill,mark=M.look(t,p,ink)
  d.box(id.."-bg",28,y,w-56,84,p.panel,17)
  d.symbol(id.."-mark",46,y+18,48,mark,col,fill)
  d.text(id.."-name",112,y+10,w-341,34,t.title,21,p.fg)
  d.text(id.."-info",112,y+44,w-341,28,t.agent.."  ·  "..t.step,16,p.muted)
  d.text(id.."-phase",w-218,y+11,134,32,label,18,col,"right")
  d.text(id.."-age",w-240,y+43,156,28,M.age(t,s.now),16,p.muted,"right")
  d.icon(id.."-open",w-64,y+31,22,"chevron-right",p.muted)
  d.action(id,28,y,w-56,84,t.agent.." "..label);y=y+pitch
 end
 if d.canScroll then d.endWindow() end
 return d.finish()
end
local function render(c)
 local s=M.read(c);local small=c.surface=="preview" or not c.surface and not c.focused
 local out=small and preview(c,s) or detail(c,s);out.dataStatus=s.status
 return out
end
local function input(c,e)
 if e.type~="action" then return end
 local st=c.state or {};local id=e.id or "";local tab=M.read(c).tab
 local k=id:sub(1,4)=="tab-" and tonumber(id:sub(5)) or id:sub(1,6)=="group-" and tonumber(id:sub(7))
 if k and M.tabs[k] then return {tab=k,page=1} end
 if id=="page-next" or id=="page-prev" then return {tab=tab,page=math.max(1,(st.page or 1)+(id=="page-next" and 1 or -1))} end
 if id=="dismiss" then return {tab=tab,page=st.page or 1} end
 if #id==20 and id:sub(1,4)=="job-" then return {tab=tab,page=st.page or 1,selected=id:sub(5)} end
end
return DSC.bind("ai-tasks",{render=render,on_event=input})
