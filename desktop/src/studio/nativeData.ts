export const nativeData=String.raw`-- Calendar calculations work on local civil days, independent of the host timezone.
local floor,ceil,min,max=math.floor,math.ceil,math.min,math.max
local function round(v) return floor(v+.5) end
local function valid(n) if number(n) and n>=0 then return n end end
local function leap(y) return y%4==0 and (y%100~=0 or y%400==0) end
local function weekday(d) return (d+3)%7 end
local week={"一","二","三","四","五","六","日"}
local monthStart={0,31,59,90,120,151,181,212,243,273,304,334}
local function jan(y)
  local a=y-1
  return 365*a+floor(a/4)-floor(a/100)+floor(a/400)-719162
end
local function serial(y,m,d)
  return jan(y)+monthStart[m]+(m>2 and leap(y) and 1 or 0)+d-1
end
local function parts(n)
  local y=1970+floor(n/365.2425)
  if n<jan(y) then y=y-1 elseif n>=jan(y+1) then y=y+1 end
  local m=12
  while m>1 and n<serial(y,m,1) do m=m-1 end
  return y,m,n-serial(y,m,1)+1
end
local function parse(str)
  if type(str)~="string" or #str<10 then return end
  local y,m,d=tonumber(str:sub(1,4)),tonumber(str:sub(6,7)),tonumber(str:sub(9,10))
  if not y or not m or not d or m<1 or m>12 or d<1 or d>31 or m%1~=0 then return end
  local result=serial(y,m,d)
  if result<(m==12 and jan(y+1) or serial(y,m+1,1)) then return result end
end
local function dayLabel(n)
  local _,m,d=parts(n);return string.format("%02d/%02d",m,d)
end
local function formatDay(iso,style)
  local idx=parse(iso);if not idx then return "—" end
  local y,m,d=parts(idx);local name="星期"..week[weekday(idx)+1]
  if style=="long" then return y.."年"..m.."月"..d.."日  "..name end
  if style=="weekday" then return name end
  if style=="monthDay" then return m.."月"..d.."日" end
  if style=="yearMonth" then return y.." 年 "..m.." 月" end
  return iso:sub(1,10)
end
local function compact(n)
  if not number(n) then return "—" end
  for _,unit in ipairs({{1e12,"T"},{1e9,"B"},{1e6,"M"},{1e3,"K"}}) do
    if n>=unit[1] then return string.format("%.1f",round(n/unit[1]*10)/10)..unit[2] end
  end
  return tostring(round(n))
end
local splitKeys={"inputTokens","outputTokens","cacheReadTokens","cacheWriteTokens"}
local splitColors={"blue","purple","mint","amber"}
local splitLabels={"未缓存输入","输出","缓存读取","缓存写入"}
local function breakdown(obj,total)
  if type(obj)~="table" then return end
  local r,sum={},0
  for i,key in ipairs(splitKeys) do
    local n=valid(obj[key]);if not n then return end
    r[i]=n;sum=sum+n
  end
  if sum==total then return r end
end
local function period(c)
  local u=table_or(c.data.usage)
  local span=c.state.span==7 and 7 or 30
  local win={span=span,rows={},seen=0,peak=0}
  if not c.data.usage or u.freshness=="unconfigured" or u.freshness=="error" or u.coverage=="unknown" then
    win.unavailable=true;win.status=u.freshness=="error" and "采集失败" or "未同步";return win
  end
  local window
  for _,w in ipairs(table_or(u.windows)) do
    if w.period==span.."d" then window=w elseif w.period=="today" then win.today=valid(w.totalTokens) end
  end
  local h=table_or(u.history);local rows=table_or(window and window.daily)
  if #rows==0 then rows=table_or(h.daily) end
  if #rows==0 then rows=table_or(u.daily) end
  local last=parse(window and window.to) or parse(h.to) or parse(table_or(rows[#rows]).date)
  win.latest=last
  if last then
    for i=max(1,#rows-365),#rows do
      local row=table_or(rows[i]);local n=parse(row.date)
      if n and n<=last and n>last-span and valid(row.totalTokens) then win.rows[span+n-last]=row end
    end
  end
  local current=window or (u.period==span.."d" and u or nil)
  local sum,req,split=0,0,{0,0,0,0}
  for i=1,span do
    local row=win.rows[i]
    if row then
      local amount=row.totalTokens;win.seen=win.seen+1;win.peak=max(win.peak,amount);sum=sum+amount
      req=req and valid(row.requests) and req+row.requests or nil
      local detail=breakdown(row.split,amount)
      if detail and split then for j=1,4 do split[j]=split[j]+detail[j] end else split=nil end
    end
  end
  win.total=valid(current and current.totalTokens) or (win.seen>0 and sum or nil)
  win.requests=valid(current and current.requests) or (win.seen>0 and req or nil)
  win.split=breakdown(window and window.split or current,win.total) or (sum==win.total and split or nil)
  local partial=u.coverage=="partial" or (not valid(current and current.totalTokens) and win.seen>0 and (win.seen<span or h.coverage=="partial"))
  win.average=not partial and win.total and round(win.total/span) or nil
  win.status=not win.total and "暂无记录" or partial and "部分记录" or u.freshness=="cached" and (last and "截至 "..dayLabel(last) or "历史数据") or "已同步"
  return win
end
local function seriesFor(c,k,cache)
  if cache[k] then return cache[k] end
  local s=table_or(c.data.system)
  local t=table_or(s[k=="temp" and "temperatureHistory" or k.."History"])
  local samples={}
  for i=max(1,#t-59),#t do
    local p=table_or(t[i]);local v=number(k=="temp" and p.temperatureC or p.percent)
    if v and valid(p.ageSeconds) and p.ageSeconds<=60 then samples[#samples+1]={t=p.ageSeconds,v=v} end
  end
  table.sort(samples,function(a,b) return a.t>b.t end)
  local series={vs={},xs={},sum=0,high=-math.huge,low=math.huge}
  for i,p in ipairs(samples) do
    series.vs[i]=p.v;series.xs[i]=1-p.t/60;series.sum=series.sum+p.v
    series.high=max(series.high,p.v);series.low=min(series.low,p.v)
  end
  cache[k]=series;return series
end
local function display(c,p,window,cache)
  local s=table_or(c.data.system);local k=p.field
  if k=="frequency" then return valid(s.cpuFrequencyMhz) and s.cpuFrequencyMhz>0 and round(s.cpuFrequencyMhz).." MHz" or "—" end
  if k=="uptime" or k=="running" then
    if not valid(s.uptimeSeconds) then return "—" end
    local t=floor(s.uptimeSeconds/60)
    local val=t>=1440 and (floor(t/1440).." 天 "..floor(t/60)%24 .." 时") or t>=60 and (floor(t/60).." 小时 "..t%60 .." 分") or t.." 分钟"
    return (k=="running" and "已运行  " or "")..val
  end
  if k=="tempPeak" then
    local info=seriesFor(c,"temp",cache)
    return #info.vs>0 and "60 秒峰值  "..round(info.high).."°C" or "暂无温度记录"
  end
  if k=="ram" or k=="disk" then
    local a,b=s.memoryUsedMb,s.memoryTotalMb
    if k=="disk" then a,b=s.dataUsedMiB,s.dataTotalMiB end
    if not valid(a) or not valid(b) or b==0 then return "—" end
    if b>=1024 then return string.format("%.1f / %.1f GiB",a/1024,b/1024) end
    return round(a).." / "..round(b).." MiB"
  end
  if k=="screen" then
    if (valid(s.displayWidth) or 0)==0 or (valid(s.displayHeight) or 0)==0 then return "—" end
    return round(s.displayWidth).." × "..round(s.displayHeight)..((valid(s.refreshHz) or 0)>0 and " · "..round(s.refreshHz).." Hz" or "")
  end
  if k=="ip" then
    local ip=s.ipAddress
    if type(ip)~="string" or ip=="" then return "—" end
    local cut=utf8.offset(ip,22);return cut and utf8.offset(ip,23) and ip:sub(1,cut-1).."…" or ip
  end
  if k=="today" then return compact(window().today) end
  if k=="period" then return "近 "..window().span.." 天 · Token" end
  if k=="periodTokens" then return compact(window().total) end
  if k=="periodRequests" then return compact(window().requests) end
  if k=="periodAverage" then return compact(window().average) end
  if k=="usageStatus" then return window().status end
  local idx=({input=1,output=2,read=3,write=4})[k]
  if idx then return compact(table_or(window().split)[idx]) end
  return metric(k,source(c,p))
end
`;
