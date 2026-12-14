use crate::{device_sync, model::{AppState,Result}, store, Backend};
use reqwest::Method;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use tauri::State;

fn note_id(action:&Value)->Result<&str>{
    let id=if action["type"]=="note.upsert"{action["note"]["id"].as_str()}else{action["noteId"].as_str()};
    id.filter(|s|valid_id(s)).ok_or_else(||"便签标识无效".into())
}
fn valid_id(s:&str)->bool{
    !s.is_empty()&&s.len()<=64&&s.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-'||c==b'_')
}
fn valid_text(v:&Value,limit:usize,multiline:bool)->bool{
    v.as_str().is_some_and(|s|s.len()<=limit&&(multiline||!s.trim().is_empty())&&
        s.chars().all(|c|c!='\u{7f}'&&(c>=' '||multiline&&matches!(c,'\n'|'\t'))))
}
fn find(document:&Value,id:&str)->Value{
    document["notes"].as_array().and_then(|a|a.iter().find(|n|n["id"]==id)).cloned().unwrap_or(Value::Null)
}
fn set(document:&mut Value,id:&str,note:Value)->Result<()>{
    let notes=document["notes"].as_array_mut().ok_or("便签缓存无效")?;
    if let Some(i)=notes.iter().position(|n|n["id"]==id){if note.is_null(){notes.remove(i);}else{notes[i]=note;}}
    else if !note.is_null(){if notes.len()>=24{return Err("便签数量已达上限".into())}notes.push(note);}
    Ok(())
}
fn body(mut v:Value)->Value{if let Some(n)=v.as_object_mut(){n.remove("updatedAt");}v}
fn modify(mut note:Value,action:&Value)->Result<Value>{
    if action["type"]=="note.upsert"{
        let n=&action["note"];
        let tasks=n["tasks"].as_array().ok_or("待办列表无效")?;
        let mut ids=std::collections::HashSet::new();
        if !valid_text(&n["title"],96,false)||!valid_text(&n["body"],4096,true)||
           !matches!(n["kind"].as_str(),Some("note"|"checklist"))||!matches!(n["color"].as_str(),Some("gray"|"blue"|"amber"|"green"))||
           !n["archived"].is_boolean()||!n["pinned"].is_boolean()||tasks.len()>16||n.to_string().len()>15000||
           tasks.iter().any(|t|!t["id"].as_str().is_some_and(|id|valid_id(id)&&ids.insert(id))||
               !valid_text(&t["text"],160,false)||!t["done"].is_boolean()){return Err("便签格式或长度超出设备限制".into())}
        return Ok(n.clone())
    }
    if note.is_null(){return Err("便签已经删除".into())}
    match action["type"].as_str(){
        Some("note.remove")=>return Ok(Value::Null),
        Some("note.pin")=>note["pinned"]=json!(action["value"].as_bool().ok_or("无效的置顶状态")?),
        Some("note.archive")=>note["archived"]=json!(action["value"].as_bool().ok_or("无效的归档状态")?),
        Some("task.toggle")=>{
            let task=note["tasks"].as_array_mut().and_then(|list|list.iter_mut().find(|t|t["id"]==action["taskId"])).ok_or("待办已删除")?;
            task["done"]=json!(action["done"].as_bool().ok_or("无效的待办状态")?);
        }
        _=>return Err("未知便签操作".into())
    }
    Ok(note)
}
fn view(cache:&Value)->Result<Value>{
    let mut out=cache["snapshot"].clone();
    if !out["notes"].is_array(){return Err("请先连接设备读取便签".into())}
    let list=cache["pending"].as_object().ok_or("便签缓存无效")?;
    // Remove tombstones first so a replacement fits even when the notebook is full.
    for (id,p) in list.iter().filter(|(_,p)|p["desired"].is_null()).chain(list.iter().filter(|(_,p)|!p["desired"].is_null())){
        set(&mut out,id,p["desired"].clone())?;
    }
    out["pendingCount"]=json!(list.len());
    out["pendingIds"]=json!(list.keys().collect::<Vec<_>>());
    if let Some(msg)=cache["error"].as_str(){if let Some(w)=out["warnings"].as_array_mut(){w.push(json!(msg));}}
    Ok(out)
}
fn fork_id(id:&str,desired:&Value)->String{
    let digest=format!("{:x}",Sha256::digest(format!("{id}:{desired}").as_bytes()));format!("copy-{}",&digest[..24])
}
fn conflicts(base:&Value,local:&Value,remote:&Value)->bool{
    if local==base||remote==base||remote==local{return false}
    if let (Some(b),Some(l),Some(r))=(base.as_object(),local.as_object(),remote.as_object()){
        return b.keys().chain(l.keys()).chain(r.keys()).any(|k|conflicts(&base[k],&local[k],&remote[k]))
    }
    true
}
async fn flush(s:&AppState,cache:&mut Value,path:&std::path::Path,rev:Option<u64>)->Result<()>{
    if s.demo_mode||!s.device.connected{return Ok(())}
    let pending=cache["pending"].as_object().cloned().unwrap_or_default();
    if pending.is_empty()&&rev.is_some()&&rev==cache["snapshot"]["revision"].as_u64(){return Ok(())}
    let mut snapshot=device_sync::call(s,Method::GET,"/v1/notes",None).await?;
    if snapshot["schemaVersion"]!=1||!snapshot["notes"].is_array(){return Err("设备便签协议无效".into())}
    if cache.is_null(){*cache=json!({"snapshot":null,"pending":{}});}
    cache["error"]=Value::Null;
    let mut entries:Vec<_>=pending.into_iter().collect();
    entries.sort_by_key(|(_,p)| !p["desired"].is_null());
    for (id,p) in entries {
        let remote=body(find(&snapshot,&id));let old=body(p["base"].clone());let local=body(p["desired"].clone());
        let different=conflicts(&old,&local,&remote);
        let want=if different && !local.is_null(){
            let mut copy=local.clone();
            let mut destination=fork_id(&id,&local);
            loop{
                copy["id"]=json!(destination);
                let existing=body(find(&snapshot,&destination));
                if existing.is_null()||existing==copy{break}
                destination=fork_id(&destination,&local);
            }
            cache["error"]=json!("两端同时修改了同一条便签，已保留两份");
            copy
        }else if different{cache["error"]=json!("便签已在设备编辑，保留设备版本");remote.clone()}
        else {device_sync::merge(&old,&local,&remote)};
        let target=want["id"].as_str().unwrap_or(&id);
        if body(find(&snapshot,target))!=want{
            let action=if want.is_null(){json!({"type":"note.remove","noteId":id,"expectedRevision":snapshot["revision"]})}
                else{json!({"type":"note.upsert","note":want,"expectedRevision":snapshot["revision"]})};
            snapshot=device_sync::call(s,Method::POST,"/v1/notes/actions",Some(action)).await?;
        }
        cache["snapshot"]=snapshot.clone();cache["pending"].as_object_mut().ok_or("便签队列无效")?.remove(&id);
        store::atomic_json(path,cache)?;
    }
    cache["snapshot"]=snapshot;
    Ok(())
}
pub(crate) async fn refresh_cache(backend:&Backend,s:&AppState,rev:Option<u64>)->Result<()>{
    let path=device_sync::file(backend,&s.device.id,"notes")?;let mut cache=device_sync::load(&path)?;
    let old=cache.clone();flush(s,&mut cache,&path,rev).await?;
    if old!=cache{store::atomic_json(&path,&cache)?;}
    Ok(())
}
async fn request(backend:&Backend,action:Option<Value>,device_id:Option<&str>)->Result<Value>{
    let _guard=backend.device_gate.lock().await;
    let s=backend.snapshot()?;if s.demo_mode{return Err("请先连接真实设备".into())}
    if device_id.is_some_and(|id|id!=s.device.id){return Err("当前设备已切换，请重新打开便签".into())}
    let path=device_sync::file(backend,&s.device.id,"notes")?;
    let mut cache=device_sync::load(&path)?;let old_cache=cache.clone();
    if cache.is_null(){flush(&s,&mut cache,&path,None).await?;}
    if let Some(a)=action{
        let mut current=view(&cache)?;
        if current["writable"]!=true{return Err("设备便签为只读".into())}
        let id=note_id(&a)?.to_owned();
        let previous=find(&current,&id);
        let draft_base=a.get("expectedNote");
        if let Some(expected)=draft_base{
            if !expected.is_null()&&expected["id"]!=id{return Err("便签标识已变化".into())}
            if a["type"]!="note.upsert"&&body(previous.clone())!=body(expected.clone()){return Err("这条便签已变化，请检查后重试".into())}
        }else if a.get("expectedRevision").is_some()&&a["expectedRevision"]!=current["revision"]{return Err("便签已更新，请重试".into())}
        let desired=modify(previous,&a)?;
        set(&mut current,&id,desired.clone())?;
        let base=cache["pending"].get(&id).map(|p|p["base"].clone())
            .or_else(||draft_base.cloned()).unwrap_or_else(||find(&cache["snapshot"],&id));
        cache["pending"][&id]=json!({"base":base,"desired":desired});
        store::atomic_json(&path,&cache)?;
    }
    if let Err(e)=flush(&s,&mut cache,&path,None).await{
        if cache["snapshot"].is_null(){return Err(e)}
        cache["error"]=json!(if e.contains("409"){"设备内容刚有变化，将自动重试".into()}else{e});
    }
    if old_cache!=cache{store::atomic_json(&path,&cache)?;}
    view(&cache)
}
#[tauri::command]
pub async fn device_notes_state(backend:State<'_,Backend>,device_id:Option<String>)->Result<Value>{request(&backend,None,device_id.as_deref()).await}
pub(crate) async fn snapshot(backend:&Backend)->Result<Value>{request(backend,None,None).await}
#[tauri::command]
pub async fn device_notes_action(backend:State<'_,Backend>,action:Value,device_id:Option<String>)->Result<Value>{request(&backend,Some(action),device_id.as_deref()).await}

#[cfg(test)]
mod sync_tests;
