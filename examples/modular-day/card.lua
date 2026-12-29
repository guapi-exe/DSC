local day = require("day")
local preview = require("views.preview")
local detail = require("views.detail")

return {
  render = function(ctx)
    local view = ctx.surface == "detail" and detail or preview
    return view(ctx, day(ctx.now))
  end
}
