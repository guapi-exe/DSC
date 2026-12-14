use crate::model::Result;
// Secrets never enter AppState, card contexts, logs or the sync payload unless explicitly requested.
pub fn get(name: &str) -> Result<Option<String>> {
    {
        match keyring::Entry::new(&service()?, name)
            .map_err(|_| "无法访问系统凭据库".to_string())?
            .get_password()
        {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("无法读取系统凭据".into()),
        }
    }
}
pub fn set(name: &str, value: &str) -> Result<()> {
    if value.len() > 2048 || value.contains(['\r', '\n', '\0']) {
        return Err("凭据长度或格式无效".into());
    }
    {
        let entry = keyring::Entry::new(&service()?, name)
            .map_err(|_| "无法访问系统凭据库".to_string())?;
        if value.is_empty() {
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(_) => Err("无法清除系统凭据".into()),
            }
        } else {
            entry
                .set_password(value)
                .map_err(|_| "无法保存到系统凭据库".into())
        }
    }
}

fn service_for(test_mode: bool, data_dir: Option<&std::path::Path>) -> Result<String> {
    if !test_mode {
        return Ok("io.t113.desk".into());
    }
    let dir = data_dir.ok_or("测试凭据隔离需要 T113_DESK_DATA_DIR")?;
    Ok(format!(
        "io.t113.desk.test.{}",
        crate::app_settings::namespace_hash(dir)
    ))
}
fn service() -> Result<String> {
    let dir = crate::data_root::override_dir();
    service_for(
        std::env::var("T113_DESK_TEST_MODE").as_deref() == Ok("1"),
        dir.as_deref(),
    )
}
#[cfg(test)]
mod isolation_tests {
    use super::*;
    #[test]
    fn test_credentials_never_use_production_namespace() {
        let a = std::path::Path::new("D:/test-a");
        let b = std::path::Path::new("D:/test-b");
        assert_eq!(service_for(false, Some(a)).unwrap(), "io.t113.desk");
        assert!(service_for(true, None).is_err());
        assert!(service_for(true, Some(a))
            .unwrap()
            .starts_with("io.t113.desk.test."));
        assert_ne!(
            service_for(true, Some(a)).unwrap(),
            service_for(true, Some(b)).unwrap()
        );
    }
}
