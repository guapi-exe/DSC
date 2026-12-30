mod app_settings;
mod ai_integration;
mod ai_commands;
mod connection;
mod computer;
mod music;
mod links;
mod clock_commands;
mod phone_cast;
mod clock_sounds;
mod notes_commands;
mod device_sync;
mod card_photo;
mod console;
mod weather;
mod companion;
mod dashboard;
mod data_root;
mod display;
mod extension_export;
mod extensions;
mod firmware;
mod desktop_update;
mod firmware_commands;
mod firmware_transfer;
mod lua;
mod mcp;
mod model;
mod network;
mod card_modules;
mod card_versions;
mod package;
mod printers;
mod secrets;
mod startup;
mod store;
mod streaming;
mod device_hub;
mod theme;
mod tray;
mod usage;
mod usage_native;
mod zones;

use model::*;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{Manager, State};

pub struct Backend {
    store: Mutex<store::Store>,
    refresh_gate: tokio::sync::Mutex<()>,
    device_gate: tokio::sync::Mutex<()>,
}
struct StreamingState(std::sync::Arc<Mutex<streaming::StreamingManager>>);
#[derive(Default)]
struct ShutdownState {
    requested: std::sync::atomic::AtomicBool,
    complete: std::sync::atomic::AtomicBool,
}
async fn streaming_task(
    state: &StreamingState,
    operation: impl FnOnce(&mut streaming::StreamingManager) -> Result<Value> + Send + 'static,
) -> Result<Value> {
    let manager = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut manager = manager.lock().map_err(|_| "副屏管理器忙")?;
        operation(&mut manager)
    })
    .await
    .map_err(|_| "副屏任务执行失败".to_string())?
}
fn current_streaming_target(backend: &Backend) -> Result<Option<streaming::StreamingTarget>> {
    connected_target(backend.snapshot()?)
}
fn monitor_selection(backend: &Backend) -> Result<(Option<streaming::StreamingTarget>, Option<DeviceInfo>)> {
    let app = backend.snapshot()?;
    if !app.demo_mode && !app.device.connected && !connection::manually_disconnected() {
        return Ok((None, Some(app.device)));
    }
    Ok((connected_target(app)?, None))
}
fn connected_target(app: AppState) -> Result<Option<streaming::StreamingTarget>> {
    if app.demo_mode || !app.device.connected { return Ok(None); }
    Ok(Some(streaming::StreamingTarget {
        token: token(&app)?,
        address: app.device.address,
        device_id: app.device.id,
        capabilities: app.device.capabilities,
    }))
}
#[tauri::command]
fn streaming_auto_ready(state: State<'_, StreamingState>) -> Result<bool> {
    Ok(state.0.try_lock().map_err(|_| "副屏正忙")?.hub_available())
}
#[tauri::command]
async fn get_streaming_workspace(state: State<'_, StreamingState>, backend: State<'_, Backend>, config: Option<streaming::StreamingConfig>) -> Result<Value> {
    // Polling may reap an exited owned sender and restore its device to cards.
    let _guard = backend.device_gate.lock().await;
    let (target, offline) = monitor_selection(&backend)?;
    streaming_task(&state, move |m| {
        m.monitor_target(target, offline)?;
        match config { Some(config) => m.preview(config), None => m.workspace() }
    }).await
}
#[tauri::command]
async fn save_streaming_config(state: State<'_, StreamingState>, config: streaming::StreamingConfig, expected_revision: u64) -> Result<Value> {
    streaming_task(&state, move |m| m.save(config, expected_revision)).await
}
#[tauri::command]
async fn apply_streaming_config(state:State<'_,StreamingState>,backend:State<'_,Backend>,config:streaming::StreamingConfig,expected_revision:u64)->Result<Value>{
    let _guard=backend.device_gate.lock().await;let target=current_streaming_target(&backend)?;
    streaming_task(&state,move|m|{m.set_target(target)?;m.apply(config,expected_revision)}).await
}
#[tauri::command]
async fn start_streaming(state: State<'_, StreamingState>, backend: State<'_, Backend>, config: streaming::StreamingConfig, expected_revision: u64) -> Result<Value> {
    let _guard = backend.device_gate.lock().await;
    let target = current_streaming_target(&backend)?;
    streaming_task(&state, move |m| { m.set_target(target)?; m.start(config, expected_revision) }).await
}
#[tauri::command]
async fn stop_streaming(state: State<'_, StreamingState>, backend: State<'_, Backend>) -> Result<Value> {
    let _guard = backend.device_gate.lock().await;
    streaming_task(&state, |m| m.stop()).await
}
#[tauri::command]
async fn request_streaming_input_access(state: State<'_, StreamingState>) -> Result<Value> {
    streaming_task(&state, |m| m.request_input_access()).await
}
#[tauri::command]
async fn refresh_streaming_status(state: State<'_, StreamingState>, backend: State<'_, Backend>) -> Result<Value> {
    let _guard = backend.device_gate.lock().await;
    let (target, offline) = monitor_selection(&backend)?;
    streaming_task(&state, move |m| { m.monitor_target(target, offline)?; m.refresh() }).await
}
#[tauri::command]
async fn set_streaming_option(state: State<'_, StreamingState>, backend: State<'_, Backend>, option: streaming::StreamingOption, expected_revision: u64) -> Result<Value> {
    let _guard = backend.device_gate.lock().await;
    let target = current_streaming_target(&backend)?;
    streaming_task(&state, move |m| { m.set_target(target)?; m.set_option(option, expected_revision) }).await
}
#[tauri::command]
async fn setup_streaming_display(state: State<'_, StreamingState>, backend: State<'_, Backend>) -> Result<Value> {
    let _guard = backend.device_gate.lock().await;
    let target = current_streaming_target(&backend)?;
    streaming_task(&state, move |m| { m.set_target(target)?; m.setup_display() }).await
}
impl Backend {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, store::Store>> {
        self.store
            .lock()
            .map_err(|_| "应用状态忙，请重新打开管理器".into())
    }
    fn view(&self) -> Result<AppState> {
        let store=self.lock()?;
        let mut state=store.persisted.state.clone();
        state.pending_settings=!store.persisted.pending_setting_patch.is_empty();
        project(state)
    }
    fn snapshot(&self) -> Result<AppState> {
        Ok(self.lock()?.persisted.state.clone())
    }
    fn change(&self, f: impl FnOnce(&mut Persisted) -> Result<()>) -> Result<AppState> {
        let mut store=self.lock()?;
        let previous=&store.persisted.state;
        let was_live=previous.device.connected && !previous.demo_mode;
        let identity=(previous.device.id.clone(),previous.device.address.clone());
        let mut state=store.change(f)?;
        if was_live && (state.demo_mode || !state.device.connected || identity.0!=state.device.id || identity.1!=state.device.address) {
            music::live::disconnect();
            device_hub::access::disconnect();
        }
        state.pending_settings=!store.persisted.pending_setting_patch.is_empty();
        project(state)
    }
}
fn project(mut state: AppState) -> Result<AppState> {
    if state.demo_mode {
        state.data = serde_json::from_str(include_str!("../../../protocol/demo-snapshot.json"))
            .map_err(|_| "内置演示数据无效".to_string())?;
        state.data.demo = Some(true);
    }
    Ok(state)
}
fn find_card<'a>(state: &'a AppState, id: &str) -> Result<&'a InstalledCard> {
    state
        .cards
        .iter()
        .find(|c| c.manifest.id == id)
        .ok_or_else(|| "找不到卡片".into())
}
fn token(state: &AppState) -> Result<String> {
    secrets::get(&network::token_name(&state.device.address))?
        .ok_or_else(|| "设备配对码未配置，请重新连接".into())
}

