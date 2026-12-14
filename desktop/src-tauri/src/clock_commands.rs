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
