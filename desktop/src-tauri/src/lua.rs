use crate::{
    model::*,
    store::{color, validate_source},
};
use mlua::{
    ChunkMode, Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, MultiValue, StdLib, Table,
    Value, VmState,
};
use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    time::{Duration, Instant},
};

pub fn render(
    source: &str,
    context: serde_json::Value,
    event: Option<&CardEvent>,
) -> Result<(CardScene, Option<Object>)> {
    render_chunk(source, context, event, Duration::from_millis(100))
        .map_err(|e| crate::card_modules::locate_error(source, e))
}

// Layout matrices run many independent snapshots concurrently on shared CI hosts.
// Give these fixtures scheduling headroom; keep the VM instruction and memory caps.
#[cfg(test)]
pub(crate) fn render_fixture(
    source: &str,
    context: serde_json::Value,
) -> Result<(CardScene, Option<Object>)> {
    render_chunk(source, context, None, Duration::from_secs(2))
        .map_err(|e| crate::card_modules::locate_error(source, e))
}

// A card must opt in; older scripts may compare the independent per-period histories.
fn project_usage_history(source: &str, ctx: &mut serde_json::Value) {
    if source.lines().next()!=Some("-- dsc-feed: usage-history-v1") { return; }
    let Some(usage)=ctx.pointer_mut("/data/usage").and_then(|v| v.as_object_mut()) else {return};
    if !usage.get("history").and_then(|v| v["daily"].as_array()).is_some_and(|v|!v.is_empty()){return;}
    usage.remove("daily");
    if let Some(periods)=usage.get_mut("windows").and_then(|v|v.as_array_mut()){
        for period in periods {
            if let Some(row)=period.as_object_mut(){row.remove("daily");}
        }
    }
}

