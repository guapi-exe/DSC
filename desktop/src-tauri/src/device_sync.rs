//! Reconcile only values that changed since the last exchange with this device.
use crate::{model::{AppState, DeviceSettings, InstalledCard, Result}, network, store, token, Backend};
use reqwest::Method;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::PathBuf};

pub(crate) fn file(backend: &Backend, device: &str, kind: &str) -> Result<PathBuf> {
    if device.is_empty(){return Err("尚未配对设备".into())}
    let name=format!("{kind}-{:x}.json",Sha256::digest(device.as_bytes()));
    Ok(backend.lock()?.file.with_file_name(name))
}
pub(crate) fn load(path: &std::path::Path) -> Result<Value> {
    if !path.exists(){return Ok(Value::Null)}
    serde_json::from_slice(&store::read_bounded(path,8*1024*1024)?).map_err(|_|"本地同步记录无法读取，已保留原文件".into())
}
pub(crate) async fn call(s:&AppState,method:Method,path:&str,body:Option<Value>)->Result<Value>{
    network::request(&network::device_url(&s.device.address)?,&token(s)?,method,path,body).await
}
pub(crate) fn save_patch(backend:&Backend,device_id:&str,patch:&Value)->Result<AppState>{
    backend.change(|p|{
        if p.state.device.id!=device_id{return Err("设备已切换，请重新应用修改".into())}
        p.state.settings=store::merge_device_settings(&p.state.settings,patch,&p.state.cards)?;
        for (key,value) in patch.as_object().ok_or("设置格式无效")? {
            if let Some(fields)=value.as_object(){
                let current=p.pending_setting_patch.entry(key).or_insert_with(||json!({}));
                current.as_object_mut().ok_or("设置格式无效")?.extend(fields.clone());
            }else{p.pending_setting_patch.insert(key.clone(),value.clone());}
        }
        Ok(())
    })
}
// Pairings can be switched while offline. Keep unsent edits with the originating screen.
pub(crate) fn select_device(backend:&Backend,info:crate::model::DeviceInfo)->Result<AppState>{
    let current=backend.snapshot()?;
    let switching=!current.device.id.is_empty()&&current.device.id!=info.id;
    let saved=if switching{
        let path=file(backend,&current.device.id,"workspace")?;
        let next=file(backend,&info.id,"workspace")?;
        let stored=backend.lock()?;
        let p=&stored.persisted;
        store::atomic_json(&path,&json!({"settings":p.state.settings,"cards":p.state.cards,
            "patch":p.pending_setting_patch,"removed":p.removed_card_ids,"states":p.card_states}))?;
        load(&next)?
    }else{Value::Null};
    backend.change(|p|{
        if switching {
            if saved.is_null(){
                p.state.cards.retain(|c|c.builtin);
                p.state.settings=DeviceSettings::default();
                p.card_states.clear();p.removed_card_ids.clear();p.pending_setting_patch.clear();
            }else{
                p.state.settings=settings_from(&saved["settings"])?;
                p.state.cards=serde_json::from_value(saved["cards"].clone()).map_err(|e|e.to_string())?;
                p.pending_setting_patch=serde_json::from_value(saved["patch"].clone()).map_err(|e|e.to_string())?;
                p.removed_card_ids=serde_json::from_value(saved["removed"].clone()).map_err(|e|e.to_string())?;
                p.card_states=serde_json::from_value(saved["states"].clone()).map_err(|e|e.to_string())?;
                store::migrate_builtin_cards(p);
            }
        }
        p.state.device=info;p.state.demo_mode=false;Ok(())
    })
}
// Walk object leaves, treating ordered lists as one field. A simultaneous edit
// to the same setting uses the value already applied to the physical device.
pub(crate) fn merge(base:&Value,local:&Value,remote:&Value)->Value{
    if local==base || local==remote{return remote.clone()}
    if remote==base{return local.clone()}
    if let (Some(b),Some(l),Some(r))=(base.as_object(),local.as_object(),remote.as_object()){
        let mut out=serde_json::Map::new();
        for key in b.keys().chain(l.keys()).chain(r.keys()).collect::<BTreeSet<_>>() {
            let value=merge(&base[key],&local[key],&remote[key]);
            if !value.is_null()||l.get(key)==Some(&Value::Null)&&r.get(key)==Some(&Value::Null){out.insert(key.clone(),value);}
        }
        return Value::Object(out)
    }
    remote.clone()
}
// An absent setting in an older desktop manifest is not a deletion on the screen.
// Start from the remote values and only transfer keys understood by both revisions.
fn screen_preferences(local: &Value, remote: &Value, merged: &Value) -> Value {
    let (Some(ours), Some(theirs), Some(changes)) = (
        local["manifest"]["settings"].as_array(),
        remote["manifest"]["settings"].as_array(),
        merged.as_object(),
    ) else { return remote["settings"].clone() };
    let mut out = remote["settings"].as_object().cloned().unwrap_or_default();
    for entry in theirs {
        let Ok(def) = serde_json::from_value::<crate::model::CardSetting>(entry.clone()) else { continue };
        if !ours.iter().any(|item| item["key"] == def.key && item["type"] == def.kind) { continue; }
        if let Some(value) = changes.get(&def.key) {
            if store::validate_setting(&def, value).is_ok() {
                out.insert(def.key, value.clone());
            }
        }
    }
    Value::Object(out)
}

