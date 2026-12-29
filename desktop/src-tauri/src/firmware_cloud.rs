//! Only fetch bytes named by a freshly verified catalogue. The UI supplies no URL.
use super::*;

const CATALOG_KEY: &str = "eb7449530342dd67bdb15bbb6202510ca337eaba4cb5540c69f70cb55d027e3d";
const HOSTS: [&str; 2] = ["dsc.mcschematic.top", "dsc.mcstool.com"];

pub(super) fn presets() -> Vec<FirmwareSourceConfig> {
    HOSTS
        .iter()
        .flat_map(|host| {
            ["stable", "beta"].map(|channel| FirmwareSourceConfig {
                url: Some(format!("https://{host}/v1/firmware/{channel}/catalog.json")),
                public_key_hex: Some(CATALOG_KEY.into()),
                channel: channel.into(),
            })
        })
        .collect()
}

// Built by the native adapter. Never serialize or log the grant, including on request failure.
pub struct Access {
    update_id: Option<String>,
    grant: Option<String>,
}
impl Access {
    pub fn new(device: Option<&str>, grant: Option<String>) -> Self {
        let update_id = device.and_then(|s| {
            let tail = s.strip_prefix("dsc-")?;
            if tail.len() != 32 || !tail.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            Some(
                hex(&Sha256::digest(
                    format!("dsc-firmware-device-v1\n{s}").as_bytes(),
                ))[..32]
                    .into(),
            )
        });
        Self {
            update_id,
            grant: grant.filter(|g| !g.is_empty()),
        }
    }
    pub(super) fn official(config: &FirmwareSourceConfig) -> bool {
        presets().contains(config)
    }
    fn device(&self) -> Result<&str> {
        self.update_id
            .as_deref()
            .ok_or_else(|| err("请连接已配对的 DSC 屏幕后检查更新"))
    }
    pub(super) fn checkpoint(&self, root: &Path, config: &FirmwareSourceConfig) -> Result<PathBuf> {
        let source = hex(&Sha256::digest(
            config.url.as_deref().unwrap_or_default().as_bytes(),
        ));
        Ok(root_dir(root).join(format!("catalog-{}-{}.json", self.device()?, &source[..16])))
    }
    pub(super) fn state(&self, root: &Path) -> Result<SourceState> {
        let mut state = source_state(root)?;
        if Self::official(&state.config) {
            let path = self.checkpoint(root, &state.config)?;
            state.cloud = if path.exists() {
                read_json(&path, MAX_CATALOG * 2)?
            } else {
                pending()
            };
        }
        Ok(state)
    }
    pub fn workspace(
        &self,
        root: &Path,
        mut workspace: FirmwareWorkspace,
    ) -> Result<FirmwareWorkspace> {
        workspace.update_id = self.update_id.clone();
        if Self::official(&workspace.source) {
            workspace.cloud = if self.update_id.is_some() {
                let state = self.state(root)?;
                if state.config != workspace.source {
                    return Err(err("更新源已改变，请刷新"));
                }
                state.cloud
            } else {
                pending()
            };
            expire_cloud(&mut workspace.cloud);
        }
        Ok(workspace)
    }
    pub(super) fn request(
        &self,
        client: &reqwest::Client,
        config: &FirmwareSourceConfig,
        url: &str,
    ) -> Result<reqwest::RequestBuilder> {
        let mut req = client.get(https(url)?);
        if !Self::official(config) {
            if self.grant.is_some() {
                return Err(err("内测码仅适用于 DSC 官方内测渠道"));
            }
            return Ok(req);
        }
        let catalog = config.url.as_deref().ok_or_else(|| err("未设置更新源"))?;
        let prefix = catalog
            .strip_suffix("catalog.json")
            .ok_or_else(|| err("官方目录路径无效"))?;
        if url==catalog {req=req.header("X-DSC-Catalog", "2");}
        if url != catalog {
            let (name, part) = url
                .strip_prefix(prefix)
                .and_then(|p| p.split_once('/'))
                .ok_or_else(|| err("拒绝向其他地址发送设备信息"))?;
            if !identifier(name) || !matches!(part, "core.tar.gz" | "core.manifest.json") {
                return Err(err("固件文件路径无效"));
            }
        }
        req = req.header("X-DSC-Device", self.device()?);
        if config.channel == "beta" {
            let code = self
                .grant
                .as_deref()
                .ok_or_else(|| err("请输入内测授权码"))?;
            if code.len() != 48
                || !code.starts_with("dsc1_")
                || !code
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                return Err(err("内测授权码格式不正确"));
            }
            req = req.bearer_auth(code);
        }
        Ok(req)
    }
}

pub(super) fn pending() -> FirmwareCloudCheck {
    FirmwareCloudCheck {
        status: "not-checked".into(),
        warning: None,
        ..Default::default()
    }
}
pub(super) fn status_error(config: &FirmwareSourceConfig, status: reqwest::StatusCode) -> String {
    if Access::official(config) && config.channel == "beta" {
        match status.as_u16() {
            401 => return err("请输入有效的内测授权码"),
            403 => return err("内测授权码已失效或不属于当前屏幕"),
            _ => {}
        }
    }
    err(&format!("固件服务暂时不可用（HTTP {}）", status.as_u16()))
}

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

