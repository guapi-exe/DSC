//! Only fetch bytes named by a freshly verified catalogue. The UI supplies no URL.
use super::*;

pub(super) fn verify_download(
    package: &FirmwarePackage,
    sidecar: &Path,
    release: &FirmwareRelease,
) -> Result<()> {
    if hash_file(sidecar, MAX_MANIFEST)?.1 != release.manifest_sha256
        || package.id != release.archive_sha256
        || package.archive_bytes != release.archive_bytes
        || package.target_model.as_deref() != Some(release.target_model.as_str())
        || package.version.as_deref() != Some(release.version.as_str())
        || package.kind != release.kind
        || package.payload_mode != release.payload_mode
        || package.base_version != release.base_version
    {
        return Err(err("固件清单、摘要或基础版本与签名目录不一致"));
    }
    if !package.encrypted_core
        || package.kind != FirmwareKind::DeviceRuntime
        || package.payload_mode != "delta"
        || package.unpacked_bytes > MAX_TRANSFER_BYTES
        || package.archive_bytes > MAX_TRANSFER_BYTES
    {
        return Err(err("云更新仅允许 8 MiB 内的独立加密核心差量包"));
    }
    Ok(())
}

async fn retrieve(client: &reqwest::Client, url: &str, max: u64, sha256: &str) -> Result<Vec<u8>> {
    let mut response = client
        .get(https(url)?)
        .send()
        .await
        .map_err(|_| err("无法连接固件下载服务"))?;
    if response.status() != reqwest::StatusCode::OK
        || response.content_length().is_some_and(|n| n > max)
    {
        return Err(err("固件响应异常或超过大小限制"));
    }
    let mut output = Vec::new();
    while let Some(bytes) = response.chunk().await.map_err(|_| err("固件下载中断"))? {
        if (output.len() as u64).saturating_add(bytes.len() as u64) > max {
            return Err(err("固件超过声明的大小"));
        }
        output.extend_from_slice(&bytes);
    }
    let digest = hex(&Sha256::digest(&output));
    if digest != sha256 {
        return Err(err(&format!(
            "下载文件校验失败。实测 SHA-256：{digest}\n清单 SHA-256：{sha256}"
        )));
    }
    Ok(output)
}

fn select(cloud: &FirmwareCloudCheck, id: &str, expected: &str) -> Result<FirmwareRelease> {
    if cloud.status != "verified"
        || cloud.catalogue_sha256.as_deref() != Some(expected)
        || !digest(expected)
        || cloud
            .expires_at
            .as_deref()
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .is_none_or(|time| time <= Utc::now())
    {
        return Err(err("更新目录已变化或失效，请重新检查"));
    }
    cloud
        .releases
        .iter()
        .find(|r| {
            r.id == id
                && r.kind == FirmwareKind::DeviceRuntime
                && r.payload_mode == "delta"
                && r.archive_bytes <= MAX_TRANSFER_BYTES
                && r.base_version.as_deref() != Some(r.version.as_str())
        })
        .cloned()
        .ok_or_else(|| err("此版本不支持在线核心更新"))
}

pub async fn download(root: PathBuf, id: String, expected: String) -> Result<FirmwarePackage> {
    let before = source_state(&root)?;
    select(&before.cloud, &id, &expected)?;
    let fresh = check_firmware_cloud(&root).await?;
    let release = select(&fresh, &id, &expected)?;
    if CLOUD_BUSY
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(err("已有固件下载任务"));
    }
    let guard = CloudGuard;
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(150))
        .build()
        .map_err(|_| err("无法创建更新连接"))?;
    let manifest = retrieve(
        &client,
        &release.manifest_url,
        MAX_MANIFEST,
        &release.manifest_sha256,
    )
    .await?;
    let m: FirmwareManifest =
        serde_json::from_slice(&manifest).map_err(|_| err("下载的固件清单无效"))?;
    validate_manifest(&m)?;
    if m.files.len() != 1
        || m.files[0].path != "bin/t113-desk"
        || m.files[0].bytes > MAX_TRANSFER_BYTES
        || m.archive_sha256 != release.archive_sha256
    {
        return Err(err("云端核心文件与清单不匹配"));
    }
    let data = retrieve(
        &client,
        &release.archive_url,
        release.archive_bytes,
        &release.archive_sha256,
    )
    .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let _download = guard;
        let _mutation = MUTATION.try_lock().map_err(|_| err("固件仓库正在更新"))?;
        let live = source_state(&root)?;
        if before.config != live.config {
            return Err(err("更新源已改变，请重新检查"));
        }
        select(&live.cloud, &id, &expected)?;
        let temp =
            tempfile::tempdir_in(root_dir(&root)).map_err(|_| err("无法创建下载临时目录"))?;
        let archive = temp.path().join("DSC-core.tar.gz");
        let sidecar = temp.path().join("DSC-core.manifest.json");
        fs::write(&archive, data)
            .and_then(|_| fs::write(&sidecar, manifest))
            .map_err(|_| err("写入下载文件失败"))?;
        import_locked(&root, &archive, Some(&sidecar), Some(&release))
    })
    .await
    .map_err(|_| err("固件校验任务未完成"))?
}