#[tauri::command]
fn get_app_state(backend: State<'_, Backend>) -> Result<AppState> {
    backend.view()
}
#[tauri::command]
fn save_settings(backend: State<'_, Backend>, settings: DeviceSettings) -> Result<AppState> {
    backend.change(|p| {
        store::validate_device_settings(&settings, &p.state.cards)?;
        p.state.settings = settings;
        Ok(())
    })
}
#[tauri::command]
async fn save_device_patch(backend: State<'_, Backend>, device_id: String, patch: Value) -> Result<AppState> {
    let _guard = backend.device_gate.lock().await;
    device_sync::save_patch(&backend, &device_id, &patch)
}
#[tauri::command]
fn save_integrations(
    backend: State<'_, Backend>,
    settings: IntegrationSettings,
) -> Result<AppState> {
    store::validate_integrations(&settings)?;
    backend.change(|p| {
        if settings.stock_provider != p.state.integrations.stock_provider {
            p.state.data.stocks.clear();
        }
        if !settings.include_conversation_previews {
            for c in &mut p.state.data.conversations {
                c.preview = None;
            }
        }
        p.state
            .data
            .stocks
            .retain(|q| settings.stock_symbols.contains(&q.symbol));
        p.state.integrations = settings;
        Ok(())
    })
}
#[tauri::command]
fn get_integration_status(backend: State<'_, Backend>) -> Result<Value> {
    let state = backend.snapshot()?;
    Ok(
        json!({"stockSecretConfigured":secrets::get("alphavantage")?.is_some(),"deviceTokenConfigured":if state.device.address.is_empty(){false}else{secrets::get(&network::token_name(&state.device.address))?.is_some()}}),
    )
}
#[tauri::command]
async fn set_integration_secret(
    backend: State<'_, Backend>,
    provider: String,
    secret: String,
    sync_to_device: Option<bool>,
) -> Result<AppState> {
    if provider != "alphavantage" {
        return Err("不支持的凭据提供方".into());
    }
    let _refresh = backend.refresh_gate.lock().await;
    secrets::set("alphavantage", &secret)?;
    backend.change(|p| {
        p.state.data.stocks.clear();
        Ok(())
    })?;
    if sync_to_device.unwrap_or(false) {
        let _guard = backend.device_gate.lock().await;
        let state = backend.snapshot()?;
        let pairing = token(&state)?;
        network::sync_stock_secret(&state, &pairing, &secret)
            .await
            .map_err(|e| format!("密钥已保存到本机；设备同步失败：{e}"))?;
    }
    backend.view()
}
#[tauri::command]
fn set_card_enabled(backend: State<'_, Backend>, id: String, enabled: bool) -> Result<AppState> {
    backend.change(|p| store::set_enabled(&mut p.state, &id, enabled))
}
#[tauri::command]
fn save_card_settings(
    backend: State<'_, Backend>,
    id: String,
    settings: Object,
) -> Result<AppState> {
    let file = backend.lock()?.file.clone();
    backend.change(|p| {
        let card = p
            .state
            .cards
            .iter_mut()
            .find(|c| c.manifest.id == id)
            .ok_or("找不到卡片")?;
        store::validate_settings(&card.manifest, &settings)?;
        if card.builtin {
            card_photo::verify_edit(&file, &p.state.device.id, &id,
                card.settings.get("dscBackground").unwrap_or(&Value::Null),
                settings.get("dscBackground").unwrap_or(&Value::Null))?;
        }
        card.settings = store::merge_defaults(&card.manifest, &settings);
        Ok(())
    })
}
#[tauri::command]
fn get_card_source(backend: State<'_, Backend>, id: String) -> Result<Value> {
    let state = backend.snapshot()?;
    let card = find_card(&state, &id)?;
    let (source, modules) = card_modules::split(card.source.as_deref().ok_or("卡片源码缺失")?);
    Ok(json!({"manifest":card.manifest, "source":source, "modules":modules, "revision":package::revision(Some(card))?}))
}
#[cfg(test)]
fn install(backend: &Backend, manifest: CardManifest, source: String) -> Result<AppState> {
    install_reviewed(backend,manifest,source,None)
}
fn install_reviewed(backend: &Backend, manifest: CardManifest, source: String, expected: Option<&str>) -> Result<AppState> {
    store::validate_manifest(&manifest)?;
    store::validate_source(&source)?;
    if store::BUILTINS.contains(&manifest.id.as_str()) {
        return Err("内置卡片不可覆盖；请复制并使用新的自定义 ID".into());
    }
    backend.change(|p| {
        let current = p
            .state
            .cards
            .iter()
            .position(|c| c.manifest.id == manifest.id);
        if let Some(expected)=expected {
            if package::revision(current.map(|i|&p.state.cards[i]))? != expected {
                return Err("卡片已在其他位置修改，请重新打开后检查".into());
            }
        }
        if current.is_none() && p.state.cards.len() >= 64 {
            return Err("最多安装 64 张卡片".into());
        }
        let settings = current
            .map(|i| store::merge_defaults(&manifest, &p.state.cards[i].settings))
            .unwrap_or_else(|| store::merge_defaults(&manifest, &Object::new()));
        store::validate_settings(&manifest, &settings)?;
        let card = InstalledCard {
            manifest,
            enabled: current.map(|i| p.state.cards[i].enabled).unwrap_or(true),
            builtin: false,
            settings,
            source: Some(source),
            last_error: None,
        };
        // Validate the candidate before Store commits its cloned state. Both a fresh
        // device's defaults and retained user settings must render within the same sandbox.
        let mut validation_card = card.clone();
        validation_card.settings = store::merge_defaults(&card.manifest, &Object::new());
        let validate = |candidate: &InstalledCard| -> Result<()> {
            let check = |w,h,surface:&str| -> Result<()> {
                let mut context=card_context(&p.state,candidate,Object::new(),w,h);
                context["surface"]=json!(surface);
                lua::render(candidate.source.as_deref().ok_or("卡片源码缺失")?,context,None)
                    .map_err(|error|format!("卡片 {surface} 未通过沙箱渲染校验，未保存：{error}"))?;
                Ok(())
            };
            if candidate.manifest.surfaces.iter().any(|s|s=="preview") {
                check(548,322,"preview")?;
            }
            check(p.state.device.width,p.state.device.height,"detail")
        };
        validate(&validation_card)?;
        if validation_card.settings != card.settings {
            validate(&card)?;
        }
        if let Some(i) = current {
            p.state.cards[i] = card;
        } else {
            p.state.cards.push(card);
        }
        p.removed_card_ids
            .retain(|id| p.state.cards.iter().all(|c| c.manifest.id != *id));
        Ok(())
    })
}
#[tauri::command]
fn save_custom_card(
    backend: State<'_, Backend>,
    manifest: CardManifest,
    source: String,
    modules: Option<card_modules::Modules>,
    expected_revision: Option<String>,
) -> Result<AppState> {
    let script = card_modules::bundle(&source, &modules.unwrap_or_default())?;
    install_reviewed(&backend, manifest, script, expected_revision.as_deref())
}
#[tauri::command]
async fn remove_custom_card(backend: State<'_, Backend>, id: String) -> Result<AppState> {
    let _guard = backend.device_gate.lock().await;
    let state = backend.snapshot()?;
    if find_card(&state, &id)?.builtin {
        return Err("不能移除内置卡片".into());
    }
    // Offline removal is recorded as a tombstone for the next successful device sync.
    backend.change(|p| {
        if p.state
            .cards
            .iter()
            .filter(|c| c.enabled && c.manifest.id != id)
            .count()
            == 0
        {
            return Err("至少保留一张启用的卡片".into());
        }
        p.state.cards.retain(|c| c.manifest.id != id);
        p.card_states.remove(&id);
        if !p.removed_card_ids.contains(&id) {
            p.removed_card_ids.push(id);
        }
        Ok(())
    })
}
fn preview(
    backend: &Backend,
    id: &str,
    width: u32,
    height: u32,
    source: Option<String>,
    event: Option<CardEvent>,
    surface: Option<String>,
    notes: Option<Value>,
    preview_theme: Option<String>,
) -> Result<CardScene> {
    preview_with_settings(backend,id,width,height,source,event,surface,notes,preview_theme,None)
}
fn preview_with_settings(backend: &Backend,id: &str,width: u32,height: u32,source: Option<String>,
                         event: Option<CardEvent>,surface: Option<String>,notes: Option<Value>,
                         preview_theme: Option<String>,draft_settings: Option<Object>) -> Result<CardScene> {
    if !(64..=2048).contains(&width) || !(64..=2048).contains(&height) {
        return Err("预览尺寸须为 64–2048 像素".into());
    }
    let (state, card_state) = {
        let lock = backend.lock()?;
        (
            project(lock.persisted.state.clone())?,
            lock.persisted
                .card_states
                .get(id)
                .cloned()
                .unwrap_or_default(),
        )
    };
    let card = find_card(&state, id)?;
    let script = source
        .as_deref()
        .or(card.source.as_deref())
        .ok_or("卡片源码缺失")?;
    let mut context = card_context(&state, card, card_state, width, height);
    if let Some(draft) = draft_settings {
        store::validate_settings(&card.manifest, &draft)?;
        context["settings"] = json!(store::merge_defaults(&card.manifest,&draft));
    }
    if card.builtin && id=="weather" && source.is_none(){weather::context(&state,&mut context);}
    if card.builtin && source.is_none() && links::card(id) {
        if let Some(value)=links::preview(&state,id){context["link"]=value;}
    }
    if card.builtin && id=="music" && source.is_none() && !state.demo_mode {
        if let Some(info)=music::preview(){context["music"]=info;}
    }
    if card.builtin && id=="ai-tasks" && source.is_none() && !state.demo_mode {
        if let Some(snapshot)=usage_native::tasks::preview(&state.device.id){context["agentTasks"]=snapshot;}
    }
    if card.builtin && id=="pc-monitor" && source.is_none() && !state.demo_mode {
        context["computer"]=computer::snapshot(3);
        context["computerLocal"]=json!(true);
    }
    if let Some(theme) = preview_theme {
        if !matches!(theme.as_str(), "light" | "dark") {
            return Err("预览主题须为 light 或 dark".into());
        }
        context["theme"] = json!(theme);
    }
    if card.manifest.permissions.iter().any(|p|p=="notes.local"){
        if let Some(notes)=notes{context["notes"]=notes;}
    }
    if let Some(surface) = surface {
        if !["preview", "detail"].contains(&surface.as_str()) {
            return Err("卡片界面须为 preview 或 detail".into());
        }
        context["surface"] = json!(surface);
    }
    let (scene, new_state) = lua::render(
        script,
        context,
        event.as_ref(),
    )?;
    if event.is_some()
        && card
            .manifest
            .permissions
            .iter()
            .any(|p| p == "storage.state")
    {
        if let Some(value) = new_state {
            if card.builtin && id=="weather" && source.is_none(){
                weather::remember(&state.device.id,value);
                return Ok(scene);
            }
            backend.change(|p| {
                if p.state.device.id!=state.device.id{return Err("设备已切换".into())}
                let mut value=value;
                if card.builtin {
                    value.remove("_draft");
                    if id=="printers"{value.remove("confirm");}
                }
                p.card_states.insert(id.into(),value);
                Ok(())
            })?;
        }
    }
    Ok(scene)
}
#[tauri::command]
async fn get_home_frame(backend: State<'_, Backend>) -> Result<Value> {
    let target=current_streaming_target(&backend)?.ok_or("请先连接屏幕")?;
    let base=network::device_url(&target.address)?;
    let frame=tokio::time::timeout(std::time::Duration::from_secs(2),network::request(&base,&target.token,reqwest::Method::GET,"/v1/home-frame",None))
        .await.map_err(|_|"屏幕没有响应")?.map_err(|e|match e.as_str(){
            "服务返回 HTTP 409"=>"请在屏幕上返回卡片桌面".to_string(),
            "服务返回 HTTP 404"=>"请更新屏幕固件后使用实时预览".to_string(),
            _=>e,
        })?;
    if !frame["nodes"].is_array() || !frame["deckStart"].is_number() || !frame["width"].is_number() || !frame["height"].is_number(){return Err("屏幕未返回主页画面".into());}
    Ok(frame)
}
/// Inspect a saved service snapshot. Navigation is local to the caller:
/// unlike dispatch_card_event this does not persist state or run device actions.
#[tauri::command]
async fn preview_service(
    backend: State<'_, Backend>, id: String, width: u32, height: u32,
    theme: String, surface: String, view: Object, action: Option<String>, offsets: Option<Object>,
) -> Result<Value> {
    let state = backend.snapshot()?;
    let card = find_card(&state, &id)?;
    if !links::card(&id) || !card.builtin || !(64..=2048).contains(&width) || !(64..=2048).contains(&height)
        || !matches!(surface.as_str(), "preview" | "detail") || !matches!(theme.as_str(), "dark" | "light")
        || view.len()>16 || view.values().any(|v| !(v.is_null() || v.is_number() || v.is_string() && v.as_str().unwrap_or_default().len()<=192)) {
        return Err("无效的卡片预览".into());
    }
    let offsets=offsets.unwrap_or_default();
    if offsets.len()>32 || offsets.iter().any(|(k,v)|k.len()>48 || !k.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-') || !matches!(v.as_u64(),Some(0..=1_048_576))) {
        return Err("无效的滚动位置".into());
    }
    links::prime(&state,&id).await;
    let mut ctx = card_context(&state,card,view.clone(),width,height);
    ctx["scrollOffsets"]=json!(offsets);
    if let Some(value)=links::preview(&state,&id) {ctx["link"]=value;}
    ctx["surface"]=json!(surface);ctx["theme"]=json!(theme);
    ctx["focused"]=json!(surface=="detail");ctx["actionFocus"]=json!(-1);
    let script = card.source.as_deref().ok_or("卡片源码缺失")?;
    let event = match action {
        Some(a) => {
            if surface!="detail" || !links::view_action(&a) || !lua::render(script,ctx.clone(),None)?.0.actions.iter().any(|v|v.id==a) {
                return Err("请重新选择预览内容".into());
            }
            Some(CardEvent {kind:"action".into(),id:Some(a),delta:None})
        },
        None=>None,
    };
    let (scene,next)=lua::render(script,ctx,event.as_ref())?;
    Ok(json!({"scene":scene,"view":next.unwrap_or(view)}))
}
#[tauri::command]
async fn render_card_preview(
    backend: State<'_, Backend>,
    id: String,
    width: u32,
    height: u32,
    source: Option<String>,
    surface: Option<String>,
    theme: Option<String>,
    entering: Option<bool>,
    draft_settings: Option<Object>,
) -> Result<CardScene> {
    if draft_settings.is_none()&&entering==Some(true)&&source.is_none()&&surface.as_deref()==Some("detail")&&id!="pc-monitor"{
        let mut guard=backend.lock()?;
        let card=find_card(&guard.persisted.state,&id)?;
        if card.builtin {
            if let Some(tab)=card.settings.get("dscStart").and_then(Value::as_str).filter(|v|*v!="last"){
                let tab=tab.to_owned();
                if id=="weather" {weather::select_tab(&guard.persisted.state.device.id,&tab);}
                let page=guard.persisted.card_states.entry(id.clone()).or_default();
                if !page.contains_key("editor"){
                    page.insert("section".into(),json!(tab));
                    if id=="notes" {page.remove("selected");page.insert("listPage".into(),json!(1));}
                    if id=="printers"{page.remove("confirm");page.remove("cameraPlaying");}
                }
            }
        }
    }
    let state=backend.snapshot()?;
    let notes=if !state.demo_mode&&state.device.connected&&find_card(&state,&id)?.manifest.permissions.iter().any(|p|p=="notes.local"){
        Some(notes_commands::snapshot(&backend).await?)
    }else{None};
    if source.is_none(){links::prime(&state,&id).await;weather::refresh_preview(&state,&id).await;}
    preview_with_settings(&backend, &id, width, height, source, None, surface, notes, theme, draft_settings)
}
#[tauri::command]
async fn dispatch_card_event(
    backend: State<'_, Backend>,
    id: String,
    event: CardEvent,
) -> Result<CardScene> {
    let state = backend.snapshot()?;
    let notes=if !state.demo_mode&&state.device.connected&&find_card(&state,&id)?.manifest.permissions.iter().any(|p|p=="notes.local"){
        Some(notes_commands::snapshot(&backend).await?)
    }else{None};
    links::prime(&state,&id).await;
    weather::refresh_preview(&state,&id).await;
    preview(
        &backend,
        &id,
        state.device.width,
        state.device.height,
        None,
        Some(event),
        Some("detail".into()),
        notes,
        None,
    )
}
#[tauri::command]
fn inspect_card_package(backend: State<'_, Backend>, path: String) -> Result<Value> {
    let (manifest, source, sha256, bytes) = package::checked(Path::new(&path), None)?;
    let state = backend.snapshot()?;
    let current = state.cards.iter().find(|card| card.manifest.id == manifest.id);
    if store::BUILTINS.contains(&manifest.id.as_str()) || current.is_some_and(|card|card.builtin) {
        return Err("内置卡片不可覆盖，请使用不同的卡片 ID".into());
    }
    if current.is_none() && state.cards.len() >= 64 {return Err("最多安装 64 张卡片".into());}
    let (main,modules)=card_modules::split(&source);
    // The client rebuilds and compares this declarative design locally before drawing it.
    // No Lua program from an unconfirmed package is evaluated to obtain a preview.
    let design=if main.starts_with("-- DSC-STUDIO:1 ") && modules.len()==2
        && modules.contains_key("studio.layout") && modules.contains_key("studio.view") {
        Some(json!({"source":main,"modules":modules}))
    }else{None};
    Ok(json!({
        "manifest":manifest, "sha256":sha256, "bytes":bytes, "modules":modules.keys().collect::<Vec<_>>(),
        "studio":design,
        "installed":current.map(|c| &c.manifest), "revision":package::revision(current)?
    }))
}
#[tauri::command]
fn import_card_package(backend: State<'_, Backend>, path: String, sha256:String, expected_revision:String) -> Result<AppState> {
    let (manifest,source,_,_)=package::checked(Path::new(&path), Some(&sha256))?;
    install_reviewed(&backend,manifest,source,Some(&expected_revision))
}
#[tauri::command]
fn export_card_package(backend: State<'_, Backend>, id: String, path: String) -> Result<Value> {
    let state = backend.snapshot()?;
    let card = find_card(&state, &id)?;
    package::export(
        Path::new(&path),
        &card.manifest,
        card.source.as_deref().ok_or("卡片源码缺失")?,
    )?;
    Ok(json!({"path":path}))
}