async fn retrieve(
    client: &reqwest::Client,
    access: &Access,
    config: &FirmwareSourceConfig,
    url: &str,
    max: u64,
    sha256: &str,
) -> Result<Vec<u8>> {
    let mut response = access
        .request(client, config, url)?
        .send()
        .await
        .map_err(|_| err("无法连接固件下载服务"))?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(status_error(config, response.status()));
    }
    if response.content_length().is_some_and(|n| n > max) {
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

pub async fn download(
    root: PathBuf,
    id: String,
    expected: String,
    access: Access,
) -> Result<FirmwarePackage> {
    let before = access.state(&root)?;
    select(&before.cloud, &id, &expected)?;
    let fresh = check_firmware_cloud(&root, &access).await?;
    if fresh.status == "error" {
        return Err(fresh.warning.unwrap_or_else(|| err("请重新检查更新")));
    }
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
        &access,
        &before.config,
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
        &access,
        &before.config,
        &release.archive_url,
        release.archive_bytes,
        &release.archive_sha256,
    )
    .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let _download = guard;
        let _mutation = MUTATION.try_lock().map_err(|_| err("固件仓库正在更新"))?;
        let live = access.state(&root)?;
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

#[cfg(test)]
mod official_tests {
    use super::*;
    #[test]
    fn verifies_deployed_empty_catalog_with_the_bundled_key() {
        let bytes=br#"{"algorithm":"ed25519","payload":"{\"schemaVersion\":1,\"targetModel\":\"t113-s3\",\"channel\":\"stable\",\"issuedAt\":\"2026-12-16T08:18:58.708Z\",\"expiresAt\":\"2026-12-23T08:18:58.708Z\",\"releases\":[]}","signatureHex":"80e6a92f8bd0fcb0a245a462273c9055ba640e7f8dab430b26444dc7f174209fbc8964d961dcb67f25455e68b713f6486cbb3f2332141b2f5b52fc8aae1f6d02"}"#;
        let issued = DateTime::parse_from_rfc3339("2026-12-16T08:18:59Z")
            .unwrap()
            .with_timezone(&Utc);
        let initial = FirmwareCloudCheck::default();
        assert!(verify_catalog(bytes, &presets()[0], &initial, issued)
            .unwrap()
            .releases
            .is_empty());
        assert!(verify_catalog(bytes, &presets()[1], &initial, issued).is_err());
    }
    #[test]
    fn device_and_grant_headers_only_reach_exact_pinned_channel() {
        let client = reqwest::Client::new();
        let token = format!("dsc1_{}", "a".repeat(43));
        let access = Access::new(Some(&format!("dsc-{}", "1".repeat(32))), Some(token));
        assert_eq!(access.device().unwrap(), "8f5740b07f7f9cc945ecc2b9cb0c701d");
        let beta = &presets()[1];
        let request = |url: &str| {
            access
                .request(&client, beta, url)
                .and_then(|req| req.build().map_err(|_| err("request")))
        };
        for url in [
            beta.url.as_deref().unwrap(),
            "https://dsc.mcschematic.top/v1/firmware/beta/core-123/core.manifest.json",
            "https://dsc.mcschematic.top/v1/firmware/beta/core-123/core.tar.gz",
        ] {
            let req = request(url).unwrap();
            assert_eq!(req.headers()["x-dsc-device"], access.device().unwrap());
            assert!(req.headers().contains_key("authorization"));
        }
        for bad in [
            "https://other.test/v1/firmware/beta/core-123/core.tar.gz",
            "https://dsc.mcschematic.top/v1/firmware/stable/core-123/core.tar.gz",
            "https://dsc.mcschematic.top/v1/firmware/beta/../core.tar.gz",
            "https://dsc.mcschematic.top/v1/firmware/beta/core-123/core.tar.gz?x",
        ] {
            assert!(request(bad).is_err());
        }
        let stable = &presets()[0];
        let req = access
            .request(&client, stable, stable.url.as_deref().unwrap())
            .unwrap()
            .build()
            .unwrap();
        assert!(!req.headers().contains_key("authorization"));
        let mut custom = beta.clone();
        custom.url = Some("https://custom.test/catalog.json".into());
        assert!(access
            .request(&client, &custom, custom.url.as_deref().unwrap())
            .is_err());
        let ordinary = Access::new(Some("t113-desk"), None);
        let req = ordinary
            .request(&client, &custom, custom.url.as_deref().unwrap())
            .unwrap()
            .build()
            .unwrap();
        assert!(!req.headers().contains_key("x-dsc-device"));
        assert!(ordinary
            .request(&client, stable, stable.url.as_deref().unwrap())
            .is_err());
    }
    #[test]
    fn switching_screens_cannot_reuse_another_screens_checkpoint() {
        let _g = super::super::tests::TEST_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let source = presets().remove(0);
        save_firmware_source(root, source.clone()).unwrap();
        let a = Access::new(Some(&format!("dsc-{}", "1".repeat(32))), None);
        let b = Access::new(Some(&format!("dsc-{}", "2".repeat(32))), None);
        let mut cloud = pending();
        cloud.status = "verified".into();
        write_json(&a.checkpoint(root, &source).unwrap(), &cloud).unwrap();
        assert_eq!(a.state(root).unwrap().cloud.status, "verified");
        assert_eq!(b.state(root).unwrap().cloud.status, "not-checked");
        save_firmware_source(root, presets().remove(1)).unwrap();
        assert_eq!(a.state(root).unwrap().cloud.status, "not-checked");
        save_firmware_source(root, source).unwrap();
        assert_eq!(a.state(root).unwrap().cloud.status, "verified");
    }
}
