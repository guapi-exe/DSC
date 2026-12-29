local ui=require("ui")
local function capacity(n)
 if not n then return "—" end
 if n>=1024 then return string.format("%.2f TiB",n/1024) end
 if n<1 and n>0 then return string.format("%.0f MiB",n*1024) end
 return string.format("%.1f GiB",n)
end
local function rate(n)
 if not n then return "—" end
 local units={"B/s","KiB/s","MiB/s","GiB/s"};local i=1
 while n>=1024 and i<4 do n=n/1024;i=i+1 end
 return string.format((n>=100 or i==1) and "%.0f %s" or "%.1f %s",n,units[i])
end
local function unavailable(a) return a.offline or a.error and a.error~="" or a.stale end
local function freshness(a)
 if a.offline then return "离线" end
 return ui.status(a)
end
local function health(a,p)
 if a.offline or a.error and a.error~="" then return p.bad end
 if a.stale then return p.warn end
 if a.age==nil then return p.muted end
 return p.good
end
local function ink(a,v,c,p)
 if unavailable(a) or not v then return p.muted end
 if v>=90 then return p.bad end
 if v>=80 then return p.warn end
 return c
end
local function miniPlot(d,k,x,y,w,h,history,c)
 if history and #history>1 then d.plot(k,x,y,w,h,history,c,0,100,true)
 else d.box(k,x,y+h/2,w,2,d.p.line,1) end
end
local function small(d,items)
 local p=d.p;local n=#items
 if n==1 then
  local a=items[1]
  d.dot("status-dot",30,82,10,health(a,p))
  d.text("host",46,61,295,42,a.name,22)
  d.text("freshness",342,63,182,38,ui.status(a),15,p.muted,"right")
  for i,k in ipairs({{"CPU",a.cpu,p.info},{"内存",a.memory,p.violet},{"磁盘",a.disk,p.good}}) do
   local x=24+(i-1)*172;local c=ink(a,k[2],k[3],p)
   d.text("name"..i,x,122,148,24,k[1],16,p.muted)
   d.text("val"..i,x,145,148,50,ui.pct(k[2]),32)
   d.meter("meter"..i,x,205,148,k[2],c)
  end
  d.line("net-rule",24,239,500)
  d.icon("rx",26,264,20,"arrow-down",p.good)
  d.text("rx-rate",53,253,186,41,rate(a.rxBps),18)
  d.icon("tx",266,264,20,"arrow-up",p.info)
  d.text("tx-rate",293,253,225,41,rate(a.txBps),18)
  return d.finish()
 end
 d.text("h-host",24,65,150,26,"主机",15,p.muted)
 d.text("h-cpu",176,65,111,26,"CPU",15,p.muted,"right")
 d.text("h-memory",311,65,92,26,"内存",15,p.muted,"right")
 d.text("h-disk",432,65,92,26,"磁盘",15,p.muted,"right")
 local row=n==2 and 77 or 208/n
 for i,a in ipairs(items) do
  local k="host"..i;local y=97+(i-1)*row
  d.line(k.."-rule",24,y,500)
  d.dot(k.."-health",29,y+row*.5,9,health(a,p))
  d.text(k.."-name",44,y,120,row,a.name,17)
  if a.error or a.stale or not a.age and not a.cpu and not a.memory then
   d.text(k.."-error",166,y,358,row,ui.status(a),16,health(a,p),"right")
  else
   miniPlot(d,k.."-plot",166,y+row*.5-15,62,30,a.history,p.info)
   d.text(k.."-cpu",229,y,58,row,ui.pct(a.cpu),17,ink(a,a.cpu,p.fg,p),"right")
   for j,v in ipairs({{"memory",p.violet},{"disk",p.good}}) do
    local x=j==1 and 311 or 432;local reading=a[v[1]];local c=ink(a,reading,v[2],p)
    d.meter(k..v[1],x,y+row*.5-3,39,reading,c)
    d.text(k..v[1].."-val",x+40,y,52,row,ui.pct(reading),17,ink(a,reading,p.fg,p),"right")
   end
  end
 end
 if n==2 then
  d.line("uptime-line",24,251,500)
  local up=math.max(items[1].uptime or -1,items[2].uptime or -1)
  d.text("uptime",24,260,500,42,up<0 and "点按查看主机详情" or "最长运行   "..ui.elapsed(up),16,p.muted)
 end
 return d.finish()
