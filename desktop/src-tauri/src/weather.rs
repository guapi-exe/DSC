//! Weather belongs to the paired screen. The host only keeps a short preview cache.
use crate::{device_sync, AppState, Backend, Object, Result};
use reqwest::Method;
use serde_json::{json,Value};
use std::{sync::Mutex,time::{Duration,Instant}};

#[derive(Default)]
pub(crate) struct Preview {
    device: String,
    sample: Option<(Instant,Value)>,
    tab: Object,
}
static PREVIEW: Mutex<Option<Preview>> = Mutex::new(None);
fn cache<T>(id:&str, op:impl FnOnce(&mut Preview)->T)->T {
    let mut guard=PREVIEW.lock().unwrap_or_else(|e|e.into_inner());
    if guard.as_ref().is_none_or(|p|p.device!=id){
        *guard=Some(Preview{device:id.into(),..Default::default()});
    }
    op(guard.as_mut().unwrap())
}
pub(crate) fn supported(state:&AppState)->bool {
    !state.demo_mode && state.device.connected && state.device.capabilities.iter().any(|c|c=="weather.v1")
        && state.cards.iter().any(|c|c.builtin && c.enabled && c.manifest.id=="weather")
}
pub(crate) async fn fetch(state:&AppState, patch:Option<Value>)->Result<Value>{
    let id=&state.device.id;
    let v=device_sync::call(state,if patch.is_some(){Method::POST}else{Method::GET},"/v1/weather",patch).await
        .map_err(|msg|match msg.as_str(){
            "服务返回 HTTP 409"|"服务返回 HTTP 429"=>"屏幕正在更新，请稍后再试".to_string(),
            "服务返回 HTTP 404"=>"请先在屏幕上启用天气卡片".into(),_=>msg,
        })?;
    // POST acknowledges a job with a reduced snapshot. Do not treat it as a full forecast.
    cache(id,|p|p.sample=if v["pending"]==0 {Some((Instant::now(),v.clone()))}else{None});
    Ok(v)
}
pub(crate) async fn refresh_preview(state:&AppState,id:&str){
    if id!="weather" || !supported(state) { return; }
    let current=cache(&state.device.id,|p|p.sample.as_ref().is_some_and(|(at,_)|at.elapsed()<Duration::from_secs(30)));
    if !current { let _=tokio::time::timeout(Duration::from_secs(2),fetch(state,None)).await; }
}
pub(crate) fn context(state:&AppState,ctx:&mut Value){
    ctx["state"]=json!({});
    if supported(state){cache(&state.device.id,|p|{
        ctx["state"]=json!(p.tab);
        if let Some((at,v))=&p.sample {
            let mut w=v.clone();w.as_object_mut().map(|obj|obj.remove("places"));
            if at.elapsed()>Duration::from_secs(90){w["stale"]=json!(true);}
            ctx["weather"]=w;
        }
    });}
}
pub(crate) fn select_tab(id:&str,section:&str){
    cache(id,|p|{p.tab.insert("section".into(),json!(section));});
}
pub(crate) fn remember(id:&str,mut tab:Object){
    // Never allow a Lua preview to send an implicit location change to a device.
    tab.retain(|key,_|matches!(key.as_str(),"section"|"date"|"month"|"layer"|"metric"|"hour"|"later"));
    cache(id,|p|p.tab=tab);
}

#[tauri::command]
pub async fn device_weather(backend:tauri::State<'_,Backend>,device_id:String,patch:Option<Value>)->Result<Value>{
    let _gate=backend.device_gate.lock().await;
    let state=backend.snapshot()?;
    if state.device.id!=device_id || !supported(&state) {return Err("请连接支持天气功能的屏幕并启用天气卡片".into());}
    if let Some(val)=&patch {
        let ok=match val["type"].as_str(){
            Some("search")=>val["query"].as_str().is_some_and(|q|(2..=96).contains(&q.trim().len())),
            Some("locate"|"refresh")=>true,
            Some("set")=>val["city"].as_str().is_some_and(|s|!s.trim().is_empty()&&s.len()<=96)
                && val["lat"].as_f64().is_some_and(|n|n.abs()<=90.) && val["lon"].as_f64().is_some_and(|n|n.abs()<=180.)
                && matches!(val["source"].as_str(),Some("computer"|"network"|"manual")),
            _=>false,
        };
        if !ok || val.to_string().len()>1024 {return Err("请检查城市和坐标".into());}
    }
    fetch(&state,patch).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lua::render;

    #[test]
    fn card_check_full_day_and_signed_wind_direction() {
        let source=include_str!("../../../cards/weather/card.lua");
        let hours:Vec<_>=(0..24).map(|i|json!({"time":format!("{i:02}:00"),"temp":-2+i/3,"code":0,"day":1,"pop":0})).collect();
        let days:Vec<_>=(1..=31).map(|i|json!({"date":format!("2026-12-{i:02}"),"hi":6,"lo":-4,"code":2})).collect();
        let data=if let Ok(path)=std::env::var("DSC_WEATHER_TEST_SNAPSHOT"){
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
        }else{json!({"site":{"city":"青岛","lat":36.3,"lon":120.4},"time":"2026-12-17T14:30","temp":5,"code":1,"day":1,"direction":288,"wind":9,"index":16,"days":days,"hours":hours})};
        for (w,h,surface) in [(942,490,"preview"),(1912,490,"preview"),(1912,1008,"preview"),(2048,1536,"detail"),(1536,2048,"detail")] {
            for page in ["forecast","metrics","calendar","location","keys"] {
                let ctx=json!({"width":w,"height":h,"surface":surface,"theme":"dark","state":{"section":page},"weather":{"pending":0,"data":data},"focused":true});
                let scene=render(source,ctx,None).unwrap_or_else(|e|panic!("{w} {h} {page}: {e}")).0;
                if surface=="preview" {assert!(scene.nodes.len()<=48);break;}
                if page=="metrics" {assert!(scene.nodes.iter().any(|node|node.id=="m5-arrow"));}
                if page=="calendar" {assert!(scene.nodes.iter().any(|node|node.id=="sum-v1" && node.text.as_deref()==Some("16 天")));}
            }
        }
    }
}
