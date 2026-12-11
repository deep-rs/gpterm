// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! herdr 上游 Release 资产选择、镜像回退下载、SHA-256 校验与原子安装。
//!
//! 网络与文件 I/O 都藏在 [`Fetcher`] 后面，单测用 mock 覆盖下载/回退/校验/安装，
//! 不依赖外网。
//!
//! 镜像策略说明：v1 顺序回退（第一个成功的 URL 胜出），真正的并发竞速需要
//! 能取消子进程下载，留到加固阶段（见 design.md）。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

/// ghproxy 风格镜像前缀（与 mudi 的实测列表一致，加固阶段复核）。
pub const MIRRORS: &[&str] = &["https://ghfast.top/", "https://gh-proxy.com/"];

/// 允许的下载主机：GitHub 及其资产/接口域。
pub const GITHUB_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "api.github.com",
    "raw.githubusercontent.com",
];

/// herdr 上游最新 Release 的 API 地址。
pub const HERDR_RELEASE_API: &str =
    "https://api.github.com/repos/herdrdev/herdr/releases/latest";

/// GitHub Release 里的一个资产（`name`/`browser_download_url`/`digest`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    /// GitHub API 的 `digest` 字段，形如 `sha256:<hex>`；旧接口可能为空。
    pub digest: Option<String>,
}

/// 按平台名挑资产（`herdr-linux-<arch>`）。
pub fn select_asset<'a>(assets: &'a [ReleaseAsset], arch: &str) -> Option<&'a ReleaseAsset> {
    let want = format!("herdr-linux-{arch}");
    assets.iter().find(|asset| asset.name == want)
}

/// 解析 GitHub Releases API 的 JSON（`assets[]`：name / browser_download_url / digest）。
pub fn parse_release_assets(json: &str) -> Option<Vec<ReleaseAsset>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let assets = value.get("assets")?.as_array()?;
    Some(
        assets
            .iter()
            .filter_map(|asset| {
                Some(ReleaseAsset {
                    name: asset.get("name")?.as_str()?.to_string(),
                    url: asset.get("browser_download_url")?.as_str()?.to_string(),
                    digest: asset
                        .get("digest")
                        .and_then(|digest| digest.as_str())
                        .map(str::to_string),
                })
            })
            .collect(),
    )
}

/// 只允许 HTTPS 且主机在白名单内。
pub fn url_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', ':']).next().unwrap_or("");
    GITHUB_HOSTS.contains(&host)
}

/// 候选顺序：直连在前，镜像依次追加。
pub fn mirror_candidates(direct: &str, mirrors: &[&str]) -> Vec<String> {
    let mut out = vec![direct.to_string()];
    out.extend(mirrors.iter().map(|mirror| format!("{mirror}{direct}")));
    out
}

/// 规整 GitHub 的 `digest`：去掉 `sha256:` 前缀并校验 64 位十六进制。
pub fn normalize_digest(digest: &str) -> Option<&str> {
    let digest = digest.strip_prefix("sha256:").unwrap_or(digest);
    (digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit())).then_some(digest)
}

/// 计算文件 SHA-256（小写十六进制）。
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(format!("{:x}", hasher.finalize()))
}

/// 校验文件哈希（大小写不敏感）。
pub fn verify_sha256(path: &Path, expected: &str) -> io::Result<bool> {
    Ok(sha256_file(path)?.eq_ignore_ascii_case(expected.trim()))
}

/// 下载能力抽象：测试注入 mock，生产用 [`CommandFetcher`]。
pub trait Fetcher {
    fn fetch(&self, url: &str, dest: &Path) -> Result<(), String>;
}

/// 依次尝试候选 URL；全部失败时返回每个 URL 的错误。
pub fn fetch_first(
    fetcher: &dyn Fetcher,
    urls: &[String],
    dest: &Path,
) -> Result<String, Vec<String>> {
    let mut errors = Vec::new();
    for url in urls {
        match fetcher.fetch(url, dest) {
            Ok(()) => return Ok(url.clone()),
            Err(error) => errors.push(format!("{url}: {error}")),
        }
    }
    Err(errors)
}

/// 用系统 `curl`（优先）或 `wget` 下载。
pub struct CommandFetcher {
    pub curl: Option<PathBuf>,
    pub wget: Option<PathBuf>,
}

impl CommandFetcher {
    pub fn detect() -> Self {
        let which = |name: &str| {
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .map(|dir| dir.join(name))
                .find(|path| path.is_file())
        };
        Self {
            curl: which("curl"),
            wget: which("wget"),
        }
    }
}

