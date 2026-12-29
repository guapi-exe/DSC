//! An explicit request to show the receiver. Approval stays on the display.
use crate::{model::Result, network, token, Backend};
use serde_json::{json, Value};
use tauri::State;

#[tauri::command]
pub async fn phone_cast(
    backend: State<'_, Backend>,
    device_id: String,
    open: bool,
) -> Result<Value> {
    let _gate = backend.device_gate.lock().await;
    let state = backend.snapshot()?;
    if state.demo_mode
        || !state.device.connected
        || device_id.is_empty()
        || device_id != state.device.id
    {
        return Err("设备已切换或离线，请重新连接".into());
    }
    let method = if open {
        reqwest::Method::POST
    } else {
        reqwest::Method::GET
    };
    let base = network::device_url(&state.device.address)?;
    let key = token(&state)?;
    let raw = network::request(
        &base,
        &key,
        method,
        "/v1/tv",
        open.then(|| json!({"action":"open"})),
    )
    .await
    .map_err(|e| {
        if e == "服务返回 HTTP 404" {
            "当前固件未提供无线投屏，请升级屏幕固件".to_string()
        } else {
            e
        }
    })?;
    let tv = project(&raw)?;
    // A paired mobile stream takes over the idle TV page. Check it only when
    // the TV is closed, and bound this optional request on older firmware.
    if !open && tv["phase"] == "closed" {
        let query = network::request(&base, &key, reqwest::Method::GET, "/v1/cast", None);
        if let Ok(Ok(app)) =
            tokio::time::timeout(std::time::Duration::from_millis(950), query).await
        {
            if let Some(view) = project_mobile(&app) {
                return Ok(view);
            }
        }
    }
    Ok(tv)
}

fn project_mobile(app: &Value) -> Option<Value> {
    if app["usbOnly"] == true {
        return Some(json!({"phase":"occupied"}));
    }
    if app["active"] != true {
        return (app["pending"] == true).then(|| json!({"phase":"buffering", "mobile":true}));
    }
    let mut view = json!({"phase":"playing", "mobile":true});
    if let Some(codec @ ("h264" | "h265" | "jpeg")) = app["codec"].as_str() {
        view["codec"] = json!(codec);
        let dims = app["videoWidth"].as_u64().zip(app["videoHeight"].as_u64());
        if let Some((w, h)) = dims.filter(|&(w, h)| {
            codec != "jpeg" && w.min(h) >= 256 && w.max(h) <= 2048 && w * h <= 2048 * 1536
        }) {
            view["width"] = json!(w);
            view["height"] = json!(h);
            view["portrait"] = json!(h > w);
        }
    }
    for (source, key) in [("presented", "presented"), ("recoveries", "repairs")] {
        if let Some(n) = app[source].as_u64().filter(|v| *v <= u32::MAX as u64) {
            view[key] = json!(n);
        }
    }
    if let Some(on) = app["touchActive"].as_bool() {
        view["input"] = json!(if on { "ready" } else { "disabled" });
    }
    Some(view)
}

