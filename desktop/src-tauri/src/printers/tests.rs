use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    thread,
};
#[derive(Default)]
struct MemoryVault(Mutex<HashMap<String, String>>);
impl SecretVault for MemoryVault {
    fn get(&self, id: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(id).cloned())
    }
    fn set(&self, id: &str, value: &str) -> Result<()> {
        let mut m = self.0.lock().unwrap();
        if value.is_empty() {
            m.remove(id);
        } else {
            m.insert(id.into(), value.into());
        }
        Ok(())
    }
}
fn profile(kind: PrinterKind, address: &str) -> PrinterProfile {
    PrinterProfile {
        id: "printer-test".into(),
        name: "Mock printer".into(),
        kind,
        address: address.into(),
        serial: String::new(),
        enabled: true,
        allow_control: false,
        developer_mode: false,
        poll_interval_seconds: 5,
        certificate_fingerprint: String::new(),
    }
}
struct MockHttp {
    delay_ms: Arc<AtomicU64>,
    address: String,
    fail: Arc<AtomicBool>,
    confirm: Arc<AtomicBool>,
    hits: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}
impl MockHttp {
    fn start(kind: PrinterKind, version: &str) -> Self {
        let delay_ms = Arc::new(AtomicU64::new(0));
        let thread_delay = delay_ms.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let fail = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let confirm = Arc::new(AtomicBool::new(true));
        let hits = Arc::new(Mutex::new(vec![]));
        let (f, st, c, h) = (fail.clone(), stop.clone(), confirm.clone(), hits.clone());
        let version = version.to_string();
        let thread = thread::spawn(move || {
            let mut state = "printing".to_string();
            while !st.load(Ordering::Relaxed) {
                let (mut socket, _) = match listener.accept() {
                    Ok(s) => s,
                    Err(_) => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut bytes = vec![];
                let mut buf = [0u8; 4096];
                loop {
                    let n = socket.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    bytes.extend(&buf[..n]);
                    if bytes.len() > 65536 {
                        break;
                    }
                    if let Some(pos) = bytes.windows(4).position(|v| v == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&bytes[..pos]);
                        let length = header
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|n| n.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if bytes.len() >= pos + 4 + length {
                            break;
                        }
                    }
                }
                let request = String::from_utf8_lossy(&bytes);
                let path = request.lines().next().unwrap_or("").to_string();
                h.lock().unwrap().push(path.clone());
                thread::sleep(Duration::from_millis(thread_delay.load(Ordering::Relaxed)));
                let auth = request
                    .to_ascii_lowercase()
                    .contains("x-api-key: fixture-secret");
                let mut code = 200;
                let mut body = json!({});
                if f.load(Ordering::Relaxed) {
                    code = 503;
                } else if !auth {
                    code = 403;
                } else if path.contains("api/version") {
                    body = json!({"server":version,"text":"OctoPrint fixture"});
                } else if path.starts_with("POST") {
                    if c.load(Ordering::Relaxed) {
                        if path.contains("cancel") || request.contains("\"cancel\"") {
                            state = "idle".into();
                        } else if path.contains("resume") || request.contains("\"resume\"") {
                            state = "printing".into();
                        } else {
                            state = "paused".into();
                        }
                    }
                    if kind == PrinterKind::Octoprint {
                        code = 204;
                    } else {
                        body = json!({"result":"ok"});
                    }
                } else if path.contains("objects/query") {
                    assert!(!path.contains("heater_generic"));
                    body = json!({"result":{"status":{"webhooks":{"state":"ready"},"print_stats":{"state":if state=="idle"{"cancelled"}else{&state},"filename":"fixture.gcode","print_duration":120.0,"info":{"current_layer":2,"total_layer":10}},"virtual_sdcard":{"progress":0.25},"extruder":{"temperature":200,"target":210},"heater_bed":{"temperature":60,"target":60}}}});
                } else if path.contains("api/job") {
                    body = json!({"state":match state.as_str(){"paused"=>"Paused","idle"=>"Operational",_=>"Printing"},"job":{"file":{"name":"fixture.gcode"}},"progress":{"completion":25.0,"printTime":120,"printTimeLeft":360}});
                } else if path.contains("api/printer") {
                    if version.starts_with('2') {
                        assert!(request
                            .to_ascii_lowercase()
                            .contains("x-octoprint-api-version: 2.0.0"));
                    }
                    body = json!({"state":{"text":"Operational","flags":{"printing":state=="printing","paused":state=="paused"}},"temperature":{"tool0":{"actual":200.0,"target":210.0},"bed":{"actual":60.0,"target":60.0}}});
                } else if path.contains("files") {
                    body = if kind == PrinterKind::Moonraker {
                        json!({"result":[{"path":"fixture.gcode","size":123,"modified":1700000000}]})
                    } else if version.starts_with('2') {
                        json!({"local":{"files":[{"name":"fixture.gcode","path":"fixture.gcode","size":123,"type":"machinecode","date":1700000000}]}})
                    } else {
                        json!({"files":[{"name":"fixture.gcode","path":"fixture.gcode","size":123,"type":"machinecode","date":1700000000}]})
                    };
                } else {
                    code = 404;
                }
                let bytes = if code == 204 {
                    vec![]
                } else {
                    serde_json::to_vec(&body).unwrap()
                };
                let head=format!("HTTP/1.1 {code} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len());
                let _ = socket.write_all(head.as_bytes());
                let _ = socket.write_all(&bytes);
            }
        });
        Self {
            delay_ms,
            address,
            fail,
            confirm,
            hits,
            stop,
            thread: Some(thread),
        }
    }
}
impl Drop for MockHttp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.join().unwrap();
        }
    }
}
#[test]
fn http_adapters_use_actual_protocol_and_confirmation() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    for (kind, version) in [
        (PrinterKind::Moonraker, ""),
        (PrinterKind::Octoprint, "1.10.3"),
        (PrinterKind::Octoprint, "2.0.1"),
    ] {
        let mock = MockHttp::start(kind.clone(), version);
        let dir = tempfile::tempdir().unwrap();
        let manager =
            PrinterManager::with_vault(dir.path(), Arc::new(MemoryVault::default())).unwrap();
        let mut p = profile(kind, &mock.address);
        rt.block_on(async {
            manager
                .save(p.clone(), Some("fixture-secret".into()))
                .await
                .unwrap();
            assert!(mock.hits.lock().unwrap().is_empty());
            assert!(!std::fs::read_to_string(dir.path().join("printers.json"))
                .unwrap()
                .contains("fixture-secret"));
            let w = manager.refresh(None).await.unwrap();
            let status = &w.printers[0].status;
            assert_eq!(
                status.state,
                "printing",
                "status={status:#?}, hits={:?}",
                mock.hits.lock().unwrap()
            );
            assert_eq!(status.progress, Some(25.));
            assert_eq!(status.nozzle.actual, Some(200.));
            assert!(status.capabilities.is_empty());
            let before = mock.hits.lock().unwrap().len();
            assert!(manager
                .command(&p.id, PrinterAction::Pause, false)
                .await
                .is_err());
            assert_eq!(before, mock.hits.lock().unwrap().len());
            p.allow_control = true;
            manager.save(p.clone(), None).await.unwrap();
            let checked = manager.refresh(None).await.unwrap();
            assert!(
                checked.printers[0]
                    .status
                    .capabilities
                    .contains(&PrinterAction::Pause),
                "{:#?}",
                checked
            );
            let r = manager
                .command(&p.id, PrinterAction::Pause, false)
                .await
                .unwrap();
            assert!(r.accepted && r.confirmed);
            assert_eq!(r.snapshot.state, "paused");
            assert!(manager
                .command(&p.id, PrinterAction::Cancel, false)
                .await
                .is_err());
            mock.confirm.store(false, Ordering::Relaxed);
            let r = manager
                .command(&p.id, PrinterAction::Resume, false)
                .await
                .unwrap();
            assert!(r.accepted && !r.confirmed);
            let files = manager.files(&p.id).await.unwrap();
            assert_eq!(files.files.len(), 1);
            let previous = manager.view().await.unwrap().printers[0].status.clone();
            mock.fail.store(true, Ordering::Relaxed);
            let w = manager.refresh(None).await.unwrap();
            let s = &w.printers[0].status;
            assert!(s.stale);
            assert_eq!(s.progress, previous.progress);
            assert_eq!(s.updated_at, previous.updated_at);
            assert!(s.capabilities.is_empty());
            assert!(!serde_json::to_string(&w)
                .unwrap()
                .contains("fixture-secret"));
        });
    }
}
#[test]
fn snapshot_partial_merge_and_bambu_authorization_gate() {
    let mut p = profile(PrinterKind::Bambu, "192.168.1.2");
    p.allow_control = true;
    p.developer_mode = true;
    let mut raw = json!({"gcode_state":"RUNNING","fun":"0","mc_percent":20,"nozzle_temper":200,"lights_report":[{"node":"chamber_light","mode":"off"}]});
    merge(&mut raw, &json!({"mc_percent":21}));
    let s = mqtt::parse(&p, &raw);
    assert_eq!(s.progress, Some(21.));
    assert_eq!(s.nozzle.actual, Some(200.));
    assert_eq!(s.control_access, "available");
    assert!(s.capabilities.contains(&PrinterAction::Pause));
    // The printer, not a stored checkbox, controls job permissions.
    raw.as_object_mut().unwrap().remove("fun");
    let unknown = mqtt::parse(&p, &raw);
    assert_eq!(unknown.control_access, "unknown");
    assert_eq!(unknown.capabilities, vec![PrinterAction::LightOn]);
    p.developer_mode = false;
    merge(&mut raw, &json!({"flag3":221855, "fun":"0"}));
    assert!(mqtt::parse(&p, &raw).capabilities.contains(&PrinterAction::Pause));
    raw["fun"] = json!("20000000");
    raw["flag3"] = json!(0);
    let signed_fun = mqtt::parse(&p, &raw);
    assert_eq!(signed_fun.control_access, "signed-required");
    assert_eq!(signed_fun.capabilities, vec![PrinterAction::LightOn]);
    raw["fun"] = json!("invalid");
    assert_eq!(mqtt::parse(&p, &raw).control_access, "unknown");
    raw["fun"] = json!("");
    merge(&mut raw, &json!({"flag3":221855}));
    let signed_flag3 = mqtt::parse(&p, &raw);
    assert_eq!(signed_flag3.control_access, "signed-required");
    assert_eq!(signed_flag3.capabilities, vec![PrinterAction::LightOn]);
    raw["flag3"] = json!(221855u64 & !0x10000);
    assert_eq!(mqtt::parse(&p, &raw).control_access, "available");
    p.allow_control = false;
    assert!(mqtt::parse(&p, &raw).capabilities.is_empty());
    assert_eq!(mqtt::parse(&p, &json!({})).progress, None);
}

