local preview = require("views.preview")
local palette = require("palette")

return function(ctx, day)
  local c = palette(ctx.theme)
  local scene = preview(ctx, day)
  local w, h = ctx.width, ctx.height
  local font = math.min(w, h)*.048
  table.insert(scene.nodes, { id="left", type="text", text="今日剩余  "..day.left,
    x=w*.075,y=h*.81,width=w*.85,height=h*.11,fontSize=font,color=c.muted })
  return scene
end
