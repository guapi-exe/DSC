local machine_page = require("model").machine_page
local components_api = require("components")
local body = components_api.body
local mediaWidth = components_api.mediaWidth

local function portrait(ctx,n,x,y)
    local page=(ctx.state or {}).section or "fleet"
    if y<64 or y>=700 then return end
    if y<body.y then return 0,24,1 end
    -- Stack wide panels in the space between the device row and the fixed rail.
    local top,pitch=172,body.h+body.gap
    if machine_page(page) and ctx.hasDevices then
        if page=="camera" then
            if x<body.x+mediaWidth then
                local k=body.w/mediaWidth
                return body.x*(1-k),top-body.y*k,k
            end
            local base=962
            if n.id=="media-side" then n.width,n.height=body.w,306;return body.x-x,base-y,1 end
            if y>=600 then return -150,base+231-620,1 end
            if y>=380 then return -150,base+12-383,1 end
            n.width=n.width*1.6
            return -675,base+20-body.y,1
        end
        if page=="ams" then
            if n.id=="ams-surface" then n.height=1096;return 0,24,1 end
            if n.id:sub(1,6)=="spool-" then
                local i=tonumber(n.id:sub(7,7))-1
                local k,a=1.12,52+i*235
                local dx=161+(i%2)*460-a*k
                if n.id:sub(-3)=="-bg" then n.width=380;dx=dx-82.5*k end
                return dx,274+(i//2)*492-241*k,k
            end
            return 0,y>260 and 306 or 24,1
        end
        if page=="status" or page=="control" then
            local left=x<530
            local a,w=left and 28 or 537,left and 493 or 459
            local ratio=body.w/w
            local nx=body.x+(x-a)*ratio
            if not n.type then
                -- Inset shared segment edges to keep adjacent targets disjoint at fractional scales.
                nx=nx+.25
                n.width=n.width*ratio-.5
            elseif n.type=="icon" then nx=nx+(ratio-1)*n.width/2
            else
                if n.fontSize then n.fontSize=n.fontSize*1.12 end
                n.width=n.width*ratio
            end
            return nx-x,top+(left and 0 or pitch)-body.y,1
        end
    end
    if page=="fleet" and ctx.wallCount and ctx.wallCount>0 and not (ctx.state or {}).managePage then
        local count=ctx.wallCount
        local second=y>=426
        local right=x>=520
        if count<=2 or (count==3 and second) then
            local base=second and 728 or top
            local rel=y-(second and 426 or body.y)
            if n.height>240 then n.height=540
            elseif n.height>=100 then n.height=n.height*2 end
            if n.fontSize then n.fontSize=n.fontSize*1.15 end
            return 0,base-y+rel*2+((rel>0 and n.height<100) and 18 or 0),1
        end
        local slot=(second and 2 or 0)+(right and 1 or 0)
        local ratio=body.w/476
        local nx=body.x+(x-(right and 520 or 28))*ratio
        if n.type=="icon" then nx=nx+(ratio-1)*n.width/2
        else
            if n.fontSize then n.fontSize=n.fontSize*1.14 end
            n.width=n.width*ratio
        end
        local dy=top+slot*278-(second and 426 or body.y)
        return nx-x,dy,1
    end
    if n.height==body.h then n.height=1096;return 0,24,1 end
    -- Move whole rows (including their touch targets) into the taller panel.
    if page=="history" then
        local row=n.id:sub(1,4)=="log-" and tonumber(n.id:sub(5,5))
        if y>=570 then return 0,580,1 end
        if row then return 0,108+(row-1)*108+(n.id:sub(-5)=="-rule" and 0 or 46),1 end
        if n.id=="log-empty" then return 0,278,1 end
        return 0,y>=220 and 86 or 24,1
    end
    if page=="connection" then
        if y>=555 then return 0,580,1 end
        if y<228 then return 0,24,1 end
        if ctx.showDevice then return 0,24+math.floor((y-180)*1.36),1 end
        return 0,82+math.floor((y-228)/72)*104,1
    end
    if page=="fleet" and (ctx.state or {}).managePage then
        return 0,56+math.floor((y-182)/101)*119,1
    end
    return 0,308,1
end

return {
    portrait = portrait,
}
