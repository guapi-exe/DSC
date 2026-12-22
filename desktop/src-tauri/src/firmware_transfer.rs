//! Application-only firmware transport. Upload never activates a package.
use crate::{
    firmware::{self, FirmwareFile, FirmwareManifest, FirmwarePackage},
    model::Result,
    network,
};
use chrono::Utc;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

pub const CHUNK_BYTES: usize = 8192;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceFirmwareCapabilities {
    pub available: bool,
    pub reason: Option<String>,
    pub model: Option<String>,
    pub installed_version: Option<String>,
    #[serde(default)]
    pub available_bytes: u64,
    #[serde(default)]
    pub rollback_bytes: u64,
    #[serde(default)]
    pub slots_supported: bool,
    #[serde(default)]
    pub rollback_supported: bool,
    #[serde(default)]
    pub persistent: bool,
    #[serde(default)]
    pub protected_core: Option<bool>,
    #[serde(default)]
    pub provisioned: Option<bool>,
    #[serde(default)]
    pub core_storage: Option<String>,
    #[serde(default)]
    pub storage_kind: Option<String>,
    #[serde(default)]
    pub required_bytes: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FirmwareJob {
    pub job_id: String,
    pub package_id: String,
    pub target_device_id: String,
    pub target_address: String,
    pub state: String,
    pub progress: u8,
    pub bytes_sent: u64,
    pub total_bytes: u64,
    pub version: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub message: String,
    #[serde(default)]
    pub activation_requested: bool,
}
#[derive(Clone)]
struct Record {
    job: FirmwareJob,
    live: bool,
}
type JobKey = (PathBuf, String);
static JOBS: OnceLock<Mutex<BTreeMap<JobKey, Record>>> = OnceLock::new();
fn jobs() -> &'static Mutex<BTreeMap<JobKey, Record>> {
    JOBS.get_or_init(|| Mutex::new(BTreeMap::new()))
}
fn job_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn metadata_dir(root: &Path) -> Result<PathBuf> {
    let base = root.join("firmware");
    let path = base.join("jobs");
    for dir in [&base, &path] {
        fs::create_dir_all(dir).map_err(|_| "无法创建固件任务目录".to_string())?;
        let meta = fs::symlink_metadata(dir).map_err(|_| "无法读取固件任务目录".to_string())?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("固件任务目录不得为重解析点".into());
            }
        }
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err("固件任务目录不得为链接".into());
        }
    }
    Ok(path)
}
fn persist(root: &Path, job: &FirmwareJob) -> Result<()> {
    if !job_id(&job.job_id) {
        return Err("固件任务 ID 无效".into());
    }
    let path = metadata_dir(root)?;
    let mut temp = tempfile::NamedTempFile::new_in(&path)
        .map_err(|_| "无法创建固件任务临时文件".to_string())?;
    {
        let mut output = BufWriter::new(&mut temp);
        serde_json::to_writer(&mut output, job).map_err(|_| "无法保存固件任务".to_string())?;
        output.flush().map_err(|_| "无法写入固件任务".to_string())?;
    }
    temp.as_file()
        .sync_all()
        .map_err(|_| "无法同步固件任务".to_string())?;
    temp.persist(path.join(format!("{}.json", job.job_id)))
        .map_err(|_| "无法提交固件任务".to_string())?;
    Ok(())
}
fn active(state: &str) -> bool {
    matches!(
        state,
        "queued" | "verifying" | "staging" | "uploading" | "verifying-device" | "activating"
    )
}
fn safe_message(message: &str) -> String {
    message
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect()
}
pub fn create_job(
    root: &Path,
    package_id: &str,
    device_id: &str,
    address: &str,
) -> Result<FirmwareJob> {
    if package_id.len() != 64
        || !package_id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("固件包 ID 无效".into());
    }
    let mut map = jobs().lock().map_err(|_| "固件任务管理器忙".to_string())?;
    if map.iter().any(|((r, _), record)| {
        r == root
            && record.job.target_device_id == device_id
            && record.job.target_address == address
            && active(&record.job.state)
    }) {
        return Err("该设备已有固件更新任务，请等待当前任务结束".into());
    }
    // A new explicit stage request replaces an unactivated ready package, never
    // an upload or activation in flight. No reboot happens here.
    for ((r, _), record) in map.iter_mut().filter(|((r, _), record)| {
        r == root && record.job.target_address == address && record.job.state == "ready"
    }) {
        record.job.state = "superseded".into();
        record.job.message = "已由新的暂存请求替代，未执行激活".into();
        record.job.updated_at = Utc::now().to_rfc3339();
        persist(r, &record.job)?;
    }
    let mut random = [0u8; 16];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| "无法生成固件任务 ID".to_string())?;
    let id = random
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let now = Utc::now().to_rfc3339();
    let job = FirmwareJob {
        job_id: id.clone(),
        package_id: package_id.into(),
        target_device_id: device_id.into(),
        target_address: address.into(),
        state: "queued".into(),
        progress: 0,
        bytes_sent: 0,
        total_bytes: 0,
        version: None,
        created_at: now.clone(),
        updated_at: now,
        message: "等待校验本地应用差量包；不会自动激活".into(),
        activation_requested: false,
    };
    persist(root, &job)?;
    map.insert(
        (root.into(), id),
        Record {
            job: job.clone(),
            live: true,
        },
    );
    while map.len() > 64 {
        if let Some(key) = map
            .iter()
            .filter(|(_, r)| !r.live && !active(&r.job.state))
            .min_by_key(|(_, r)| &r.job.updated_at)
            .map(|(k, _)| k.clone())
        {
            map.remove(&key);
        } else {
            break;
        }
    }
    Ok(job)
}
pub fn get_job(root: &Path, id: &str) -> Result<(FirmwareJob, bool)> {
    if !job_id(id) {
        return Err("固件任务 ID 无效".into());
    }
    let key = (root.to_owned(), id.into());
    let mut map = jobs().lock().map_err(|_| "固件任务管理器忙".to_string())?;
    if let Some(record) = map.get(&key) {
        return Ok((record.job.clone(), record.live));
    }
    let path = metadata_dir(root)?.join(format!("{id}.json"));
    let meta = fs::symlink_metadata(&path).map_err(|_| "固件任务不存在".to_string())?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 16384 {
        return Err("固件任务文件无效".into());
    }
    let mut job: FirmwareJob = serde_json::from_reader(BufReader::new(
        fs::File::open(path).map_err(|_| "无法打开固件任务".to_string())?,
    ))
    .map_err(|_| "固件任务记录损坏".to_string())?;
    if job.job_id != id || job.progress > 100 {
        return Err("固件任务记录不匹配".into());
    }
    if active(&job.state) && job.state != "activating" {
        job.state = "interrupted".into();
        job.message = "上次上传任务已中断；可重新暂存，未自动激活".into();
        job.updated_at = Utc::now().to_rfc3339();
        persist(root, &job)?;
    } else if job.state == "activating" {
        job.state = "unknown".into();
        job.message = "应用曾在激活期间退出，需要查询设备结果；不会重发激活请求".into();
        persist(root, &job)?;
    }
    map.insert(
        key,
        Record {
            job: job.clone(),
            live: false,
        },
    );
    Ok((job, false))
}
pub fn update_job(
    root: &Path,
    id: &str,
    state: &str,
    progress: u8,
    sent: u64,
    message: &str,
) -> Result<FirmwareJob> {
    let mut map = jobs().lock().map_err(|_| "固件任务管理器忙".to_string())?;
    let record = map
        .get_mut(&(root.to_owned(), id.into()))
        .ok_or("找不到固件任务")?;
    let checkpoint = record.job.state != state || record.job.progress / 10 != progress / 10;
    record.job.state = state.into();
    record.job.progress = progress.min(100);
    record.job.bytes_sent = sent;
    record.job.updated_at = Utc::now().to_rfc3339();
    record.job.message = safe_message(message);
    if checkpoint {
        persist(root, &record.job)?;
    }
    Ok(record.job.clone())
}
pub fn set_package(root: &Path, id: &str, package: &FirmwarePackage) -> Result<()> {
    let mut map = jobs().lock().map_err(|_| "固件任务管理器忙".to_string())?;
    let record = map
        .get_mut(&(root.to_owned(), id.into()))
        .ok_or("找不到固件任务")?;
    record.job.total_bytes = package.unpacked_bytes;
    record.job.version = package.version.clone();
    persist(root, &record.job)
}
pub fn finish_worker(root: &Path, id: &str) -> Result<()> {
    let mut map = jobs().lock().map_err(|_| "固件任务管理器忙".to_string())?;
    let record = map
        .get_mut(&(root.to_owned(), id.into()))
        .ok_or("找不到固件任务")?;
    record.live = false;
    persist(root, &record.job)
}
pub fn begin_activation(root: &Path, id: &str) -> Result<FirmwareJob> {
    let mut map = jobs().lock().map_err(|_| "固件任务管理器忙".to_string())?;
    let record = map
        .get_mut(&(root.to_owned(), id.into()))
        .ok_or("找不到固件任务")?;
    if record.live || record.job.state != "ready" || record.job.activation_requested {
        return Err("只有已校验就绪的任务才能显式激活；不会重发激活请求".into());
    }
    let mut next = record.job.clone();
    next.state = "activating".into();
    next.activation_requested = true;
    next.message = "正在核对设备暂存状态，随后发送一次激活请求".into();
    next.updated_at = Utc::now().to_rfc3339();
    persist(root, &next)?;
    record.live = true;
    record.job = next;
    Ok(record.job.clone())
}
pub async fn capabilities(base: &url::Url, token: &str) -> Result<DeviceFirmwareCapabilities> {
    let value = network::request(base, token, reqwest::Method::GET, "/v1/firmware", None).await?;
    let mut caps: DeviceFirmwareCapabilities =
        serde_json::from_value(value).map_err(|_| "设备固件能力响应无效".to_string())?;
    if caps.model.as_deref() != Some("t113-s3")
        || !caps.rollback_supported
        || caps
            .installed_version
            .as_deref()
            .is_none_or(|v| v.is_empty() || v.len() > 48)
    {
        caps.available = false;
        caps.reason = Some("设备未声明兼容型号、版本或安全暂存/回退能力".into());
    }
    Ok(caps)
}
pub fn capacity(caps: &DeviceFirmwareCapabilities, package: &FirmwarePackage) -> firmware::FirmwareCapacity {
    let version = caps.installed_version.as_deref();
    if package.encrypted_core && package.file_count == 1 && caps.persistent
        && caps.protected_core == Some(true) && caps.provisioned == Some(true)
        && caps.core_storage.as_deref() == Some("sealed-replace-v1")
    {
        // Only the ciphertext is sent; the verified original is retained by inode.
        firmware::capacity_with_storage(package, caps.available_bytes, 0, version)
    } else {
        firmware::evaluate_capacity(package, caps.available_bytes, caps.rollback_bytes, version)
    }
}