fn render_chunk(
    source: &str,
    mut context: serde_json::Value,
    event: Option<&CardEvent>,
    time_limit: Duration,
) -> Result<(CardScene, Option<Object>)> {
    validate_source(source)?;
    project_usage_history(source,&mut context);
    normalize_json_numbers(&mut context);
    let lua = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )
    .map_err(|e| e.to_string())?;
    lua.set_memory_limit(4 * 1024 * 1024)
        .map_err(|e| e.to_string())?;
    // pcall/xpcall are removed too: a script must not swallow the instruction-budget error forever.
    for name in [
        "io",
        "os",
        "package",
        "debug",
        "dofile",
        "loadfile",
        "load",
        "require",
        "collectgarbage",
        "print",
        "warn",
        "pcall",
        "xpcall",
        "coroutine",
    ] {
        lua.globals()
            .set(name, Value::Nil)
            .map_err(|e| e.to_string())?;
    }
    restrict_string_patterns(&lua).map_err(lua_error)?;
    let steps = Rc::new(Cell::new(0u32));
    let counter = steps.clone();
    let started = Instant::now();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(1000),
        move |_, _| {
            let count = counter.get() + 1000;
            counter.set(count);
            if count >= 200_000 {
                return Err(mlua::Error::RuntimeError("Lua 超过指令预算".into()));
            }
            if started.elapsed() > time_limit {
                return Err(mlua::Error::RuntimeError("Lua 超过时间预算".into()));
            }
            Ok(VmState::Continue)
        },
    )
    .map_err(|e| e.to_string())?;
    if source.contains("DSC.") {
        let kit: Table = lua.load(include_str!("../../../protocol/card-kit.lua"))
            .set_name("card-kit.lua").set_mode(ChunkMode::Text).eval().map_err(lua_error)?;
        lua.globals().set("DSC",kit).map_err(lua_error)?;
    }
    let module: Table = lua
        .load(source)
        .set_name("card.lua")
        .set_mode(ChunkMode::Text)
        .eval()
        .map_err(lua_error)?;
    let ctx: Table = match lua
        .to_value_with(
            &context,
            mlua::SerializeOptions::new()
                .serialize_none_to_null(false)
                .serialize_unit_to_null(false),
        )
        .map_err(lua_error)?
    {
        Value::Table(t) => t,
        _ => return Err("无效卡片上下文".into()),
    };
    let mut new_state = None;
    if let Some(event) = event {
        if !["rotate", "click", "back", "tick", "action"].contains(&event.kind.as_str())
            || (event.kind=="action" && event.id.as_ref().is_none_or(|s|s.is_empty()||s.len()>64))
            || event
                .delta
                .is_some_and(|v| !v.is_finite() || v.abs() > 1000.)
        {
            return Err("无效卡片事件".into());
        }
        if let Some(handler) = module
            .get::<Option<Function>>("on_event")
            .map_err(lua_error)?
        {
            let mut event_value = serde_json::to_value(event).map_err(|e| e.to_string())?;
            normalize_json_numbers(&mut event_value);
            let result: Value = handler
                .call((
                    ctx.clone(),
                    lua.to_value_with(
                        &event_value,
                        mlua::SerializeOptions::new()
                            .serialize_none_to_null(false)
                            .serialize_unit_to_null(false),
                    )
                    .map_err(lua_error)?,
                ))
                .map_err(lua_error)?;
            if !matches!(result, Value::Nil) {
                check_tree(&result, 0, &mut 0, &mut HashSet::new())?;
                let mut object: Object = lua
                    .from_value(result.clone())
                    .map_err(|_| "on_event 必须返回状态对象或 nil".to_string())?;
                for value in object.values_mut() {
                    normalize_json_numbers(value);
                }
                if serde_json::to_vec(&object)
                    .map_err(|e| e.to_string())?
                    .len()
                    > 32 * 1024
                {
                    return Err("卡片状态超过 32KiB".into());
                }
                ctx.set(
                    "state",
                    lua.to_value_with(
                        &object,
                        mlua::SerializeOptions::new()
                            .serialize_none_to_null(false)
                            .serialize_unit_to_null(false),
                    )
                    .map_err(lua_error)?,
                )
                .map_err(lua_error)?;
                new_state = Some(object);
            } else {
                ctx.set(
                    "state",
                    lua.to_value_with(
                        &context["state"],
                        mlua::SerializeOptions::new()
                            .serialize_none_to_null(false)
                            .serialize_unit_to_null(false),
                    )
                    .map_err(lua_error)?,
                )
                .map_err(lua_error)?;
            }
        }
    }
    let function: Function = module
        .get("render")
        .map_err(|_| "卡片必须返回包含 render 函数的模块".to_string())?;
    let result: Value = function.call(ctx).map_err(lua_error)?;
    check_tree(&result, 0, &mut 0, &mut HashSet::new())?;
    let mut scene: CardScene = lua
        .from_value(result)
        .map_err(|_| "render 返回值不符合 CardScene 协议".to_string())?;
    for action in &mut scene.actions {
        if let Some(clock)=&mut action.clock {
            if let Some(weekdays)=clock.get_mut("alarm").and_then(|v|v.get_mut("weekdays")) {
                if weekdays.as_object().is_some_and(|o|o.is_empty()) {*weekdays=serde_json::json!([]);}
            }
        }
    }
    if scene.data_status.is_none() { scene.data_status=Some("ready".into()); }
    validate_scene(&scene)?;
    if scene.width != context["width"].as_u64().unwrap_or(0) as u32
        || scene.height != context["height"].as_u64().unwrap_or(0) as u32
    {
        return Err("场景尺寸必须等于上下文尺寸".into());
    }
    Ok((scene, new_state))
}
// The board's cJSON bridge injects safe integral JSON numbers as LuaInteger.
// Normalize context, events and returned state so tostring(3) agrees on both runtimes.
fn normalize_json_numbers(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Number(number) => {
            if let Some(n) = number.as_f64() {
                if n.is_finite() && n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 {
                    *number = serde_json::Number::from(n as i64);
                } else if let Some(float) = serde_json::Number::from_f64(n) {
                    *number = float;
                }
            }
        }
        serde_json::Value::Array(values) => {
            for value in values {
                normalize_json_numbers(value);
            }
        }
        serde_json::Value::Object(values) => {
            for value in values.values_mut() {
                normalize_json_numbers(value);
            }
        }
        _ => {}
    }
}
// Lua patterns execute in C and do not advance the instruction hook. SDK v1 permits
// bounded literal searches only; match the device wrapper, including Lua truthiness.
fn restrict_string_patterns(lua: &Lua) -> mlua::Result<()> {
    let strings: Table = lua.globals().get("string")?;
    strings.set("dump", Value::Nil)?;
    for name in ["find", "match", "gmatch", "gsub"] {
        let original: Function = strings.get(name)?;
        let wrapper = lua.create_function(move |lua, args: MultiValue| {
            let input = lua.coerce_string(args.front().cloned().unwrap_or(Value::Nil))?
                .ok_or_else(|| mlua::Error::RuntimeError("String search requires string arguments".into()))?;
            let pattern = lua.coerce_string(args.get(1).cloned().unwrap_or(Value::Nil))?
                .ok_or_else(|| mlua::Error::RuntimeError("String search requires string arguments".into()))?;
            if input.as_bytes().len() > 65536 || pattern.as_bytes().len() > 256 {
                return Err(mlua::Error::RuntimeError("String search size budget exceeded".into()));
            }
            let plain = name == "find" && args.get(3).is_some_and(|v| !matches!(v, Value::Nil | Value::Boolean(false)));
            if !plain && pattern.as_bytes().iter().any(|b| b"^$()%.[]*+-?".contains(b)) {
                return Err(mlua::Error::RuntimeError("Lua patterns are disabled; use literal strings (or string.find with plain=true)".into()));
            }
            original.call::<MultiValue>(args)
        })?;
        strings.set(name, wrapper)?;
    }
    Ok(())
}
fn check_tree(
    value: &Value,
    depth: usize,
    count: &mut usize,
    path: &mut HashSet<usize>,
) -> Result<()> {
    *count += 1;
    if depth > 24 || *count > 8192 {
        return Err("Lua 返回数据超过深度或条目预算".into());
    }
    match value {
        Value::Table(table) => {
            let pointer = table.to_pointer() as usize;
            if !path.insert(pointer) {
                return Err("Lua 返回数据包含循环引用".into());
            }
            for pair in table.pairs::<Value, Value>() {
                let (k, v) = pair.map_err(lua_error)?;
                check_tree(&k, depth + 1, count, path)?;
                check_tree(&v, depth + 1, count, path)?;
            }
            path.remove(&pointer);
        }
        Value::String(s) => {
            if s.as_bytes().len() > 4096 {
                return Err("Lua 返回字符串超过 4096 字节".into());
            }
        }
        Value::Nil | Value::Boolean(_) | Value::Integer(_) => {}
        Value::Number(n) => {
            if !n.is_finite() {
                return Err("Lua 返回非有限数值".into());
            }
        }
        _ => return Err("Lua 返回数据包含不可序列化类型".into()),
    }
    Ok(())
}
fn lua_error(error: mlua::Error) -> String {
    error.to_string().chars().take(1000).collect()
}
pub fn validate_scene(scene: &CardScene) -> Result<()> {
    if scene.data_status.as_deref().is_some_and(|s| !matches!(s,"loading"|"ready"|"cached"|"stale"|"offline"|"error"|"unconfigured")) {
        return Err("未知卡片状态".into());
    }
    if !(64..=2048).contains(&scene.width)
        || !(64..=2048).contains(&scene.height)
        || !color(&scene.background)
        || scene.nodes.len() > 256
    {
        return Err("场景尺寸、背景或节点数量无效".into());
    }
    let mut ids = HashSet::new();
    if scene.actions.len()>64 {return Err("场景最多包含 64 个交互热区".into());}
    let mut action_ids=HashSet::new();
    if let Some(s) = &scene.scroll {
        if !(2..=48).contains(&s.key.len()) || !s.key.starts_with(|c: char| c.is_ascii_lowercase()) ||
            !s.key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') ||
            s.height < 1 || s.height > scene.height || s.top > scene.height - s.height ||
            s.extent <= s.height || s.extent > 1_048_576 || s.min_offset > s.offset ||
            s.offset > s.max_offset || s.max_offset > s.extent - s.height ||
            s.node_start >= s.node_end || s.node_end > scene.nodes.len() ||
            s.action_start > s.action_end || s.action_end > scene.actions.len() {
            return Err("卡片滚动区域无效".into());
        }
    }
    for (index,a) in scene.actions.iter().enumerate() {
        let moving=scene.scroll.as_ref().is_some_and(|s| (s.action_start..s.action_end).contains(&index));
        if a.notes.as_ref().is_some_and(|v|!v.is_object()||a.navigation.is_some()||a.clock.is_some()||v.to_string().len()>16384){return Err("便签操作格式无效".into());}
        if a.clock.as_ref().is_some_and(|v|!v.is_object()||a.navigation.is_some()||v.to_string().len()>16384){return Err("时钟操作格式无效".into());}
        if a.printer.as_ref().is_some_and(|v|!v.is_object()||a.navigation.is_some()||a.clock.is_some()||a.notes.is_some()||v.get("secret").is_some()||v.to_string().len()>16384){return Err("打印机操作格式无效".into());}
        if a.id.is_empty()||a.id.len()>64||!action_ids.insert(&a.id)||
            [a.x,a.y,a.width,a.height].iter().any(|v|!v.is_finite())||
            a.x<0.||a.width<1.||a.height<1.||a.height>scene.height as f64||a.x+a.width>scene.width as f64||
            (if moving {a.y < -4096. || a.y+a.height>8192. || a.tab_selected.is_some() || a.navigation.is_some()}
             else {a.y<0.||a.y+a.height>scene.height as f64})||
            a.navigation.as_deref().is_some_and(|v|v!="home") {
            return Err("卡片交互热区无效或重复".into());
        }
    }
    let mut moving_selectors=0;
    let mut avatars=0;
    for n in &scene.nodes {
        if let Some(motion)=&n.motion {
            moving_selectors+=1;
            if !["selection","action-focus"].contains(&motion.as_str())||n.kind!="rect"||moving_selectors>12 {return Err("选择动画仅支持最多 12 个矩形滑块".into());}
        }
        if n.focus_inset.is_some_and(|v|!v.is_finite()||!(0.0..=64.0).contains(&v)||n.motion.as_deref()!=Some("action-focus")){return Err("焦点缩进无效".into());}
        if n.centered.is_some() && n.kind != "bars" {
            return Err("仅柱状图支持居中绘制".into());
        }
        if n.knob_radius.is_some_and(|v| n.kind != "progress" || !v.is_finite() || !(0.0..=64.0).contains(&v)) {
            return Err("进度条滑块半径无效".into());
        }
        if n.revision.is_some() && (n.kind != "rect" || n.id != "music-cover") {
            return Err("封面版本仅适用于音乐封面矩形".into());
        }
        if n.id.is_empty()
            || n.id.len() > 64
            || !ids.insert(&n.id)
            || !["text", "rect", "line", "progress", "sparkline", "bars", "icon", "avatar", "heatmap", "usage-chart"].contains(&n.kind.as_str())
        {
            return Err("节点 ID 或类型无效".into());
        }
        if n.kind == "icon" && !["monitor", "github", "git-merge", "git-pull-request", "git-commit-horizontal", "git-branch", "git-fork", "star", "book-marked", "circle-dot", "message-square", "package", "server", "hard-drive", "lightbulb", "house", "plug", "door-open", "pin", "layers", "bell", "power", "calendar-days", "circle-alert", "wifi-off", "printer-3d", "copy", "wifi", "sun", "volume-2", "moon", "settings", "x", "chevron-left", "clock", "hourglass", "timer", "alarm-clock", "cpu", "memory-stick", "thermometer", "activity", "network", "file-text", "square-check", "timer-reset", "minus", "plus", "circle-play", "fan", "gpu", "arrow-down", "arrow-up", "map-pin", "chevron-right", "chevron-down", "refresh-cw", "wind", "droplet", "waves", "thermometer-sun", "cloud", "cloud-sun", "cloud-moon", "cloud-rain", "cloud-snow", "cloud-fog", "cloud-lightning", "cloud-rain-wind", "sunrise", "sunset", "gauge", "eye", "search", "check", "delete", "locate-fixed", "umbrella", "navigation-2", "pause", "list", "layout-grid", "maximize", "minimize", "volume-x", "gamepad-2", "library", "play", "heart", "info", "history", "trophy", "shuffle", "music", "skip-back", "skip-forward", "disc-3", "repeat", "repeat-1", "wx-coast"].contains(&n.icon.as_deref().unwrap_or("")) {
            return Err(format!("未知内置 SVG 图标：{}", n.icon.as_deref().unwrap_or("")));
        }
        if n.range_min.is_some() || n.range_max.is_some() {
            match (n.range_min, n.range_max) {
                (Some(lo), Some(hi)) if lo.is_finite() && hi.is_finite() && lo >= -8192. && hi <= 8192. && lo < hi => (),
                _ => return Err("图表范围无效".into()),
            }
        }
        if let Some(xs) = &n.x_values {
            if xs.len() != n.values.as_ref().map_or(0, Vec::len) || xs.iter().any(|x| !x.is_finite() || !(0.0..=1.0).contains(x)) || xs.windows(2).any(|x| x[0] > x[1]) {
                return Err("图表采样位置无效".into());
            }
        }
        if !n.x.is_finite() || !n.y.is_finite() || n.x.abs() > 8192. || n.y.abs() > 8192. {
            return Err("节点坐标无效".into());
        }
        // A line stores a signed vector from (x,y), e.g. a west wind points left.
        for (i,v) in [n.width, n.height, n.font_size, n.radius, n.stroke_width]
            .into_iter()
            .enumerate()
            .filter_map(|(i,v)| v.map(|n| (i,n)))
        {
            let min=if n.kind=="line" && i<2 {-8192.}else{0.};
            if !v.is_finite() || !(min..=8192.).contains(&v) {
                return Err("节点尺寸无效".into());
            }
        }
        for v in [n.value, n.opacity].into_iter().flatten() {
            if !v.is_finite() || !(0.0..=1.).contains(&v) {
                return Err("进度或透明度须为 0–1".into());
            }
        }
        if n.color.as_deref().is_some_and(|c| !color(c))
            || n.background.as_deref().is_some_and(|c| !color(c))
            || n.text.as_ref().is_some_and(|t| t.len() > 4096)
            || n.align
                .as_deref()
                .is_some_and(|a| !["left", "center", "right"].contains(&a))
        {
            return Err("节点文本或样式无效".into());
        }
        if n.values
            .as_ref()
            .is_some_and(|v| v.len() > 512 || v.iter().any(|v| !v.is_finite() || v.abs() > 1e15))
        {
            return Err("图表数据无效".into());
        }
        if n.kind == "avatar" {
            avatars += 1;
            if avatars > 4 || !n.palette.as_ref().is_some_and(|p| p.len()==4 && p.iter().all(|s| s.len()==4096 && s.bytes().all(|b| b.is_ascii_hexdigit()))) {
                return Err("头像数据无效".into());
            }
        }
        if n.kind=="heatmap" {
            let v=n.values.as_deref().unwrap_or(&[]);
            if v.is_empty()||v.len()>366||v.iter().any(|x|!((0.0..=1.0).contains(x)||*x == -1.0||*x == -2.0))||n.start_weekday.is_some_and(|x|x>6)||n.cell_gap.is_some_and(|x|!x.is_finite()||!(0.0..=32.0).contains(&x))||n.palette.as_ref().is_some_and(|p|p.len()!=5||p.iter().any(|c|!color(c))) {return Err("年历热图数据无效".into());}
        }
        if n.kind=="usage-chart" {
            let groups=n.series.as_deref().ok_or("图表缺少序列")?;
            let count=groups.first().map_or(0,|g|g.values.len());
            if groups.len()>6||groups.iter().any(|g|g.label.len()>80||!color(&g.color)||g.values.is_empty()||g.values.len()>366||g.values.len()!=count||g.values.iter().any(|x|!x.is_finite()||!((0.0..=1.0).contains(x)||*x == -1.0)))||n.variant.as_deref().is_some_and(|v|! ["stacked","candles"].contains(&v))||n.bucket_size.is_some_and(|v|v<1||v>366) {return Err("用量趋势数据无效".into());}
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_motion_requires_bounded_rectangles() {
        let node=serde_json::json!({"id":"selector","type":"rect","motion":"selection","x":10,"y":20,"width":90,"height":44,"opacity":0.13});
        let mut value=serde_json::json!({"width":1024,"height":768,"background":"#181818","nodes":[node.clone()]});
        let valid=|v:&serde_json::Value|validate_scene(&serde_json::from_value::<CardScene>(v.clone()).unwrap()).is_ok();
        assert!(valid(&value));
        value["nodes"][0]["motion"]=serde_json::json!("action-focus");value["nodes"][0]["focusInset"]=serde_json::json!(6);assert!(valid(&value));
        value["nodes"][0]["focusInset"]=serde_json::json!(65);assert!(!valid(&value));value["nodes"][0]=node.clone();
        value["nodes"][0]["motion"]=serde_json::json!("anything");assert!(!valid(&value));
        value["nodes"][0]=node.clone();value["nodes"][0]["type"]=serde_json::json!("text");assert!(!valid(&value));
        value["nodes"]=serde_json::json!((0..13).map(|i|{let mut n=node.clone();n["id"]=serde_json::json!(format!("selector-{i}"));n}).collect::<Vec<_>>());assert!(!valid(&value));
    }
    #[test]
    fn dense_charts_validate_calendar_sentinels_and_aligned_series() {
        let mut value=serde_json::json!({"width":1024,"height":768,"background":"#202020","nodes":[{"id":"year","type":"heatmap","x":0,"y":0,"width":900,"height":140,"startWeekday":6,"values":vec![0.0;366]}]});
        let parse=|v:serde_json::Value|serde_json::from_value::<CardScene>(v).unwrap();
        assert!(validate_scene(&parse(value.clone())).is_ok());
        value["nodes"][0]["values"][0]=serde_json::json!(-1);value["nodes"][0]["values"][1]=serde_json::json!(-2);
        assert!(validate_scene(&parse(value.clone())).is_ok());
        value["nodes"][0]["startWeekday"]=serde_json::json!(7);assert!(validate_scene(&parse(value)).is_err());
        let v=serde_json::json!({"width":1024,"height":768,"background":"#202020","nodes":[{"id":"trend","type":"usage-chart","x":0,"y":0,"width":900,"height":200,"variant":"candles","bucketSize":3,"series":[{"label":"a","color":"#82B7FF","values":[0,-1,0.4]},{"label":"b","color":"#67D5B4","values":[0,0.5]}]}]});
        assert!(validate_scene(&parse(v)).is_err());
    }
    fn ctx() -> serde_json::Value {
        serde_json::json!({"width":800,"height":480,"state":{"n":0}})
    }
    #[test]
    fn deeply_nested_output_is_rejected() {
        assert!(render("return {render=function(c) local t={};local r=t;for i=1,100 do t.child={};t=t.child end;return r end}",ctx(),None).unwrap_err().contains("深度"));
    }
    #[test]
    fn builtins_render_empty_and_demo_at_device_resolution() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../");
        let temp = tempfile::tempdir().unwrap();
        let store = crate::store::Store::open(temp.path(), &root.join("cards")).unwrap();
        assert_eq!(store.persisted.state.cards.len(), crate::store::BUILTINS.len());
        for fixture in ["empty-snapshot.json", "demo-snapshot.json"] {
            let mut app = store.persisted.state.clone();
            app.data = serde_json::from_slice(
                &std::fs::read(root.join("protocol").join(fixture)).unwrap(),
            )
            .unwrap();
            app.demo_mode = fixture.starts_with("demo");
            for card in &app.cards {
                let context = crate::model::card_context(&app, card, Object::new(), 2048, 1536);
                let scene = render_fixture(card.source.as_ref().unwrap(), context)
                    .unwrap_or_else(|e| panic!("{} {}: {e}", fixture, card.manifest.id));
                assert!(scene.0.nodes.len() <= 256);
            }
        }
    }
    #[test]
    fn music_playback_preserves_meter_alignment_seek_knob_and_cover_revision() {
        let source = include_str!("../../../cards/music/card.lua");
        let context = serde_json::json!({
            "width":1024, "height":768, "surface":"detail", "theme":"dark",
            "state":{}, "settings":{}, "data":{}, "focused":true,
            "music":{"connected":true, "title":"Test", "playing":true, "seek":true,
                     "positionMs":2500, "durationMs":10000, "artRevision":42,
                     "levels":[[255],[128]]}
        });
        let mut scene = render(source, context, None).unwrap().0;
        let nodes = serde_json::to_value(&scene.nodes).unwrap();
        let node = |id: &str| nodes.as_array().unwrap().iter().find(|n| n["id"] == id).unwrap();
        assert_eq!(node("level-L")["centered"], true);
        assert_eq!(node("level-L")["values"][23], 1.0);
        assert_eq!(node("level-R")["centered"], true);
        assert_eq!(node("track")["knobRadius"], 7.0);
        assert_eq!(node("track")["value"], 0.25);
        assert_eq!(node("music-cover")["revision"], 42);
        assert!(scene.actions.iter().any(|a| a.id == "seek"));
        scene.nodes.iter_mut().find(|n| n.id == "track").unwrap().knob_radius = Some(-1.0);
        assert!(validate_scene(&scene).is_err());
    }
    #[test]
    fn usage_history_projection_requires_opt_in_and_preserves_legacy_days() {
        let original=serde_json::json!({"data":{"usage":{
            "history":{"daily":[{"totalTokens":17}]},"daily":[8],
            "windows":[{"daily":[9],"totalTokens":11}],"quotas":[{"daily":[5]}]
        }}});
        let script="-- dsc-feed: usage-history-v1\nreturn {}";
        let mut projected=original.clone();
        project_usage_history("return {}",&mut projected);
        assert_eq!(projected,original);
        project_usage_history(script,&mut projected);
        assert!(projected.pointer("/data/usage/daily").is_none());
        assert!(projected.pointer("/data/usage/windows/0/daily").is_none());
        for key in ["/data/usage/history","/data/usage/quotas","/data/usage/windows/0/totalTokens"]{
            assert_eq!(projected.pointer(key),original.pointer(key));
        }
        for missing in [serde_json::json!(null),serde_json::json!({"daily":[]})] {
            let mut legacy=original.clone();legacy["data"]["usage"]["history"]=missing;
            let expected=legacy.clone();project_usage_history(script,&mut legacy);assert_eq!(legacy,expected);
        }
    }
    #[test]
    fn card_kit_covers_slot_shapes_and_data_states() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../");
        let temp = tempfile::tempdir().unwrap();
        let store = crate::store::Store::open(temp.path(), &root.join("cards")).unwrap();
        let mut app = store.persisted.state.clone();
        let states = ["loading", "ready", "cached", "stale", "offline", "error", "unconfigured"];
        let slots = [(471,245), (548,322), (956,245), (471,525), (471,819), (956,508), (1536,2048), (1024,768), (768,1024)];
        for &id in crate::store::BUILTINS {
            let card = app.cards.iter().find(|c| c.manifest.id == id).unwrap();
            let density = card.manifest.settings.iter().find(|v| v.key == "dscDensity")
                .unwrap_or_else(|| panic!("{id}: no information density setting"));
            assert_eq!(density.default.as_ref().and_then(|v| v.as_str()), Some("detailed"), "{id}");
            assert_eq!(card.settings["dscDensity"], "detailed", "{id}");
            for surface in ["preview", "detail"] {
                assert!(card.manifest.surfaces.iter().any(|s| s == surface), "{id}: {surface}");
            }
            for (i, (w, h)) in slots.into_iter().enumerate() {
                let state = states[i % states.len()];
                for density in ["compact", "standard", "detailed"] {
                    app.data.card_status.insert(id.to_owned(), state.to_owned());
                    let mut context = crate::model::card_context(&app, card, Object::new(), w, h);
                    context["settings"]["dscDensity"] = serde_json::json!(density);
                    let detail = i >= 7;
                    context["surface"] = serde_json::json!(if detail { "detail" } else { "preview" });
                    context["focused"] = serde_json::json!(detail);
                    assert_eq!(context["data"]["cardStatus"], serde_json::json!({(id): state}));
                    let scene = render_fixture(card.source.as_ref().unwrap(), context)
                        .unwrap_or_else(|e| panic!("{id} {w}x{h} {density}: {e}" )).0;
                    assert_eq!(scene.data_status.as_deref(), Some(state), "{id} {density}");
                    assert!(!scene.nodes.is_empty() && scene.nodes.len() <= (if detail { 256 } else { 48 }), "{id} {w}x{h} {density}: {} nodes", scene.nodes.len());
                }
            }
        }
    }
    #[test]
    fn computer_layout_handles_legacy_missing_and_irregular_gpu_samples() {
        let source = include_str!("../../../cards/pc-monitor/card.lua");
        for (w, h, surface) in [(942,490,"preview"), (1912,490,"preview"), (2048,1536,"detail"), (1536,2048,"detail")] {
            let mut ctx=serde_json::json!({"width":w,"height":h,"surface":surface,"theme":"light","state":{"section":"gpu"},"actionFocus":5,"focused":true});
            let offline=render(source,ctx.clone(),None).unwrap().0;
            assert!(offline.nodes.iter().any(|n|n.id=="offline"));
            ctx["computer"]=serde_json::json!({"cpuPercent":0,"cpuHistory":[15,0],"memoryUsedMiB":0,"memoryTotalMiB":32000,"rxBps":0,"txBps":null,"txHistory":[],"memoryHistory":[1,0],"rxHistory":[29,0]});
            let basic=render(source,ctx.clone(),None).unwrap().0;
            assert!(!basic.nodes.iter().any(|n|n.id=="value-gpu"));
            let value=|id:&str|basic.nodes.iter().find(|n|n.id==id).and_then(|n|n.text.as_deref()).unwrap_or("");
            assert_eq!(format!("{}{}",value("value-cpu"),value("value-cpu-unit")),"0%");
            assert!(basic.nodes.iter().any(|n|n.id=="value-tx" && n.text.as_deref()==Some("—")));
            ctx["theme"]=serde_json::json!("dark");
            ctx["computer"]["gpuPercent"]=serde_json::json!(100);
            ctx["computer"]["gpuHistory"]=serde_json::json!([0,50,100]);
            ctx["computer"]["sampleAgeMs"]=serde_json::json!([4100,4000,3000,0]);
            ctx["computer"]["sensors"]=serde_json::json!({
                "cpuTempC":51,"cpuMHz":2400,"cpuFanRPM":0,"gpuFanRPM":2100,
                "gpuName":"RTX 4060 Laptop","gpuPowerMW":17100,"gpuMHz":885,"gpuMaxMHz":3105,
                "gpuMemoryMHz":8001,"diskUsedMiB":600,"diskTotalMiB":1000
            });
            let scene=render(source,ctx.clone(),None).unwrap().0;
            assert!(scene.nodes.iter().all(|n|n.x>=0. && n.y>=0. && n.x+n.width.unwrap_or(0.)<=w as f64 && n.y+n.height.unwrap_or(0.)<=h as f64));
            let plot=scene.nodes.iter().find(|n|n.id=="plot-gpu").unwrap();
            assert_eq!(plot.x_values.as_deref(),Some([0.,0.25,1.].as_slice()));
            if surface=="preview" {assert!(scene.nodes.len()<=48);}
            else {
                assert_eq!(scene.actions.len(),1);
                assert_eq!(scene.actions[0].id,"back");
                for (id, val) in [("cpu-temp","51°C"),("cpu-fan","0 RPM"),("gpu-fan","2100 RPM"),("gpu-row-2","17.1 W")] {
                    assert!(scene.nodes.iter().any(|n|n.id==id && n.text.as_deref()==Some(val)),"{id}");
                }
                assert!(scene.nodes.iter().any(|n|n.id=="disk-bar" && n.value==Some(0.6)));
                ctx["settings"]=serde_json::json!({"lowerPanel":"系统概况","showDisk":false,"showModels":false});
                let alt=render(source,ctx,None).unwrap().0;
                assert!(!alt.nodes.iter().any(|n|n.id=="cpu-fan" || n.id=="disk-bar" || n.text.as_deref()==Some("RTX 4060 Laptop")));
            }
        }
    }
    #[test]
    fn calendar_stays_on_local_date_and_preserves_end_of_month() {
        let source = include_str!("../../../cards/calendar/card.lua");
        let mut ctx = serde_json::json!({"now":"2024-01-31T23:50:00-08:00", "width":1024,
            "height":768,"theme":"dark","surface":"detail","focused":true,"settings":{},"state":{}});
        for (id, expected) in [("next", "2024-02-29"), ("next", "2024-03-31"),
                               ("previous", "2024-02-29"), ("day-2024-02-10", "2024-02-10"),
                               ("pin", "2024-02-10")] {
            let event: crate::model::CardEvent = serde_json::from_value(serde_json::json!({"type":"action","id":id})).unwrap();
            let (scene,state) = render(source,ctx.clone(),Some(&event)).unwrap();
            assert!(scene.actions.iter().any(|a|a.id==format!("day-{expected}")));
            ctx["state"]=serde_json::Value::Object(state.unwrap());
            assert_eq!(ctx["state"]["selected"],expected);
        }
        assert_eq!(ctx["state"]["pinned"],"2024-02-10");
        ctx["now"]=serde_json::json!("2024-02-01T00:05:00-08:00");
        ctx["surface"]=serde_json::json!("preview");
        let (scene,_) = render(source,ctx,None).unwrap();
        assert!(scene.nodes.iter().any(|n|n.id=="remaining" && n.text.as_deref()==Some("还有 9 天")));
    }

    #[test]
    fn optional_event_delta_is_lua_nil() {
        let source="return {on_event=function(c,e) return {delta=e.delta or 0} end,render=function(c) return {width=c.width,height=c.height,background='#000000',nodes={}} end}";
        let (_, state) = render(
            source,
            ctx(),
            Some(&CardEvent {
                kind: "rotate".into(),
                delta: None,
                id: None,
            }),
        )
        .unwrap();
        assert_eq!(state.unwrap()["delta"], 0);
    }
    #[test]
    fn literal_string_operations_and_plain_find_remain_available() {
        let source = "assert(string.gsub('2026T12','T',' ')== '2026 12');assert(string.match('hello','ell')=='ell');assert(string.find('a.b','.',1,true)==2);assert(string.find('a.b','.',1,0)==2);local count=0;for _ in string.gmatch('abab','ab') do count=count+1 end;assert(count==2);return {render=function(c)return {width=c.width,height=c.height,background='#000000',nodes={}}end}";
        assert!(render(source, ctx(), None).is_ok());
    }
    #[test]
    fn pathological_and_nul_hidden_lua_patterns_are_rejected() {
        for operation in ["find", "match", "gmatch", "gsub"] {
            let source = format!("string.{operation}(string.rep('a',100), 'a*a*a*a*a*a*b', 'x')");
            assert!(render(&source, ctx(), None)
                .unwrap_err()
                .contains("Lua patterns are disabled"));
        }
        assert!(render(
            "string.match(string.char(0)..'aaa', string.char(0)..'a*a*b')",
            ctx(),
            None
        )
        .unwrap_err()
        .contains("Lua patterns are disabled"));
        assert!(
            render("string.find(string.rep('a',65537),'a',1,true)", ctx(), None)
                .unwrap_err()
                .contains("size budget")
        );
        assert!(
            render("string.find('a',string.rep('a',257),1,true)", ctx(), None)
                .unwrap_err()
                .contains("size budget")
        );
    }
    #[test]
    fn hello_desk_rotate_three_matches_device_integer_text() {
        let source = std::fs::read_to_string(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../examples/hello-desk/card.lua"),
        )
        .unwrap();
        let context = serde_json::json!({"width":2048,"height":1536,"theme":"dark","settings":{},"state":{"count":0.0}});
        let (scene, state) = render(
            &source,
            context,
            Some(&CardEvent {
                kind: "rotate".into(),
                delta: Some(3.0),
                id: None,
            }),
        )
        .unwrap();
        assert_eq!(
            scene
                .nodes
                .iter()
                .find(|n| n.id == "counter")
                .unwrap()
                .text
                .as_deref(),
            Some("3")
        );
        assert_eq!(state.unwrap()["count"].as_i64(), Some(3));
        let mut value = serde_json::json!({"fraction":3.5,"safe":3.0,"unsafe":9007199254740992u64});
        normalize_json_numbers(&mut value);
        assert!(value["safe"].is_i64());
        assert!(value["fraction"].is_f64());
        assert!(value["unsafe"].is_f64());
    }
    #[test]
    fn instruction_limit_stops_untrusted_loop() {
        assert!(render("while true do end", ctx(), None)
            .unwrap_err()
            .contains("预算"));
    }
    #[test]
    fn snapshot_fixtures_still_enforce_instruction_limit() {
        assert!(render_fixture("while true do end", ctx()).unwrap_err().contains("指令预算"));
    }
    #[test]
    fn wall_time_limit_stops_a_short_script() {
        assert!(render_chunk("for i=1,5000 do end", ctx(), None, Duration::ZERO)
            .unwrap_err().contains("时间预算"));
    }
    #[test]
    fn memory_limit_stops_allocation() {
        assert!(render(
            "local s=string.rep('x', 20*1024*1024); return {}",
            ctx(),
            None
        )
        .is_err());
    }
    #[test]
    fn privileged_libraries_absent() {
        let src="assert(io==nil and os==nil and package==nil and debug==nil and load==nil and dofile==nil and pcall==nil); return {render=function(c) return {width=c.width,height=c.height,background='#000000',nodes={}} end}";
        assert!(render(src, ctx(), None).is_ok());
    }
    #[test]
    fn returned_state_changes_but_nil_does_not() {
        let src="return {on_event=function(c,e) return {n=c.state.n+1} end,render=function(c) return {width=c.width,height=c.height,background='#000000',nodes={}} end}";
        let (_, s) = render(
            src,
            ctx(),
            Some(&CardEvent {
                kind: "click".into(),
                delta: None,
                id: None,
            }),
        )
        .unwrap();
        assert_eq!(s.unwrap()["n"], 1);
    }
}
