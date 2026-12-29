local canvas_api = require("canvas")
local kinds = canvas_api.kinds
local job_states = canvas_api.job_states
local page_size = canvas_api.page_size
local number = canvas_api.number
local clip = canvas_api.clip

local function status(item) return item.status or {} end
local function live(s) return s.connection == "online" and not s.stale end
local function route(profile)
    return profile.source == "cloud" and "云端" or kinds[profile.kind] or "局域网"
end
-- Keep the selected transport stable in a detail view. Only the overview may
-- prefer a live cloud report to a stale local connection for the same machine.
local function visible(snapshot,state)
    local lan, cloud = snapshot.printers or {}, snapshot.cloud
    if not cloud or not cloud.loggedIn then return lan end
    local items, serials = {}, {}
    local pinned = state.section ~= "fleet" and state.selected
    for _, row in ipairs(lan) do
        items[#items+1] = row
        local p = row.profile
        if p.kind == "bambu" and p.serial and p.serial ~= "" then serials[p.serial:lower()] = #items end
    end
    for _, row in ipairs(cloud.devices or {}) do
        local ix = serials[(row.profile.serial or ""):lower()]
        if not ix then items[#items+1] = row
        elseif pinned == row.profile.id or (pinned ~= items[ix].profile.id and not live(status(items[ix])) and live(status(row))) then
            items[ix] = row
        end
    end
    return items
end
local function state_label(s)
    if s.connection == "connecting" then return s.updatedAt and "正在重连" or "正在连接", "muted" end
    if s.connection == "offline" then return "离线", "amber" end
    if s.connection == "unconfigured" then return "未配对", "muted" end
    if s.connection ~= "online" then return "等待连接", "muted" end
    if s.stale then return "状态已过期", "amber" end
    local detail = job_states[s.state] or job_states.unknown
    return detail[1], detail[2]
end
local function badge(d,id,x,y,w,s)
    local label, color = state_label(s)
    d.box(id.."-dot",x,y+13,9,9,d.p[color],5)
    d.text(id.."-text",x+17,y,w-17,34,label,19,d.p[color])
end
local function progress(s)
    local n = live(s) and number(s.progress)
    if n then return math.max(0, math.min(100,n)) end
end
local function duration(n)
    n = number(n)
    if not n or n < 0 then return "—" end
    if n == 0 then return "0 分" end
    local minutes = math.ceil(n/60)
    if minutes < 60 then return minutes.." 分" end
    return (minutes//60).." 小时 "..(minutes%60).." 分"
end
local function summary(items)
    local printing, online = 0, 0
    for _, item in ipairs(items) do
        local s = status(item)
        if live(s) then online = online + 1 end
        if live(s) and s.state == "printing" then printing = printing + 1 end
    end
    return printing, online
end
local function page_index(value, count)
    local pages = math.max(1, math.ceil(count/page_size))
    return math.min(pages,math.max(1,math.floor(number(value) or 1))),pages
end
local function pager(d,id,page,pages)
    if pages == 1 then return end
    d.button(id.."-prev",645,607,108,"上一页",nil,page>1)
    d.text(id.."-count",760,613,101,35,page.." / "..pages,19,d.p.muted,"center")
    d.button(id.."-next",868,607,108,"下一页",nil,page<pages)
end
local function selection(items,id)
    for i, item in ipairs(items) do if item.profile.id == id then return item,i end end
    return items[1],1
end
local function has_capability(s,command)
    for _, capability in ipairs(s.capabilities or {}) do
        if capability == command then return true end
    end
    return false
end
local function can_control(item,command)
    if not item or not item.profile.allowControl then return false end
    local s = status(item)
    if not live(s) or not has_capability(s,command) then return false end
    if command~="lightOn" and command~="lightOff" then
        if item.profile.source=="cloud" or (item.profile.kind=="bambu" and s.controlAccess~="available") then return false end
    end
    if command=="speed" or command=="fanPart" or command=="fanAux" or command=="fanChamber" then
        return item.profile.kind=="bambu" and s.controlAccess~="signed-required" and s.state=="printing"
            and s.jobName and s.jobName~="" and number(s[command])~=nil
    end
    if command == "pause" then return s.state == "printing" end
    if command == "resume" then return s.state == "paused" end
    if command == "cancel" then return s.state == "printing" or s.state == "paused" end
    return true
end
local function confirm_is_current(ctx,item,action)
    local confirm = (ctx.state or {}).confirm
    local time = number(ctx.epochSeconds)
    return type(confirm) == "table" and time and number(confirm.expires) and time < confirm.expires
        and item and action == confirm.action and item.profile.id == confirm.id
        and (action == "remove" or can_control(item,"cancel") and (status(item).jobName or "") == confirm.job)
end
local function error_or(snapshot,fallback)
    return clip(snapshot.error,42,fallback)
end
local function has_error(snapshot)
    return type(snapshot.error) == "string" and snapshot.error ~= ""
end
local function machine_page(section)
    return section=="status" or section=="control" or section=="ams" or section=="camera" or section=="history"
end

return {
    status = status,
    live = live,
    route = route,
    visible = visible,
    state_label = state_label,
    badge = badge,
    progress = progress,
    duration = duration,
    summary = summary,
    page_index = page_index,
    pager = pager,
    selection = selection,
    can_control = can_control,
    confirm_is_current = confirm_is_current,
    error_or = error_or,
    has_error = has_error,
    machine_page = machine_page,
}
