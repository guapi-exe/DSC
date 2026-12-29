local clip = require("canvas").clip
local model_api = require("model")
local status = model_api.status
local live = model_api.live
local progress = model_api.progress
local duration = model_api.duration
local components_api = require("components")
local body = components_api.body
local temp = components_api.temp
local metric = components_api.metric
local percent = components_api.percent
local segment = components_api.segment
local mediaWidth = components_api.mediaWidth

local function media_view(d,item,ctx)
    local p,s=d.p,status(item)
    local cover=(ctx.state or {}).cover
    local m=ctx.printers.media or {}
    local active=m.id==item.profile.id and m.kind==(cover and "cover" or "camera")
    local ready=active and m.ready and live(s)
    local mainW,pad=mediaWidth,20
    local x,y=body.x+pad,body.y+pad
    local w,h=mainW-2*pad,body.h-2*pad-64
    d.box("media-panel",body.x,body.y,mainW,body.h,p.panel,body.r)
    d.box("media-tabs",x,y,w,48,d.nav.rail,11)
    segment(d,"view-camera",x,y,w/2,"实时监控",not cover,true)
    segment(d,"view-cover",x+w/2,y,w/2,"模型预览",cover,true)
    y=y+64
    local cx,cy=x+w/2,y+h/2
    local playable=live(s) and item.profile.kind=="bambu" and ctx.printers.available
    if ready then
        d.box("printer-media",x,y,w,h,p.bg,0,m.frame)
    else
        d.box("media-viewport",x,y,w,h,p.bg,12)
        if not cover and playable and not active then
            d.icon("media-play",cx-32,cy-32,64,"circle-play",p.fg)
        else
            d.icon("media-icon",cx-24,cy-52,48,cover and "file-text" or "monitor",p.muted)
            local msg=not live(s) and "等待设备连接" or active and m.message
                or cover and "正在加载模型…" or "当前设备无法预览"
            d.text("media-off",x,cy+6,w,44,clip(msg,24),21,p.muted,"center")
        end
    end
    if not cover and playable then
        d.action("media-toggle",x,y,w,h,active and "暂停监控" or "播放监控",
            {type=active and "camera.stop" or "camera.play",printerId=item.profile.id})
    end
    local side=body.x+mainW+body.gap
    x,w=side+pad,body.w-mainW-body.gap-2*pad
    d.box("media-side",side,body.y,w+2*pad,body.h,p.panel,body.r)
    local label=live(s) and s.jobName or nil
    local title=clip(label,21,live(s) and (s.state=="idle" and "暂无打印任务" or "当前任务") or "等待打印机上报")
    local head=clip(title,10)
    if head~=title then
        local pos=utf8.offset(head,-1)
        -- Prefer breaking at the last filename separator rather than splitting a word.
        for i=pos-1,math.max(1,pos-5),-1 do
            local c=head:sub(i,i)
            if c=="_" or c=="-" or c==" " then pos=i+1;break end
        end
        d.text("media-label",x,170,w,32,title:sub(1,pos-1),20)
        d.text("media-tail",x,201,w,32,clip(title:sub(pos),10),20)
    else d.text("media-label",x,170,w,45,title,20) end
    d.text("media-progress",x,244,w,78,percent(progress(s)),52,p.fg)
    d.progress("media-bar",x,340,w,8,progress(s),p.green)
    local function row(id,top,caption,text)
        d.text(id.."-caption",x,top,60,40,caption,19,p.muted)
        d.text(id,x+60,top,w-60,40,text,20,p.fg,"right")
    end
    local layer=metric(s,"currentLayer")
    if not d.compact then row("media-layer",383,"层数",layer and layer.." / "..(metric(s,"totalLayers") or "—") or "—") end
    local remaining=metric(s,"remainingSeconds")
    if remaining and (s.state=="printing" or s.state=="paused") then
        row("media-time",455,"剩余",duration(remaining))
    else
        row("media-nozzle",455,"喷嘴",temp(live(s) and (s.nozzle or {}).actual))
    end
    if d.detailed then row("media-bed",527,"热床",temp(live(s) and (s.bed or {}).actual)) end
    d.button("go-control",x,body.y+body.h-pad-48,w,"打开控制")
end

return {
    media_view = media_view,
}
