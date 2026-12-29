local nav_themes = require("navigation").nav_themes

local light = {
    bg="#F6F6F5", panel="#FFFFFF", rail="#EBEBEA", select="#DADAD9",
    line="#CFCFCD", fg="#202020", muted="#626260",
    green="#366E54", amber="#895E20", red="#A23C37"
}
local dark = {
    bg="#19191B", panel="#232325", rail="#202023", select="#38383B",
    line="#424245", fg="#F3F3F2", muted="#ACACAD",
    green="#90C6A8", amber="#E4BB75", red="#F0A4A0"
}
local sections = {
    {"fleet", "总览", "network"}, {"status", "状态", "activity"},
    {"camera", "监控", "monitor"}, {"ams", "耗材", "copy"}, {"control", "控制", "settings"},
    {"history", "记录", "clock"}, {"connection", "连接", "wifi"}
}
local kinds = {bambu="Bambu Lab", moonraker="Klipper / Moonraker", octoprint="OctoPrint"}
local job_states = {
    printing={"打印中","green"}, paused={"已暂停","amber"}, idle={"空闲","muted"},
    complete={"已完成","green"}, error={"打印异常","red"}, unknown={"状态未知","muted"}
}
local page_size = 5

local function number(n)
    if type(n) == "number" and n == n and math.abs(n) < 1e15 then return n end
end

local function clip(value, width, fallback)
    if type(value) ~= "string" or value == "" then return fallback or "—" end
    if not utf8.len(value) then return fallback or "—" end
    local parts, used = {}, 0
    for _, cp in utf8.codes(value) do
        used = used + (cp < 128 and .63 or 1)
        if used > width then
            parts[#parts+1] = "…"
            break
        end
        parts[#parts+1] = (cp < 32 or cp == 127) and " " or utf8.char(cp)
    end
    return table.concat(parts)
end

local function key(id)
    if id:sub(1,3) == "bc/" and #id<=45 then return "cloud-"..id:sub(4) end
    if #id <= 48 then return id end
    local hash = 2166136261
    for i = 1, #id do hash = ((hash ~ id:byte(i)) * 16777619) & 0xffffffff end
    return string.format("id-%08x", hash)
end

local function canvas(ctx)
    local small = ctx.surface == "preview" or (ctx.surface == nil and not ctx.focused)
    local sx = ctx.width / (small and 548 or 1024)
    local logicalH=small and 322 or ctx.tall and 1360 or 768
    local sy = ctx.height / logicalH
    local scale = math.min(sx, sy)
    local p = ctx.theme == "light" and light or dark
    p.blue=ctx.theme=="light" and "#346BAA" or "#90B9F6"
    p.ink=ctx.theme=="light" and "#FFFFFF" or "#18201D"
    local scene = {width=ctx.width, height=ctx.height, background=small and p.panel or p.bg, nodes={}, actions={}}
    local d, focus = {p=p, small=small, nav=nav_themes[ctx.theme] or nav_themes.dark}

    d.h,d.tall=logicalH,ctx.tall
    ctx.attachScroll(d,ctx,scene,sy)
    local function node(n)
        if d.footer then n.y=n.y+logicalH-768 end
        n.x, n.y, n.width, n.height = n.x*sx, n.y*sy, n.width*sx, n.height*sy
        for _, k in ipairs({"fontSize","radius","focusInset"}) do
            if n[k] then n[k] = n[k]*scale end
        end
        scene.nodes[#scene.nodes+1] = n
    end
    function d.box(id,x,y,w,h,color,r,motion)
        node({id=id,type="rect",x=x,y=y,width=w,height=h,color=color,radius=r,motion=type(motion)=="string" and motion or nil,revision=type(motion)=="number" and motion or nil})
    end
    function d.text(id,x,y,w,h,value,size,color,align)
        node({id=id,type="text",x=x,y=y,width=w,height=h,text=value,fontSize=size,color=color or p.fg,align=align or "left"})
    end
    function d.icon(id,x,y,size,name,color)
        node({id=id,type="icon",x=x,y=y,width=size,height=size,icon=name,color=color or p.fg})
    end
    function d.action(id,x,y,w,h,label,command,navigation)
        if d.footer then y=y+logicalH-768 end
        if ctx.focused and ctx.actionFocus == #scene.actions then focus = {x=x,y=y,w=w,h=h} end
        local left, top = x*sx, y*sy
        scene.actions[#scene.actions+1] = {
            id=id,x=left,y=top,width=math.min(w*sx,ctx.width-left),height=d.canScroll and h*sy or math.min(h*sy,ctx.height-top),
            label=label,printer=command,navigation=navigation
        }
        return scene.actions[#scene.actions]
    end
    function d.button(id,x,y,w,label,command,enabled,color)
        d.box(id.."-button",x,y,w,48,p.select,10)
        d.text(id.."-label",x+4,y+8,w-8,32,label,21,enabled == false and p.muted or color,"center")
        if enabled ~= false then d.action(id,x,y,w,48,label,command) end
    end
    function d.progress(id,x,y,w,h,value,color)
        d.box(id.."-track",x,y,w,h,p.line,h/2)
        if value and value > 0 then d.box(id.."-fill",x,y,w*value/100,h,color,h/2) end
    end
    function d.finish()
        d.checkWindow();d.footer=false
        if not small then
            local a = focus or {x=18,y=12,w=96,h=44}
            node({id="printer-focus",type="rect",x=a.x+3,y=a.y+3,width=a.w-6,height=a.h-6,
                color=(nav_themes[ctx.theme] or nav_themes.dark).focus,radius=11,opacity=focus and .13 or 0,motion="action-focus",focusInset=3})
        end
        return scene
    end
    return d
end

return {
    sections = sections,
    kinds = kinds,
    job_states = job_states,
    page_size = page_size,
    number = number,
    clip = clip,
    key = key,
    canvas = canvas,
}
