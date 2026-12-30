//! Paired desk utilities. Backups contain preferences, never an AppState, credentials or code.
use crate::{
    device_sync as sync,
    model::{AppState, DeviceSettings, Object, Result},
    printers::{self, PrinterManager, PrinterProfile},
    store, Backend, StreamingState,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Cursor, Write},
    path::{Path, PathBuf},
};
use tauri::State;
mod relay;
mod task_link;
pub(crate) use relay::Relay;
pub(crate) mod access;
#[derive(Default, Copy, Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct Options {
    smart: bool,
    computer: bool,
    helper: bool,
    downloads: bool,
    ai: bool,
    hide_task_titles: bool,
    printing: bool,
}
pub(crate) fn task_titles(b:&Backend,id:&str)->Result<bool>{Ok(!prefs(b,id)?.hide_task_titles)}
fn prefs(b: &Backend, id: &str) -> Result<Options> {
    let v = sync::load(&sync::file(b, id, "desk-hub")?)?;
    if v.is_null() {
        let ai=b.lock()?.persisted.state.device.capabilities.iter().any(|c|c=="agent.tasks.v1");
        return Ok(Options{ai,..Options::default()});
    }
    serde_json::from_value(v).map_err(|_| "无法读取这台设备的联动设置".into())
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct LayoutCard {
    enabled: bool,
    options: Object,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Backup {
    format: String,
    created: String,
    settings: DeviceSettings,
    cards: BTreeMap<String, LayoutCard>,
    printers: Vec<PrinterProfile>,
    direction: Option<Direction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wallpaper_jpeg: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    card_photos: BTreeMap<String, String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Direction {
    automatic: bool,
    secondary: bool,
    locked: u32,
    #[serde(default)]
    landscape_only: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    sha256: String,
    data: Backup,
}
fn checksum(data: &Backup) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(data).map_err(|_| "备份编码失败")?)
    ))
}
// Match the compact ordered settings of earlier releases. Only fields absent
// from the actual archive can be elided, never a user-supplied value.
fn legacy_checksum(bytes: &[u8], data: &Backup, expected: &str) -> Result<bool> {
    let raw: Value = serde_json::from_slice(bytes).map_err(|_| "备份文件无效")?;
    let fields=&raw["data"]["settings"];
    let current=serde_json::to_string(&data.settings).map_err(|_|"设置编码失败")?;
    let mut old=current.clone();
    if fields.get("gridLayout").is_none() {
        let grid=serde_json::to_string(&data.settings.grid_layout).map_err(|_|"布局编码失败")?;
        old=old.replacen(&format!("\"gridLayout\":{grid},"),"",1);
    }
    if data.format=="dsc-preferences/1" && data.wallpaper_jpeg.is_none() && fields.get("appearance").is_none() {
        let skin=serde_json::to_string(&data.settings.appearance).map_err(|_|"外观编码失败")?;
        old=old.replacen(&format!("\"appearance\":{skin},"),"",1);
    }
    if old==current {return Ok(false);}
    let compact=serde_json::to_string(data).map_err(|_|"备份编码失败")?;
    let legacy=compact.replacen(&format!("\"settings\":{current}"),&format!("\"settings\":{old}"),1);
    Ok(legacy!=compact && format!("{:x}",Sha256::digest(legacy))==expected)
}
pub(super) fn image_digest(jpeg: &str) -> Result<String> {
    use base64::{Engine as _,engine::general_purpose::STANDARD};
    if jpeg.len()>131072 {return Err("图片超过 96 KB".into());}
    let bytes=STANDARD.decode(jpeg).map_err(|_|"背景图片编码有误")?;
    if !(46..=98304).contains(&bytes.len()) || !bytes.starts_with(&[255,216]) || !bytes.ends_with(&[255,217]) {
        return Err("请选择有效图片".into());
    }
    Ok(format!("{:x}",Sha256::digest(bytes)))
}
// The caller already holds the paired device gate. Never trust an image ID
// independently of its bytes, including during backup and undo.
pub(super) async fn wall_exchange(s: &AppState, jpeg: Option<&str>) -> Result<Value> {
    if s.demo_mode || !s.device.connected || !s.device.capabilities.iter().any(|c|c=="display.appearance") {
        return Err("请连接支持自定义主题的设备".into());
    }
    let endpoint="/v1/appearance/wallpaper";
    let result = if let Some(data) = jpeg {
        let sha=image_digest(data)?;
        let v=sync::call(s, Method::PUT,endpoint,Some(json!({"jpeg":data,"sha256":sha}))).await?;
        if v["id"]!=sha { return Err("屏幕返回的背景图片校验值不一致".into()); }
        v
    } else {
        let v=sync::call(s, Method::GET,endpoint,None).await?;
        if v["id"]!="" {
            let image=v["jpeg"].as_str().ok_or("屏幕上的背景图片不可用")?;
            if v["id"]!=image_digest(image)? {return Err("读取背景图片时校验失败".into());}
        }
        v
    };
    Ok(result)
}
fn location(v: &Value, ext: &str) -> Result<PathBuf> {
    let path = PathBuf::from(v["path"].as_str().ok_or("请选择文件")?);
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(ext))
    {
        return Err(format!("请选择 .{ext} 文件"));
    }
    Ok(path)
}
fn read_backup(path: &Path) -> Result<Archive> {
    let bytes = store::read_bounded(path, 4 * 1024 * 1024)?;
    let mut a: Archive = serde_json::from_slice(&bytes)
        .map_err(|_| "备份文件格式不正确")?;
    let d = &mut a.data;
    if !matches!(d.format.as_str(), "dsc-preferences/1" | "dsc-preferences/2")
        || (checksum(d)? != a.sha256 && !legacy_checksum(&bytes, d, &a.sha256)?)
        || !d.settings.appearance.valid()
        || d.cards.len() > 128
        || d.printers.len() > 32
        || d.cards.keys().any(|k| !store::valid_id(k))
        || d.direction
            .as_ref()
            .is_some_and(|x| !matches!(x.locked, 0 | 90 | 180 | 270))
    {
        return Err("备份校验失败或版本不兼容".into());
    }
    match (&d.wallpaper_jpeg, d.settings.appearance.wallpaper.as_str()) {
        (None, "") => (),
        (Some(jpeg), id) if d.format == "dsc-preferences/2" && image_digest(jpeg)? == id => (),
        _ => return Err("备份缺少背景图，或图片校验失败".into()),
    }
    let photos = d.cards.values().filter_map(|row| row.options.get("dscBackground")?.as_str())
        .filter(|id| !id.is_empty()).collect::<std::collections::BTreeSet<_>>();
    if photos.len()!=d.card_photos.len() || (!photos.is_empty() && d.format!="dsc-preferences/2") {
        return Err("卡片背景数量不匹配".into());
    }
    for id in photos {
        let jpeg=d.card_photos.get(id).ok_or("备份缺少卡片背景")?;
        if image_digest(jpeg)?!=id {return Err("卡片背景校验失败".into());}
    }
    for p in &mut d.printers {
        sanitize(p);
        printers::validate(p)?;
    }
    Ok(a)
}
fn sanitize(p: &mut PrinterProfile) {
    p.id.clear();
    p.allow_control = false;
    p.developer_mode = false;
    p.enabled = false;
    p.certificate_fingerprint.clear();
}
fn public_options(c: &crate::model::InstalledCard, values: &Object) -> Object {
    // Only explicitly typed controls, validated image IDs and metric permutations.
    values
        .iter()
        .filter(|(k, v)| {
            c.builtin
                && c.manifest.settings.iter().any(|d| {
                    d.key == k.as_str()
                        && (matches!(d.kind.as_str(), "number" | "boolean" | "select" | "color")
                            || (d.kind=="string" && store::valid_card_preference(d,v)))
                })
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}
async fn inventory(
    b: &Backend,
    s: &AppState,
    pm: &PrinterManager,
) -> Result<(Vec<PrinterProfile>, Vec<PrinterProfile>)> {
    let mut backup = Vec::new();
    let mut target = Vec::new();
    for r in printers::screen::list(b, s, pm.view().await?)
        .await?
        .printers
        .into_iter()
        .rev()
    {
        let mut p = r.profile;
        if p.id.starts_with("screen/bc/") {
            continue;
        }
        let on_screen = printers::screen::physical_id(&p.id).is_some();
        sanitize(&mut p);
        printers::validate(&mut p)?;
        if on_screen {
            target.push(p.clone());
        }
        if !backup.iter().any(|q| printers::screen::same_machine(q, &p)) {
            backup.push(p)
        }
    }
    Ok((backup, target))
}
fn apply(d: &Backup, state: &mut AppState) -> Result<usize> {
    let mut n = 0;
    for c in &mut state.cards {
        if let Some(row) = d.cards.get(&c.manifest.id) {
            c.enabled = row.enabled;
            let opts = public_options(c, &row.options);
            store::validate_settings(&c.manifest, &opts)?;
            c.settings.extend(opts);
            n += 1;
        }
    }
    if n == 0 {
        return Err("未找到可还原的卡片".into());
    }
    state.settings = d.settings.clone();
    state.settings.mode = "cards".into();
    store::normalize_order(state);
    store::validate_device_settings(&state.settings, &state.cards)?;
    Ok(n)
}
fn snapshot(s: &AppState, profiles: Vec<PrinterProfile>, direction: Option<Direction>) -> Backup {
    Backup {
        format: "dsc-preferences/2".to_owned(),
        created: crate::model::now(),
        settings: s.settings.clone(),
        printers: profiles,
        direction,
        wallpaper_jpeg: None,
        card_photos: BTreeMap::new(),
        cards: s
            .cards
            .iter()
            .map(|c| {
                (
                    c.manifest.id.clone(),
                    LayoutCard {
                        enabled: c.enabled,
                        options: public_options(c, &c.settings),
                    },
                )
            })
            .collect(),
    }
}
fn save_backup(path: &Path, d: Backup) -> Result<()> {
    let archive = Archive {
        sha256: checksum(&d)?,
        data: d,
    };
    let data = serde_json::to_vec_pretty(&archive).map_err(|_| "备份失败")?;
    if data.len() > 4 * 1024 * 1024 {
        return Err("偏好备份超过 4 MB".into());
    }
    store::atomic_bytes(path, &data)
}
async fn panel(s: &AppState) -> Result<Value> {
    if !s.device.connected || s.demo_mode {
        return Err("请先连接已配对的桌面屏".into());
    }
    let v = sync::call(s, Method::GET, "/v1/system", None).await?;
    if v["deviceId"] != s.device.id {
        return Err("桌面屏已切换，请重新打开此页".into());
    }
    Ok(v)
}
async fn send(s: &AppState, mut v: Value) -> Result<Value> {
    v["deviceId"] = json!(s.device.id);
    sync::call(s, Method::POST, "/v1/desk-hub", Some(v)).await
}
fn numeric(source: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .filter_map(|k| {
                source
                    .get(k)
                    .filter(|v| v.is_number() || v.is_boolean())
                    .map(|v| ((*k).to_string(), v.clone()))
            })
            .collect(),
    )
}
fn version(v: Option<&str>) -> Option<&str> {
    v.filter(|s| {
        s.len() <= 48
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_+".contains(c))
    })
}
fn diagnostic(s: &AppState, status: &Value, stream: &Value, space: &Value) -> Result<Vec<u8>> {
    let info = json!({"schema":1,"time":crate::model::now(),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "application":env!("CARGO_PKG_VERSION"),"online":status.is_object(),"demo":s.demo_mode,
        "runtime":version(status["version"].as_str()),"firmware":version(s.device.firmware_version.as_deref()),
        "display":[s.device.width,s.device.height],"cards":s.cards.len(),"enabled":s.cards.iter().filter(|x|x.enabled).count(),
        "syncWarning":s.sync_warning.is_some(),"pending":s.pending_settings,
        "system":numeric(&status["system"],&["refreshHz","lcdOutputFault","lcdErrorDelta","lcdIrqDelta","lcdRecoveryAttempts","lcdLastRecoveryOk","usbConnected","uptimeSeconds","cpuPercent","temperatureC","memoryUsedBytes","memoryTotalBytes"]),
        "storage":numeric(space,&["total","free","apps","games","covers","cache","saves","partial"])});
    let perf = json!({"connection":numeric(&stream["connection"],&["framesAcknowledged","contentFps","videoMbps","targetMbps","ackP95Ms","slowFrames","decoderWaits","reconnects","duplicateFrames"]),
        "supervisor":numeric(stream,&["recoveries","routeChanges","running"]),"panel":numeric(&stream["panel"],&["hz","fault","errors","interrupts","attempts","recovered"]) });
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, obj) in [("device.json", info), ("stream.json", perf)] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .map_err(|_| "诊断包创建失败")?;
        zip.write_all(&serde_json::to_vec_pretty(&obj).map_err(|_| "诊断包编码失败")?)
            .map_err(|_| "诊断包写入失败")?;
    }
    Ok(zip.finish().map_err(|_| "诊断包写入失败")?.into_inner())
}
async fn direction(s: &AppState) -> Result<Option<Direction>> {
    if !s
        .device
        .capabilities
        .iter()
        .any(|x| x == "display.orientation")
    {
        return Ok(None);
    }
    let v = sync::call(s, Method::GET, "/v1/orientation", None).await?;
    Ok(Some(Direction {
        automatic: v["automatic"] == true,
        secondary: v["secondary"] == true,
        landscape_only: v["landscapeOnly"] == true,
        locked: v["locked"].as_u64().unwrap_or(0) as u32,
    }))
}
fn preset(name: &str, s: &AppState) -> Result<Value> {
    let (card, brightness, quiet, grid) = match name {
        "work" => ("pc-monitor", 75, false, true),
        "night" => ("clock", 10, true, false),
        "print" => ("printers", 70, false, false),
        "away" => ("clock", 25, true, false),
        _ => return Err("场景不存在".into()),
    };
    let id = if s.cards.iter().any(|c| c.manifest.id == card && c.enabled) {
        card
    } else if grid {
        s.settings.active_card_id.as_str()
    } else {
        return Err(format!(
            "请先在卡片页启用{}卡片",
            match card {
                "printers" => "打印机",
                _ => "时钟",
            }
        ));
    };
    let mut p = json!({"activeCardId":id,"layout":if grid{"grid"}else{"single"},"brightness":brightness,"quietNotifications":quiet,"mode":"cards","carouselEnabled":false});
    if name == "night" {
        p["theme"] = json!("dark")
    }
    Ok(p)
}
fn check_id(s: &AppState, id: &str) -> Result<()> {
    if s.device.id != id || s.demo_mode || id.is_empty() {
        return Err("请选择已配对的屏幕".into());
    }
    Ok(())
}
#[tauri::command]
pub(crate) async fn desk_hub(
    backend: State<'_, Backend>,
    printers: State<'_, PrinterManager>,
    stream: State<'_, StreamingState>,
    device_id: String,
    action: String,
    input: Value,
) -> Result<Value> {
    let b = &*backend;
    let _gate = b.device_gate.lock().await;
    let s = b.view()?;
    if action == "diagnose" {
        let path = location(&input, "zip")?;
        let status = panel(&s).await.unwrap_or_default();
        let space = if status["hubVersion"] == 1 {
            send(&s, json!({"action":"storage"}))
                .await
                .unwrap_or_default()
        } else {
            Value::Null
        };
        let perf = stream
            .0
            .try_lock()
            .map(|m| m.hub_diagnostics(&s.device.id))
            .unwrap_or_default();
        store::atomic_bytes(&path, &diagnostic(&s, &status, &perf, &space)?)?;
        return Ok(json!({"online":status.is_object()}));
    }
    check_id(&s, &device_id)?;
    let file = |name: &str| sync::file(b, &device_id, name);
    let undo = file("before-restore")?.with_extension("dscbackup");
    let original = file("before-scene")?;
    if action == "status" {
        let status = panel(&s).await.unwrap_or_default();
        return Ok(
            json!({"options":prefs(b,&device_id)?,"online":status.is_object(),"supported":status["hubVersion"]==1,"undo":undo.exists(),"sceneUndo":original.exists(),"systemAccess":access::allowed()}),
        );
    }
    if action == "configure" {
        let options: Options = serde_json::from_value(input).map_err(|_| "联动选项无效")?;
        let previous = prefs(b, &device_id)?;
        if (options.smart && !previous.smart
            || options.printing && !previous.printing
            || options.downloads && !previous.downloads
            || options.ai && !previous.ai
            || options.computer && !previous.computer
            || options.helper && !previous.helper)
            && panel(&s).await?["hubVersion"] != 1
        {
            return Err("请先更新屏端运行时".into());
        }
        if options.smart
            && !previous.smart
            && !stream.0.try_lock().map_err(|_| "副屏正忙")?.hub_available()
        {
            return Err("请在副屏页选择支持自动连接的扩展屏，并启用随设备自动连接".into());
        }
        if options.computer && !previous.computer && !access::allowed() {
            return Err("请先允许接收系统通知".into());
        }
        store::atomic_json(&file("desk-hub")?, &options)?;
        if let Err(error) = access::configured(b, &device_id, previous.computer, options.computer, previous.helper, options.helper) {
            store::atomic_json(&file("desk-hub")?, &previous)?;
            return Err(error);
        }
        return Ok(json!(options));
    }
    if action == "preview" {
        let path = if input["undo"] == true {
            undo
        } else {
            location(&input, "dscbackup")?
        };
        let a = read_backup(&path)?;
        let count = apply(&a.data, &mut s.clone())?;
        return Ok(
            json!({"sha256":a.sha256,"created":a.data.created,"cards":count,"missing":a.data.cards.len()-count,"printers":a.data.printers.len(),"layout":a.data.settings.layout,"brightness":a.data.settings.brightness,"theme":a.data.settings.theme,"background":a.data.wallpaper_jpeg.is_some()}),
        );
    }
    let status = panel(&s).await?;
    match action.as_str() {
        "storage" | "clean" => return send(&s, json!({"action":action})).await,
        "test" => {
            return send(
                &s,
                json!({"action":"notice","title":"DSC · 电脑通知","message":"通知联动已连接"}),
            )
            .await
        }
        "backup" | "restore" | "scene" => (),
        _ => return Err("未知操作".into()),
    }
    if !matches!(sync::exchange_locked(b).await?, sync::SyncProtocol::Current) {
        return Err("请升级到支持双向同步的屏端版本".into());
    }
    let state = b.snapshot()?;
    check_id(&state, &device_id)?;
    if action == "scene" {
        let name = input["name"].as_str().unwrap_or("");
        let patch = if name == "undo" {
            let mut previous = sync::load(&original)?;
            let fields = previous.as_object_mut().ok_or("场景记录损坏")?;
            if !state.cards.iter().any(|c| c.enabled && fields.get("activeCardId").and_then(Value::as_str) == Some(c.manifest.id.as_str())) {
                fields.remove("activeCardId");
            }
            previous
        } else {
            let mut p = preset(name, &state)?;
            let mut first = json!(state.settings);
            if original.exists() {
                let prev = sync::load(&original)?;
                first
                    .as_object_mut()
                    .unwrap()
                    .extend(prev.as_object().ok_or("场景记录损坏")?.clone());
            }
            let baseline = json!({"activeCardId":first["activeCardId"],"layout":first["layout"],"brightness":first["brightness"],"quietNotifications":first["quietNotifications"],"theme":first["theme"],"carouselEnabled":first["carouselEnabled"],"mode":"cards"});
            if name != "night" {
                p["theme"] = baseline["theme"].clone()
            }
            store::atomic_json(&original, &baseline)?;
            p
        };
        store::merge_device_settings(&state.settings, &patch, &state.cards)?;
        if status["hubLibrary"] == true {
            send(&state, json!({"action":"exitLibrary"}))
                .await
                .map_err(|_| "请先在屏幕上退出游戏")?;
        }
        sync::save_patch(b, &device_id, &patch)?;
        sync::exchange_locked(b).await?;
        if name == "undo" {
            let _ = std::fs::remove_file(original);
        }
        return Ok(json!({"ok":true}));
    }
    let (profiles, on_screen) = inventory(b, &state, &printers).await?;
    let mut current = snapshot(&state, profiles, direction(&state).await?);
    for (card,row) in &current.cards {
        if let Some(id)=row.options.get("dscBackground").and_then(Value::as_str) {
            if !id.is_empty() && !current.card_photos.contains_key(id) {
                let jpeg=crate::card_photo::read(b,&state,card,id).await?;
                current.card_photos.insert(id.to_owned(),jpeg);
            }
        }
    }
    if !state.settings.appearance.wallpaper.is_empty() {
        let image = wall_exchange(&state, None).await?;
        if image["id"] != state.settings.appearance.wallpaper {return Err("屏幕背景已变化，请重新同步后再备份".into());}
        current.wallpaper_jpeg = image["jpeg"].as_str().map(str::to_owned);
    }
    if action == "backup" {
        save_backup(&location(&input, "dscbackup")?, current)?;
        return Ok(json!({"ok":true}));
    }
    let a = read_backup(&if input["undo"] == true {
        undo.clone()
    } else {
        location(&input, "dscbackup")?
    })?;
    if input["sha256"] != a.sha256 {
        return Err("备份文件已变动，请重新预览".into());
    }
    let mut candidate = state.clone();
    apply(&a.data, &mut candidate)?;
    for card in candidate.cards.iter().filter(|c|c.builtin) {
        if let Some(id)=card.settings.get("dscBackground").and_then(Value::as_str) {
            if let Some(image)=a.data.card_photos.get(id) {
                crate::card_photo::cache(b,&state,&card.manifest.id,image)?;
            }
        }
    }
    let mut warnings = Vec::new();
    if !state.device.capabilities.iter().any(|c|c=="display.appearance") {
        if json!(candidate.settings.appearance) != json!(state.settings.appearance) {
            candidate.settings.appearance = state.settings.appearance.clone();
            warnings.push("当前固件不支持自定义外观，已跳过");
        }
    } else if let Some(image) = &a.data.wallpaper_jpeg {
        if candidate.settings.appearance.wallpaper != state.settings.appearance.wallpaper {
            wall_exchange(&state,Some(image)).await?;
        }
    }
    let previous = current.printers.clone();
    save_backup(&undo, current)?;
    b.change(|p| {
        if p.state.device.id != device_id
            || json!(p.state.settings) != json!(state.settings)
            || json!(p.state.cards) != json!(state.cards)
        {
            return Err("本机配置已变化，请重试".into());
        }
        p.state.cards = candidate.cards;
        p.state.settings = candidate.settings;
        p.pending_setting_patch = json!(p.state.settings).as_object().unwrap().clone();
        Ok(())
    })?;
    sync::exchange_locked(b)
        .await
        .map_err(|e| format!("本机已恢复，屏幕待同步：{e}"))?;
    let _ = std::fs::remove_file(original);
    if let Some(x) = a.data.direction {
        let mut patch = json!(x);
        if x.automatic {
            patch.as_object_mut().unwrap().remove("locked");
        }
        if sync::call(&state, Method::PUT, "/v1/orientation", Some(patch))
            .await
            .is_err()
        {
            warnings.push("屏幕方向未恢复")
        }
    }
    let to_screen = status["hubVersion"] == 1 && printers::screen::shared(&state);
    let mut known = if to_screen {
        on_screen
    } else {
        previous
    };
    let mut added = 0;
    for mut p in a.data.printers {
        if known.iter().any(|q| printers::screen::same_machine(q, &p)) {
            continue;
        }
        let result = if to_screen {
            if p.kind == printers::PrinterKind::Bambu {
                p.address = p.address.trim_start_matches("mqtts://").to_string()
            }
            printers::screen::submit(
                &state,
                json!({"type":"pair","profile":p,"restoreDisabled":true}),
            )
            .await
            .map(|_| ())
        } else {
            printers.save(p.clone(), None).await.map(|_| ())
        };
        if result.is_ok() {
            known.push(p);
            added += 1
        } else if !warnings.contains(&"部分打印机未导入") {
            warnings.push("部分打印机未导入")
        }
    }
    Ok(json!({"added":added,"warnings":warnings}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> AppState {
        let mut s = AppState::default();
        s.device.address = "http://192.168.99.50".into();
        s.device.id = "private-board".into();
        let m = serde_json::from_str(include_str!("../../../cards/clock/manifest.json")).unwrap();
        let mut c = crate::model::InstalledCard {
            manifest: m,
            enabled: true,
            builtin: true,
            settings: Object::new(),
            source: Some("private-source".into()),
            last_error: None,
        };
        c.settings.insert("caption".into(), json!("not for export"));
        c.settings.insert("showSeconds".into(), json!(false));
        for id in ["clock", "pc-monitor", "printers", "music"] {
            c.manifest.id = id.into();
            s.cards.push(c.clone());
        }
        store::normalize_order(&mut s);
        s
    }
    #[test]
    fn archive_card_photos_are_deduplicated_and_verified() {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let dir=tempfile::tempdir().unwrap();let file=dir.path().join("photos.dscbackup");
        let jpeg=STANDARD.encode(include_bytes!("../tests/fixtures/wall-1.jpg"));
        let id=image_digest(&jpeg).unwrap();let mut s=state();
        for c in &mut s.cards {c.settings.insert("dscBackground".into(),json!(id));}
        let mut d=snapshot(&s,vec![],None);
        d.card_photos.insert(id.clone(),jpeg);
        save_backup(&file,d).unwrap();let mut d=read_backup(&file).unwrap().data;
        assert_eq!(d.card_photos.len(),1);let mut next=state();apply(&d,&mut next).unwrap();
        assert!(next.cards.iter().all(|c|c.settings["dscBackground"]==id));
        d.card_photos.clear();save_backup(&file,d).unwrap();assert!(read_backup(&file).is_err());
    }
    #[test]
    fn archive_legacy_checksum_and_wallpaper_integrity() {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.dscbackup");
        let mut data = snapshot(&state(), vec![], None);
        let grid=serde_json::to_string(&data.settings.grid_layout).unwrap();
        let pre_grid=serde_json::to_string(&data).unwrap().replace(&format!(r#""gridLayout":{grid},"#),"");
        let mut v2=json!({"sha256":format!("{:x}",Sha256::digest(&pre_grid)),"data":serde_json::from_str::<Value>(&pre_grid).unwrap()});
        std::fs::write(&file,v2.to_string()).unwrap();
        assert!(read_backup(&file).is_ok());
        v2["data"]["settings"]["gridLayout"]=json!({"landscape":{"clock":{"cell":1,"size":"small"}}});
        std::fs::write(&file,v2.to_string()).unwrap();
        assert!(read_backup(&file).is_err());
        data.format = "dsc-preferences/1".into();
        let appearance = serde_json::to_string(&data.settings.appearance).unwrap();
        let old = serde_json::to_string(&data).unwrap().replace(&format!(r#""appearance":{appearance},"#), "");
        let hash = format!("{:x}", Sha256::digest(old.as_bytes()));
        let mut archive = json!({"sha256":hash,"data":serde_json::from_str::<Value>(&old).unwrap()});
        std::fs::write(&file, archive.to_string()).unwrap();
        assert!(read_backup(&file).is_ok());
        archive["data"]["settings"]["appearance"] = json!({"accent":"#1275af"});
        std::fs::write(&file, archive.to_string()).unwrap();
        assert!(read_backup(&file).is_err());
        let mut data = snapshot(&state(), vec![], None);
        let jpeg = STANDARD.encode([&[255,216][..], &[0;64], &[255,217]].concat());
        data.settings.appearance.wallpaper = image_digest(&jpeg).unwrap();
        data.wallpaper_jpeg = Some(jpeg.clone());
        save_backup(&file, data).unwrap();
        let mut decoded = read_backup(&file).unwrap().data;
        assert_eq!(decoded.wallpaper_jpeg.as_ref(), Some(&jpeg));
        decoded.settings.appearance.wallpaper = "0".repeat(64);
        save_backup(&file, decoded).unwrap();
        assert!(read_backup(&file).is_err());
    }
    #[test]
    fn restore_checks_integrity_and_keeps_secrets_and_scripts_local() {
        let mut s = state();
        s.settings.brightness = 32;
        s.settings.layout = "grid".into();
        s.settings.mode = "wired".into();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("d.dscbackup");
        let mut p:PrinterProfile=serde_json::from_value(json!({"id":"private-id","name":"test","kind":"bambu","serial":"ABCDEFGH","address":"192.168.88.2","enabled":true,"allowControl":true,"developerMode":true,"certificateFingerprint":"private-fingerprint","pollIntervalSeconds":10})).unwrap();
        sanitize(&mut p);
        save_backup(&path, snapshot(&s, vec![p], None)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("private-")
                && !text.contains("not for export")
                && !text.contains("192.168.99.50")
        );
        let backup = read_backup(&path).unwrap();
        let profile = &backup.data.printers[0];
        assert!(
            !profile.enabled
                && !profile.allow_control
                && !profile.developer_mode
                && profile.serial == "ABCDEFGH"
        );
        let mut next = state();
        next.cards.remove(1);
        next.cards[0]
            .settings
            .insert("showSeconds".into(), json!(true));
        assert_eq!(apply(&backup.data, &mut next).unwrap(), 3);
        assert_eq!(next.settings.brightness, 32);
        assert_eq!(next.settings.mode, "cards");
        assert_eq!(next.settings.card_order.len(), 3);
        assert_eq!(next.cards[0].settings["showSeconds"], false);
        let mut changed: Value = serde_json::from_str(&text).unwrap();
        changed["data"]["settings"]["brightness"] = json!(99);
        std::fs::write(&path, changed.to_string()).unwrap();
        assert!(read_backup(&path).is_err());
    }
    #[test]
    fn export_whitelists_metrics_and_excludes_private_values() {
        use std::io::Read;
        let fields = json!({"system":{"refreshHz":60,"ssid":"private-network","cpuPercent":"private-name"},"connection":{"contentFps":59,"address":"private-host"},"total":103,"token":"private-token"});
        let bytes = diagnostic(&state(), &fields, &fields, &fields).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(zip.len(), 2);
        for name in ["device.json", "stream.json"] {
            let mut text = String::new();
            zip.by_name(name)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            assert!(!text.contains("private-") && !text.contains("192.168.99.50"));
            let v: Value = serde_json::from_str(&text).unwrap();
            if name == "device.json" {
                assert_eq!(v["system"]["refreshHz"], 60);
                assert_eq!(v["storage"]["total"], 103)
            } else {
                assert_eq!(v["connection"]["contentFps"], 59)
            }
        }
    }
    #[test]
    fn presets_match_sync_schema() {
        let s = state();
        assert!(preset("game", &s).is_err());
        for name in ["work", "night", "away", "print"] {
            let settings =
                store::merge_device_settings(&s.settings, &preset(name, &s).unwrap(), &s.cards)
                    .unwrap();
            assert_eq!(settings.mode, "cards");
            assert!(!settings.carousel_enabled);
            if name == "night" {
                assert_eq!(settings.brightness, 10);
                assert!(settings.quiet_notifications)
            }
        }
    }
}
