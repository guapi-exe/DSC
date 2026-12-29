local canvas_api = require("canvas")
local number = canvas_api.number
local clip = canvas_api.clip
local key = canvas_api.key
local model_api = require("model")
local status = model_api.status
local live = model_api.live
local route = model_api.route
local state_label = model_api.state_label
local badge = model_api.badge
local progress = model_api.progress
local duration = model_api.duration
local summary = model_api.summary
local error_or = model_api.error_or

local function adaptive(ctx,snapshot,items)
    local q=DSC.canvas(ctx);local w,h,p=q.w,q.h,q.p
    local showProgress,showTemp,showInfo=DSC.field(ctx,1),DSC.field(ctx,2),DSC.field(ctx,3)
    local printing,online=summary(items);local sorted={};local bad,paused=0,0
    for i,item in ipairs(items) do
        local s=status(item);local priority=not live(s) and 4 or (s.state=="error" or (s.issue and s.issue~="")) and 1 or s.state=="paused" and 2 or s.state=="printing" and 3 or 5
        if priority==1 then bad=bad+1 elseif priority==2 then paused=paused+1 end
        sorted[i]={i=i,rank=priority,item=item}
    end
    table.sort(sorted,function(a,b) if a.rank==b.rank then return a.i<b.i end;return a.rank<b.rank end)
    local caption,tone=q.caption(online.." / "..#items.." 在线")
    if bad>0 then caption,tone=bad.." 台异常",p.bad elseif paused>0 then caption,tone=paused.." 台暂停",p.warn end
    q.head("printer-3d","3D 打印机",caption,tone)
    if #items==0 then
        q.txt("preview-empty",20,h*.43,w-40,46,snapshot.scanning and "正在扫描局域网" or "暂无打印机",29)
        q.txt("preview-help",20,h*.43+50,w-40,30,error_or(snapshot,"打开详情添加设备"),17,p.sub)
        return q.scene
    end
    local columns=q.wide and (#items==3 and 3 or math.min(2,#items)) or 1
    local lines=math.min(math.ceil(#items/columns),q.low and 1 or math.max(1,math.floor((h-53)/58)),math.floor(5/columns))
    local step=(h-60)/lines;local col=(w-40)/columns
    for i=1,math.min(#items,lines*columns) do
        local item=sorted[i].item;local s=status(item);local prefix="preview-"..key(item.profile.id)
        local x=20+((i-1)%columns)*col;local y=50+math.floor((i-1)/columns)*step;local ww=col-(columns>1 and 18 or 0)
        local pct=showProgress and progress(s);local label=state_label(s);local color=(sorted[i].rank==1 and p.bad or sorted[i].rank==2 and p.warn or not live(s) and p.muted or p.good)
        local function temp(k) local a=live(s) and number((s[k] or {}).actual);return a and string.format("%.0f°",a) or "—" end
        local narrow=ww<328
        local issue=live(s) and s.issue and s.issue~="" and s.issue
        local detail=issue or (showInfo and (live(s) and clip(s.jobName,28,route(item.profile)) or route(item.profile)) or "")
        if showTemp and live(s) and not issue then
            local t="喷嘴 "..temp("nozzle").."   热床 "..temp("bed")
            if step>=151 and not q.low then q.txt(prefix.."-temp",x,y+step-34,ww,25,t,16,p.sub)
            elseif not q.low and q.high and showInfo and ww>=412 then
                q.txt(prefix.."-temp",x+ww-265,y+step/2+1,154,24,t,14,p.sub,"right")
            elseif not q.low then detail=t end
        end
        if step>=151 or q.low then
            local a=math.min(110,step*.48,ww*.31);local room=(pct and not narrow) and ww-a-14 or ww
            local mid=y+math.max(65,math.min(122,step*(narrow and .37 or .42)))
            q.txt(prefix.."-name",x,mid-63,room,40,clip(item.profile.name,room/25-1),25)
            local layers=DSC.field(ctx,4) and q.high and columns==3 and ww>=260 and pct and not issue and sorted[i].rank~=1
                and number(s.currentLayer) and number(s.totalLayers) and s.totalLayers>0
                and string.format("%.0f / %.0f 层",s.currentLayer,s.totalLayers)
            if layers and (utf8.len(layers)-1)*10+15>ww-164 then layers=nil end
            q.txt(prefix.."-state",x,mid-21,layers and 92 or room,29,label,18,color)
            if layers then q.txt(prefix.."-layers",x+94,mid-19,ww-164,25,layers,15,p.sub,"center") end
            if detail~="" then q.txt(prefix.."-job",x,mid+13,room,27,clip(detail,room/16-1),16,issue and p.bad or p.sub) end
            if DSC.field(ctx,4) and q.high and live(s) and showProgress and step>=248 then
                local layers=number(s.currentLayer) and number(s.totalLayers) and s.totalLayers>0 and string.format("%.0f / %.0f 层",s.currentLayer,s.totalLayers)
                local timed=(s.state=="printing" or s.state=="paused") and number(s.remainingSeconds)
                if layers or timed then q.txt(prefix.."-eta",x,mid+70,ww,27,(layers and layers.."    " or "")..(timed and ("剩余 "..duration(timed)) or ""),16,p.sub) end
            end
            if pct and narrow then
                q.txt(prefix.."-pct",x+ww-70,mid-21,70,29,string.format("%.0f%%",pct),18,p.fg,"right")
                q.meter(prefix.."-meter",x,mid+50,ww,pct/100,q.ink,5)
            elseif pct then
                q.ring(prefix.."-ring",x+ww-a,mid-a/2,a,pct/100,q.ink,6)
                q.txt(prefix.."-pct",x+ww-a,mid-19,a,38,string.format("%.0f%%",pct),math.min(24,a*.26),p.fg,"center")
            end
        else
            local base=y+(step-54)/2
            q.txt(prefix.."-name",x,base,ww-183,29,clip(item.profile.name,(ww-183)/20-1),20)
            q.txt(prefix.."-state",x+ww-179,base,108,29,label,16,color,"right")
            local room=ww-(showTemp and live(s) and not issue and q.high and showInfo and ww>=412 and 270 or 123)
            if detail~="" then q.txt(prefix.."-job",x,base+28,room,24,clip(detail,room/15-1),15,issue and p.bad or p.sub) end
            if pct then
                q.txt(prefix.."-pct",x+ww-67,base,67,29,string.format("%.0f%%",pct),18,p.fg,"right")
                q.meter(prefix.."-meter",x+ww-101,base+37,101,pct/100,q.ink,5)
            end
        end
        if i>columns then q.box(prefix.."-rule",x,y,ww,1,p.line) end
    end
    if columns==2 then q.box("divider",w/2-10,60,1,h-88,p.line) end
    return q.scene
end
local function preview(d,snapshot,items)
    local p = d.p
    local printing, online = summary(items)
    d.icon("preview-icon",25,24,26,"printer-3d")
    d.text("preview-title",64,17,275,42,"3D 打印机",26)
    d.text("preview-count",367,21,155,37,#items.." 台设备",20,p.muted,"right")
    d.box("preview-header-rule",26,69,496,1,p.line)
    if #items == 0 then
        local label = "暂无打印机"
        if not snapshot.available then label = "打印机服务不可用"
        elseif snapshot.scanning then label = "正在扫描局域网" end
        d.text("preview-empty",26,111,496,50,label,31)
        d.text("preview-help",26,174,496,36,error_or(snapshot,"打开详情添加设备"),20,p.muted)
    elseif #items==1 then
        local it=items[1];local s=status(it);local value=progress(s);local _,tone=state_label(s)
        d.text("preview-machine",26,80,355,45,clip(it.profile.name,13),26)
        badge(d,"preview-badge",391,87,139,s)
        d.text("preview-job",26,130,340,32,live(s) and clip(s.jobName,16,"暂无打印任务") or "等待设备连接",19,p.muted)
        d.text("preview-pct",364,122,158,55,value and string.format("%.0f%%",value) or "—",39,p.fg,"right")
        d.progress("preview-progress",26,188,496,9,value,p[tone])
        local layer=live(s) and number(s.currentLayer)
        d.text("preview-layer",26,208,260,42,layer and (layer..(number(s.totalLayers) and " / "..s.totalLayers or "").." 层") or "",20,p.muted)
        local eta=live(s) and (s.state=="printing" or s.state=="paused") and number(s.remainingSeconds)
        d.text("preview-time",275,208,247,42,eta and "剩余 "..duration(eta) or route(it.profile),20,p.muted,"right")
    else
        -- Rank the overview only. Never change selection or the order of the device list.
        local groups={{},{},{},{},{}}
        for _,item in ipairs(items) do
            local s=status(item)
            local rank=not live(s) and 4 or s.state=="error" and 1 or s.state=="paused" and 2
                or s.state=="printing" and 3 or 5
            groups[rank][#groups[rank]+1]=item
        end
        local top={}
        for _,group in ipairs(groups) do
            for _,entry in ipairs(group) do if #top<3 then top[#top+1]=entry end end
        end
        for i,item in ipairs(top) do
            local s, id = status(item), "preview-"..key(item.profile.id)
            local y = 77+(i-1)*63
            local value = progress(s)
            d.text(id.."-name",26,y,206,32,clip(item.profile.name,9),23)
            local extra = live(s) and clip(s.jobName,12,route(item.profile)) or route(item.profile)
            d.text(id.."-job",26,y+30,206,25,extra,17,p.muted)
            badge(d,id.."-state",239,y+9,127,s)
            if value then
                local _, color = state_label(s)
                d.text(id.."-pct",449,y+1,73,28,string.format("%.0f%%",value),21,p.fg,"right")
                d.progress(id.."-progress",377,y+15,67,6,value,p[color])
                if number(s.remainingSeconds) then
                    d.text(id.."-remaining",375,y+32,147,26,duration(s.remainingSeconds),16,p.muted,"right")
                end
            end
            if i < 3 and i < #items then d.box(id.."-rule",26,y+60,496,1,p.line) end
        end
    end
    d.box("preview-footer-rule",26,265,496,1,p.line)
    local errors,paused=0,0
    for _,entry in ipairs(items) do
        local s=status(entry)
        if live(s) and s.state=="error" then errors=errors+1
        elseif live(s) and s.state=="paused" then paused=paused+1 end
    end
    local foot=errors>0 and (errors.." 台异常") or paused>0 and (paused.." 台暂停") or printing.." 台打印中"
    d.text("preview-summary",26,275,310,35,foot.."  ·  "..online.." 台在线",19,errors>0 and p.red or paused>0 and p.amber or p.muted)
    d.text("preview-open",337,275,185,35,#items == 0 and "添加设备" or "查看全部",20,p.fg,"right")
end

-- All seven pages share the same bounds, including when there is only one device.

return {
    preview = preview, adaptive=adaptive,
}