// Never forward the peer identifier, URL, SSID, addresses or the control object.
fn project(raw: &Value) -> Result<Value> {
    if raw["supported"] == false {
        return Err("当前屏幕不支持无线投屏".into());
    }
    if raw["supported"] != true {
        return Err("投屏状态格式不兼容".into());
    }
    if !raw["enabled"].as_bool().ok_or("投屏状态不完整")? {
        return Ok(json!({"phase":"closed"}));
    }
    let phase = match raw["miracastState"].as_str() {
        _ if raw["closing"] == true => "closing",
        _ if raw["direct"] == true => "hotspot",
        Some("stream") if raw["playing"] == true && raw["visible"] == true => "playing",
        Some("stream") => "buffering",
        _ if raw["playing"] == true || raw["pending"] == true => "occupied",
        Some("listening") if raw["miracast"] == true => "listening",
        Some(p @ ("confirm" | "connecting" | "address")) => p,
        Some("off" | "retry" | "listening") => "retry",
        _ => "legacy",
    };
    let name = raw["name"].as_str().filter(|s| {
        s.len() == 8
            && s.strip_prefix("DSC-")
                .is_some_and(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))
    });
    let hint = raw["miracastHint"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 192 && !s.chars().any(char::is_control));
    let dimension = |key: &str| raw[key].as_u64().filter(|v| (1..=8192).contains(v));
    let mode = |key: &str| dimension(key).filter(|&v| matches!(v, 480 | 720 | 1080 | 1200));
    let mut view = json!({"phase": phase, "name": name, "hint": hint});
    // Keep the decoder's pixel order even when portrait content is pillarboxed.
    let frame = dimension("videoWidth").zip(dimension("videoHeight"));
    if let Some((w, h)) = frame.filter(|_| phase == "playing") {
        view["width"] = json!(w);
        view["height"] = json!(h);
        let active = dimension("miracastActiveWidth").zip(dimension("miracastActiveHeight"));
        if let Some((aw, ah)) = active.filter(|&(aw, ah)| aw <= w && ah <= h) {
            view["activeWidth"] = json!(aw);
            view["activeHeight"] = json!(ah);
        }
    }
    // A receiver limit is not the negotiated mode, and neither is the decoded frame size.
    let stream = matches!(phase, "buffering" | "playing");
    if stream || matches!(phase, "listening" | "confirm" | "connecting" | "address") {
        view["maxHeight"] = json!(mode("miracastMaxHeight"));
    }
    if stream {
        view["selectedHeight"] = json!(mode("miracastSelectedHeight"));
        view["portrait"] = json!(raw["miracastPortrait"].as_bool());
        if let Some(fps @ (24 | 25 | 30 | 50 | 60)) = raw["miracastSelectedFps"].as_u64() {
            view["selectedFps"] = json!(fps);
        }
        if phase == "playing" {
            for (source, key, limit) in [
                ("miracastDisplayFps", "displayFps", 120),
                ("miracastRepairs", "repairs", u32::MAX as u64),
                ("miracastReordered", "reordered", u32::MAX as u64),
            ] {
                if let Some(n) = raw[source].as_u64().filter(|v| *v <= limit) {
                    view[key] = json!(n);
                }
            }
        }
        if let Some(
            input
            @ ("unsupported" | "negotiating" | "disabled" | "connecting" | "ready" | "failed"),
        ) = raw["miracastInput"].as_str()
        {
            view["input"] = json!(input);
            if input == "ready" {
                view["inputEvents"] = json!(raw["miracastInputEvents"]
                    .as_u64()
                    .filter(|v| *v <= (1 << 53) - 1));
            }
        }
    }
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presentation_stats_require_live_frames_and_bounded_numbers() {
        let mut raw = json!({"supported":true,"enabled":true,"playing":true,"miracastState":"stream",
            "visible":false,"miracastSelectedFps":60,"miracastDisplayFps":58,"miracastRepairs":3,
            "miracastReordered":7});
        let pending = project(&raw).unwrap();
        assert_eq!(pending["selectedFps"], 60);
        assert!(pending["displayFps"].is_null());
        raw["visible"] = json!(true);
        let live = project(&raw).unwrap();
        assert_eq!(live["displayFps"], 58);
        assert_eq!(live["repairs"], 3);
        assert_eq!(live["reordered"], 7);
        raw["miracastDisplayFps"] = json!(9999);
        raw["miracastSelectedFps"] = json!(88);
        let invalid = project(&raw).unwrap();
        assert!(invalid["displayFps"].is_null() && invalid["selectedFps"].is_null());
        let app = project_mobile(&json!({"active":true,"presented":123,"recoveries":1})).unwrap();
        assert_eq!(app["presented"], 123);
        assert_eq!(app["repairs"], 1);
    }
    #[test]
    fn paired_cast_only_reports_frames_that_reached_the_display() {
        let mut app = json!({"pending":false, "active":false, "videoMaxLongEdge":2048,
            "videoWidth":928, "videoHeight":2048, "codec":"h265", "session":"private"});
        assert!(project_mobile(&app).is_none());
        app["pending"] = json!(true);
        assert_eq!(
            project_mobile(&app).unwrap(),
            json!({"phase":"buffering","mobile":true})
        );
        app["active"] = json!(true);
        app["touchActive"] = json!(true);
        assert_eq!(
            project_mobile(&app).unwrap(),
            json!({"phase":"playing","mobile":true,
            "width":928,"height":2048,"portrait":true,"codec":"h265","input":"ready"})
        );
        app["videoWidth"] = json!(u64::MAX);
        assert!(project_mobile(&app).unwrap()["width"].is_null());
        app["usbOnly"] = json!(true);
        assert_eq!(project_mobile(&app).unwrap(), json!({"phase":"occupied"}));
    }
    #[test]
    fn never_confuse_dlna_or_hotspot_with_miracast() {
        assert!(project(&json!({"supported":true})).is_err());
        let mut tv = json!({"supported":true,"enabled":false});
        assert_eq!(project(&tv).unwrap()["phase"], "closed");
        tv["enabled"] = json!(true);
        assert_eq!(project(&tv).unwrap()["phase"], "legacy");
        tv["miracastState"] = json!("listening");
        assert_eq!(project(&tv).unwrap()["phase"], "retry");
        tv["miracast"] = json!(true);
        assert_eq!(project(&tv).unwrap()["phase"], "listening");
        tv["direct"] = json!(true);
        assert_eq!(project(&tv).unwrap()["phase"], "hotspot");
    }
    #[test]
    fn negotiated_mirror_state_belongs_only_to_the_current_stream() {
        let mut tv = json!({"supported":true,"enabled":true,"miracast":true,
            "miracastState":"stream", "playing":true, "visible":true,
            "videoWidth":1280,"videoHeight":720, "miracastPortrait":true,
            "miracastMaxHeight":1080,"miracastSelectedHeight":720,
            "miracastInput":"ready", "miracastInputEvents":17});
        let view = project(&tv).unwrap();
        assert_eq!(view["maxHeight"], 1080);
        assert_eq!(view["selectedHeight"], 720);
        assert_eq!(view["width"], 1280);
        assert_eq!(view["height"], 720);
        assert_eq!(view["portrait"], true);
        assert_eq!(view["input"], "ready");
        assert_eq!(view["inputEvents"], 17);
        tv["miracastState"] = json!("listening");
        let occupied = project(&tv).unwrap();
        assert_eq!(occupied["phase"], "occupied");
        assert!(occupied["maxHeight"].is_null());
        tv["playing"] = json!(false);
        tv["miracastMaxHeight"] = json!(480);
        let idle = project(&tv).unwrap();
        assert_eq!(idle["maxHeight"], 480);
        for key in ["selectedHeight", "portrait", "input", "inputEvents"] {
            assert!(occupied[key].is_null() && idle[key].is_null());
        }
    }

    #[test]
    fn active_content_preserves_the_decoded_frame_and_negotiated_tier() {
        let mut tv = json!({"supported":true,"enabled":true,"miracastState":"stream",
            "playing":true,"visible":true,"videoWidth":1920,"videoHeight":1080,
            "miracastActiveWidth":504,"miracastActiveHeight":1080,"miracastPortrait":true,
            "miracastMaxHeight":1200,"miracastSelectedHeight":1080});
        let view = project(&tv).unwrap();
        assert_eq!(view["maxHeight"], 1200);
        assert_eq!(view["selectedHeight"], 1080);
        assert_eq!(view["width"], 1920);
        assert_eq!(view["height"], 1080);
        assert_eq!(view["activeWidth"], 504);
        assert_eq!(view["activeHeight"], 1080);

        tv["miracastSelectedHeight"] = json!(1200);
        tv["videoWidth"] = json!(1200);
        tv["videoHeight"] = json!(1920);
        tv["miracastActiveWidth"] = json!(1200);
        tv["miracastActiveHeight"] = json!(1920);
        let portrait = project(&tv).unwrap();
        assert_eq!(portrait["selectedHeight"], 1200);
        assert_eq!(portrait["width"], 1200);
        assert_eq!(portrait["height"], 1920);
        assert_eq!(portrait["activeWidth"], 1200);
        assert_eq!(portrait["activeHeight"], 1920);

        tv["visible"] = json!(false);
        let waiting = project(&tv).unwrap();
        assert_eq!(waiting["phase"], "buffering");
        assert_eq!(waiting["selectedHeight"], 1200);
        for key in ["width", "height", "activeWidth", "activeHeight"] {
            assert!(waiting[key].is_null());
        }
    }

    #[test]
    fn partial_or_impossible_content_bounds_are_omitted_as_a_pair() {
        let mut tv = json!({"supported":true,"enabled":true,"miracastState":"stream",
            "playing":true,"visible":true,"videoWidth":1280,"videoHeight":720,
            "miracastMaxHeight":720,"miracastSelectedHeight":480});
        for (w, h) in [(1281, 720), (336, 721), (0, 720), (336, 0), (-1, 720)] {
            tv["miracastActiveWidth"] = json!(w);
            tv["miracastActiveHeight"] = json!(h);
            let view = project(&tv).unwrap();
            assert_eq!(view["width"], 1280);
            assert_eq!(view["height"], 720);
            assert_eq!(view["maxHeight"], 720);
            assert_eq!(view["selectedHeight"], 480);
            assert!(view["activeWidth"].is_null() && view["activeHeight"].is_null());
        }
        tv["miracastActiveWidth"] = json!(336);
        tv["miracastActiveHeight"] = Value::Null;
        let incomplete = project(&tv).unwrap();
        assert!(incomplete["activeWidth"].is_null() && incomplete["activeHeight"].is_null());
    }

    #[test]
    fn old_and_partial_reports_do_not_invent_a_mode_or_input_support() {
        let mut tv = json!({"supported":true,"enabled":true,"miracastState":"stream",
            "playing":true,"visible":true,"videoWidth":640,"videoHeight":480});
        let old = project(&tv).unwrap();
        assert_eq!(old["height"], 480);
        assert!(old["activeWidth"].is_null() && old["activeHeight"].is_null());
        assert!(old["maxHeight"].is_null() && old["selectedHeight"].is_null());
        assert!(old["input"].is_null() && old["portrait"].is_null());
        tv["miracastMaxHeight"] = json!(1920); // A pixel width is not a supported mode.
        tv["miracastSelectedHeight"] = json!(0);
        tv["miracastPortrait"] = json!("false");
        tv["miracastInput"] = json!("secret-peer");
        tv["miracastInputEvents"] = json!(u64::MAX);
        let partial = project(&tv).unwrap();
        assert!(!partial.to_string().contains("secret"));
        assert!(partial["maxHeight"].is_null() && partial["selectedHeight"].is_null());
        assert!(partial["input"].is_null() && partial["portrait"].is_null());
        for status in [
            "unsupported",
            "negotiating",
            "disabled",
            "connecting",
            "ready",
            "failed",
        ] {
            tv["miracastInput"] = json!(status);
            let view = project(&tv).unwrap();
            assert_eq!(view["input"], status);
            assert!(view["inputEvents"].is_null());
        }
    }

    #[test]
    fn visible_playback_and_local_confirmation_are_distinct() {
        let mut tv = json!({"supported":true,"enabled":true,"miracastState":"confirm","name":"DSC-2abc",
            "miracastPeer":"secret-peer", "address":"secret-ip", "miracastHint":"bad\nline"});
        let view = project(&tv).unwrap();
        assert_eq!(view["phase"], "confirm");
        assert_eq!(view["name"], "DSC-2abc");
        assert!(view["hint"].is_null());
        assert!(!view.to_string().contains("secret"));
        tv["miracastState"] = json!("stream");
        tv["playing"] = json!(true);
        assert_eq!(project(&tv).unwrap()["phase"], "buffering");
        tv["visible"] = json!(true);
        assert_eq!(project(&tv).unwrap()["phase"], "playing");
    }
}
