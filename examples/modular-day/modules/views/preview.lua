local palette = require("palette")
return function(ctx, day)
  local c = palette(ctx.theme)
  local w, h = ctx.width, ctx.height
  local s = math.min(h, w*.8)
  return { width=w, height=h, background=c.bg, nodes={
    {id="date",type="text",text=day.date,x=w*.075,y=h*.10,width=w*.85,height=h*.14,fontSize=s*.079,color=c.muted},
    {id="time",type="text",text=day.time,x=w*.07,y=h*.29,width=w*.86,height=h*.32,fontSize=s*.24,color=c.fg},
    {id="day",type="progress",value=day.progress,x=w*.075,y=h*.72,width=w*.85,height=h*.035,radius=8,color=c.accent,background=c.track}
  }}
end
