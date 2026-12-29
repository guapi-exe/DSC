//! Native selection, bounded bundled conversion and paired-device sound library.
use crate::{model::Result, network, token, Backend};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{io::{Read, Write}, path::PathBuf, process::{Command, Stdio}, time::{Duration, Instant}};
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

fn target(backend: &Backend) -> Result<(String, String, String)> {
    let state = backend.snapshot()?;
    if state.demo_mode || state.data.demo == Some(true) || !state.device.connected {
        return Err("请连接已配对的真实设备后管理音效".into());
    }
    Ok((state.device.id.clone(), state.device.address.clone(), token(&state)?))
}
fn custom_id(id: &str) -> bool {
    id.strip_prefix("custom-").is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}
async fn request(backend: &Backend, bound: Option<&(String, String, String)>, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
    let _gate = backend.device_gate.lock().await;
    let current = target(backend)?;
    if bound.is_some_and(|b| b != &current) { return Err("导入期间连接设备发生变化，请重新导入".into()); }
    let base = network::device_url(&current.1)?;
    let health = network::request(&base, &current.2, reqwest::Method::GET, "/v1/health", None).await?;
    if health.get("deviceId").and_then(Value::as_str) != Some(current.0.as_str()) {
        return Err("设备身份与配对记录不一致，操作已取消".into());
    }
    let client = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3)).timeout(Duration::from_secs(15)).build().map_err(|_| "无法初始化音效传输")?;
    let mut req = client.request(method, base.join(path).map_err(|_| "音效接口无效")?).bearer_auth(&current.2);
    if let Some(body) = body { req = req.json(&body); }
    let mut response = req.send().await.map_err(|_| "无法连接设备音效库")?;
    let status = response.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "音效响应中断")? {
        if bytes.len() + chunk.len() > 65536 { return Err("音效响应过大".into()); }
        bytes.extend_from_slice(&chunk);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "设备音效响应无效")?;
    if !status.is_success() {
        return Err(value.get("message").and_then(Value::as_str).filter(|s| s.len() <= 1024).unwrap_or("设备拒绝音效操作").into());
    }
    Ok(value)
}
fn validate_wav(data: &[u8]) -> Result<()> {
    if data.len() <= 44 || data.len() > 720044 || data.len() % 2 != 0 { return Err("转换后的音频长度无效".into()); }
    let size = (data.len() - 44) as u32;
    let mut expected = b"RIFF".to_vec(); expected.extend((size+36).to_le_bytes()); expected.extend(b"WAVEfmt ");
    expected.extend(16u32.to_le_bytes()); expected.extend(1u16.to_le_bytes()); expected.extend(1u16.to_le_bytes());
    expected.extend(24000u32.to_le_bytes()); expected.extend(48000u32.to_le_bytes());
    expected.extend(2u16.to_le_bytes()); expected.extend(16u16.to_le_bytes()); expected.extend(b"data"); expected.extend(size.to_le_bytes());
    if data[..44] != expected { return Err("转换结果不是标准 24 kHz 单声道 PCM WAV".into()); } Ok(())
}
fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3)*4);
    for c in data.chunks(3) {
        let n = ((c[0] as u32)<<16) | ((c.get(1).copied().unwrap_or(0) as u32)<<8) | c.get(2).copied().unwrap_or(0) as u32;
        out.push(ALPHABET[(n>>18) as usize] as char); out.push(ALPHABET[((n>>12)&63) as usize] as char);
        out.push(if c.len()>1 {ALPHABET[((n>>6)&63) as usize] as char} else {'='});
        out.push(if c.len()>2 {ALPHABET[(n&63) as usize] as char} else {'='});
    } out
}
fn convert(app: tauri::AppHandle, name: Option<String>, start: f64) -> Result<Option<Value>> {
    if !start.is_finite() || !(0.0..=86400.0).contains(&start) { return Err("音频起始时间无效".into()); }
    if name.as_ref().is_some_and(|s| s.trim().is_empty() || s.len()>96 || s.chars().any(char::is_control)) { return Err("音效名称须为 1–96 字节且不能包含控制字符".into()); }
    let Some(selected) = app.dialog().file().add_filter("音频", &["wav","mp3","flac","ogg","m4a","aac","opus"]).blocking_pick_file() else { return Ok(None); };
    let source = selected.into_path().map_err(|_| "无法访问所选音频")?;
    let cache = app.path().app_cache_dir().map_err(|_| "音频缓存目录不可用")?;
    std::fs::create_dir_all(&cache).map_err(|_| "无法创建音频缓存")?;
    let temporary = tempfile::Builder::new().prefix("clock-sound-").tempdir_in(cache).map_err(|_| "无法创建音频临时目录")?;
    let destination = temporary.path().join("sound.wav");
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/streaming/runtime");
    let runtime = if cfg!(debug_assertions) && dev.is_dir() { dev } else { app.path().resolve("streaming", tauri::path::BaseDirectory::Resource).map_err(|_| "内置音频组件不可用")? };
    let component = runtime.join(if cfg!(windows) { "DSC-streaming.exe" } else { "DSC-streaming" });
    if !component.is_file() {
        // A canonical PCM file needs no external runtime on any platform.
        let mut wav = Vec::new();
        std::fs::File::open(&source).map_err(|_| "无法读取所选音频")?
            .take(720045).read_to_end(&mut wav).map_err(|_| "无法读取所选音频")?;
        if start != 0.0 || validate_wav(&wav).is_err() {
            return Err("此版本可直接导入最长 15 秒的标准 WAV（24 kHz、16 位、单声道 PCM，起点 0 秒）".into());
        }
        return sound_payload(name, &source, wav);
    }
    let input = serde_json::to_vec(&json!({"source":source,"destination":destination,"startSeconds":start})).map_err(|_| "音频转换参数无效")?;
    if input.len()>32768 { return Err("音频路径过长".into()); }
    let mut command = Command::new(component);
    command.arg("prepare-clock-sound").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
    let mut child = command.spawn().map_err(|_| "内置音频组件无法启动，请修复安装")?;
    if child.stdin.take().ok_or("音频输入管道不可用")?.write_all(&input).is_err() { let _=child.kill(); let _=child.wait(); return Err("音频转换输入失败".into()); }
    let deadline = Instant::now()+Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => { if !status.success() { return Err("音频无法转换：请选择有效的单音轨文件（不超过 128 MiB），并检查起始时间".into()); } break; },
            Ok(None) if Instant::now()<deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => { let _=child.kill(); let _=child.wait(); return Err("音频转换超时或失败".into()); }
        }
    }
    let mut bytes=Vec::new(); std::fs::File::open(destination).map_err(|_| "音频转换未生成结果")?.take(720045).read_to_end(&mut bytes).map_err(|_| "无法读取音频转换结果")?;
    validate_wav(&bytes)?;
    sound_payload(name, &source, bytes)
}
fn sound_payload(name: Option<String>, source: &std::path::Path, bytes: Vec<u8>) -> Result<Option<Value>> {
    let name = name.unwrap_or_else(|| source.file_stem().and_then(|s|s.to_str()).unwrap_or("自定义音效").chars().filter(|c|!c.is_control()).take(24).collect());
    Ok(Some(json!({"name":name,"sha256":format!("{:x}",Sha256::digest(&bytes)),"wavBase64":base64(&bytes)})))
}
#[tauri::command]
pub async fn device_clock_sounds(backend: State<'_, Backend>) -> Result<Value> { request(&backend,None,reqwest::Method::GET,"/v1/clock/sounds",None).await }
#[tauri::command]
pub async fn clock_sound_import(app: tauri::AppHandle, backend: State<'_, Backend>, name: Option<String>, start_seconds: Option<f64>) -> Result<Option<Value>> {
    let bound=target(&backend)?;
    let body=tauri::async_runtime::spawn_blocking(move||convert(app,name,start_seconds.unwrap_or(0.0))).await.map_err(|_| "音频导入任务失败")??;
    match body { None=>Ok(None),Some(body)=>Ok(Some(request(&backend,Some(&bound),reqwest::Method::POST,"/v1/clock/sounds",Some(body)).await?)) }
}
#[tauri::command]
pub async fn device_clock_sound_delete(backend: State<'_, Backend>, id: String) -> Result<Value> {
    if !custom_id(&id) { return Err("自定义音效标识无效".into()); }
    request(&backend,None,reqwest::Method::DELETE,&format!("/v1/clock/sounds/{id}"),None).await
}
#[tauri::command]
pub async fn device_clock_sound_preview(backend: State<'_, Backend>, sound: String, volume: u8) -> Result<Value> {
    if volume>100 || !(["beep","chime","silent"].contains(&sound.as_str()) || custom_id(&sound)) { return Err("试听参数无效".into()); }
    request(&backend,None,reqwest::Method::POST,"/v1/clock/sounds/preview",Some(json!({"sound":sound,"volume":volume}))).await
}
#[tauri::command]
pub async fn device_clock_sound_preview_stop(backend: State<'_, Backend>) -> Result<Value> { request(&backend,None,reqwest::Method::POST,"/v1/clock/sounds/preview/stop",Some(json!({}))).await }
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn identifiers_and_encoding() { assert!(custom_id(&format!("custom-{}","a".repeat(64)))); assert!(!custom_id("../../x")); assert!(!custom_id(&format!("custom-{}","A".repeat(64)))); assert_eq!(base64(b"f"),"Zg=="); assert_eq!(base64(b"fo"),"Zm8="); assert_eq!(base64(b"foo"),"Zm9v"); }
    #[test] fn wav_rejects_fake_and_oversized() { assert!(validate_wav(&[0;46]).is_err()); assert!(validate_wav(&vec![0;720046]).is_err()); }
}
