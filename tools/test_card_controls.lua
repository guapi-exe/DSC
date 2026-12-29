-- Run from the project root with Lua 5.4. Check the visual line, not just the hit box:
-- LVGL positions labels at the top and centres the text horizontally only.
DSC=assert(loadfile("protocol/card-kit.lua"))()
local usage=assert(loadfile("cards/ai-usage/card.lua"))()
local function by_id(list,id)
    for _,item in ipairs(list) do if item.id==id then return item end end
    error("missing "..id)
end
local function same_centre(a,b)
    assert(math.abs(a.x+a.width/2-b.x-b.width/2)<.01,b.id.." horizontal offset")
    assert(math.abs(a.y+a.height/2-b.y-b.height/2)<.01,b.id.." vertical offset")
end
local count=0
local function check(scene,key,suffix)
    local action=by_id(scene.actions,key)
    local text=by_id(scene.nodes,key..(suffix or "-label"))
    same_centre(action,text)
    -- One line of Noto CJK ink; a tall label centred geometrically still paints high.
    assert(text.align=="center" and text.height/text.fontSize>=1.44 and text.height/text.fontSize<=1.66,key.." line metrics")
    assert(text.width<=action.width+.01 and text.height<=action.height+.01,key.." outside action")
    count=count+1
    return action
end
local function context(theme,size,mode,detail)
    return {theme=theme,width=size[1],height=size[2],surface=detail and "detail" or "preview",focused=detail,actionFocus=-1,
        settings={dscDensity=mode},data={system={}},state={},timeZone="UTC",now="2026-12-29T10:00:00Z",
        clock={clockValid=true,now="2026-12-29T10:00:00Z",timer={state="idle"},stopwatch={state="idle",laps={}},alarms={}}}
end
local function periods(c)
    for _,days in ipairs({7,30,1,90,365}) do
        c.state={periodDays=days,section="trends"}
        local scene=usage.render(c)
        local active=by_id(scene.nodes,"usage-period-selection")
        same_centre(by_id(scene.actions,"period-"..days),active)
        assert(active.motion=="selection")
        for _,v in ipairs({7,30,1,90,365}) do
            if v==days or v==7 or v==30 or c.focused then
                local a=check(scene,"period-"..v)
                assert(usage.on_event(c,{type="action",id=a.id}).periodDays==v)
            end
        end
        if c.focused then
            for _,k in ipairs({"chart-stacked","chart-candles","metric-tokens","group-tool","group-model"}) do check(scene,k) end
        end
    end
end
local clock=assert(loadfile("cards/clock/card.lua"))()
local weather=assert(loadfile("cards/weather/card.lua"))()
local calendar=assert(loadfile("cards/calendar/card.lua"))()
for _,theme in ipairs({"dark","light"}) do
    for _,mode in ipairs({"compact","standard","detailed"}) do
        for _,size in ipairs({{548,322},{956,245},{471,245},{322,548}}) do periods(context(theme,size,mode,false)) end
        for _,size in ipairs({{1024,768},{768,1024}}) do
            periods(context(theme,size,mode,true))
            local c=context(theme,size,mode,true)
            c.state={section="timer"}
            local timer=clock.render(c)
            for _,id in ipairs({"preset-5","preset-25","timer-start"}) do check(timer,id,"-text") end
            c.state={}
            local city=weather.render(c)
            for _,id in ipairs({"location","computer","network"}) do check(city,id,"-txt") end
            local cal=calendar.render(c)
            check(cal,"today","-text");check(cal,"pin")
        end
    end
end
print("Verified "..count.." centred card controls.")