// A screen and the desktop can legitimately ship different revisions. Only copy
// preferences the other revision actually declares; never import executable code.
fn merge_builtin_prefs(local:&mut InstalledCard, remote:&Value) {
    if let Some(on)=remote["enabled"].as_bool(){local.enabled=on;}
    let Some(received)=remote["settings"].as_object() else{return};
    for def in &local.manifest.settings {
        if let Some(value)=received.get(&def.key) {
            if store::validate_setting(def,value).is_ok(){local.settings.insert(def.key.clone(),value.clone());}
        }
    }
}
fn summary(card:&InstalledCard)->Value{
    let source=card.source.as_deref().unwrap_or("").replace("\r\n","\n");
    json!({"manifest":card.manifest,"enabled":card.enabled,"settings":card.settings,"builtin":card.builtin,
           "sourceHash":format!("{:x}",Sha256::digest(source.as_bytes()))})
}
fn settings_from(value:&Value)->Result<DeviceSettings>{
    let mut known=serde_json::to_value(DeviceSettings::default()).map_err(|e|e.to_string())?;
    for (key,v) in known.as_object_mut().unwrap(){if let Some(field)=value.get(key){*v=field.clone();}}
    serde_json::from_value(known).map_err(|_|"设备设置格式不兼容".into())
}
async fn shared_states(s:&AppState, remote:&Value, base:&Value, local:&Value)->Result<(Value,Value)>{
    let mut states=json!({});
    // Keep old local game progress private even when its desktop entry is retired.
    if local["pocket"].is_object() && !s.cards.iter().any(|c| c.manifest.id == "pocket" && !c.builtin){
        states["pocket"]=local["pocket"].clone();
    }
    let mut hashes=json!({});
    let Some(entries)=remote["stateHashes"].as_object() else{return Ok((local.clone(),Value::Null))};
    for (id,hash) in entries{
        if !store::valid_id(id)||!hash.as_str().is_some_and(|h|h.len()==64&&h.bytes().all(|b|b.is_ascii_hexdigit())){
            return Err("设备返回无效卡片状态摘要".into());
        }
        if store::retired_builtin(id) && remote["cards"][id]["builtin"]!=false {continue;}
        if id=="weather" && remote["cards"][id]["builtin"]==true {continue;} // Transient keyboard and navigation only.
        let route=format!("/v1/sync/states/{id}");
        let previous=&base["states"][id];
        let changed=base["stateHashes"][id]!=*hash||!previous.is_object();
        let remote_value=if changed{call(s,Method::GET,&route,None).await?}else{previous.clone()};
        if !remote_value.is_object()||remote_value.to_string().len()>65536{return Err("设备卡片状态无效".into())}
        // An absent local entry (including first pairing) has no pending edit.
        let desired=if local[id].is_object()&&previous.is_object(){merge(previous,&local[id],&remote_value)}else{remote_value.clone()};
        hashes[id]=if desired!=remote_value{
            call(s,Method::POST,&route,Some(json!({"expected":remote_value,"value":desired}))).await?
        }else{hash.clone()};
        states[id]=desired;
    }
    Ok((states,hashes))
}
async fn reconcile_card(s:&AppState,id:&str,want:&Value,remote:&Value,local:Option<&InstalledCard>)->Result<Option<InstalledCard>>{
    let path=format!("/v1/sync/cards/{id}");
    let mut bundle=want.clone();
    if !want.is_null(){
        let source=match local {
            Some(c) if summary(c)["sourceHash"]==want["sourceHash"]=>c.source.clone().ok_or("缺少卡片源码")?,
            _=>{
                let full=call(s,Method::GET,&path,None).await?;
                if full["sourceHash"]!=want["sourceHash"]{return Err("卡片正在更新".into())}
                full["source"].as_str().ok_or("缺少设备卡片源码")?.into()
            }
        };
        let source=source.replace("\r\n","\n");
        if format!("{:x}",Sha256::digest(source.as_bytes()))!=want["sourceHash"].as_str().unwrap_or(""){
            return Err("卡片源码校验失败".into())
        }
        bundle["source"]=json!(source);
        let card:InstalledCard=serde_json::from_value(bundle.clone()).map_err(|_|"卡片元数据无效")?;
        store::validate_manifest(&card.manifest)?;store::validate_source(&source)?;store::validate_settings(&card.manifest,&card.settings)?;
        if card.manifest.id!=id{return Err("卡片标识不匹配".into())}
    }
    if want!=remote {
        let got=call(s,Method::POST,&path,Some(json!({"expected":remote,"value":bundle}))).await?;
        if got!=*want{return Err("设备采用了新版内置卡片，正在重新读取".into())}
    }
    if want.is_null(){Ok(None)}else{serde_json::from_value(bundle).map(Some).map_err(|e|e.to_string())}
}
pub(crate) enum SyncProtocol {
    Current,
    Legacy,
}

