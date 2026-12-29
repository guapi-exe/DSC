-- A deterministic, offline lane example. No host addresses or network access.
local ui = require("ui")
local total = 1000
local function name(n) return string.format("模拟主机  %04d", n) end
local function cpu(n) return (n * 17 + 11) % 100 end
local function ram(n) return (n * 47 + 9) % 100 end
local function tile(d, n, x, y, width)
  local p, k = d.p, "node-"..n
  local color = cpu(n)>=85 and p.warn or p.good
  d.box(k.."-box", x, y, width, 110, p.panel, 16)
  d.dot(k.."-signal", x+21, y+23, 10, color)
  d.text(k.."-name", x+43, y+9, width-88, 38, name(n), 20)
  d.text(k.."-cpu", x+21, y+46, 132, 35, "CPU  "..cpu(n).."%", 17, p.muted)
  d.text(k.."-ram", x+width-154, y+46, 132, 35, "内存  "..ram(n).."%", 17, p.muted, "right")
  d.meter(k.."-bar", x+21, y+86, width-42, cpu(n), color, 5)
  d.action(k, x, y, width, 110, name(n))
end
local function render(ctx)
  local d = ui.new(ctx)
  local w, h, p = d.w, d.h, d.p
  local state = ctx.state or {}
  local n = tonumber(state.host) or 0
  if d.small then
    d.title("列表实验室", "离线示例", nil, false, "server")
    d.text("count",24,70,w-48,82,"1,000",62)
    d.text("hint",24,158,w-48,40,"台模拟主机",20,p.muted)
    d.line("split",24,226,w-48)
    d.text("link",24,241,w-48,52,"打开列表，试试滑动与返回",18,p.muted)
  elseif n>=1 and n<=total then
    d.title(name(n),"模拟数据",p.muted,false,"server","list")
    local side=(w-64)/2
    for i,info in ipairs({{"CPU 使用率",cpu(n),p.good},{"内存占用",ram(n),p.info}}) do
      local x = 24+(i-1)*(side+16)
      d.box("metric-"..i,x,98,side,224,p.panel,18)
      d.text("label-"..i,x+26,118,side-52,42,info[1],22,p.muted)
      d.text("value-"..i,x+26,165,side-52,90,info[2].."%",56)
      d.meter("fill-"..i,x+26,282,side-52,info[2],info[3],7)
    end
    d.text("hint",24,346,w-48,46,"返回列表后，看看是否还停在这一行。",20,p.muted)
    d.button("return-list",24,h-86,204,58,"返回列表",true)
  else
    local columns = d.portrait and 2 or 3
    local rows = math.ceil(total/columns)
    local pitch, gap, top, height = 124, 14, 84, h-174
    local width=(w-48-(columns-1)*gap)/columns
    local per = math.floor((height+gap)/pitch)
    local pages = math.ceil(rows/per)
    local page = math.min(pages,math.max(1,state.page or 1))
    local first,last,y = (page-1)*per+1,math.min(rows,page*per),top
    d.title("列表实验室","1,000 台  ·  模拟数据",p.muted,false,"server")
    if d.canScroll then first,last,y=d.window("hosts",top,height,rows,pitch,gap) end
    for row=first,last do
      for col=1,columns do
        local index=(row-1)*columns+col
        if index<=total then tile(d,index,24+(col-1)*(width+gap),y,width) end
      end
      y=y+pitch
    end
    if d.canScroll then d.endWindow() end
    d.line("bottom",24,h-72,w-48)
    if d.canScroll then
      d.text("usage",24,h-62,w-48,48,"上下滑动或转动滚轮，点按查看详情",18,p.muted,"center")
    else
      d.button("prev",24,h-62,132,48,"上一页",false)
      d.text("page",174,h-62,w-348,48,page.." / "..pages,18,p.muted,"center")
      d.button("next",w-156,h-62,132,48,"下一页",false)
    end
  end
  return d.finish()
end
local function on_event(ctx,event)
  if event.type~="action" then return end
  local id=event.id or ""
  local page=(ctx.state or {}).page or 1
  local i=id:sub(1,5)=="node-" and tonumber(id:sub(6))
  if i and i>=1 and i<=total and i%1==0 then return {host=i,page=page} end
  if id=="list" or id=="return-list" then return {host=0,page=page} end
  if id=="prev" or id=="next" then
    local d=ui.new(ctx)
    local pages=math.ceil(total/((d.portrait and 2 or 3)*math.floor((d.h-160)/124)))
    page=math.min(page,pages)
    return {host=0,page=math.max(1,math.min(pages,page+(id=="prev" and -1 or 1)))}
  end
end
return {render=render,on_event=on_event}
