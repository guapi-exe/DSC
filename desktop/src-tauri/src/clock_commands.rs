//! Authenticated, bounded access to the device-owned clock and telemetry.
use crate::{model::Result, network, token, Backend};
use serde_json::Value;
use tauri::State;

fn valid_action(action: &Value) -> Result<()> {
    if !action.is_object() || serde_json::to_vec(action).map_err(|_| "无效时钟操作")?.len() > 16_384 {
        return Err("时钟操作格式无效或过大".into());
    }
    let kind = action.get("type").and_then(Value::as_str).unwrap_or("");
    if !["timer.start", "timer.pause", "timer.resume", "timer.cancel", "timer.reset",
        "stopwatch.start", "stopwatch.pause", "stopwatch.resume", "stopwatch.reset", "stopwatch.lap",
        "alarm.upsert", "alarm.remove", "alarm.set-enabled", "alarms.replace", "ring.dismiss", "ring.snooze", "ring.dismiss-all"].contains(&kind) {
        return Err("未知时钟操作".into());
    }
    Ok(())
}

fn clock_snapshot(reply: Value) -> Result<Value> {
    if reply.get("schemaVersion").and_then(Value::as_u64) != Some(1)
        || !reply.get("revision").is_some_and(Value::is_number)
        || !reply.get("timer").is_some_and(Value::is_object)
        || !reply.get("stopwatch").is_some_and(Value::is_object)
        || !reply.get("alarms").is_some_and(Value::is_array)
        || !reply.get("ringing").is_some_and(Value::is_array) {
        return Err("设备时钟协议不兼容，请更新设备软件".into());
    }
    Ok(reply)
}

async fn request(backend: &Backend, path: &str, action: Option<Value>) -> Result<Value> {
    let _gate = backend.device_gate.lock().await;
    let state = backend.snapshot()?;
    if state.demo_mode { return Err("请连接真实设备后操作".into()); }
    if !state.device.connected { return Err("设备未连接，无法读取或操作".into()); }
    network::request(&network::device_url(&state.device.address)?, &token(&state)?,
        if action.is_some() { reqwest::Method::POST } else { reqwest::Method::GET }, path, action).await
}

#[tauri::command]
pub async fn device_clock_state(backend: State<'_, Backend>) -> Result<Value> {
    clock_snapshot(request(&backend, "/v1/clock", None).await?)
}

#[tauri::command]
pub async fn device_clock_action(backend: State<'_, Backend>, action: Value) -> Result<Value> {
    valid_action(&action)?;
    let reply = request(&backend, "/v1/clock/actions", Some(action)).await?;
    clock_snapshot(reply.get("snapshot").cloned().ok_or("设备未返回时钟操作回执")?)
}

#[tauri::command]
pub async fn device_clock_sync_time(backend: State<'_, Backend>) -> Result<Value> {
    clock_snapshot(request(&backend, "/v1/clock/time",
        Some(serde_json::json!({"epochSeconds":chrono::Utc::now().timestamp()}))).await?)
}

#[tauri::command]
pub async fn device_system_state(backend: State<'_, Backend>) -> Result<Value> {
    let reply = request(&backend, "/v1/system", None).await?;
    if !reply.get("system").is_some_and(Value::is_object)
        || !reply.get("deviceId").is_some_and(Value::is_string) {
        return Err("设备状态协议不兼容，请更新设备软件".into());
    }
    Ok(reply)
}

#[tauri::command]
pub async fn device_diagnostics(backend: State<'_, Backend>) -> Result<Value> {
    let report = request(&backend, "/v1/diagnostics", None).await.map_err(|e| {
        if e == "服务返回 HTTP 404" { "当前固件未提供硬件自检，请先升级设备固件。".to_string() } else { e }
    })?;
    diagnostic_fields(&report)
}

