use super::*;
#[test]
fn history_restore_preserves_enable_and_captures_current_content() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = page();
    save_extension(dir.path(), &p, 0, Origin::Desktop).unwrap();
    set_enabled(dir.path(), &p.id, true, 1).unwrap();
    p.version = "2.0.0".into();
    save_extension(dir.path(), &p, 2, Origin::Mcp).unwrap();
    let h = get_history(dir.path(), &p.id).unwrap();
    assert_eq!(h.revision, 3);
    assert_eq!(h.snapshots.len(), 1);
    assert_eq!(h.snapshots[0].version, "1.0.0");
    let saved = fs::read(dir.path().join("extensions.json")).unwrap();
    assert!(restore_extension(
        dir.path(),
        &p.id,
        &h.snapshots[0].snapshot_id,
        2,
        Origin::Desktop
    )
    .is_err());
    assert!(restore_extension(dir.path(), &p.id, "missing", 3, Origin::Desktop).is_err());
    assert_eq!(saved, fs::read(dir.path().join("extensions.json")).unwrap());
    let ws = restore_extension(
        dir.path(),
        &p.id,
        &h.snapshots[0].snapshot_id,
        3,
        Origin::Desktop,
    )
    .unwrap();
    assert_eq!(ws.revision, 4);
    assert!(ws.extensions[0].enabled);
    assert_eq!(ws.extensions[0].package.version, "1.0.0");
    assert_eq!(
        get_history(dir.path(), &p.id).unwrap().snapshots[0].version,
        "2.0.0"
    );
    assert!(serde_json::to_value(&ws).unwrap()["extensions"][0]
        .get("history")
        .is_none());
    set_enabled(dir.path(), &p.id, false, 4).unwrap();
    assert_eq!(get_history(dir.path(), &p.id).unwrap().snapshots.len(), 2);
    let ws = restore_extension(
        dir.path(),
        &p.id,
        &h.snapshots[0].snapshot_id,
        5,
        Origin::Mcp,
    )
    .unwrap();
    assert!(!ws.extensions[0].enabled);
}
#[test]
fn legacy_file_loads_without_history_and_same_content_does_not_capture() {
    let dir = tempfile::tempdir().unwrap();
    let p = page();
    let ws = save_extension(dir.path(), &p, 0, Origin::Desktop).unwrap();
    // This exact public representation is the pre-history 0.4 format.
    fs::write(
        dir.path().join("extensions.json"),
        serde_json::to_vec(&ws).unwrap(),
    )
    .unwrap();
    assert!(get_history(dir.path(), &p.id).unwrap().snapshots.is_empty());
    let original = fs::read(dir.path().join("extensions.json")).unwrap();
    assert!(restore_extension(dir.path(), &p.id, "missing", 1, Origin::Desktop).is_err());
    assert_eq!(
        original,
        fs::read(dir.path().join("extensions.json")).unwrap()
    );
    save_extension(dir.path(), &p, 1, Origin::Desktop).unwrap();
    assert!(get_history(dir.path(), &p.id).unwrap().snapshots.is_empty());
}
#[test]
fn history_retention_is_eight_and_global_quota_only_evicts_old_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = page();
    save_extension(dir.path(), &p, 0, Origin::Desktop).unwrap();
    for revision in 1..=10 {
        p.version = format!("{revision}.0.1");
        save_extension(dir.path(), &p, revision, Origin::Mcp).unwrap();
    }
    let h = get_history(dir.path(), &p.id).unwrap();
    assert_eq!(h.snapshots.len(), 8);
    assert_eq!(h.snapshots[0].version, "9.0.1");
    let mut ws = get_workspace(dir.path()).unwrap();
    let mut current_only = ws.clone();
    current_only.extensions[0].history.clear();
    let current_size = storage_bytes(&current_only).unwrap().len();
    let bytes = trim_history_to_fit(&mut ws, current_size + 1).unwrap();
    assert_eq!(ws.extensions.len(), 1);
    assert_eq!(ws.extensions[0].package.version, "10.0.1");
    assert!(ws.extensions[0].history.is_empty());
    assert!(bytes.len() <= current_size + 1);
    assert!(trim_history_to_fit(&mut ws, current_size - 1).is_err());
    assert_eq!(ws.extensions.len(), 1);
}
#[test]
fn concurrent_restore_has_one_winner_and_one_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = page();
    save_extension(dir.path(), &p, 0, Origin::Desktop).unwrap();
    p.version = "2".into();
    save_extension(dir.path(), &p, 1, Origin::Desktop).unwrap();
    let snap = get_history(dir.path(), &p.id).unwrap().snapshots[0]
        .snapshot_id
        .clone();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let root = dir.path().to_path_buf();
            let id = p.id.clone();
            let snapshot = snap.clone();
            let gate = barrier.clone();
            std::thread::spawn(move || {
                gate.wait();
                restore_extension(&root, &id, &snapshot, 2, Origin::Mcp).is_ok()
            })
        })
        .collect();
    assert_eq!(
        handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|ok| *ok)
            .count(),
        1
    );
    let h = get_history(dir.path(), &p.id).unwrap();
    assert_eq!(h.revision, 3);
    assert_eq!(h.snapshots.len(), 2);
}
#[test]
fn published_example_packages_validate_and_preview() {
    for source in [
        include_str!("../../../../examples/extensions/studio-overview.dsc.json"),
        include_str!("../../../../examples/extensions/counter-card.dsc.json"),
        include_str!("../../../../examples/extensions/day-clock.dsc.json"),
        include_str!("../../../../examples/extensions/panel-health.dsc.json"),
        include_str!("../../../../examples/extensions/token-stats.dsc.json"),
    ] {
        let package: ExtensionPackage = serde_json::from_str(source).unwrap();
        let validation = validate_extension(&package);
        assert!(validation.ok, "{:?}", validation.errors);
        for (theme, w, h) in [("light",640,480),("dark",1024,768),("light",480,640)] {
            let preview = preview_extension(&package, Some(theme), Some(w), Some(h)).unwrap();
            assert!(preview.ok && preview.sample, "{}: {:?}", package.id, preview.validation.errors);
        }
    }
}
use serde_json::json;
fn page() -> ExtensionPackage {
    template(ExtensionKind::DesktopPage, "test-page", "Test page").unwrap()
}
fn card() -> ExtensionPackage {
    template(ExtensionKind::DeviceCard, "test-card", "Test card").unwrap()
}
#[test]
fn templates_validate_and_new_packages_start_disabled() {
    let dir = tempfile::tempdir().unwrap();
    for p in [page(), card()] {
        assert!(validate_extension(&p).ok);
    }
    let first = save_extension(dir.path(), &page(), 0, Origin::Mcp).unwrap();
    assert_eq!(first.revision, 1);
    assert!(!first.extensions[0].enabled);
    assert_eq!(first.extensions[0].origin, Origin::Mcp);
    assert_eq!(get_workspace(dir.path()).unwrap().revision, 1);
}
#[test]
fn updates_preserve_enable_and_conflicts_are_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let p = page();
    save_extension(dir.path(), &p, 0, Origin::Desktop).unwrap();
    set_enabled(dir.path(), &p.id, true, 1).unwrap();
    let mut next = p.clone();
    next.name = "Edited".into();
    let updated = save_extension(dir.path(), &next, 2, Origin::Mcp).unwrap();
    assert!(updated.extensions[0].enabled);
    assert_eq!(updated.revision, 3);
    let bytes = fs::read(dir.path().join("extensions.json")).unwrap();
    assert!(save_extension(dir.path(), &p, 1, Origin::Desktop).is_err());
    assert!(remove_extension(dir.path(), &p.id, 1).is_err());
    assert_eq!(fs::read(dir.path().join("extensions.json")).unwrap(), bytes);
    assert!(remove_extension(dir.path(), &p.id, 3)
        .unwrap()
        .extensions
        .is_empty());
}
#[test]
fn unknown_fields_wrong_payloads_and_overlap_are_rejected() {
    let mut raw = serde_json::to_value(page()).unwrap();
    raw["script"] = json!("fetch('/auth')");
    assert!(serde_json::from_value::<ExtensionPackage>(raw).is_err());
    let mut p = page();
    p.card = card().card;
    assert!(!validate_extension(&p).ok);
    p.card = None;
    let b = p.page.as_mut().unwrap();
    b.widgets[1].layout = b.widgets[0].layout.clone();
    assert!(!validate_extension(&p).ok);
}
#[test]
fn invalid_lua_cannot_replace_working_package() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = card();
    save_extension(dir.path(), &p, 0, Origin::Desktop).unwrap();
    let bytes = fs::read(dir.path().join("extensions.json")).unwrap();
    p.card.as_mut().unwrap().source = "return {render=function(c) while true do end end}".into();
    let started = Instant::now();
    assert!(save_extension(dir.path(), &p, 1, Origin::Mcp).is_err());
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(fs::read(dir.path().join("extensions.json")).unwrap(), bytes);
}
#[test]
fn lua_has_no_file_network_process_or_print_capabilities() {
    let mut p = card();
    p.card.as_mut().unwrap().source="return {render=function(c) assert(io==nil and os==nil and require==nil and loadfile==nil and print==nil);return {width=c.width,height=c.height,background='#101010',nodes={{id='ok',type='text',x=0,y=0,text='safe'}}}end}".into();
    assert!(validate_extension(&p).ok);
}
#[test]
fn safe_svg_escapes_text_and_preview_is_synthetic() {
    let mut p = page();
    p.page.as_mut().unwrap().name = "<script>alert('x')</script>&".into();
    let result = preview_extension(&p, Some("dark"), Some(960), Some(640)).unwrap();
    let svg = result.svg.unwrap();
    assert!(result.ok && result.sample);
    assert!(!svg.contains("<script>"));
    assert!(svg.contains("&lt;script&gt;"));
    assert!(!svg.contains("foreignObject"));
    assert!(svg.contains("SYNTHETIC SAMPLE"));
    let c = preview_extension(&card(), Some("light"), Some(800), Some(480)).unwrap();
    assert!(c.ok && c.sample && c.scene.is_some());
    assert!(!c.svg.unwrap().contains("file://"));
}
#[test]
fn failed_read_preserves_corrupt_registry() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("extensions.json"), b"not-json").unwrap();
    assert!(get_workspace(dir.path()).is_err());
    assert!(save_extension(dir.path(), &page(), 0, Origin::Mcp).is_err());
    assert_eq!(
        fs::read(dir.path().join("extensions.json")).unwrap(),
        b"not-json"
    );
}
#[test]
fn independent_handles_are_serialized_with_real_file_locks() {
    let dir = tempfile::tempdir().unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let mut handles = vec![];
    for _ in 0..2 {
        let root = dir.path().to_path_buf();
        let gate = barrier.clone();
        handles.push(std::thread::spawn(move || {
            gate.wait();
            save_extension(&root, &page(), 0, Origin::Mcp).is_ok()
        }));
    }
    let count = handles
        .into_iter()
        .map(|h| h.join().unwrap())
        .filter(|ok| *ok)
        .count();
    assert_eq!(count, 1);
    assert_eq!(get_workspace(dir.path()).unwrap().revision, 1);
}
#[test]
fn lock_contention_has_a_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let held = lock(dir.path()).unwrap();
    let start = Instant::now();
    assert!(get_workspace(dir.path()).is_err());
    assert!(start.elapsed() < Duration::from_secs(2));
    drop(held);
    assert!(get_workspace(dir.path()).is_ok());
}
#[test]
fn package_size_and_unsupported_permissions_are_rejected() {
    let mut p = card();
    p.card
        .as_mut()
        .unwrap()
        .manifest
        .permissions
        .push("filesystem.read".into());
    assert!(!validate_extension(&p).ok);
    let mut p = page();
    p.description = "x".repeat(MAX_PACKAGE_BYTES);
    assert!(!validate_extension(&p).ok);
    assert!(preview_extension(&page(), Some("system"), None, None).is_err());
}

#[test]
fn new_card_has_two_surfaces_and_respects_explicit_density() {
    let mut pkg = card();
    for (density, date, bar, remaining) in [
        (None, true, true, true),
        (Some("compact"), false, false, false),
        (Some("standard"), true, false, false),
        (Some("detailed"), true, true, true),
    ] {
        if let Some(value) = density {
            let card = pkg.card.as_mut().unwrap();
            let setting = card.manifest.settings.iter_mut().find(|v| v.key == "dscDensity").unwrap();
            setting.default = Some(json!(value));
        }
        for (surface, w, h, theme) in [("preview", 471, 245, "dark"), ("detail", 768, 1024, "light")] {
            let rendered = preview_surface(&pkg, Some(theme), Some(w), Some(h), Some(surface)).unwrap();
            assert!(rendered.ok, "{density:?} {surface}: {:?}", rendered.validation.errors);
            let nodes = rendered.scene.unwrap().nodes;
            let has = |id: &str| nodes.iter().any(|n| n.id == id);
            assert!(has("time"));
            assert_eq!(has("date"), date);
            assert_eq!(has("day"), bar || surface == "detail");
            assert_eq!(has("remaining"), remaining && surface == "detail");
        }
    }
}