async fn collect(backend: &Backend, data_dir: PathBuf, include_stocks: bool) -> Result<AppState> {
    let _guard = backend.refresh_gate.lock().await;
    let state = backend.snapshot()?;
    if state.demo_mode {
        return backend.view();
    }
    let mut data = state.data.clone();
    let quota_dir = data_dir.clone();
    let workspace =
        tauri::async_runtime::spawn_blocking(move || usage_native::refresh_native_usage(&data_dir))
            .await
            .map_err(|_| "本机用量任务失败".to_string())??;
    data.usage = workspace.summary;
    data.usage.quotas = usage_native::quotas::refresh_quotas(&quota_dir, &workspace.config.sources).await?;
    data.conversations.clear();
    if include_stocks {
        let key = if state.integrations.stock_provider == "alphavantage" {
            secrets::get("alphavantage")?
        } else {
            None
        };
        let mut stocks = vec![];
        for symbol in &state.integrations.stock_symbols {
            let previous = data.stocks.iter().find(|s| s.symbol == *symbol);
            let empty = StockQuote {
                symbol: symbol.clone(),
                name: symbol.clone(),
                currency: String::new(),
                price: None,
                change_percent: None,
                history: vec![],
                updated_at: None,
                freshness: "unconfigured".into(),
            };
            if let Some(key) = key.as_deref() {
                match network::stock(symbol, key, previous).await {
                    Ok(q) => stocks.push(q),
                    Err(_) => {
                        let mut q = previous.cloned().unwrap_or(empty);
                        q.freshness = if q.price.is_some() { "cached" } else { "error" }.into();
                        stocks.push(q);
                    }
                }
            } else {
                stocks.push(empty);
            }
        }
        data.stocks = stocks;
    }
    data.demo = None;
    data.received_at = Some(now());
    backend.change(|p| {
        if serde_json::to_value(&p.state.integrations).ok()
            != serde_json::to_value(&state.integrations).ok()
        {
            return Err("集成配置已变化，请重新刷新".into());
        }
        data.system = p.state.data.system.clone();
        data.audio = p.state.data.audio.clone();
        p.state.data = data;
        Ok(())
    })
}
#[tauri::command]
async fn refresh_data(
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
) -> Result<AppState> {
    collect(&backend, settings.data_dir.clone(), true).await
}
#[tauri::command]
async fn connect_device(
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
    address: String,
    token: String,
) -> Result<AppState> {
    let _guard = backend.device_gate.lock().await;
    let info = network::connect(&address, &token).await?;
    secrets::set(&network::token_name(&info.address), &token)?;
    connection::remember_connected(&settings.data_dir,&info,&token)?;
    device_sync::select_device(&backend,info)
}
#[tauri::command]
async fn sync_device(backend: State<'_, Backend>, settings_patch: Option<Value>) -> Result<Value> {
    let _guard = backend.device_gate.lock().await;
    let state = backend.snapshot()?;
    if state.demo_mode {
        return Err("演示模式不能同步到真实设备".into());
    }
    if let Some(patch) = settings_patch.filter(|p|p.as_object().is_some_and(|o|!o.is_empty())) {
        device_sync::save_patch(&backend, &state.device.id, &patch)?;
    }
    if !state.device.connected {return Err("修改已保存，设备重连后会自动同步".into())}
    let message = device_sync::sync_now_locked(&backend).await?;
    Ok(json!({"ok":true,"message":message}))
}
#[tauri::command]
async fn disconnect_device(backend: State<'_, Backend>, state: State<'_, StreamingState>) -> Result<AppState> {
    music::live::disconnect();
    device_hub::access::disconnect();
    let _guard = backend.device_gate.lock().await;
    streaming_task(&state, |m| { m.set_target(None)?; Ok(Value::Null) }).await?;
    connection::suppress_auto_reconnect();
    backend.change(|p| {
        p.state.device.connected = false;
        Ok(())
    })
}
#[tauri::command]
async fn set_demo_mode(backend: State<'_, Backend>, state: State<'_, StreamingState>, cloud: State<'_, printers::cloud::Cloud>, enabled: bool) -> Result<AppState> {
    let _guard = backend.device_gate.lock().await;
    if enabled { music::live::disconnect(); device_hub::access::disconnect(); streaming_task(&state, |m| { m.set_target(None)?; Ok(Value::Null) }).await?; }
    let result = backend.change(|p| {
        p.state.demo_mode = enabled;
        Ok(())
    })?;
    drop(_guard);
    if enabled { cloud.suspend().await; }
    Ok(result)
}
impl Persisted {
    fn persisted_cleanup(&mut self, removed: &[String]) {
        self.removed_card_ids.retain(|id| !removed.contains(id));
    }
}

