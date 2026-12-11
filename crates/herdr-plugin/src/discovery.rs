// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! herdr 可执行文件探测与版本解析。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// 探测顺序：`PATH` 各目录 → `~/.local/bin/herdr` → `/usr/bin/herdr`。
pub fn candidate_paths(path_env: Option<&OsStr>, home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(path) = path_env {
        for dir in std::env::split_paths(path) {
            if dir.as_os_str().is_empty() {
                continue;
            }
            out.push(dir.join("herdr"));
        }
    }
    out.push(home.join(".local/bin/herdr"));
    out.push(PathBuf::from("/usr/bin/herdr"));
    out
}

/// 返回第一个可执行的候选。
pub fn find_herdr(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|path| is_executable(path)).cloned()
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// 解析 `herdr --version` 的输出（`herdr 0.9.5`，允许后缀如 `-preview`）。
pub fn parse_version(output: &str) -> Option<(u32, u32, u32)> {
    let rest = output.trim().strip_prefix("herdr ")?;
    let mut parts = rest
        .split(|c: char| c == '.' || c == '-' || c == '+' || c.is_whitespace());
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

/// herdr 上游资产的平台名：`herdr-linux-<arch>`（arch 为 `x86_64`/`aarch64`）。
pub fn asset_name(arch: &str) -> String {
    format!("herdr-linux-{arch}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gpterm-herdr-{tag}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_exec(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        fs::write(path, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn candidate_order_is_path_then_local_then_usr() {
        let home = Path::new("/home/u");
        let candidates = candidate_paths(Some(OsStr::new("/opt/bin:/usr/local/bin")), home);
        assert_eq!(
            candidates,
            [
                PathBuf::from("/opt/bin/herdr"),
                PathBuf::from("/usr/local/bin/herdr"),
                PathBuf::from("/home/u/.local/bin/herdr"),
                PathBuf::from("/usr/bin/herdr"),
            ]
        );
    }

    #[test]
    fn find_skips_missing_and_non_executable() {
        let dir = temp_dir("find");
        let missing = dir.join("herdr");
        let plain = dir.join("plain");
        fs::write(&plain, b"x").unwrap();
        let exec = dir.join("exec");
        make_exec(&exec);
        let found = find_herdr(&[missing, plain, exec.clone()]);
        assert_eq!(found, Some(exec));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parse_version_reads_semver_prefix() {
        assert_eq!(parse_version("herdr 0.9.5\n"), Some((0, 9, 5)));
        assert_eq!(parse_version("herdr 1.12.0-preview.3"), Some((1, 12, 0)));
        assert_eq!(parse_version("mudi 0.9.5"), None);
        assert_eq!(parse_version("herdr"), None);
    }

    #[test]
    fn asset_name_matches_upstream_convention() {
        assert_eq!(asset_name("x86_64"), "herdr-linux-x86_64");
        assert_eq!(asset_name("aarch64"), "herdr-linux-aarch64");
    }
}
