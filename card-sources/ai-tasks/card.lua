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