// Project only status fields. Never copy the full device state, logs or credentials.
fn diagnostic_fields(report: &Value) -> Result<Value> {
    use serde_json::json;
    let invalid = "设备自检报告格式不兼容";
    let text = |obj: &Value, key: &str, limit: usize| -> Result<String> {
        obj[key].as_str().filter(|s| !s.is_empty() && s.len() <= limit && !s.chars().any(char::is_control))
            .map(str::to_owned).ok_or_else(|| invalid.to_string())
    };
    if report["schema"].as_u64() != Some(1) { return Err(invalid.into()); }
    let items = report["checks"].as_array().filter(|v| !v.is_empty() && v.len() <= 48).ok_or(invalid)?;
    let mut checks = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for item in items {
        let id = text(item, "id", 48)?;
        let status = text(item, "status", 12)?;
        if !ids.insert(id.clone()) || !matches!(status.as_str(), "ok" | "warning" | "failed" | "manual") {
            return Err(invalid.into());
        }
        checks.push(json!({"id": id, "status": status, "name": text(item,"name",80)?, "detail": text(item,"detail",256)?}));
    }
    let boot = &report["boot"];
    Ok(json!({"schema":1,"version":text(report,"version",64)?,"checks":checks,
        "uptimeSeconds":report["uptimeSeconds"].as_u64().ok_or(invalid)?,
        "boot":{"failures":boot["failures"].as_u64().ok_or(invalid)?,"safeMode":boot["safeMode"].as_bool().ok_or(invalid)?,
                "supervised":boot["supervised"].as_bool().ok_or(invalid)?}}))
}

#[cfg(test)]
#[test]
#[ignore = "Needs a DSC device forwarded to localhost:17832 and its token on stdin"]
fn real_device_diagnostics_roundtrip() {
    let mut input = String::new();
    std::io::stdin().read_line(&mut input).unwrap();
    let secret = input.trim();
    assert!(!secret.is_empty());
    tauri::async_runtime::block_on(async {
        let address = "127.0.0.1:17832";
        let device = network::connect(address, secret).await.unwrap();
        assert!(device.connected);
        let base = network::device_url(address).unwrap();
        let raw = network::request(&base, secret, reqwest::Method::GET, "/v1/diagnostics", None)
            .await.unwrap();
        let report = diagnostic_fields(&raw).unwrap();
        assert!(!report.to_string().contains(secret));
        let checks = report["checks"].as_array().unwrap();
        for id in ["boot", "panel", "touch", "storage", "wifi", "usb"] {
            assert!(checks.iter().any(|c| c["id"] == id), "missing check: {id}");
        }
        println!("DSC diagnostics: {} checks, firmware {}", checks.len(), report["version"]);
    });
}

#[cfg(test)]
#[test]
fn diagnostic_report_is_bounded_and_drops_private_fields() {
    let mut raw = serde_json::json!({"schema":1,"version":"1.0","uptimeSeconds":10,"token":"private",
        "boot":{"safeMode":false,"failures":0,"supervised":true},
        "checks":[{"id":"wifi","name":"无线网络","status":"manual","detail":"未检测","ssid":"private"}]});
    assert!(!diagnostic_fields(&raw).unwrap().to_string().contains("private"));
    raw["checks"][0]["status"] = serde_json::json!("unknown");
    assert!(diagnostic_fields(&raw).is_err());
    raw["checks"] = serde_json::json!([]);
    assert!(diagnostic_fields(&raw).is_err());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn actions_are_bounded_and_not_shell_commands() {
        assert!(valid_action(&json!({"type":"timer.start","durationSeconds":60})).is_ok());
        assert!(valid_action(&json!({"type":"terminal.run","command":"echo no"})).is_err());
        assert!(valid_action(&json!({"type":"alarm.upsert","label":"x".repeat(17000)})).is_err());
        assert!(valid_action(&Value::Null).is_err());
    }
    #[test]
    fn protocol_errors_cannot_be_treated_as_success() {
        assert!(clock_snapshot(json!({"ok":true})).is_err());
        assert!(clock_snapshot(json!({"schemaVersion":1,"revision":1,"timer":{},"stopwatch":{},"alarms":[],"ringing":[]})).is_ok());
    }
}