end
local function bounds(values)
 if not values or #values==0 then return nil end
 local peak=0
 for _,v in ipairs(values) do peak=math.max(peak,v) end
 return peak
end
local function trend(d,k,x,y,w,h,vals,c,ceiling)
 local p=d.p
 for i=0,2 do d.line(k.."-grid-"..i,x,y+i*h/2,w) end
 if vals and #vals>=2 then d.plot(k,x,y,w,h,vals,c,0,ceiling,true)
 else d.text(k.."-pending",x,y,w,h,vals and #vals>0 and "正在积累样本" or "暂无采样",16,p.muted,"center") end
end
local function load(n) return n and string.format("%.2f",n) or "—" end
local function compute(d,a,x,y,w,h,mem)
 local p=d.p;local k=mem and "memory" or "cpu"
 local value=a[k];local c=unavailable(a) and p.muted or d.metricInk[mem and 2 or 1]
 local vals=a[mem and "memoryHistory" or "history"]
 local title=mem and "内存" or "CPU"
 local meta=mem and capacity(a.ramGiB) or (a.cores and a.cores.." 逻辑核" or "")
 d.box(k.."-panel",x,y,w,h)
 x=x+22;w=w-44
 d.section(k,x,y+16,w,mem and "memory-stick" or "cpu",title,c,meta)
 d.text(k.."-value",x,y+53,w*.53,61,ui.pct(value),42,ink(a,value,p.fg,p))
 if not d.low then d.text(k.."-high",x+w*.54,y+68,w*.46,40,"峰值  "..ui.pct(bounds(vals)),16,p.muted,"right") end
 trend(d,k.."-samples",x,y+123,w,h-(d.high and 180 or 149),vals,c,100)
 if not d.high then return end
 if mem then
  d.text(k.."-used",x,y+h-46,w*.49,36,"已用  "..capacity(a.ramGiB and a.availableGiB and a.ramGiB-a.availableGiB),16,p.muted)
  d.text(k.."-free",x+w*.51,y+h-46,w*.49,36,"可用  "..capacity(a.availableGiB),16,p.muted,"right")
 else
  d.text(k.."-interval",x,y+h-46,w*.41,36,w<330 and "负载 1/5/15 分" or "负载  1 / 5 / 15 分",15,p.muted)
  d.text(k.."-load",x+w*.42,y+h-46,w*.58,36,load(a.load1).." / "..load(a.load5).." / "..load(a.load15),16,p.fg,"right")
 end
end
local function disk(d,a,x,y,w,h)
 local p=d.p;local c=ink(a,a.disk,d.metricInk[3],p)
 d.box("disk-panel",x,y,w,h)
 x=x+22;w=w-44
 d.section("disk",x,y+16,w,"hard-drive","磁盘空间",c,a.mount or "/")
 d.text("disk-value",x,y+55,w*.5,60,ui.pct(a.disk),42)
 d.text("disk-total",x+w*.51,y+68,w*.49,40,"共  "..capacity(a.diskGiB),16,p.muted,"right")
 if d.high and h>324 then
  d.text("disk-usage-label",x,y+h*.5-38,w*.49,28,"空间使用率",16,p.muted)
  d.text("disk-avail-percent",x+w*.5,y+h*.5-38,w*.5,28,a.disk and "剩余 "..ui.pct(100-a.disk) or "—",16,p.muted,"right")
 end
 d.meter("disk-meter",x,y+h*.5,w,a.disk,c,13)
 local used=a.freeGiB and a.diskGiB and a.diskGiB-a.freeGiB
 for i,item in ipairs({{"已用及保留",used,c},{"可用",a.freeGiB,p.muted}}) do
  local k="storage-"..i;local ty=y+h*.61+(i-1)*h*.17
  d.dot(k.."-dot",x+6,ty+17,9,item[3])
  d.text(k.."-name",x+22,ty,w*.5-24,34,item[1],17,p.muted)
  d.text(k.."-amount",x+w*.5,ty,w*.5,34,capacity(item[2]),19,p.fg,"right")
 end
end
local function network(d,a,x,y,w,h)
 local p=d.p
 d.box("network-panel",x,y,w,h)
 x=x+22;w=w-44
 d.section("network",x,y+16,w,"network","网络",p.info,a.interface or "")
 local block=(h-64)/2
 for i,m in ipairs({{"rx","arrow-down","接收",p.good},{"tx","arrow-up","发送",p.info}}) do
  local top=y+54+block*(i-1);local vals=a[m[1].."History"];local c=unavailable(a) and p.muted or m[4]
  d.icon(m[1].."-icon",x,top+6,19,m[2],c)
  d.text(m[1].."-name",x+25,top,60,32,m[3],17,p.muted)
  d.text(m[1].."-rate",x+88,top,w-88,32,rate(a[m[1].."Bps"]),21,p.fg,"right")
  trend(d,m[1].."-samples",x,top+40,w,block-53,vals,c,math.max(1,bounds(vals) or 0)*1.05)
 end
end
local function needs(a)
 return unavailable(a) or math.max(a.cpu or 0,a.memory or 0,a.disk or 0)>=90
end
local function preview(ctx,items,status,alerts)
 local d=DSC.canvas(ctx);local p,w,h=d.p,d.w,d.h
 d.head("server","服务器与 NAS",status,alerts>0 and p.warn or p.sub)
 if #items==0 then
  d.txt("empty",20,h/2-19,w-40,42,"添加第一台主机",26,p.fg,"center")
  if not d.low then d.txt("guide",20,h/2+30,w-40,28,"在 DSC 的卡片服务中设置 SSH 或指标地址",16,p.sub,"center") end
  return d.scene
 end
 local hosts={};local limit=d.low and 1 or d.high and 4 or 3
 for pass=1,2 do
  for _,a in ipairs(items) do
   if #hosts<limit and (not not needs(a))==(pass==1) then hosts[#hosts+1]=a end
  end
 end
 local order=DSC.ordered(ctx,{1,2,3},{1,2,3})
 local count=math.max(1,#order)
 local colors={DSC.metricInk(ctx,1),DSC.metricInk(ctx,2),DSC.metricInk(ctx,3)}
 local function metrics(a)
  local all={{"CPU",a.cpu,d.ink,a.history},{"内存",a.memory,p.purple,a.memoryHistory},{"磁盘",a.disk,p.good}}
  local visible={}
  for i,field in ipairs(order) do
   local m=all[field];m[3]=colors[field] or m[3];m.text=colors[field] or p.fg
   visible[i]=m
  end
  return visible
 end
 if #hosts==1 then
  local a=hosts[1];local y=d.low and (h-130)/2 or 54
  local live=not unavailable(a)
  d.txt("host",20,y,w-210,34,a.name,21)
  d.txt("freshness",w-188,y,168,34,freshness(a),15,health(a,p),"right")
  if not live and not (a.cpu or a.memory or a.disk) then
   d.icon("offline",20,y+65,30,"wifi-off",p.muted)
   d.txt("reason",62,y+58,w-82,44,a.age and "上次成功  "..ui.age(a.age) or "暂无可用采样",18,p.sub)
   return d.scene
  end
  local stack=h>=400 and not d.low
  local col=(w-40)/count;local pitch=(h-175)/count
  if #order==0 then d.txt("no-metrics",20,y+65,w-40,34,"未选择负载指标",18,p.sub) end
  for i,m in ipairs(metrics(a)) do
   local x=stack and 20 or 20+(i-1)*col;local top=y+44+(stack and (i-1)*pitch or 0)
   local width=stack and w-40 or col-14;local c=ink(a,m[2],m[3],p)
   -- A meter below the value needs 82 units plus a gap before the next row.
   local plot=stack and d.high and m[4] and #m[4]>1
   local side=stack and (plot or pitch<90)
   local labelWidth=side and 136 or width
   d.txt("name"..i,x,top,labelWidth,25,m[1],16,p.sub)
   d.txt("val"..i,x,top+25,labelWidth,46,ui.pct(m[2]),34,ink(a,m[2],m.text,p))
   if not d.low then
    if plot then
     DSC.trend(d.put,"plot"..i,x+146,top+5,width-146,pitch-33,m[4],c,{min=0,max=100,limit=3})
    elseif m[2] and side then d.meter("meter"..i,x+146,top+43,width-146,m[2]/100,c,7)
    elseif m[2] then d.meter("meter"..i,x,top+75,width,m[2]/100,c,7) end
   end
  end
  if d.high and DSC.field(ctx,4) then
   d.rule(h-52)
   for i,m in ipairs({{"rx","arrow-down",p.good},{"tx","arrow-up",p.blue}}) do
    local x=20+(i-1)*(w-40)/2
    d.icon(m[1],x,h-37,19,m[2],live and m[3] or p.muted)
    d.txt(m[1].."-rate",x+28,h-44,(w-40)/2-28,32,rate(a[m[1].."Bps"]),18)
   end
  end
  return d.scene
 end
 if d.tall then
  local y=56;local col=(w-40)/count;local pitch=math.min(234,(h-y-10)/#hosts)
  for i,a in ipairs(hosts) do
   local k="host"..i;local live=not unavailable(a) and (a.age or a.cpu or a.memory or a.disk)
   local tint=live and needs(a) and p.warn or health(a,p)
   d.rule(y)
   d.box(k.."-health",20,y+20,9,9,tint,4.5)
   d.txt(k.."-name",39,y+11,w-241,30,a.name,20)
   d.txt(k.."-error",w-195,y+14,175,26,freshness(a),15,tint,"right")
   local via=(a.via or "")..(a.mount and "  "..a.mount or "")
   if live then
    local visible=metrics(a)
    for j,m in ipairs(visible) do
     local x=20+(j-1)*col
     d.txt(k.."-val"..j,x,y+50,col-8,30,m[1].."  "..ui.pct(m[2]),19,ink(a,m[2],m.text,p))
     if d.high and m[2] then d.meter(k.."-meter"..j,x,y+82,col-12,m[2]/100,ink(a,m[2],m[3],p)) end
    end
    local first=visible[1];local history=first and first[4]
    if d.high and history and #history>1 then
     DSC.trend(d.put,k.."-plot",20,y+100,w-40,pitch-114,history,ink(a,first[2],first[3],p),{min=0,max=100,limit=1,fill=true})
    elseif via~="" then d.txt(k.."-via",20,y+97,w-40,26,via,16,p.sub) end
   else
    d.icon(k.."-offline",20,y+58,23,"wifi-off",p.muted)
    d.txt(k.."-last",55,y+57,w-75,28,a.age and "上次成功  "..ui.age(a.age) or "等待有效样本",17,p.sub)
    if via~="" then d.txt(k.."-via",55,y+91,w-75,26,via,15,p.muted) end
   end
   y=y+pitch
  end
  return d.scene
 end
 local col=math.min(150,w*.531/count);local right=w-20;local start=right-count*col
 local row=math.min(150,(h-92)/#hosts);local top=82
 local plot=d.high and w>=470
 d.txt("h-host",20,51,start-30,26,"主机",15,p.sub)
 if #order==0 then d.txt("h-status",start,51,col,26,"状态",15,p.sub,"right") end
 for i,m in ipairs(metrics(hosts[1])) do d.txt("h-"..i,start+(i-1)*col,51,col,26,m[1],15,p.sub,"right") end
 for i,a in ipairs(hosts) do
  local k="host"..i;local y=top+(i-1)*row;local mid=y+row/2
  local visible=metrics(a);local first=visible[1];local history=first and first[4]
  local draw=plot and history and #history>1 and not unavailable(a)
  local reserve=draw and math.min(140,start*.33) or 0
  d.rule(y)
  d.box(k.."-health",20,mid-4,8,8,health(a,p),4)
  local size=row>=65 and 21 or 17
  local center=mid-(d.high and row>=70 and 6 or 0)
  d.txt(k.."-name",37,mid-11,start-39-reserve,24,a.name,17)
  if not first or unavailable(a) or not (a.age or a.cpu or a.memory or a.disk) then
   d.txt(k.."-error",start,mid-11,count*col,24,freshness(a),16,health(a,p),"right")
  else
   if draw then DSC.trend(d.put,k.."-plot",start-reserve,mid-row*.3,reserve,row*.6,history,ink(a,first[2],first[3],p),{min=0,max=100,limit=2}) end
   for j,m in ipairs(visible) do
    local x=start+(j-1)*col
    d.txt(k.."-val"..j,x,center-size*.65,col,size*1.35,ui.pct(m[2]),size,ink(a,m[2],m.text,p),"right")
    if d.high and row>=70 and m[2] then d.meter(k.."-meter"..j,x+13,mid+21,col-13,m[2]/100,ink(a,m[2],m[3],p)) end
   end
  end
 end
 return d.scene
end
local function overview(d,a,id,x,y,w,h)
 local p=d.p;local k="host-"..id;local c=health(a,p)
 local online=a.age and not unavailable(a)
 local status=a.offline and "离线" or a.error and a.error~="" and "异常" or a.stale and "过期" or not online and "采集中" or (a.disk or 0)>=90 and "盘将满" or (a.memory or 0)>=90 and "内存高" or needs(a) and "高负载" or "在线"
 if online and needs(a) then c=p.warn end
 local tight=w<380;local pad=tight and 18 or 22
 d.box(k.."-panel",x,y,w,h,p.panel,20)
 d.action(k,x,y,w,h,a.name)
 x=x+pad;w=w-pad*2
 d.icon(k.."-icon",x,y+23,24,"server",p.muted)
 d.text(k.."-name",x+34,y+12,w-114,46,a.name,tight and 20 or 23)
 d.dot(k.."-dot",x+w-66,y+35,8,c)
 d.text(k.."-status",x+w-59,y+14,59,42,status,16,c,"right")
 if not online then
  d.icon(k.."-offline",x,y+h*.40,30,(a.offline or a.error) and "wifi-off" or "clock",c)
  d.text(k.."-reason",x,y+h*.40+35,w,38,freshness(a),18,c)
  d.text(k.."-retry",x,y+h*.40+71,w,28,a.age and "上次成功  "..ui.age(a.age) or "等待有效样本",15,p.muted)
 else
  local colors=d.metricInk
  local cols={{"CPU",a.cpu,colors[1]},{"内存",a.memory,colors[2]},{"磁盘",a.disk,colors[3]}}
  local col=(w+14)/3
  for i,m in ipairs(cols) do
   local xx=x+(i-1)*col;local cid=k.."-metric-"..i
   d.text(cid,xx,y+58,col-12,26,m[1],15,p.muted)
   d.text(cid.."-value",xx,y+84,col-9,40,ui.pct(m[2]),tight and 25 or 29,ink(a,m[2],p.fg,p))
   if not d.low then d.meter(cid.."-bar",xx,y+127,col-14,m[2],ink(a,m[2],m[3],p),5) end
  end
  local rates=h>=360 and d.high
  local top=d.low and 127 or h<280 and 138 or 147
  local chartW=(w-20)/2;local chartH=h-top-(rates and 155 or 99)
  for i,key in ipairs({"cpu","memory"}) do
   local cid=k.."-"..key;local left=x+(i-1)*(chartW+20)
   local history=a[i==1 and "history" or "memoryHistory"]
   local label=cols[i][1].." 趋势"
   if rates and chartW>=200 then label=label.."    峰值 "..ui.pct(bounds(history)) end
   d.text(cid.."-label",left,y+top,chartW,26,label,15,colors[i])
   if rates then trend(d,cid,left,y+top+33,chartW,chartH,history,colors[i],100)
   elseif history and #history>1 then d.plot(cid,left,y+top+33,chartW,chartH,history,colors[i],0,100,true)
   else d.text(cid.."-pending",left,y+top+30,chartW,chartH,history and #history>0 and "等待采样" or "暂无采样",14,p.muted,"center") end
  end
  if rates then
   local row=y+h-111
   d.icon(k.."-rx",x,row+9,20,"arrow-down",p.good);d.text(k.."-down",x+28,row,w*.5-30,40,rate(a.rxBps),18)
   d.icon(k.."-tx",x+w*.5,row+9,20,"arrow-up",p.info);d.text(k.."-up",x+w*.5+28,row,w*.5-28,40,rate(a.txBps),18)
  end
 end
 d.line(k.."-divider",x,y+h-50,w)
 if d.high then d.text(k.."-via",x,y+h-46,w*.59,40,(a.via or "Exporter").."   "..(a.mount or "/"),15,p.muted) end
 d.text(k.."-time",x+w*.6,y+h-46,w*.4-20,40,online and ui.age(a.age) or "详情",15,p.muted,"right")
 d.icon(k.."-more",x+w-16,y+h-34,16,"chevron-right")
end
local function fleet(ctx,d,items,alerts)
 local p,w,h=d.p,d.w,d.h;local state=ctx.state or {}
 local tab=ui.limit(state.filter,2);local shown={}
 for i,a in ipairs(items) do if tab==1 or needs(a) then shown[#shown+1]=i end end
 local size=6
 local pages=math.ceil(#shown/size);local page=ui.limit(state.page,pages)
 d.tabs({"全部主机  "..#items,"需关注  "..alerts},tab)
 if #shown==0 then return d.empty("暂时没有异常","主机断开或使用率达到 90% 时会列在这里","check") end
 if #shown>size and d.canScroll then
  -- Two complete landscape rows with one buffered row keep the dual plots under 256 nodes.
  local cols=d.portrait and 2 or 3;local gap=14;local pitch=d.portrait and 302 or 300
  local width=(w-56-gap*(cols-1))/cols
  local first,last,y=d.window("hosts-"..tab,84,h-172,math.ceil(#shown/cols),pitch,gap,d.portrait and 5 or 3)
  for row=first,last do
   for col=1,cols do
    local i=shown[(row-1)*cols+col]
    if i then overview(d,items[i],i,28+(col-1)*(width+gap),y,width,pitch-gap) end
   end
   y=y+pitch
  end
  d.endWindow();return d.finish()
 end
 local count=math.min(size,#shown-(page-1)*size)
 local cols=d.portrait and (count<3 and 1 or 2) or count==1 and 1 or count<=4 and 2 or 3
 local rows=math.ceil(count/cols);local gap=14
 local top=pages>1 and 137 or 84;local ch=(h-88-top-gap*(rows-1))/rows
 if pages>1 then
  d.text("range",28,78,w-275,46,"第 "..(size*(page-1)+1).."–"..math.min(#shown,page*size).." 台",18,p.muted)
  d.pager(page,pages,78)
 end
 for n=1,size do
  local i=shown[n+(page-1)*size];if not i then break end
  local row=math.floor((n-1)/cols);local across=math.min(cols,count-row*cols)
  local cw=(w-56-gap*(across-1))/across
  overview(d,items[i],i,28+(n-1)%cols*(cw+gap),top+row*(ch+gap),cw,ch)
 end
 return d.finish()
end
local function render(ctx)
 local d=ui.new(ctx);local p,w,h=d.p,d.w,d.h
 local items=(ctx.link or {}).items or {};local online,alerts=0,0;local st=ctx.state or {}
 for _,a in ipairs(items) do
  if a.age and not unavailable(a) then online=online+1 end
  if needs(a) then alerts=alerts+1 end
 end
 local selected=items[st.host or 0]
 if selected and st.name~=selected.name then selected=nil end
 local a=not d.small and (#items==1 and items[1] or selected)
 local status=#items==0 and "未添加" or online..(d.small and "/" or " / ")..#items.." 在线"
 if alerts>0 then status=status..(d.small and " · " or "  ·  ")..alerts.." 需关注" end
 if d.small and DSC then return preview(ctx,items,status,alerts) end
 local mode=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed";d.low=mode=="compact";d.high=mode=="detailed"
 d.title("服务器与 NAS",a and (a.via or "Exporter").."   ·   "..(a.mount or "/") or status,alerts>0 and not a and p.warn or p.muted,#items>0,"server",a and #items>1 and "fleet" or nil)
 if #items==0 then return d.empty("添加第一台主机","在 DSC 的卡片服务中设置 SSH 或指标地址") end
 if d.small then
  local chosen={}
  for pass=1,#items>4 and 2 or 1 do
   for _,v in ipairs(items) do if #chosen<4 and (#items<=4 or (not not needs(v))==(pass==1)) then chosen[#chosen+1]=v end end
  end
  return small(d,chosen)
 end
 -- Apply per-resource colours before health/threshold rules, in both views.
 local color=DSC and DSC.metricInk
 d.metricInk={color and color(ctx,1) or (DSC and DSC.ink(ctx,p.info)) or p.info,
              color and color(ctx,2) or p.violet,color and color(ctx,3) or p.good}
 if not a then return fleet(ctx,d,items,alerts) end
 local bottom=h-26
 local y=154
 d.dot("health",35,107,12,health(a,p))
 d.text("host",55,79,w*.50-60,50,a.name,28)
 d.text("updated",w*.58,85,w*.42-28,42,freshness(a),17,health(a,p),"right")
 local up=a.uptime and "运行 "..ui.elapsed(a.uptime) or ""
 if unavailable(a) then up=a.age and "上次成功  "..ui.age(a.age) or "" end
 d.text("sample-window",w*.50,121,w*.50-28,29,up,15,p.muted,"right")
 local samples=math.max(#(a.history or {}),#(a.memoryHistory or {}),#(a.rxHistory or {}))
 if d.high then d.text("samples",28,123,w*.48-28,29,samples>0 and "最近 "..samples.." 次采样" or (a.age and "等待下一次采样" or ""),15,p.muted) end
 if not a.age and not a.cpu and not a.memory and not a.disk and not a.rxBps and not a.txBps then
  local failed=unavailable(a)
  return d.empty(failed and "暂时无法读取主机" or "正在采集主机状态",failed and "检查网络和监控地址后刷新" or "收到两次采样后显示 CPU 和网速",failed and "wifi-off" or "activity")
 end
 local col=(w-72)/2;local height=(bottom-y-16)/2
 local lower=y+height+16
 compute(d,a,28,y,col,height,false)
 compute(d,a,44+col,y,col,height,true)
 disk(d,a,28,lower,col,height)
 network(d,a,44+col,lower,col,height)
 return d.finish()
end
local function event(ctx,e)
 if e.type~="action" then return end
 local id=e.id or "";local st=ctx.state or {};local filter=ui.limit(st.filter,2)
 local host=id:sub(1,5)=="host-" and tonumber(id:sub(6))
 if host then
  local a=((ctx.link or {}).items or {})[host]
  if a then return {filter=filter,page=st.page or 1,host=host,name=a.name} end
 elseif id=="fleet" then return {filter=filter,page=st.page or 1}
 elseif id=="tab-1" or id=="tab-2" then return {filter=id=="tab-1" and 1 or 2,page=1}
 elseif id=="page-next" or id=="page-prev" then return {filter=filter,page=math.max(1,(st.page or 1)+(id=="page-next" and 1 or -1))} end
end
local entry={render=render,on_event=event}
if DSC then return DSC.bind("servers",entry) end
return entry
