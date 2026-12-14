use crate::{
    model::*,
    store::{self, MAX_SOURCE},
};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

pub fn import(path: &Path) -> Result<(CardManifest, String)> {
    let file = File::open(path).map_err(|_| "无法打开卡包".to_string())?;
    if file
        .metadata()
        .map_err(|_| "无法读取卡包".to_string())?
        .len()
        > 256 * 1024
    {
        return Err("卡包超过 256KiB".into());
    }
    let mut archive = ZipArchive::new(file).map_err(|_| "卡包必须是 ZIP".to_string())?;
    if archive.len() != 2 {
        return Err("卡包只能包含根目录 manifest.json 和 card.lua".into());
    }
    let mut manifest = None;
    let mut source = None;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|_| "无法读取 ZIP 条目".to_string())?;
        let name = entry.name().to_string();
        if entry.enclosed_name().is_none()
            || name.contains('\\')
            || name.contains(':')
            || entry.is_dir()
            || !["manifest.json", "card.lua"].contains(&name.as_str())
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("卡包含非法路径、符号链接或不支持文件".into());
        }
        let limit = if name == "card.lua" {
            MAX_SOURCE
        } else {
            64 * 1024
        };
        if entry.size() > limit as u64 {
            return Err("卡包解压大小超过限制".into());
        }
        let mut bytes = Vec::new();
        entry
            .by_ref()
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "卡包内容校验失败".to_string())?;
        if bytes.len() > limit {
            return Err("卡包解压大小超过限制".into());
        }
        if name == "manifest.json" {
            if manifest.is_some() {
                return Err("重复 manifest".into());
            }
            manifest = Some(
                serde_json::from_slice::<CardManifest>(&bytes)
                    .map_err(|e| format!("manifest 无效：{e}"))?,
            );
        } else {
            if source.is_some() {
                return Err("重复脚本".into());
            }
            source = Some(String::from_utf8(bytes).map_err(|_| "Lua 必须为 UTF-8".to_string())?);
        }
    }
    let manifest = manifest.ok_or("缺少 manifest.json")?;
    let source = source.ok_or("缺少 card.lua")?;
    store::validate_manifest(&manifest)?;
    store::validate_source(&source)?;
    Ok((manifest, source))
}
pub fn export(path: &Path, manifest: &CardManifest, source: &str) -> Result<()> {
    store::validate_manifest(manifest)?;
    store::validate_source(source)?;
    let mut archive = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o644);
    archive
        .start_file("manifest.json", options)
        .map_err(|e| e.to_string())?;
    archive
        .write_all(&serde_json::to_vec_pretty(manifest).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    archive
        .start_file("card.lua", options)
        .map_err(|e| e.to_string())?;
    archive
        .write_all(source.as_bytes())
        .map_err(|e| e.to_string())?;
    let bytes = archive.finish().map_err(|e| e.to_string())?.into_inner();
    store::atomic_bytes(path, &bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_card_package_round_trips() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../cards/clock");
        let mut manifest: CardManifest =
            serde_json::from_slice(&std::fs::read(root.join("manifest.json")).unwrap()).unwrap();
        manifest.id = "custom-clock".into();
        let source = std::fs::read_to_string(root.join("card.lua")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("card.t113card.zip");
        export(&path, &manifest, &source).unwrap();
        let (restored, script) = import(&path).unwrap();
        assert_eq!(restored.id, "custom-clock");
        assert_eq!(script, source);
    }
    #[test]
    fn traversal_is_rejected_without_extraction() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.zip");
        let mut z = ZipWriter::new(File::create(&path).unwrap());
        z.start_file("../outside.lua", SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"x").unwrap();
        z.start_file("manifest.json", SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"{}").unwrap();
        z.finish().unwrap();
        assert!(import(&path).is_err());
        assert!(!dir.path().join("outside.lua").exists());
    }
    #[test]
    fn decompression_limit_is_enforced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large.zip");
        let mut z = ZipWriter::new(File::create(&path).unwrap());
        z.start_file(
            "card.lua",
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )
        .unwrap();
        z.write_all(&vec![b'a'; MAX_SOURCE + 1]).unwrap();
        z.start_file("manifest.json", SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"{}").unwrap();
        z.finish().unwrap();
        assert!(import(&path).is_err());
    }
}