impl Fetcher for CommandFetcher {
    fn fetch(&self, url: &str, dest: &Path) -> Result<(), String> {
        if let Some(curl) = &self.curl {
            let output = Command::new(curl)
                .args([
                    "--fail",
                    "--location",
                    "--proto",
                    "=https",
                    "--tlsv1.2",
                    "--retry",
                    "2",
                    "--connect-timeout",
                    "10",
                    "--speed-limit",
                    "1024",
                    "--speed-time",
                    "30",
                    "-o",
                ])
                .arg(dest)
                .arg(url)
                .output()
                .map_err(|error| error.to_string())?;
            if output.status.success() {
                return Ok(());
            }
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        if let Some(wget) = &self.wget {
            let output = Command::new(wget)
                .args(["--https-only", "--timeout=15", "--tries=2", "-q", "-O"])
                .arg(dest)
                .arg(url)
                .output()
                .map_err(|error| error.to_string())?;
            if output.status.success() {
                return Ok(());
            }
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Err("系统缺少 curl/wget".to_string())
    }
}

/// 安装目标：`~/.local/bin/herdr`。
pub fn install_target(home: &Path) -> PathBuf {
    home.join(".local/bin/herdr")
}

/// 原子安装：复制到目标同目录的临时文件 → 设 0755 → fsync → rename。
pub fn install_atomic(src: &Path, dest: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = dest
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "目标没有父目录"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".herdr.tmp-{}", std::process::id()));
    fs::copy(src, &tmp)?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
    fs::File::open(&tmp)?.sync_all()?;
    fs::rename(&tmp, dest)?;
    if let Ok(dir_handle) = fs::File::open(dir) {
        let _ = dir_handle.sync_all();
    }
    Ok(())
}