#[tauri::command]
async fn discover_printers(discovery: State<'_, printers::discovery::DiscoveryManager>, scan_id: String, timeout_ms: Option<u64>) -> Result<printers::discovery::PrinterDiscoveryResult> {
    let timeout = timeout_ms.unwrap_or(6000);
    let cancel = discovery.begin(&scan_id, timeout)?;
    let id = scan_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || printers::discovery::scan(id, timeout, cancel)).await;
    discovery.finish(&scan_id);
    result.map_err(|_| "打印机扫描任务失败".to_string())
}
#[tauri::command]
fn cancel_printer_discovery(discovery: State<'_, printers::discovery::DiscoveryManager>, scan_id: String) -> bool {
    discovery.cancel(&scan_id)
}
#[tauri::command]
async fn get_printer_workspace(
    backend: State<'_,Backend>,
    printers: State<'_, printers::PrinterManager>,
) -> Result<printers::PrinterWorkspace> {
    let _guard=backend.device_gate.lock().await;
    printers::screen::list(&backend,&backend.snapshot()?,printers.view().await?).await
}
#[tauri::command]
async fn save_printer(
    backend: State<'_,Backend>,
    printers: State<'_, printers::PrinterManager>,
    profile: printers::PrinterProfile,
    secret: Option<String>,
    device_id: Option<String>,
) -> Result<printers::PrinterWorkspace> {
    let _guard=backend.device_gate.lock().await;
    let s=backend.snapshot()?;
    if printers::screen::physical_id(&profile.id).is_some()||(profile.id.is_empty()&&printers::screen::shared(&s)){
        printers::screen::target(&s,device_id.as_deref())?;
        printers::screen::save(&s,profile,secret).await?;
    }else{printers.save(profile,secret).await?;}
    printers::screen::list(&backend,&s,printers.view().await?).await
}
#[tauri::command]
async fn remove_printer(
    backend: State<'_,Backend>,
    printers: State<'_, printers::PrinterManager>,
    id: String,
    device_id: Option<String>,
) -> Result<printers::PrinterWorkspace> {
    let _guard=backend.device_gate.lock().await;
    let s=backend.snapshot()?;
    if let Some(raw)=printers::screen::physical_id(&id){
        printers::screen::target(&s,device_id.as_deref())?;
        printers::screen::submit(&s,json!({"type":"remove","printerId":raw})).await?;
    }else{printers.remove(&id).await?;}
    printers::screen::list(&backend,&s,printers.view().await?).await
}
#[tauri::command]
async fn refresh_printers(
    backend: State<'_,Backend>,
    printers: State<'_, printers::PrinterManager>,
    id: Option<String>,
    device_id: Option<String>,
) -> Result<printers::PrinterWorkspace> {
    let _guard=backend.device_gate.lock().await;
    let s=backend.snapshot()?;
    let raw=id.as_deref().and_then(printers::screen::physical_id);
    if raw.is_some()||(id.is_none()&&printers::screen::shared(&s)&&s.device.connected){
        printers::screen::target(&s,device_id.as_deref())?;
        printers::screen::submit(&s,json!({"type":"refresh","printerId":raw.unwrap_or("")})).await?;
    }
    if raw.is_none(){printers.refresh(id.as_deref()).await?;}
    printers::screen::list(&backend,&s,printers.view().await?).await
}
#[tauri::command]
async fn probe_printer_certificate(address: String) -> Result<printers::PrinterCertificate> {
    printers::certificate(address).await
}
#[tauri::command]
async fn printer_command(
    backend: State<'_,Backend>,
    printers: State<'_, printers::PrinterManager>,
    id: String,
    action: printers::PrinterAction,
    confirmed: Option<bool>,
    device_id: Option<String>,
    job_name: Option<String>,
) -> Result<printers::PrinterCommandResult> {
    if let Some(raw)=printers::screen::physical_id(&id){
        let _guard=backend.device_gate.lock().await;
        let s=backend.snapshot()?;
        printers::screen::target(&s,device_id.as_deref())?;
        return printers::screen::control(&s,raw,action,confirmed.unwrap_or(false),job_name).await
    }
    printers
        .command(&id, action, confirmed.unwrap_or(false))
        .await
}
#[tauri::command]
async fn get_printer_files(
    backend: State<'_,Backend>,
    printers: State<'_, printers::PrinterManager>,
    id: String,
) -> Result<printers::PrinterFiles> {
    if let Some(raw)=printers::screen::physical_id(&id){
        let _guard=backend.device_gate.lock().await;
        let s=backend.snapshot()?;
        let local=printers.view().await?;
        let list=printers::screen::list(&backend,&s,printers.view().await?).await?;
        if let Some(row)=list.printers.iter().find(|r|printers::screen::physical_id(&r.profile.id)==Some(raw)){
            if let Some(pc)=local.printers.iter().find(|p|printers::screen::same_machine(&p.profile,&row.profile)){
                return printers.files(&pc.profile.id).await
            }
        }
        return Ok(printers::PrinterFiles{supported:false,message:"这台打印机通过实体屏连接，当前提供打印状态与任务控制。".into(),files:vec![]})
    }
    printers.files(&id).await
}
fn display_target(state: &AppState) -> Result<()> {
    if state.demo_mode {
        return Err("演示模式不控制真实显示设备".into());
    }
    if !state.device.connected {
        return Err("设备未连接，无法读取或控制显示状态".into());
    }
    if !state
        .device
        .capabilities
        .iter()
        .any(|c| c == "display.idle-clock")
    {
        return Err("设备固件不支持待机时钟，请升级到0.2或更新版本".into());
    }
    Ok(())
}
#[tauri::command]
async fn card_wallpaper(backend:State<'_,Backend>,id:String,jpeg:Option<String>,digest:Option<String>)->Result<Value>{
    card_photo::command(&backend, &id, jpeg.as_deref(), digest.as_deref()).await
}
#[tauri::command]
async fn device_wallpaper(backend:State<'_,Backend>,device_id:String,jpeg:Option<String>)->Result<Value>{
    let _gate=backend.device_gate.lock().await;
    let state=backend.snapshot()?;
    if state.device.id!=device_id {return Err("设备已切换，请重试".into())}
    device_hub::wall_exchange(&state,jpeg.as_deref()).await
}
#[tauri::command]
async fn device_orientation(backend: State<'_, Backend>, device_id: String, patch: Option<Value>) -> Result<Value> {
    let _gate=backend.device_gate.lock().await;
    let state=backend.snapshot()?;
    if state.demo_mode || !state.device.connected || state.device.id!=device_id ||
        !state.device.capabilities.iter().any(|c| c=="display.orientation") {return Err("当前设备未连接或不支持自动旋转".into())}
    device_sync::call(&state,if patch.is_some(){reqwest::Method::PUT}else{reqwest::Method::GET},"/v1/orientation",patch).await
}
#[tauri::command]
async fn get_device_display(
    backend: State<'_, Backend>,
    device_id: Option<String>,
    device_address: Option<String>,
) -> Result<display::DisplayRuntimeState> {
    let _gate = backend.device_gate.lock().await;
    let state = backend.snapshot()?;
    display_target(&state)?;
    // A queued poll may outlive the screen selection that requested it.
    if device_id.as_ref().is_some_and(|id| id != &state.device.id)
        || device_address.as_ref().is_some_and(|addr| addr != &state.device.address)
    {
        return Err("设备已切换，请重试".into());
    }
    let reply = network::request(
        &network::device_url(&state.device.address)?,
        &token(&state)?,
        reqwest::Method::GET,
        "/v1/display",
        None,
    )
    .await?;
    serde_json::from_value(reply).map_err(|_| "设备显示状态协议不兼容".into())
}
#[tauri::command]
async fn set_device_display(
    backend: State<'_, Backend>,
    action: String,
) -> Result<display::DisplayRuntimeState> {
    if !["sleep", "wake", "off", "standby"].contains(&action.as_str()) {
        return Err("未知显示操作".into());
    }
    let _gate = backend.device_gate.lock().await;
    let state = backend.snapshot()?;
    display_target(&state)?;
    let reply = network::request(
        &network::device_url(&state.device.address)?,
        &token(&state)?,
        reqwest::Method::POST,
        "/v1/display",
        Some(json!({"action":action})),
    )
    .await?;
    serde_json::from_value(reply).map_err(|_| "设备显示状态协议不兼容".into())
}
#[tauri::command]
fn render_idle_preview(
    settings: DeviceSettings,
    width: u32,
    height: u32,
    at: Option<String>,
) -> Result<CardScene> {
    display::preview(&settings, width, height, at.as_deref())
}

