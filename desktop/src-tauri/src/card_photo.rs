//! Card photos travel independently from persistent settings. Only a checked
//! SHA-256 identifier is synced with the card. The two local slots isolate a
//! pending edit from the currently saved photo, even when the app is offline.
use crate::{
    device_hub::image_digest,
    device_sync,
    model::{AppState, Result},
    store, Backend,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::Method;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub(crate) fn valid_digest(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn slots(root: &Path, device: &str, card: &str) -> [PathBuf; 2] {
    let key = format!(
        "{:x}",
        Sha256::digest(format!("{device}\0{card}").as_bytes())
    );
    [0, 1].map(|i| root.with_file_name(format!("card-photo-{key}-{i}.jpg")))
}
fn local(b: &Backend, s: &AppState, card: &str) -> Result<[PathBuf; 2]> {
    let item = crate::find_card(s, card)?;
    if !item.builtin
        || !item
            .manifest
            .settings
            .iter()
            .any(|f| f.key == "dscBackground" && f.kind == "string")
    {
        return Err("这张卡片不支持独立背景".into());
    }
    Ok(slots(&b.lock()?.file, &s.device.id, card))
}
fn locate(files: &[PathBuf; 2], id: &str) -> Option<(usize, String)> {
    if !valid_digest(id) {
        return None;
    }
    for (slot, path) in files.iter().enumerate() {
        if let Ok(bytes) = store::read_bounded(path, 98304) {
            if format!("{:x}", Sha256::digest(&bytes)) == id {
                let jpeg = STANDARD.encode(bytes);
                if image_digest(&jpeg).as_deref() == Ok(id) {
                    return Some((slot, jpeg));
                }
            }
        }
    }
    None
}
fn stage(files: &[PathBuf; 2], active: &str, jpeg: &str) -> Result<String> {
    let id = image_digest(jpeg)?;
    if locate(files, &id).is_none() {
        let next = if matches!(locate(files, active), Some((0, _))) {
            1
        } else {
            0
        };
        store::atomic_bytes(
            &files[next],
            &STANDARD.decode(jpeg).map_err(|_| "卡片背景图片编码无效")?,
        )?;
    }
    Ok(id)
}
pub(super) fn verify_edit(
    file: &Path,
    device: &str,
    card: &str,
    old: &Value,
    new: &Value,
) -> Result<()> {
    let id = new.as_str().unwrap_or("");
    if !id.is_empty() && new != old && locate(&slots(file, device, card), id).is_none() {
        return Err("本机缺少卡片图片，请重新选择后再保存".into());
    }
    Ok(())
}
fn current<'a>(s: &'a AppState, card: &str) -> Result<&'a str> {
    Ok(crate::find_card(s, card)?
        .settings
        .get("dscBackground")
        .and_then(Value::as_str)
        .unwrap_or(""))
}
fn endpoint(card: &str) -> Result<String> {
    if !store::valid_id(card) {
        return Err("卡片标识无效".into());
    }
    Ok(format!("/v1/appearance/card/{card}"))
}
pub(super) fn cache(b: &Backend, s: &AppState, card: &str, jpeg: &str) -> Result<String> {
    stage(&local(b, s, card)?, current(s, card)?, jpeg)
}
pub(super) async fn read(b: &Backend, s: &AppState, card: &str, id: &str) -> Result<String> {
    if !valid_digest(id) {
        return Err("卡片图片标识无效".into());
    }
    let files = local(b, s, card)?;
    if let Some((_, data)) = locate(&files, id) {
        return Ok(data);
    }
    if s.demo_mode || !s.device.connected || current(s, card)? != id {
        return Err("请连接原来的屏幕以载入背景".into());
    }
    let response = device_sync::call(s, Method::GET, &endpoint(card)?, None).await?;
    let data = response["jpeg"]
        .as_str()
        .ok_or("屏幕没有保存这张卡片的图片")?;
    if response["id"] != id || image_digest(data)? != id {
        return Err("卡片图片已更改，请刷新后重试".into());
    }
    // A read may finish after a new draft has already been staged. If the
    // committed digest did not exist locally, stage() reserved slot 0 for
    // that draft. Download the active picture to the other slot only.
    if current(&b.snapshot()?, card)? == id && locate(&files, id).is_none() {
        store::atomic_bytes(
            &files[1],
            &STANDARD.decode(data).map_err(|_| "图片编码有误")?,
        )?;
    }
    Ok(data.to_owned())
}
pub(super) async fn command(
    b: &Backend,
    card: &str,
    jpeg: Option<&str>,
    digest: Option<&str>,
) -> Result<Value> {
    let _gate = b.device_gate.lock().await;
    let state = b.snapshot()?;
    match (jpeg, digest) {
        (Some(data), None) => Ok(json!({"id":cache(b,&state,card,data)?})),
        (None, Some(id)) => Ok(json!({"id":id,"jpeg":read(b,&state,card,id).await?})),
        _ => Err("请选择一张图片或指定已保存的图片".into()),
    }
}
/// Upload only when a new photo is about to become the committed preference.
/// A compare-and-set conflict leaves the original photo and card intact.
pub(super) async fn prepare(
    b: &Backend,
    s: &AppState,
    card: &str,
    want: &Value,
    other: &Value,
) -> Result<()> {
    let id = want["settings"]["dscBackground"].as_str().unwrap_or("");
    if id.is_empty() || other["settings"]["dscBackground"] == id {
        return Ok(());
    }
    if !valid_digest(id) {
        return Err("卡片图片标识无效".into());
    }
    let (_, jpeg) = locate(&local(b, s, card)?, id).ok_or("本机缺少卡片图片，请重新选择")?;
    let body = json!({"sha256":id,"jpeg":jpeg});
    let result = device_sync::call(s, Method::PUT, &endpoint(card)?, Some(body)).await?;
    if result["id"] != id {
        return Err("屏幕返回的卡片背景校验值不一致".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drafts_preserve_active_photo_and_reject_corruption() {
        let temp = tempfile::tempdir().unwrap();
        let store = temp.path().join("state.json");
        let files = slots(&store, "board", "system");
        let a = STANDARD.encode(include_bytes!("../tests/fixtures/wall-1.jpg"));
        let b = STANDARD.encode(include_bytes!("../tests/fixtures/wall-2.jpg"));
        let id = stage(&files, "", &a).unwrap();
        let second = stage(&files, &id, &b).unwrap();
        assert_eq!(locate(&files, &id).unwrap().1, a);
        verify_edit(&store, "board", "system", &json!(id), &json!(second)).unwrap();
        assert!(verify_edit(&store, "other", "system", &Value::Null, &json!(second)).is_err());
        assert!(verify_edit(&store, "board", "clock", &Value::Null, &json!(second)).is_err());
        assert!(stage(&files, &id, "X").is_err());
        std::fs::write(&files[1], b"damaged").unwrap();
        assert!(verify_edit(&store, "board", "system", &json!(id), &json!(second)).is_err());
        assert_eq!(stage(&files, &id, &b).unwrap(), second);
        assert_eq!(locate(&files, &id).unwrap().1, a);
    }
}
