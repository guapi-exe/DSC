local portrait_page = require("navigation").portrait_page
local render = require("render").render
local on_event = require("events").on_event
local portrait = require("portrait").portrait

local ui = require("ui")
local standard=portrait_page(render,portrait)
local function responsive(ctx)
    ctx.attachScroll=ui.attachScroll
    local state,feed=ctx.state or {},ctx.printers or {}
    local page=state.section or "fleet"
    local tall=ctx.height>ctx.width and (ctx.surface=="detail" or (not ctx.surface and ctx.focused))
    ctx.tall=nil
    -- Position virtual rows in native portrait coordinates. Projecting each
    -- row by its moving y-coordinate would reclassify rows as headers/tabs.
    if tall and (page=="status" or ctx.scrollOffsets and ((page=="fleet" and (#(feed.printers or {})>0 or #(feed.cloud and feed.cloud.devices or {})>0))
      or page=="history" or (page=="connection" and not state.connectionDevice and #(feed.candidates or {})>0))) then
        ctx.tall=true;return render(ctx)
    end
    return standard(ctx)
end
local entry={render=responsive,on_event=on_event}
if DSC then return DSC.bind("printers",entry) end
return entry
