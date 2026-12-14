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
local function rows(text,limit)
 local out,line,units={},"",0
 for _,cp in utf8.codes(text or "") do
  local c=utf8.char(cp);local w=cp<128 and .55 or 1
  if cp==10 then out[#out+1]=line;line="";units=0
  else if units+w>limit then out[#out+1]=line;line="";units=0 end;line=line..c;units=units+w end
 end
 if line~="" then out[#out+1]=line end;return out
end
local function canvas(ctx)
 local small=ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused)
 local sx,sy=ctx.width/(small and 548 or 1024),ctx.height/(small and 322 or 768);local scale=math.min(sx,sy)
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
local per_group,task_rows,body_rows,line_width=5,5,8,26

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
local function set_field(e,name)
 e.field=name;e.cursor=utf8.len(editing_text(e));e.composition="";e.page=1
end
local function insert_text(e,addition,erase)
 local old=editing_text(e)
 local left,right=split_at(old,e.cursor)
 if erase and e.cursor>0 then left=split_at(left,e.cursor-1) end
 local value=left..addition..right
 local limit=e.field=="title" and 96 or e.field=="task" and 160 or 4096
 if #value>limit then e.error="已达到此栏的字数上限";return end
 if e.field=="title" then e.note.title=value elseif e.field=="task" then e.note.tasks[e.task].text=value else e.note.body=value end
 e.cursor=utf8.len(left..addition)
end
local function editor(d,ctx,e)
 local p=d.p
 local function key(id,x,y,w,h,label,active)
  d.box(id.."-bg",x,y,w,h,active and p.select or p.rail,9)
  d.text(id.."-label",x+2,y+(h-29)/2,w-4,29,label,19,p.fg,"center")
  d.action(id,x,y,w,h,label)
 end
 detail_back(d,ctx.theme,"back")
 d.text("editor-heading",133,15,330,40,e.base and "编辑便签" or "新建便签",27)
 local valid=#e.note.title>0 and e.composition==""
 for _,task in ipairs(e.note.tasks) do if #task.text==0 then valid=false end end
 local copy=e.conflict==true
 local saving={};for k,v in pairs(e.note) do saving[k]=v end
 if copy then saving.id=e.copyId end
 d.button("edit-save",825,14,168,copy and "另存副本" or "保存",valid and
  {type="note.upsert",note=saving,expectedNote=not copy and e.base or nil,createOnly=copy or not e.base} or nil,valid)
 key("field-title",36,89,174,46,"标题",e.field=="title")
 if e.note.kind=="checklist" then
  if #e.note.tasks>0 then key("field-task",222,89,196,46,"待办 "..e.task.." / "..#e.note.tasks,e.field=="task") end
  if e.task>1 then key("task-prev",430,89,96,46,"上一项") end
  if e.task<#e.note.tasks then key("task-next",538,89,96,46,"下一项") end
  if #e.note.tasks<16 then key("task-add",650,89,135,46,"添加待办") end
 else key("field-body",222,89,174,46,"正文",e.field=="body") end
 d.box("entry",36,151,952,148,p.panel,13)
 local left,right=split_at(editing_text(e),e.cursor)
 local start=utf8.offset(left,math.max(1,(utf8.len(left) or 0)-50)) or 1
 local lines=rows(left:sub(start).."│"..cut(right,49),47)
 for i=1,math.min(#lines,3) do d.text("entry-"..i,54,160+(i-1)*40,914,39,lines[i],25) end
 d.text("edit-message",40,300,940,29,e.error or "",16,p.muted)
 local composition=e.composition or ""
 if e.mode=="cn" then
  d.text("pinyin",40,339,115,40,composition~="" and composition or "拼音",20,p.muted)
  local choices=ctx.noteCandidates or "";local count=utf8.len(choices)
  for i=1,6 do
   local at=(e.page-1)*6+i
   if at<=count then local _,s=split_at(choices,at-1);local char=split_at(s,1);key("cand-"..i,164+(i-1)*99,332,88,48,char) end
  end
  if e.page>1 then key("cand-prev",766,332,99,48,"上一组") end
  if e.page*6<count then key("cand-next",878,332,111,48,"下一组") end
 end
 local keys=e.mode=="num" and {"1234567890","@#%&*()-+",".,!?/:_"} or {"qwertyuiop","asdfghjkl","zxcvbnm"}
 for r,row in ipairs(keys) do
  local offset=(1024-(#row*88-8))/2
  for j=1,#row do local char=row:sub(j,j);if e.mode=="upper" then char=char:upper() end
   key("key-"..r.."-"..j,offset+(j-1)*88,398+(r-1)*76,80,62,char) end
 end
 local bottom={{"mode",e.mode=="cn" and "ABC" or e.mode=="en" and "大写" or e.mode=="upper" and "123" or "拼音",122},
  {"space","空格",194},{"left","←",80},{"right","→",80},{"enter","换行",115},{"erase","退格",132}}
 local x=100;for _,item in ipairs(bottom) do key("kbd-"..item[1],x,635,item[3],60,item[2]);x=x+item[3]+12 end
 return d.finish()
end
local function render(ctx)
 local d=canvas(ctx)
 local p,state=d.p,ctx.state or {}
 local section=state.section or "all"
 local list=ordered(ctx,d.small and "all" or section)
 if d.small then return render_preview(d,ctx,list) end
 if ctx.noteDraft then return editor(d,ctx,ctx.noteDraft) end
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
  local title=rows(n.title,20)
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
  if id=="field-title" then set_field(e,"title")
  elseif id=="field-body" then set_field(e,"body")
  elseif id=="field-task" or id=="task-prev" or id=="task-next" then
   e.task=e.task+(id=="task-prev" and -1 or id=="task-next" and 1 or 0);set_field(e,"task")
  elseif id=="task-add" then e.note.tasks[#e.note.tasks+1]={id=ctx.newNoteId,text="",done=false};e.task=#e.note.tasks;set_field(e,"task")
  elseif id=="kbd-mode" then e.mode=({cn="en",en="upper",upper="num",num="cn"})[e.mode];e.composition="";e.page=1
  elseif id=="kbd-erase" then if e.composition~="" then e.composition=e.composition:sub(1,-2);e.page=1 else insert_text(e,"",true) end
  elseif id=="kbd-left" or id=="kbd-right" then e.cursor=math.max(0,math.min(utf8.len(editing_text(e)),e.cursor+(id=="kbd-left" and -1 or 1)))
  elseif id=="kbd-enter" then if e.field=="body" and e.composition=="" then insert_text(e,"\n") end
  elseif id=="cand-next" or id=="cand-prev" then e.page=e.page+(id=="cand-next" and 1 or -1)
  elseif id:sub(1,5)=="cand-" or (id=="kbd-space" and e.composition~="") then
   local at=(e.page-1)*6+(tonumber(id:sub(6)) or 1);local chars=ctx.noteCandidates or ""
   if at<=utf8.len(chars) then local _,suffix=split_at(chars,at-1);local c=split_at(suffix,1);insert_text(e,c);e.composition="";e.page=1 end
  elseif id=="kbd-space" then insert_text(e," ")
  elseif id:sub(1,4)=="key-" then
   local r=tonumber(id:sub(5,5));local j=tonumber(id:sub(7))
   local keys=e.mode=="num" and {"1234567890","@#%&*()-+",".,!?/:_"} or {"qwertyuiop","asdfghjkl","zxcvbnm"}
   local c=keys[r]:sub(j,j)
   if e.mode=="cn" then if #e.composition<7 then e.composition=e.composition..c;e.page=1 end
   else insert_text(e,e.mode=="upper" and c:upper() or c) end
  end
  s._draft=e;return s
 elseif id=="edit-new" or id:sub(1,10)=="edit-open-" then
  local source
  for _,n in ipairs((ctx.notes or {}).notes or {}) do if n.id==id:sub(11) then source=n end end
  local note={};for k,v in pairs(source or {id=ctx.newNoteId,title="",body="",kind="note",color="gray",pinned=false,archived=false,tasks={}}) do note[k]=v end
  e={note=note,base=source,copyId=ctx.newNoteId,task=1,mode="cn"}
  set_field(e,"title");s._draft=e;return s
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
    if ctx.noteDraft or y<64 or y>=700 then return end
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
return {render=portrait_page(render,portrait),on_event=on_event}