pub(crate) async fn exchange_locked(backend:&Backend)->Result<SyncProtocol>{
    let state=backend.snapshot()?;
    if state.demo_mode||!state.device.connected{return Ok(SyncProtocol::Current)}
    let path=file(backend,&state.device.id,"sync")?;
    let mut old=load(&path)?;
    let remote=match call(&state,Method::GET,"/v1/sync",None).await{
        Err(e) if e.ends_with("HTTP 404")=>{
            let _=crate::notes_commands::refresh_cache(backend,&state,None).await;
            return Ok(SyncProtocol::Legacy)
        }
        other=>other?
    };
    if remote["deviceId"]!=state.device.id||!remote["cards"].is_object(){return Err("同步设备身份不匹配".into())}
    let local_settings=json!(state.settings);
    let raw=&remote["settings"];
    // The firmware migrates this top-level field. Absence means an older
    // runtime which would otherwise accept the JSON but sleep all day.
    if raw.get("idlePolicy").is_none() && state.settings.idle_policy!=crate::display::IdlePolicy::default(){
        return Err("设备暂不支持定时屏保或关闭背光，请先更新设备固件".into());
    }
    if let Some(map)=old["settings"].as_object_mut(){
        map.entry("appearance").or_insert_with(||json!(crate::model::ScreenAppearance::default()));
        map.entry("idlePolicy").or_insert_with(||json!(crate::display::IdlePolicy::default()));
    }
    let mut cards=state.cards.clone();
    let mut acknowledged=json!({});
    let local_cards:serde_json::Map<String,Value>=state.cards.iter().map(|c|(c.manifest.id.clone(),summary(c))).collect();
    let remote_cards=remote["cards"].as_object().ok_or("设备缺少卡片列表")?;
    let prior=old["cards"].as_object().cloned().unwrap_or_default();
    let (removed,patch,local_states)={let s=backend.lock()?;(s.persisted.removed_card_ids.clone(),s.persisted.pending_setting_patch.clone(),json!(s.persisted.card_states))};
    for id in local_cards.keys().chain(remote_cards.keys()).chain(prior.keys()).collect::<BTreeSet<_>>(){
        if !store::valid_id(id){return Err("设备返回无效卡片标识".into())}
        let local=local_cards.get(id).unwrap_or(&Value::Null);
        let other=&remote["cards"][id];
        // Older firmware may still advertise a retired built-in. Leave its files alone.
        if other["builtin"]==true && store::retired_builtin(id) {continue;}
        let base=&old["cards"][id];
        let mut want=if removed.contains(id)&&!other["builtin"].as_bool().unwrap_or(false){Value::Null}
            else if old.is_null()&&other.is_object(){other.clone()}
            else{merge(base,local,other)};
        // Built-in executable code is delivered with the board runtime. A PC with an
        // older resource directory may still synchronize preferences and enablement.
        if other["builtin"]==true {
            if !want.is_object(){want=other.clone();}
            for key in ["manifest","sourceHash","builtin"]{want[key]=other[key].clone();}
            want["settings"]=screen_preferences(local,other,&want["settings"]);
        }else if id=="calendar" && local["builtin"]==true && want.is_object(){
            // Older screens can install the offline calendar as a plain Lua card.
            // Do not claim firmware privileges or replace a matching user card.
            want["builtin"]=Value::Bool(false);
        }else if other.is_null()&&local["builtin"]==true{
            want=Value::Null;
        }
        if other["builtin"]==true && local["builtin"]==true {
            if &want!=other {
                crate::card_photo::prepare(backend,&state,id,&want,other).await?;
                reconcile_card(&state,id,&want,other,state.cards.iter().find(|c|&c.manifest.id==id)).await?;
            }
            if let Some(card)=cards.iter_mut().find(|c|&c.manifest.id==id){merge_builtin_prefs(card,&want);}
        }else if other.is_null() && local["builtin"]==true && want.is_null() {
            // Keep the local resource if this firmware does not yet provide it.
        }else if &want!=local || &want!=other{
            let row=reconcile_card(&state,id,&want,other,state.cards.iter().find(|c|&c.manifest.id==id)).await?;
            if let Some(index)=cards.iter().position(|c|&c.manifest.id==id){
                if let Some(row)=row{cards[index]=row}else{cards.remove(index);}
            }else if let Some(row)=row{cards.push(row)}
        }
        if !want.is_null(){acknowledged[id]=want;}
    }
    let mut remote_state=state.clone();
    remote_state.cards=cards.clone();
    remote_state.settings=settings_from(raw)?;
    store::normalize_order(&mut remote_state);
    let remote_settings=json!(remote_state.settings);
    let target_settings=if old["settings"].is_null(){
        json!(store::merge_device_settings(&remote_state.settings,&json!(patch),&cards)?)
    }else{merge(&old["settings"],&local_settings,&remote_settings)};
    let mut settings=settings_from(&target_settings)?;
    store::validate_device_settings(&settings,&cards)?;
    if target_settings!=remote_settings{
        let mut wire=raw.clone();
        for (k,v) in target_settings.as_object().ok_or("无效设置")? {
            if *v!=remote_settings[k]&&!v.is_null(){wire[k]=v.clone();}
        }
        store::filter_card_refs(wire.as_object_mut().ok_or("设备设置格式不兼容")?, &cards, |id| acknowledged.get(id).is_some());
        let result=call(&state,Method::POST,"/v1/sync/settings",Some(json!({"expected":raw,"value":wire}))).await?;
        settings=settings_from(&result)?;
    }
    let (states,hashes)=shared_states(&state,&remote,&old,&local_states).await?;
    let next=json!({"settings":settings,"cards":acknowledged,"stateHashes":hashes,"states":states});
    {
        let mut store=backend.lock()?;
        let current=&store.persisted.state;
        if current.device.id!=state.device.id||current.demo_mode||!current.device.connected{return Ok(SyncProtocol::Current)}
        if json!(current.settings)!=local_settings||json!(current.cards)!=json!(state.cards)||json!(store.persisted.card_states)!=local_states{
            return Err("同步期间本地配置已修改，将重新合并".into())
        }
        if json!(settings)!=local_settings||json!(cards)!=json!(current.cards)||states!=local_states||!removed.is_empty()||!patch.is_empty(){
            store.change(|p|{
                p.state.settings=settings;p.state.cards=cards;
                p.card_states=serde_json::from_value(states).map_err(|_|"卡片状态无效")?;
                p.persisted_cleanup(&removed);p.pending_setting_patch.clear();Ok(())
            })?;
        }
        // Telemetry is live and volatile. Persist only changes to user configuration.
        if let Ok(v)=serde_json::from_value(remote["system"].clone()){store.persisted.state.data.system=v;}
        if let Ok(v)=serde_json::from_value(remote["audio"].clone()){store.persisted.state.data.audio=v;}
        if old!=next{crate::store::atomic_json(&path,&next)?;}
    }
    crate::notes_commands::refresh_cache(backend,&state,remote["notesRevision"].as_u64()).await?;
    Ok(SyncProtocol::Current)
}

