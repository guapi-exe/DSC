export const nativeWidgets=String.raw`    local function paint(p)
      local k,id=p.kind,p.id
      local color=colors[p.color] or p.color
      local x0,y0=p.x,p.y;local ax,ay,sz=1,1,1
      local function box(w,h) ax,ay=p.w/w,p.h/h;sz=min(ax,ay) end
      local function key(tag) return tag=="" and id or id.."-"..tag end
      local function rect(tag,x,y,w,h,fill,r,move)
        local n=node(key(tag),"rect",x0+x*ax,y0+y*ay,w*ax,h*ay,fill)
        n.radius=(r or 0)*sz*scale
        if move then n.motion="selection" end
      end
      local function mark(tag,x,y,w,h,fill,r)
        local n=node(key(tag),"rect",x0+(x+w/2)*ax,y0+(y+h/2)*ay,0,0,fill)
        n.width,n.height=w*sz*scale,h*sz*scale
        n.x,n.y=n.x-n.width/2,n.y-n.height/2
        n.radius=r*sz*scale
      end
      local function label(tag,x,y,w,value,f,fill,align)
        local h=f*1.36*sz
        text(key(tag),x0+x*ax,y0+y*ay-h/2,w*ax,h,fill or "ink",value,f*sz,align or "left")
      end
      local function icon(tag,x,y,size,glyph,fill)
        local r=size*sz/2
        local n=node(key(tag),"icon",x0+x*ax-r,y0+y*ay-r,2*r,2*r,fill or "ink")
        n.icon=glyph
      end
      local function hit(tag,x,y,w,h,name)
        if small then return end
        action(key(tag),x0+x*ax,y0+y*ay,w*ax,h*ay,name)
      end
      local function empty(msg)
        text(id,x0,y0+max(0,p.h/2-14),p.w,min(28,p.h),"soft",msg,min(17,p.w/11,p.h*.65),"center")
      end
      if k=="week" or k=="month" then
        local now=parse(c.now);if not now then return empty("等待校时") end
        local full=k=="month";box(full and 455 or 504,full and 394 or 75)
        local width=full and 65 or 72
        local offset=full and not small and min(120,max(-120,floor(number(c.state[id]) or 0))) or 0
        local y,m=parts(now);local shifted=m-1+offset
        y,m=y+floor(shifted/12),shifted%12+1
        local first=full and serial(y,m,1) or now;local start=first-weekday(first)
        if full then
          if not small then
            icon("prev",27,26,22,"chevron-left","soft");icon("next",428,26,22,"chevron-right","soft")
            hit("prev",0,0,54,52,"上个月");hit("now",67,0,321,52,"回到本月");hit("next",401,0,54,52,"下个月")
          end
          label("title",56,26,343,y.." 年 "..m.." 月",23,"ink","center");rect("line",9,100,437,1,"rule")
        end
        for i=0,6 do label("weekday"..i,i*width,full and 76 or 13,width,week[i+1],full and 17 or 15,i==weekday(now) and offset==0 and color or "soft","center") end
        for i=0,(full and 41 or 6) do
          local _,mo,d=parts(start+i)
          local x,cy=(i%7+.5)*width,full and 128+floor(i/7)*48 or 51
          local active=now==start+i
          if active then mark("active",x-21,cy-20,42,40,color,14) end
          label("d"..i,x-width/2,cy,width,tostring(d),full and 21 or 20,active and "base" or (full and mo~=m) and "soft" or "ink","center")
        end
        return
      end
      if k=="dayline" then
        local now=c.now or "";local h,m=tonumber(now:sub(12,13)),tonumber(now:sub(15,16))
        if not h or not m then return empty("等待校时") end
        box(946,153);local elapsed=h*60+m;local left=1440-elapsed
        label("label",0,19,460,"今日已过  "..floor(elapsed/14.4).."%",23)
        label("remaining",465,19,481,"还剩 "..floor(left/60).." 小时 "..left%60 .." 分",20,"soft","right")
        local pos=9+928*elapsed/1440
        for i=0,48 do
          local x,len=9+i*928/48,i%6==0 and 38 or i%2==0 and 24 or 13
          rect("tick"..i,x-2,84-len/2,4,len,x<pos and color or "rule",2)
          if i%6==0 then label("hr"..i,min(914,max(0,x-16)),134,32,string.format("%02d",i/2),17,"soft","center") end
        end
        rect("now",pos-3,55,6,58,color,3);return
      end
      if k=="tracker" then
        box(424,98)
        rect("plate",0,0,424,98,"panel",18)
        label("name",22,26,208,p.text~="" and p.text or "累计次数",17,"soft")
        label("",21,62,208,tostring(valid(c.state[id]) or 0),34)
        mark("less-btn",261,20,58,58,"base",17);mark("more-btn",341,20,58,58,color,17)
        icon("less-icon",290,49,24,"minus",(valid(c.state[id]) or 0)>0 and "ink" or "soft")
        icon("more-icon",370,49,25,"plus","base")
        hit("",336,13,68,72,"增加一次");hit("less",256,13,68,72,"减少一次");return
      end
      if k=="monitor" or k=="trace" then
        local full=k=="monitor"
        box(full and 966 or 498,full and 288 or 130)
        local fields,names={"cpu","memory","temp"},{"处理器","内存","温度"}
        local idx=full and not small and number(c.state[id]) or nil
        if not fields[idx] then idx=({cpu=1,memory=2,temp=3})[p.field] or 1 end
        local field=fields[idx];local series=seriesFor(c,field,measurements)
        local vs,xs=series.vs,series.xs
        local tint=full and ({"mint","blue","amber"})[idx] or color
        local function unit(v) return round(v)..(field=="temp" and "°C" or "%") end
        if full then
          if not small then
            rect("track",0,0,336,50,"panel",14);rect("selected",4+110*(idx-1),4,108,42,"base",11,true)
            for i=1,3 do
              label("tab"..(i-1),4+(i-1)*110,25,108,names[i],19,idx==i and "ink" or "soft","center")
              hit(tostring(i),(i-1)*112,0,112,50,names[i].."趋势")
            end
          else label("name",0,25,330,names[idx].." · 近 60 秒",21) end
          if #vs>0 then
            label("average",382,25,270,"均值  "..unit(series.sum/#vs),19,"soft","right")
            label("peak",671,25,291,"峰值  "..unit(series.high),19,"ink","right")
          end
        else
          label("title",0,12,255,(idx==1 and "CPU" or names[idx]).." · 近 60 秒",15,"soft")
          if #vs>0 then label("peak",267,12,231,"峰值  "..unit(series.high),14,"soft","right") end
        end
        local x,y,w,h=full and 4 or 3,full and 80 or 36,full and 878 or 492,full and 167 or 66
        local hi=field=="temp" and #vs>0 and ceil(series.high/5)*5+5 or 100
        local lo=field=="temp" and #vs>0 and floor(series.low/5)*5-5 or 0
        if #vs<2 then label("wait",0,y+h/2,full and 950 or 498,"等待采样",full and 18 or 15,"soft","center")
        else
          for i=0,2 do
            rect("line"..i,x,y+h*i/2,w,1,"rule")
            if full then label("level"..i,884,y+h*i/2,78,unit(hi-(hi-lo)*i/2),16,"soft","right") end
          end
          local chart=node(key("curve"),"sparkline",x0+x*ax,y0+y*ay,w*ax,h*ay,tint)
          chart.values,chart.xValues,chart.rangeMin,chart.rangeMax=vs,xs,lo,hi
          chart.background,chart.strokeWidth=colors.base,(full and 3 or 2.4)*sz*scale
          local cx,cy=x+w*xs[#xs],y+h*(1-max(0,min(1,(vs[#vs]-lo)/(hi-lo))))
          local r=full and 4 or 3;mark("latest",cx-r,cy-r,2*r,2*r,tint,r)
        end
        for i=0,4,(full and 1 or 2) do
          local tx=i==0 and 0 or i==4 and x+w-83 or x+w*i/4-42
          label("time"..i,tx,full and 274 or 119,83,i==4 and "现在" or (60-i*15).." 秒前",full and 16 or 13,"soft",i==0 and "left" or i==4 and "right" or "center")
        end
        return
      end
      local win=window()
      if k=="mix" then
        local wide=not small;local w=wide and 920 or 498;box(w,wide and 88 or 68)
        local cell,thick=w/4,wide and 9 or 6
        if not win.split or not win.total or win.total==0 then rect("track",0,0,w,thick,"rule",3) end
        local left=0
        for i=0,3 do
          local tint=splitColors[i+1];local amount=win.split and win.split[i+1]
          local ratio=amount and win.total>0 and amount/win.total or 0
          local x=i*cell
          if ratio>0 then
            local len=w*ratio
            rect("part"..i,left,0,max(0,len-min(1,len*.08)),thick,tint,1);left=left+len
          end
          local cy=wide and 34 or 25
          mark("key"..i,x,cy-3,7,7,tint,3)
          label("name"..i,x+13,cy,cell-14,splitLabels[i+1],wide and 18 or 14,"soft")
          label("value"..i,x,wide and 68 or 52,cell-3,compact(amount),wide and 26 or 19,tint)
          if wide and win.total and win.total>0 and win.split then label("ratio"..i,x+125,68,69,string.format("%.1f%%",round(ratio*1000)/10),16,"soft","right") end
        end
        return
      end
      if k=="daily" then
        local full=not small;local w,top,h=full and 958 or 498,full and 62 or 0,full and 90 or 57
        box(w,full and 183 or 84)
        local peak,span=win.peak,win.span
        if full then
          label("title",0,24,199,"每日用量",22)
          if peak>0 then label("peak",205,24,297,"单日峰值  "..compact(peak),17,"soft") end
          label("source",519,24,200,win.status,16,"soft","right")
          rect("track",746,0,212,48,"panel",14)
          rect("selected",span==7 and 750 or 852,4,102,40,"base",11,true)
          for i=0,1 do
            local n=i==0 and 7 or 30
            label("tab"..i,750+102*i,24,102,n.." 天",18,n==span and "ink" or "soft","center")
            hit(tostring(n),746+106*i,0,106,48,"近 "..n.." 天")
          end
        end
        if win.seen==0 then
          label("empty",0,top+h*.6,w,win.unavailable and "等待同步用量" or "暂无每日记录",full and 18 or 15,"soft","center");return
        end
        if full then rect("guide",0,top+h/2,w,1,"rule") end
        local splits,layered,series={},true,{}
        for i=1,span do
          local row=win.rows[i]
          if row then
            splits[i]=breakdown(row.split,row.totalTokens)
            if row.totalTokens>0 and not splits[i] then layered=false end
          end
        end
        for j=1,(layered and 4 or 1) do
          local row={label=layered and splitLabels[j] or "Token",color=layered and colors[splitColors[j]] or color,values={}}
          for i=1,span do
            local item=win.rows[i]
            row.values[i]=item and (layered and (splits[i] and splits[i][j] or 0) or item.totalTokens)/max(1,peak) or -1
          end
          series[j]=row
        end
        local step=w/span
        if span==7 then
          local bw=step*.55
          for i=0,6 do
            local bottom=top+h
            for j,row in ipairs(series) do
              local len=row.values[i+1]*h
              if len>0 then bottom=bottom-len;rect("bar"..i.."-"..(j-1),step*(i+.5)-bw/2,bottom,bw,len,row.color) end
            end
            label("date"..i,i*step,full and 170 or 73,step,dayLabel(win.latest-6+i),full and 16 or 13,"soft","center")
          end
        else
          local chart=node(key("bars"),"usage-chart",x0,y0+top*ay,w*ax,h*ay,color)
          chart.series,chart.variant=series,"stacked"
        end
        for i=0,span-1 do
          local row=win.rows[i+1]
          if not row or row.totalTokens==0 then rect("gap"..i,(i+.2)*step,top+h-2,step*.6,2,row and color or "rule",1) end
        end
        if span~=7 then
          for i=0,4,(full and 1 or 2) do
            local txt=dayLabel(win.latest-span+1+round((span-1)*i/4))
            label("date"..i,max(0,min(w-76,w*i/4-38)),full and 170 or 73,76,txt,full and 16 or 13,"soft",i==0 and "left" or i==4 and "right" or "center")
          end
        end
        return
      end
      if k=="year" then
        box(958,141)
        local a=table_or(table_or(c.data.usage).activityYear)
        if win.unavailable or a.coverage=="unknown" or not a.year or a.year<1970 or a.year>9999 or not next(table_or(a.values)) then return empty("暂无年度活动") end
        local start=jan(a.year);local len=jan(a.year+1)-start
        local offset,last=weekday(start),parse(a.to) or win.latest
        local peak,active,vs=1,0,{}
        for i=1,len do peak=max(peak,valid(a.values[i]) or 0) end
        for i=1,len do
          local n=valid(a.values[i])
          vs[i]=last and start+i-1>last and -2 or not n and -1 or n>0 and .05+.95*math.sqrt(n/peak) or 0
          if vs[i]>0 then active=active+1 end
        end
        local ramp=day and {"#DFE5EF","#B5D0F1","#77AAE8","#447FCD",color} or {"#333A45","#334F76","#426DA6","#5991CF",color}
        label("name",0,17,220,a.year.." 年活动",20)
        label("count",0,55,213,"活跃 "..active.." 天",18,"soft")
        label("low",0,114,34,"少",14,"soft")
        for i=0,4 do mark("key"..i,27+i*21,107,14,14,ramp[i+1],3) end
        label("high",138,114,50,"多",14,"soft")
        for i=0,11 do
          local d=serial(a.year,i+1,1)-start
          label("month"..i,205+floor((d+offset)/7)*753/ceil((len+offset)/7),15,53,(i+1).."月",15,"soft")
        end
        local grid=node(key("grid"),"heatmap",x0+205*ax,y0+40*ay,753*ax,100*ay,"soft")
        grid.values,grid.startWeekday,grid.cellGap,grid.palette=vs,offset,2.7*sz*scale,ramp
      end
    end
`;
export const nativeEvents=String.raw`  local function on_event(c,e)
    if e.type~="action" or type(e.id)~="string" then return end
    local state,matched={},false
    for _,p in ipairs(doc.detail) do
      local id,k=p.id,p.kind
      local n=number(c.state[id]) or 0
      if k=="counter" or k=="tracker" then
        if e.id==id then n=n+1;matched=true
        elseif k=="tracker" and e.id==id.."-less" then n=max(0,n-1);matched=true end
        state[id]=n
      elseif k=="month" then
        if e.id==id.."-now" then n=0;matched=true
        elseif e.id==id.."-prev" then n=max(-120,n-1);matched=true
        elseif e.id==id.."-next" then n=min(120,n+1);matched=true end
        state[id]=n
      elseif k=="monitor" then
        for i=1,3 do if e.id==id.."-"..i then n=i;matched=true end end
        if n>=1 and n<=3 then state[id]=n end
      elseif k=="daily" then
        local span=state.span or c.state.span
        if e.id==id.."-7" then span=7;matched=true end
        if e.id==id.."-30" then span=30;matched=true end
        state.span=span==7 and 7 or 30
      end
    end
    if matched then return state end
  end
`;
