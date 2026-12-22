use super::{PrinterAction, PrinterCommandResult, PrinterKind, PrinterProfile, PrinterRecord, PrinterSnapshot, PrinterWorkspace};
use crate::{device_sync, model::{AppState, Result}, store, Backend};
use reqwest::Method;
use serde_json::{json, Value};
use std::time::Duration;

pub fn shared(s:&AppState)->bool {
    !s.demo_mode && s.device.capabilities.iter().any(|c|c=="printers.shared.v1")
}
pub fn physical_id(id:&str)->Option<&str>{id.strip_prefix("screen/")}

fn row(item: &Value, cloud: bool) -> Option<PrinterRecord> {
    let raw = &item["profile"];
    let id = raw["id"].as_str()?;
    let key = if cloud { id.strip_prefix("bc/")? } else { id };
    if key.is_empty() || key.len() > 64 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_')) {
        return None;
    }
    // Only import known public fields. The board supports more actions than the PC.
    let mut profile = PrinterProfile {
        id: format!("screen/{id}"),
        name: raw["name"].as_str()?.to_owned(),
        kind: serde_json::from_value(raw["kind"].clone()).ok()?,
        address: raw["address"].as_str()?.to_owned(),
        serial: raw["serial"].as_str().unwrap_or_default().trim().to_owned(),
        enabled: raw["enabled"].as_bool().unwrap_or(true),
        allow_control: !cloud && raw["allowControl"] == true,
        developer_mode: !cloud && raw["developerMode"] == true,
        poll_interval_seconds: raw["pollIntervalSeconds"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(5),
        certificate_fingerprint: raw["certificateFingerprint"].as_str().unwrap_or_default().to_owned(),
    };
    if cloud {
        if profile.kind != PrinterKind::Bambu || !profile.serial.eq_ignore_ascii_case(key) { return None; }
        profile.certificate_fingerprint.clear();
    }
    let mut status = PrinterSnapshot::empty(&profile.id);
    if let Some(fields) = item["status"].as_object() {
        let mut value = json!(status);
        for (k,v) in fields {
            if k != "id" && k != "capabilities" && value.get(k).is_some() && !v.is_null() {
                value[k] = v.clone();
            }
        }
        status = serde_json::from_value(value).unwrap_or(status);
        if status.last_attempt_at.is_none() { status.last_attempt_at = status.updated_at.clone(); }
        if profile.enabled && profile.allow_control && !status.stale && status.connection == "online" {
            status.capabilities = fields.get("capabilities").and_then(Value::as_array).into_iter().flatten()
                .filter_map(|v| serde_json::from_value::<PrinterAction>(v.clone()).ok()).collect();
        }
    }
    Some(PrinterRecord{profile,status,secret_configured:!cloud && item["secretConfigured"] == true})
}
fn records(snapshot: &Value) -> Result<Vec<PrinterRecord>> {
    let lan = snapshot["printers"].as_array().ok_or("实体屏打印机列表无效")?;
    let cloud = snapshot["cloudPrinters"].as_array().into_iter().flatten();
    let rows: Vec<_> = lan.iter().filter_map(|v| row(v,false)).chain(cloud.filter_map(|v| row(v,true))).collect();
    if rows.is_empty() && (!lan.is_empty() || snapshot["cloudPrinters"].as_array().is_some_and(|a| !a.is_empty())) {
        return Err("实体屏打印机配置格式无效".into());
    }
    Ok(rows)
}
fn cached_profiles(rows: &[PrinterRecord]) -> Value {
    // Only persist LAN profiles. Cloud sign-out must also remove the read-only view.
    let profiles = rows.iter().filter(|r| !r.profile.id.starts_with("screen/bc/")).map(|r| {
        let mut profile = json!(r.profile);
        profile["id"] = json!(physical_id(&r.profile.id));
        json!({"profile":profile,"secretConfigured":r.secret_configured,"status":{"stale":true,"connection":"offline","message":"实体屏未连接"}})
    }).collect::<Vec<_>>();
    json!({"printers":profiles})
}
fn cache(backend:&Backend,s:&AppState,rows:&[PrinterRecord])->Result<()> {
    let path=device_sync::file(backend,&s.device.id,"printers")?;
    let value=cached_profiles(rows);
    if device_sync::load(&path).ok().as_ref()!=Some(&value){store::atomic_json(&path,&value)?;}
    Ok(())
}
pub async fn list(backend:&Backend,s:&AppState,mut local:PrinterWorkspace)->Result<PrinterWorkspace>{
    if !shared(s){return Ok(local)}
    let rows=if s.device.connected{
        let snap=device_sync::call(s,Method::GET,"/v1/printers",None).await?;
        if snap["available"]==false{return Err("实体屏打印机服务暂不可用".into())}
        let rows=records(&snap)?;
        if cache(backend,s,&rows).is_err(){eprintln!("Printer profile cache unavailable");}
        rows
    }else{
        let v=device_sync::load(&device_sync::file(backend,&s.device.id,"printers")?)?;
        if v.is_null(){return Ok(local)}records(&v)?
    };
    // Keep independent routes addressable. Select one route per machine in the fleet view.
    local.printers.extend(rows);
    Ok(local)
}
pub fn same_machine(a:&PrinterProfile,b:&PrinterProfile)->bool{
    if a.kind!=b.kind{return false}
    if a.kind==PrinterKind::Bambu&&!a.serial.trim().is_empty()&&!b.serial.trim().is_empty(){
        return a.serial.trim().eq_ignore_ascii_case(b.serial.trim())
    }
    matches!((super::endpoint(a),super::endpoint(b)),(Ok(x),Ok(y)) if x==y)
}
pub fn target(s:&AppState,expected:Option<&str>)->Result<()>{
    if expected.is_some_and(|id|id!=s.device.id){return Err("设备已切换，请重新打开打印机".into())}
    if !shared(s)||!s.device.connected{return Err("请连接已配对的实体屏".into())}
    Ok(())
}
pub async fn submit(s:&AppState,mut action:Value)->Result<Value>{
    if action["printerId"].as_str().is_some_and(|id| id.starts_with("bc/")){return Err("屏幕拓竹云仅供查看".into())}
    let id=format!("pc-{}",chrono::Utc::now().timestamp_nanos_opt().ok_or("系统时间无效")?);
    action["requestId"]=json!(id);
    device_sync::call(s,Method::POST,"/v1/printers/actions",Some(action)).await?;
    let deadline=tokio::time::Instant::now()+Duration::from_secs(30);
    while tokio::time::Instant::now()<deadline{
        let state=device_sync::call(s,Method::GET,"/v1/printers",None).await?;
        if let Some(receipt)=state["receipts"].as_array().and_then(|rows|rows.iter().find(|r|r["id"]==id)){
            if let Some(e)=receipt["error"].as_str().filter(|e|!e.is_empty()){return Err(e.to_owned())}
            return Ok(state)
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err("实体屏尚未回执，刷新状态后再操作".into())
}
pub async fn save(s:&AppState,mut profile:PrinterProfile,secret:Option<String>)->Result<()>{
    profile.id=physical_id(&profile.id).unwrap_or(&profile.id).to_owned();
    if profile.id.starts_with("bc/"){return Err("请在实体屏管理拓竹云账号".into())}
    if profile.id.is_empty(){profile.id=format!("printer-{}",chrono::Utc::now().timestamp_micros());}
    let snapshot=device_sync::call(s,Method::GET,"/v1/printers",None).await?;
    let original=records(&snapshot)?.into_iter().find(|r|physical_id(&r.profile.id)==Some(&profile.id));
    // Preserve the exact address spelling when editing a screen pairing. The
    // board uses it with the serial and protocol to decide whether a key applies.
    let original_address=original.filter(|r|same_machine(&r.profile,&profile)&&
        super::endpoint(&r.profile).ok()==super::endpoint(&profile).ok()).map(|r|r.profile.address);
    super::validate(&mut profile)?;
    if profile.kind==PrinterKind::Bambu{profile.address=profile.address.trim_start_matches("mqtts://").to_owned();}
    if let Some(address)=original_address{profile.address=address;}
    let clear=secret.as_deref()==Some("");
    submit(s,json!({"type":"pair","profile":profile,"secret":secret.unwrap_or_default(),"clearSecret":clear})).await?;
    Ok(())
}
pub async fn control(s:&AppState,id:&str,action:PrinterAction,confirmed:bool,job:Option<String>)->Result<PrinterCommandResult>{
    let snap=submit(s,json!({"type":action.label(),"printerId":id,"jobName":job.unwrap_or_default(),"confirmed":confirmed})).await?;
    let status=records(&snap)?.into_iter().find(|r|physical_id(&r.profile.id)==Some(id)).ok_or("打印机已移除")?.status;
    if status.stale||status.connection!="online"{return Err(if status.message.is_empty(){"打印机未确认操作".into()}else{status.message})}
    let verified=match action{PrinterAction::Pause=>status.state=="paused",PrinterAction::Resume=>status.state=="printing",
        PrinterAction::Cancel=>matches!(status.state.as_str(),"idle"|"cancelled"),PrinterAction::LightOn=>status.light_on==Some(true),PrinterAction::LightOff=>status.light_on==Some(false)};
    Ok(PrinterCommandResult{accepted:true,confirmed:verified,message:if verified{"实体屏已确认打印机状态"}else{"实体屏已处理请求"}.into(),snapshot:status})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_list_is_forward_compatible_and_cloud_is_read_only() {
        let board = json!({"printers":[{"profile":{"id":"p1","kind":"bambu","name":"one","serial":"test1","address":"192.168.1.8","allowControl":true,"extra":4},
            "status":{"id":"p1","capabilities":["fanPart","pause","speed"],"state":"printing","connection":"online","stale":false}},
            {"profile":{"id":"p2","name":"broken"}}],
            "cloudPrinters":[{"profile":{"id":"bc/TEST1","kind":"bambu","name":"second","serial":"TEST1","address":"中国大陆","allowControl":true},
            "status":{"capabilities":["pause"],"connection":"online","stale":false}}]});
        let rows = records(&board).unwrap();
        assert_eq!(rows.len(),2);
        assert_eq!(rows[0].status.id,"screen/p1");
        assert_eq!(rows[0].status.capabilities,vec![PrinterAction::Pause]);
        assert!(same_machine(&rows[0].profile,&rows[1].profile));
        assert!(!rows[1].profile.allow_control && rows[1].status.capabilities.is_empty());
        let offline=records(&cached_profiles(&rows)).unwrap();
        assert_eq!(offline.len(),1);
        assert_eq!(offline[0].profile.id,rows[0].profile.id);
        assert!(offline[0].status.stale && offline[0].status.capabilities.is_empty());
    }
}
