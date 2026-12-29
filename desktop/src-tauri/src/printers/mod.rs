pub mod discovery;
pub mod cloud;
mod discovery_interfaces;
mod http;
mod mqtt;
pub mod types;
use crate::model::{now, Result};
use futures_util::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
pub use types::*;
pub mod screen;

pub trait SecretVault: Send + Sync {
    fn get(&self, id: &str) -> Result<Option<String>>;
    fn set(&self, id: &str, value: &str) -> Result<()>;
}
struct WindowsVault;
impl SecretVault for WindowsVault {
    fn get(&self, id: &str) -> Result<Option<String>> {
        crate::secrets::get(&format!("printer-{id}"))
    }
    fn set(&self, id: &str, value: &str) -> Result<()> {
        crate::secrets::set(&format!("printer-{id}"), value)
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedPrinter {
    profile: PrinterProfile,
    status: PrinterSnapshot,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    #[serde(default)]
    printers: Vec<SavedPrinter>,
    #[serde(default)]
    events: Vec<PrinterEvent>,
}
#[derive(Default)]
struct Schedule {
    failures: u32,
    next: Option<Instant>,
}
struct Inner {
    saved: Saved,
    raw: HashMap<String, Value>,
    schedule: HashMap<String, Schedule>,
    gates: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
    cancellations: HashMap<String, Arc<AtomicBool>>,
    revisions: HashMap<String, u64>,
    revision: u64,
}
#[derive(Clone)]
struct Work {
    profile: PrinterProfile,
    status: PrinterSnapshot,
    raw: Value,
    secret: Option<String>,
    revision: u64,
    cancelled: Arc<AtomicBool>,
}
pub struct PrinterManager {
    file: PathBuf,
    vault: Arc<dyn SecretVault>,
    inner: tokio::sync::Mutex<Inner>,
}
impl PrinterManager {
    pub fn open(dir: &Path) -> Result<Self> {
        Self::with_vault(dir, Arc::new(WindowsVault))
    }
    fn with_vault(dir: &Path, vault: Arc<dyn SecretVault>) -> Result<Self> {
        let file = dir.join("printers.json");
        let mut saved: Saved = if file.exists() {
            serde_json::from_slice(&crate::store::read_bounded(&file, 2 * 1024 * 1024)?)
                .map_err(|_| "打印机配置文件损坏，已保留原文件".to_string())?
        } else {
            Saved::default()
        };
        if saved.printers.len() > 16 || saved.events.len() > 100 {
            return Err("打印机配置超出限制".into());
        }
        for p in &mut saved.printers {
            validate(&mut p.profile)?;
            p.status.connection = if p.status.updated_at.is_some() {
                "offline"
            } else {
                "unconfigured"
            }
            .into();
            p.status.stale = true;
            p.status.capabilities.clear();
        }
        let cancellations = saved
            .printers
            .iter()
            .map(|p| (p.profile.id.clone(), Arc::new(AtomicBool::new(false))))
            .collect();
        let revisions = saved
            .printers
            .iter()
            .map(|p| (p.profile.id.clone(), 0))
            .collect();
        Ok(Self {
            file,
            vault,
            inner: tokio::sync::Mutex::new(Inner {
                saved,
                raw: HashMap::new(),
                schedule: HashMap::new(),
                gates: HashMap::new(),
                cancellations,
                revisions,
                revision: 0,
            }),
        })
    }
    fn workspace(&self, inner: &Inner) -> Result<PrinterWorkspace> {
        let mut printers = vec![];
        for p in &inner.saved.printers {
            printers.push(PrinterRecord {
                profile: p.profile.clone(),
                status: p.status.clone(),
                secret_configured: self.vault.get(&p.profile.id)?.is_some(),
            });
        }
        Ok(PrinterWorkspace {
            printers,
            events: inner.saved.events.clone(),
        })
    }
    fn persist(&self, saved: &Saved) -> Result<()> {
        crate::store::atomic_json(&self.file, saved)
    }
    pub(crate) async fn hub_states(&self)->Vec<(String,String)>{
        self.inner.lock().await.saved.printers.iter().filter(|p|p.profile.enabled&&!p.status.stale&&p.status.connection=="online")
            .map(|p|(p.profile.id.clone(),p.status.state.clone())).collect()
    }
    pub async fn view(&self) -> Result<PrinterWorkspace> {
        self.workspace(&*self.inner.lock().await)
    }
    async fn gate(&self, id: &str) -> Result<Arc<tokio::sync::Mutex<()>>> {
        let mut inner = self.inner.lock().await;
        if !inner.saved.printers.iter().any(|p| p.profile.id == id) {
            return Err("打印机不存在".into());
        }
        Ok(inner
            .gates
            .entry(id.into())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone())
    }
    async fn work(&self, id: &str) -> Result<Work> {
        let inner = self.inner.lock().await;
        let p = inner
            .saved
            .printers
            .iter()
            .find(|p| p.profile.id == id)
            .ok_or("打印机不存在")?;
        Ok(Work {
            profile: p.profile.clone(),
            status: p.status.clone(),
            secret: self.vault.get(id)?,
            raw: inner.raw.get(id).cloned().unwrap_or(json!({})),
            revision: *inner.revisions.get(id).unwrap_or(&0),
            cancelled: inner
                .cancellations
                .get(id)
                .cloned()
                .unwrap_or_else(|| Arc::new(AtomicBool::new(false))),
        })
    }
    fn matches(inner: &Inner, w: &Work) -> bool {
        inner.revisions.get(&w.profile.id) == Some(&w.revision)
            && inner.saved.printers.iter().any(|p| p.profile == w.profile)
    }
    async fn current(&self, w: &Work) -> Result<()> {
        if Self::matches(&*self.inner.lock().await, w) {
            Ok(())
        } else {
            Err("打印机配置已更新，旧请求结果已丢弃".into())
        }
    }
    pub async fn save(
        &self,
        mut profile: PrinterProfile,
        secret: Option<String>,
    ) -> Result<PrinterWorkspace> {
        if profile.id.is_empty() {
            profile.id = format!("printer-{}", chrono::Utc::now().timestamp_micros());
        }
        validate(&mut profile)?;
        if secret
            .as_ref()
            .is_some_and(|s| s.len() > 2048 || s.contains(['\r', '\n', '\0']))
        {
            return Err("凭据格式无效".into());
        }
        let mut inner = self.inner.lock().await;
        let existing = inner
            .saved
            .printers
            .iter()
            .position(|p| p.profile.id == profile.id);
        if existing.is_none() && inner.saved.printers.len() >= 16 {
            return Err("最多保存16台打印机".into());
        }
        let same_bambu_identity = existing.is_some_and(|i| {
            let old = &inner.saved.printers[i].profile;
            old.kind == PrinterKind::Bambu
                && profile.kind == PrinterKind::Bambu
                && old.serial == profile.serial
                && !old.certificate_fingerprint.is_empty()
        });
        if profile.kind == PrinterKind::Bambu {
            profile.certificate_fingerprint = existing
                .filter(|&i| {
                    let old = &inner.saved.printers[i].profile;
                    old.kind == PrinterKind::Bambu && old.serial == profile.serial
                })
                .map(|i| inner.saved.printers[i].profile.certificate_fingerprint.clone())
                .unwrap_or_default();
        }
        let changed_endpoint = existing.is_some_and(|i| {
            let old = &inner.saved.printers[i].profile;
            old.address != profile.address
                || old.serial != profile.serial
                || old.kind != profile.kind
        });
        if changed_endpoint && !same_bambu_identity && secret.is_none() {
            return Err(
                "地址/协议/序列号已变化，请重新输入凭据或明确清空；不自动把旧凭据发给新设备".into(),
            );
        }
        let previous = self.vault.get(&profile.id)?;
        let mut next = inner.saved.clone();
        let status = if let Some(i) = existing.filter(|_| !changed_endpoint) {
            let mut s = next.printers[i].status.clone();
            s.capabilities.clear();
            s.stale = true;
            s.connection = if s.updated_at.is_some() {
                "offline"
            } else {
                "unconfigured"
            }
            .into();
            s
        } else {
            PrinterSnapshot::empty(&profile.id)
        };
        let saved = SavedPrinter {
            profile: profile.clone(),
            status,
        };
        if let Some(i) = existing {
            next.printers[i] = saved;
        } else {
            next.printers.push(saved);
        }
        if let Some(key) = secret.as_deref() {
            self.vault.set(&profile.id, key)?;
        }
        if let Err(e) = self.persist(&next) {
            if secret.is_some() {
                let _ = self
                    .vault
                    .set(&profile.id, previous.as_deref().unwrap_or(""));
            }
            return Err(e);
        }
        inner.saved = next;
        if let Some(cancelled) = inner
            .cancellations
            .insert(profile.id.clone(), Arc::new(AtomicBool::new(false)))
        {
            cancelled.store(true, Ordering::Release);
        }
        inner.raw.remove(&profile.id);
        inner.schedule.remove(&profile.id);
        inner.revision += 1;
        let revision = inner.revision;
        inner.revisions.insert(profile.id.clone(), revision);
        self.workspace(&inner)
    }
    pub async fn remove(&self, id: &str) -> Result<PrinterWorkspace> {
        let mut inner = self.inner.lock().await;
        if !inner.saved.printers.iter().any(|p| p.profile.id == id) {
            return Err("打印机不存在".into());
        }
        let previous = self.vault.get(id)?;
        self.vault.set(id, "")?;
        let mut next = inner.saved.clone();
        next.printers.retain(|p| p.profile.id != id);
        next.events.retain(|e| e.printer_id != id);
        if let Err(e) = self.persist(&next) {
            let _ = self.vault.set(id, previous.as_deref().unwrap_or(""));
            return Err(e);
        }
        inner.saved = next;
        if let Some(cancelled) = inner.cancellations.remove(id) {
            cancelled.store(true, Ordering::Release);
        }
        inner.raw.remove(id);
        inner.schedule.remove(id);
        inner.gates.remove(id);
        inner.revisions.remove(id);
        inner.revision += 1;
        self.workspace(&inner)
    }
    async fn fetch(&self, w: &Work) -> Result<(PrinterSnapshot, Option<Value>)> {
        let p = &w.profile;
        let key = w.secret.clone();
        if p.kind == PrinterKind::Bambu {
            let key = key.ok_or("Bambu访问码未配置")?;
            let (s, raw, _) = mqtt::poll(
                p.clone(),
                key,
                w.raw.clone(),
                None,
                Some(w.cancelled.clone()),
            )
            .await?;
            Ok((s, Some(raw)))
        } else {
            if p.kind == PrinterKind::Octoprint && key.is_none() {
                return Err("OctoPrint API凭据未配置".into());
            }
            let mut client = http::Http::new(p, key).await?;
            Ok((client.status(p).await?, None))
        }
    }
    async fn pair_certificate(&self, w: &mut Work) -> Result<()> {
        if w.profile.kind != PrinterKind::Bambu
            || !w.profile.certificate_fingerprint.is_empty()
            || w.secret.is_none()
        {
            return Ok(());
        }
        // The discovery handshake has no MQTT credentials. Persist its identity
        // before opening the authenticated, strictly pinned MQTT connection.
        let certificate = mqtt::probe(w.profile.address.clone()).await?;
        let mut inner = self.inner.lock().await;
        if !Self::matches(&inner, w) {
            return Err("打印机配置已更新".into());
        }
        let mut next = inner.saved.clone();
        let printer = next
            .printers
            .iter_mut()
            .find(|p| p.profile.id == w.profile.id)
            .ok_or("打印机已删除")?;
        printer.profile.certificate_fingerprint = certificate.fingerprint.clone();
        self.persist(&next)?;
        inner.saved = next;
        w.profile.certificate_fingerprint = certificate.fingerprint;
        Ok(())
    }
    async fn poll_one(&self, id: &str, background: bool) -> Result<()> {
        let gate = self.gate(id).await?;
        let _guard = if background {
            match gate.try_lock_owned() {
                Ok(g) => g,
                Err(_) => return Ok(()),
            }
        } else {
            gate.lock_owned().await
        };
        let mut w = self.work(id).await?;
        if !w.profile.enabled {
            return Ok(());
        }
        let result = match self.pair_certificate(&mut w).await {
            Ok(()) => self.fetch(&w).await,
            Err(error) => Err(error),
        };
        let mut inner = self.inner.lock().await;
        if !Self::matches(&inner, &w) {
            return Ok(());
        }
        let index = inner
            .saved
            .printers
            .iter()
            .position(|p| p.profile.id == id)
            .ok_or("打印机已删除")?;
        let failures = match result {
            Ok((s, raw)) => {
                inner.saved.printers[index].status = s;
                if let Some(raw) = raw {
                    inner.raw.insert(id.into(), raw);
                }
                0
            }
            Err(error) => {
                let failures = inner
                    .schedule
                    .get(id)
                    .map_or(1, |s| s.failures.saturating_add(1));
                inner.saved.printers[index]
                    .status
                    .failure_with_retry(&error, failures);
                failures
            }
        };
        inner.schedule.insert(
            id.into(),
            Schedule {
                failures,
                next: Some(Instant::now() + backoff(w.profile.poll_interval_seconds, failures)),
            },
        );
        self.persist(&inner.saved)
    }
    pub async fn refresh(&self, id: Option<&str>) -> Result<PrinterWorkspace> {
        let ids = {
            let inner = self.inner.lock().await;
            if id.is_some_and(|id| !inner.saved.printers.iter().any(|p| p.profile.id == id)) {
                return Err("打印机不存在".into());
            }
            inner
                .saved
                .printers
                .iter()
                .filter(|p| id.is_none_or(|id| p.profile.id == id))
                .map(|p| p.profile.id.clone())
                .collect::<Vec<_>>()
        };
        let results = stream::iter(ids)
            .map(|id| async move { self.poll_one(&id, false).await })
            .buffer_unordered(4)
            .collect::<Vec<_>>()
            .await;
        for r in results {
            r?;
        }
        self.view().await
    }
    pub async fn tick(&self) {
        let ids = {
            let inner = self.inner.lock().await;
            inner
                .saved
                .printers
                .iter()
                .filter(|p| {
                    p.profile.enabled
                        && inner
                            .schedule
                            .get(&p.profile.id)
                            .and_then(|s| s.next)
                            .is_none_or(|t| t <= Instant::now())
                })
                .map(|p| p.profile.id.clone())
                .collect::<Vec<_>>()
        };
        let _ = stream::iter(ids)
            .map(|id| async move { self.poll_one(&id, true).await })
            .buffer_unordered(4)
            .collect::<Vec<_>>()
            .await;
    }
    pub async fn files(&self, id: &str) -> Result<PrinterFiles> {
        let _guard = self.gate(id).await?.lock_owned().await;
        let w = self.work(id).await?;
        let p = &w.profile;
        if p.kind == PrinterKind::Bambu {
            return Ok(PrinterFiles {
                supported: false,
                message: "Bambu MQTT不提供任务文件列表；本版本不实现FTPS，不猜测文件".into(),
                files: vec![],
            });
        }
        if !p.enabled {
            return Err("请先启用该打印机监控".into());
        }
        let key = w.secret.clone();
        if p.kind == PrinterKind::Octoprint && key.is_none() {
            return Err("OctoPrint API凭据未配置".into());
        }
        let mut client = http::Http::new(p, key).await?;
        let files = client.files(p).await?;
        self.current(&w).await?;
        Ok(files)
    }
    pub async fn command(
        &self,
        id: &str,
        action: PrinterAction,
        confirmed: bool,
    ) -> Result<PrinterCommandResult> {
        let _guard = self.gate(id).await?.lock_owned().await;
        let w = self.work(id).await?;
        let result = self.execute(&w, &action, confirmed).await;
        let mut inner = self.inner.lock().await;
        if !Self::matches(&inner, &w) {
            return Err("命令期间打印机配置已更新，旧响应未写入；请检查设备实际状态".into());
        }
        let index = inner
            .saved
            .printers
            .iter()
            .position(|p| p.profile.id == id)
            .ok_or("打印机已删除")?;
        let (outcome, message) = match &result {
            Ok((r, _)) => (
                if r.confirmed {
                    "success"
                } else if r.accepted {
                    "sent"
                } else {
                    "rejected"
                },
                r.message.clone(),
            ),
            Err(e) => ("error", e.clone()),
        };
        if let Ok((r, raw)) = &result {
            inner.saved.printers[index].status = r.snapshot.clone();
            if let Some(raw) = raw {
                inner.raw.insert(id.into(), raw.clone());
            }
        } else if let Err(e) = &result {
            if e.contains("连接") || e.contains("超时") || e.contains("证书") || e.contains("认证")
            {
                inner.saved.printers[index].status.failure_with_retry(e, 1);
            }
        }
        inner.saved.events.insert(
            0,
            PrinterEvent {
                id: format!("event-{}", chrono::Utc::now().timestamp_micros()),
                printer_id: id.into(),
                at: now(),
                action: action.label().into(),
                outcome: outcome.into(),
                message,
            },
        );
        inner.saved.events.truncate(100);
        self.persist(&inner.saved)?;
        result.map(|(r, _)| r)
    }
    async fn execute(
        &self,
        w: &Work,
        a: &PrinterAction,
        confirmed: bool,
    ) -> Result<(PrinterCommandResult, Option<Value>)> {
        let p = &w.profile;
        authorize(p, &w.status, a, confirmed)?;
        let key = w.secret.clone();
        if p.kind == PrinterKind::Bambu {
            let key = key.ok_or("Bambu访问码未配置")?;
            self.current(w).await?;
            let (_, raw, result) = mqtt::poll(
                p.clone(),
                key,
                w.raw.clone(),
                Some((a.clone(), confirmed)),
                Some(w.cancelled.clone()),
            )
            .await?;
            return Ok((result.ok_or("MQTT控制未返回结果")?, Some(raw)));
        }
        let mut client = http::Http::new(p, key).await?;
        let preflight = client.status(p).await?;
        authorize(p, &preflight, a, confirmed)?;
        self.current(w).await?;
        client.control(p, a).await?;
        let mut snapshot = preflight;
        for _ in 0..3 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            match client.status(p).await {
                Ok(status) => {
                    snapshot = status;
                    if observed(a, &snapshot) {
                        return Ok((
                            PrinterCommandResult {
                                accepted: true,
                                confirmed: true,
                                message: "已读回命令后的目标状态".into(),
                                snapshot,
                            },
                            None,
                        ));
                    }
                }
                Err(e) => {
                    snapshot.failure_with_retry(&e, 1);
                    break;
                }
            }
        }
        Ok((
            PrinterCommandResult {
                accepted: true,
                confirmed: false,
                message: "服务已接受命令，但未读回目标状态；请查看打印机，不自动重试".into(),
                snapshot,
            },
            None,
        ))
    }
}
fn backoff(interval: u32, failures: u32) -> Duration {
    Duration::from_secs(
        (interval as u64)
            .saturating_mul(1u64 << failures.min(6))
            .min(300),
    )
}
pub async fn certificate(address: String) -> Result<PrinterCertificate> {
    mqtt::probe(address).await
}
#[cfg(test)]
mod tests;
