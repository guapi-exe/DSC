import {nativeData} from './nativeData';
import {nativeEvents,nativeWidgets} from './nativeWidgets';
// Shipped as modules/studio/view.lua. No source code is taken from a design field.
export const runtime=String.raw`-- DSC Studio / bounded, offline scene renderer
local function number(n)
  if type(n)=="number" and n==n and math.abs(n)<1e15 then return n end
end
local function table_or(t) return type(t)=="table" and t or {} end
local function source(c,p)
  local s,u=table_or(c.data.system),table_or(c.data.usage)
  local k=p.field
  if k=="cpu" then return number(s.cpuPercent) end
  if k=="memory" and number(s.memoryUsedMb) and (number(s.memoryTotalMb) or 0)>0 then return s.memoryUsedMb*100/s.memoryTotalMb end
  if k=="storage" and number(s.dataUsedMiB) and (number(s.dataTotalMiB) or 0)>0 then return s.dataUsedMiB*100/s.dataTotalMiB end
  if k=="temp" then return number(s.temperatureC) end
  if k=="wifi" then return number(s.wifiRssiDbm) end
  if k=="custom" then return p.value end
  if u.freshness=="unconfigured" or u.freshness=="error" then return end
  if k=="tokens" then return number(u.totalTokens) end
  if k=="requests" then return number(u.requests) end
  if k=="today" then
    for _,a in ipairs(table_or(u.windows)) do if a.period=="today" then return number(a.totalTokens) end end
  end
end
local function metric(k,n)
  if not n then return "—" end
  if k=="tokens" or k=="requests" or k=="today" then
    for _,u in ipairs({{1e9,"B"},{1e6,"M"},{1e3,"K"}}) do if n>=u[1] then return string.format("%.1f",n/u[1])..u[2] end end
  end
  return tostring(math.floor(n+.5))..(({cpu="%",memory="%",storage="%",temp="°C",wifi=" dBm"})[k] or "")
end
local function history(c,k)
  local values={}
  local s,u=table_or(c.data.system),table_or(c.data.usage)
  if k=="tokens" then
    if u.freshness=="unconfigured" or u.freshness=="error" then return values end
    local days=table_or(table_or(u.history).daily or u.daily)
    for i=math.max(1,#days-29),#days do
      local n=number(table_or(days[i]).totalTokens)
      if n then values[#values+1]=n end
    end
  else
    local t=table_or(s[k=="temp" and "temperatureHistory" or k.."History"])
    local samples={}
    for i=math.max(1,#t-59),#t do
      local p=table_or(t[i]);local v=number(k=="temp" and p.temperatureC or p.percent)
      if v and number(p.ageSeconds) and p.ageSeconds>=0 and p.ageSeconds<=60 then samples[#samples+1]={t=p.ageSeconds,v=v} end
    end
    table.sort(samples,function(a,b) return a.t>b.t end)
    for _,p in ipairs(samples) do values[#values+1]=p.v end
  end
  return values
end
${nativeData}
return function(doc)
  local function render(c)
    local small=c.surface=="preview" or (c.surface==nil and not c.focused)
    local layers=small and doc.preview or doc.detail
    local sx,sy=c.width/(small and 548 or 1024),c.height/(small and 322 or 768)
    local scale=math.min(sx,sy)
    local day=doc.theme=="light" or (doc.theme=="system" and c.theme=="light")
    local colors=day and {ink="#1E2227",soft="#616972",base="#FAFBFB",panel="#ECEFF1"} or {ink="#F4F5F5",soft="#ABB1B7",base="#1D1F22",panel="#2A2D31"}
    colors.accent=doc.accent
    if day then colors.rule,colors.blue,colors.purple,colors.mint,colors.amber="#D7DDE0","#235EA9","#7041AA","#126F58","#89580D"
    else colors.rule,colors.blue,colors.purple,colors.mint,colors.amber="#393D42","#82B7FF","#C2A2FF","#67D5B4","#F0BE70" end
    local nodes,actions,cache,measurements={},{},{},{}
    local win
    local function window() if not win then win=period(c) end;return win end
    local function node(id,kind,x,y,w,h,color)
      local n={id=id,type=kind,x=x*sx,y=y*sy,width=w*sx,height=h*sy,color=colors[color] or color}
      if kind=="icon" then
        local size=min(w,h)*scale
        n.x,n.y=n.x+(n.width-size)/2,n.y+(n.height-size)/2
        n.width,n.height=size,size
      elseif kind=="text" then n.y=n.y+h*(sy-scale)/2;n.height=h*scale end
      nodes[#nodes+1]=n;return n
    end
    local function text(id,x,y,w,h,color,value,font,align)
      local n=node(id,"text",x,y,w,h,color)
      n.fontSize,n.text,n.align=font*scale,value,align
    end
    local function action(id,x,y,w,h,label,nav)
      if small then return end
      local a={id=id,x=x*sx,y=y*sy,width=w*sx,height=h*sy,label=label,navigation=nav}
      if c.focused and c.actionFocus==#actions and not c.touchNavigation then
        local f=node("focus","rect",x,y,w,h,"ink")
        f.motion,f.opacity,f.radius="action-focus",.12,12*scale
      end
      actions[#actions+1]=a
    end
    ${nativeWidgets}
    if not small then
      node("back-fill","rect",20,14,92,40,"panel").radius=11*scale
      text("back-label",20,23,92,25,"soft","‹ 返回",16,"center")
      text("title",133,15,851,44,"ink",doc.name,27,"left")
      action("back",18,12,96,44,"返回","home")
    end
    for _,p in ipairs(layers) do
      local k,id,x,y,w,h=p.kind,p.id,p.x,p.y,p.w,p.h
      if k=="icon" then
        local a=node(id,"icon",x,y,w,h,p.color);a.icon=p.glyph
        a.width,a.height=math.min(w,h)*scale,math.min(w,h)*scale
      elseif k=="progress" then
        local n=source(c,p)
        local a=node(id,"progress",x,y,w,h,p.color)
        a.value,a.radius,a.background=math.max(0,math.min(1,(n or 0)/100)),p.radius*scale,colors.panel
      elseif k=="line" or k=="rect" then
        node(id,"rect",x,y,w,h,p.color).radius=(k=="line" and 0 or p.radius)*scale
      elseif k=="bars" or k=="sparkline" then
        if not cache[p.field] then cache[p.field]=history(c,p.field) end
        local v=cache[p.field]
        if #v<(k=="bars" and 1 or 2) then text(id,x,y,w,h,"soft","—",math.min(18,h),"center")
        else
          local a=node(id,k,x,y,w,h,p.color)
          a.values={};for i=1,#v do a.values[i]=v[i] end
          a.strokeWidth,a.radius=math.max(1,2*scale),p.radius*scale
          if k=="sparkline" and (p.field=="cpu" or p.field=="memory") then a.rangeMin,a.rangeMax=0,100 end
        end
      elseif k=="counter" then
        node(id.."-base","rect",x,y,w,h,"panel").radius=p.radius*scale
        local f=math.min(p.font,h*.65)
        text(id,x,y+(h-f*1.3)/2,w,math.min(h,f*1.3),p.color,p.text.."  "..tostring(number(c.state[id]) or 0),f,"center")
        action(id,x,y,w,h,p.text)
      elseif k=="date" or k=="clock" or k=="text" or k=="metric" then
        local value=p.text
        if k=="clock" then value=(c.now or ""):sub(p.text=="seconds" and 18 or 12,(p.text=="ss" or p.text=="seconds") and 19 or 16)
        elseif k=="date" then value=formatDay(c.now or "",p.text)
        elseif k=="metric" then value=display(c,p,window,measurements)..p.text end
        text(id,x,y,w,h,p.color,value=="" and "—" or value,p.font,p.align)
      else paint(p) end
    end
    return {width=c.width,height=c.height,background=colors.base,nodes=nodes,actions=actions}
  end
${nativeEvents}  return {render=render,on_event=on_event}
end
`;
