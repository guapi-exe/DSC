local canvas_api = require("canvas")
local number = canvas_api.number
local key = canvas_api.key
local model_api = require("model")
local status = model_api.status
local visible = model_api.visible
local page_index = model_api.page_index
local selection = model_api.selection
local can_control = model_api.can_control
local machine_page = model_api.machine_page
local components_api = require("components")
local alerts = components_api.alerts
local alert_key = components_api.alert_key
local locked = components_api.locked
local adjustment = require("views.control").adjustment
local views_fleet_api = require("views.fleet")
local groups = views_fleet_api.groups
local filtered = views_fleet_api.filtered
local wall_pages = views_fleet_api.wall_pages

local function on_event(ctx,event)
    if event.type ~= "action" then return nil end
    local prior = ctx.state or {}
    local s = {section=prior.section,selected=prior.selected,alerts=prior.alerts,fleetPage=prior.fleetPage,
        groups=prior.groups,cool=prior.cool,groupFilter=prior.groupFilter,onlyIssues=prior.onlyIssues,onlyRunning=prior.onlyRunning,
        discoveryPage=prior.discoveryPage,connectionDevice=prior.connectionDevice}
    local snapshot = ctx.printers or {}
    local items, id = visible(snapshot,s), event.id or ""
    local picked=selection(items,s.selected)
    if s.selected and picked and picked.profile.id~=s.selected then picked=nil end
    if id=="farm-filter" then
        s.groupFilter=((s.groupFilter or 0)+1)%6
        if s.groupFilter==0 then s.groupFilter=nil end
        s.fleetPage=1
    elseif id=="farm-alerts" then s.onlyIssues=not s.onlyIssues;s.onlyRunning=nil;s.fleetPage=1
    elseif id=="farm-running" then s.onlyRunning=not s.onlyRunning;s.onlyIssues=nil;s.fleetPage=1
    elseif id=="farm-all" then s.groupFilter,s.onlyIssues,s.onlyRunning,s.fleetPage=nil,nil,nil,1
    elseif id=="farm-edit" then s.managePage=1
    elseif id=="farm-done" then s.managePage=nil
    elseif id=="group-prev" or id=="group-next" then
        local page,pages=page_index(prior.managePage,#items)
        s.managePage=math.min(pages,math.max(1,page+(id=="group-next" and 1 or -1)))
    elseif id:sub(1,7)=="assign-" and prior.managePage then
        local j,row=tonumber(id:sub(8,8)),nil
        local page=page_index(prior.managePage,#items)
        for _,it in ipairs(items) do
            if key(alert_key(it))==id:sub(10) then row=it;break end
        end
        if not row or not groups[j] then return nil end
        s.groups=s.groups or {};s.groups[alert_key(row)]=j~=1 and j or nil
        s.managePage=page
    elseif id:sub(1,6)=="quick-" then
        local list=filtered(items,s)
        local page=wall_pages(s,#list)
        local first=(page-1)*4+1
        if first~=#list then return nil end
        s.section,s.selected=id:sub(7),list[first].profile.id
    elseif id=="view-camera" or id=="view-cover" then s.cover=id=="view-cover"
    elseif id=="refresh" then return nil
    elseif id=="log-next" or id=="log-prev" then s.logPage=math.max(1,(prior.logPage or 1)+(id=="log-next" and 1 or -1))
    elseif id=="ams-next" or id=="ams-prev" then s.amsPage=math.max(1,(prior.amsPage or 1)+(id=="ams-next" and 1 or -1))
    elseif id:sub(1,5)=="cool-" and picked then
        local t=tonumber(id:sub(6))
        if not t or (t~=0 and (t<30 or t>50 or t%5~=0)) then return nil end
        s.cool=s.cool or {};s.cool[alert_key(picked)]=t>0 and t or nil;s.logPage=prior.logPage
    elseif id=="return-fleet" then
        s.section,s.selected="fleet",nil
    elseif (id=="jump-camera" or id=="jump-ams" or id=="jump-history") and picked then
        s.section,s.selected=id:sub(6),picked.profile.id
    elseif id=="go-control" and picked then
        s.section,s.selected="control",picked.profile.id
    elseif id:sub(1,6)=="alert-" and picked then
        local mode=id:sub(7)
        if mode~="sound" and mode~="silent" and mode~="off" then return nil end
        s.alerts=s.alerts or {}
        if mode=="sound" then s.alerts[alert_key(picked)]=nil else s.alerts[alert_key(picked)]=mode end
        s.selected=picked.profile.id
    elseif (id:sub(1,6)=="speed-" or id:sub(1,4)=="fan-") and picked then
        local target=id:sub(1,6)=="speed-" and tonumber(id:sub(7)) or nil
        local kind=target and "speed" or id:sub(5)
        local job=status(picked).jobName
        if picked.profile.source=="cloud" or not number(ctx.epochSeconds) or locked(snapshot,picked)
            or not job or job=="" or not can_control(picked,kind) then return nil end
        s.selected=picked.profile.id
        s.adjust={id=s.selected,kind=kind,job=job,target=target,expires=ctx.epochSeconds+20}
    elseif id:sub(1,7)=="target-" then
        local a=adjustment(ctx,picked)
        local n=tonumber(id:sub(8))
        if not a or a.kind=="speed" or not n or n<0 or n>100 or n%25~=0 then return nil end
        s.adjust={id=a.id,kind=a.kind,job=a.job,target=n,expires=a.expires}
    elseif id=="adjust-dismiss" or id=="adjust-apply" then
        s.adjust=nil
    elseif id:sub(1,4) == "tab-" then
        s.section = id:sub(5)
        if machine_page(s.section) then
            if picked then s.selected=picked.profile.id end
        elseif s.section=="fleet" then s.selected=nil end
        s.connectionDevice = s.section == "connection"
    elseif id == "open-connection" or id == "open-connection-empty" then
        s.section,s.selected = "connection",nil
        s.connectionDevice = nil
    elseif id:sub(1,11) == "fleet-page-" then
        local page,pages = wall_pages(s,#filtered(items,s))
        s.fleetPage = math.min(pages,math.max(1,page+(id == "fleet-page-next" and 1 or -1)))
    elseif id:sub(1,15) == "discovery-page-" then
        local page,pages = page_index(s.discoveryPage,#(snapshot.candidates or {}))
        s.discoveryPage = math.min(pages,math.max(1,page+(id == "discovery-page-next" and 1 or -1)))
    elseif id:sub(1,7) == "device-" then
        for _, item in ipairs(items) do
            if id == "device-"..key(item.profile.id) then
                s.selected,s.section = item.profile.id,"status"
                return s
            end
        end
        return nil
    elseif id == "machine-prev" or id == "machine-next" then
        local _, index = selection(items,s.selected)
        local item = items[index+(id == "machine-next" and 1 or -1)]
        if item then s.selected = item.profile.id end
    elseif id == "cancel-open" or id == "remove-open" then
        local item = selection(items,s.selected)
        local time = number(ctx.epochSeconds)
        local action = id == "cancel-open" and "cancel" or "remove"
        if snapshot.available and time and item and (action == "remove" or can_control(item,"cancel")) then
            s.confirm = {action=action,id=item.profile.id,job=status(item).jobName or "",expires=time+20}
        end
    elseif id == "scan" then
        s.selected = nil
        s.discoveryPage = 1
        s.connectionDevice = nil
    elseif id == "show-discovery" then
        s.connectionDevice = nil
    elseif id == "show-connection-device" then
        s.connectionDevice = true
    elseif id ~= "cancel-dismiss" and id ~= "cancel-confirm" and id ~= "remove-dismiss"
        and id ~= "remove-confirm" and id ~= "back" then
        return nil
    end
    return s
end

return {
    on_event = on_event,
}
