//! Real-device terminal attachments over the existing paired LAN HTTP transport.
use crate::{
    model::{AppState, Result},
    network, Backend,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::State;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceConsoleStatus {
    pub available: bool,
    pub reason: Option<String>,
    pub transport: String,
    pub host: Option<String>,
    pub tmux_available: bool,
    pub sessions: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceTerminalSession {
    pub session_id: String,
    pub mode: String,
    pub name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceTerminalOutput {
    pub data: String,
    pub encoding: String,
    pub cursor: u64,
    pub closed: bool,
    #[serde(default)]
    pub truncated: bool,
}
#[derive(Clone)]
struct Attachment {
    device_id: String,
    address: String,
    last_used: Instant,
}
static ATTACHMENTS: OnceLock<Mutex<BTreeMap<String, Attachment>>> = OnceLock::new();
fn attachments() -> &'static Mutex<BTreeMap<String, Attachment>> {
    ATTACHMENTS.get_or_init(|| Mutex::new(BTreeMap::new()))
}
fn session_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
fn selected_session(name: Option<&str>) -> Result<String> {
    let name = name.filter(|s| !s.is_empty()).unwrap_or("main");
    let bare = name.strip_prefix("dsc-").unwrap_or(name);
    if !["main", "session2"].contains(&bare) {
        return Err("只支持 main 和 session2 两个 DSC 会话".into());
    }
    Ok(bare.into())
}
fn connected(state: &AppState) -> Result<url::Url> {
    if state.demo_mode || state.data.demo == Some(true) {
        return Err("演示模式不能打开真实设备终端".into());
    }
    if !state.device.connected || state.device.id.is_empty() {
        return Err("请先连接已配对的真实设备".into());
    }
    network::device_url(&state.device.address)
}
fn endpoint(backend: &Backend, id: Option<&str>) -> Result<(url::Url, String)> {
    let state = backend.snapshot()?;
    let base = connected(&state)?;
    if let Some(id) = id {
        if !session_id(id) {
            return Err("终端会话 ID 无效".into());
        }
        let mut sessions = attachments().lock().unwrap_or_else(|p| p.into_inner());
        let session = sessions.get_mut(id).ok_or("终端会话已结束，请重新打开")?;
        if session.device_id != state.device.id || session.address != state.device.address {
            return Err("此终端属于另一台设备，请重新打开当前设备终端".into());
        }
        session.last_used = Instant::now();
    }
    Ok((base, crate::token(&state)?))
}
fn parse_status(value: Value, host: String) -> Result<DeviceConsoleStatus> {
    let available = value["available"].as_bool().ok_or("设备终端状态无效")?;
    let tmux_available = value["tmuxAvailable"].as_bool().ok_or("设备终端状态无效")?;
    let mut sessions = Vec::new();
    if let Some(rows) = value["sessions"].as_array() {
        for row in rows.iter().take(16) {
            let name = row.as_str().or_else(|| row["name"].as_str());
            if let Some(name) = name.filter(|n| selected_session(Some(n)).is_ok()) {
                if !sessions.iter().any(|s| s == name) {
                    sessions.push(name.to_owned());
                }
            }
        }
    }
    let reason = value["reason"]
        .as_str()
        .map(|s| s.chars().filter(|c| !c.is_control()).take(240).collect());
    Ok(DeviceConsoleStatus {
        available,
        tmux_available,
        reason,
        host: Some(host),
        transport: "lan".into(),
        sessions,
    })
}
#[tauri::command]
pub async fn get_device_console_status(backend: State<'_, Backend>) -> Result<DeviceConsoleStatus> {
    let _guard = backend.device_gate.lock().await;
    let (base, token) = endpoint(&backend, None)?;
    let value = network::request(&base, &token, reqwest::Method::GET, "/v1/terminal", None).await?;
    parse_status(value, base.as_str().trim_end_matches('/').into())
}
fn dimensions(cols: u32, rows: u32) -> Result<()> {
    if !(20..=300).contains(&cols) || !(5..=120).contains(&rows) {
        return Err("终端尺寸需为 20–300 列、5–120 行".into());
    }
    Ok(())
}
#[tauri::command]
pub async fn open_device_terminal(
    backend: State<'_, Backend>,
    cols: u32,
    rows: u32,
    session: Option<String>,
) -> Result<DeviceTerminalSession> {
    dimensions(cols, rows)?;
    let name = selected_session(session.as_deref())?;
    let _guard = backend.device_gate.lock().await;
    let state = backend.snapshot()?;
    let (base, token) = endpoint(&backend, None)?;
    let value = network::request(
        &base,
        &token,
        reqwest::Method::POST,
        "/v1/terminal/open",
        Some(json!({"cols":cols,"rows":rows,"session":name})),
    )
    .await?;
    let opened: DeviceTerminalSession =
        serde_json::from_value(value).map_err(|_| "设备返回无效终端会话")?;
    if !session_id(&opened.session_id)
        || opened.mode != "tmux"
        || selected_session(Some(&opened.name))? != name
    {
        return Err("设备返回的终端身份不匹配".into());
    }
    let mut sessions = attachments().lock().unwrap_or_else(|p| p.into_inner());
    sessions.retain(|_, s| s.last_used.elapsed().as_secs() < 30 * 60);
    if sessions.len() >= 16 {
        sessions.clear();
    }
    sessions.insert(
        opened.session_id.clone(),
        Attachment {
            device_id: state.device.id,
            address: state.device.address,
            last_used: Instant::now(),
        },
    );
    Ok(opened)
}
fn valid_base64(text: &str) -> bool {
    if text.len() > 21848 || text.len() % 4 != 0 {
        return false;
    }
    let trimmed = text.trim_end_matches('=');
    text.len() - trimmed.len() <= 2
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}
fn parse_output(value: Value) -> Result<DeviceTerminalOutput> {
    let mut output: DeviceTerminalOutput =
        serde_json::from_value(value).map_err(|_| "设备返回无效终端输出")?;
    if output.encoding != "base64"
        || !valid_base64(&output.data)
        || output.cursor > 1_000_000_000_000
    {
        return Err("设备终端输出编码或大小无效".into());
    }
    // Old runtime reports closed before the 16 KiB response drains its ring.
    // An additional bounded read ensures the UI does not drop the remaining tail.
    if output.closed && output.data.len() >= 21844 {
        output.closed = false;
    }
    Ok(output)
}
#[tauri::command]
pub async fn read_device_terminal(
    backend: State<'_, Backend>,
    session_id: String,
    cursor: u64,
) -> Result<DeviceTerminalOutput> {
    if cursor > 1_000_000_000_000 {
        return Err("终端输出游标无效".into());
    }
    let _guard = backend.device_gate.lock().await;
    let (base, token) = endpoint(&backend, Some(&session_id))?;
    parse_output(
        network::request(
            &base,
            &token,
            reqwest::Method::POST,
            "/v1/terminal/read",
            Some(json!({"sessionId":session_id,"cursor":cursor})),
        )
        .await?,
    )
}
async fn write_chunks(base: &url::Url, token: &str, session: &str, data: &str) -> Result<()> {
    if data.len() > 64 * 1024 || data.contains('\0') {
        return Err("单次终端输入最多 64 KiB，且不能包含 NUL 字符".into());
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut offset = 0usize;
    let mut stalls = 0;
    while offset < data.len() {
        let mut end = (offset + 4096).min(data.len());
        while !data.is_char_boundary(end) {
            end -= 1;
        }
        let body = json!({"sessionId":session,"data":&data[offset..end]});
        let value = tokio::time::timeout_at(
            deadline,
            network::request(
                base,
                token,
                reqwest::Method::POST,
                "/v1/terminal/write",
                Some(body),
            ),
        )
        .await
        .map_err(|_| "终端输入超时，部分内容可能已发送")??;
        let count = value["written"]
            .as_u64()
            .filter(|n| *n <= (end - offset) as u64)
            .ok_or("设备返回无效写入长度")? as usize;
        if count == 0 {
            stalls += 1;
            if stalls >= 3 {
                return Err("终端输入缓冲区忙，未发送完剩余内容".into());
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
            continue;
        }
        stalls = 0;
        offset += count;
        if !data.is_char_boundary(offset) {
            return Err("设备部分写入截断了 UTF-8 字符；输入已停止，请检查终端内容".into());
        }
    }
    Ok(())
}
#[tauri::command]
pub async fn write_device_terminal(
    backend: State<'_, Backend>,
    session_id: String,
    data: String,
) -> Result<()> {
    let _guard = backend.device_gate.lock().await;
    let (base, token) = endpoint(&backend, Some(&session_id))?;
    write_chunks(&base, &token, &session_id, &data).await
}
#[tauri::command]
pub async fn resize_device_terminal(
    backend: State<'_, Backend>,
    session_id: String,
    cols: u32,
    rows: u32,
) -> Result<()> {
    dimensions(cols, rows)?;
    let _guard = backend.device_gate.lock().await;
    let (base, token) = endpoint(&backend, Some(&session_id))?;
    let value = network::request(
        &base,
        &token,
        reqwest::Method::POST,
        "/v1/terminal/resize",
        Some(json!({"sessionId":session_id,"cols":cols,"rows":rows})),
    )
    .await?;
    if value["ok"] != true {
        return Err("设备未确认终端尺寸变更".into());
    }
    Ok(())
}
#[tauri::command]
pub async fn close_device_terminal(backend: State<'_, Backend>, session_id: String) -> Result<()> {
    if !self::session_id(&session_id) {
        return Err("终端会话 ID 无效".into());
    }
    let _guard = backend.device_gate.lock().await;
    if !attachments()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains_key(&session_id)
    {
        return Ok(());
    }
    let (base, token) = endpoint(&backend, Some(&session_id))?;
    let result = network::request(
        &base,
        &token,
        reqwest::Method::POST,
        "/v1/terminal/close",
        Some(json!({"sessionId":session_id})),
    )
    .await;
    match result {
        Ok(value) if value["ok"] == true => {}
        Err(error) if error.contains("HTTP 404") || error.contains("HTTP 410") => {}
        Err(error) => return Err(error),
        _ => return Err("设备未确认终端已分离".into()),
    }
    attachments()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&session_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_maps_objects_to_names_and_deduplicates() {
        let status = parse_status(json!({"available":true,"tmuxAvailable":true,"sessions":[{"name":"dsc-main","sessionId":"secret-not-exported"},{"name":"dsc-main"},"dsc-session2","unrelated"]}), "http://127.0.0.1:17832".into()).unwrap();
        assert_eq!(status.sessions, vec!["dsc-main", "dsc-session2"]);
        assert!(selected_session(Some("main;reboot")).is_err());
        assert_eq!(selected_session(Some("dsc-main")).unwrap(), "main");
    }
    #[test]
    fn bounded_base64_and_closed_tail_are_handled() {
        assert!(valid_base64(""));
        assert!(valid_base64("5Lit5paH"));
        assert!(!valid_base64("a===junk"));
        let value =
            json!({"data":"a".repeat(21844),"encoding":"base64","cursor":16383,"closed":true});
        assert!(!parse_output(value).unwrap().closed);
        assert!(
            parse_output(json!({"data":"","encoding":"base64","cursor":16383,"closed":true}))
                .unwrap()
                .closed
        );
    }
    #[test]
    fn demo_and_disconnected_states_reject_terminal_access() {
        let mut state = AppState::default();
        state.device.connected = false;
        assert!(connected(&state).is_err());
        state.device.connected = true;
        state.demo_mode = true;
        assert!(connected(&state).is_err());
    }
    #[test]
    fn network_fixture_retries_only_unwritten_ascii_suffix() {
        use std::io::{BufRead, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for (expected, count) in [("abcdef", 2), ("cdef", 4)] {
                let (socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = std::io::BufReader::new(socket);
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    headers.push_str(&line);
                }
                assert!(headers
                    .to_lowercase()
                    .contains("authorization: bearer fixture-token"));
                let length = headers
                    .lines()
                    .find_map(|line| {
                        line.to_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|n| n.trim().parse::<usize>().ok())
                    })
                    .unwrap();
                let mut bytes = vec![0; length];
                reader.read_exact(&mut bytes).unwrap();
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(body["data"], expected);
                let response = json!({"written":count}).to_string();
                write!(
                    reader.get_mut(),
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    response.len(),
                    response
                )
                .unwrap();
            }
        });
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(write_chunks(
                &url::Url::parse(&format!("http://{address}")).unwrap(),
                "fixture-token",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "abcdef",
            ))
            .unwrap();
        server.join().unwrap();
    }
}