#[test]
fn transient_printer_failures_show_reconnecting_before_offline() {
    let mut snapshot = PrinterSnapshot::empty("printer-test");
    snapshot.failure_with_retry("连接超时", 1);
    assert_eq!(snapshot.connection, "connecting");
    assert!(snapshot.stale);
    assert!(snapshot.capabilities.is_empty());
    snapshot.failure_with_retry("连接超时", 2);
    assert_eq!(snapshot.connection, "connecting");
    snapshot.failure_with_retry("连接超时", 3);
    assert_eq!(snapshot.connection, "offline");

    snapshot.failure_with_retry("打印机访问码未配置", 1);
    assert_eq!(snapshot.connection, "unconfigured");
}
#[test]
fn failure_backoff_and_disabled_profile_never_connect() {
    assert_eq!(backoff(5, 0).as_secs(), 5);
    assert_eq!(backoff(5, 3).as_secs(), 40);
    assert_eq!(backoff(300, 30).as_secs(), 300);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let manager = PrinterManager::with_vault(dir.path(), Arc::new(MemoryVault::default())).unwrap();
    let mut p = profile(PrinterKind::Moonraker, "127.0.0.1:1");
    p.enabled = false;
    rt.block_on(async {
        manager.save(p, None).await.unwrap();
        let w = manager.refresh(None).await.unwrap();
        assert_eq!(w.printers[0].status.connection, "unconfigured");
        assert!(w.printers[0].status.updated_at.is_none());
    });
}
#[test]
fn profile_guards_and_old_state_are_safe() {
    let mut p = profile(PrinterKind::Bambu, "192.168.1.2");
    p.serial = "ABCDEF123".into();
    p.certificate_fingerprint = "bad".into();
    assert!(validate(&mut p).is_err());
    p.certificate_fingerprint = "".into();
    p.address = "https://example.com".into();
    assert!(validate(&mut p).is_err());
    let s = PrinterSnapshot::empty("x");
    assert_eq!(s.progress, None);
    assert!(s.capabilities.is_empty());
}

