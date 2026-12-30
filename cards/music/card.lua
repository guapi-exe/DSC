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
-- Each card is independently installable; drawing and hit testing use one logical canvas.
local light={bg="#F6F6F5",panel="#FFFFFF",rail="#EBEBEA",select="#DADAD9",line="#CFCFCD",fg="#202020",muted="#626260",blue="#235EA9",green="#126F58",amber="#89580D",purple="#7041AA",cyan="#16687C",grid="#E6E7E8"}
local dark={bg="#19191B",panel="#232325",rail="#202023",select="#38383B",line="#424245",fg="#F3F3F2",muted="#ACACAD",blue="#82B7FF",green="#67D5B4",amber="#F0BE70",purple="#C2A2FF",cyan="#7AC9DF",grid="#37383C"}
local function canvas(ctx)
    local small=ctx.surface=="preview" or (ctx.surface==nil and not ctx.focused)
    local tall=not small and ctx.width<ctx.height
    local sx,sy=ctx.width/(small and 471 or 1024),ctx.height/(small and 245 or tall and 1360 or 768)
    local scale=math.min(sx,sy)
    if small or tall then sx,sy=scale,scale end
    local p=ctx.theme=="light" and light or dark
    local scene={width=ctx.width,height=ctx.height,background=small and p.panel or p.bg,nodes={},actions={}}
    local mode=DSC and DSC.density and DSC.density(ctx) or (ctx.settings or {}).dscDensity or "detailed"
    local d={p=p,scene=scene,small=small,w=ctx.width/sx,h=ctx.height/sy,low=mode=='compact',high=mode=='detailed'}
    function d.node(n)
        n.x,n.y,n.width,n.height=n.x*sx,(n.y+(d.footer or 0))*sy,n.width*sx,n.height*sy
        for _,key in ipairs({"fontSize","radius","focusInset","strokeWidth","knobRadius"}) do if n[key] then n[key]=n[key]*scale end end
        scene.nodes[#scene.nodes+1]=n
    end
    function d.text(id,x,y,w,h,value,size,color,align)
        d.node({id=id,type="text",x=x,y=y,width=w,height=h,text=tostring(value or "—"),fontSize=size,color=color or p.fg,align=align or "left"})
    end
    function d.box(id,x,y,w,h,color,r,motion)
        d.node({id=id,type="rect",x=x,y=y,width=w,height=h,color=color,radius=r or 0,motion=motion})
    end
    function d.icon(id,x,y,size,name,color)
        local side=size*scale
        d.node({id=id,type="icon",x=x+(size-side/sx)/2,y=y+(size-side/sy)/2,width=side/sx,height=side/sy,icon=name,color=color or p.fg})
    end
    local focus
    function d.action(id,x,y,w,h,label,command,nav)
        y=y+(d.footer or 0)
        if not small and ctx.focused and ctx.actionFocus==#scene.actions then focus={x=x,y=y,w=w,h=h} end
        scene.actions[#scene.actions+1]={id=id,x=x*sx,y=y*sy,width=w*sx,height=h*sy,label=label,clock=command,navigation=nav}
        return scene.actions[#scene.actions]
    end
    function d.header(title,sub,editor)
        local navigation
        if not editor then navigation="home" end
        detail_back(d,ctx.theme,"back",navigation)
        d.text("title",133,15,145,40,title,27)
        if sub then d.text("subtitle",297,23,220,25,sub,16,p.muted) end
    end
    function d.finish()
        if not small then
            d.footer=0
            local a=focus or {x=18,y=12,w=96,h=44}
            d.node({id="encoder-focus",type="rect",x=a.x+3,y=a.y+3,width=a.w-6,height=a.h-6,color=p.fg,radius=11,opacity=focus and .12 or 0,motion="action-focus",focusInset=3})
        end
        return scene
    end
    return d
end
local function trim(text,limit)
    local n=0
    -- Device scripts only support literal search patterns.
    text=tostring(text or ""):gsub("\r"," "):gsub("\n"," "):gsub("\t"," ")
    for i,c in utf8.codes(text) do
        local wide=c>=128 or c==87 or c==77 or c==119 or c==109 or c==64 or c==37
        n=n+(wide and 1 or c>=65 and c<=90 and .74 or .62)
        if n>limit-.9 then return text:sub(1,i-1).."…" end
    end
    return text
end
local function time(ms)
    local t=math.floor((ms or 0)/1000)
    return string.format("%d:%02d",math.floor(t/60),t%60)
end
local function render(ctx)
    local d=canvas(ctx)
    local m=ctx.music or {}
    local p=d.p
    local remote=m.remote~=false
    local disconnected=remote and not m.connected
    local active=not disconnected and m.title and m.title~=""
    local song=active and m.title or disconnected and "等待电脑连接" or remote and ((m.playing or m.capture) and "电脑音频" or "等待播放") or "本机音乐"
    local source=remote and (active and m.source and m.source~="" and m.source or "电脑") or "本机"
    local album=active and m.album and m.album~="" and m.album~=m.title and m.album~=m.artist and m.album or nil
    local artist=active and m.artist and m.artist~="" and m.artist or remote and (disconnected and "打开电脑上的 DSC" or m.source and m.source~="" and m.source or "系统音频") or active and "本地曲库" or "TF 卡 · Music"
    local page=m.page or 0
    local message=m.message and m.message~="" and m.message
    local knownPos=type(m.positionMs)=="number" and m.positionMs>=0
    local dur,pos=math.max(0,m.durationMs or 0),knownPos and m.positionMs or 0
    if dur>0 then pos=math.min(dur,pos) end
    local lines=m.lines or {}
    local cue=lines[m.line or 0]
    local lyric=cue and cue.text~="" and cue.text
    local later=lines[(m.line or 0)+1]
    local upcoming=later and later.text~="" and later.text
    local translation=cue and cue.translation and cue.translation~="" and cue.translation
    -- The native renderer rolls only consecutive cues on the same sheet.
    -- Keep the IDs positional, even at the start/end and on bilingual tracks.
    local function cue_text(id,x,y,w,h,text,size,tone,align)
        d.node({id=id,type="text",x=x,y=y,width=w,height=h,text=text or "",fontSize=size,
                color=tone,align=align,revision=m.cueRevision or 0})
    end
    local state=m.lyricsState
    local retry=state=="missing" or state=="error"
    local manual=state=="disabled" or state=="manual" or state=="none"
    local hint=({searching="正在匹配歌词…",retrying="歌词服务暂时不可用，将自动重试",missing="未找到此版本的同步歌词",error="歌词服务暂不可用"})[state]
    local state=disconnected and "离线" or m.buffering and "正在缓冲" or m.playing and "正在播放" or active and "已暂停" or remote and "已连接" or "未播放"
    local rate=active and (m.kbps or 0)>0 and ((m.approximate and "≈" or "")..string.format("%.0f kbps",m.kbps)) or ""
    if d.high and rate~="" and not disconnected and (not d.small or not DSC or DSC.field(ctx,4)) then state=rate.."   ·   "..state end
    -- Two fixed plots remain bound while audio starts or falls silent. The
    -- native renderer updates their pixels between metadata snapshots.
    local function waves(cx,cy,gap,width,height,labels)
        local rows=not disconnected and m.levels or {}
        for c=1,2 do
            local left=c==1
            local x=left and cx-gap-width or cx+gap
            local label=left and "L" or "R"
            local values,row={},rows[c] or {}
            for i=1,24 do
                values[left and 25-i or i]=math.max(0,math.min(1,(row[i] or 0)/255))
            end
            d.box("axis-"..label,x,cy-1,width,2,p.line,1)
            d.node({id="level-"..label,type="bars",centered=true,x=x,y=cy-height/2,width=width,height=height,values=values,color=left and p.green or p.blue,radius=width/72})
            if labels then d.text("side-"..label,left and x-32 or x+width+10,cy-14,22,28,label,16,p.muted,"center") end
        end
    end
    local function progress(x,y,w,h)
        local scrub=not d.small and m.seek and dur>0 and not disconnected
        d.node({id="track",type="progress",x=x,y=y,width=w,height=h,value=dur>0 and pos/dur or 0,
                color=p.green,background=p.line,radius=h/2,knobRadius=scrub and knownPos and 7 or nil})
        if scrub then
            d.action("seek",x,y-20,w,45,"调整进度")
        end
    end
    -- Static sleeve, crisp even when reduced to a grid tile.
    local function record(x,y,a,sleeve)
        if not disconnected and (m.artRevision or 0)>0 then
            -- All grooves are behind the art, with no texture copies or timers.
            if sleeve then
                local cx,cy=x+a*.70,y+a*.50
                d.box("record-rim",cx-a*.46,cy-a*.46,a*.92,a*.92,"#47494D",a*.46)
                for i=0,3 do
                    local r=a*(.455-i*.046)
                    d.box("record-groove-"..i,cx-r,cy-r,2*r,2*r,"#292B2F",r)
                    r=r-a*.007
                    d.box("record-band-"..i,cx-r,cy-r,2*r,2*r,"#141719",r)
                end
            end
            d.node({id="music-cover",type="rect",x=x,y=y,width=a,height=a,color=p.rail,radius=a*.061,revision=m.artRevision})
            return
        end
        local light=ctx.theme=="light"
        local function ring(id,size,color)
            d.box("vinyl-"..id,x+(a-size)/2,y+(a-size)/2,size,size,color,size/2)
        end
        ring("edge",a,light and "#393E41" or "#44494A")
        ring("wax",a*.978,"#141719")
        for i=1,5 do
            ring("outer"..i,a*(.95-i*.08),"#2B3032")
            ring("inner"..i,a*(.937-i*.08),"#191C1F")
        end
        ring("paper",a*.415,"#91C7B2")
        d.icon("vinyl-logo",x+a*.401,y+a*.397,a*.20,"music","#183C32")
    end
    if d.small then
        local w,h=d.w,d.h
        local stack=h>=425
        local showArtist=not d.low and (not DSC or DSC.field(ctx,1))
        local hasTime=active and dur>0 and knownPos and not d.low and (not DSC or DSC.field(ctx,3))
        local line=message or (active and d.high and (not DSC or DSC.field(ctx,2)) and (lyric or upcoming or album))
        local bottom=h-(hasTime and 47 or 16)
        local wh=math.min(stack and 170 or 95,h*(stack and .26 or .23))
        local top=bottom-wh-9
        local textH=40+(showArtist and 30 or 0)+(line and 30 or 0)
        local side=stack and math.min(250,top-66-textH) or math.min(145,top-58,w*.27)
        local tx=stack and 20 or 39+side
        local tw=w-tx-20
        local align=stack and "center" or "left"
        local py=stack and (top+46-side-textH)/2 or (top+49-side)/2
        local y=stack and py+side+8 or (top+49-textH)/2
        d.icon("note",20,18,21,"music",p.fg)
        d.text("caption",48,12,82,32,"音乐",20)
        local origin=remote and m.speakerActive and "音箱" or trim(source,math.max(4,(w-150)/16-#state/3-4))
        d.text("playing",130,14,w-150,28,origin.."   ·   "..state,16,disconnected and p.amber or m.playing and p.green or p.muted,"right")
        record(stack and (w-side)/2 or 20,py,side)
        d.text("song",tx,y,tw,40,trim(song,tw/27),26,p.fg,align)
        if showArtist then d.text("artist",tx,y+40,tw,30,trim(artist,tw/19),18,p.muted,align) end
        if line then cue_text("lyric",tx,y+(showArtist and 70 or 40),tw,30,trim(line,tw/18),17,message and p.amber or lyric and p.fg or p.muted,align) end
        waves(w/2,bottom-wh/2,4,w/2-24,wh,false)
        if hasTime then
            progress(86,h-25,w-172,4)
            d.text("elapsed",20,h-37,64,28,time(pos),16,p.muted)
            d.text("duration",w-84,h-37,64,28,time(dur),16,p.muted,"right")
        end
        return d.finish()
    end
    local tall=ctx.width<ctx.height
    local function button(id,x,by,bw,label,icon)
        d.box(id.."-button",x,by,bw,46,p.select,13)
        if icon then d.icon(id.."-mark",x+14,by+12,22,icon,p.fg) end
        d.text(id.."-name",x+(icon and 30 or 0),by+10,bw-(icon and 30 or 0),29,label,17,p.fg,"center")
        d.action(id,x,by,bw,46,label)
    end
    local lyrics=active and #lines>0 and not m.queue and (not remote or dur>0)
    local large=lyrics and m.large
    -- One fixed transport rail for the cover, queue and large lyrics.
    local rail=tall and 1138 or 546
    local right=(tall or large) and 28 or 454
    local rw=996-right
    local top=tall and not large and 530 or 78
    local rh=rail-top-24
    d.header(remote and "音乐律动" or "本机音乐",nil,false)
    local status=message or d.low and state or source.."  ·  "..state
    local match=remote and (retry or manual) and not lyrics and active and dur>0 and m.artist and m.artist~=""
    local statusWidth=(lyrics or match) and 548 or 704
    d.text("status",288,23,statusWidth,32,trim(status,statusWidth/18),17,(message or disconnected) and p.amber or m.playing and p.green or p.muted,"right")
    if lyrics then button("large",857,11,139,large and (remote and "返回律动" or "封面与歌词") or "大字歌词") end
    if not lyrics and not remote then
        d.box("verses",right,top,rw,rh,p.panel,22)
    end
    local function control(id,label,x,cy,s,icon,enabled,main)
        if main then d.box("play-button",x-s/2,cy-s/2,s,s,enabled and p.fg or p.line,s/2) end
        d.icon(id.."-icon",x-16,cy-16,32,icon,not enabled and p.muted or main and p.panel or p.fg)
        local hit=main and s+16 or s
        if enabled then d.action(id,x-hit/2,cy-hit/2,hit,hit,label) end
    end
    local function keys(x,y,gap)
        control("toggle",m.playing and "暂停" or "播放",x,y,76,m.playing and "pause" or "play",m.toggle,true)
        control("previous","上一首",x-gap,y,65,"skip-back",m.previous)
        control("next","下一首",x+gap,y,65,"skip-forward",m.next)
    end
    local controls=rail+84
    local mode=({"顺序播放","列表循环","单曲循环"})[(m.loop or 0)+1]
    local modeIcon=m.loop==2 and "repeat-1" or m.loop==1 and "repeat" or "list"
    if remote and not large then
        local a=tall and 266 or 134
        local tx,ty=tall and 58 or 210,tall and 386 or 117
        local tw=tall and 908 or 725
        local align=tall and "center" or "left"
        record(tall and (1024-a)/2 or 50,tall and 94 or 102,a)
        d.text("song",tx,ty,tw,65,trim(song,tw/43),41,p.fg,align)
        local byline=album and artist.."   ·   "..album or artist
        d.text("artist",tx,ty+66,tw,40,trim(byline,tw/23),22,p.muted,align)
        waves(512,tall and 752 or 354,7,440,tall and 440 or 190,true)
        local ly=tall and 997 or 463
        if lyrics then
            cue_text("word-3",46,ly,932,39,trim(lyric or upcoming or "",932/26),25,lyric and p.fg or p.muted,"center")
            cue_text("word-3-tr",46,ly+36,932,28,trim(translation or lyric and upcoming or "",932/18),17,p.muted,"center")
        elseif hint and active then
            d.text("lyric-hint",46,ly+6,932,36,hint,19,p.muted,"center")
        elseif not disconnected and m.playing and m.capture==false and not m.levels then
            d.text("no-audio",46,ly+6,932,36,"电脑音频采集不可用",20,p.amber,"center")
        end
    elseif large then
        record(36,controls-31,62)
        local textWidth=212
        d.text("song",114,controls-31,textWidth,33,trim(song,textWidth/21),21)
        d.text("artist",114,controls+3,textWidth,28,trim(artist,textWidth/16),16,p.muted)
    else
        local a=tall and 318 or 312
        local left=tall and (1024-a)/2 or 48
        local py=tall and 92 or 87
        local sleeve=not tall and (m.artRevision or 0)>0
        record(left+(not tall and not sleeve and 24 or 0),py,a,sleeve)
        local tx,tw=tall and 67 or left,tall and 890 or 362
        local align=tall and "center" or "left"
        d.text("song",tx,py+a+18,tw,49,trim(song,tw/30),29,p.fg,align)
        d.text("artist",tx,py+a+67,tw,32,trim(artist,tw/19),18,p.muted,align)
    end
    if not remote or (not disconnected and dur>0) then
        progress(104,rail,816,5)
        d.text("elapsed",28,rail-12,70,31,knownPos and dur>0 and time(pos) or "—",17,p.muted)
        d.text("duration",926,rail-12,70,31,dur>0 and time(dur) or "—",17,p.muted,"right")
    end
    keys(512,controls,108)
    if remote then
        if not large then
            local kind=disconnected and "未连接" or m.spectrum and "立体声频谱" or m.capture and "等待声音" or m.levels and "立体声电平" or "系统音频"
            d.icon("input-icon",40,controls-13,26,"monitor",p.muted)
            d.text("input",79,controls-16,220,32,kind,18,p.muted)
        end
        if match then button("lyrics",857,11,139,retry and "重新匹配" or "匹配歌词","refresh-cw") end
        local label=m.speaker and (m.speakerActive and "音箱播放中" or "音箱待机") or "音箱已关闭"
        local cy=controls
        d.box("speaker-surface",773,cy-29,223,58,p.rail,15)
        d.icon("speaker-icon",792,cy-12,24,m.speaker and "volume-2" or "volume-x",m.speakerActive and p.green or p.muted)
        d.text("speaker-label",826,cy-15,99,32,label,17,p.fg)
        d.box("speaker-track",930,cy-14,49,28,m.speaker and p.green or p.line,14)
        d.box("speaker-switch",m.speaker and 954 or 933,cy-11,22,22,"#FFFFFF",11,"selection")
        d.action("speaker",773,cy-29,223,58,m.speaker and "关闭音箱" or m.speakerAllowed and "开启音箱" or "请求开启音箱")
    elseif (m.count or 0)>0 then
        if not large then waves(512,controls,184,116,46,true) end
        if not large then button("repeat",28,controls-23,145,mode,modeIcon) end
        button("library",850,controls-23,146,m.queue and "返回播放" or "曲库",m.queue and "music" or "library")
    end
    local x=right+27
    if not remote and not lyrics then
        local title=m.queue and "曲库" or active and "歌词" or "本机音乐"
        d.text("section",x,top+17,rw-219,35,title,21)
        if m.queue then
            local count=m.count or 0
            local number=count>0 and (m.selected or 0)+1 or 0
            d.text("counter",right+rw-210,top+19,182,30,number.." / "..count..(m.limited and "+" or ""),17,p.muted,"right")
        end
    end
    if not remote and m.queue then
        local height=(rh-133)/6
        for i,file in ipairs(m.tracks or {}) do
            local idx=page*6+i-1
            local ty=top+60+(i-1)*height
            local id="song-"..idx
            if idx==m.selected then d.box(id.."-bg",right+17,ty,rw-34,height-4,p.select,12) end
            if idx==m.selected then d.icon(id.."-disc",x+7,ty+height/2-13,22,"disc-3",p.green)
            else d.text(id.."-n",x+5,ty+height/2-16,50,27,string.format("%02d",idx+1),16,p.muted) end
            d.text(id.."-title",x+55,ty+height/2-20,rw-128,35,trim(file:sub(1,file:sub(-5,-5)=="." and -6 or -5),(rw-128)/20),19,idx==m.selected and p.green or p.fg)
            d.action(id,right+17,ty,rw-34,height-4,trim(file,19))
        end
        local by=top+rh-61
        if page>0 then button("earlier",x,by,98,"上一页") end
        if (page+1)*6<(m.count or 0) then button("later",right+rw-125,by,98,"下一页") end
        button("scan",right+rw/2-65,by,130,"重新扫描","refresh-cw")
    elseif not remote and not active then
        d.icon("empty-icon",right+rw/2-34,top+rh/2-108,68,"music",p.muted)
        local hint="将歌曲放进 TF 卡的 Music 文件夹"
        d.text("empty-hint",x,top+rh/2-4,rw-54,42,hint,22,p.fg,"center")
        if d.high then d.text("empty-sub",x,top+rh/2+46,rw-54,38,"MP3、FLAC、WAV  ·  同名 LRC 歌词",17,p.muted,"center") end
        button("scan",right+rw/2-77,top+rh/2+105,154,"扫描歌曲","refresh-cw")
    elseif not remote or large then
        if #lines==0 then
            d.text("no-lyrics",x,top+rh/2-48,rw-54,42,"暂无同步歌词",25,p.fg,"center")
            if not d.low then d.text("lyrics-hint",x,top+rh/2+3,rw-54,34,"把同名 .lrc 文件放在歌曲旁边",17,p.muted,"center") end
        else
            local offset=tall and (large and 111 or 24) or 0
            local step=(rh-offset*2)/5
            local lastCue=-1
            local width=rw-70
            local align=(large or tall) and "center" or "left"
            for slot=-2,2 do
                local row=lines[(m.line or 0)+slot]
                local current=slot==0
                local cy=top+offset+step*(slot+2.5)
                local id="word-"..(slot+3)
                local size=large and (current and 40 or 27) or (current and 30 or 22)
                local label=row and (row.text~="" and row.text or "···") or ""
                local tr=row and row.translation and row.translation~="" and row.translation
                local wrap=trim(label,width/size)~=label and not tr
                if wrap then size=math.min(size,large and 28 or 22) end
                local height=wrap and 70 or large and 53 or 41
                local tone=current and p.fg or math.abs(slot)==1 and p.muted or (ctx.theme=="light" and "#747579" or "#898A90")
                cue_text(id,x+8,cy-height/2-(tr and (large and 15 or 12) or 0),width,height,trim(label,width/size*(wrap and 1.85 or 1)),size,tone,align)
                cue_text(id.."-tr",x+8,cy+(large and 11 or 9),width,large and 29 or 28,trim(tr or "",width/(large and 23 or 17)),large and 20 or 16,current and p.green or tone,align)
                if row and m.seek and row.ms<dur and row.ms~=lastCue then lastCue=row.ms;d.action("cue-"..row.ms,x,cy-step/2,rw-54,step-1,trim(label,16)) end
            end
        end
    end
    d.footer=tall and 592 or 0
    detail_tabs(d,ctx.theme,{{"computer","电脑律动"},{"local","本机音乐"}},remote and "computer" or "local","","music-tab")
    return d.finish()
end
local entry={render=render}
if DSC then return DSC.bind("music",entry) end
return entry
