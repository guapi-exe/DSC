//! Tauri adapters. Device writes share Backend::device_gate with other controls.
use crate::{
    app_settings, firmware, firmware_transfer as transfer,
    model::{AppState, Result},
    network, Backend,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tauri::{Manager, State};
async fn blocking<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|_| "固件本地任务执行失败".to_string())?
}
fn update_access(backend: &Backend, grant: Option<String>) -> Result<firmware::Access> {
    let state = backend.snapshot()?;
    let device = (!state.demo_mode && state.data.demo != Some(true) && state.device.connected)
        .then_some(state.device.id.as_str());
    Ok(firmware::Access::new(device, grant))
}
#[tauri::command]
pub async fn get_firmware_workspace(
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
) -> Result<firmware::FirmwareWorkspace> {
    let root = settings.data_dir.clone();
    let access = update_access(&backend, None)?;
    blocking(move || access.workspace(&root, firmware::get_firmware_workspace(&root)?)).await
}
#[tauri::command]
pub async fn inspect_firmware_package(
    archive_path: String,
    manifest_path: Option<String>,
) -> Result<firmware::FirmwarePackage> {
    blocking(move || {
        firmware::inspect_firmware_package(
            Path::new(&archive_path),
            manifest_path.as_deref().map(Path::new),
        )
    })
    .await
}
#[tauri::command]
pub async fn import_firmware_package(
    settings: State<'_, app_settings::SettingsManager>,
    archive_path: String,
    manifest_path: Option<String>,
) -> Result<firmware::FirmwarePackage> {
    let root = settings.data_dir.clone();
    blocking(move || {
        firmware::import_firmware_package(
            &root,
            Path::new(&archive_path),
            manifest_path.as_deref().map(Path::new),
        )
    })
    .await
}
#[tauri::command]
pub async fn export_firmware_package(
    settings: State<'_, app_settings::SettingsManager>,
    package_id: String,
    destination: String,
) -> Result<firmware::FirmwareExport> {
    let root = settings.data_dir.clone();
    blocking(move || firmware::export_firmware_package(&root, &package_id, Path::new(&destination)))
        .await
}
#[tauri::command]
pub async fn save_firmware_source(
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
    config: firmware::FirmwareSourceConfig,
) -> Result<firmware::FirmwareWorkspace> {
    let root = settings.data_dir.clone();
    let access = update_access(&backend, None)?;
    blocking(move || access.workspace(&root, firmware::save_firmware_source(&root, config)?)).await
}
#[tauri::command]
pub async fn check_firmware_cloud(
    backend: State<'_, Backend>,
    beta_code: Option<String>,
    settings: State<'_, app_settings::SettingsManager>,
) -> Result<firmware::FirmwareCloudCheck> {
    firmware::check_firmware_cloud(&settings.data_dir, &update_access(&backend, beta_code)?).await
}
fn target(backend: &Backend) -> Result<(AppState, url::Url, String)> {
    let state = backend.snapshot()?;
    if state.demo_mode || state.data.demo == Some(true) || !state.device.connected {
        return Err("请退出演示模式并连接真实设备后管理设备固件".into());
    }
    let base = network::device_url(&state.device.address)?;
    let token = crate::token(&state)?;
    Ok((state, base, token))
}
fn bound_target(backend: &Backend, job: &transfer::FirmwareJob) -> Result<(url::Url, String)> {
    let (state, base, token) = target(backend)?;
    if state.device.id != job.target_device_id || state.device.address != job.target_address {
        return Err("当前连接设备与固件任务目标不一致；未向新设备发送该任务".into());
    }
    Ok((base, token))
}
#[tauri::command]
pub async fn get_device_firmware_status(
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
    package_id: Option<String>,
) -> Result<transfer::DeviceFirmwareCapabilities> {
    let _gate = backend.device_gate.lock().await;
    let (_, base, token) = match target(&backend) {
        Ok(target) => target,
        Err(reason) => {
            return Ok(transfer::DeviceFirmwareCapabilities {
                reason: Some(reason),
                ..Default::default()
            })
        }
    };
    let mut caps = match transfer::capabilities(&base, &token).await {
        Ok(caps) => caps,
        Err(reason) => {
            return Ok(transfer::DeviceFirmwareCapabilities {
                reason: Some(format!("设备未提供可用的固件更新接口：{reason}")),
                ..Default::default()
            })
        }
    };
    if let Some(id) = package_id {
        let root = settings.data_dir.clone();
        let (package, _, manifest) =
            blocking(move || firmware::verified_archive(&root, &id)).await?;
        caps.required_bytes = Some(
            firmware::evaluate_capacity(
                &package,
                caps.available_bytes,
                caps.rollback_bytes,
                caps.installed_version.as_deref(),
            )
            .required_bytes,
        );
        if let Err(reason) = transfer::compatible(&caps, &package, &manifest) {
            caps.available = false;
            caps.reason = Some(reason);
        }
    }
    Ok(caps)
}
async fn stage_worker(app: tauri::AppHandle, root: PathBuf, job: transfer::FirmwareJob) {
    let result = async {
        let backend = app.state::<Backend>();
        let _gate = backend.device_gate.lock().await;
        let (base, token) = bound_target(&backend, &job)?;
        transfer::update_job(
            &root,
            &job.job_id,
            "verifying",
            1,
            0,
            "正在重新校验本地归档与允许的替换文件",
        )?;
        let source_root = root.clone();
        let package_id = job.package_id.clone();
        let (package, manifest, files) = blocking(move || {
            let (package, _, manifest) = firmware::verified_archive(&source_root, &package_id)?;
            firmware::validate_runtime_payload(&package, &manifest)?;
            let files = firmware::verified_runtime_files(&source_root, &package_id)?;
            Ok((package, manifest, files))
        })
        .await?;
        transfer::set_package(&root, &job.job_id, &package)?;
        transfer::upload(
            &base,
            &token,
            &job.job_id,
            &package,
            &manifest,
            &files,
            |state, progress, sent, message| {
                transfer::update_job(&root, &job.job_id, state, progress, sent, message).map(|_| ())
            },
        )
        .await
    }
    .await;
    if let Err(message) = result {
        let sent = transfer::get_job(&root, &job.job_id)
            .map(|(job, _)| job.bytes_sent)
            .unwrap_or(0);
        let _ = transfer::update_job(
            &root,
            &job.job_id,
            "failed",
            0,
            sent,
            &format!("暂存失败，未激活：{message}"),
        );
    }
    let _ = transfer::finish_worker(&root, &job.job_id);
}
#[tauri::command]
pub async fn stage_device_firmware(
    app: tauri::AppHandle,
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
    package_id: String,
) -> Result<transfer::FirmwareJob> {
    let _gate = backend
        .device_gate
        .try_lock()
        .map_err(|_| "设备正在处理其他操作，请稍后暂存固件".to_string())?;
    let (state, _, _) = target(&backend)?;
    let root = settings.data_dir.clone();
    let job = transfer::create_job(&root, &package_id, &state.device.id, &state.device.address)?;
    tauri::async_runtime::spawn(stage_worker(app, root, job.clone()));
    Ok(job)
}
#[tauri::command]
pub async fn get_device_firmware_job(
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
    job_id: String,
) -> Result<transfer::FirmwareJob> {
    let root = &settings.data_dir;
    let (job, live) = transfer::get_job(root, &job_id)?;
    if live || !matches!(job.state.as_str(), "unknown" | "ready") {
        return Ok(job);
    }
    let Ok(_gate) = backend.device_gate.try_lock() else {
        return Ok(job);
    };
    let (base, token) = bound_target(&backend, &job)?;
    match transfer::remote_job(&base, &token, &job_id).await {
        Ok(remote) => transfer::update_job(
            root,
            &job_id,
            &remote.state,
            remote.progress,
            job.bytes_sent,
            &remote.message,
        ),
        Err(message) => Ok(transfer::FirmwareJob {
            message: format!("设备任务状态暂不可读：{message}；未重新发送激活"),
            ..job
        }),
    }
}
async fn activation_worker(app: tauri::AppHandle, root: PathBuf, job: transfer::FirmwareJob) {
    let prepared = async {
        let backend = app.state::<Backend>();
        let _gate = backend.device_gate.lock().await;
        let (base, token) = bound_target(&backend, &job)?;
        let remote = transfer::remote_job(&base, &token, &job.job_id).await?;
        if remote.state != "ready" {
            return Err("设备任务未处于 ready；未发送激活".to_string());
        }
        // Exactly one POST: even a lost acknowledgement must not trigger a retry.
        let response = transfer::send_activation(&base, &token, &job.job_id).await;
        if let Err(message) = &response {
            if [
                "HTTP 400", "HTTP 401", "HTTP 403", "HTTP 404", "HTTP 409", "HTTP 422", "HTTP 501",
            ]
            .iter()
            .any(|code| message.contains(code))
            {
                return Err(format!("设备拒绝激活：{message}"));
            }
        }
        let message = if response.is_ok() {
            "已请求激活，等待设备健康检查与回退结果"
        } else {
            "激活请求的连接已中断；结果未知，正在仅查询任务状态，不会重发激活"
        };
        transfer::update_job(
            &root,
            &job.job_id,
            "activating",
            100,
            job.bytes_sent,
            message,
        )?;
        Ok(())
    }
    .await;
    if let Err(message) = prepared {
        let _ = transfer::update_job(&root, &job.job_id, "failed", 100, job.bytes_sent, &message);
        let _ = transfer::finish_worker(&root, &job.job_id);
        return;
    }
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(90) {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let backend = app.state::<Backend>();
        let _gate = backend.device_gate.lock().await;
        let (base, token) = match bound_target(&backend, &job) {
            Ok(target) => target,
            Err(message) => {
                let _ = transfer::update_job(
                    &root,
                    &job.job_id,
                    "unknown",
                    100,
                    job.bytes_sent,
                    &message,
                );
                let _ = transfer::finish_worker(&root, &job.job_id);
                return;
            }
        };
        if let Ok(remote) = transfer::remote_job(&base, &token, &job.job_id).await {
            if matches!(remote.state.as_str(), "complete" | "rolled-back" | "failed") {
                let _ = transfer::update_job(
                    &root,
                    &job.job_id,
                    &remote.state,
                    remote.progress,
                    job.bytes_sent,
                    &remote.message,
                );
                let _ = transfer::finish_worker(&root, &job.job_id);
                return;
            }
        }
    }
    let _ = transfer::update_job(
        &root,
        &job.job_id,
        "unknown",
        100,
        job.bytes_sent,
        "激活结果尚未由设备确认；请继续查询，系统不会重发激活请求",
    );
    let _ = transfer::finish_worker(&root, &job.job_id);
}
#[tauri::command]
pub async fn activate_device_firmware(
    app: tauri::AppHandle,
    backend: State<'_, Backend>,
    settings: State<'_, app_settings::SettingsManager>,
    job_id: String,
) -> Result<transfer::FirmwareJob> {
    let _gate = backend
        .device_gate
        .try_lock()
        .map_err(|_| "设备正在处理其他操作，请稍后激活".to_string())?;
    let root = settings.data_dir.clone();
    let (job, live) = transfer::get_job(&root, &job_id)?;
    if live {
        return Err("固件任务仍在执行".into());
    }
    bound_target(&backend, &job)?;
    let job = transfer::begin_activation(&root, &job_id)?;
    tauri::async_runtime::spawn(activation_worker(app, root, job.clone()));
    Ok(job)
}

#[tauri::command]
pub async fn download_firmware(
    backend: State<'_, Backend>,
    beta_code: Option<String>,
    settings: State<'_, app_settings::SettingsManager>,
    release_id: String,
    catalogue_sha256: String,
) -> Result<firmware::FirmwarePackage> {
    firmware::download_firmware(
        settings.data_dir.clone(),
        release_id,
        catalogue_sha256,
        update_access(&backend, beta_code)?,
    )
    .await
}
