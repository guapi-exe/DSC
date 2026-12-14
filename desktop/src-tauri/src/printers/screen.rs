use super::{PrinterAction, PrinterCommandResult, PrinterKind, PrinterProfile, PrinterRecord, PrinterSnapshot, PrinterWorkspace};
use crate::{device_sync, model::{AppState, Result}, store, Backend};
use reqwest::Method;
use serde_json::{json, Value};
use std::time::Duration;

pub fn shared(s:&AppState)->bool {
    !s.demo_mode && s.device.capabilities.iter().any(|c|c=="printers.shared.v1")
}
pub fn physical_id(id:&str)->Option<&str>{id.strip_prefix("screen/")}

fn records(snapshot:&Value)->Result<Vec<PrinterRecord>>{
    let mut rows=Vec::new();
    for item in snapshot["printers"].as_array().ok_or("实体屏打印机列表无效")? {
        let mut profile=item["profile"].clone();
        let id=profile["id"].as_str().ok_or("打印机缺少标识")?.to_owned();
        if id.len()>64 || !id.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_')){return Err("打印机标识无效".into())}
        for (key,default) in [("enabled",json!(true)),("developerMode",json!(false)),("pollIntervalSeconds",json!(5)),("certificateFingerprint",json!(""))]{
            if profile.get(key).is_none(){profile[key]=default;}
        }
        let mut profile:PrinterProfile=serde_json::from_value(profile).map_err(|_|"打印机配置格式无效")?;
        profile.id=format!("screen/{id}");
        let mut status=json!(PrinterSnapshot::empty(&profile.id));
        let object=item["status"].as_object().ok_or("打印机状态无效")?;
        for (k,v) in object {if status.get(k).is_some(){status[k]=v.clone();}}
        if object.get("lastAttemptAt").is_none() {status["lastAttemptAt"]=status["updatedAt"].clone();}
        let status=serde_json::from_value(status).map_err(|_|"打印机状态格式无效")?;
        rows.push(PrinterRecord{profile,status,secret_configured:item["secretConfigured"]==true});
    }
    Ok(rows)
}
fn cache(backend:&Backend,s:&AppState,snapshot:&Value)->Result<()> {
    let path=device_sync::file(backend,&s.device.id,"printers")?;
    // Save public profiles only when they change. Live progress stays in RAM.
    let profiles=snapshot["printers"].as_array().ok_or("实体屏打印机列表无效")?.iter().map(|r|
        json!({"profile":r["profile"],"secretConfigured":r["secretConfigured"],"status":{"stale":true,"connection":"offline","message":"实体屏未连接"}})
    ).collect::<Vec<_>>();
    let value=json!({"printers":profiles});
    if device_sync::load(&path)?!=value{store::atomic_json(&path,&value)?;}
    Ok(())
}
pub async fn list(backend:&Backend,s:&AppState,mut local:PrinterWorkspace)->Result<PrinterWorkspace>{
    if !shared(s){return Ok(local)}
    let snapshot=if s.device.connected{
        let snap=device_sync::call(s,Method::GET,"/v1/printers",None).await?;
        cache(backend,s,&snap)?;
        snap
    }else{
        let v=device_sync::load(&device_sync::file(backend,&s.device.id,"printers")?)?;
        if v.is_null(){return Ok(local)}v
    };
    let rows=records(&snapshot)?;
    // The same printer may have an older PC-only profile with its own credentials.
    local.printers.retain(|local|!rows.iter().any(|r|same_machine(&local.profile,&r.profile)));
    local.printers.extend(rows);
    Ok(local)
}
pub fn same_machine(a:&PrinterProfile,b:&PrinterProfile)->bool{
    if a.kind!=b.kind{return false}
    if a.kind==PrinterKind::Bambu&&!a.serial.is_empty()&&a.serial==b.serial{return true}
    matches!((super::endpoint(a),super::endpoint(b)),(Ok(x),Ok(y)) if x==y)
}
pub fn target(s:&AppState,expected:Option<&str>)->Result<()>{
    if expected.is_some_and(|id|id!=s.device.id){return Err("设备已切换，请重新打开打印机".into())}
    if !shared(s)||!s.device.connected{return Err("请连接已配对的实体屏".into())}
    Ok(())
}
pub async fn submit(s:&AppState,mut action:Value)->Result<Value>{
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