pub(crate) async fn sync_now_locked(backend: &Backend) -> Result<&'static str> {
    let protocol = exchange_locked(backend).await?;
    let state = backend.snapshot()?;
    let credential = token(&state)?;
    match protocol {
        SyncProtocol::Current => {
            if state.data.usage.collected_at.is_some() {
                network::sync_data(&state, &credential).await?;
            }
            Ok("设备与电脑已同步")
        }
        SyncProtocol::Legacy => {
            let removed = backend.lock()?.persisted.removed_card_ids.clone();
            network::sync(&state, &credential).await?;
            for id in &removed {
                network::remove_card(&state, &credential, id).await?;
            }
            if !removed.is_empty() {
                backend.change(|p| {p.persisted_cleanup(&removed); Ok(())})?;
            }
            Ok("已发送到设备，升级设备软件后可自动双向同步")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_keeps_screen_only_and_incompatible_preferences() {
        let density = json!({"key":"dscDensity","label":"密度","type":"select","options":["compact","standard"]});
        let tick = json!({"key":"tick","label":"秒针","type":"boolean"});
        let accent = json!({"key":"dscAccent","label":"强调色","type":"select","options":["teal","auto"]});
        let screen = json!({"manifest":{"settings":[density,tick,accent]},
            "settings":{"tick":false,"dscDensity":"standard","dscAccent":"teal"}});
        let old = json!({"manifest":{"settings":[density,tick]},
            "settings":{"tick":true,"dscDensity":"detailed","obsolete":"ignored"}});
        let candidate = merge(&screen,&old,&screen);
        assert_eq!(screen_preferences(&old,&screen,&candidate["settings"]),
            json!({"tick":true,"dscDensity":"standard","dscAccent":"teal"}));
        assert_eq!(screen_preferences(&Value::Null,&screen,&Value::Null),screen["settings"]);
    }
}
