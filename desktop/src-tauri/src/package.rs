use crate::{
    card_modules::{self, Modules, MAX_MODULES},
    model::*,
    store::{self, MAX_SOURCE},
};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

/// Read the bounded archive once. Inspection and extraction must refer to the
/// same bytes, even if another application is updating the selected file.
pub fn checked(path: &Path, expected: Option<&str>) -> Result<(CardManifest, String, String, usize)> {
    const LIMIT: u64 = 256 * 1024;
    let file = store::open_regular(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::InvalidInput => "请选择普通卡包文件",
        _ => "无法打开卡包",
    })?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(|_| "无法读取卡包")?;
    if bytes.len() as u64 > LIMIT { return Err("卡包超过 256 KiB".into()); }
    let digest = format!("{:x}", Sha256::digest(&bytes));
    if expected.is_some_and(|value| value != digest) {
        return Err("选中的卡包已变化，请重新选择".into());
    }
    let size = bytes.len();
    let (manifest, source) = unpack(&bytes)?;
    Ok((manifest, source, digest, size))
}
#[cfg(test)]
pub fn import(path: &Path) -> Result<(CardManifest, String)> {
    checked(path, None).map(|(m,s,_,_)|(m,s))
}
/// React to edits made during review, including same-version code changes.
pub fn revision(card: Option<&InstalledCard>) -> Result<String> {
    let Some(card) = card else {return Ok("absent".into())};
    let body=serde_json::to_vec(&(&card.manifest, &card.source)).map_err(|e|e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(&body)))
}
fn unpack(bytes: &[u8]) -> Result<(CardManifest, String)> {
    let mut archive = ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| "卡包必须是 ZIP".to_string())?;
    if !(2..=MAX_MODULES + 2).contains(&archive.len()) {
        return Err("卡包需要 manifest.json、card.lua 及最多 32 个 Lua 模块".into());
    }
    let mut modules = Modules::new();
    let mut remaining = MAX_SOURCE;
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
            || (!["manifest.json", "card.lua"].contains(&name.as_str())
                && card_modules::module_name(&name).is_none())
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("卡包含非法路径、符号链接或不支持文件".into());
        }
        let limit = if name != "manifest.json" {
            remaining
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
            remaining -= bytes.len();
            let text = String::from_utf8(bytes).map_err(|_| "Lua 必须为 UTF-8".to_string())?;
            if let Some(key) = card_modules::module_name(&name) {
                if modules.insert(key, text).is_some() {return Err("重复模块".into());}
            } else if source.replace(text).is_some() {return Err("重复脚本".into());}
        }
    }
    let manifest = manifest.ok_or("缺少 manifest.json")?;
    let source = source.ok_or("缺少 card.lua")?;
    store::validate_manifest(&manifest)?;
    Ok((manifest, card_modules::bundle(&source, &modules)?))
}
pub fn export(path: &Path, manifest: &CardManifest, source: &str) -> Result<()> {
    store::validate_manifest(manifest)?;
    store::validate_source(source)?;
    let (source, modules) = card_modules::split(source);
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
    for (name, text) in modules {
        archive.start_file(card_modules::module_path(&name), options).map_err(|e|e.to_string())?;
        archive.write_all(text.as_bytes()).map_err(|e|e.to_string())?;
    }
    let bytes = archive.finish().map_err(|e| e.to_string())?.into_inner();
    store::atomic_bytes(path, &bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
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
        let (_,_,expected,size)=checked(&path,None).unwrap();
        assert_eq!(expected.len(),64);
        assert!(size>0);
        assert!(checked(&path,Some(&expected)).is_ok());
        export(&path,&manifest,&format!("-- changed\n{source}")).unwrap();
        assert!(checked(&path,Some(&expected)).unwrap_err().contains("已变化"));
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
