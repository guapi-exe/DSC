-- Lua 5.4, from the project root. Exercise the bundled cards and both density and size changes.
DSC=assert(loadfile("protocol/card-kit.lua"))()
local weather=assert(loadfile("cards/weather/card.lua"))()
local servers=assert(loadfile("cards/servers/card.lua"))()
local count=0
local function context(size,theme,mode,small)
    return {theme=theme,width=size[1],height=size[2],surface=small and "preview" or "detail",focused=not small,
        actionFocus=0,settings={dscDensity=mode},data={},state={}}
end
local function overlap(a,b)
    return math.min(a.x+a.width,b.x+b.width)>math.max(a.x,b.x)+.01 and
        math.min(a.y+a.height,b.y+b.height)>math.max(a.y,b.y)+.01
end
local function render(card,c,checkLayout)
    local scene=assert(card.render(c));count=count+1
    local key=c.width.."x"..c.height.."/"..c.settings.dscDensity.."/"..(c.state.section or c.surface).." "
    local nodes,content={},{}
    assert(#scene.nodes<=256 and #scene.actions<=64,key.."scene limit")
    local function visible(n,i,kind)
        local s=scene.scroll
        if not s or i<=s[kind.."Start"] or i>s[kind.."End"] then return n end
        local top=math.max(n.y,s.top);local bottom=math.min(n.y+n.height,s.top+s.height)
        if top<bottom then return {id=n.id,x=n.x,width=n.width,y=top,height=bottom-top} end
    end
    for i,n in ipairs(scene.nodes) do
        assert(not nodes[n.id],key.."duplicate node "..n.id);nodes[n.id]=n
        if n.type~="line" then
            assert(n.width>0 and n.height>0,key.."bad geometry "..n.id)
            assert(n.x>=-.01 and n.x+n.width<=c.width+.01,key.."horizontal overflow "..n.id)
            if not scene.scroll then assert(n.y>=-.01 and n.y+n.height<=c.height+.01,key.."vertical overflow "..n.id) end
        end
        if checkLayout and (n.type=="text" or n.type=="icon" or n.type=="sparkline") then
            local box=visible(n,i,"node")
            if box then
                for _,other in ipairs(content) do assert(not overlap(box,other),key..other.id.." overlaps "..n.id) end
                content[#content+1]=box
            end
        end
    end
    for i,a in ipairs(scene.actions) do
        local box=visible(a,i,"action")
        for j=1,i-1 do
            local b=visible(scene.actions[j],j,"action")
            if box and b then assert(not overlap(box,b),key..a.id.." overlaps "..b.id) end
        end
    end
    return nodes,scene
end
local function forecast()
    local v={site={city="青岛市崂山区国家海洋科学研究中心",lat=36.3,lon=120.4},time="2026-08-17T15:10",temp=-28,code=1,day=1,
        feels=-35,humidity=100,wind=113,direction=298,gust=145,aqi=128,cloud=20,pressure=1017,visibility=25.5,uv=3.8,
        savedAt=1765801000,rise="05:10",set="19:32",index=16,hours={},days={}}
    for i=1,24 do
        v.hours[i]={time=string.format("%02d:00",(14+i)%24),code=i%3,day=1,temp=-28+i,feels=-35+i,humidity=100-i,
            pop=i%2==0 and 100 or 0,wind=113-i,mm=4.9,pressure=1016+i}
    end
    for i=1,31 do v.days[i]={date=string.format("2026-08-%02d",i),code=i%4,hi=-12,lo=-34,rain=i%3} end
    return v
end
local tiles={{471,245},{956,245},{471,504},{956,504},{956,543},{956,1101},{548,322},{322,548},
    {942,490},{1912,490},{1912,1008},{1434,1652},{300,300},{704,440},{640,242},{640,241},{300,600}}
local screens={{1024,768},{768,1024},{2048,1536},{1536,2048}}
local function weatherPreview(theme,mode)
    local v=forecast();v.today=v.days[v.index+1];v.days=nil;v.index=nil
    for i=24,8,-1 do v.hours[i]=nil end
    for _,size in ipairs(tiles) do
        local c=context(size,theme,mode,true)
        render(weather,c,true)
        c.weather={pending=0,data=v}
        for mask=0,15 do
            for i=1,4 do c.settings["dscField"..i]=(mask & (1 << (i-1)))~=0 end
            local n,s=render(weather,c,true)
            assert(#s.nodes<=48 and #s.actions==0)
            assert(n.temperature.text=="-28°" and n.condition.text=="晴间多云")
            assert((n.hour1~=nil)==c.settings.dscField3)
            if size[1]==956 and size[2]==1101 and mode~="compact" then
                assert((n["hour-curve1"]~=nil)==c.settings.dscField3)
            end
            assert(c.settings.dscField1 or not n.feels)
            assert(c.settings.dscField4 or not (n.pop1 or n.rain))
        end
        c.weather.stale=true;v.temp=nil;v.feels=nil;v.code=nil
        local n=render(weather,c,true);assert(n.temperature.text=="—")
        v.temp=-28;v.feels=-35;v.code=1
    end
end
local function details(size,theme,mode)
    local c=context(size,theme,mode,false);c.weather={pending=0,data=forecast()}
    for _,page in ipairs({"forecast","metrics","calendar","keys","location","network","computer"}) do
        c.state={section=page,layer=3,metric=4,hour=4,later=true}
        render(weather,c,true)
    end
    c.state={section="forecast",metric=3,layer=1,hour=8}
    local n=render(weather,c,true);assert(n.bars8 and n["rain-bar8"])
    assert(weather.on_event(c,{type="action",id="day2"}).date=="2026-08-18")
    c.state={section="forecast"};c.weather.data.hours[2].temp=nil
    local g=render(weather,c,true);assert(g.graph3 and not g.graph1,"missing observation must break the line")
end
local function host(i)
    return {name="书房 NAS "..i,age=5,history={0,32,11+i},memoryHistory={89,62,47+i},cpu=11+i,memory=47+i,
        disk=72,mount="/volume1",ramGiB=32,availableGiB=15,diskGiB=2000,freeGiB=560,rxHistory={12,16},txHistory={25,30}}
end
local function hostPreview(theme,mode)
    local a=host(1);a.name="研发中心 · 图片服务与数据库归档 NAS";a.cpu=100;a.memory=100;a.disk=100
    for _,size in ipairs({{471,245},{471,399},{471,400},{471,410},{471,421},{471,444},{471,445},{322,276},{322,548},{956,245}}) do
        local c=context(size,theme,mode,true);c.link={items={a}}
        for _,history in ipairs({false,true}) do
            a.history=history and {10,72,100} or nil
            a.memoryHistory=history and {66,52,100} or nil
            local n,s=render(servers,c,false);assert(#s.actions==0)
            for i=1,3 do
                local plot=n["plot"..i] or n["meter"..i]
                assert(n["val"..i].text=="100%" and (mode=="compact" or plot))
                if plot then
                    for j=1,3 do
                        assert(not overlap(plot,n["name"..j]) and not overlap(plot,n["val"..j]),
                            size[1].."x"..size[2].." "..plot.id.." collides with metric "..j)
                    end
                end
            end
        end
    end
    local c=context({471,245},theme,mode,true);c.link={items={}}
    for i=1,16 do c.link.items[i]=a end
    local n=render(servers,c,false)
    assert(n["card-status"].text=="16/16 在线 · 16 需关注")
end
local function hosts(size,theme,mode)
    local c=context(size,theme,mode,false);local items={host(1)};c.link={items=items}
    c.settings.dscAccent1="teal";c.settings.dscAccent2="purple"
    local function plots(n,prefix,suffix,i)
        local cpu,mem=n[prefix.."cpu"..suffix],n[prefix.."memory"..suffix]
        assert(cpu and mem and cpu.type=="sparkline" and mem.type=="sparkline",prefix.."missing independent plot")
        assert(not overlap(cpu,mem) and cpu.height>=20 and mem.height>=20)
        assert(cpu.values[1]==0 and cpu.values[3]==11+i and mem.values[1]==89 and mem.values[3]==47+i)
        assert(cpu.color~=mem.color and cpu.rangeMin==0 and mem.rangeMax==100)
    end
    plots(render(servers,c,true),"","-samples",1)
    for i=2,16 do
        items[i]=host(i)
        if i<=7 or i==16 then
            local n=render(servers,c,true)
            for k=1,math.min(i,6) do plots(n,"host-"..k.."-","",k) end
        end
    end
    c.state={page=3};plots(render(servers,c,true),"host-16-","",16)
    c.state=servers.on_event(c,{type="action",id="host-16"});plots(render(servers,c,true),"","-samples",16)
    c.state=servers.on_event(c,{type="action",id="fleet"});assert(c.state.page==3)
    c.state={};c.scrollOffsets={};plots(render(servers,c,true),"host-1-","",1)
    items[1].memoryHistory={0};items[2].history=nil;items[3].offline=true
    local n=render(servers,c,true)
    assert(not n["host-1-memory"] and n["host-1-cpu"] and n["host-2-memory"] and not n["host-2-cpu"])
    assert(n["host-3-reason"] and not n["host-3-cpu"])
end
for _,theme in ipairs({"light","dark"}) do
    for _,mode in ipairs({"compact","standard","detailed"}) do
        weatherPreview(theme,mode);hostPreview(theme,mode)
        for _,size in ipairs(screens) do details(size,theme,mode);hosts(size,theme,mode) end
    end
end
print("Verified "..count.." weather and host card scenes.")
