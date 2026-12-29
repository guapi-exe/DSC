//! Verified local application packages and an explicitly configured signed catalogue.
//! This module never writes a board, executes archive content, or flashes a system image.
#[path = "firmware_cloud.rs"]
mod cloud;
use chrono::{DateTime, Utc};
use cloud::verify_download;
pub use cloud::{download as download_firmware, Access};
use flate2::read::MultiGzDecoder;
use ring::signature;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;
const MODEL: &str = "t113-s3";
const MAX_ARCHIVE: u64 = 256 * 1024 * 1024;
const MAX_IMAGE: u64 = 2 * 1024 * 1024 * 1024;
const MAX_UNPACKED: u64 = 512 * 1024 * 1024;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_FILES: usize = 8192;
const MAX_MANIFEST: u64 = 4 * 1024 * 1024;
const MAX_CATALOG: u64 = 1024 * 1024;
const MAX_PACKAGES: usize = 32;
const REPOSITORY_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const DOMAIN: &[u8] = b"dsc-firmware-catalog-v1\n";
static MUTATION: Mutex<()> = Mutex::new(());
static CLOUD_BUSY: AtomicBool = AtomicBool::new(false);
struct CloudGuard;
impl Drop for CloudGuard {
    fn drop(&mut self) {
        CLOUD_BUSY.store(false, Ordering::Release);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FirmwareKind {
    DeviceRuntime,
    SystemImage,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FirmwareFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FirmwareManifest {
    pub schema_version: Option<u32>,
    pub kind: Option<FirmwareKind>,
    pub target_model: Option<String>,
    pub version: Option<String>,
    pub payload_mode: Option<String>,
    pub base_version: Option<String>,
    pub archive_sha256: String,
    pub files: Vec<FirmwareFile>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FirmwarePackage {
    pub id: String,
    pub version: Option<String>,
    pub target_model: Option<String>,
    pub kind: FirmwareKind,
    pub payload_mode: String,
    pub base_version: Option<String>,
    pub archive_name: String,
    pub archive_bytes: u64,
    pub unpacked_bytes: u64,
    pub file_count: usize,
    pub imported_at: Option<String>,
    pub integrity: String,
    pub authenticity: String,
    #[serde(default)]
    pub encrypted_core: bool,
    pub install_mode: String,
    pub warnings: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FirmwareSourceConfig {
    pub url: Option<String>,
    pub public_key_hex: Option<String>,
    pub channel: String,
}
impl Default for FirmwareSourceConfig {
    fn default() -> Self {
        Self {
            url: None,
            public_key_hex: None,
            channel: "stable".into(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FirmwareRelease {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub release_notes: Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub rollback: Option<bool>,
    pub id: String,
    pub version: String,
    pub target_model: String,
    pub kind: FirmwareKind,
    pub payload_mode: String,
    pub base_version: Option<String>,
    pub archive_url: String,
    pub manifest_url: String,
    pub archive_sha256: String,
    pub manifest_sha256: String,
    pub archive_bytes: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FirmwareCloudCheck {
    pub status: String,
    pub checked_at: Option<String>,
    pub issued_at: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub catalogue_sha256: Option<String>,
    pub releases: Vec<FirmwareRelease>,
    pub warning: Option<String>,
}
impl Default for FirmwareCloudCheck {
    fn default() -> Self {
        Self {
            status: "unconfigured".into(),
            checked_at: None,
            issued_at: None,
            expires_at: None,
            catalogue_sha256: None,
            releases: vec![],
            warning: Some("尚未配置固件云源和签名公钥".into()),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmwareWorkspace {
    pub official_sources: Vec<FirmwareSourceConfig>,
    pub update_id: Option<String>,
    pub packages: Vec<FirmwarePackage>,
    pub source: FirmwareSourceConfig,
    pub cloud: FirmwareCloudCheck,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmwareCapacity {
    pub supported: bool,
    pub required_bytes: u64,
    pub available_bytes: u64,
    pub reason: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmwareExport {
    pub archive_path: String,
    pub manifest_path: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SourceState {
    config: FirmwareSourceConfig,
    cloud: FirmwareCloudCheck,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SignedCatalog {
    algorithm: String,
    payload: String,
    signature_hex: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Catalog {
    schema_version: u32,
    target_model: String,
    channel: String,
    issued_at: String,
    expires_at: String,
    releases: Vec<FirmwareRelease>,
}

fn err(message: &str) -> String {
    message.into()
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn decode_hex(value: &str, size: usize) -> Result<Vec<u8>> {
    if value.len() != size * 2 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(err("十六进制校验值长度或格式无效"));
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16)
                .map_err(|_| err("校验值无效"))
        })
        .collect()
}
fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn version_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 48
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
}
fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && value != "."
        && value != ".."
}
fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}
fn regular(path: &Path, limit: u64) -> Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path).map_err(|_| err("文件不存在或不可读"))?;
    if is_link(&meta) || !meta.is_file() || meta.len() == 0 || meta.len() > limit {
        return Err(err("文件类型或大小不符合固件安全限制"));
    }
    Ok(meta)
}
fn directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|_| err("无法创建固件仓库目录"))?;
    let meta = fs::symlink_metadata(path).map_err(|_| err("无法读取固件仓库目录"))?;
    if is_link(&meta) || !meta.is_dir() {
        return Err(err("固件仓库不能使用链接或重解析点"));
    }
    Ok(())
}
fn read_json<T: serde::de::DeserializeOwned>(path: &Path, limit: u64) -> Result<T> {
    regular(path, limit)?;
    serde_json::from_reader(BufReader::new(
        File::open(path).map_err(|_| err("无法打开固件元数据"))?,
    ))
    .map_err(|_| err("固件元数据格式无效，原文件未修改"))
}
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let parent = path.parent().ok_or_else(|| err("固件元数据路径无效"))?;
    directory(parent)?;
    let mut temp =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| err("无法创建固件临时文件"))?;
    {
        let mut writer = BufWriter::new(&mut temp);
        serde_json::to_writer(&mut writer, value).map_err(|_| err("无法写入固件元数据"))?;
        writer.flush().map_err(|_| err("无法完成固件元数据写入"))?;
    }
    temp.as_file()
        .sync_all()
        .map_err(|_| err("无法同步固件元数据"))?;
    temp.persist(path).map_err(|_| err("无法提交固件元数据"))?;
    Ok(())
}
fn hash_file(path: &Path, limit: u64) -> Result<(u64, String)> {
    regular(path, limit)?;
    let mut input = BufReader::new(File::open(path).map_err(|_| err("无法打开固件包"))?);
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    let mut count = 0u64;
    loop {
        let n = input.read(&mut buffer).map_err(|_| err("固件包读取失败"))?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > limit {
            return Err(err("固件包超过大小限制"));
        }
        hash.update(&buffer[..n]);
    }
    Ok((count, hex(&hash.finalize())))
}
fn safe_path(path: &str) -> bool {
    if path.is_empty()
        || path.len() > 512
        || path.contains('\\')
        || path.contains(':')
        || path.chars().any(char::is_control)
    {
        return false;
    }
    path.split('/').all(|part| {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
            || part.contains(['<', '>', '"', '|', '?', '*'])
        {
            return false;
        }
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        ![
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        ]
        .contains(&stem.as_str())
    })
}
fn runtime_path(path: &str) -> bool {
    if !safe_path(path) {
        return false;
    }
    if ["README.md", "THIRD-PARTY-NOTICES.md"].contains(&path) {
        return true;
    }
    let Some((top, tail)) = path.split_once('/') else {
        return false;
    };
    if ![
        "bin", "lib", "cards", "assets", "deploy", "docs", "protocol", "licenses",
    ]
    .contains(&top)
    {
        return false;
    }
    if top == "bin" && !["t113-desk", "side-screen", "dsc-update-helper"].contains(&tail) {
        return false;
    }
    if top == "lib"
        && (tail.starts_with("libc.")
            || tail.starts_with("ld-musl")
            || tail.starts_with("ld-linux"))
    {
        return false;
    }
    true
}
fn archive_parts(name: &str) -> Result<(&str, FirmwareKind)> {
    if name.len() > 255 || name.contains(['/', '\\']) {
        return Err(err("归档名称无效"));
    }
    for (suffix, kind) in [(".tar.gz", FirmwareKind::DeviceRuntime), (".img", FirmwareKind::SystemImage)] {
        if let Some((stem, ext)) = name.split_at_checked(name.len().saturating_sub(suffix.len())) {
            if !stem.is_empty() && ext.eq_ignore_ascii_case(suffix) {
                return Ok((stem, kind));
            }
        }
    }
    Err(err("支持 .tar.gz 应用包或附有型号清单的 .img 镜像"))
}
fn sidecar(path: &Path, expected: Option<&FirmwareKind>) -> Result<PathBuf> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| err("固件文件名无效"))?;
    let (stem, kind) = archive_parts(name)?;
    if expected.is_some_and(|v| v != &kind) {
        return Err(err("归档扩展名与清单包类型不一致"));
    }
    Ok(path.with_file_name(format!("{stem}.manifest.json")))
}
fn validate_manifest(m: &FirmwareManifest) -> Result<(FirmwareKind, String, bool, u64)> {
    if !digest(&m.archive_sha256) || m.files.is_empty() || m.files.len() > MAX_FILES {
        return Err(err("固件清单校验值或文件数量无效"));
    }
    let legacy = m.schema_version.is_none();
    if legacy
        && (m.kind.is_some()
            || m.target_model.is_some()
            || m.version.is_some()
            || m.payload_mode.is_some()
            || m.base_version.is_some())
    {
        return Err(err("新版固件元数据必须声明 schemaVersion"));
    }
    let kind = if legacy {
        FirmwareKind::DeviceRuntime
    } else {
        if m.schema_version != Some(1)
            || m.target_model.as_deref() != Some(MODEL)
            || !m.version.as_deref().is_some_and(version_id)
        {
            return Err(err("固件格式、目标型号或版本不受支持"));
        }
        m.kind.clone().ok_or_else(|| err("固件缺少 kind 类型"))?
    };
    let mode = if legacy {
        "legacy"
    } else {
        m.payload_mode.as_deref().unwrap_or("full")
    };
    if !["legacy", "full", "delta"].contains(&mode) || (!legacy && mode == "legacy") {
        return Err(err("固件 payloadMode 无效"));
    }
    if mode == "delta"
        && (kind != FirmwareKind::DeviceRuntime
            || !m.base_version.as_deref().is_some_and(version_id))
    {
        return Err(err("差量应用包必须声明有效 baseVersion"));
    }
    if mode != "delta" && m.base_version.is_some() {
        return Err(err("仅差量应用包可声明 baseVersion"));
    }
    let mut names = BTreeSet::new();
    let mut total = 0u64;
    for file in &m.files {
        if !safe_path(&file.path)
            || !digest(&file.sha256)
            || !names.insert(file.path.to_lowercase())
        {
            return Err(err("固件清单含不安全、重复路径或无效摘要"));
        }
        if kind == FirmwareKind::DeviceRuntime
            && (!runtime_path(&file.path) || file.bytes > MAX_FILE)
        {
            return Err(err("应用包路径或单文件大小不受支持"));
        }
        total = total
            .checked_add(file.bytes)
            .ok_or_else(|| err("固件总大小溢出"))?;
    }
    for name in &names {
        let mut parent = name.as_str();
        while let Some((prefix, _)) = parent.rsplit_once('/') {
            if names.contains(prefix) {
                return Err(err("清单中文件路径与目录路径冲突"));
            }
            parent = prefix;
        }
    }
    if kind == FirmwareKind::DeviceRuntime {
        if total > MAX_UNPACKED || !names.contains("bin/t113-desk") {
            return Err(err("应用包缺少主程序或展开大小超限"));
        }
        if !legacy && mode == "full" && !names.contains("deploy/start-desk.sh") {
            return Err(err(
                "完整应用包缺少 deploy/start-desk.sh；差量包需显式声明 delta",
            ));
        }
    } else if m.files.len() != 1 || total > MAX_IMAGE || total < 512 {
        return Err(err("系统镜像仅支持单个 512 字节至 2 GiB 的原始镜像文件"));
    }
    Ok((kind, mode.into(), legacy, total))
}
fn octal(bytes: &[u8]) -> Result<u64> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| err("tar 数字字段无效"))?
        .trim_matches(['\0', ' ']);
    if text.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(text, 8).map_err(|_| err("tar 数字字段超限或编码不支持"))
}
fn tar_string(bytes: &[u8]) -> Result<String> {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end])
        .map(String::from)
        .map_err(|_| err("tar 路径必须为 UTF-8"))
}
fn read_exact(input: &mut impl Read, bytes: &mut [u8]) -> Result<()> {
    input
        .read_exact(bytes)
        .map_err(|_| err("固件归档截断或压缩校验失败"))
}
fn padding(input: &mut impl Read, size: u64) -> Result<()> {
    let amount = ((512 - size % 512) % 512) as usize;
    let mut bytes = [0; 512];
    read_exact(input, &mut bytes[..amount])
}
fn pax_path(bytes: &[u8]) -> Result<Option<String>> {
    let mut offset = 0;
    let mut path = None;
    while offset < bytes.len() {
        let space = bytes[offset..]
            .iter()
            .position(|b| *b == b' ')
            .ok_or_else(|| err("PAX 记录无效"))?
            + offset;
        let len = std::str::from_utf8(&bytes[offset..space])
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(|| err("PAX 长度无效"))?;
        let end = offset
            .checked_add(len)
            .filter(|end| *end <= bytes.len() && *end > space + 1)
            .ok_or_else(|| err("PAX 记录越界"))?;
        if bytes[end - 1] != b'\n' {
            return Err(err("PAX 记录未结束"));
        }
        let pair =
            std::str::from_utf8(&bytes[space + 1..end - 1]).map_err(|_| err("PAX 内容无效"))?;
        let (key, value) = pair.split_once('=').ok_or_else(|| err("PAX 字段无效"))?;
        match key {
            "path" => {
                if path.replace(value.into()).is_some() {
                    return Err(err("重复 PAX 路径"));
                }
            }
            "mtime" | "atime" | "ctime" => {}
            _ => return Err(err("不支持改变大小、链接或稀疏布局的 PAX 字段")),
        }
        offset = end;
    }
    Ok(path)
}
fn verify_tar(
    path: &Path,
    manifest: &FirmwareManifest,
    mut collected: Option<&mut Vec<(FirmwareFile, Vec<u8>)>>,
) -> Result<bool> {
    let mut encrypted_core = false;
    let file = File::open(path).map_err(|_| err("无法打开应用归档"))?;
    let decoder = MultiGzDecoder::new(BufReader::new(file));
    let limit = MAX_UNPACKED + 32 * 1024 * 1024;
    let mut input = decoder.take(limit + 1);
    let expected: BTreeMap<_, _> = manifest
        .files
        .iter()
        .map(|f| (f.path.as_str(), f))
        .collect();
    let mut seen = BTreeSet::new();
    let mut pending = None;
    let mut entries = 0usize;
    let mut expanded = 0u64;
    loop {
        let mut header = [0u8; 512];
        read_exact(&mut input, &mut header)?;
        if header.iter().all(|b| *b == 0) {
            let mut second = [0; 512];
            read_exact(&mut input, &mut second)?;
            if second.iter().any(|b| *b != 0) || pending.is_some() {
                return Err(err("tar 结束标记无效"));
            }
            let mut tail = [0; 8192];
            loop {
                let n = input
                    .read(&mut tail)
                    .map_err(|_| err("gzip 尾部校验失败"))?;
                if n == 0 {
                    break;
                }
                if tail[..n].iter().any(|b| *b != 0) {
                    return Err(err("tar 结束后含隐藏数据"));
                }
            }
            if input.limit() == 0 {
                return Err(err("应用归档展开数据超限"));
            }
            break;
        }
        entries += 1;
        if entries > MAX_FILES * 2 + 64 {
            return Err(err("tar 条目数量超限"));
        }
        let sum: u64 = header
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    *b as u64
                }
            })
            .sum();
        if octal(&header[148..156])? != sum {
            return Err(err("tar 头校验失败"));
        }
        if &header[257..262] != b"ustar" {
            return Err(err("仅支持 ustar/PAX 应用归档"));
        }
        let size = octal(&header[124..136])?;
        let mode = octal(&header[100..108])?;
        if mode & 0o7000 != 0 {
            return Err(err("应用归档不得含 setuid/setgid/sticky 权限"));
        }
        let kind = header[156];
        if kind == b'x' {
            if size > 65536 || pending.is_some() {
                return Err(err("PAX 元数据过大或重复"));
            }
            let mut data = vec![0; size as usize];
            read_exact(&mut input, &mut data)?;
            padding(&mut input, size)?;
            pending = pax_path(&data)?;
            continue;
        }
        let name = tar_string(&header[..100])?;
        let prefix = tar_string(&header[345..500])?;
        let name = pending.take().unwrap_or_else(|| {
            if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            }
        });
        if kind == b'5' {
            if size != 0
                || !safe_path(name.trim_end_matches('/'))
                || !(name == "t113-desk/" || name.starts_with("t113-desk/"))
            {
                return Err(err("tar 目录条目无效"));
            }
            continue;
        }
        if kind != b'0' && kind != 0 {
            return Err(err("应用归档不得包含链接、设备、FIFO 或特殊条目"));
        }
        let relative = name
            .strip_prefix("t113-desk/")
            .ok_or_else(|| err("应用归档必须位于 t113-desk/ 根目录"))?;
        if !runtime_path(relative) || !seen.insert(relative.to_lowercase()) {
            return Err(err("应用归档含重复或不安全路径"));
        }
        let expected = expected
            .get(relative)
            .ok_or_else(|| err("归档含未在清单声明的文件"))?;
        if size != expected.bytes || size > MAX_FILE {
            return Err(err("应用文件大小与清单不一致"));
        }
        expanded = expanded
            .checked_add(size)
            .ok_or_else(|| err("应用展开大小溢出"))?;
        if expanded > MAX_UNPACKED {
            return Err(err("应用展开大小超限"));
        }
        let mut payload = if collected.is_some() {
            Vec::with_capacity(size as usize)
        } else {
            Vec::new()
        };
        let mut left = size;
        let mut hash = Sha256::new();
        let mut buffer = [0; 65536];
        let mut first = Vec::new();
        while left > 0 {
            let n = left.min(buffer.len() as u64) as usize;
            read_exact(&mut input, &mut buffer[..n])?;
            if first.len() < 20 {
                let take = (20 - first.len()).min(n);
                first.extend_from_slice(&buffer[..take]);
            }
            hash.update(&buffer[..n]);
            if collected.is_some() {
                payload.extend_from_slice(&buffer[..n]);
            }
            left -= n as u64;
        }
        if hex(&hash.finalize()) != expected.sha256 {
            return Err(err("应用文件 SHA256 与清单不一致"));
        }
        // A protected image is opaque to the host. Only the target authenticates
        // and opens it. Never admit a sealed file as a helper or a full image.
        let sealed = relative == "bin/t113-desk"
            && manifest.payload_mode.as_deref() == Some("delta")
            && manifest.files.len() == 1
            && size >= 184
            && first.starts_with(b"DSCENC01");
        encrypted_core |= sealed;
        if relative.starts_with("bin/")
            && !sealed
            && (first.len() < 20
                || &first[..6] != b"\x7fELF\x01\x01"
                || u16::from_le_bytes([first[18], first[19]]) != 40)
        {
            return Err(err("设备程序必须为 ARM32 ELF 或独立加密核心差量包"));
        }
        if let Some(files) = collected.as_deref_mut() {
            files.push(((**expected).clone(), payload));
        }
        padding(&mut input, size)?;
    }
    if seen.len() != manifest.files.len() {
        return Err(err("应用归档缺少清单文件"));
    }
    Ok(encrypted_core)
}
fn inspect(
    archive: &Path,
    manifest_path: &Path,
    name: Option<&str>,
) -> Result<(FirmwarePackage, FirmwareManifest)> {
    let manifest: FirmwareManifest = read_json(manifest_path, MAX_MANIFEST)?;
    let (kind, mode, legacy, total) = validate_manifest(&manifest)?;
    let limit = if kind == FirmwareKind::SystemImage {
        MAX_IMAGE
    } else {
        MAX_ARCHIVE
    };
    let (bytes, hash) = hash_file(archive, limit)?;
    if hash != manifest.archive_sha256 {
        return Err(err(&format!(
            "归档 SHA-256 与清单不一致。\n实测 SHA-256：{hash}\n清单 SHA-256：{}",
            manifest.archive_sha256
        )));
    }
    let encrypted_core = if kind == FirmwareKind::DeviceRuntime {
        verify_tar(archive, &manifest, None)?
    } else {
        if manifest.files[0].bytes != bytes || manifest.files[0].sha256 != hash {
            return Err(err("系统镜像逐文件校验不一致"));
        }
        false
    };
    let mut warnings =
        vec!["SHA256 校验确认文件一致性，不证明发布者身份；此本地包未验证发布签名。".into()];
    if legacy {
        warnings
            .push("旧清单未声明型号、版本和格式，仅可检验、入库及导出；不能用于设备更新。".into());
    }
    if kind == FirmwareKind::SystemImage {
        warnings.push(
            "未验证启动分区、A/B 槽或回退布局；整系统镜像仅可检验和导出，禁止在线刷写。".into(),
        );
    }
    let install_mode = if !legacy && kind == FirmwareKind::DeviceRuntime {
        "staged-runtime"
    } else {
        "export-only"
    };
    let archive_name = name
        .map(String::from)
        .or_else(|| {
            archive
                .file_name()
                .and_then(|s| s.to_str())
                .map(String::from)
        })
        .ok_or_else(|| err("归档名称无效"))?;
    if archive_parts(&archive_name)?.1 != kind {
        return Err(err("归档扩展名与清单包类型不一致"));
    }
    Ok((
        FirmwarePackage {
            id: hash,
            version: manifest.version.clone(),
            target_model: manifest.target_model.clone(),
            kind,
            payload_mode: mode,
            base_version: manifest.base_version.clone(),
            archive_name,
            archive_bytes: bytes,
            unpacked_bytes: total,
            file_count: manifest.files.len(),
            imported_at: None,
            integrity: "verified".into(),
            authenticity: "unsigned-local".into(),
            encrypted_core,
            install_mode: install_mode.into(),
            warnings,
        },
        manifest,
    ))
}
pub fn inspect_firmware_package(
    archive: &Path,
    manifest: Option<&Path>,
) -> Result<FirmwarePackage> {
    let sidecar = manifest
        .map(PathBuf::from)
        .map(Ok)
        .unwrap_or_else(|| sidecar(archive, None))?;
    inspect(archive, &sidecar, None).map(|result| result.0)
}
fn root_dir(root: &Path) -> PathBuf {
    root.join("firmware")
}
fn package_dir(root: &Path, id: &str) -> Result<PathBuf> {
    if !digest(id) {
        return Err(err("固件 ID 无效"));
    }
    Ok(root_dir(root).join("packages").join(id))
}
fn checked_directory(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(|_| err("固件目录不存在或不可读"))?;
    if is_link(&meta) || !meta.is_dir() {
        return Err(err("固件目录不能使用链接或重解析点"));
    }
    Ok(())
}
fn source_state(root: &Path) -> Result<SourceState> {
    if root_dir(root).exists() {
        checked_directory(&root_dir(root))?;
    }
    let path = root_dir(root).join("source.json");
    if !path.exists() {
        let mut state = SourceState {
            config: cloud::presets().remove(0),
            cloud: cloud::pending(),
        };
        if let (Some(url), Some(key)) = (
            option_env!("DSC_FIRMWARE_CATALOG_URL"),
            option_env!("DSC_FIRMWARE_PUBLIC_KEY"),
        ) {
            if !url.is_empty() && !key.is_empty() {
                state.config.url = Some(url.into());
                state.config.public_key_hex = Some(key.into());
                validate_source(&state.config)?;
                state.cloud.status = "not-checked".into();
                state.cloud.warning = None;
            }
        }
        return Ok(state);
    }
    read_json(&path, MAX_CATALOG * 2)
}
fn expire_cloud(cloud: &mut FirmwareCloudCheck) {
    if cloud.status == "verified"
        && cloud
            .expires_at
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .is_none_or(|expiry| expiry <= Utc::now())
    {
        cloud.status = "stale".into();
        cloud.releases.clear();
        cloud.warning = Some("上次验证的云目录已过期，请重新检查".into());
    }
}
pub fn get_firmware_workspace(root: &Path) -> Result<FirmwareWorkspace> {
    let mut state = source_state(root)?;
    expire_cloud(&mut state.cloud);
    let folder = root_dir(root).join("packages");
    let mut packages = Vec::new();
    if folder.exists() {
        let meta = fs::symlink_metadata(&folder).map_err(|_| err("无法读取固件仓库"))?;
        if is_link(&meta) || !meta.is_dir() {
            return Err(err("固件仓库目录无效"));
        }
        for entry in fs::read_dir(folder).map_err(|_| err("无法列出固件仓库"))? {
            let entry = entry.map_err(|_| err("固件仓库目录项无效"))?;
            let id = entry.file_name().to_string_lossy().into_owned();
            if !digest(&id) {
                continue;
            }
            let meta = fs::symlink_metadata(entry.path()).map_err(|_| err("无法读取固件包目录"))?;
            if is_link(&meta) || !meta.is_dir() {
                return Err(err("固件包目录不得为链接"));
            }
            let package: FirmwarePackage = read_json(&entry.path().join("package.json"), 65536)?;
            if package.id != id {
                return Err(err("固件仓库记录 ID 不一致"));
            }
            packages.push(package);
            if packages.len() > MAX_PACKAGES {
                return Err(err("固件仓库版本数量超限"));
            }
        }
    }
    packages.sort_by(|a, b| b.imported_at.cmp(&a.imported_at).then(a.id.cmp(&b.id)));
    Ok(FirmwareWorkspace {
        official_sources: cloud::presets(),
        update_id: None,
        packages,
        source: state.config,
        cloud: state.cloud,
    })
}
fn copy_bounded(source: &Path, destination: &Path, limit: u64) -> Result<()> {
    let input = File::open(source).map_err(|_| err("无法打开导入文件"))?;
    let mut output =
        BufWriter::new(File::create(destination).map_err(|_| err("无法创建导入文件"))?);
    let copied = std::io::copy(&mut input.take(limit + 1), &mut output)
        .map_err(|_| err("无法复制固件文件；请检查本机剩余空间"))?;
    if copied > limit {
        return Err(err("导入文件在复制时超过安全大小上限"));
    }
    output.flush().map_err(|_| err("无法完成固件文件复制"))?;
    output
        .get_ref()
        .sync_all()
        .map_err(|_| err("无法同步固件复制文件"))?;
    Ok(())
}
pub fn import_firmware_package(
    root: &Path,
    archive: &Path,
    manifest: Option<&Path>,
) -> Result<FirmwarePackage> {
    let _guard = MUTATION.try_lock().map_err(|_| err("固件仓库正在更新"))?;
    import_locked(root, archive, manifest, None)
}
fn import_locked(
    root: &Path,
    archive: &Path,
    manifest: Option<&Path>,
    release: Option<&FirmwareRelease>,
) -> Result<FirmwarePackage> {
    let sidecar = manifest
        .map(PathBuf::from)
        .map(Ok)
        .unwrap_or_else(|| sidecar(archive, None))?;
    let declared: FirmwareManifest = read_json(&sidecar, MAX_MANIFEST)?;
    let (kind, _, _, _) = validate_manifest(&declared)?;
    let archive_limit = if kind == FirmwareKind::SystemImage {
        MAX_IMAGE
    } else {
        MAX_ARCHIVE
    };
    regular(archive, archive_limit)?;
    let repo = root_dir(root);
    directory(&repo)?;
    let packages = repo.join("packages");
    directory(&packages)?;
    let temp = tempfile::tempdir_in(&repo).map_err(|_| err("无法创建固件导入临时目录"))?;
    let copied = temp.path().join("archive.bin");
    copy_bounded(archive, &copied, archive_limit)?;
    let copied_manifest = temp.path().join("manifest.json");
    copy_bounded(&sidecar, &copied_manifest, MAX_MANIFEST)?;
    let name = archive
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| err("固件名称无效"))?;
    let (mut package, _) = inspect(&copied, &copied_manifest, Some(name))?;
    if let Some(release) = release {
        verify_download(&package, &copied_manifest, release)?;
        package.authenticity = "signed-catalog".into();
        package.warnings = vec!["发布目录签名和文件哈希已验证。核心由设备验签、解密。".into()];
    }
    let current = get_firmware_workspace(root)?;
    if let Some(existing) = current.packages.iter().find(|p| p.id == package.id) {
        let (verified, _, _) = verified_archive(root, &existing.id)?;
        if let Some(release) = release {
            let dir = package_dir(root, &existing.id)?;
            verify_download(&verified, &dir.join("manifest.json"), release)?;
            package.imported_at = existing.imported_at.clone();
            package.archive_name = verified.archive_name;
            write_json(&dir.join("package.json"), &package)?;
            return Ok(package);
        }
        return Ok(existing.clone());
    }
    if current.packages.len() >= MAX_PACKAGES
        || current
            .packages
            .iter()
            .try_fold(package.archive_bytes, |sum, p| {
                sum.checked_add(p.archive_bytes)
            })
            .is_none_or(|bytes| bytes > REPOSITORY_BYTES)
    {
        return Err(err("固件仓库达到 32 个版本或 4 GiB 上限"));
    }
    package.imported_at = Some(Utc::now().to_rfc3339());
    write_json(&temp.path().join("package.json"), &package)?;
    fs::rename(temp.path(), package_dir(root, &package.id)?)
        .map_err(|_| err("无法提交固件导入；已有仓库未改变"))?;
    Ok(package)
}
/// Revalidates stored bytes before handing a local file to the deployment transport.
pub fn verified_archive(
    root: &Path,
    id: &str,
) -> Result<(FirmwarePackage, PathBuf, FirmwareManifest)> {
    checked_directory(&root_dir(root))?;
    checked_directory(&root_dir(root).join("packages"))?;
    let dir = package_dir(root, id)?;
    let meta = fs::symlink_metadata(&dir).map_err(|_| err("固件包不存在"))?;
    if is_link(&meta) || !meta.is_dir() {
        return Err(err("固件包目录无效"));
    }
    let stored: FirmwarePackage = read_json(&dir.join("package.json"), 65536)?;
    let archive = dir.join("archive.bin");
    let (mut package, manifest) = inspect(
        &archive,
        &dir.join("manifest.json"),
        Some(&stored.archive_name),
    )?;
    if package.id != id || stored.id != id {
        return Err(err("固件仓库摘要不一致"));
    }
    package.imported_at = stored.imported_at;
    Ok((package, archive, manifest))
}
pub const MAX_TRANSFER_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_TRANSFER_FILES: usize = 64;
pub fn allowed_runtime_update_path(path: &str) -> bool {
    if path == "bin/t113-desk" {
        return true;
    }
    let parts: Vec<_> = path.split('/').collect();
    parts.len() == 3
        && parts[0] == "cards"
        && crate::store::valid_id(parts[1])
        && ["card.lua", "manifest.json"].contains(&parts[2])
}
pub fn validate_runtime_payload(
    package: &FirmwarePackage,
    manifest: &FirmwareManifest,
) -> Result<()> {
    if package.kind != FirmwareKind::DeviceRuntime
        || package.install_mode != "staged-runtime"
        || package.payload_mode != "delta"
        || package.target_model.as_deref() != Some(MODEL)
    {
        return Err(err(
            "首版在线更新仅接受明确型号的 delta 应用包；完整包、旧包和系统镜像仅可导出",
        ));
    }
    if manifest.files.len() > MAX_TRANSFER_FILES
        || package.unpacked_bytes > MAX_TRANSFER_BYTES
        || manifest
            .files
            .iter()
            .any(|file| file.bytes == 0 || !allowed_runtime_update_path(&file.path))
    {
        return Err(err(
            "在线更新仅支持非空、8 MiB / 64 文件以内的 bin/t113-desk 与合法卡片源码、清单",
        ));
    }
    Ok(())
}
/// Collect only the explicitly allowed, small runtime payload. The same bounded
/// tar parser verifies each entry again; no general filesystem extraction exists.
pub fn verified_runtime_files(root: &Path, id: &str) -> Result<Vec<(FirmwareFile, Vec<u8>)>> {
    let (package, archive, manifest) = verified_archive(root, id)?;
    validate_runtime_payload(&package, &manifest)?;
    let mut files = Vec::new();
    verify_tar(&archive, &manifest, Some(&mut files))?;
    Ok(files)
}
pub fn export_firmware_package(
    root: &Path,
    id: &str,
    destination: &Path,
) -> Result<FirmwareExport> {
    let (package, archive, _) = verified_archive(root, id)?;
    if !destination.is_absolute() {
        return Err(err("导出路径必须为绝对路径"));
    }
    let manifest = sidecar(destination, Some(&package.kind))?;
    if destination.exists() || manifest.exists() {
        return Err(err("导出目标已存在，请选择新文件名"));
    }
    let parent = destination.parent().ok_or_else(|| err("导出路径无效"))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|_| err("无法创建导出文件"))?;
    std::io::copy(
        &mut File::open(&archive).map_err(|_| err("无法读取归档"))?,
        &mut temp,
    )
    .map_err(|_| err("固件导出失败"))?;
    temp.as_file()
        .sync_all()
        .map_err(|_| err("无法同步导出归档"))?;
    let mut meta = tempfile::NamedTempFile::new_in(parent).map_err(|_| err("无法创建导出清单"))?;
    std::io::copy(
        &mut File::open(package_dir(root, &package.id)?.join("manifest.json"))
            .map_err(|_| err("无法读取清单"))?,
        &mut meta,
    )
    .map_err(|_| err("无法导出清单"))?;
    meta.as_file()
        .sync_all()
        .map_err(|_| err("无法同步导出清单"))?;
    meta.persist_noclobber(&manifest)
        .map_err(|_| err("导出清单目标已存在或不可写"))?;
    if temp.persist_noclobber(destination).is_err() {
        let _ = fs::remove_file(&manifest);
        return Err(err("导出归档目标已存在或不可写"));
    }
    Ok(FirmwareExport {
        archive_path: destination.to_string_lossy().into_owned(),
        manifest_path: manifest.to_string_lossy().into_owned(),
    })
}
/// The caller supplies actual free bytes on the update volume and rollback bytes
/// of the installed files. No old-slot space is assumed reclaimable beforehand.
pub fn evaluate_capacity(
    package: &FirmwarePackage,
    available_bytes: u64,
    rollback_bytes: u64,
    installed_version: Option<&str>,
) -> FirmwareCapacity {
    let storage = package.archive_bytes.saturating_add(rollback_bytes);
    capacity_with_storage(package, available_bytes, storage, installed_version)
}

