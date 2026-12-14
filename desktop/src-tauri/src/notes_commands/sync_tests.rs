use super::*;
use crate::{network, secrets};
use std::{path::Path, sync::Mutex};

async fn card_preferences_roundtrip(host: &Backend, state: &AppState) -> Result<()> {
    let route = "/v1/sync/states/clock";
    let initial = device_sync::call(state, Method::GET, route, None).await?;
    let tab = if initial["section"] == "alarms" { "clock" } else { "alarms" };
    let event = crate::model::CardEvent { kind: "action".into(), id: Some(format!("tab-{tab}")), delta: None };
    crate::preview(host, "clock", 1024, 768, None, Some(event), Some("detail".into()), None, None)?;
    // The preview event takes the same route used by a PC card interaction.
    let exchange = device_sync::exchange_locked(host).await;
    let current = device_sync::call(state, Method::GET, route, None).await?;
    if current["section"] == tab {
        let mut restored = current.clone();
        if let Some(section) = initial.get("section") {
            restored["section"] = section.clone();
        } else {
            restored.as_object_mut().unwrap().remove("section");
        }
        device_sync::call(state, Method::POST, route, Some(json!({"expected":current, "value":restored}))).await?;
    }
    exchange?;
    if current["section"] != tab { return Err("card tab did not reach screen".into()); }
    device_sync::exchange_locked(host).await?;
    let stored = host.lock()?;
    let imported = stored.persisted.card_states.get("clock").and_then(|value| value.get("section"));
    if imported != initial.get("section") { return Err("board tab change did not reach PC".into()); }
    Ok(())
}

async fn printer_profile_roundtrip(host: &Backend, state: &AppState, address: &str, dir: &Path) -> Result<()> {
    use crate::printers::{self, screen};
    let id = format!("qa-printer-{}", chrono::Utc::now().timestamp_micros());
    let user_id = format!("screen/{id}");
    let manager = printers::PrinterManager::open(dir)?;
    let profile = json!({"id":id,"name":"DSC test","kind":"moonraker","address":address,
        "serial":"","pollIntervalSeconds":5,"enabled":true,"allowControl":false});
    let list = || async { screen::list(host, state, manager.view().await?).await };
    let run: Result<()> = async {
        let fixture_key = "dsc-test-only-key";
        screen::save(state, serde_json::from_value(profile).unwrap(), Some(fixture_key.into())).await?;
        let rows = list().await?.printers;
        let record = rows.into_iter().find(|r| r.profile.id == user_id).ok_or("screen pairing missing")?;
        if !record.secret_configured { return Err("test credential not configured".into()); }
        let mut renamed = record.profile;
        renamed.name = "DSC test PC".into();
        screen::save(state, renamed, None).await?;
        let snapshot = device_sync::call(state, Method::GET, "/v1/printers", None).await?;
        let row = snapshot["printers"].as_array().unwrap().iter().find(|r| r["profile"]["id"] == id).ok_or("pairing removed")?;
        if row["profile"]["name"] != "DSC test PC" || row["secretConfigured"] != true {
            return Err("PC rename lost name or credential".into());
        }
        let mut profile = row["profile"].clone();
        profile["name"] = json!("DSC test screen");
        screen::submit(state, json!({"type":"pair","profile": profile})).await?;
        let updated = list().await?.printers.into_iter().find(|r| r.profile.id == user_id).ok_or("pairing removed")?;
        if updated.profile.name != "DSC test screen" || !updated.secret_configured {
            return Err("screen rename did not reach PC".into());
        }
        let file = device_sync::file(host, &state.device.id, "printers")?;
        if device_sync::load(&file)?.to_string().contains(fixture_key) {return Err("private key in public cache".into());}
        Ok(())
    }.await;
    let after = device_sync::call(state, Method::GET, "/v1/printers", None).await?;
    if after["printers"].as_array().unwrap().iter().any(|r| r["profile"]["id"] == id) {
        screen::submit(state, json!({"type":"remove","printerId": id})).await?;
        if list().await?.printers.iter().any(|r| r.profile.id == user_id) {return Err("removed pairing remained on PC".into());}
    }
    run
}

fn open(dir: &Path) -> Backend {
    let cards = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cards");
    Backend {
        store: Mutex::new(store::Store::open(dir,&cards).unwrap()),
        device_gate: Default::default(), refresh_gate: Default::default(),
    }
}

