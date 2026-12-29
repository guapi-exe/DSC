//! Only public DSC URLs are constructed here. Mirrors never supply installation trust.
use super::{Preferences, Route};
use crate::model::Result;
use reqwest::{redirect::Policy, Client, Url};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tauri::utils::config::BundleType;

const API: &str = "https://api.github.com/repos/guapi-exe/DSC/releases";
pub(super) const RELEASES: &str = "https://github.com/guapi-exe/DSC/releases";
const PROXY: &str = "https://gh-proxy.com/";
const FAST: &str = "https://ghfast.top/";
const DIRECT: &str = "";
const MAX_PACKAGE: usize = 256 * 1024 * 1024;
fn routes(mode: Route, list: bool) -> &'static [&'static str] {
    match (mode, list) {
        (Route::Direct, _) => &[DIRECT],
        (Route::Accelerated, true) => &[PROXY, DIRECT],
        (Route::Accelerated, false) => &[PROXY, FAST, DIRECT],
        (Route::Auto, true) => &[DIRECT, PROXY],
        (Route::Auto, false) => &[FAST, PROXY, DIRECT],
    }
}
fn allowed(url: &Url, mirror: bool) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && match url.host_str().unwrap_or("") {
            "github.com"
            | "api.github.com"
            | "release-assets.githubusercontent.com"
            | "objects.githubusercontent.com" => true,
            "gh-proxy.com" | "ghfast.top" => mirror,
            _ => false,
        }
}
fn client(mirror: bool) -> Result<Client> {
    Client::builder()
        .user_agent(concat!("DSC-Updater/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(18))
        .redirect(Policy::custom(move |a| {
            if a.previous().len() >= 5 || !allowed(a.url(), mirror) {
                a.stop()
            } else {
                a.follow()
            }
        }))
        .build()
        .map_err(|_| "无法初始化更新连接".to_string())
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Package {
    pub version: String,
    pub file: String,
    pub size: u64,
    pub signed: bool,
    digest: Option<String>,
    trusted: bool,
}
#[derive(Clone, Copy)]
pub(super) struct Platform {
    pub id: &'static str,
    pub ext: &'static str,
    pub can_sign: bool,
}
impl Platform {
    pub fn current(full: bool, signed: bool) -> Self {
        let (id, ext, can_sign) = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("windows", "x86_64") if full => ("windows-x86_64-full", ".exe", signed),
            ("windows", "x86_64") => ("windows-x86_64", ".exe", signed),
            ("macos", "aarch64") => ("darwin-aarch64", ".dmg", signed),
            ("macos", "x86_64") => ("darwin-x86_64", ".dmg", signed),
            ("linux", "x86_64") => {
                return Self::linux_x64(
                    tauri::utils::platform::bundle_type(),
                    std::env::var_os("APPIMAGE")
                        .is_some_and(|p| std::path::Path::new(&p).is_absolute()),
                    signed,
                )
            }
            _ => ("unsupported", "", false),
        };
        Self { id, ext, can_sign }
    }
    fn linux_x64(bundle: Option<BundleType>, image_path: bool, signed: bool) -> Self {
        // Match Tauri's installer selection. A .deb launched by another
        // AppImage may inherit APPIMAGE; it must never update that image.
        let image = matches!(bundle, Some(BundleType::AppImage));
        Self {
            id: "linux-x86_64",
            ext: if image || (bundle.is_none() && image_path) {
                ".AppImage"
            } else {
                ".deb"
            },
            can_sign: image && image_path && signed,
        }
    }
}
fn valid_sha(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn select(
    releases: Vec<Release>,
    current: &Version,
    preview: bool,
    platform: Platform,
    trusted: bool,
) -> Option<Package> {
    releases
        .into_iter()
        .filter_map(|r| {
            let raw = r.tag_name.strip_prefix('v')?;
            if raw.len() > 63 || r.draft {
                return None;
            }
            let v = Version::parse(raw).ok()?;
            if !v.build.is_empty()
                || (!preview && (r.prerelease || !v.pre.is_empty()))
                || !v.cmp_precedence(current).is_gt()
            {
                return None;
            }
            let base = format!("DSC-{v}-{}", platform.id);
            let signed_file = format!(
                "{base}{}",
                if platform.ext == ".dmg" {
                    ".app.tar.gz"
                } else {
                    platform.ext
                }
            );
            let find = |name: &str| {
                r.assets.iter().find(|a| {
                    a.name == name
                        && a.state == "uploaded"
                        && a.size > 0
                        && a.size <= MAX_PACKAGE as u64
                })
            };
            let signed = platform.can_sign
                && find(&signed_file).is_some()
                && find(&format!("{signed_file}.sig")).is_some_and(|s| s.size <= 16384);
            let file = if signed {
                signed_file
            } else {
                format!("{base}{}", platform.ext)
            };
            let a = find(&file)?;
            let digest = a
                .digest
                .as_ref()
                .and_then(|s| s.strip_prefix("sha256:"))
                .filter(|s| valid_sha(s))
                .map(str::to_ascii_lowercase);
            Some((
                v,
                Package {
                    version: raw.into(),
                    file,
                    size: a.size,
                    signed,
                    digest,
                    trusted,
                },
            ))
        })
        .max_by(|a, b| a.0.cmp_precedence(&b.0))
        .map(|(_, p)| p)
}
async fn get(
    url: &str,
    mirror: bool,
    limit: usize,
    seconds: u64,
    mut progress: impl FnMut(u64) -> bool,
) -> Result<Vec<u8>> {
    let mut reply = client(mirror)?
        .get(url)
        .timeout(Duration::from_secs(seconds))
        .send()
        .await
        .map_err(|_| "更新服务连接超时或不可用")?;
    if reply.status() != 200 || reply.content_length().is_some_and(|n| n > limit as u64) {
        return Err("更新文件不可用或超出大小限制".into());
    }
    let mut data = Vec::new();
    while let Some(c) = reply.chunk().await.map_err(|_| "更新下载中断")? {
        if data.len() + c.len() > limit {
            return Err("更新文件超出大小限制".into());
        }
        data.extend_from_slice(&c);
        if !progress(data.len() as u64) {
            return Err("已停止下载".into());
        }
    }
    Ok(data)
}
pub(super) async fn latest(
    current: &Version,
    preferences: Preferences,
    platform: Platform,
) -> Result<Option<Package>> {
    if platform.ext.is_empty() {
        return Err("当前系统请通过发布页更新".into());
    }
    for &line in routes(preferences.route, true) {
        let url = format!("{line}{API}?per_page=20");
        let Ok(body) = get(&url, !line.is_empty(), 3 * 1024 * 1024, 8, |_| true).await else {
            continue;
        };
        if let Ok(releases) = serde_json::from_slice::<Vec<Release>>(&body) {
            return Ok(select(
                releases,
                current,
                preferences.preview,
                platform,
                line.is_empty(),
            ));
        }
    }
    Err("无法读取 GitHub 版本列表，请切换线路或稍后重试".into())
}
fn checksum(body: &[u8], file: &str) -> Option<String> {
    std::str::from_utf8(body).ok()?.lines().find_map(|s| {
        let (h, f) = s.split_once("  ")?;
        (file == f && valid_sha(h)).then(|| h.to_ascii_lowercase())
    })
}

impl Package {
    pub fn url(&self) -> String {
        format!("{RELEASES}/download/v{}/{}", self.version, self.file)
    }
    // When the list came from a mirror, use a second, origin-only channel for integrity.
    pub async fn official_hash(&self) -> Result<String> {
        // A signed package must additionally pass the version-bound local Tauri check.
        if self.trusted || self.signed {
            if let Some(h) = &self.digest {
                return Ok(h.clone());
            }
        }
        let manifest = if self.file.ends_with("-full.exe") {
            format!("{}.sha256", self.file)
        } else {
            "SHA256SUMS".into()
        };
        let url = format!("{RELEASES}/download/v{}/{manifest}", self.version);
        let body = get(&url, false, 64 * 1024, 16, |_| true)
            .await
            .map_err(|_| "无法从 GitHub 核对文件摘要，请稍后重试")?;
        checksum(&body, &self.file).ok_or_else(|| "GitHub 校验清单中没有对应的安装包".into())
    }
    pub async fn signature(&self, mode: Route) -> Result<String> {
        for &line in routes(mode, false) {
            if let Ok(raw) = get(
                &format!("{line}{}.sig", self.url()),
                !line.is_empty(),
                16384,
                12,
                |_| true,
            )
            .await
            {
                if let Ok(s) = std::str::from_utf8(&raw) {
                    let sig = s.trim();
                    if sig.len() > 80
                        && sig
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
                    {
                        return Ok(sig.into());
                    }
                }
            }
        }
        Err("无法获取有效的更新签名".into())
    }
    pub async fn download(
        &self,
        mode: Route,
        expected: &str,
        mut progress: impl FnMut(u64, &str) -> bool,
    ) -> Result<Vec<u8>> {
        let mut invalid = false;
        for &line in routes(mode, false) {
            let via = match line {
                FAST => "GHFast",
                PROXY => "GHProxy",
                _ => "GitHub",
            };
            if !progress(0, via) {
                return Err("已停止下载".into());
            }
            let url = format!("{line}{}", self.url());
            let mut checkpoint = 0;
            let Ok(bytes) = get(&url, !line.is_empty(), self.size as usize, 300, |n| {
                if n == self.size || n - checkpoint >= 256 * 1024 {
                    checkpoint = n;
                    return progress(n, via);
                }
                true
            })
            .await
            else {
                continue;
            };
            if self.valid(&bytes, expected) {
                return Ok(bytes);
            }
            invalid = true;
        }
        Err(if invalid {
            "安装包 SHA-256 或大小不符，已拦截"
        } else {
            "下载中断，请切换线路重试"
        }
        .into())
    }
    pub fn valid(&self, bytes: &[u8], expected: &str) -> bool {
        bytes.len() == self.size as usize && format!("{:x}", Sha256::digest(bytes)) == expected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const WIN: Platform = Platform {
        id: "windows-x86_64",
        ext: ".exe",
        can_sign: true,
    };
    const FULL: Platform = Platform {
        id: "windows-x86_64-full",
        ..WIN
    };
    fn release(v: &str, p: Platform) -> Release {
        serde_json::from_value(json!({"tag_name":format!("v{v}"),"prerelease":v.contains('-'),"draft":false,"assets":[{"name":format!("DSC-{v}-{}{}",p.id,p.ext),"size":3,"state":"uploaded"}]})).unwrap()
    }
    #[test]
    fn linux_updates_match_the_installed_bundle_even_with_inherited_environment() {
        for (bundle, has_path, signed, expected_ext, auto) in [
            (Some(BundleType::Deb), true, true, ".deb", false),
            (Some(BundleType::Deb), false, true, ".deb", false),
            (Some(BundleType::AppImage), true, true, ".AppImage", true),
            (Some(BundleType::AppImage), true, false, ".AppImage", false),
            (Some(BundleType::AppImage), false, true, ".AppImage", false),
            (None, true, true, ".AppImage", false),
        ] {
            let platform = Platform::linux_x64(bundle, has_path, signed);
            let mut candidate = release("2.0.0", platform);
            candidate.assets.push(Asset {
                name: format!("{}.sig", candidate.assets[0].name),
                size: 100,
                state: "uploaded".into(),
                digest: None,
            });
            let pkg = select(
                vec![candidate],
                &Version::new(1, 0, 0),
                false,
                platform,
                true,
            )
            .unwrap();
            assert_eq!(pkg.file, format!("DSC-2.0.0-linux-x86_64{expected_ext}"));
            assert_eq!(pkg.signed, auto);
        }
    }
    #[test]
    fn macos_uses_only_signed_archives_and_falls_back_to_the_matching_dmg() {
        for id in ["darwin-x86_64", "darwin-aarch64"] {
            let p = Platform {
                id,
                ext: ".dmg",
                can_sign: true,
            };
            let archive = format!("DSC-2.0.0-{id}.app.tar.gz");
            for signed in [true, false] {
                let mut candidate = release("2.0.0", p);
                for name in [archive.clone(), format!("{archive}.sig")] {
                    if !signed && name.ends_with(".sig") {
                        continue;
                    }
                    candidate.assets.push(Asset {
                        name,
                        size: 100,
                        state: "uploaded".into(),
                        digest: None,
                    });
                }
                let pkg = select(vec![candidate], &Version::new(1, 0, 0), false, p, true).unwrap();
                assert_eq!(pkg.signed, signed);
                assert_eq!(
                    pkg.file,
                    if signed {
                        archive.clone()
                    } else {
                        format!("DSC-2.0.0-{id}.dmg")
                    }
                );
            }
        }
    }
    #[test]
    fn channels_and_order() {
        let old = Version::new(1, 0, 0);
        let candidates = || {
            let mut draft = release("3.0.0", WIN);
            draft.draft = true;
            vec![
                draft,
                release("1.10.0", WIN),
                release("1.9.0", WIN),
                release("2.0.0-rc.1", WIN),
            ]
        };
        assert_eq!(
            select(candidates(), &old, false, WIN, true)
                .unwrap()
                .version,
            "1.10.0"
        );
        assert_eq!(
            select(candidates(), &old, true, WIN, true).unwrap().version,
            "2.0.0-rc.1"
        );
        assert!(select(candidates(), &Version::new(2, 0, 0), true, WIN, true).is_none());
    }
    #[test]
    fn full_build_never_switches_to_standard() {
        let old = Version::new(1, 0, 0);
        assert!(select(vec![release("2.0.0", WIN)], &old, true, FULL, true).is_none());
        let mut r = release("1.1.0", FULL);
        r.assets.push(Asset {
            name: format!("{}.sig", r.assets[0].name),
            size: 100,
            state: "uploaded".into(),
            digest: None,
        });
        let pkg = select(vec![release("2.0.0", WIN), r], &old, true, FULL, true).unwrap();
        assert!(pkg.signed);
        assert!(pkg.file.ends_with("-full.exe"));
    }
    #[test]
    fn direct_and_redirect_restrictions() {
        for list in [true, false] {
            assert_eq!(routes(Route::Direct, list), &[DIRECT]);
        }
        assert!(!allowed(
            &Url::parse("https://ghfast.top/a").unwrap(),
            false
        ));
        for u in [
            "https://github.com.evil.invalid/x",
            "http://github.com/x",
            "https://user@github.com/",
            "https://github.com:8000/",
        ] {
            assert!(!allowed(&Url::parse(u).unwrap(), true));
        }
        assert!(select(
            vec![release("9.0.0/../../file", WIN)],
            &Version::new(1, 0, 0),
            true,
            WIN,
            false
        )
        .is_none());
    }
    #[test]
    fn only_accept_exact_checksum_and_length() {
        let pkg = select(
            vec![release("2.0.0", WIN)],
            &Version::new(1, 0, 0),
            false,
            WIN,
            true,
        )
        .unwrap();
        let hash = format!("{:x}", Sha256::digest(b"abc"));
        let manifest = format!("{hash}  {}.bak\n{hash}  {}\r\n", pkg.file, pkg.file);
        assert_eq!(checksum(manifest.as_bytes(), &pkg.file), Some(hash.clone()));
        assert_eq!(checksum(manifest.as_bytes(), "unrelated"), None);
        assert!(pkg.valid(b"abc", &hash));
        assert!(!pkg.valid(b"abd", &hash));
        assert!(!pkg.valid(b"ab", &hash));
    }
    #[test]
    fn legacy_settings_derive_channel_and_keep_existing_options() {
        let app: crate::app_settings::ApplicationPreferences =
            serde_json::from_value(json!({"closeToTray":false})).unwrap();
        assert!(!app.close_to_tray);
        assert_eq!(app.updates, Preferences::default());
        let custom = Preferences {
            route: Route::Accelerated,
            enabled: false,
            ..Default::default()
        };
        assert_eq!(
            serde_json::from_value::<Preferences>(serde_json::to_value(custom).unwrap()).unwrap(),
            custom
        );
    }
    #[test]
    #[ignore = "Fetches the actual public Windows package without installing it"]
    fn live_download() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let p = Preferences {
                    preview: true,
                    route: Route::Accelerated,
                    ..Default::default()
                };
                let current = Version::new(0, 8, 0);
                for platform in [WIN, FULL] {
                    let pkg = latest(&current, p, platform).await.unwrap().unwrap();
                    let hash = pkg.official_hash().await.unwrap();
                    println!(
                        "{} ({} bytes) hash={hash} direct_list={}",
                        pkg.file, pkg.size, pkg.trusted
                    );
                    let bytes = pkg
                        .download(p.route, &hash, |n, line| {
                            if n == 0 {
                                println!("route {line}");
                            }
                            true
                        })
                        .await
                        .unwrap();
                    assert!(pkg.valid(&bytes, &hash));
                    assert!(bytes.starts_with(b"MZ"));
                }
            });
    }
}
