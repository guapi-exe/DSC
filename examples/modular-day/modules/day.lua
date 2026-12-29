-- ctx.now is the screen's local ISO 8601 time. Lua patterns aren't required.
return function(now)
  local stamp = now or ""
  local hh, mm = stamp:sub(12, 13), stamp:sub(15, 16)
  local hour, minute = tonumber(hh), tonumber(mm)
  if not hour or not minute or hour < 0 or hour > 23 or minute < 0 or minute > 59 then
    return { date="时间未同步", time="--:--", progress=0, left="—" }
  end
  local minutes = hour*60 + minute
  local left = 1440 - minutes
  return {
    date = stamp:sub(1, 10), time = hh .. ":" .. mm, progress = minutes/1440,
    left = string.format("%d 小时 %02d 分", math.floor(left/60), left%60)
  }
end
