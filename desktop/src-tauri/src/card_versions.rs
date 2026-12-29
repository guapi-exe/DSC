//! Local card history. An entry is code + manifest only: no credentials, runtime
//! state or telemetry. Versions are committed atomically with the active card.
use crate::{model::*, package, store, Backend};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::State;

const LIMIT: usize = 5;
const TOTAL_BYTES: usize = 3 * 1024 * 1024;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub manifest: CardManifest,
    pub source: String,
    pub saved_at: u64,
    #[serde(default)]
    pub protected: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    #[serde(default)]
    pub entries: Vec<Snapshot>,
    #[serde(default)]
    pub pinned: Option<String>,
}
#[derive(Deserialize)]
struct Known {
    manifest: CardManifest,
    sha256: String,
}
fn hash(source: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(source.replace("\r\n", "\n").as_bytes())
    )
}
fn identity(m: &CardManifest, source: &str) -> String {
    let mut h = Sha256::new();
    h.update(serde_json::to_vec(m).expect("serializable card"));
    h.update(hash(source));
    format!("{:x}", h.finalize())
}
fn known(m: &CardManifest, source: &str) -> bool {
    static RELEASES: OnceLock<Vec<Known>> = OnceLock::new();
    let digest = hash(source);
    RELEASES
        .get_or_init(|| {
            serde_json::from_str(include_str!("../../../protocol/card-history.json"))
                .expect("built-in ledger")
        })
        .iter()
        .any(|k| k.sha256 == digest && json!(k.manifest) == json!(m))
}
fn snapshot(card: &InstalledCard, protected: bool) -> Option<Snapshot> {
    Some(Snapshot {
        manifest: card.manifest.clone(),
        source: card.source.clone()?,
        saved_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        protected,
    })
}
fn keep(hist: &mut History, item: Snapshot) {
    let key = identity(&item.manifest, &item.source);
    if hist
        .entries
        .iter()
        .any(|v| identity(&v.manifest, &v.source) == key)
    {
        return;
    }
    hist.entries.insert(0, item);
    while hist.entries.len() > LIMIT {
        let Some(idx) = hist.entries.iter().rposition(|v| !v.protected) else {
            break;
        };
        hist.entries.remove(idx);
    }
}
pub fn bound(p: &mut Persisted) -> Result<()> {
    let mut bytes = 0;
    let mut oldest = Vec::new();
    for (id, h) in &p.card_versions {
        for (i, v) in h.entries.iter().enumerate() {
            let size = v.source.len()
                + serde_json::to_vec(&v.manifest)
                    .map_err(|e| e.to_string())?
                    .len();
            bytes += size;
            if !v.protected && i > 0 {
                oldest.push((v.saved_at, id.clone(), i, size));
            }
        }
    }
    if bytes <= TOTAL_BYTES {
        return Ok(());
    }
    oldest.sort_by_key(|v| v.0);
    let mut drop = std::collections::HashSet::new();
    for (_, id, i, size) in oldest {
        drop.insert((id, i));
        bytes -= size;
        if bytes <= TOTAL_BYTES {
            break;
        }
    }
    if bytes > TOTAL_BYTES {
        return Err("历史版本空间不足，请先导出并清理旧版本；当前卡片未替换".into());
    }
    for (id, h) in &mut p.card_versions {
        let mut i = 0;
        h.entries.retain(|_| {
            let ok = !drop.contains(&(id.clone(), i));
            i += 1;
            ok
        });
    }
    Ok(())
}
fn same(a: &InstalledCard, b: &InstalledCard) -> bool {
    (a.source == b.source
        || hash(a.source.as_deref().unwrap_or_default())
            == hash(b.source.as_deref().unwrap_or_default()))
        && json!(a.manifest) == json!(b.manifest)
}
// Compare only code, not the settings changed by a slider or a sync.
pub fn record(before: &AppState, next: &mut Persisted) -> Result<()> {
    let mut changed = false;
    for card in &before.cards {
        let id = &card.manifest.id;
        let Some(new) = next.state.cards.iter().find(|c| c.manifest.id == *id) else {
            continue;
        };
        if same(card, new) {
            continue;
        }
        if let Some(s) = snapshot(card, false) {
            keep(next.card_versions.entry(id.clone()).or_default(), s);
            changed = true;
        }
    }
    if changed {
        bound(next)?;
    }
    Ok(())
}
fn preferences(manifest: &CardManifest, current: &Object) -> Object {
    let mut prefs = store::merge_defaults(manifest, &Object::new());
    for spec in &manifest.settings {
        if let Some(v) = current
            .get(&spec.key)
            .filter(|v| store::validate_setting(spec, v).is_ok())
        {
            prefs.insert(spec.key.clone(), v.clone());
        }
    }
    prefs
}
fn resource(folder: &Path, id: &str) -> Result<(CardManifest, String)> {
    if !store::BUILTINS.contains(&id) {
        return Err("不是随附卡片".into());
    }
    let folder = folder.join(id);
    let manifest: CardManifest = serde_json::from_slice(&store::read_bounded(
        &folder.join("manifest.json"),
        64 * 1024,
    )?)
    .map_err(|_| "内置卡片清单无效")?;
    if manifest.id != id {
        return Err("内置卡片标识不一致".into());
    }
    let source = String::from_utf8(store::read_bounded(
        &folder.join("card.lua"),
        store::MAX_SOURCE,
    )?)
    .map_err(|_| "脚本不是 UTF-8")?;
    store::validate_manifest(&manifest)?;
    store::validate_source(&source)?;
    Ok((manifest, source))
}
pub fn startup(
    card: &mut InstalledCard,
    manifest: CardManifest,
    source: String,
    hist: &mut History,
) -> Result<()> {
    let key = identity(&manifest, &source);
    if let Some(old) = card.source.as_deref() {
        let prior = identity(&card.manifest, old);
        if prior != key {
            let shipped = known(&card.manifest, old);
            if shipped && hist.pinned.as_deref() == Some(prior.as_str()) && card.builtin {
                return Ok(());
            }
            // Unknown edits are kept for export as unprivileged custom cards. They
            // cannot impersonate a built-in merely by changing a local JSON flag.
            if let Some(s) = snapshot(card, !shipped) {
                keep(hist, s);
            }
        }
    }
    hist.pinned = None;
    card.settings = preferences(&manifest, &card.settings);
    card.manifest = manifest;
    card.source = Some(source);
    card.builtin = true;
    store::validate_settings(&card.manifest, &card.settings)
}
fn allowed(
    card: &InstalledCard,
    m: &CardManifest,
    src: &str,
    bundled: Option<&(CardManifest, String)>,
) -> bool {
    if card.manifest.id != m.id {
        return false;
    }
    if !card.builtin && !store::BUILTINS.contains(&m.id.as_str()) {
        return true;
    }
    bundled.is_some_and(|(m0, s0)| identity(m, src) == identity(m0, s0)) || known(m, src)
}
fn report(st: &store::Store, id: &str) -> Result<Value> {
    let card = crate::find_card(&st.persisted.state, id)?;
    let src = card.source.as_deref().ok_or("缺少当前脚本")?;
    let bundled = if card.builtin {
        resource(&st.builtin_dir, id).ok()
    } else {
        None
    };
    let code = identity(&card.manifest, src);
    let hist = st.persisted.card_versions.get(id);
    let entries=hist.into_iter().flat_map(|h|h.entries.iter()).map(|v|{
        let key=identity(&v.manifest,&v.source);
        json!({"key":key,"version":v.manifest.version,"sha256":hash(&v.source),"savedAt":v.saved_at,
         "bytes":v.source.len(),"protected":v.protected,"restore":key!=code && allowed(card,&v.manifest,&v.source,bundled.as_ref())})
    }).collect::<Vec<_>>();
    let release=bundled.as_ref().map(|(m,s)|json!({"version":m.version,"sha256":hash(s),"key":identity(m,s),"different":identity(m,s)!=code}));
    Ok(
        json!({"id":id,"version":card.manifest.version,"sha256":hash(src),"bytes":src.len(),"revision":package::revision(Some(card))?,
        "pinned":hist.and_then(|h|h.pinned.as_ref())==Some(&code),"history":entries,"release":release}),
    )
}
#[tauri::command]
pub fn card_version_info(backend: State<'_, Backend>, id: String) -> Result<Value> {
    let st = backend.lock()?;
    report(&st, &id)
}
#[tauri::command]
pub async fn card_device_metrics(backend: State<'_, Backend>) -> Result<Value> {
    let state = backend.snapshot()?;
    if !state.device.connected || state.demo_mode {
        return Err("请先连接屏幕".into());
    }
    let metrics = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        crate::device_sync::call(&state, reqwest::Method::GET, "/v1/cards/metrics", None),
    )
    .await
    .map_err(|_| "读取卡片性能超时")??;
    if backend.lock()?.persisted.state.device.id != state.device.id {
        return Err("设备已切换".into());
    }
    if !metrics["cards"].is_object() {
        return Err("此固件尚不支持卡片性能统计".into());
    }
    Ok(metrics)
}
fn entry<'a>(p: &'a Persisted, id: &str, key: &str) -> Result<&'a Snapshot> {
    p.card_versions
        .get(id)
        .and_then(|h| {
            h.entries
                .iter()
                .find(|v| v.manifest.id == id && identity(&v.manifest, &v.source) == key)
        })
        .ok_or_else(|| "历史版本已变化，请重新查看".into())
}
#[tauri::command]
pub fn export_card_version(
    backend: State<'_, Backend>,
    id: String,
    key: String,
    path: String,
) -> Result<()> {
    let item = {
        let st = backend.lock()?;
        let _ = crate::find_card(&st.persisted.state, &id)?;
        entry(&st.persisted, &id, &key)?.clone()
    };
    package::export(Path::new(&path), &item.manifest, &item.source)
}
#[tauri::command]
pub fn forget_card_version(
    backend: State<'_, Backend>,
    id: String,
    key: String,
    revision: String,
) -> Result<AppState> {
    backend.change(|p| {
        let card = crate::find_card(&p.state, &id)?;
        if package::revision(Some(card))? != revision {
            return Err("卡片已变化，请重新查看".into());
        }
        entry(p, &id, &key)?;
        if let Some(h) = p.card_versions.get_mut(&id) {
            h.entries
                .retain(|v| identity(&v.manifest, &v.source) != key);
        }
        Ok(())
    })
}
fn apply(
    p: &mut Persisted,
    dir: &Path,
    id: &str,
    key: &str,
    revision: &str,
    release: bool,
) -> Result<()> {
    let current = crate::find_card(&p.state, id)?;
    if package::revision(Some(current))? != revision {
        return Err("卡片已变化，请重新查看版本".into());
    }
    let bundled = if current.builtin {
        Some(resource(dir, id)?)
    } else {
        None
    };
    let (manifest, source) = if release {
        let (m, s) = bundled.as_ref().ok_or("此卡片需从本地文件安装新版本")?;
        if identity(m, s) != key {
            return Err("随附版本已变化，请重新检查".into());
        }
        (m.clone(), s.clone())
    } else {
        let v = entry(p, id, key)?;
        (v.manifest.clone(), v.source.clone())
    };
    if !allowed(current, &manifest, &source, bundled.as_ref()) {
        return Err("已保护本地修改。请先导出，以新标识安装为自定义卡片".into());
    }
    store::validate_manifest(&manifest)?;
    store::validate_source(&source)?;
    let mut card = current.clone();
    card.manifest = manifest;
    card.source = Some(source.clone());
    card.last_error = None;
    card.settings = preferences(&card.manifest, &card.settings);
    store::validate_settings(&card.manifest, &card.settings)?;
    if same(current, &card) {
        return Err("已是当前版本".into());
    }
    let defaults = store::merge_defaults(&card.manifest, &Object::new());
    let mut candidate = card.clone();
    for prefs in [&card.settings, &defaults] {
        candidate.settings = prefs.clone();
        for (w, h, surface) in [(548, 322, "preview"), (1024, 768, "detail")] {
            if surface == "preview" && !candidate.manifest.surfaces.iter().any(|v| v == surface) {
                continue;
            }
            let mut context = card_context(&p.state, &candidate, Object::new(), w, h);
            context["surface"] = json!(surface);
            lua_check(&source, context)?;
        }
        if defaults == card.settings {
            break;
        }
    }
    p.card_versions.entry(id.into()).or_default().pinned = if current.builtin && !release {
        Some(key.into())
    } else {
        None
    };
    *p.state
        .cards
        .iter_mut()
        .find(|c| c.manifest.id == id)
        .ok_or("找不到卡片")? = card;
    p.card_states.remove(id);
    Ok(())
}
fn lua_check(source: &str, ctx: Value) -> Result<()> {
    crate::lua::render(source, ctx, None)
        .map(|_| ())
        .map_err(|e| format!("版本预检失败，保留当前卡片：{e}"))
}
#[tauri::command]
pub fn apply_card_version(
    backend: State<'_, Backend>,
    id: String,
    key: String,
    revision: String,
    release: bool,
) -> Result<AppState> {
    let dir = backend.lock()?.builtin_dir.clone();
    backend.change(|p| apply(p, &dir, &id, &key, &revision, release))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shipped() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cards")
    }
    fn installed(st: &store::Store, id: &str) -> InstalledCard {
        crate::find_card(&st.persisted.state, id).unwrap().clone()
    }
    #[test]
    fn local_edits_are_recoverable_but_cannot_take_over_builtin_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let cards = shipped();
        let mut st = store::Store::open(dir.path(), &cards).unwrap();
        let mut local = installed(&st, "clock");
        let original = local.source.clone();
        local.source.as_mut().unwrap().push_str("\n-- user version");
        local
            .settings
            .insert("dscDensity".into(), json!("detailed"));
        local.enabled = false;
        *st.persisted
            .state
            .cards
            .iter_mut()
            .find(|c| c.manifest.id == "clock")
            .unwrap() = local.clone();
        st.save().unwrap();
        drop(st);
        let mut st = store::Store::open(dir.path(), &cards).unwrap();
        let current = installed(&st, "clock");
        assert_eq!(current.source, original);
        assert!(!current.enabled);
        assert_eq!(current.settings["dscDensity"], "detailed");
        let v = report(&st, "clock").unwrap();
        let item = &v["history"][0];
        assert_eq!(item["protected"], true);
        assert_eq!(item["restore"], false);
        let key = item["key"].as_str().unwrap();
        assert_eq!(
            entry(&st.persisted, "clock", key).unwrap().source,
            local.source.unwrap()
        );
        let prior = std::fs::read(&st.file).unwrap();
        assert!(st
            .change(|p| apply(
                p,
                &cards,
                "clock",
                key,
                v["revision"].as_str().unwrap(),
                false
            ))
            .is_err());
        assert_eq!(prior, std::fs::read(&st.file).unwrap());
    }
    #[test]
    fn custom_rollback_survives_restart_and_keeps_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let cards = shipped();
        let mut st = store::Store::open(dir.path(), &cards).unwrap();
        let mut custom = installed(&st, "clock");
        custom.builtin = false;
        custom.manifest.id = "my-watch".into();
        let original = custom.source.clone();
        st.change(|p| {
            p.state.cards.push(custom);
            Ok(())
        })
        .unwrap();
        st.change(|p| {
            let card = p
                .state
                .cards
                .iter_mut()
                .find(|c| c.manifest.id == "my-watch")
                .unwrap();
            card.source.as_mut().unwrap().push_str("\n-- revision two");
            card.settings.insert("dscEvery".into(), json!("30"));
            Ok(())
        })
        .unwrap();
        let v = report(&st, "my-watch").unwrap();
        let key = v["history"][0]["key"].as_str().unwrap();
        assert!(st
            .change(|p| apply(p, &cards, "my-watch", key, "outdated", false))
            .is_err());
        st.change(|p| {
            apply(
                p,
                &cards,
                "my-watch",
                key,
                v["revision"].as_str().unwrap(),
                false,
            )
        })
        .unwrap();
        drop(st);
        let st = store::Store::open(dir.path(), &cards).unwrap();
        let c = installed(&st, "my-watch");
        assert_eq!(c.source, original);
        assert_eq!(c.settings["dscEvery"], "30");
        let v = report(&st, "my-watch").unwrap();
        assert_eq!(v["history"][0]["restore"], true);
        assert_ne!(v["sha256"], v["history"][0]["sha256"]);
    }
    #[test]
    fn known_releases_can_be_pinned_across_restarts() {
        // A release archive is optional in source-only checkouts.
        let Ok(path) = std::env::var("DSC_PREVIOUS_CARDS") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let cards = shipped();
        let prior = store::Store::open(dir.path(), Path::new(&path)).unwrap();
        drop(prior);
        for id in [
            "clock",
            "system",
            "ai-usage",
            "notes",
            "pc-monitor",
            "weather",
            "printers",
        ] {
            let mut st = store::Store::open(dir.path(), &cards).unwrap();
            let info = report(&st, id).unwrap();
            let entry = &info["history"][0];
            assert_eq!(entry["restore"], true, "{id}");
            let key = entry["key"].as_str().unwrap();
            st.change(|p| {
                apply(
                    p,
                    &cards,
                    id,
                    key,
                    info["revision"].as_str().unwrap(),
                    false,
                )
            })
            .unwrap();
            drop(st);
            let mut st = store::Store::open(dir.path(), &cards).unwrap();
            let info = report(&st, id).unwrap();
            assert_eq!(info["pinned"], true, "{id}");
            let latest = info["release"]["key"].as_str().unwrap();
            st.change(|p| {
                apply(
                    p,
                    &cards,
                    id,
                    latest,
                    info["revision"].as_str().unwrap(),
                    true,
                )
            })
            .unwrap();
            assert_eq!(report(&st, id).unwrap()["release"]["different"], false);
        }
    }
}