#[test]
fn slow_printer_never_blocks_view_other_control_or_profile_revision() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let slow = MockHttp::start(PrinterKind::Moonraker, "");
    let fast = MockHttp::start(PrinterKind::Moonraker, "");
    let dir = tempfile::tempdir().unwrap();
    let manager =
        Arc::new(PrinterManager::with_vault(dir.path(), Arc::new(MemoryVault::default())).unwrap());
    rt.block_on(async {
        let mut p = profile(PrinterKind::Moonraker, &slow.address);
        p.id = "printer-slow".into();
        manager
            .save(p.clone(), Some("fixture-secret".into()))
            .await
            .unwrap();
        let mut quick = profile(PrinterKind::Moonraker, &fast.address);
        quick.id = "printer-fast".into();
        quick.allow_control = true;
        manager
            .save(quick.clone(), Some("fixture-secret".into()))
            .await
            .unwrap();
        manager.refresh(Some(&quick.id)).await.unwrap();
        slow.delay_ms.store(1800, Ordering::Relaxed);
        let task_manager = manager.clone();
        let pending = tokio::spawn(async move { task_manager.refresh(Some("printer-slow")).await });
        tokio::time::timeout(Duration::from_secs(1), async {
            while slow.hits.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_millis(150), manager.view())
            .await
            .expect("view blocked by network")
            .unwrap();
        let control = tokio::time::timeout(
            Duration::from_millis(1200),
            manager.command(&quick.id, PrinterAction::Pause, false),
        )
        .await
        .expect("different printer blocked")
        .unwrap();
        assert!(control.confirmed);
        p.address = "http://127.0.0.1:1".into();
        tokio::time::timeout(
            Duration::from_millis(150),
            manager.save(p.clone(), Some("replacement-secret".into())),
        )
        .await
        .expect("save blocked by network")
        .unwrap();
        pending.await.unwrap().unwrap();
        let w = manager.view().await.unwrap();
        let status = &w
            .printers
            .iter()
            .find(|r| r.profile.id == p.id)
            .unwrap()
            .status;
        assert!(status.updated_at.is_none());
        assert_eq!(status.progress, None);
        assert_eq!(status.connection, "unconfigured");
    });
}

#[test]
fn credentials_are_bound_to_the_same_profile_revision() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let manager = PrinterManager::with_vault(dir.path(), Arc::new(MemoryVault::default())).unwrap();
    rt.block_on(async {
        let mut old = profile(PrinterKind::Moonraker, "http://127.0.0.1:1111");
        manager
            .save(old.clone(), Some("old-key".into()))
            .await
            .unwrap();
        let previous = manager.work(&old.id).await.unwrap();
        old.address = "http://127.0.0.1:2222".into();
        manager
            .save(old.clone(), Some("new-key".into()))
            .await
            .unwrap();
        let current = manager.work(&old.id).await.unwrap();
        assert_eq!(previous.secret.as_deref(), Some("old-key"));
        assert!(previous.profile.address.ends_with(":1111"));
        assert_eq!(current.secret.as_deref(), Some("new-key"));
        assert!(current.profile.address.ends_with(":2222"));
        assert!(manager.current(&previous).await.is_err());
        assert!(previous.cancelled.load(Ordering::Acquire));
    });
}
