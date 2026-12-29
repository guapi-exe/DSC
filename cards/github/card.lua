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

local function mark(e,p)
 local kind=e.kind or ""
 local label=e.label or ""
 if label=="合并 PR" then return "git-merge",p.violet,p.iris end
 if kind=="PullRequestEvent" or label:find("PR",1,true) then return "git-pull-request",p.good,p.mint end
 if label=="收藏" then return "star",p.warn,p.gold end
 if label=="发布" then return "package",p.violet,p.iris end
 if label=="创建" or label=="删除" then return "git-branch",p.info,p.sky end
 if label=="派生" then return "git-fork",p.info,p.sky end
 if label=="评论" or label=="评审" then return "message-square",p.info,p.sky end
 if label=="议题" then return "circle-dot",p.good,p.mint end
 return "git-commit-horizontal",p.info,p.sky
end
local function age(ctx,e)
 return ui.age(ctx.epochSeconds and e.time and ctx.epochSeconds-e.time)
end
local function subject(e)
 local prefix=e.number and "#"..e.number.."  " or ""
 if e.subject then return prefix..e.subject end
 if e.ref then return prefix..e.ref..(e.sha and "  ·  "..e.sha or "") end
 return prefix..(e.sha or "")
end
-- The feed uses normalized levels; -1 and -2 mark missing and future days.
local function heatmap(d,x,y,w,h,cal)
 local levels={}
 for i,v in ipairs(cal.levels) do
  if v==-2 then levels[i]=-2
  elseif type(v)~="number" or v<0 or v~=v then levels[i]=-1
  else levels[i]=math.min(v,1) end
 end
 return d.calendar("year",x,y,w,h,{levels=levels,weekday=cal.weekday})