pub fn compatible(
    caps: &DeviceFirmwareCapabilities,
    package: &FirmwarePackage,
    manifest: &FirmwareManifest,
) -> Result<()> {
    firmware::validate_runtime_payload(package, manifest)?;
    if !caps.available || caps.model.as_deref() != Some("t113-s3") || !caps.rollback_supported {
        return Err(caps
            .reason
            .clone()
            .unwrap_or_else(|| "设备不支持安全应用更新".into()));
    }
    if package.encrypted_core && caps.provisioned == Some(false) {
        return Err("屏幕尚未配置设备密钥，无法安装加密固件".into());
    }
    if package.encrypted_core && caps.protected_core != Some(true) {
        return Err("当前设备未启用核心解密与验签，无法应用此加密版本".into());
    }
    if caps.protected_core == Some(true) && !package.encrypted_core && manifest.files.iter().any(|f|f.path=="bin/t113-desk") {
        return Err("受保护的设备只接受签名加密的核心包".into());
    }
    let space = capacity(caps, package);
    if !space.supported {
        return Err(space.reason.unwrap_or_else(|| "设备更新条件不满足".into()));
    }
    Ok(())
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteJob {
    pub job_id: String,
    pub state: String,
    pub progress: u8,
    #[serde(default)]
    pub message: String,
}
fn remote(value: Value, id: &str) -> Result<RemoteJob> {
    let job: RemoteJob =
        serde_json::from_value(value).map_err(|_| "设备固件任务响应无效".to_string())?;
    if job.job_id != id
        || job.progress > 100
        || !matches!(
            job.state.as_str(),
            "staging" | "ready" | "activating" | "complete" | "rolled-back" | "failed"
        )
    {
        return Err("设备返回了不匹配的固件任务或状态".into());
    }
    Ok(job)
}
pub async fn remote_job(base: &url::Url, token: &str, id: &str) -> Result<RemoteJob> {
    remote(
        network::request(
            base,
            token,
            reqwest::Method::POST,
            "/v1/firmware/job",
            Some(json!({"jobId":id})),
        )
        .await?,
        id,
    )
}
// network::request deliberately returns sanitized String errors. Match only its
// two transport failures: HTTP errors, malformed JSON and ACK errors are not
// evidence that an identical idempotent chunk may be retried safely.
fn retryable_chunk_transport(error: &str) -> bool {
    matches!(
        error,
        "无法连接设备；检查地址、配对码和局域网" | "服务响应中断"
    )
}
async fn upload_chunk(base: &url::Url, token: &str, body: Value) -> Result<Value> {
    for retry in 0..=2 {
        let result = network::request(
            base,
            token,
            reqwest::Method::POST,
            "/v1/firmware/chunk",
            Some(body.clone()),
        )
        .await;
        match result {
            Err(error) if retry < 2 && retryable_chunk_transport(&error) => {
                tokio::time::sleep(std::time::Duration::from_millis(150 * (retry + 1))).await;
            }
            result => return result,
        }
    }
    unreachable!("the final chunk attempt always returns")
}
/// Uses only a verified, bounded set of byte buffers; never opens tar member paths.
pub async fn upload(
    base: &url::Url,
    token: &str,
    id: &str,
    package: &FirmwarePackage,
    manifest: &FirmwareManifest,
    files: &[(FirmwareFile, Vec<u8>)],
    mut progress: impl FnMut(&str, u8, u64, &str) -> Result<()>,
) -> Result<()> {
    if !job_id(id) {
        return Err("固件任务 ID 无效".into());
    }
    let caps = capabilities(base, token).await?;
    compatible(&caps, package, manifest)?;
    let mut seen = std::collections::BTreeSet::new();
    if files.len() != manifest.files.len()
        || files.iter().any(|(file, data)| {
            use sha2::Digest;
            file.bytes != data.len() as u64
                || !seen.insert(&file.path)
                || format!("{:x}", sha2::Sha256::digest(data)) != file.sha256
                || !manifest.files.iter().any(|expected| {
                    expected.path == file.path
                        && expected.bytes == file.bytes
                        && expected.sha256 == file.sha256
                })
        })
    {
        return Err("上传文件集合与已验证清单不一致".into());
    }
    if let Some((_, bytes)) = files.iter().find(|(f, _)| f.path == "bin/t113-desk") {
        match (caps.protected_core, bytes.starts_with(b"DSCENC01")) {
            (Some(true), false) => return Err("设备只接受经发布者签名的加密核心包".into()),
            (Some(true), true) => (),
            (_, true) => return Err("设备未提供受保护核心的解密与验签能力".into()),
            _ => (),
        }
    }
    progress("staging", 5, 0, "正在建立设备暂存任务；不会自动激活")?;
    let staged=remote(network::request(base,token,reqwest::Method::POST,"/v1/firmware/stage",Some(json!({"jobId":id,"version":package.version,"baseVersion":package.base_version,"files":files.iter().map(|(file,_)|file).collect::<Vec<_>>(),"archiveBytes":package.archive_bytes}))).await?,id)?;
    if staged.state != "staging" {
        return Err("设备未接受暂存任务".into());
    }
    let mut sent = 0u64;
    for (file, data) in files {
        for (index, chunk) in data.chunks(CHUNK_BYTES).enumerate() {
            let offset = index * CHUNK_BYTES;
            let encoded = chunk.iter().map(|b| format!("{b:02x}")).collect::<String>();
            let ack = upload_chunk(
                base,
                token,
                json!({"jobId":id,"path":file.path,"offset":offset,"data":encoded}),
            )
            .await?;
            if ack.get("jobId").and_then(Value::as_str) != Some(id)
                || ack.get("path").and_then(Value::as_str) != Some(file.path.as_str())
                || ack.get("nextOffset").and_then(Value::as_u64)
                    != Some((offset + chunk.len()) as u64)
            {
                return Err("设备块确认的任务、文件或偏移不一致，已停止传输".into());
            }
            sent += chunk.len() as u64;
            let percent = 5 + ((sent * 85) / package.unpacked_bytes.max(1)) as u8;
            progress(
                "uploading",
                percent.min(90),
                sent,
                "正在上传已验证的应用文件",
            )?;
        }
    }
    progress(
        "verifying-device",
        95,
        sent,
        "正在由设备检查逐文件摘要和暂存空间",
    )?;
    let finished = remote(
        network::request(
            base,
            token,
            reqwest::Method::POST,
            "/v1/firmware/finish",
            Some(json!({"jobId":id})),
        )
        .await?,
        id,
    )?;
    if finished.state != "ready" {
        return Err(format!(
            "设备校验未就绪：{}",
            safe_message(&finished.message)
        ));
    }
    progress(
        "ready",
        100,
        sent,
        "设备暂存校验完成；等待用户显式激活，尚未重启",
    )?;
    Ok(())
}
pub async fn send_activation(base: &url::Url, token: &str, id: &str) -> Result<()> {
    // A connection drop here is ambiguous: the helper may already be restarting
    // the runtime. Callers must poll the job and must never retry this POST.
    let value = network::request(
        base,
        token,
        reqwest::Method::POST,
        "/v1/firmware/activate",
        Some(json!({"jobId":id})),
    )
    .await?;
    let result = remote(value, id)?;
    if !matches!(result.state.as_str(), "activating" | "complete") {
        return Err(format!("设备未确认激活：{}", safe_message(&result.message)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::Arc,
        time::Duration,
    };
    fn fixture() -> (
        FirmwarePackage,
        FirmwareManifest,
        Vec<(FirmwareFile, Vec<u8>)>,
    ) {
        let payload = vec![
            ("bin/t113-desk", vec![7u8; 20000]),
            ("cards/test-card/card.lua", vec![9u8; 9000]),
        ];
        let files: Vec<_> = payload
            .into_iter()
            .map(|(path, data)| {
                let hash = format!("{:x}", Sha256::digest(&data));
                (
                    FirmwareFile {
                        path: path.into(),
                        bytes: data.len() as u64,
                        sha256: hash,
                    },
                    data,
                )
            })
            .collect();
        let manifest = FirmwareManifest {
            schema_version: Some(1),
            kind: Some(firmware::FirmwareKind::DeviceRuntime),
            target_model: Some("t113-s3".into()),
            version: Some("1.2.3".into()),
            payload_mode: Some("delta".into()),
            base_version: Some("1.2.3".into()),
            archive_sha256: "a".repeat(64),
            files: files.iter().map(|(f, _)| f.clone()).collect(),
        };
        let package = FirmwarePackage {
            id: "a".repeat(64),
            version: manifest.version.clone(),
            target_model: manifest.target_model.clone(),
            kind: firmware::FirmwareKind::DeviceRuntime,
            payload_mode: "delta".into(),
            base_version: manifest.base_version.clone(),
            archive_name: "test.tar.gz".into(),
            archive_bytes: 1234,
            unpacked_bytes: 29000,
            file_count: 2,
            imported_at: None,
            integrity: "verified".into(),
            authenticity: "unsigned-local".into(),
            encrypted_core:false,
            install_mode: "staged-runtime".into(),
            warnings: vec![],
        };
        (package, manifest, files)
    }
    fn caps() -> Value {
        json!({"available":true,"model":"t113-s3","installedVersion":"1.2.3","availableBytes":16*1024*1024,"rollbackBytes":40000,"slotsSupported":false,"rollbackSupported":true,"persistent":false,"storageKind":"volatile"})
    }
    enum Reply {
        Json(Value),
        Drop,
        Truncated,
        Http(u16, Value),
    }
    fn server(
        count: usize,
        mut handle: impl FnMut(&str, &str, Value) -> Value + Send + 'static,
    ) -> (url::Url, std::thread::JoinHandle<()>) {
        server_wire(count, move |method, path, body| {
            Reply::Json(handle(method, path, body))
        })
    }
    fn server_wire(
        count: usize,
        mut handle: impl FnMut(&str, &str, Value) -> Reply + Send + 'static,
    ) -> (url::Url, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let thread = std::thread::spawn(move || {
            for _ in 0..count {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut buffer = [0; 4096];
                let (end, content) = loop {
                    let n = socket.read(&mut buffer).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buffer[..n]);
                    assert!(bytes.len() < 65536);
                    if let Some(end) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..end]);
                        let size = headers
                            .lines()
                            .filter_map(|line| line.split_once(':'))
                            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                            .map(|(_, value)| value.trim().parse::<usize>().unwrap())
                            .unwrap_or(0);
                        break (end + 4, size);
                    }
                };
                while bytes.len() < end + content {
                    let n = socket.read(&mut buffer).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buffer[..n]);
                }
                let headers = String::from_utf8_lossy(&bytes[..end]);
                assert!(headers
                    .to_ascii_lowercase()
                    .contains("authorization: bearer fixture-token"));
                let mut first = headers.lines().next().unwrap().split_whitespace();
                let method = first.next().unwrap();
                let path = first.next().unwrap();
                let body = if content == 0 {
                    Value::Null
                } else {
                    serde_json::from_slice(&bytes[end..end + content]).unwrap()
                };
                let (status, reply) = match handle(method, path, body) {
                    Reply::Json(value) => (200, serde_json::to_vec(&value).unwrap()),
                    Reply::Http(status, value) => (status, serde_json::to_vec(&value).unwrap()),
                    Reply::Drop => continue,
                    Reply::Truncated => {
                        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 200\r\nConnection: close\r\n\r\n{\"partial\":").unwrap();
                        continue;
                    }
                };
                write!(socket,"HTTP/1.1 {status} Fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",reply.len()).unwrap();
                socket.write_all(&reply).unwrap();
            }
        });
        (
            url::Url::parse(&format!("http://{address}")).unwrap(),
            thread,
        )
    }
    #[test]
    fn fake_http_upload_checks_metadata_sequential_blocks_and_never_activates() {
        let id = "a".repeat(32);
        let (package, manifest, files) = fixture();
        let expected = files.clone();
        let server_id = id.clone();
        let events = Arc::new(Mutex::new(Vec::new()));
        let captured = events.clone();
        let mut offsets = BTreeMap::<String, u64>::new();
        let (url, thread) = server(8, move |method, path, body| {
            captured.lock().unwrap().push(path.to_string());
            match path {
                "/v1/firmware" => {
                    assert_eq!(method, "GET");
                    caps()
                }
                "/v1/firmware/stage" => {
                    assert_eq!(body["jobId"], server_id);
                    assert_eq!(body["baseVersion"], "1.2.3");
                    assert_eq!(body["version"], "1.2.3");
                    assert_eq!(body["files"].as_array().unwrap().len(), 2);
                    assert_eq!(body["archiveBytes"], 1234);
                    json!({"jobId":server_id,"state":"staging","progress":0,"message":"staged"})
                }
                "/v1/firmware/chunk" => {
                    let path = body["path"].as_str().unwrap();
                    let offset = body["offset"].as_u64().unwrap();
                    let hex = body["data"].as_str().unwrap();
                    assert!(hex.len() <= CHUNK_BYTES * 2);
                    assert_eq!(offset, *offsets.get(path).unwrap_or(&0));
                    let bytes: Vec<_> = hex
                        .as_bytes()
                        .chunks_exact(2)
                        .map(|pair| {
                            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
                        })
                        .collect();
                    let source = &expected.iter().find(|(f, _)| f.path == path).unwrap().1;
                    assert_eq!(
                        &bytes,
                        &source[offset as usize..offset as usize + bytes.len()]
                    );
                    let next = offset + bytes.len() as u64;
                    offsets.insert(path.into(), next);
                    json!({"jobId":server_id,"path":path,"nextOffset":next})
                }
                "/v1/firmware/finish" => {
                    assert_eq!(offsets.get("bin/t113-desk"), Some(&20000));
                    assert_eq!(offsets.get("cards/test-card/card.lua"), Some(&9000));
                    json!({"jobId":server_id,"state":"ready","progress":100,"message":"verified"})
                }
                _ => panic!("unexpected route"),
            }
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let mut progress = Vec::new();
        runtime
            .block_on(upload(
                &url,
                "fixture-token",
                &id,
                &package,
                &manifest,
                &files,
                |state, percent, sent, _| {
                    progress.push((state.to_owned(), percent, sent));
                    Ok(())
                },
            ))
            .unwrap();
        thread.join().unwrap();
        assert_eq!(progress.last().unwrap(), &("ready".into(), 100, 29000));
        assert!(events
            .lock()
            .unwrap()
            .iter()
            .all(|path| !path.contains("activate")));
    }
    #[test]
    fn lost_chunk_response_retries_identical_bytes_without_duplicate_progress() {
        for truncate in [false, true] {
            let id = "f".repeat(32);
            let remote_id = id.clone();
            let (package, manifest, files) = fixture();
            let observed = Arc::new(Mutex::new((0usize, 0u64)));
            let result = observed.clone();
            let mut received = BTreeMap::<String, Vec<u8>>::new();
            let mut first = None;
            let mut retry_pending = false;
            let (url, thread) = server_wire(9, move |_, path, body| match path {
                "/v1/firmware" => Reply::Json(caps()),
                "/v1/firmware/stage" => {
                    Reply::Json(json!({"jobId":remote_id,"state":"staging","progress":0}))
                }
                "/v1/firmware/chunk" => {
                    let name = body["path"].as_str().unwrap().to_owned();
                    let offset = body["offset"].as_u64().unwrap() as usize;
                    let bytes: Vec<u8> = body["data"]
                        .as_str()
                        .unwrap()
                        .as_bytes()
                        .chunks_exact(2)
                        .map(|pair| {
                            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()
                        })
                        .collect();
                    let stored = received.entry(name.clone()).or_default();
                    if offset == stored.len() {
                        stored.extend_from_slice(&bytes);
                        result.lock().unwrap().1 += bytes.len() as u64;
                    } else {
                        assert_eq!(&stored[offset..offset + bytes.len()], &bytes);
                        result.lock().unwrap().0 += 1;
                    }
                    if first.is_none() {
                        first = Some(body.clone());
                        retry_pending = true;
                        return if truncate {
                            Reply::Truncated
                        } else {
                            Reply::Drop
                        };
                    }
                    if retry_pending {
                        assert_eq!(
                            Some(&body),
                            first.as_ref(),
                            "same job/path/offset/data must be replayed"
                        );
                        retry_pending = false;
                    }
                    Reply::Json(
                        json!({"jobId":remote_id,"path":name,"nextOffset":offset+bytes.len()}),
                    )
                }
                "/v1/firmware/finish" => {
                    Reply::Json(json!({"jobId":remote_id,"state":"ready","progress":100}))
                }
                _ => panic!("upload must never activate"),
            });
            let mut updates = Vec::new();
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(upload(
                    &url,
                    "fixture-token",
                    &id,
                    &package,
                    &manifest,
                    &files,
                    |state, percent, sent, _| {
                        updates.push((state.to_owned(), percent, sent));
                        Ok(())
                    },
                ))
                .unwrap();
            thread.join().unwrap();
            assert_eq!(
                *observed.lock().unwrap(),
                (1, 29000),
                "the repeated block is not appended twice"
            );
            assert_eq!(
                updates
                    .iter()
                    .filter(|(state, _, _)| state == "uploading")
                    .map(|(_, _, sent)| *sent)
                    .collect::<Vec<_>>(),
                vec![8192, 16384, 20000, 28192, 29000]
            );
            assert_eq!(updates.last().unwrap(), &("ready".into(), 100, 29000));
        }
    }
    #[test]
    fn chunk_transport_retries_are_bounded_and_http_errors_are_not_retried() {
        let body = json!({"jobId":"a".repeat(32),"path":"bin/t113-desk","offset":0,"data":"00"});
        let count = Arc::new(Mutex::new(0));
        let attempts = count.clone();
        let expected = body.clone();
        let (url, thread) = server_wire(3, move |_, path, body| {
            assert_eq!(path, "/v1/firmware/chunk");
            assert_eq!(body, expected);
            *attempts.lock().unwrap() += 1;
            Reply::Drop
        });
        let error = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(upload_chunk(&url, "fixture-token", body.clone()))
            .unwrap_err();
        thread.join().unwrap();
        assert_eq!(*count.lock().unwrap(), 3);
        assert!(retryable_chunk_transport(&error));
        for status in [400, 401, 403, 409, 500] {
            let (url, thread) = server_wire(1, move |_, _, _| {
                Reply::Http(status, json!({"error":"fixture rejection"}))
            });
            let error = tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(upload_chunk(&url, "fixture-token", body.clone()))
                .unwrap_err();
            thread.join().unwrap();
            assert_eq!(error, format!("服务返回 HTTP {status}"));
        }
        for error in [
            "服务返回无效 JSON",
            "服务响应过大",
            "设备块确认的任务、文件或偏移不一致，已停止传输",
        ] {
            assert!(!retryable_chunk_transport(error));
        }
    }
    #[test]
    fn bad_chunk_ack_stops_before_finish_or_second_block() {
        let id = "b".repeat(32);
        let server_id = id.clone();
        let (package, manifest, files) = fixture();
        let (url, thread) = server(3, move |_, path, body| match path {
            "/v1/firmware" => caps(),
            "/v1/firmware/stage" => json!({"jobId":server_id,"state":"staging","progress":0}),
            "/v1/firmware/chunk" => json!({"jobId":server_id,"path":body["path"],"nextOffset":1}),
            _ => panic!("must stop after invalid acknowledgement"),
        });
        let error = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(upload(
                &url,
                "fixture-token",
                &id,
                &package,
                &manifest,
                &files,
                |_, _, _, _| Ok(()),
            ))
            .unwrap_err();
        assert!(error.contains("偏移"));
        thread.join().unwrap();
    }
    #[test]
    fn incompatible_capabilities_never_create_a_remote_job() {
        let id = "c".repeat(32);
        let (package, manifest, files) = fixture();
        let (url, thread) = server(1, move |_, path, _| {
            assert_eq!(path, "/v1/firmware");
            let mut value = caps();
            value["rollbackSupported"] = json!(false);
            value
        });
        assert!(tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(upload(
                &url,
                "fixture-token",
                &id,
                &package,
                &manifest,
                &files,
                |_, _, _, _| Ok(())
            ))
            .is_err());
        thread.join().unwrap();
    }
    #[test]
    fn protected_core_capacity_requires_the_device_opt_in() {
        let (mut package, _, _) = fixture();
        package.encrypted_core = true;
        package.file_count = 1;
        let mut device: DeviceFirmwareCapabilities = serde_json::from_value(caps()).unwrap();
        device.available_bytes = package.unpacked_bytes + 1024 * 1024;
        device.protected_core = Some(true);
        device.provisioned = Some(true);
        device.persistent = true;
        assert!(!capacity(&device, &package).supported);
        device.core_storage = Some("sealed-replace-v1".into());
        assert!(capacity(&device, &package).supported);
        device.installed_version = Some("1.2.1".into());
        assert!(!capacity(&device, &package).supported);
    }
    #[test]
    fn model_base_version_space_and_allowed_files_all_gate_installation() {
        let (package, manifest, _) = fixture();
        let good: DeviceFirmwareCapabilities = serde_json::from_value(caps()).unwrap();
        assert!(compatible(&good, &package, &manifest).is_ok());
        let mut changed = good.clone();
        changed.available_bytes = 1;
        assert!(compatible(&changed, &package, &manifest).is_err());
        let mut changed = good.clone();
        changed.installed_version = Some("1.2.2".into());
        assert!(compatible(&changed, &package, &manifest).is_err());
        let mut changed = good;
        changed.model = Some("other".into());
        assert!(compatible(&changed, &package, &manifest).is_err());
        let mut empty_manifest = manifest.clone();
        empty_manifest.files[1].bytes = 0;
        assert!(compatible(
            &serde_json::from_value(caps()).unwrap(),
            &package,
            &empty_manifest
        )
        .is_err());
        let mut unsafe_manifest = manifest;
        unsafe_manifest.files[1].path = "deploy/start-desk.sh".into();
        assert!(compatible(
            &serde_json::from_value(caps()).unwrap(),
            &package,
            &unsafe_manifest
        )
        .is_err());
        assert!(firmware::allowed_runtime_update_path(
            "cards/ai-usage/manifest.json"
        ));
        for path in [
            "cards/../card.lua",
            "cards/Aa/card.lua",
            "cards/test-card/nested/card.lua",
            "lib/libc.so",
            "bin/side-screen",
        ] {
            assert!(!firmware::allowed_runtime_update_path(path));
        }
    }
    #[test]
    fn job_state_is_saved_without_secrets_and_activation_is_single_use() {
        let root = tempfile::tempdir().unwrap();
        let job = create_job(
            root.path(),
            &"a".repeat(64),
            "fixture-device",
            "127.0.0.1:17832",
        )
        .unwrap();
        assert_eq!(job.job_id.len(), 32);
        assert!(create_job(
            root.path(),
            &"b".repeat(64),
            "fixture-device",
            "127.0.0.1:17832"
        )
        .is_err());
        update_job(root.path(), &job.job_id, "uploading", 30, 8192, "uploading").unwrap();
        finish_worker(root.path(), &job.job_id).unwrap();
        jobs()
            .lock()
            .unwrap()
            .remove(&(root.path().to_owned(), job.job_id.clone()));
        let (resumed, live) = get_job(root.path(), &job.job_id).unwrap();
        assert_eq!(resumed.state, "interrupted");
        assert!(!live);
        assert!(begin_activation(root.path(), &job.job_id).is_err());
        update_job(root.path(), &job.job_id, "ready", 100, 20000, "ready").unwrap();
        begin_activation(root.path(), &job.job_id).unwrap();
        assert!(begin_activation(root.path(), &job.job_id).is_err());
        let saved = fs::read_to_string(
            root.path()
                .join("firmware/jobs")
                .join(format!("{}.json", job.job_id)),
        )
        .unwrap();
        assert!(!saved.contains("token"));
        assert!(!saved.contains("secret"));
        assert!(saved.contains("activating"));
        assert!(saved.contains("activationRequested"));
        finish_worker(root.path(), &job.job_id).unwrap();
        update_job(
            root.path(),
            &job.job_id,
            "ready",
            100,
            20000,
            "device reports ready after an ambiguous activation",
        )
        .unwrap();
        assert!(
            begin_activation(root.path(), &job.job_id).is_err(),
            "one-shot activation latch must survive a later ready response"
        );
    }
    #[test]
    fn remote_status_must_match_job_and_never_exceed_progress_range() {
        let id = "d".repeat(32);
        assert!(remote(
            json!({"jobId":"e".repeat(32),"state":"complete","progress":100}),
            &id
        )
        .is_err());
        assert!(remote(json!({"jobId":id,"state":"ready","progress":101}), &id).is_err());
        assert!(remote(json!({"jobId":id,"state":"maybe","progress":10}), &id).is_err());
    }
}
