-- No browser or computer is needed to execute this card.
return {
  render = function(ctx)
    local w, h = ctx.width, ctx.height
    local dark = ctx.theme ~= "light"
    local fg, bg = dark and "#E9F0F4" or "#14202D", dark and "#0B1117" or "#F3F5F7"
    return {width=w, height=h, background=bg, nodes={
      {id="greeting",type="text",x=w*0.06,y=h*0.1,width=w*0.88,height=h*0.16,
       text=ctx.settings.greeting or "你好，桌面。",fontSize=h*0.07,color=fg},
      {id="counter",type="text",x=w*0.06,y=h*0.34,width=w*0.88,height=h*0.3,
       text=tostring(ctx.state.count or 0),fontSize=h*0.22,color="#80DDBA"},
      {id="tip",type="text",x=w*0.06,y=h*0.8,width=w*0.88,height=h*0.1,
       text="旋转调整 · 单击归零",fontSize=h*0.04,color=fg}
    }}
  end,
  on_event = function(ctx,event)
    if event.type == "rotate" then
      return {count=math.max(-9999, math.min(9999, (ctx.state.count or 0)+(event.delta or 0)))}
    end
    if event.type == "click" then return {count=0} end
    return nil
  end
}