struct DashboardManager(Mutex<dashboard::DashboardStore>);
#[tauri::command]
fn get_dashboard_workspace(manager: State<'_, DashboardManager>) -> Result<dashboard::Workspace> {
    Ok(manager.0.lock().map_err(|_| "仪表盘状态忙")?.view())
}
#[tauri::command]
fn save_dashboard_workspace(
    manager: State<'_, DashboardManager>,
    workspace: dashboard::Workspace,
    expected_revision: u64,
) -> Result<dashboard::Workspace> {
    manager
        .0
        .lock()
        .map_err(|_| "仪表盘状态忙")?
        .save(workspace, expected_revision)
}
#[tauri::command]
fn reset_dashboard_workspace(manager: State<'_, DashboardManager>) -> Result<dashboard::Workspace> {
    manager.0.lock().map_err(|_| "仪表盘状态忙")?.reset()
}
#[tauri::command]
fn import_dashboard(
    manager: State<'_, DashboardManager>,
    text: String,
    expected_revision: u64,
) -> Result<dashboard::Workspace> {
    manager
        .0
        .lock()
        .map_err(|_| "仪表盘状态忙")?
        .import(&text, expected_revision)
}
#[tauri::command]
fn export_dashboard_json(manager: State<'_, DashboardManager>, id: String) -> Result<String> {
    manager
        .0
        .lock()
        .map_err(|_| "仪表盘状态忙")?
        .export_json(&id)
}
#[tauri::command]
fn export_dashboard(
    manager: State<'_, DashboardManager>,
    id: String,
    path: String,
) -> Result<Value> {
    manager
        .0
        .lock()
        .map_err(|_| "仪表盘状态忙")?
        .export_file(&id, Path::new(&path))?;
    Ok(json!({"path":path}))
}
#[tauri::command]
async fn read_ccswitch_usage(backend: State<'_, Backend>) -> Result<Value> {
    let state = backend.snapshot()?;
    let path = PathBuf::from(&state.integrations.cc_switch_path);
    let tz = state.settings.time_zone;
    let previews = state.integrations.include_conversation_previews;
    if state.integrations.cc_switch_path.trim().is_empty() {
        return Err("请先设置兼容导入数据库路径".into());
    }
    let (usage, conversations) =
        tauri::async_runtime::spawn_blocking(move || usage::read(&path, &tz, previews))
            .await
            .map_err(|_| "兼容用量读取任务失败".to_string())??;
    Ok(json!({"usage":usage,"conversations":conversations}))
}
// Local inspection also works before pairing. Reuse the paired scan when fresh;
// otherwise a separate read-only tracker is active only while the tab is open.
#[tauri::command]
async fn agent_tasks(backend: State<'_, Backend>, settings: State<'_, app_settings::SettingsManager>) -> Result<Value> {
    use usage_native::tasks;
    let (id,demo)={let lock=backend.lock()?;let state=&lock.persisted.state;(state.device.id.clone(),state.demo_mode)};
    if demo {return Ok(serde_json::json!({"status":"demo","items":[],"sources":[]}));}
    if let Some(snapshot)=tasks::preview(&id).filter(|v|v["age"].as_u64().is_some_and(|s|s<6)) {return Ok(snapshot);}
    let titles=id.is_empty()||device_hub::task_titles(&backend,&id)?;
    let dir=settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        static TRACK:std::sync::OnceLock<Mutex<tasks::Tracker>>=std::sync::OnceLock::new();
        TRACK.get_or_init(Default::default).lock().map(|mut t| t.poll(&dir,titles,false).board).map_err(|_|"任务检测暂不可用".to_owned())
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn get_usage_workspace(
    settings: State<'_, app_settings::SettingsManager>,
) -> Result<usage_native::UsageWorkspace> {
    let dir = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || usage_native::get_usage_workspace(&dir))
        .await
        .map_err(|_| "用量读取任务失败".to_string())?
}
#[tauri::command]
async fn save_usage_config(
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
    config: usage_native::UsageConfig,
) -> Result<usage_native::UsageWorkspace> {
    let _gate = backend.refresh_gate.lock().await;
    let dir = settings.data_dir.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || {
            let mut result=usage_native::save_usage_config(&dir, config)?;
            result.summary.quotas=usage_native::quotas::read_quotas(&dir,&result.config.sources);
            Ok::<_,String>(result)
        })
            .await
            .map_err(|_| "用量保存任务失败".to_string())??;
    backend.change(|p| {
        p.state.data.usage = result.summary.clone();
        Ok(())
    })?;
    Ok(result)
}
#[tauri::command]
async fn visible_usage_rate(backend: State<'_, Backend>, settings: State<'_, app_settings::SettingsManager>) -> Result<Option<UsageRate>> {
    let prefs = settings.preferences();
    if !prefs.collection_enabled || backend.lock()?.persisted.state.demo_mode { return Ok(None); }
    // The page can open during the scheduled scan. Reuse its result instead
    // of losing the next refresh period to a busy gate.
    let Ok(_gate) = tokio::time::timeout(std::time::Duration::from_secs(3), backend.refresh_gate.lock()).await else { return Ok(None); };
    if !settings.preferences().collection_enabled || backend.lock()?.persisted.state.demo_mode { return Ok(None); }
    let dir = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || usage_native::visible_rate(&dir))
        .await.map_err(|_| "本机速率采集任务失败".to_string())?
}
#[tauri::command]
async fn refresh_native_usage(
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
) -> Result<usage_native::UsageWorkspace> {
    let _gate = backend.refresh_gate.lock().await;
    let dir = settings.data_dir.clone();
    let result =
        tauri::async_runtime::spawn_blocking(move || {
            let mut result=usage_native::refresh_native_usage(&dir)?;
            result.summary.quotas=usage_native::quotas::read_quotas(&dir,&result.config.sources);
            Ok::<_,String>(result)
        })
            .await
            .map_err(|_| "用量采集任务失败".to_string())??;
    backend.change(|p| {
        p.state.data.usage = result.summary.clone();
        Ok(())
    })?;
    Ok(result)
}
#[tauri::command]
async fn query_usage(
    settings: State<'_, app_settings::SettingsManager>,
    filter: usage_native::UsageFilter,
) -> Result<usage_native::UsageQuery> {
    let dir = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || usage_native::query_usage(&dir, filter))
        .await
        .map_err(|_| "用量查询任务失败".to_string())?
}
#[tauri::command]
async fn get_quota_workspace(settings: State<'_, app_settings::SettingsManager>) -> Result<usage_native::quotas::QuotaWorkspace> {
    let dir=settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move|| {
        let sources=usage_native::configured_sources(&dir)?;
        usage_native::quotas::get_quota_workspace(&dir,&sources)
    }).await.map_err(|_|"额度读取任务失败".to_string())?
}
#[tauri::command]
async fn save_quota_config(settings: State<'_, app_settings::SettingsManager>,config: usage_native::quotas::QuotaConfig) -> Result<usage_native::quotas::QuotaWorkspace> {
    let dir=settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move|| {
        usage_native::quotas::save_quota_config(&dir,config)?;
        usage_native::quotas::get_quota_workspace(&dir,&usage_native::configured_sources(&dir)?)
    }).await.map_err(|_|"额度配置保存失败".to_string())?
}
#[tauri::command]
async fn set_quota_credential(settings: State<'_, app_settings::SettingsManager>,provider:String,token:String) -> Result<usage_native::quotas::QuotaWorkspace> {
    let dir=settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move|| {
        usage_native::quotas::set_quota_credential(&dir,&provider,&token)?;
        usage_native::quotas::get_quota_workspace(&dir,&usage_native::configured_sources(&dir)?)
    }).await.map_err(|_|"额度凭据保存失败".to_string())?
}
#[tauri::command]
async fn refresh_quotas(backend: State<'_, Backend>,settings: State<'_, app_settings::SettingsManager>) -> Result<usage_native::quotas::QuotaWorkspace> {
    let _gate=backend.refresh_gate.lock().await;
    let dir=settings.data_dir.clone();
    let source_dir=dir.clone();
    let sources=tauri::async_runtime::spawn_blocking(move||usage_native::configured_sources(&source_dir)).await.map_err(|_|"额度来源读取失败".to_string())??;
    let quotas=usage_native::quotas::refresh_quotas(&dir,&sources).await?;
    backend.change(|p|{p.state.data.usage.quotas=quotas.clone();Ok(())})?;
    Ok(usage_native::quotas::QuotaWorkspace{config:usage_native::quotas::get_quota_config(&dir)?,quotas})
}
#[tauri::command]
fn get_application_settings(
    app: tauri::AppHandle,
    manager: State<'_, app_settings::SettingsManager>,
) -> app_settings::ApplicationSettings {
    manager.status(&app)
}
#[tauri::command]
fn save_application_settings(
    app: tauri::AppHandle,
    manager: State<'_, app_settings::SettingsManager>,
    preferences: app_settings::ApplicationPreferences,
) -> Result<app_settings::ApplicationSettings> {
    let previous = manager.preferences().updates;
    let saved = manager.save(&app, preferences)?;
    desktop_update::changed(&app, previous);
    Ok(saved)
}
fn audio_target(state: &AppState) -> Result<()> {
    if !state.device.connected || state.demo_mode {
        return Err("请连接真实开发板后设置板载麦克风".into());
    }
    if !state
        .device
        .capabilities
        .iter()
        .any(|c| c == "audio.capture-config")
    {
        return Err("设备运行时不支持麦克风配置，请更新到 0.3.0".into());
    }
    Ok(())
}
#[tauri::command]
async fn get_board_audio(backend: State<'_, Backend>) -> Result<Value> {
    let _gate = backend.device_gate.lock().await;
    let state = backend.snapshot()?;
    audio_target(&state)?;
    network::request(
        &network::device_url(&state.device.address)?,
        &token(&state)?,
        reqwest::Method::GET,
        "/v1/audio",
        None,
    )
    .await
}
#[tauri::command]
async fn save_board_audio(backend: State<'_, Backend>, config: Value) -> Result<Value> {
    let _gate = backend.device_gate.lock().await;
    let state = backend.snapshot()?;
    audio_target(&state)?;
    network::request(
        &network::device_url(&state.device.address)?,
        &token(&state)?,
        reqwest::Method::PUT,
        "/v1/audio",
        Some(config),
    )
    .await
}

fn initialize_native_summary(store: &mut store::Store, data_dir: &Path) -> Result<()> {
    // Open the window from the last validated aggregate. Rebuilding several
    // historical windows from a large index belongs to the background collector.
    if store.persisted.state.data.usage.source == "t113-native"
        && store.persisted.state.data.usage.collected_at.is_some()
    {
        store.persisted.state.data.usage.freshness = "cached".into();
        store.persisted.state.data.conversations.clear();
        return Ok(());
    }
    let cached = usage_native::get_usage_workspace(data_dir)?;
    store.persisted.state.data.usage = cached.summary;
    store.persisted.state.data.conversations.clear();
    Ok(())
}

