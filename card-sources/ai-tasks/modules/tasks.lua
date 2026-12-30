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
