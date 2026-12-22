-- BEGIN shared detail navigation (tools/sync_detail_navigation.py)
local nav_themes = {
    dark={rail="#141416",edge="#2C2C2F",selected="#323235",line="#38383F",fg="#FAFAFB",muted="#ADADB5",focus="#E4E4E8"},
    light={rail="#E8E8EB",edge="#D3D3D7",selected="#D1D1D6",line="#D4D5D8",fg="#141518",muted="#56585F",focus="#25252A"}
}
local function detail_back(d,theme,id,navigation)
    local p=nav_themes[theme] or nav_themes.dark
    d.box(id.."-fill",20,14,92,40,p.rail,11)
    d.text(id.."-label",20,22.5,92,25,"‹ 返回",16,p.muted,"center")
    d.action(id,18,12,96,44,"返回",nil,navigation)
end
local function detail_tabs(d,theme,items,section,prefix,marker)
    local p=nav_themes[theme] or nav_themes.dark
    local x,y,gap=28,714,5
    local width=1024-2*x
    local w=(width-(#items-1)*gap)/#items
    d.box("tabs-rule",x,704,width,1,p.line,0)
    d.box("usage-section-rail-edge",x,y,width,44,p.edge,13)
    d.box("usage-section-rail",x+1,y+1,width-2,42,p.rail,12)
    local selected=1
    for i,item in ipairs(items) do if item[1]==section then selected=i end end
    d.box(marker,x+(selected-1)*(w+gap)+4,y+4,w-8,36,p.selected,10,"selection")
    for i,item in ipairs(items) do
        local left=x+(i-1)*(w+gap)
        local id=prefix..item[1]
        d.text(id.."-label",left+2,y+10.5,w-4,25,item[2],16,i==selected and p.fg or p.muted,"center")
        d.action(id,left,y,w,44,item[2]).tabSelected=i==selected
    end
end
-- Portrait lays out the same controls in a 1024 x 1360 design space. Transforms
-- operate on both nodes and actions; a touched row and its focus never diverge.
local function portrait_page(draw,arrange)
    return function(ctx)
        local w,h=ctx.width,ctx.height
        if w>=h or ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused) then return draw(ctx) end
        ctx.width,ctx.height=1024,768
        local scene=draw(ctx)
        ctx.width,ctx.height=w,h
        local unit=math.min(w/1024,h/1360)
        local left,top=(w-unit*1024)/2,(h-unit*1360)/2
        local function place(n)
            local x,y=n.x,n.y
            local dx,dy,k
            if y<64 then dx,dy,k=0,18,1
            elseif y>=700 then dx,dy,k=0,576,1 end
            if arrange then
                local a,b,c=arrange(ctx,n,x,y)
                if a~=nil then dx,dy,k=a,b,c end
            end
            if dx==nil then dx,dy,k=0,260,1 end
            k=k or 1
            n.x,n.y=left+(dx+x*k)*unit,top+(dy+y*k)*unit
            n.width,n.height=n.width*k*unit,n.height*k*unit
            for _,key in ipairs({"fontSize","radius","focusInset","strokeWidth","knobRadius","cellGap"}) do
                if n[key] then n[key]=n[key]*k*unit end
            end
        end
        for _,n in ipairs(scene.nodes) do place(n) end
        for _,a in ipairs(scene.actions or {}) do place(a) end
        scene.width,scene.height=w,h
        return scene
    end
end
-- END shared detail navigation
-- DSC local notes: one data source, compact preview and touch/wheel detail.
local light={bg="#F6F6F5",panel="#FFFFFF",rail="#EBEBEA",select="#DADAD9",line="#CFCFCD",fg="#202020",muted="#626260",blue="#306A99",green="#366E54",amber="#895E20"}
local dark={bg="#19191B",panel="#232325",rail="#202023",select="#38383B",line="#424245",fg="#F3F3F2",muted="#ACACAD",blue="#8DBADE",green="#90C6A8",amber="#E4BB75"}
local function cut(s,n) s=tostring(s or "");local at=utf8.offset(s,n+1);return at and s:sub(1,at-1).."…" or s end
-- A soft wrap never inserts a byte. Positions are codepoint boundaries, so
-- every rendered row maps back to exactly one range of the original note.
local default_widths={}
for c=32,126 do
 local ch=string.char(c)
 default_widths[c-31]=(" ilI.,:;!|'" ):find(ch,1,true) and 8 or ("W@Mm%#"):find(ch,1,true) and 24 or 16
end
default_widths[96]=24
local function flow(text,width,metrics,collect)
 local lines,origins={},{}
 local start,used,count=1,0,0
 local cell=metrics[96]
 for byte,cp in utf8.codes(text) do
  local w=cp>=127 and cell or metrics[cp-31] or cell
  if cp==10 or used+w>width then
   lines[#lines+1]=text:sub(start,byte-1)
   if collect then origins[#lines+1]=count+(cp==10 and 1 or 0) end
   if cp==10 then start=byte+1;used=0 else start=byte;used=w end
  else used=used+w end
  count=count+1
 end
 origins[1]=0
 lines[#lines+1]=text:sub(start)
 return lines,origins
end
local function rows(text,limit)
 if not text or text=="" then return {} end
 return (flow(text,24*limit,default_widths,false))
end
local function canvas(ctx)
 local small=ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused)
 local sx,sy=ctx.width/(small and 548 or 1024),ctx.height/(small and 322 or ctx.noteDraft and ctx.height>ctx.width and 1360 or 768);local scale=math.min(sx,sy)
 local p=ctx.theme=="light" and light or dark
 local scene={width=ctx.width,height=ctx.height,background=small and p.panel or p.bg,nodes={},actions={}}
 local d={p=p,small=small,scene=scene};local focus
 function d.node(n) n.x,n.y,n.width,n.height=n.x*sx,n.y*sy,n.width*sx,n.height*sy;for _,key in ipairs({"fontSize","radius","focusInset","strokeWidth"}) do if n[key] then n[key]=n[key]*scale end end;scene.nodes[#scene.nodes+1]=n end
 function d.box(id,x,y,w,h,c,r,m) d.node({id=id,type="rect",x=x,y=y,width=w,height=h,color=c,radius=r or 0,motion=m}) end
 function d.text(id,x,y,w,h,value,size,color,align) d.node({id=id,type="text",x=x,y=y,width=w,height=h,text=tostring(value or ""),fontSize=size,color=color or p.fg,align=align or "left"}) end
 function d.action(id,x,y,w,h,label,command,nav)
  if not small and ctx.focused and ctx.actionFocus==#scene.actions then focus={x=x,y=y,w=w,h=h} end
  scene.actions[#scene.actions+1]={id=id,x=x*sx,y=y*sy,width=w*sx,height=h*sy,label=label,notes=command,navigation=nav}
  return scene.actions[#scene.actions]
 end
 function d.button(id,x,y,w,label,command,enabled)
  d.box(id.."-base",x,y,w,48,p.rail,10);d.text(id.."-label",x,y+9,w,30,label,19,enabled==false and p.muted or p.fg,"center"); if enabled~=false then d.action(id,x,y,w,48,label,command) end
 end
 function d.check(id,x,y,done)
  d.box(id.."-border",x,y,22,22,done and p.green or p.line,5)
  if done then d.box(id.."-mark",x+6,y+6,10,10,p.bg,2) else d.box(id.."-inner",x+2,y+2,18,18,p.panel,3) end
 end
 function d.finish()
  if not small then
   local a=focus or {x=18,y=12,w=96,h=44}
   d.node({id="notes-focus",type="rect",x=a.x+3,y=a.y+3,width=a.w-6,height=a.h-6,color=(nav_themes[ctx.theme] or nav_themes.dark).focus,radius=11,opacity=focus and .13 or 0,motion="action-focus",focusInset=3})
  end
  return scene
 end
 return d
end
local function ordered(ctx,section)
 local items={};for _,n in ipairs((ctx.notes or {}).notes or {}) do
  local show=(section=="archive" and n.archived) or (section~="archive" and not n.archived and (section=="all" or section=="pinned" and n.pinned or section=="tasks" and n.kind=="checklist"))
  if show then items[#items+1]=n end
 end
 table.sort(items,function(a,b) if a.pinned~=b.pinned then return a.pinned end;if a.updatedAt~=b.updatedAt then return (a.updatedAt or "")>(b.updatedAt or "") end;return a.id<b.id end)
 return items
end
local function progress(n) local done=0;for _,t in ipairs(n.tasks or {}) do if t.done then done=done+1 end end;return done,#(n.tasks or {}) end
local tabs={{"all","全部"},{"pinned","置顶"},{"tasks","待办"},{"archive","归档"}}
local per_group,task_rows,body_rows,line_width=5,5,8,25

local function render_preview(d,ctx,list)
 local p=d.p
 local n=list[1]
 d.text("preview-label",26,19,290,32,"桌面便签",22)
 d.text("preview-count",350,22,171,28,#list.." 条",17,p.muted,"right")
 d.box("preview-rule",26,64,496,1,p.line)
 if not n then
  d.text("preview-empty",26,113,496,52,"暂无便签",32)
  d.text("preview-help",26,177,496,36,"打开便签，轻点「新建」开始记录",20,p.muted)
  return d.finish()
 end
 local done,total=progress(n)
 d.box("preview-color",28,95,9,9,p[n.color] or p.muted,4)
 d.text("preview-kind",48,85,472,30,n.pinned and "置顶" or n.kind=="checklist" and "待办清单" or "文字便签",17,p.muted)
 d.text("preview-title",26,122,496,48,cut(n.title,15),32)
 if n.kind=="checklist" then
  local items={}
  for _,t in ipairs(n.tasks) do if not t.done then items[#items+1]=t end end
  if #items==0 then d.text("preview-done",27,183,494,40,total==0 and "暂无待办事项" or "全部待办已完成",22,p.muted) end
  for i=1,math.min(2,#items) do
   local y=182+(i-1)*36
   d.check("preview-check-"..i,28,y+4,false)
   d.text("preview-task-"..i,63,y,456,34,cut(items[i].text,21),21)
  end
 else
  local lines=rows(n.body,23)
  for i=1,math.min(2,#lines) do d.text("preview-line-"..i,27,181+(i-1)*35,494,34,lines[i],21,p.muted) end
 end
 d.box("preview-bottom-rule",26,271,496,1,p.line)
 d.text("preview-date",26,281,240,27,(n.updatedAt or ""):sub(1,10),16,p.muted)
 d.text("preview-progress",274,281,248,27,n.kind=="checklist" and done.." / "..total.." 已完成" or "文字便签",16,p.muted,"right")
 return d.finish()
end

local function split_at(text,pos)
 local at=utf8.offset(text,pos+1) or (#text+1)
 return text:sub(1,at-1),text:sub(at)
end
local function editing_text(e)
 if e.field=="title" then return e.note.title end
 if e.field=="task" then return e.note.tasks[e.task].text end
 return e.note.body
end
local function set_field(e,name,pos)
 e.field=name;e.cursor=pos or utf8.len(editing_text(e));e.composition="";e.page=1;e.top=nil
end
local function insert_text(e,addition,erase)
 local left,right=split_at(editing_text(e),e.cursor)
 if erase and e.cursor>0 then left=split_at(left,e.cursor-1) end
 local value=left..addition..right
 local limit=e.field=="title" and 96 or e.field=="task" and 160 or 4096
 if #value>limit then e.error="已达到此栏的长度上限";return false end
 if e.field=="title" then e.note.title=value elseif e.field=="task" then e.note.tasks[e.task].text=value else e.note.body=value end
 e.cursor=utf8.len(left..addition);return true
end
local function key_rows(mode)
 if mode=="num" then return {"1234567890","@#%&*()-+=",".,!?/:_"} end
 if mode=="sym" then return {"[]{}<>~^|",[=[;:'"\$@#&]=],".,!?/-_"} end
 return {"qwertyuiop","asdfghjkl","zxcvbnm"}
end
local function choices(ctx)
 if ctx.noteChoices then return ctx.noteChoices end
 -- A new card can still run against the old single-syllable service.
 local result={}
 for _,cp in utf8.codes(ctx.noteCandidates or "") do
  result[#result+1]={text=utf8.char(cp),used=#ctx.noteDraft.composition}
 end
 return result
end
local function take(e,item,extra)
 if not item then e.error="拼音未完成，可退格修改或保留字母";return false end
 if insert_text(e,item.text..(extra or "")) then
  e.composition=e.composition:sub(item.used+1);e.page=1;return true
 end
 return false
end
-- Widths in the 1024-unit design grid. The line touch area includes padding.
local function caret(line,widths,index,x)
 local at,advance=0,0
 for _,cp in utf8.codes(line) do
  local w=cp>=127 and widths[96] or widths[cp-31] or widths[96]
  if at==index or (x and x<advance+w/2) then break end
  at=at+1;advance=advance+w
 end
 return at,advance
end
local function layout(ctx,e,field)
 local text=field=="title" and e.note.title or field=="task" and e.note.tasks[e.task].text or e.note.body
 local metrics=ctx.noteWidths or default_widths
 local lines,starts=flow(text,846,metrics,true)
 local count=field=="title" and 1 or (ctx.height>ctx.width and 12 or 4)
 local pos=e.field==field and e.cursor or 0
 local current=1
 while starts[current+1] and starts[current+1]<=pos do current=current+1 end
 local top=math.max(1,current-count+1,math.min(current,#lines-count+1,e.field==field and e.top or 1))
 return lines,starts,metrics,count,current,top
end
local function place_cursor(ctx,e,field,row,x)
 local lines,starts,metrics,count,current,top=layout(ctx,e,field)
 local i=math.min(#lines,top+row-1)
 local offset=x and caret(lines[i],metrics,nil,x*884-18) or utf8.len(lines[i])
 if i<#lines and starts[i]+offset==starts[i+1] then offset=math.max(0,offset-1) end
 set_field(e,field,starts[i]+offset);e.top=top
end
local function move_vertical(ctx,e,step,scroll)
 local lines,starts,metrics,count,current,top=layout(ctx,e,e.field)
 local i=math.min(#lines,math.max(1,current+step))
 local _,x=caret(lines[current],metrics,e.cursor-starts[current])
 local offset=caret(lines[i],metrics,nil,x)
 if i<#lines and starts[i]+offset==starts[i+1] then offset=math.max(0,offset-1) end
 e.cursor=starts[i]+offset;e.top=math.min(i,math.max(1,#lines-count+1),math.max(1,top+(scroll and (i-current) or 0)))
end
local function title_for(note)
 local function first_line(text)
  for byte,c in utf8.codes(text) do
   if c>32 and c~=0x3000 then
    local end_at=text:find("\n",byte,true) or (#text+1)
    return cut(text:sub(byte,end_at-1),16)
   end
  end
 end
 return first_line(note.title) and note.title or (note.kind~="checklist" and first_line(note.body)) or ""
end
local function editor(d,ctx,e)
 local p=d.p
 local tall=ctx.height>ctx.width
 local extra=tall and 352 or 0
 local function icon(id,name,x,y,size,color)
  d.node({type="icon",id=id,icon=name,x=x-size/2,y=y-size/2,width=size,height=size,color=color or p.fg})
 end
 local function key(id,x,y,w,h,label,selected,symbol)
  d.box(id.."-bg",x+3,y+3,w-6,h-6,selected and p.select or p.panel,10)
  if symbol then icon(id.."-icon",symbol,x+w/2,y+h/2,26)
  else d.text(id.."-label",x+4,y+(h-32)/2,w-8,32,label,#label==1 and 24 or 19,p.fg,"center") end
  d.action(id,x,y,w,h,label)
 end
 detail_back(d,ctx.theme,"back")
 d.text("editor-heading",133,15,226,40,e.base and "编辑便签" or "新建便签",27)
 local composing=e.composition~=""
 local title=title_for(e.note)
 local valid=#title>0 and not composing
 for _,task in ipairs(e.note.tasks) do if #task.text==0 then valid=false end end
 local copy=e.conflict==true
 local saving={};for k,v in pairs(e.note) do saving[k]=v end
 saving.title=title
 if copy then saving.id=e.copyId end
 local save=copy and "另存副本" or "保存"
 d.box("edit-save-base",859,12,135,46,valid and p.fg or p.panel,11)
 d.text("edit-save-label",859,21,135,30,save,19,valid and p.bg or p.muted,"center")
 if valid then d.action("edit-save",859,12,135,46,save,
  {type="note.upsert",note=saving,expectedNote=not copy and e.base or nil,createOnly=copy or not e.base}) end
 local check=e.note.kind=="checklist"
 if check then
  if e.task>1 then key("task-prev",404,10,74,50,"上一项",false,"chevron-left") end
  d.text("task-count",479,20,155,32,"待办 "..math.min(e.task,#e.note.tasks).." / "..#e.note.tasks,18,p.muted,"center")
  if e.task<#e.note.tasks then key("task-next",634,10,74,50,"下一项",false,"chevron-right") end
  if #e.note.tasks<16 then key("task-add",720,10,118,50,"添加待办") end
 elseif not e.error then
  d.text("edit-count",555,22,278,30,utf8.len(e.note.body).." 字",17,p.muted,"right")
 end
 d.box("entry",30,74,964,248+extra,p.panel,14)
 d.box("entry-line",56,134,910,1,p.line)
 local function field(name,y,h,hint)
  local active=e.field==name
  local lines,starts,metrics,count,current,top=layout(ctx,e,name)
  for row=1,count do
   local i=top+row-1
   local ty=y+(row-1)*h
   local line=lines[i] or ""
   local id="field-"..name..(row==1 and "" or "-"..row)
   local empty=i==1 and line=="" and #lines==1
   d.text(id.."-text",56,ty+(h-35)/2,862,35,empty and hint or line,24,empty and p.muted or p.fg)
   if active and i==current then
    local _,x=caret(line,metrics,e.cursor-starts[i])
    d.box("entry-cursor",empty and 51 or 56+x,ty+(h-29)/2,2.5,29,p.blue,1)
   end
   d.action(id,38,ty,884,h,hint)
  end
  if active and #lines>count then
   local bh=math.max(10,(h*count-12)*count/#lines)
   d.box("entry-thumb",984,y+6+(h*count-12-bh)*(top-1)/(#lines-count),3,bh,p.muted,1.5)
  end
 end
 field("title",77,54,check and "标题" or "标题（选填）")
 if check and #e.note.tasks==0 then d.text("entry-empty",56,150,764,38,"添加一项待办",24,p.muted)
 else field(check and "task" or "body",141,44,check and "待办内容" or "正文") end
 local y=357+extra
 if e.error then d.text("edit-message",39,325+extra,940,29,e.error,17,p.amber)
 elseif composing then
  local py=ctx.noteSpelling or e.composition
  d.text("pinyin",40,325+extra,930,31,#py>65 and "…"..py:sub(-64) or py,#py>49 and 16 or 20,p.blue)
 end
 if composing then
  local items=choices(ctx)
  local start=(e.page-1)*6
  local count=math.min(6,#items-start)
  if count>0 then
   local letters=0
   for i=1,count do letters=letters+utf8.len(items[start+i].text) end
   local size=math.min(22,math.floor((784-12*count)/letters)-1)
   local gap=math.min(95,(784-letters*(size+1))/count)
   local x=30
   for i=1,count do
    local text=items[start+i].text
    local w=(size+1)*utf8.len(text)+gap
    if i==1 then d.box("cand-first",x+2,y+4,w-4,48,p.select,10) end
    d.text("cand-"..i.."-label",x,y+11,w,35,text,size,i==1 and p.blue or p.fg,"center")
    d.action("cand-"..i,x,y,w,56,text);x=x+w
   end
  else d.text("cand-help",40,y+14,686,32,"继续输入拼音",19,p.muted) end
  if e.page>1 then key("cand-prev",816,y,60,56,"上一组",false,"chevron-left") end
  if start+6<#items then key("cand-next",876,y,60,56,"下一组",false,"chevron-right") end
  key("cand-clear",936,y,60,56,"清空拼音",false,"x")
 else
  for i,v in ipairs(e.mode=="cn" and {"，","。","？","！","、","："} or {",",".","?","!","-",":"}) do
   local x=30+(i-1)*92
   d.text("punct-"..i.."-label",x,y+10,92,36,v,24,p.fg,"center");d.action("punct-"..i,x,y,92,56,v)
  end
  local dirs={{"left","左移","chevron-left"},{"right","右移","chevron-right"},{"up","上一行","arrow-up"},{"down","下一行","arrow-down"}}
  for i,a in ipairs(dirs) do key("kbd-"..a[1],670+(i-1)*81,y,81,56,a[2],false,a[3]) end
 end
 local keys=key_rows(e.mode)
 local num=e.mode=="num" or e.mode=="sym"
 local step=tall and 136 or 80
 local top=420+extra
 for r,row in ipairs(keys) do
  local offset=(1024-#row*96)/2
  for j=1,#row do
   local char=row:sub(j,j);if e.mode=="upper" then char=char:upper() end
   key("key-"..r.."-"..j,offset+(j-1)*96,top+(r-1)*step,96,step,char)
  end
 end
 local third=top+step*2
 if composing then key("kbd-separate",32,third,144,step,"分词 ' ")
 else key("kbd-shift",32,third,144,step,num and (e.mode=="num" and "#+=" or "123") or e.mode=="upper" and "小写" or "大写",e.mode=="upper") end
 key("kbd-erase",848,third,144,step,"退格",true,"delete")
 local cn=e.mode=="cn"
 local enter=composing and "保留字母" or e.field=="body" and "换行" or check and "下一项" or "正文"
 local bottom={{"num",num and (e.beforeNum=="cn" and "拼音" or "ABC") or "123",124},
   {"mode",cn and "ABC" or num and e.beforeNum=="cn" and "ABC" or "拼音",118},
   {"comma",cn and "，" or ",",90},{"space",composing and "选词" or cn and "空格 · 拼音" or "空格",346},
   {"period",cn and "。" or ".",90},{"enter",enter,192}}
 local x=32
 for _,a in ipairs(bottom) do key("kbd-"..a[1],x,top+step*3,a[3],step,a[2],a[1]=="enter");x=x+a[3] end
 return d.finish()
end
local function render(ctx)
 local d=canvas(ctx)
 local p,state=d.p,ctx.state or {}
 local section=state.section or "all"
 local list=ordered(ctx,d.small and "all" or section)
 if d.small then return render_preview(d,ctx,list) end
 local groups=math.max(1,math.ceil(#list/per_group))
 local group=math.max(1,math.min(state.listPage or 1,groups))
 local first=(group-1)*per_group+1
 local n=list[first]
 for i=first,math.min(#list,first+per_group-1) do
  if list[i].id==state.selected then n=list[i] end
 end

 detail_back(d,ctx.theme,"back","home")
 d.text("title",133,15,400,40,"桌面便签",27)
 if ctx.notes and ctx.notes.writable then
  d.button("edit-new",851,13,141,"新建",nil,#ctx.notes.notes<((ctx.notes.limits or {}).notes or 24))
 else d.text("storage",616,23,378,26,"便签服务只读或未就绪",16,p.muted,"right") end
 d.box("workspace",28,99,968,550,p.panel,14)
 d.box("column-line",321,118,1,510,p.line)
 d.text("index-heading",46,116,219,35,"便签列表",21)
 d.text("index-count",249,120,52,30,tostring(#list),18,p.muted,"right")
 for i=1,per_group do
  local item=list[first+i-1]
  if item then
   local y=164+(i-1)*76
   if n.id==item.id then d.box("selected-note",38,y,274,67,p.select,9,"selection") end
   d.text("item-title-"..item.id,51,y+5,249,34,cut(item.title,11),22)
   local done,total=progress(item)
   local meta=item.kind=="checklist" and done.." / "..total.." 已完成" or "文字便签"
   d.text("item-meta-"..item.id,51,y+39,249,25,(item.pinned and "置顶 · " or "")..meta,16,p.muted)
   d.action("note-"..item.id,38,y,274,67,item.title)
  end
 end
 if groups>1 then
  d.button("list-prev",41,586,86,"上一组",nil,group>1)
  d.text("group-page",132,594,82,32,group.." / "..groups,17,p.muted,"center")
  d.button("list-next",221,586,86,"下一组",nil,group<groups)
 end

 if n then
  local done,total=progress(n)
  local checklist=n.kind=="checklist"
  d.box("detail-color",350,134,10,10,p[n.color] or p.muted,5)
  d.text("detail-kind",374,121,300,35,checklist and "待办清单" or "文字便签",18,p.muted)
  d.text("detail-date",695,121,269,35,(n.updatedAt or ""):sub(1,10),18,p.muted,"right")
  local title=rows(n.title,19)
  d.text("detail-title",348,168,620,47,title[1],32)
  if title[2] then d.text("detail-title-wrap",348,208,620,47,cut(title[2],19),32) end
  local start=title[2] and 267 or 229
  d.box("content-rule",350,start,614,1,p.line)
  local lines=checklist and {} or rows(n.body,line_width)
  local pages=math.max(1,math.ceil(checklist and total/task_rows or #lines/body_rows))
  local page=math.max(1,math.min(state.contentPage or 1,pages))
  if checklist then
   for i=1,task_rows do
    local t=n.tasks[(page-1)*task_rows+i]
    if t then
     local y=start+10+(i-1)*52
     d.check("task-check-"..t.id,352,y+13,t.done)
     d.text("task-label-"..t.id,390,y+7,574,39,cut(t.text,24),23,t.done and p.muted or p.fg)
     if ctx.notes.writable then d.action("toggle-"..t.id,342,y,634,51,t.done and "恢复待办" or "完成待办",{type="task.toggle",noteId=n.id,taskId=t.id,done=not t.done}) end
    end
   end
  else
   for i=1,body_rows do
    local line=lines[(page-1)*body_rows+i]
    if line then d.text("body-line-"..i,349,start+15+(i-1)*34,616,34,line,23) end
   end
  end
  if (checklist and total==0) or (not checklist and #lines==0) then d.text("empty-body",349,start+18,616,36,checklist and "暂无待办事项" or "暂无正文",21,p.muted) end
  d.box("action-rule",349,575,616,1,p.line)
  if ctx.notes.writable then
   d.button("edit-open-"..n.id,604,587,82,"编辑")
   d.button("pin",348,587,117,n.pinned and "取消置顶" or "置顶",{type="note.pin",noteId=n.id,value=not n.pinned})
   d.button("archive",477,587,117,n.archived and "恢复便签" or "归档",{type="note.archive",noteId=n.id,value=not n.archived})
  end
  if pages>1 then
   d.button("content-prev",692,587,86,"上一页",nil,page>1)
   d.text("content-page",780,595,91,30,page.." / "..pages,17,p.muted,"center")
   d.button("content-next",875,587,88,"下一页",nil,page<pages)
  elseif checklist then d.text("task-progress",671,595,291,31,done.." / "..total.." 已完成",18,p.muted,"right") end
 else
  d.text("empty-title",350,307,613,50,"此分类暂无便签",30,p.fg,"center")
 end

 detail_tabs(d,ctx.theme,tabs,section,"tab-","tab-selection")
 return d.finish()
end

local function on_event(ctx,event)
 if event.type~="action" then return nil end
 local s={}
 for k,v in pairs(ctx.state or {}) do s[k]=v end
 local id=event.id or ""
 local e=ctx.noteDraft
 if e then
  if id=="back" then s._draft=false;return s end
  if id=="edit-save" then s.selected=e.conflict and e.copyId or e.note.id;s.section="all";s._draft=false;return s end
  e.error=nil
  local composing=e.composition~=""
  local items=choices(ctx)
  local first=items[(e.page-1)*6+1]
  local function finish(extra)
   if not composing then return extra==nil or insert_text(e,extra) end
   if not first or first.used~=#e.composition then e.error="请先选词，或按「保留字母」";return false end
   return take(e,first,extra)
  end
  if id:sub(1,6)=="field-" then
   if composing then e.error="请先选词或清空拼音"
   else
    local field=id:sub(7,11)=="title" and "title" or id:sub(7,10)=="task" and "task" or "body"
    if not event.fractionX then set_field(e,field)
    else place_cursor(ctx,e,field,tonumber(id:sub(12)) or 1,event.fractionX) end
   end
  elseif id=="task-prev" or id=="task-next" then
   if finish() then e.task=e.task+(id=="task-prev" and -1 or 1);set_field(e,"task") end
  elseif id=="task-add" then
   if finish() then e.note.tasks[#e.note.tasks+1]={id=ctx.newNoteId,text="",done=false};e.task=#e.note.tasks;set_field(e,"task") end
  elseif id=="kbd-mode" or id=="kbd-shift" or id=="kbd-num" then
   local num=e.mode=="num" or e.mode=="sym"
   if finish() then
    if id=="kbd-mode" then e.mode=(e.mode=="cn" or num and e.beforeNum=="cn") and "en" or "cn"
    elseif id=="kbd-shift" then e.mode=({cn="upper",en="upper",upper="en",num="sym",sym="num"})[e.mode]
    elseif num then e.mode=e.beforeNum or "cn"
    else e.beforeNum=e.mode;e.mode="num" end
   end
  elseif id=="kbd-erase" then
   if composing then e.composition=e.composition:sub(1,-2);e.page=1 else insert_text(e,"",true) end
  elseif id=="kbd-left" or id=="kbd-right" then e.cursor=math.max(0,math.min(utf8.len(editing_text(e)),e.cursor+(id=="kbd-left" and -1 or 1)))
  elseif id=="kbd-up" or id=="kbd-down" then
   if not composing and (not event.lines or e.field~="title") then move_vertical(ctx,e,(id=="kbd-up" and -1 or 1)*(event.lines or 1),event.lines) end
  elseif id=="kbd-enter" then
   if composing then take(e,{text=e.composition,used=#e.composition})
   elseif e.field=="body" then insert_text(e,"\n")
   elseif e.note.kind~="checklist" then set_field(e,"body")
   elseif #e.note.tasks==0 then e.note.tasks[1]={id=ctx.newNoteId,text="",done=false};e.task=1;set_field(e,"task")
   else e.task=e.field=="task" and e.task%#e.note.tasks+1 or 1;set_field(e,"task") end
  elseif id=="cand-clear" then e.composition="";e.page=1
  elseif id=="cand-next" or id=="cand-prev" then e.page=math.max(1,math.min(math.ceil(#items/6),e.page+(id=="cand-next" and 1 or -1)))
  elseif id:sub(1,5)=="cand-" or (id=="kbd-space" and composing) then take(e,items[(e.page-1)*6+(tonumber(id:sub(6)) or 1)])
  elseif id=="kbd-space" then insert_text(e," ")
  elseif id=="kbd-comma" or id=="kbd-period" or id:sub(1,6)=="punct-" then
   local idx=id=="kbd-comma" and 1 or id=="kbd-period" and 2 or tonumber(id:sub(7))
   finish((e.mode=="cn" and {"，","。","？","！","、","："} or {",",".","?","!","-",":"})[idx])
  elseif id=="kbd-separate" or id:sub(1,4)=="key-" then
   local c="'"
   if id~="kbd-separate" then
    local r,j=tonumber(id:sub(5,5)),tonumber(id:sub(7))
    c=key_rows(e.mode)[r]:sub(j,j)
   end
   if e.mode=="cn" then
    if #e.composition>=48 then e.error="请先选词，再继续输入"
    elseif c~="'" or e.composition:sub(-1)~="'" then e.composition=e.composition..c;e.page=1 end
   else insert_text(e,e.mode=="upper" and c:upper() or c) end
  end
  s._draft=e;return s
 elseif id=="edit-new" or id:sub(1,10)=="edit-open-" then
  local source
  for _,n in ipairs((ctx.notes or {}).notes or {}) do if n.id==id:sub(11) then source=n end end
  local note={};for k,v in pairs(source or {id=ctx.newNoteId,title="",body="",kind="note",color="gray",pinned=false,archived=false,tasks={}}) do note[k]=v end
  e={note=note,base=source,copyId=ctx.newNoteId,task=1,mode="cn"}
  set_field(e,source and "title" or "body");s._draft=e;return s
 elseif id:sub(1,4)=="tab-" then s.section=id:sub(5);s.selected=nil;s.listPage=1;s.contentPage=1
 elseif id:sub(1,5)=="note-" then s.selected=id:sub(6);s.contentPage=1
 elseif id=="list-prev" or id=="list-next" then
  local list=ordered(ctx,s.section or "all")
  local maximum=math.max(1,math.ceil(#list/per_group))
  local page=math.max(1,math.min(s.listPage or 1,maximum))
  s.listPage=math.max(1,math.min(maximum,page+(id=="list-next" and 1 or -1)))
  s.selected=nil;s.contentPage=1
 elseif id=="content-prev" or id=="content-next" then
  s.contentPage=math.max(1,(s.contentPage or 1)+(id=="content-next" and 1 or -1))
 elseif id~="pin" and id~="archive" and id:sub(1,7)~="toggle-" then return nil end
 return s
end
local function portrait(ctx,n,x,y)
    if y<64 or y>=700 then return end
    if n.id=="workspace" then n.height=1095;return 0,24,1 end
    if n.id=="column-line" then n.opacity=0;return 0,0,1 end
    if x<320 then
        if y<163 then return 0,34,1 end
        if y>=555 then return 630,-198,1 end
        local i=math.max(0,math.min(4,math.floor((y-164)/76)))
        return 30+(i%3)*324-38*1.12,212+math.floor(i/3)*92-(164+i*76)*1.12,1.12
    end
    return 38-342*1.47,446-118*1.47,1.47
end
local view=portrait_page(render,portrait)
return {render=function(ctx)
 if ctx.noteDraft and ctx.surface~="preview" then return editor(canvas(ctx),ctx,ctx.noteDraft) end
 return view(ctx)
end,on_event=on_event}