#[tauri::command]
async fn get_extension_stamp(settings: State<'_, app_settings::SettingsManager>) -> Result<String> {
    let root = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || extensions::workspace_stamp(&root))
        .await.map_err(|_| "扩展更新检查失败".to_string())?
}
#[tauri::command]
async fn get_extension_workspace(
    settings: State<'_, app_settings::SettingsManager>,
) -> Result<extensions::ExtensionWorkspace> {
    let root = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || extensions::get_workspace(&root))
        .await
        .map_err(|_| "扩展读取任务失败".to_string())?
}
#[tauri::command]
fn get_extension_capabilities() -> extensions::ExtensionCapabilities {
    extensions::capabilities()
}
#[tauri::command]
fn get_extension_template(
    kind: extensions::ExtensionKind,
    id: String,
    name: String,
) -> Result<extensions::ExtensionPackage> {
    extensions::template(kind, &id, &name)
}
#[tauri::command]
async fn get_extension_history(
    settings: State<'_, app_settings::SettingsManager>,
    id: String,
) -> Result<extensions::ExtensionHistory> {
    let root = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || extensions::get_history(&root, &id))
        .await
        .map_err(|_| "扩展历史读取任务失败".to_string())?
}
#[tauri::command]
async fn restore_extension(
    settings: State<'_, app_settings::SettingsManager>,
    id: String,
    snapshot_id: String,
    expected_revision: u64,
) -> Result<extensions::ExtensionWorkspace> {
    let root = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        extensions::restore_extension(
            &root,
            &id,
            &snapshot_id,
            expected_revision,
            extensions::Origin::Desktop,
        )
    })
    .await
    .map_err(|_| "扩展恢复任务失败".to_string())?
}
#[tauri::command]
async fn export_extension(
    settings: State<'_, app_settings::SettingsManager>,
    id: String,
    path: String,
    expected_revision: u64,
) -> Result<()> {
    let root = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        extension_export::export_file(&root, &id, Path::new(&path), expected_revision)
    })
    .await
    .map_err(|_| "扩展导出任务失败".to_string())?
}
#[tauri::command]
async fn validate_extension(
    extension: extensions::ExtensionPackage,
) -> Result<extensions::ExtensionValidation> {
    tauri::async_runtime::spawn_blocking(move || extensions::validate_extension(&extension))
        .await
        .map_err(|_| "扩展校验任务失败".into())
}
#[tauri::command]
async fn preview_extension(
    extension: extensions::ExtensionPackage,
    theme: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<extensions::ExtensionPreview> {
    tauri::async_runtime::spawn_blocking(move || {
        extensions::preview_extension(&extension, theme.as_deref(), width, height)
    })
    .await
    .map_err(|_| "扩展预览任务失败".to_string())?
}
#[tauri::command]
async fn save_extension(
    settings: State<'_, app_settings::SettingsManager>,
    extension: extensions::ExtensionPackage,
    expected_revision: u64,
) -> Result<extensions::ExtensionWorkspace> {
    let root = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        extensions::save_extension(
            &root,
            &extension,
            expected_revision,
            extensions::Origin::Desktop,
        )
    })
    .await
    .map_err(|_| "扩展保存任务失败".to_string())?
}
#[tauri::command]
async fn set_extension_enabled(
    settings: State<'_, app_settings::SettingsManager>,
    id: String,
    enabled: bool,
    expected_revision: u64,
) -> Result<extensions::ExtensionWorkspace> {
    let root = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        extensions::set_enabled(&root, &id, enabled, expected_revision)
    })
    .await
    .map_err(|_| "扩展启用任务失败".to_string())?
}
#[tauri::command]
async fn remove_extension(
    settings: State<'_, app_settings::SettingsManager>,
    id: String,
    expected_revision: u64,
) -> Result<extensions::ExtensionWorkspace> {
    let root = settings.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        extensions::remove_extension(&root, &id, expected_revision)
    })
    .await
    .map_err(|_| "扩展删除任务失败".to_string())?
}
fn mcp_connection_info(
    executable: &Path,
    override_path: Option<&Path>,
    testing: bool,
    base: &Path,
) -> Result<Value> {
    let executable = executable.to_string_lossy().into_owned();
    let mut server = json!({"command":executable,"args":["--mcp"]});
    if let Some(path) = override_path {
        let resolved = data_root::normalize(path, base)?
            .to_string_lossy()
            .into_owned();
        let mut env = json!({"DSC_DATA_DIR":resolved});
        if testing {
            env["T113_DESK_TEST_MODE"] = json!("1");
        }
        server["env"] = env;
    }
    Ok(
        json!({"name":"DSC","transport":"stdio","protocolVersion":mcp::PROTOCOL_VERSION,"executable":executable,"args":["--mcp"],"clientConfig":{"mcpServers":{"dsc":server}}}),
    )
}
#[tauri::command]
fn get_mcp_connection_info() -> Result<Value> {
    mcp_connection_info(
        &data_root::launch_executable()?,
        data_root::override_dir().as_deref(),
        std::env::var("T113_DESK_TEST_MODE").as_deref() == Ok("1"),
        &std::env::current_dir().map_err(|e| e.to_string())?,
    )
}
pub fn run_mcp() -> Result<()> {
    mcp::run_stdio(&resolve_data_dir()?)
}

pub fn resolve_data_dir() -> Result<PathBuf> {
    data_root::root()
}