end
local function preview(ctx,g,items)
 local d=DSC.canvas(ctx);local w,h,p=d.w,d.h,d.p
 local err=g.error or g.eventsError or g.calendarError or g.profileError
 if not g.login or g.login=="" then
  d.head("github","GitHub 动态","未绑定")
  d.txt("empty",20,h/2-19,w-40,42,"关联 GitHub 账号",26,p.fg,"center")
  if not d.low then d.txt("guide",20,h/2+30,w-40,28,"在 DSC 的卡片服务中选择账号",16,p.sub,"center") end
  return d.scene
 end
 local profile=g.profile or {};local cal=g.calendar or {}
 local name=profile.name and profile.name~="" and profile.name or "@"..g.login
 local status=err or ui.status(g)
 d.head("github","GitHub 动态",status,err and p.warn or p.sub)
 local split=d.wide and not d.low
 local left=split and w*.49 or w-20
 local top=d.low and (h-110)*.5 or 48
 -- Use card-ui's avatar and calendar palettes in unscaled logical coordinates.
 local visual=ui.new({width=548,height=322,surface="preview",theme=ctx.theme})
 visual.avatar("portrait",20,top,36,profile.avatar)
 local metrics=DSC.ordered(ctx,{[4]={"公开仓库",profile.public_repos,4},[5]={"关注者",profile.followers,5},[6]={"正在关注",profile.following,6}},{4,5,6})
 -- On landscape tiles keep the heatmap and most recent event, with a
 -- small right-aligned account strip alongside the identity instead.
 local inline=d.high and #metrics>0 and h<450 and not split
 local cell=inline and math.min(84,(left-210)/#metrics) or 0
 d.txt("handle",66,top,left-66-cell*#metrics-(inline and 10 or 0),36,name,20)
 if inline then
  for i,m in ipairs(metrics) do
   local xx=left-(#metrics-i+1)*cell
   d.txt("metric-name-"..i,xx,top-2,cell,17,m[1],13,p.sub,"right")
   d.txt("metric-"..i,xx,top+15,cell,24,ui.compact(m[2]),18,DSC.metricInk and DSC.metricInk(ctx,m[3]) or p.fg,"right")
  end
 end
 local x=split and w*.53 or 20;local width=w-x-20
 local eventsY=top+46
 if not d.low then
  local y=top+44
  local total=cal.total and ui.compact(cal.total).." 次贡献" or cal.active and cal.active.." 天活跃"
  if not DSC.field(ctx,1) then y=y-35
  elseif total then
   d.txt("year-label",20,y,left-172,32,"近一年   "..total,19)
   local note=(cal.gaps or 0)>0 and "部分日期缺失" or cal.total and cal.active and cal.active.." 天活跃" or ""
   d.txt("year-meta",left-150,y,150,32,note,15,p.sub,"right")
  else d.txt("calendar-message",20,y,left-20,32,g.calendarError and "年度贡献暂不可用" or "等待年度贡献",17,p.sub) end
  eventsY=y+45
  if DSC.field(ctx,2) and d.high and cal.levels and #cal.levels>0 then
   local height=math.min(66,(left-20)*.134,h-203)
   heatmap(visual,20,y+35,left-20,height,cal)
   eventsY=y+height+45
  end
  if h>=450 or (split and d.high) then
   local gap=split and 3 or 10
   for i,m in ipairs(metrics) do
    local col=(left-20)/#metrics;local xx=20+(i-1)*col
    d.txt("metric-name-"..i,xx,eventsY+gap,col,split and 20 or 27,m[1],split and 14 or 16,p.sub)
    d.txt("metric-"..i,xx,eventsY+gap+(split and 20 or 28),col,split and 30 or 39,ui.compact(m[2]),split and 21 or 25,DSC.metricInk and DSC.metricInk(ctx,m[3]) or p.fg)
   end
   if #metrics>0 then eventsY=eventsY+96 end
  end
  if split then eventsY=54;d.box("divider",w*.51,54,1,h-74,p.line)
  else d.rule(eventsY) end
 end
 for _,node in ipairs(visual.finish().nodes) do d.put(node) end
 local available=h-eventsY-6
 local count=math.min(#items,d.low and 1 or d.high and 5 or 2,math.max(1,math.floor(available/78)))
 if count==0 then d.txt("waiting",x,eventsY+6,width,50,g.eventsError or "最近没有公开活动",18,p.sub) end
 for i=1,count do
  local e=items[i];local icon,c=mark(e,{violet=p.purple,info=p.blue,good=p.good,warn=p.warn})
  local row=math.min(104,available/count);local y=eventsY+(i-1)*row
  local key=i==1 and "event-" or "event-"..i.."-"
  if i>1 then d.box(key.."rule",x,y,width,1,p.line) end
  d.icon(key.."icon",x,y+row*.5-12,24,icon,c)
  d.txt(key.."repository",x+36,y+row*.5-28,width-143,28,e.repo,d.low and 22 or 18)
  d.txt(key.."age",x+width-105,y+row*.5-28,105,28,age(ctx,e),15,p.sub,"right")
  d.txt(key.."label",x+36,y+row*.5,d.high and 86 or width-36,26,e.label,16,c)
  if d.high and DSC.field(ctx,3) then d.txt(key.."subject",x+124,y+row*.5,width-124,26,subject(e),15,p.sub) end
 end
 return d.scene
end
local function inspect(d,ctx,e,y)
 local w,p,h=d.w,d.p,d.h
 local icon,c,fill=mark(e,p)
 d.box("row-info",28,y,w-56,h-y-24)
 d.symbol("detail-event",54,y+26,50,icon,c,fill)
 d.text("detail-label",120,y+20,w-348,38,e.label..(e.number and "   #"..e.number or ""),23,c)
 d.text("detail-age",120,y+56,w-348,28,age(ctx,e),16,p.muted)
 d.tag("detail-kind",w-208,y+25,152,45,"公开活动",p.muted,p.soft)
 d.line("detail-rule",52,y+102,w-104)
 d.text("detail-repo",54,y+122,w-108,43,e.repo,26)
 local s=e.subject or ""
 local lines,at=0,1
 if #s>0 then
  local used=0
  for pos,u in utf8.codes(s) do
   used=used+(u>127 and 1.03 or .65)
   if used>(w-116)/21 then
    d.text("subject-"..lines,54,y+180+lines*36,w-108,34,s:sub(at,pos-1),21)
    lines=lines+1;at=pos;used=1.03
    if lines>=4 then break end
   end
  end
  if lines<4 then d.text("subject-tail",54,y+180+lines*36,w-108,34,s:sub(at),21) end
 end
 local feed=ctx.link or {};local r=feed.repository
 if d.high and lines<2 and r and r.name==e.repo and r.description then
  d.text("description",54,y+258,w-108,32,r.description,17,p.muted)
 end
 if e.ref or e.sha then
  d.icon("ref-icon",54,h-94,21,"git-branch",p.info)
  d.text("ref-name",87,h-102,w-140,40,(e.ref or "")..(e.sha and "    "..e.sha or ""),18,p.muted)
 elseif feed.login then
  d.icon("author-icon",54,h-94,21,"github",p.muted)
  d.text("author",87,h-102,w-132,40,"@"..feed.login,18,p.muted)
 end
 return d.finish()
end
local function identity(d,g,ctx)
 local p,w=d.p,d.w;local account=g.profile or {};local small=d.small
 local name=account.name and account.name~="" and account.name or g.login
 local x=small and 24 or 28;local y=small and 20 or 82;local size=small and 52 or 66
 d.avatar("portrait",x,y,size,account.avatar)
 d.text("handle",x+size+16,y-5,small and 244 or w*.35,size*.65,name,small and 21 or 25)
 d.text("login",x+size+16,y+size*.53,small and 244 or w*.35,size*.5,"@"..g.login,small and 15 or 17,p.muted)
 if small then
  d.icon("brand",374,34,21,"github",p.muted)
  d.text("brand-name",401,29,123,33,"GitHub 动态",17,p.muted,"right")
 else
  if d.low then return end
  local start=w*.53;local width=(w-start-28)/3
  for i,m in ipairs({{"公开仓库",account.public_repos},{"关注者",account.followers},{"正在关注",account.following}}) do
   local left=start+width*(i-1)
   d.text("metric-"..i,left,y+1,width,34,ui.compact(m[2]),23,DSC and DSC.metricInk and DSC.metricInk(ctx,i+3) or p.fg,"right")
   d.text("metric-name-"..i,left,y+36,width,28,m[1],15,p.muted,"right")
  end
 end
end
local function annual(d,g)
 local p,w=d.p,d.w;local cal=g.calendar;local small=d.small
 local x=small and 24 or 52;local y=small and 87 or 184
 local width=w-2*x;local height=small and 66 or d.portrait and 94 or 122
 local top=y+(small and 63 or 84)
 if not small then d.box("year-section",28,y-15,w-56,height+167,p.panel,21) end
 if not cal or not cal.levels or #cal.levels<1 then
  d.symbol("calendar-empty",x,top-11,47,"calendar-days",p.muted,p.soft)
  d.text("calendar-message",x+60,top-9,width-60,44,g.calendarError and "年度贡献暂不可用" or g.error or "正在获取年度贡献",19,p.muted)
  return top+height+(small and 10 or 85)
 end
 local total=cal.total and ui.compact(cal.total).." 次贡献" or ui.compact(cal.active).." 天活跃"
 d.text("year-label",x,y,width*.62,small and 31 or 46,"近一年   "..total,small and 18 or 24)
 local status=g.calendarError and "上次数据" or cal.gaps and cal.gaps>0 and "部分日期缺失" or small and (cal.total and cal.active.." 天活跃" or "") or (cal.first or "").."  –  "..(cal.last or "")
 d.text("year-meta",x+width*.57,y,width*.43,small and 31 or 46,status,small and 14 or 16,g.calendarError and p.warn or p.muted,"right")
 local cols=math.ceil(((cal.weekday or 0)+#cal.levels)/7);local last=-80
 for i,m in ipairs(cal.months or {}) do
  local offset=math.floor((m.offset+(cal.weekday or 0))/7)*width/cols
  if (i>1 or not cal.months[2] or cal.months[2].offset>20) and offset+34<=width and offset-last>=(small and 35 or 46) then
   d.text("month-"..i,x+offset,top-(small and 27 or 31),40,23,m.month.."月",small and 12 or 15,p.muted);last=offset
  end
 end
 local colors=heatmap(d,x,top,width,height,cal)
 local bottom=top+height
 if small then return bottom+11 end
 local streak=d.high and cal.longest and "    ·    最长连续 "..cal.longest.." 天" or ""
 d.text("active",x,bottom+9,width-194,39,"活跃 "..ui.compact(cal.active).." 天"..streak,17,p.muted)
 if d.low then return bottom+84 end
 d.text("less",w-225,bottom+9,29,39,"少",15,p.muted,"center")
 for i=1,5 do d.box("legend-"..i,w-212+i*22,bottom+21,15,15,colors[i],4) end
 d.text("more",w-80,bottom+9,29,39,"多",15,p.muted,"center")
 return bottom+84
end
local function latest(d,ctx,e,y)
 local p=d.p;d.line("divider",24,y,500)
 if not e then
  d.text("waiting",24,y+12,500,53,(ctx.link or {}).eventsError or "最近没有公开活动",17,p.muted)
  return d.finish()
 end
 local icon,c,fill=mark(e,p);local sub=subject(e)
 d.symbol("event-icon",24,y+19,41,icon,c,fill)
 d.text("event-repository",78,y+9,323,31,e.repo,18)
 d.text("event-age",403,y+9,121,31,age(ctx,e),14,p.muted,"right")
 d.text("event-label",78,y+41,95,26,e.label,16,c)
 d.text("event-subject",172,y+41,352,26,sub,15,p.muted)
 return d.finish()
end
local function stream(d,ctx,g,events,y,overview)
 local w,h,p=d.w,d.h,d.p;local n=#events;local max=overview and (d.portrait and 5 or 3) or 6
 local pages=math.ceil(n/max);local page=overview and 1 or ui.limit((ctx.state or {}).page,pages)
 local start=(page-1)*max;local count=math.min(n-start,max)
 d.text("feed",28,y,292,46,overview and "最近活动" or "公开活动   "..n,21)
 if overview and n>0 then
  d.text("view-all",w-236,y,181,46,g.eventsError and "上次活动" or "查看全部",16,g.eventsError and p.warn or p.muted,"right")
  d.icon("feed-more",w-47,y+14,18,"chevron-right")
  d.action("activity",w-214,y,186,46,"查看全部活动")
 elseif pages>1 and not d.canScroll then d.pager(page,pages,y) end
 y=y+55
 local space=h-y-87
 if n==0 then
  d.box("empty-feed",28,y,w-56,math.min(150,space))
  d.text("feed-state",48,y,w-96,math.min(150,space),g.eventsError or "最近没有公开活动",19,p.muted,"center")
  return
 end
 local row=math.min(overview and 85 or 119,space/count)
 local scrolling=not overview and d.canScroll and n>max
 if scrolling then
  row=math.min(90,space/max)
  local first,last,base=d.window("activity",y,space,n,row,0,math.ceil(space/row)+5)
  start=first-1;count=last-start;y=base
 end
 d.box("feed-bg",28,y,w-56,row*count)
 for i=1,count do
  local e=events[start+i];local k="row-"..(i+start);local top=y+(i-1)*row;local mid=top+row/2
  local icon,c,fill=mark(e,p);local desc=subject(e)
  if i>1 then d.line(k.."-rule",102,top,w-154) end
  d.symbol(k.."-icon",48,mid-18,36,icon,c,fill)
  d.text(k.."-type",100,top,101,row,e.label,17,c)
  if not d.low and desc~="" and row>=55 then
   d.text(k.."-repo",207,mid-25,w-405,26,e.repo,18)
   d.text(k.."-sub",207,mid+2,w-405,23,desc,15,p.muted)
  else d.text(k.."-repo",207,top,w-405,row,e.repo,18) end
  d.text(k.."-age",w-192,top,113,row,age(ctx,e),16,p.muted,"right")
  d.icon(k.."-arrow",w-65,mid-9,18,"chevron-right")
  d.action("event-"..(i+start),28,top,w-56,row,e.label.." · "..e.repo)
 end
 if scrolling then d.endWindow() end
end
local function repository(d,ctx,g)
 local w,h,p=d.w,d.h,d.p;local r=g.repository
 if not r then return d.empty(g.repoError or "未设置关注仓库",g.repo and g.repo~="" and g.repo or "在 DSC 中填写 所有者 / 仓库名","book-marked") end
 d.box("repository",28,88,w-56,230)
 d.symbol("book",54,117,53,"book-marked",p.info,p.sky)
 d.text("repo-name",125,116,w-174,55,r.name,28)
 if not d.low then d.text("about",54,190,w-108,40,r.description or "暂无项目简介",18,p.muted) end
 d.line("repo-divider",54,245,w-108)
 d.icon("branch-icon",54,271,20,"git-branch",p.muted)
 d.text("metadata",87,260,w-402,42,(r.branch or "默认分支")..(d.high and r.language and "     ·     "..r.language or ""),17)
 d.text("latest-push",w-306,260,252,42,g.repoError and "上次数据" or r.pushedAt and "上次推送  "..age(ctx,{time=r.pushedAt}) or "",16,p.muted,"right")
 local col=(w-84)/3
 for i,m in ipairs({{"star","Star",r.stars,p.warn},{"git-fork","Fork",r.forks,p.info},{"circle-dot","未关闭议题及 PR",r.issues,p.good}}) do
  local x=28+(col+14)*(i-1);local k="repo-metric-"..i
  d.box(k,x,334,col,126)
  d.icon(k.."-symbol",x+21,355,22,m[1],m[4]);d.text(k.."-title",x+52,349,col-65,33,m[2],17,p.muted)
  d.text(k.."-value",x+21,390,col-42,53,ui.compact(m[3]),34)
 end
 local list={};for i,e in ipairs(g.items or {}) do if e.repo==r.name then list[#list+1]=i end end
 d.text("related",28,480,w-56,38,"我的仓库活动",20)
 if #list==0 then d.text("nothing",28,546,w-56,54,"最近没有与该仓库相关的活动",18,p.muted,"center") end
 for row=1,math.min(#list,d.portrait and 5 or 2) do
  local i=list[row];local e=g.items[i];local k="related-"..i;local y=529+77*(row-1)
  local icon,c,fill=mark(e,p)
  d.box(k,28,y,w-56,68);d.symbol(k.."-symbol",47,y+15,38,icon,c,fill)
  d.text(k.."-label",102,y,115,68,e.label,18,c);d.text(k.."-message",225,y,w-425,68,subject(e),17)
  d.text(k.."-time",w-190,y,133,68,age(ctx,e),16,p.muted,"right");d.action("event-"..i,28,y,w-56,68,e.label)
 end
 return d.finish()
end
local function render(ctx)
 local d=ui.new(ctx);local p=d.p;local g=ctx.link or {};local items=g.items or {}
 if d.small and DSC then return preview(ctx,g,items) end
 local mode=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed";d.low=mode=="compact";d.high=mode=="detailed"
 if not g.login or g.login=="" then
  d.title("GitHub 动态","未绑定",p.muted,false,"github")
  return d.empty("关联 GitHub 账号","在 DSC 的卡片服务中选择账号")
 end
 if d.small then identity(d,g,ctx);return latest(d,ctx,items[1],annual(d,g)) end
 local st=ctx.state or {};local e=items[st.event or 0]
 if e and e.time==st.stamp and e.repo==st.repo then
  d.title("活动详情","@"..g.login,p.muted,false,"github","dismiss")
  return inspect(d,ctx,e,88)
 end
 local tab=ui.limit(st.tab or (st.page and 2 or 1),3)
 local err=g.error or tab==2 and g.eventsError or tab==3 and g.repoError or tab==1 and (g.profileError or g.calendarError)
 d.title("GitHub 动态",err or ui.status(g),err and p.warn or p.muted,true,"github")
 d.tabs({"概览","活动","仓库"},tab)
 if tab==1 then identity(d,g,ctx);stream(d,ctx,g,items,annual(d,g),true)
 elseif tab==2 then stream(d,ctx,g,items,84,false)
 else return repository(d,ctx,g) end
 return d.finish()
end
local function input(ctx,e)
 if e.type~="action" then return end
 local st=ctx.state or {};local id=e.id or "";local i=id:sub(1,6)=="event-" and tonumber(id:sub(7))
 local tab=st.tab or (st.page and 2 or 1)
 if i then
  local item=((ctx.link or {}).items or {})[i]
  if item then return {event=i,stamp=item.time,repo=item.repo,tab=tab,page=st.page or 1} end
 elseif id=="dismiss" then return {tab=tab,page=st.page or 1}
 elseif id=="page-next" or id=="page-prev" then return {tab=2,page=math.max(1,(st.page or 1)+(id=="page-next" and 1 or -1))}
 elseif id=="activity" then return {tab=2,page=1}
 elseif id:sub(1,4)=="tab-" and tonumber(id:sub(5)) then return {tab=tonumber(id:sub(5)),page=1} end
end
local entry={render=render,on_event=input}
if DSC then return DSC.bind("github",entry) end
return entry