#[test]
#[ignore = "requires an isolated pre-sync DSC runtime on loopback"]
fn legacy_manual_sync_roundtrip() {
    assert_eq!(std::env::var("T113_DESK_TEST_MODE").as_deref(), Ok("1"));
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("DSC_DATA_DIR", dir.path());
    let test_key = "dsc-loopback-legacy-only";
    tauri::async_runtime::block_on(async {
        let info = network::connect("127.0.0.2", test_key).await.unwrap();
        assert!(info.capabilities.iter().any(|c| c == "simulator.headless"));
        let key = network::token_name(&info.address);
        secrets::set(&key, test_key).unwrap();
        let host = open(dir.path());
        let result: Result<()> = async {
            device_sync::select_device(&host, info.clone())?;
            let state = host.snapshot()?;
            let device = device_sync::call(&state, Method::GET, "/v1/state", None).await?;
            let initial = device["settings"]["brightness"].as_u64().ok_or("missing brightness")?;
            let desired = if initial == 66 { 65 } else { 66 };
            device_sync::save_patch(&host, &info.id, &json!({"brightness":desired}))?;
            if !matches!(device_sync::exchange_locked(&host).await?, device_sync::SyncProtocol::Legacy) {
                return Err("old firmware detection".into());
            }
            let pre = device_sync::call(&state, Method::GET, "/v1/state", None).await?;
            if pre["settings"]["brightness"] != initial {
                return Err("background wrote to old firmware".into());
            }
            device_sync::sync_now_locked(&host).await?;
            let post = device_sync::call(&state, Method::GET, "/v1/state", None).await?;
            if post["settings"]["brightness"] != desired { return Err("legacy manual send".into()); }
            Ok(())
        }.await;
        secrets::set(&key, "").unwrap();
        result.unwrap();
    });
}

