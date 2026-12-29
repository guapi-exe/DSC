-- Both surfaces read the same counter. Changing density never resets it.
return {
  render = function(ctx)
    local w,h = ctx.width,ctx.height
    local prefs = ctx.settings or {}
    local small = ctx.surface == "preview" or (not ctx.surface and not ctx.focused)
    local mode = prefs.dscDensity or "detailed"
    local full = mode ~= "compact" and mode ~= "standard"
    local light = ctx.theme == "light"
    local fg = light and "#202124" or "#F4F4F5"
    local accent = light and "#18765D" or "#80DDBA"
    local u = math.min(w/450, h/240)
    local count = (ctx.state or {}).count or 0
    local nodes = {}
    local function label(id,text,y,size,color)
      nodes[#nodes+1] = {id=id,type="text",x=w*.06,y=y*h,width=w*.88,height=size*u*1.35,
        text=text,fontSize=size*u,color=color,align="center"}
    end
    if mode ~= "compact" then
      label("greeting",prefs.greeting or "你好，桌面。",.07,18,fg)
    end
    label("counter",tostring(count),mode=="compact" and .27 or .22,68,accent)
    if full then
      local now = ctx.now or ""
      local stamp = #now>=16 and now:sub(12,16) or "等待校时"
      label("clock",small and stamp or "本地时间  "..stamp,.625,15,fg)
    end
    if not small then
      label("tip","旋转调整 · 单击归零",.81,17,fg)
    end
    return {width=w,height=h,background=light and "#F3F5F7" or "#202124",nodes=nodes}
  end,
  on_event = function(ctx,event)
    if event.type == "rotate" then
      return {count=math.max(-9999,math.min(9999,((ctx.state or {}).count or 0)+(event.delta or 0)))}
    end
    if event.type == "click" then return {count=0} end
    return nil
  end
}