pub(crate) fn capacity_with_storage(
    package: &FirmwarePackage,
    available_bytes: u64,
    extra_bytes: u64,
    installed_version: Option<&str>,
) -> FirmwareCapacity {
    let required_bytes = extra_bytes
        .saturating_add(package.unpacked_bytes)
        .saturating_add(1024 * 1024);
    let reason = if package.install_mode != "staged-runtime" {
        Some("此包仅支持检验和导出".into())
    } else if package.payload_mode == "delta"
        && package.base_version.as_deref() != installed_version
    {
        Some("设备当前版本与差量包 baseVersion 不匹配".into())
    } else if available_bytes < required_bytes {
        Some("设备更新卷空间不足，不能同时保留暂存内容与回退副本".into())
    } else {
        None
    };
    FirmwareCapacity {
        supported: reason.is_none(),
        required_bytes,
        available_bytes,
        reason,
    }
}
fn https(value: &str) -> Result<url::Url> {
    let url = url::Url::parse(value).map_err(|_| err("云源地址无效"))?;
    if value.len() > 2048
        || url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(err("云源必须为不含凭据或片段的 HTTPS 地址"));
    }
    Ok(url)
}
fn validate_source(config: &FirmwareSourceConfig) -> Result<()> {
    if !identifier(&config.channel) {
        return Err(err("云源通道无效"));
    }
    match (&config.url, &config.public_key_hex) {
        (None, None) => Ok(()),
        (Some(url), Some(key)) => {
            https(url)?;
            decode_hex(key, 32)?;
            Ok(())
        }
        _ => Err(err("云源 URL 与 Ed25519 公钥必须同时设置或同时清空")),
    }
}
pub fn save_firmware_source(
    root: &Path,
    config: FirmwareSourceConfig,
) -> Result<FirmwareWorkspace> {
    validate_source(&config)?;
    let _guard = MUTATION.try_lock().map_err(|_| err("固件仓库正在更新"))?;
    let old = source_state(root)?;
    let cloud = if old.config == config {
        old.cloud
    } else {
        FirmwareCloudCheck {
            status: if config.url.is_some() {
                "not-checked"
            } else {
                "unconfigured"
            }
            .into(),
            warning: Some(
                if config.url.is_some() {
                    "云源已保存，尚未检查签名目录"
                } else {
                    "尚未配置固件云源和签名公钥"
                }
                .into(),
            ),
            ..Default::default()
        }
    };
    write_json(
        &root_dir(root).join("source.json"),
        &SourceState { config, cloud },
    )?;
    get_firmware_workspace(root)
}
fn verify_catalog(
    bytes: &[u8],
    config: &FirmwareSourceConfig,
    previous: &FirmwareCloudCheck,
    now: DateTime<Utc>,
) -> Result<FirmwareCloudCheck> {
    validate_source(config)?;
    if bytes.len() as u64 > MAX_CATALOG {
        return Err(err("云端固件目录超过大小上限"));
    }
    let envelope: SignedCatalog =
        serde_json::from_slice(bytes).map_err(|_| err("云端签名目录格式无效"))?;
    if envelope.algorithm != "ed25519" {
        return Err(err("云端目录签名算法不受支持"));
    }
    let key = decode_hex(
        config
            .public_key_hex
            .as_deref()
            .ok_or_else(|| err("未配置云源公钥"))?,
        32,
    )?;
    let sig = decode_hex(&envelope.signature_hex, 64)?;
    let mut signed = DOMAIN.to_vec();
    signed.extend_from_slice(envelope.payload.as_bytes());
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(&signed, &sig)
        .map_err(|_| err("固件目录签名验证失败"))?;
    let catalog: Catalog =
        serde_json::from_str(&envelope.payload).map_err(|_| err("已签名目录内容无效"))?;
    let issued =
        DateTime::parse_from_rfc3339(&catalog.issued_at).map_err(|_| err("目录签发时间无效"))?;
    let expires =
        DateTime::parse_from_rfc3339(&catalog.expires_at).map_err(|_| err("目录到期时间无效"))?;
    if catalog.schema_version != 1
        || catalog.target_model != MODEL
        || catalog.channel != config.channel
        || catalog.releases.len() > 64
    {
        return Err(err("固件目录型号、通道、格式或版本数量不匹配"));
    }
    if issued > now + chrono::Duration::minutes(5)
        || expires <= now
        || expires <= issued
        || expires - issued > chrono::Duration::days(31)
    {
        return Err(err("固件目录已过期或有效期无效"));
    }
    if previous
        .issued_at
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .is_some_and(|last| issued < last)
    {
        return Err(err("拒绝较旧签发时间的固件目录，防止目录回放"));
    }
    let catalogue_sha256 = hex(&Sha256::digest(envelope.payload.as_bytes()));
    if previous
        .issued_at
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .is_some_and(|last| last == issued)
        && previous
            .catalogue_sha256
            .as_deref()
            .is_some_and(|hash| hash != catalogue_sha256)
    {
        return Err(err("相同签发时间的目录内容发生变化，拒绝替换"));
    }
    let mut ids = BTreeSet::new();
    for release in &catalog.releases {
        if release.release_notes.as_ref().is_some_and(|x|x.len()>4096)
            || (release.rollback==Some(true) && (release.payload_mode!="delta" || release.release_notes.as_deref().is_none_or(|s|s.trim().is_empty())))
            || !identifier(&release.id)
            || !ids.insert(&release.id)
            || !version_id(&release.version)
            || release.target_model != MODEL
            || !digest(&release.archive_sha256)
            || !digest(&release.manifest_sha256)
            || release.archive_bytes == 0
            || release.archive_bytes
                > if release.kind == FirmwareKind::SystemImage {
                    MAX_IMAGE
                } else {
                    MAX_ARCHIVE
                }
        {
            return Err(err("云端固件版本记录无效"));
        }
        https(&release.archive_url)?;
        https(&release.manifest_url)?;
        if !["full", "delta"].contains(&release.payload_mode.as_str())
            || (release.payload_mode == "delta"
                && (release.kind != FirmwareKind::DeviceRuntime
                    || !release.base_version.as_deref().is_some_and(version_id)))
            || (release.payload_mode != "delta" && release.base_version.is_some())
        {
            return Err(err("云端固件差量基线无效"));
        }
    }
    Ok(FirmwareCloudCheck {
        status: "verified".into(),
        checked_at: Some(now.to_rfc3339()),
        issued_at: Some(catalog.issued_at),
        expires_at: Some(catalog.expires_at),
        catalogue_sha256: Some(catalogue_sha256),
        releases: catalog.releases,
        warning: None,
    })
}
pub async fn check_firmware_cloud(root: &Path, access: &Access) -> Result<FirmwareCloudCheck> {
    if CLOUD_BUSY
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(err("固件云目录检查正在进行"));
    }
    let _cloud_guard = CloudGuard;
    let old = access.state(root)?;
    validate_source(&old.config)?;
    let Some(url) = old.config.url.as_deref() else {
        return Ok(FirmwareCloudCheck::default());
    };
    let result = async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| err("无法创建固件 HTTPS 客户端"))?;
        let mut response = access
            .request(&client, &old.config, url)?
            .send()
            .await
            .map_err(|_| err("无法连接固件云源"))?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(cloud::status_error(&old.config, response.status()));
        }
        if response.content_length().is_some_and(|n| n > MAX_CATALOG) {
            return Err(err("固件云目录响应过大"));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| err("固件云目录读取失败"))?
        {
            if body.len() + chunk.len() > MAX_CATALOG as usize {
                return Err(err("固件云目录响应超限"));
            }
            body.extend_from_slice(&chunk);
        }
        verify_catalog(&body, &old.config, &old.cloud, Utc::now())
    }
    .await;
    let _guard = MUTATION
        .try_lock()
        .map_err(|_| err("固件仓库正在更新，请重试云检查"))?;
    let current = access.state(root)?;
    if current.config != old.config {
        return Err(err("检查期间云源配置发生变化，请重试"));
    }
    let cloud = match result {
        Ok(cloud) => cloud,
        Err(message) => FirmwareCloudCheck {
            status: "error".into(),
            checked_at: Some(Utc::now().to_rfc3339()),
            issued_at: current.cloud.issued_at,
            expires_at: current.cloud.expires_at,
            catalogue_sha256: current.cloud.catalogue_sha256,
            releases: vec![],
            warning: Some(message),
        },
    };
    if Access::official(&current.config) {
        write_json(&access.checkpoint(root, &current.config)?, &cloud)?;
    } else {
        write_json(
            &root_dir(root).join("source.json"),
            &SourceState {
                config: current.config,
                cloud: cloud.clone(),
            },
        )?;
    }
    Ok(cloud)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::{json, Value};
    pub(super) static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn arm() -> Vec<u8> {
        let mut value = vec![0u8; 64];
        value[..6].copy_from_slice(b"\x7fELF\x01\x01");
        value[18] = 40;
        value
    }
    fn tar(entries: &[(String, Vec<u8>, u8)]) -> Vec<u8> {
        let mut raw = Vec::new();
        for (name, bytes, kind) in entries {
            let mut header = [0u8; 512];
            assert!(name.len() <= 100);
            header[..name.len()].copy_from_slice(name.as_bytes());
            header[100..108].copy_from_slice(b"0000755\0");
            header[108..116].copy_from_slice(b"0000000\0");
            header[116..124].copy_from_slice(b"0000000\0");
            header[124..136].copy_from_slice(format!("{:011o}\0", bytes.len()).as_bytes());
            header[136..148].copy_from_slice(b"00000000000\0");
            header[148..156].fill(b' ');
            header[156] = *kind;
            header[257..263].copy_from_slice(b"ustar\0");
            header[263..265].copy_from_slice(b"00");
            let sum: u64 = header.iter().map(|b| *b as u64).sum();
            header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
            raw.extend_from_slice(&header);
            raw.extend_from_slice(bytes);
            raw.resize(raw.len() + ((512 - bytes.len() % 512) % 512), 0);
        }
        raw.resize(raw.len() + 1024, 0);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&raw).unwrap();
        encoder.finish().unwrap()
    }
    fn fixture(dir: &Path) -> (PathBuf, PathBuf, FirmwareManifest) {
        let entries = vec![
            ("t113-desk/bin/t113-desk".into(), arm(), b'0'),
            (
                "t113-desk/deploy/start-desk.sh".into(),
                b"#!/bin/sh\nexec bin/t113-desk\n".to_vec(),
                b'0',
            ),
        ];
        let archive = tar(&entries);
        let path = dir.join("sample.tar.gz");
        fs::write(&path, &archive).unwrap();
        let meta = dir.join("sample.manifest.json");
        let manifest = FirmwareManifest {
            schema_version: Some(1),
            kind: Some(FirmwareKind::DeviceRuntime),
            target_model: Some(MODEL.into()),
            version: Some("1.2.3".into()),
            payload_mode: Some("full".into()),
            base_version: None,
            archive_sha256: hex(&Sha256::digest(&archive)),
            files: entries
                .iter()
                .map(|(path, bytes, _)| FirmwareFile {
                    path: path.strip_prefix("t113-desk/").unwrap().into(),
                    bytes: bytes.len() as u64,
                    sha256: hex(&Sha256::digest(bytes)),
                })
                .collect(),
        };
        fs::write(&meta, serde_json::to_vec(&manifest).unwrap()).unwrap();
        (path, meta, manifest)
    }
    fn replace_tar(
        path: &Path,
        meta: &Path,
        mut manifest: FirmwareManifest,
        entries: &[(String, Vec<u8>, u8)],
    ) {
        let archive = tar(entries);
        manifest.archive_sha256 = hex(&Sha256::digest(&archive));
        fs::write(path, archive).unwrap();
        fs::write(meta, serde_json::to_vec(&manifest).unwrap()).unwrap();
    }
    fn signed(payload: &Value) -> (FirmwareSourceConfig, Vec<u8>) {
        let key = Ed25519KeyPair::from_seed_unchecked(&[7u8; 32]).unwrap();
        let payload = serde_json::to_string(payload).unwrap();
        let mut message = DOMAIN.to_vec();
        message.extend_from_slice(payload.as_bytes());
        let body=serde_json::to_vec(&json!({"algorithm":"ed25519","payload":payload,"signatureHex":hex(key.sign(&message).as_ref())})).unwrap();
        (
            FirmwareSourceConfig {
                url: Some("https://updates.example.test/catalog.json".into()),
                public_key_hex: Some(hex(key.public_key().as_ref())),
                channel: "stable".into(),
            },
            body,
        )
    }
    fn catalog() -> Value {
        json!({"schemaVersion":1,"targetModel":"t113-s3","channel":"stable","issuedAt":"2026-12-06T00:00:00Z","expiresAt":"2026-12-07T00:00:00Z","releases":[{"id":"runtime-1","version":"1.2.3","targetModel":"t113-s3","kind":"device-runtime","payloadMode":"full","baseVersion":null,"archiveUrl":"https://updates.example.test/runtime.tar.gz","manifestUrl":"https://updates.example.test/runtime.manifest.json","archiveSha256":"a".repeat(64),"manifestSha256":"b".repeat(64),"archiveBytes":1234}]})
    }
    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-06T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn verified_package_import_deduplicates_exports_and_rechecks_saved_bytes() {
        let _g = TEST_LOCK.lock().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("manager");
        let (archive, manifest, _) = fixture(temp.path());
        let inspected = inspect_firmware_package(&archive, None).unwrap();
        assert_eq!(inspected.install_mode, "staged-runtime");
        assert_eq!(inspected.file_count, 2);
        assert_eq!(inspected.authenticity, "unsigned-local");
        let first = import_firmware_package(&root, &archive, Some(&manifest)).unwrap();
        let second = import_firmware_package(&root, &archive, None).unwrap();
        assert_eq!(first.imported_at, second.imported_at);
        assert_eq!(get_firmware_workspace(&root).unwrap().packages.len(), 1);
        let output =
            export_firmware_package(&root, &first.id, &temp.path().join("export.tar.gz")).unwrap();
        assert_eq!(
            inspect_firmware_package(Path::new(&output.archive_path), None)
                .unwrap()
                .id,
            first.id
        );
        assert!(
            export_firmware_package(&root, &first.id, Path::new(&output.archive_path)).is_err()
        );
        fs::write(
            package_dir(&root, &first.id).unwrap().join("archive.bin"),
            b"tampered",
        )
        .unwrap();
        assert!(verified_archive(&root, &first.id).is_err());
    }
    #[test]
    fn export_preserves_the_stem_and_rejects_conflicting_image_types() {
        let _g = TEST_LOCK.lock().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("manager");
        let (archive, _, _) = fixture(temp.path());
        let pkg = import_firmware_package(&root, &archive, None).unwrap();
        let wrong = temp.path().join("版本 A.IMG");
        assert!(export_firmware_package(&root, &pkg.id, &wrong).is_err());
        assert!(!wrong.exists());
        assert!(!temp.path().join("版本 A.manifest.json").exists());
        let good = temp.path().join("版本 A.TAR.Gz");
        export_firmware_package(&root, &pkg.id, &good).unwrap();
        assert!(temp.path().join("版本 A.manifest.json").is_file());
        assert_eq!(inspect_firmware_package(&good, None).unwrap().id, pkg.id);
    }
    #[test]
    fn legacy_archive_filename_never_grants_model_version_or_installability() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, meta, manifest) = fixture(temp.path());
        fs::write(
            &meta,
            serde_json::to_vec(
                &json!({"archiveSha256":manifest.archive_sha256,"files":manifest.files}),
            )
            .unwrap(),
        )
        .unwrap();
        let renamed = temp.path().join("t113-desk-99.0.0-arm-tina.tar.gz");
        fs::rename(archive, &renamed).unwrap();
        let package = inspect_firmware_package(&renamed, Some(&meta)).unwrap();
        assert_eq!(package.install_mode, "export-only");
        assert_eq!(package.payload_mode, "legacy");
        assert!(package.version.is_none() && package.target_model.is_none());
    }
    #[test]
    fn hashes_sizes_and_model_are_checked_independently() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, meta, manifest) = fixture(temp.path());
        for changed in [
            {
                let mut m = manifest.clone();
                m.target_model = Some("other-board".into());
                m
            },
            {
                let mut m = manifest.clone();
                m.files[0].bytes += 1;
                m
            },
            {
                let mut m = manifest.clone();
                m.files[0].sha256 = "f".repeat(64);
                m
            },
            {
                let mut m = manifest.clone();
                m.archive_sha256 = "0".repeat(64);
                m
            },
        ] {
            fs::write(&meta, serde_json::to_vec(&changed).unwrap()).unwrap();
            assert!(inspect_firmware_package(&archive, Some(&meta)).is_err());
        }
    }
    #[test]
    fn modified_archive_reports_computed_and_expected_sha256() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, meta, manifest) = fixture(temp.path());
        let valid = inspect_firmware_package(&archive, Some(&meta)).unwrap();
        assert_eq!(valid.id, manifest.archive_sha256);

        let mut bytes = fs::read(&archive).unwrap();
        bytes.push(0x7f);
        fs::write(&archive, &bytes).unwrap();
        let actual = hex(&Sha256::digest(&bytes));
        assert_ne!(actual, manifest.archive_sha256);
        let error = inspect_firmware_package(&archive, Some(&meta)).unwrap_err();
        assert!(error.contains(&format!("实测 SHA-256：{actual}")));
        assert!(error.contains(&format!("清单 SHA-256：{}", manifest.archive_sha256)));
    }
    #[test]
    fn archive_rejects_traversal_links_duplicates_and_unlisted_files() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, meta, manifest) = fixture(temp.path());
        let valid = ("t113-desk/bin/t113-desk".into(), arm(), b'0');
        let script = (
            "t113-desk/deploy/start-desk.sh".into(),
            b"#!/bin/sh\nexec bin/t113-desk\n".to_vec(),
            b'0',
        );
        for extra in [
            ("t113-desk/../escape".into(), vec![], b'0'),
            ("t113-desk/docs/link".into(), vec![], b'2'),
            valid.clone(),
            ("t113-desk/docs/undeclared".into(), vec![], b'0'),
        ] {
            replace_tar(
                &archive,
                &meta,
                manifest.clone(),
                &[valid.clone(), script.clone(), extra],
            );
            assert!(inspect_firmware_package(&archive, None).is_err());
        }
    }
    #[test]
    fn manifest_rejects_windows_aliases_file_parent_conflicts_and_large_files() {
        let temp = tempfile::tempdir().unwrap();
        let (_, _, manifest) = fixture(temp.path());
        for bad in [
            "../a",
            "/a",
            "docs/a:ads",
            "docs/a\\b",
            "docs/CON.txt",
            "docs/name.",
            "docs/./a",
            "docs//a",
        ] {
            let mut changed = manifest.clone();
            changed.files[1].path = bad.into();
            assert!(validate_manifest(&changed).is_err(), "{bad}");
        }
        let mut duplicate = manifest.clone();
        let mut file = duplicate.files[0].clone();
        file.path = "BIN/T113-DESK".into();
        duplicate.files.push(file);
        assert!(validate_manifest(&duplicate).is_err());
        let mut conflict = manifest.clone();
        conflict.files.push(FirmwareFile {
            path: "docs/a".into(),
            bytes: 0,
            sha256: "0".repeat(64),
        });
        conflict.files.push(FirmwareFile {
            path: "docs/a/b".into(),
            bytes: 0,
            sha256: "0".repeat(64),
        });
        assert!(validate_manifest(&conflict).is_err());
        let mut huge = manifest;
        huge.files[0].bytes = MAX_FILE + 1;
        assert!(validate_manifest(&huge).is_err());
    }
    #[test]
    fn wrong_cpu_and_truncated_gzip_fail_even_with_matching_archive_digest() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, meta, mut manifest) = fixture(temp.path());
        let mut wrong = arm();
        wrong[18] = 62;
        manifest.files[0].sha256 = hex(&Sha256::digest(&wrong));
        replace_tar(
            &archive,
            &meta,
            manifest,
            &[
                ("t113-desk/bin/t113-desk".into(), wrong, b'0'),
                (
                    "t113-desk/deploy/start-desk.sh".into(),
                    b"#!/bin/sh\nexec bin/t113-desk\n".to_vec(),
                    b'0',
                ),
            ],
        );
        assert!(inspect_firmware_package(&archive, None).is_err());
        let (archive, meta, mut manifest) = fixture(temp.path());
        let mut bytes = fs::read(&archive).unwrap();
        bytes.truncate(bytes.len() - 4);
        manifest.archive_sha256 = hex(&Sha256::digest(&bytes));
        fs::write(&archive, bytes).unwrap();
        fs::write(meta, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(inspect_firmware_package(&archive, None).is_err());
    }
    #[test]
    fn pax_long_paths_are_checked_and_cannot_escape_the_root() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, meta, manifest) = fixture(temp.path());
        let value = "path=t113-desk/../escape\n";
        let mut size = value.len() + 2;
        loop {
            let next = value.len() + size.to_string().len() + 1;
            if next == size {
                break;
            }
            size = next;
        }
        let pax = format!("{size} {value}").into_bytes();
        replace_tar(
            &archive,
            &meta,
            manifest,
            &[
                ("PaxHeader".into(), pax, b'x'),
                ("placeholder".into(), arm(), b'0'),
            ],
        );
        assert!(inspect_firmware_package(&archive, None).is_err());
    }
    #[test]
    fn system_image_is_verified_but_always_export_only() {
        let temp = tempfile::tempdir().unwrap();
        let image = temp.path().join("system.img");
        let bytes = vec![0x55; 512];
        fs::write(&image, &bytes).unwrap();
        let hash = hex(&Sha256::digest(&bytes));
        let manifest = json!({"schemaVersion":1,"kind":"system-image","targetModel":"t113-s3","version":"1.0","payloadMode":"full","archiveSha256":hash,"files":[{"path":"system.img","bytes":512,"sha256":hash}]});
        fs::write(
            temp.path().join("system.manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        let package = inspect_firmware_package(&image, None).unwrap();
        assert_eq!(package.install_mode, "export-only");
        assert!(!evaluate_capacity(&package, u64::MAX, 0, Some("1.0")).supported);
    }
    #[test]
    fn capacity_requires_space_for_rollback_and_exact_delta_base() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, meta, mut manifest) = fixture(temp.path());
        manifest.payload_mode = Some("delta".into());
        manifest.base_version = Some("1.2.2".into());
        fs::write(meta, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let package = inspect_firmware_package(&archive, None).unwrap();
        assert!(!evaluate_capacity(&package, u64::MAX, 1000, Some("1.2.1")).supported);
        let required = evaluate_capacity(&package, 0, 1000, Some("1.2.2")).required_bytes;
        assert_eq!(
            required,
            package.archive_bytes + package.unpacked_bytes + 1000 + 1024 * 1024
        );
        assert!(!evaluate_capacity(&package, required - 1, 1000, Some("1.2.2")).supported);
        assert!(evaluate_capacity(&package, required, 1000, Some("1.2.2")).supported);
    }
    #[test]
    fn official_source_defaults_and_explicit_disabled_and_custom_choices_persist() {
        let _g = TEST_LOCK.lock().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let workspace = get_firmware_workspace(temp.path()).unwrap();
        assert_eq!(workspace.official_sources, cloud::presets());
        if option_env!("DSC_FIRMWARE_CATALOG_URL")
            .unwrap_or_default()
            .is_empty()
        {
            assert_eq!(workspace.source, workspace.official_sources[0]);
        }
        save_firmware_source(temp.path(), FirmwareSourceConfig::default()).unwrap();
        let workspace = get_firmware_workspace(temp.path()).unwrap();
        assert!(workspace.source.url.is_none());
        assert_eq!(workspace.cloud.status, "unconfigured");
        assert!(workspace.cloud.releases.is_empty());
        let (config, _) = signed(&catalog());
        let result = save_firmware_source(temp.path(), config.clone()).unwrap();
        assert_eq!(result.source, config);
        assert_eq!(result.cloud.status, "not-checked");
        let mut invalid = config.clone();
        invalid.url = Some("http://updates.example.test/catalog".into());
        assert!(save_firmware_source(temp.path(), invalid).is_err());
        let mut invalid = config;
        invalid.url = Some("https://user:secret@updates.example.test/catalog".into());
        assert!(save_firmware_source(temp.path(), invalid).is_err());
        assert_eq!(
            get_firmware_workspace(temp.path())
                .unwrap()
                .source
                .url
                .as_deref(),
            Some("https://updates.example.test/catalog.json")
        );
    }
    #[test]
    fn ed25519_catalogue_verifies_real_signature_and_rejects_tampering() {
        let (config, bytes) = signed(&catalog());
        let empty = FirmwareCloudCheck::default();
        let verified = verify_catalog(&bytes, &config, &empty, now()).unwrap();
        assert_eq!(verified.status, "verified");
        assert_eq!(verified.releases.len(), 1);
        assert!(
            verify_catalog(&bytes, &config, &verified, now()).is_ok(),
            "same signed catalogue can be checked again"
        );
        let mut envelope: Value = serde_json::from_slice(&bytes).unwrap();
        envelope["payload"] = json!(envelope["payload"]
            .as_str()
            .unwrap()
            .replace("1.2.3", "1.2.4"));
        assert!(verify_catalog(
            &serde_json::to_vec(&envelope).unwrap(),
            &config,
            &empty,
            now()
        )
        .is_err());
        let mut wrong = config;
        wrong.public_key_hex = Some("00".repeat(32));
        assert!(verify_catalog(&bytes, &wrong, &empty, now()).is_err());
    }
    #[test]
    fn signed_catalogue_rejects_expiry_rollback_wrong_channel_and_http_assets() {
        let (config, bytes) = signed(&catalog());
        let empty = FirmwareCloudCheck::default();
        let verified = verify_catalog(&bytes, &config, &empty, now()).unwrap();
        assert!(
            verify_catalog(&bytes, &config, &empty, now() + chrono::Duration::days(2)).is_err()
        );
        let mut newer = verified.clone();
        newer.issued_at = Some("2026-12-06T01:00:00Z".into());
        assert!(verify_catalog(&bytes, &config, &newer, now()).is_err());
        let mut changed = catalog();
        changed["releases"][0]["version"] = json!("1.2.4");
        let (_, bytes) = signed(&changed);
        assert!(
            verify_catalog(&bytes, &config, &verified, now()).is_err(),
            "same issue time cannot replace the pinned content"
        );
        for (field, value) in [("channel", "beta"), ("targetModel", "other-board")] {
            let mut changed = catalog();
            changed[field] = json!(value);
            let (_, bytes) = signed(&changed);
            assert!(verify_catalog(&bytes, &config, &empty, now()).is_err());
        }
        let mut changed = catalog();
        changed["releases"][0]["archiveUrl"] = json!("http://example.test/archive");
        let (_, bytes) = signed(&changed);
        assert!(verify_catalog(&bytes, &config, &empty, now()).is_err());
    }
    #[test]
    fn downloaded_delta_must_match_both_signed_hashes_version_and_envelope() {
        let _guard = TEST_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (archive, meta, mut manifest) = fixture(dir.path());
        manifest.base_version = Some("1.2.2".into());
        manifest.payload_mode = Some("delta".into());
        manifest.files.truncate(1);
        let mut sealed = vec![0; 184];
        sealed[..8].copy_from_slice(b"DSCENC01");
        for (bytes, ok) in [(arm(), false), (sealed, true)] {
            manifest.files[0].bytes = bytes.len() as u64;
            manifest.files[0].sha256 = hex(&Sha256::digest(&bytes));
            replace_tar(
                &archive,
                &meta,
                manifest.clone(),
                &[("t113-desk/bin/t113-desk".into(), bytes, b'0')],
            );
            let mut entry = catalog();
            let r = &mut entry["releases"][0];
            r["payloadMode"] = json!("delta");
            r["baseVersion"] = json!("1.2.2");
            let (size, digest) = hash_file(&archive, MAX_ARCHIVE).unwrap();
            r["archiveBytes"] = json!(size);
            r["archiveSha256"] = json!(digest);
            r["manifestSha256"] = json!(hash_file(&meta, MAX_MANIFEST).unwrap().1);
            let (config, body) = signed(&entry);
            let checked =
                verify_catalog(&body, &config, &FirmwareCloudCheck::default(), now()).unwrap();
            let release = &checked.releases[0];
            let run =
                |r: &FirmwareRelease| import_locked(dir.path(), &archive, Some(&meta), Some(r));
            let mut bad = release.clone();
            bad.version = "1.2.4".into();
            assert!(run(&bad).is_err());
            bad = release.clone();
            bad.manifest_sha256 = "7".repeat(64);
            assert!(run(&bad).is_err());
            bad = release.clone();
            bad.archive_sha256 = "8".repeat(64);
            assert!(run(&bad).is_err());
            let result = run(release);
            assert_eq!(result.is_ok(), ok, "{:?}", result.err());
        }
    }
    #[test]
    fn encrypted_core_transport_preserves_bytes_and_rejects_wrong_envelopes() {
        let dir = tempfile::tempdir().unwrap();
        let (archive, meta, mut manifest) = fixture(dir.path());
        let mut envelope = vec![0; 184];
        envelope[..8].copy_from_slice(b"DSCENC01");
        manifest.base_version = manifest.version.clone();
        manifest.files.truncate(1);
        for (mode, len, allowed) in [
            ("delta", 184, true),
            ("full", 184, false),
            ("delta", 183, false),
        ] {
            manifest.payload_mode = Some(mode.into());
            let bytes = envelope[..len].to_vec();
            manifest.files[0].bytes = len as u64;
            manifest.files[0].sha256 = hex(&Sha256::digest(&bytes));
            replace_tar(
                &archive,
                &meta,
                manifest.clone(),
                &[("t113-desk/bin/t113-desk".into(), bytes.clone(), b'0')],
            );
            let mut files = Vec::new();
            assert_eq!(
                verify_tar(&archive, &manifest, Some(&mut files)).is_ok(),
                allowed
            );
            if allowed {
                assert_eq!(files[0].1, bytes);
            }
        }
    }
    #[test]
    fn bounded_runtime_reader_returns_only_verified_allowed_delta_entries() {
        let _guard = TEST_LOCK.lock().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let (archive, meta, mut manifest) = fixture(temp.path());
        manifest.payload_mode = Some("delta".into());
        manifest.base_version = manifest.version.clone();
        manifest.files.retain(|file| file.path == "bin/t113-desk");
        replace_tar(
            &archive,
            &meta,
            manifest,
            &[("t113-desk/bin/t113-desk".into(), arm(), b'0')],
        );
        let root = temp.path().join("manager");
        let package = import_firmware_package(&root, &archive, None).unwrap();
        let files = verified_runtime_files(&root, &package.id).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0.path, "bin/t113-desk");
        assert_eq!(files[0].1, arm());
    }
}