/// 端到端：选资产 → URL 白名单 → 镜像回退下载 → 哈希校验 → 原子安装。
pub fn install_release(
    fetcher: &dyn Fetcher,
    assets: &[ReleaseAsset],
    arch: &str,
    home: &Path,
) -> Result<PathBuf, String> {
    let asset = select_asset(assets, arch).ok_or_else(|| format!("上游没有 herdr-linux-{arch} 资产"))?;
    if !url_allowed(&asset.url) {
        return Err(format!("拒绝非白名单下载地址：{}", asset.url));
    }
    let workdir = home.join(".local/share/gpterm/downloads");
    fs::create_dir_all(&workdir).map_err(|error| error.to_string())?;
    let part = workdir.join(format!(".herdr.part-{}", std::process::id()));
    let urls = mirror_candidates(&asset.url, MIRRORS);
    fetch_first(fetcher, &urls, &part).map_err(|errors| errors.join("；"))?;
    if let Some(expected) = asset.digest.as_deref().and_then(normalize_digest) {
        let ok = verify_sha256(&part, expected).map_err(|error| error.to_string())?;
        if !ok {
            let _ = fs::remove_file(&part);
            return Err("sha256 校验失败".to_string());
        }
    }
    let target = install_target(home);
    install_atomic(&part, &target).map_err(|error| error.to_string())?;
    let _ = fs::remove_file(&part);
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gpterm-herdr-dl-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn asset(name: &str, url: &str, digest: Option<&str>) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_string(),
            url: url.to_string(),
            digest: digest.map(str::to_string),
        }
    }

    #[test]
    fn parses_release_api_json() {
        let json = r#"{"tag_name":"v0.9.5","assets":[
            {"name":"herdr-linux-x86_64",
             "browser_download_url":"https://github.com/herdrdev/herdr/releases/download/v0.9.5/herdr-linux-x86_64",
             "digest":"sha256:abc"},
            {"name":"herdr-note.txt",
             "browser_download_url":"https://github.com/herdrdev/herdr/releases/download/v0.9.5/herdr-note.txt",
             "digest":null}
        ]}"#;
        let assets = parse_release_assets(json).unwrap();
        assert_eq!(assets.len(), 2);
        assert_eq!(assets[0].name, "herdr-linux-x86_64");
        assert_eq!(assets[0].digest.as_deref(), Some("sha256:abc"));
        assert_eq!(assets[1].digest, None);
        assert_eq!(parse_release_assets("not json"), None);
        assert_eq!(parse_release_assets("{}"), None);
    }

    #[test]
    fn selects_matching_platform_asset() {
        let assets = [
            asset("herdr-darwin-aarch64", "https://github.com/x", None),
            asset("herdr-linux-x86_64", "https://github.com/y", None),
        ];
        assert_eq!(select_asset(&assets, "x86_64").unwrap().name, "herdr-linux-x86_64");
        assert_eq!(select_asset(&assets, "aarch64"), None);
    }

    #[test]
    fn url_allowlist_rejects_non_https_and_foreign_hosts() {
        assert!(url_allowed("https://github.com/herdrdev/herdr/releases/download/v1/herdr-linux-x86_64"));
        assert!(url_allowed("https://objects.githubusercontent.com/blob"));
        assert!(!url_allowed("http://github.com/x"));
        assert!(!url_allowed("https://evil.example.com/x"));
        assert!(!url_allowed("https://github.com.evil.example/x"));
    }

    #[test]
    fn mirrors_prepend_direct_url() {
        assert_eq!(
            mirror_candidates("https://github.com/a", &["https://m1/", "https://m2/"]),
            [
                "https://github.com/a",
                "https://m1/https://github.com/a",
                "https://m2/https://github.com/a",
            ]
        );
    }

    #[test]
    fn digest_normalization() {
        let hex = "a".repeat(64);
        assert_eq!(normalize_digest(&format!("sha256:{hex}")), Some(hex.as_str()));
        assert_eq!(normalize_digest(&hex), Some(hex.as_str()));
        assert_eq!(normalize_digest("sha256:short"), None);
        assert_eq!(normalize_digest(&"z".repeat(64)), None);
    }

    #[test]
    fn sha256_roundtrip() {
        let dir = temp_dir("hash");
        let file = dir.join("blob");
        fs::write(&file, b"herdr").unwrap();
        let expected = sha256_file(&file).unwrap();
        assert!(verify_sha256(&file, &expected).unwrap());
        assert!(verify_sha256(&file, &expected.to_uppercase()).unwrap());
        assert!(!verify_sha256(&file, &"0".repeat(64)).unwrap());
        fs::remove_dir_all(&dir).unwrap();
    }

    struct MockFetcher {
        fail: bool,
        body: Vec<u8>,
        calls: RefCell<Vec<String>>,
    }

    impl Fetcher for MockFetcher {
        fn fetch(&self, url: &str, dest: &Path) -> Result<(), String> {
            self.calls.borrow_mut().push(url.to_string());
            if self.fail {
                return Err("mock failure".to_string());
            }
            fs::write(dest, &self.body).map_err(|error| error.to_string())
        }
    }

    fn digest_of(bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        format!("sha256:{:x}", hasher.finalize())
    }

    #[test]
    fn fetch_falls_back_to_next_url() {
        let dir = temp_dir("fallback");
        let dest = dir.join("part");
        let mock = MockFetcher {
            fail: true,
            body: Vec::new(),
            calls: RefCell::new(Vec::new()),
        };
        let urls = vec!["https://a/x".to_string(), "https://b/x".to_string()];
        let errors = fetch_first(&mock, &urls, &dest).unwrap_err();
        assert_eq!(errors.len(), 2);
        assert_eq!(*mock.calls.borrow(), urls);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fetch_first_success_stops_trying() {
        let dir = temp_dir("first");
        let dest = dir.join("part");
        let mock = MockFetcher {
            fail: false,
            body: b"ok".to_vec(),
            calls: RefCell::new(Vec::new()),
        };
        let urls = vec!["https://a/x".to_string(), "https://b/x".to_string()];
        assert_eq!(fetch_first(&mock, &urls, &dest), Ok(urls[0].clone()));
        assert_eq!(*mock.calls.borrow(), [urls[0].clone()]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn install_atomic_sets_executable_and_replaces() {
        let dir = temp_dir("install");
        let src = dir.join("src");
        fs::write(&src, b"new").unwrap();
        let dest = dir.join("bin/herdr");
        install_atomic(&src, &dest).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::read(&dest).unwrap(), b"new");
        assert_eq!(fs::metadata(&dest).unwrap().permissions().mode() & 0o777, 0o755);
        // 再次安装覆盖旧文件。
        fs::write(&src, b"newer").unwrap();
        install_atomic(&src, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"newer");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn install_release_end_to_end_with_mock() {
        let home = temp_dir("e2e");
        let body = b"herdr-binary";
        let assets = [asset(
            "herdr-linux-x86_64",
            "https://github.com/herdrdev/herdr/releases/download/v1/herdr-linux-x86_64",
            Some(&digest_of(body)),
        )];
        let mock = MockFetcher {
            fail: false,
            body: body.to_vec(),
            calls: RefCell::new(Vec::new()),
        };
        let target = install_release(&mock, &assets, "x86_64", &home).unwrap();
        assert_eq!(target, home.join(".local/bin/herdr"));
        assert_eq!(fs::read(&target).unwrap(), body);
        // 直连成功，不试镜像。
        assert_eq!(mock.calls.borrow().len(), 1);
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn install_release_rejects_bad_hash() {
        let home = temp_dir("badhash");
        let assets = [asset(
            "herdr-linux-x86_64",
            "https://github.com/herdrdev/herdr/releases/download/v1/herdr-linux-x86_64",
            Some(&format!("sha256:{}", "0".repeat(64))),
        )];
        let mock = MockFetcher {
            fail: false,
            body: b"herdr-binary".to_vec(),
            calls: RefCell::new(Vec::new()),
        };
        assert_eq!(
            install_release(&mock, &assets, "x86_64", &home),
            Err("sha256 校验失败".to_string())
        );
        assert!(!home.join(".local/bin/herdr").exists());
        fs::remove_dir_all(&home).unwrap();
    }
}