pub fn run() {
    let mut context = tauri::generate_context!();
    if let Some(path) = data_root::override_dir() {
        let hash = app_settings::namespace_hash(Path::new(&path));
        context.config_mut().identifier = format!("io.t113.desk.test.{}", &hash[..16]);
    }
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if device_hub::access::helper_args(app, &args) { return; }
            if args.iter().any(|a| a == "--show") || !args.iter().any(|a| a == "--background") {
                let _ = tray::show(app);
            }
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name(app_settings::autostart_name())
                .arg("--background")
                .build(),
        )
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::ThemeChanged(theme) = event {
                if let Some(manager) = window.app_handle().try_state::<theme::ThemeManager>() {
                    manager.system_changed(window.app_handle(), *theme);
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window
                    .app_handle()
                    .try_state::<app_settings::SettingsManager>()
                    .is_some_and(|s| s.preferences().close_to_tray)
                    && window.app_handle().tray_by_id("main-tray").is_some()
                {
                    api.prevent_close();
                    let _ = tray::hide(window.app_handle());
                }
            }
        })
        .plugin(tauri_plugin_dialog::init());
    // The plugin deserializes its configuration during setup. A manual-update
    // build has no keys or endpoints and must never initialize it with null.
    let builder = if desktop_update::has_signing_key(context.config()) {
        builder.plugin(tauri_plugin_updater::Builder::new().build())
    } else {
        builder
    };
    builder.setup(|app| {
            // The single-instance plugin already forwarded this to a running tray if one exists.
            // A notification command alone must never start the app or queue a stale alert.
            if std::env::args_os().nth(2).as_deref() == Some(std::ffi::OsStr::new("--dsc-notice")) {
                app.handle().exit(1);
                return Ok(());
            }
            let data_dir = resolve_data_dir().map_err(std::io::Error::other)?;
            app.manage(ShutdownState::default());
            let dev_cards = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../cards");
            let cards = if cfg!(debug_assertions) && dev_cards.is_dir() {
                dev_cards
            } else {
                app.path()
                    .resolve("cards", tauri::path::BaseDirectory::Resource)?
            };
            if store::BUILTINS.iter().any(|id| {
                !cards.join(id).join("card.lua").is_file()
                    || !cards.join(id).join("manifest.json").is_file()
            }) {
                return Err(std::io::Error::other("内置卡片资源缺失，请重新安装完整应用").into());
            }
            let mut store = store::Store::open(&data_dir, &cards).map_err(std::io::Error::other)?;
            initialize_native_summary(&mut store, &data_dir).map_err(std::io::Error::other)?;
            app.manage(DashboardManager(Mutex::new(
                dashboard::DashboardStore::open(&data_dir).map_err(std::io::Error::other)?,
            )));
            app.manage(
                app_settings::SettingsManager::open(&data_dir).map_err(std::io::Error::other)?,
            );
            app.state::<app_settings::SettingsManager>().initialize_startup(app.handle());
            app.manage(theme::ThemeManager::open(&data_dir));
            app.manage(
                companion::CompanionManager::open(&data_dir).map_err(std::io::Error::other)?,
            );
            let dev_component = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/streaming/runtime");
            let component_dir = if cfg!(debug_assertions) && dev_component.is_dir() {
                dev_component
            } else {
                app.path().resolve("streaming", tauri::path::BaseDirectory::Resource)?
            };
            app.manage(StreamingState(std::sync::Arc::new(Mutex::new(
                streaming::StreamingManager::open(&data_dir, &component_dir).map_err(std::io::Error::other)?,
            ))));
            if let Err(e) = tray::init(app.handle()) { eprintln!("无法创建系统托盘：{e}"); }
            app.manage(printers::discovery::DiscoveryManager::default());
            app.manage(printers::cloud::Cloud::default());
            app.manage(printers::PrinterManager::open(&data_dir).map_err(std::io::Error::other)?);
            app.manage(music::Relay::default());
            app.manage(Backend {
                store: Mutex::new(store),
                refresh_gate: tokio::sync::Mutex::new(()),
                device_gate: tokio::sync::Mutex::new(()),
            });
            desktop_update::start(app.handle());
            links::desktop::start(app.handle());
            let connection_handle=app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut clock = connection::RecoveryClock::default();
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    if connection_handle.state::<ShutdownState>().requested.load(std::sync::atomic::Ordering::SeqCst){break;}
                    let root=connection_handle.state::<app_settings::SettingsManager>().data_dir.clone();
                    let backend=connection_handle.state::<Backend>();
                    let _=connection::auto_reconnect(&backend,&root,&mut clock).await;
                }
            });
            let sync_handle=app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    if sync_handle.state::<ShutdownState>().requested.load(std::sync::atomic::Ordering::SeqCst){break;}
                    let backend=sync_handle.state::<Backend>();
                    if let Ok(_guard)=backend.device_gate.try_lock() {
                        let warning = match device_sync::exchange_locked(&backend).await {
                            Ok(device_sync::SyncProtocol::Current) => None,
                            Ok(device_sync::SyncProtocol::Legacy) => Some("当前设备支持手动发送配置，升级后可自动双向同步".into()),
                            Err(error) => Some(error),
                        };
                        if let Ok(mut store)=backend.lock(){store.persisted.state.sync_warning=warning;}
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                }
            });
            let preferences = app.state::<app_settings::SettingsManager>().preferences();
            let stream_handle=app.handle().clone();
            tauri::async_runtime::spawn(async move {
                // Keep one authenticated poll loop for both tasks; no queued catch-up sends.
                let mut delay=std::time::Duration::from_secs(2);
                let mut next_rate=std::time::Instant::now();
                let mut hub=device_hub::Relay::default();
                loop {
                    tokio::time::sleep(delay).await;
                    let started=std::time::Instant::now();
                    delay=std::time::Duration::from_secs(2);
                    if stream_handle.state::<ShutdownState>().requested.load(std::sync::atomic::Ordering::SeqCst){break;}
                    let backend=stream_handle.state::<Backend>();
                    let Ok(_guard)=backend.device_gate.try_lock() else{continue};
                    let Ok((target,offline))=monitor_selection(&backend) else{continue};
                    let mut mode=None;let mut secondary=Value::Null;let mut usb_connected=None;
                    let mut lcd=Value::Null;
                    if let Some(target)=target.as_ref(){
                        if let Ok(base)=network::device_url(&target.address){
                            if let Ok(status)=network::request(&base,&target.token,reqwest::Method::GET,"/v1/system",None).await{
                                if status["deviceId"]==target.device_id{
                                    mode=status["mode"].as_str().map(str::to_string);secondary=status["secondaryDisplay"].clone();
                                    usb_connected=status["system"]["usbConnected"].as_bool();
                                    if let Some(lane)=hub.tick(&stream_handle,&backend,target,&status).await{mode=Some(lane);}

                                    let system=&status["system"];
                                    lcd=serde_json::json!({
                                        "hz":system["refreshHz"].as_f64(),
                                        "fault":system["lcdOutputFault"].as_bool(),
                                        "errors":system["lcdErrorDelta"].as_u64(),
                                        "interrupts":system["lcdIrqDelta"].as_u64(),
                                        "attempts":system["lcdRecoveryAttempts"].as_u64(),
                                        "recovered":system["lcdLastRecoveryOk"].as_bool()
                                    });
                                    // Send only aggregate second buckets while the physical rate tile is visible.
                                    // Never hold the display control gate during log collection.
                                    if status["usageRateVisible"]==true && std::time::Instant::now()>=next_rate {
                                        next_rate=std::time::Instant::now()+std::time::Duration::from_secs(15);
                                        let handle=stream_handle.clone();
                                        let id=target.device_id.clone();
                                        tauri::async_runtime::spawn(async move {
                                            let backend=handle.state::<Backend>();
                                            let Ok(Some(rate))=visible_usage_rate(handle.state::<Backend>(),handle.state::<app_settings::SettingsManager>()).await else {return};
                                            let Ok(_guard)=backend.device_gate.try_lock() else {return};
                                            let Ok(state)=backend.snapshot() else {return};
                                            if state.device.connected && !state.demo_mode && state.device.id==id {
                                                let _=tokio::time::timeout(std::time::Duration::from_millis(1000),
                                                    device_sync::call(&state,reqwest::Method::PUT,"/v1/usage-rate",Some(json!(rate)))).await;
                                            }
                                        });
                                    }
                                    if (status["musicRemote"]==true || status["musicMetadata"]==true) && mode.as_deref()==Some("cards") {
                                        music::start(stream_handle.clone(), target.clone());
                                    }
                                    if status["computerMonitor"]==true && mode.as_deref()==Some("cards") && status["computerIdle"]!=true {
                                        let protocol=if status["computerSensors"]==true {3} else if status["computerMetricsVersion"].as_u64().unwrap_or(1)>=2 {2} else {1};
                                        if protocol>=2 && status["computerVisible"]==true {
                                            delay=std::time::Duration::from_secs(1);
                                        }
                                        let _=tokio::time::timeout(std::time::Duration::from_millis(650),network::request(&base,&target.token,reqwest::Method::PUT,"/v1/computer",Some(computer::snapshot(protocol)))).await;
                                    }
                                }
                            }
                        }
                    }
                    let state=stream_handle.state::<StreamingState>();
                    let _=streaming_task(&state,move|m|{
                        let online = target.is_some();
                        m.monitor_target(target,offline)?;
                        m.set_panel_metrics(lcd);
                        if !online { return Ok(Value::Null); }
                        m.follow_device(mode.as_deref(),&secondary,usb_connected)?;
                        m.prepare_usb_link(mode.as_deref(),usb_connected)?;
                        Ok(Value::Null)
                    }).await;
                    delay=delay.saturating_sub(started.elapsed()).max(std::time::Duration::from_millis(250));
                }
            });
            let args: Vec<_> = std::env::args().collect();
            if args.iter().any(|a| a == "--show")
                || app.tray_by_id("main-tray").is_none()
                || (!preferences.start_hidden && !args.iter().any(|a| a == "--background"))
            {
                tray::show(app.handle()).map_err(std::io::Error::other)?;
            }
            let printer_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let preferences = printer_handle
                        .state::<app_settings::SettingsManager>()
                        .preferences();
                    tokio::time::sleep(std::time::Duration::from_secs(
                        if preferences.low_power_mode { 15 } else { 5 },
                    ))
                    .await;
                    if !printer_handle
                        .state::<app_settings::SettingsManager>()
                        .preferences()
                        .collection_enabled
                    {
                        continue;
                    }
                    printer_handle
                        .state::<printers::PrinterManager>()
                        .tick()
                        .await;
                }
            });
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut initial = true;
                loop {
                    let preferences = handle
                        .state::<app_settings::SettingsManager>()
                        .preferences();
                    let interval = preferences
                        .background_refresh_seconds
                        .max(if preferences.low_power_mode { 120 } else { 30 });
                    tokio::time::sleep(std::time::Duration::from_secs(if initial {
                        2
                    } else {
                        interval as u64
                    }))
                    .await;
                    initial = false;
                    if !handle
                        .state::<app_settings::SettingsManager>()
                        .preferences()
                        .collection_enabled
                    {
                        continue;
                    }
                    let backend = handle.state::<Backend>();
                    let configured = backend.snapshot().map(|s| !s.demo_mode).unwrap_or(false);
                    if configured {
                        let data_dir = handle
                            .state::<app_settings::SettingsManager>()
                            .data_dir
                            .clone();
                        let _ = collect(&backend, data_dir.clone(), false).await;
                        // Historical catch-up is local only. Do not poll quota providers
                        // or hold the device gate while decoding a long session.
                        let mut low_power = preferences.low_power_mode;
                        for _ in 0..24 {
                            if !usage_native::catchup_pending(&data_dir) {
                                break;
                            }
                            let delay = if low_power { 3000 } else { 450 };
                            tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                            let prefs = handle.state::<app_settings::SettingsManager>().preferences();
                            low_power = prefs.low_power_mode;
                            if !prefs.collection_enabled
                                || handle.state::<ShutdownState>().requested.load(std::sync::atomic::Ordering::SeqCst)
                            {
                                break;
                            }
                            let Ok(_gate) = backend.refresh_gate.try_lock() else { break };
                            let dir = data_dir.clone();
                            let Ok(Ok(mut w)) = tauri::async_runtime::spawn_blocking(move || {
                                usage_native::refresh_native_usage(&dir)
                            }).await else { break };
                            let _ = backend.change(|p| {
                                w.summary.quotas = p.state.data.usage.quotas.clone();
                                p.state.data.usage = w.summary;
                                Ok(())
                            });
                        }
                        let _device = backend.device_gate.lock().await;
                        if let Ok(state) = backend.snapshot() {
                            if state.device.connected && !state.demo_mode {
                                if let Ok(pairing) = token(&state) {
                                    match network::sync_data(&state, &pairing).await {
                                        Ok(()) => {
                                            let _ = backend.change(|p| {
                                                p.state.device.last_seen_at = Some(now());
                                                Ok(())
                                            });
                                        }
                                        Err(_) => {
                                            let _ = backend.change(|p| {
                                                p.state.device.connected = false;
                                                Ok(())
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            device_hub::desk_hub,
            device_hub::access::hub_permission,
            device_hub::access::hub_helper_command,
            connection::get_connection_workspace,
            connection::save_connection_preferences,
            connection::discover_devices,
            connection::inspect_direct_device,
            connection::request_device_pairing,
            connection::pair_device,
            connection::reconnect_device,
            weather::device_weather,
            console::get_device_console_status,
            console::open_device_terminal,
            console::read_device_terminal,
            console::write_device_terminal,
            console::resize_device_terminal,
            console::close_device_terminal,
            ai_commands::get_ai_integration_workspace,
            ai_commands::validate_ai_skill,
            ai_commands::import_ai_skill,
            ai_commands::read_ai_skill,
            ai_commands::save_ai_skill,
            ai_commands::set_ai_skill_enabled,
            ai_commands::remove_ai_skill,
            ai_commands::export_ai_skill_template,
            ai_commands::export_ai_mcp_config,
            firmware_commands::get_firmware_workspace,
            firmware_commands::inspect_firmware_package,
            firmware_commands::import_firmware_package,
            firmware_commands::export_firmware_package,
            firmware_commands::save_firmware_source,
            firmware_commands::check_firmware_cloud,
            firmware_commands::download_firmware,
            firmware_commands::get_device_firmware_status,
            firmware_commands::stage_device_firmware,
            firmware_commands::get_device_firmware_job,
            firmware_commands::activate_device_firmware,
            companion::get_companion_workspace,
            companion::save_companion_config,
            companion::set_companion_secret,
            companion::sync_companion_config,
            companion::refresh_companion,
            companion::send_companion_message,
            companion::cancel_companion_message,
            companion::clear_companion_history,
            companion::get_companion_memory,
            companion::clear_companion_memory,
            links::github_identity,
            links::saved_home_entities,
            links::home_entities,
            links::card_services,
            music::music_authorize,
            music::music_local,
            music::music_levels,
            music::live::music_capture_access,
            music::live::music_output,
            music::live::music_bands,
            music::live::music_speaker,
            music::live::music_transport,
            music::music_lyrics,
            music::lyrics::music_track_lyrics,
            music::lyrics::music_queue_lyrics,
            music::lyrics::music_auto_lyrics,
            get_streaming_workspace,
            streaming_auto_ready,
            save_streaming_config,
            apply_streaming_config,
            start_streaming,
            stop_streaming,
            refresh_streaming_status,
            request_streaming_input_access,
            set_streaming_option,
            setup_streaming_display,
            get_extension_workspace,
            get_extension_stamp,
            get_extension_capabilities,
            get_extension_template,
            get_extension_history,
            restore_extension,
            export_extension,
            validate_extension,
            preview_extension,
            save_extension,
            set_extension_enabled,
            remove_extension,
            get_mcp_connection_info,
            theme::get_appearance,
            theme::save_appearance,
            theme::appearance_ready,
            get_dashboard_workspace,
            save_dashboard_workspace,
            reset_dashboard_workspace,
            import_dashboard,
            export_dashboard,
            export_dashboard_json,
            read_ccswitch_usage,
            get_usage_workspace,
            agent_tasks,
            save_usage_config,
            refresh_native_usage,
            visible_usage_rate,
            get_quota_workspace,
            save_quota_config,
            set_quota_credential,
            refresh_quotas,
            query_usage,
            desktop_update::desktop_update_status,
            desktop_update::check_desktop_update,
            desktop_update::install_desktop_update,
            desktop_update::open_desktop_releases,
            get_application_settings,
            save_application_settings,
            get_board_audio,
            save_board_audio,
            discover_printers,
            printers::cloud::bambu_cloud,
            printers::cloud::bambu_light,
            printers::cloud::open_bambu_control,
            cancel_printer_discovery,
            get_printer_workspace,
            save_printer,
            remove_printer,
            refresh_printers,
            probe_printer_certificate,
            printer_command,
            get_printer_files,
            get_device_display,
            device_wallpaper,
            card_wallpaper,
            device_orientation,
            clock_commands::device_clock_state,
            notes_commands::device_notes_state,
            notes_commands::device_notes_action,
            clock_commands::device_clock_action,
            clock_commands::device_clock_sync_time,
            clock_sounds::device_clock_sounds,
            clock_sounds::clock_sound_import,
            clock_sounds::device_clock_sound_delete,
            clock_sounds::device_clock_sound_preview,
            clock_sounds::device_clock_sound_preview_stop,
            clock_commands::device_system_state,
            clock_commands::device_diagnostics,
            phone_cast::phone_cast,
            set_device_display,
            render_idle_preview,
            get_app_state,
            save_settings,
            save_device_patch,
            save_integrations,
            set_integration_secret,
            get_integration_status,
            set_card_enabled,
            save_card_settings,
            get_card_source,
            card_versions::card_version_info,
            card_versions::card_device_metrics,
            card_versions::apply_card_version,
            card_versions::export_card_version,
            card_versions::forget_card_version,
            save_custom_card,
            remove_custom_card,
            get_home_frame,
            render_card_preview,
            preview_service,
            dispatch_card_event,
            inspect_card_package,
            import_card_package,
            export_card_package,
            refresh_data,
            connect_device,
            sync_device,
            disconnect_device,
            set_demo_mode
        ])
        .build(context)
        .expect("DSC runtime initialization failed")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if matches!(&event, tauri::RunEvent::Reopen { .. }) { let _ = tray::show(app); }
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                use std::sync::atomic::Ordering;
                if let (Some(shutdown), Some(streaming)) = (
                    app.try_state::<ShutdownState>(),
                    app.try_state::<StreamingState>(),
                ) {
                    if !shutdown.complete.load(Ordering::SeqCst) {
                        api.prevent_exit();
                        if !shutdown.requested.swap(true, Ordering::SeqCst) {
                            let handle = app.clone();
                            let manager = streaming.0.clone();
                            tauri::async_runtime::spawn_blocking(move || {
                                if let Ok(mut manager) = manager.lock() {
                                    if let Err(error) = manager.stop() {
                                        eprintln!("停止本次副屏会话：{error}");
                                    }
                                }
                                handle
                                    .state::<ShutdownState>()
                                    .complete
                                    .store(true, Ordering::SeqCst);
                                handle.exit(code.unwrap_or(0));
                            });
                        }
                    }
                }
            }
        });
}

#[cfg(test)]
mod install_tests {
    use super::*;
    #[test]
    fn mcp_config_without_override_has_no_environment() {
        let base = std::env::current_dir().unwrap();
        let info = mcp_connection_info(&base.join("dsc.exe"), None, true, &base).unwrap();
        assert!(info["clientConfig"]["mcpServers"]["dsc"]
            .get("env")
            .is_none());
    }
    #[test]
    fn mcp_config_resolves_override_and_exports_only_whitelisted_environment() {
        let dir = tempfile::tempdir().unwrap();
        let info = mcp_connection_info(
            &dir.path().join("dsc.exe"),
            Some(Path::new("profiles/../selected")),
            true,
            dir.path(),
        )
        .unwrap();
        let env = info["clientConfig"]["mcpServers"]["dsc"]["env"]
            .as_object()
            .unwrap();
        assert_eq!(env.len(), 2);
        assert_eq!(env["T113_DESK_TEST_MODE"], "1");
        let resolved = Path::new(env["DSC_DATA_DIR"].as_str().unwrap());
        assert!(resolved.is_absolute());
        assert_eq!(resolved, dir.path().join("selected"));
        let production = mcp_connection_info(
            &dir.path().join("dsc.exe"),
            Some(dir.path()),
            false,
            dir.path(),
        )
        .unwrap();
        assert_eq!(
            production["clientConfig"]["mcpServers"]["dsc"]["env"]
                .as_object()
                .unwrap()
                .len(),
            1
        );
    }
    #[test]
    fn native_startup_does_not_relabel_legacy_or_scan_logs() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../");
        let dir = tempfile::tempdir().unwrap();
        let mut store = store::Store::open(dir.path(), &root.join("cards")).unwrap();
        store.persisted.state.data.usage.source = "ccswitch".into();
        store.persisted.state.data.usage.total_tokens = 999;
        initialize_native_summary(&mut store, dir.path()).unwrap();
        assert_ne!(store.persisted.state.data.usage.source, "ccswitch");
        assert_eq!(store.persisted.state.data.usage.total_tokens, 0);
        assert!(!dir.path().join("native-usage/index.json").exists());
    }
    #[test]
    fn native_startup_uses_last_aggregate_without_waiting_for_index() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../");
        let dir = tempfile::tempdir().unwrap();
        let mut store = store::Store::open(dir.path(), &root.join("cards")).unwrap();
        let usage = &mut store.persisted.state.data.usage;
        usage.source = "t113-native".into();
        usage.collected_at = Some(now());
        usage.total_tokens = 12345;
        usage.freshness = "current".into();
        std::fs::create_dir_all(dir.path().join("native-usage")).unwrap();
        std::fs::write(dir.path().join("native-usage/index.json"), b"invalid index: preserve for diagnostics").unwrap();
        initialize_native_summary(&mut store, dir.path()).unwrap();
        assert_eq!(store.persisted.state.data.usage.total_tokens,12345);
        assert_eq!(store.persisted.state.data.usage.freshness,"cached");
        assert_eq!(std::fs::read(dir.path().join("native-usage/index.json")).unwrap(),b"invalid index: preserve for diagnostics");
    }
    // Generated by desktop/scripts/check-studio.mjs and exported by the real ZIP writer.
    // The optional bridge directory is consumed by device/tests/studio_tests.c.
    #[test]
    #[ignore = "requires the three Studio fixture folders in DSC_STUDIO_FIXTURES"]
    fn studio_interoperability() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../");
        let input = PathBuf::from(std::env::var_os("DSC_STUDIO_FIXTURES").unwrap());
        let dir = tempfile::tempdir().unwrap();
        let backend = Backend {
            store: Mutex::new(store::Store::open(dir.path(), &root.join("cards")).unwrap()),
            refresh_gate: tokio::sync::Mutex::new(()),
            device_gate: tokio::sync::Mutex::new(()),
        };
        for id in ["studio-pulse", "studio-shift", "studio-usage"] {
            let files = input.join(id);
            let manifest: CardManifest = serde_json::from_slice(&std::fs::read(files.join("manifest.json")).unwrap()).unwrap();
            let mut modules = card_modules::Modules::new();
            for name in ["studio.view", "studio.layout"] {
                modules.insert(name.into(), std::fs::read_to_string(files.join(card_modules::module_path(name))).unwrap());
            }
            let entry = std::fs::read_to_string(files.join("card.lua")).unwrap();
            let script = card_modules::bundle(&entry, &modules).unwrap();
            let zip = input.join(format!("{id}.dsccard.zip"));
            package::export(&zip, &manifest, &script).unwrap();
            let (_, _, digest, _) = package::checked(&zip, None).unwrap();
            assert!(package::checked(&zip, Some("stale")).is_err());
            let (read, source, _, _) = package::checked(&zip, Some(&digest)).unwrap();
            assert_eq!(source, script);
            assert_eq!(card_modules::split(&source), (entry, modules));
            let result = install_reviewed(&backend, read, source, Some("absent")).unwrap();
            let installed = find_card(&result, id).unwrap();
            std::fs::write(input.join(format!("{id}.json")),serde_json::to_vec(installed).unwrap()).unwrap();
            for (surface, w, h) in [("preview",548,322),("preview",471,266),("detail",1024,768),("detail",1024,1365)] {
                for theme in ["light", "dark"] {
                    let scene = preview(&backend,id,w,h,None,None,Some(surface.into()),None,Some(theme.into())).unwrap();
                    assert_eq!((scene.width,scene.height),(w,h));
                    assert!(scene.nodes.len() >= 5, "{id} {surface} {theme}");
                    if surface=="detail" {assert!(scene.actions.iter().any(|a|a.id=="back"));}
                    if id=="studio-shift" && w==1024 && h==768 && theme=="dark" {
                        let action = scene.actions.iter().find(|a|a.id!="back").unwrap().id.clone();
                        let tap=CardEvent{kind:"action".into(),id:Some(action.clone()),delta:None};
                        preview(&backend,id,w,h,None,Some(tap),Some("detail".into()),None,None).unwrap();
                        let again=preview(&backend,id,w,h,None,None,Some("detail".into()),None,None).unwrap();
                        assert!(again.nodes.iter().any(|n|n.id==action && n.text.as_deref().is_some_and(|s|s.ends_with('1'))));
                    }
                }
            }
        }
    }

    #[test]
    fn invalid_replacements_preserve_working_card_and_persisted_bytes() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../");
        let dir = tempfile::tempdir().unwrap();
        let backend = Backend {
            store: Mutex::new(store::Store::open(dir.path(), &root.join("cards")).unwrap()),
            refresh_gate: tokio::sync::Mutex::new(()),
            device_gate: tokio::sync::Mutex::new(()),
        };
        let mut manifest: CardManifest = serde_json::from_slice(
            &std::fs::read(root.join("examples/hello-desk/manifest.json")).unwrap(),
        )
        .unwrap();
        manifest.id = "qa-counter".into();
        let good = std::fs::read_to_string(root.join("examples/hello-desk/card.lua")).unwrap();
        install(&backend, manifest.clone(), good.clone()).unwrap();
        let before = std::fs::read(dir.path().join("state.json")).unwrap();
        let old=backend.snapshot().unwrap();
        let stamp=package::revision(Some(find_card(&old,"qa-counter").unwrap())).unwrap();
        assert_ne!(stamp,"absent");
        for expected in ["absent","outdated"] {
            assert!(install_reviewed(&backend,manifest.clone(),good.clone(),Some(expected)).unwrap_err().contains("修改"));
            assert_eq!(before, std::fs::read(dir.path().join("state.json")).unwrap());
        }
        for bad in ["return {render=function() error('render failed') end}","return {render=function() while true do end end}","return {render=function() return {width=0,height=0,background='#000000',nodes={}} end}"] {
            assert!(install(&backend,manifest.clone(),bad.into()).unwrap_err().contains("未保存"));
            assert_eq!(find_card(&backend.snapshot().unwrap(),"qa-counter").unwrap().source.as_deref(),Some(good.as_str()));
            assert_eq!(before,std::fs::read(dir.path().join("state.json")).unwrap());
        }
        manifest.id = "qa-invalid-new".into();
        assert!(install(
            &backend,
            manifest,
            "return {render=function() while true do end end}".into()
        )
        .is_err());
        assert!(!backend
            .snapshot()
            .unwrap()
            .cards
            .iter()
            .any(|card| card.manifest.id == "qa-invalid-new"));
        assert_eq!(
            before,
            std::fs::read(dir.path().join("state.json")).unwrap()
        );
    }
}
