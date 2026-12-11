// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! herdr 集成的配置与状态。
//!
//! 配置放 `~/.config/gpterm/integrations.json`（gpterm 自有文件），**不**写原版
//! `config.conf`，避免破坏 deepin-terminal 的双向兼容。

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// 集成在标签元数据里的归属 id（与 herdr 插件的 crate 概念对应）。
pub const HERDR_PLUGIN_ID: &str = "herdr-integration";

/// 集成配置；默认全部关闭（首次运行不改变基线行为）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegrationSettings {
    pub enabled: bool,
    pub restart_on_exit: bool,
    pub show_agent_status: bool,
}

impl Default for IntegrationSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            restart_on_exit: true,
            show_agent_status: true,
        }
    }
}

/// 设置页展示的运行状态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IntegrationStatus {
    /// 未启用（或用户刚关闭）。
    #[default]
    Disabled,
    /// herdr 标签在运行。
    Running,
    /// 正在下载 herdr。
    Downloading,
    /// 系统里找不到 herdr。
    Missing,
    /// TUI 反复退出，已停止自动重启。
    Stopped,
}

impl IntegrationStatus {
    /// 设置页状态文案（i18n 键由调用方翻译）。
    pub fn label(self) -> &'static str {
        match self {
            IntegrationStatus::Disabled => "未启用",
            IntegrationStatus::Running => "运行中",
            IntegrationStatus::Downloading => "下载中…",
            IntegrationStatus::Missing => "未找到 herdr",
            IntegrationStatus::Stopped => "已停止",
        }
    }
}

impl IntegrationSettings {
    /// `~/.config/gpterm/integrations.json`。
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("gpterm/integrations.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .map(|path| Self::load_from(&path))
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::path() else {
            return Err(std::io::Error::other("no config directory"));
        };
        self.save_to(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// 原子写：临时文件 → fsync → rename。
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        std::fs::write(&tmp, self.to_json())?;
        std::fs::File::open(&tmp)?.sync_all()?;
        std::fs::rename(&tmp, path)
    }

    /// 容错解析：坏文件/缺字段回落到默认值（不覆盖用户文件）。
    pub fn parse(text: &str) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let herdr = &value["herdr"];
        let default = Self::default();
        Self {
            enabled: herdr["enabled"].as_bool().unwrap_or(default.enabled),
            restart_on_exit: herdr["restart_on_exit"]
                .as_bool()
                .unwrap_or(default.restart_on_exit),
            show_agent_status: herdr["show_agent_status"]
                .as_bool()
                .unwrap_or(default.show_agent_status),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&json!({
            "schema": 1,
            "herdr": {
                "enabled": self.enabled,
                "restart_on_exit": self.restart_on_exit,
                "show_agent_status": self.show_agent_status,
            }
        }))
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gpterm-integration-{tag}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("integrations.json")
    }

    #[test]
    fn defaults_are_disabled() {
        let defaults = IntegrationSettings::default();
        assert!(!defaults.enabled);
        assert!(defaults.restart_on_exit);
        assert!(defaults.show_agent_status);
        // 缺文件与坏内容都回落到默认。
        assert_eq!(
            IntegrationSettings::load_from(Path::new("/nonexistent/x.json")),
            defaults
        );
        assert_eq!(IntegrationSettings::parse("not json"), defaults);
        assert_eq!(IntegrationSettings::parse("{}"), defaults);
    }

    #[test]
    fn parse_reads_known_fields_and_fills_defaults() {
        let parsed = IntegrationSettings::parse(r#"{"herdr":{"enabled":true}}"#);
        assert!(parsed.enabled);
        assert!(parsed.restart_on_exit);
        assert!(parsed.show_agent_status);

        let parsed = IntegrationSettings::parse(
            r#"{"herdr":{"enabled":true,"restart_on_exit":false,"show_agent_status":false}}"#,
        );
        assert_eq!(
            parsed,
            IntegrationSettings {
                enabled: true,
                restart_on_exit: false,
                show_agent_status: false,
            }
        );
    }

    #[test]
    fn roundtrip_through_file() {
        let path = temp_path("roundtrip");
        let settings = IntegrationSettings {
            enabled: true,
            restart_on_exit: false,
            show_agent_status: true,
        };
        settings.save_to(&path).unwrap();
        assert_eq!(IntegrationSettings::load_from(&path), settings);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn status_labels_are_stable() {
        assert_eq!(IntegrationStatus::default(), IntegrationStatus::Disabled);
        assert_eq!(IntegrationStatus::Running.label(), "运行中");
        assert_eq!(IntegrationStatus::Missing.label(), "未找到 herdr");
    }
}