#[test]
#[ignore = "requires an explicit test screen and the packaged Windows desktop"]
fn paired_tray_background_sync() {
    use std::{process::Command, time::{Duration, Instant}};
    assert_eq!(std::env::var("T113_DESK_TEST_MODE").as_deref(), Ok("1"));
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("DSC_DATA_DIR", dir.path());
    let exe = std::path::PathBuf::from(std::env::var_os("DSC_TEST_PACKAGED_DESKTOP").unwrap());
    let credential = std::env::var("DSC_TEST_DEVICE_TOKEN").unwrap();
    tauri::async_runtime::block_on(async {
        let info = network::connect("127.0.0.1", &credential).await.unwrap();
        let address_key = network::token_name(&info.address);
        let screen_key = format!("paired-device-id-{:x}", Sha256::digest(info.id.as_bytes()));
        let host = open(dir.path());
        crate::connection::remember_connected(dir.path(), &info, &credential).unwrap();
        let state = device_sync::select_device(&host, info.clone()).unwrap();
        let note_id = format!("qa-tray-{}", chrono::Utc::now().timestamp_micros());
        let mut process = None;
        let run: Result<()> = async {
            device_sync::exchange_locked(&host).await?;
            let note = json!({"id":note_id,"title":"DSC tray test","kind":"note","body":"offline edit","color":"gray","tasks":[],"archived":false,"pinned":false});
            host.change(|p| {p.state.device.connected = false; Ok(())})?;
            let action = json!({"type":"note.upsert","expectedNote":null,"note":note});
            let queued = request(&host, Some(action), Some(&info.id)).await?;
            if queued["pendingCount"] != 1 { return Err("expected offline note".into()); }
            store::atomic_json(&dir.path().join("application.json"), &json!({"collectionEnabled":false}))?;
            let cache = device_sync::file(&host,&info.id,"notes")?;
            let mut app = Command::new(&exe);
            app.arg("--background").current_dir(exe.parent().unwrap())
                .env("WEBVIEW2_USER_DATA_FOLDER",dir.path().join("webview"))
                .env_remove("DSC_TEST_DEVICE_TOKEN");
            process = Some(app.spawn().map_err(|e|e.to_string())?);
            let startup = Instant::now();
            let board_note = loop {
                let snapshot = device_sync::call(&state,Method::GET,"/v1/notes",None).await?;
                let found = find(&snapshot,&note_id);
                if found["body"] == "offline edit" {break found;}
                if process.as_mut().unwrap().try_wait().map_err(|e|e.to_string())?.is_some() {
                    return Err("packaged desktop exited during reconnect".into());
                }
                if startup.elapsed() > Duration::from_secs(55) {return Err("tray did not deliver pending edit".into());}
                tokio::time::sleep(Duration::from_millis(250)).await;
            };
            let mut changed = board_note.clone();
            changed["body"] = json!("screen edit");
            device_sync::call(&state,Method::POST,"/v1/notes/actions",Some(json!({"type":"note.upsert","expectedNote":board_note,"note":changed}))).await?;
            let started = Instant::now();
            loop {
                let data = device_sync::load(&cache)?;
                if find(&data["snapshot"],&note_id)["body"] == "screen edit" &&
                    data["pending"].as_object().is_some_and(|p| p.is_empty()) {
                    println!("Packaged tray reconnected and flushed offline edits. Screen edit arrived in {} ms.",started.elapsed().as_millis());
                    break;
                }
                if started.elapsed() > Duration::from_secs(14) {return Err("tray did not import screen edit".into());}
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Ok(())
        }.await;
        if let Some(mut child) = process {let _ = child.kill(); let _ = child.wait();}
        let cleanup: Result<()> = async {
            let snap = device_sync::call(&state, Method::GET, "/v1/notes", None).await?;
            if !find(&snap,&note_id).is_null() {
                device_sync::call(&state,Method::POST,"/v1/notes/actions",Some(json!({"type":"note.remove","noteId":note_id,"expectedRevision":snap["revision"]}))).await?;
            }
            Ok(())
        }.await;
        secrets::set(&screen_key, "").unwrap();
        secrets::set(&address_key, "").unwrap();
        cleanup.unwrap();
        run.unwrap();
    });
}

#[test]
#[ignore = "requires an explicitly supplied DSC test device"]
fn paired_screen_roundtrip() {
    assert_eq!(std::env::var("T113_DESK_TEST_MODE").as_deref(), Ok("1"));
    let dir=tempfile::tempdir().unwrap();
    std::env::set_var("DSC_DATA_DIR",dir.path());
    let credential=std::env::var("DSC_TEST_DEVICE_TOKEN").unwrap();
    tauri::async_runtime::block_on(async {
        let info=network::connect("127.0.0.1",&credential).await.unwrap();
        let name=network::token_name(&info.address);
        secrets::set(&name,&credential).unwrap();
        struct VaultGuard(String);
        impl Drop for VaultGuard{fn drop(&mut self){let _=secrets::set(&self.0,"");}}
        let _vault=VaultGuard(name);
        let host=open(dir.path());
        device_sync::select_device(&host,info.clone()).unwrap();
        let state=host.snapshot().unwrap();
        let original=device_sync::call(&state,Method::GET,"/v1/sync",None).await.unwrap();
        let id=format!("qa-sync-{}",chrono::Utc::now().timestamp_micros());
        let mut note=json!({"id":id,"title":"DSC sync check","kind":"note","body":"first","color":"gray","archived":false,"pinned":false,"tasks":[]});
        let mut owned=vec![id.clone()];
        let mut changed_volume=None;
        let result:Result<()>=async {
            device_sync::exchange_locked(&host).await?;
            let s=host.snapshot()?;
            if s.cards.len()!=original["cards"].as_object().unwrap().len(){return Err("initial card import".into())}
            if json!(s.settings.speaker_volume)!=original["settings"]["speakerVolume"]{return Err("speaker import".into())}
            let open_notes=request(&host,None,Some(&info.id)).await?;
            if open_notes["notes"].as_array().unwrap().len()>=22{return Err("test needs two spare note slots".into())}
            let save=|n:&Value,base:&Value|json!({"type":"note.upsert","note":n,"expectedNote":base});
            let snap=request(&host,Some(save(&note,&Value::Null)),Some(&info.id)).await?;
            let base=find(&snap,&id);
            if base["body"]!="first" {return Err("PC to device".into())}
            host.change(|p|{p.state.device.connected=false;Ok(())})?;
            note["body"]=json!("offline change");
            let pending=request(&host,Some(save(&note,&base)),Some(&info.id)).await?;
            if pending["pendingCount"]!=1{return Err("offline queue".into())}
            let other=open(dir.path());
            if request(&other,None,Some(&info.id)).await?["pendingCount"]!=1{return Err("restart queue".into())}
            let mut second=info.clone();second.id="qa-other-device".into();second.connected=false;
            device_sync::select_device(&other,second.clone())?;
            if request(&other,None,Some(&info.id)).await.is_ok(){return Err("device isolation".into())}
            device_sync::select_device(&other,info.clone())?;
            let changed=json!({"type":"note.pin","noteId":id,"value":true,"expectedNote":base});
            device_sync::call(&state,Method::POST,"/v1/notes/actions",Some(changed)).await?;
            device_sync::exchange_locked(&other).await?;
            let snap=request(&other,None,Some(&info.id)).await?;
            let base=find(&snap,&id);
            if base["body"]!="offline change"||base["pinned"]!=true||snap["pendingCount"]!=0{return Err("independent changes".into())}
            let mut on_screen=base.clone();on_screen["body"]=json!("screen edit");
            device_sync::call(&state,Method::POST,"/v1/notes/actions",Some(save(&on_screen,&base))).await?;
            let mut pc=base.clone();pc["body"]=json!("PC edit");
            let fork=fork_id(&id,&body(pc.clone()));owned.push(fork.clone());
            let snap=request(&other,Some(save(&pc,&base)),Some(&info.id)).await?;
            if find(&snap,&id)["body"]!="screen edit"||find(&snap,&fork)["body"]!="PC edit"{return Err("conflict copy".into())}
            let rev=snap["revision"].clone();
            for _ in 0..2{device_sync::exchange_locked(&other).await?;}
            if request(&other,None,Some(&info.id)).await?["revision"]!=rev{return Err("retry wrote twice".into())}
            if let Some(original_level)=original["settings"]["speakerVolume"].as_u64(){
                let target=if original_level>=5{original_level-3}else{original_level+3};
                changed_volume=Some(target);
                device_sync::save_patch(&other,&info.id,&json!({"speakerVolume":target}))?;
                device_sync::exchange_locked(&other).await?;
                let s=device_sync::call(&state,Method::GET,"/v1/sync",None).await?;
                if s["settings"]["speakerVolume"]!=target{return Err("volume not applied".into())}
                let mut restored=s["settings"].clone();restored["speakerVolume"]=json!(original_level);
                device_sync::call(&state,Method::POST,"/v1/sync/settings",Some(json!({"expected":s["settings"],"value":restored}))).await?;
                device_sync::exchange_locked(&other).await?;
                if other.snapshot()?.settings.speaker_volume!=Some(original_level as u32){return Err("device setting not imported".into())}
            }
            other.change(|p|{p.state.cards.iter_mut().find(|c|c.manifest.id=="clock").unwrap().source=Some("return {}".into());Ok(())})?;
            device_sync::exchange_locked(&other).await?;
            let s=device_sync::call(&state,Method::GET,"/v1/sync",None).await?;
            if s["cards"]["clock"]["sourceHash"]!=original["cards"]["clock"]["sourceHash"]{return Err("bundled source overwritten".into())}
            if other.snapshot()?.cards.iter().find(|c|c.manifest.id=="clock").unwrap().source.as_deref()==Some("return {}"){return Err("wrong local clock source".into())}
            card_preferences_roundtrip(&other,&state).await?;
            let printers=crate::printers::PrinterManager::open(dir.path())?;
            let ws=crate::printers::screen::list(&other,&state,printers.view().await?).await?;
            let remote=device_sync::call(&state,Method::GET,"/v1/printers",None).await?;
            if ws.printers.len()!=remote["printers"].as_array().unwrap().len(){return Err("physical printer list".into())}
            if let Ok(address) = std::env::var("DSC_TEST_PRINTER_ADDRESS") {
                printer_profile_roundtrip(&other,&state,&address,dir.path()).await?;
            }
            Ok(())
        }.await;
        for id in owned{
            let snap=device_sync::call(&state,Method::GET,"/v1/notes",None).await.unwrap();
            if !find(&snap,&id).is_null(){
                device_sync::call(&state,Method::POST,"/v1/notes/actions",Some(json!({"type":"note.remove","noteId":id,"expectedRevision":snap["revision"]}))).await.unwrap();
            }
        }
        let now=device_sync::call(&state,Method::GET,"/v1/sync",None).await.unwrap();
        if changed_volume.is_some()&&now["settings"]["speakerVolume"].as_u64()==changed_volume{
            let mut restore=now["settings"].clone();restore["speakerVolume"]=original["settings"]["speakerVolume"].clone();
            device_sync::call(&state,Method::POST,"/v1/sync/settings",Some(json!({"expected":now["settings"],"value":restore}))).await.unwrap();
        }
        result.unwrap();
    });
}
