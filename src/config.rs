// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings persistence. The layout follows the original deepin-terminal
//! `~/.config/deepin/deepin-terminal/*.conf` files, so existing user settings are
//! picked up when running this implementation.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("deepin")
        .join("deepin-terminal")
}

/// A QSettings-style `value` map keyed by `section/key`.
#[derive(Clone, Debug, Default)]
pub struct ConfigStore {
    values: BTreeMap<String, String>,
    path: PathBuf,
}

impl ConfigStore {
    pub fn load(path: PathBuf) -> Self {
        let mut values = BTreeMap::new();
        if let Ok(text) = fs::read_to_string(&path) {
            let mut section = String::new();
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                    continue;
                }
                if let Some(rest) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                    section = rest.trim().to_string();
                    continue;
                }
                if let Some((key, value)) = line.split_once('=') {
                    let key = key.trim();
                    let value = value.trim();
                    if value == "@Invalid()" || value.is_empty() {
                        continue;
                    }
                    let full = if section.is_empty() {
                        key.to_string()
                    } else if section.contains('/') && key == "value" {
                        // QSettings sub-key style: [basic.interface/font] value=...
                        section.clone()
                    } else {
                        format!("{section}/{key}")
                    };
                    // DSettings 点号段 [basic.interface.theme] value=… 等价于扁平段
                    // [basic.interface] theme=…；两份都保留，扁平段优先（原版行为）。
                    if !section.is_empty()
                        && section.contains('.')
                        && !section.contains('/')
                        && key == "value"
                    {
                        if let Some((prefix, last)) = section.rsplit_once('.') {
                            values
                                .entry(format!("{prefix}/{last}"))
                                .or_insert_with(|| value.to_string());
                        }
                    }
                    values.insert(full, value.to_string());
                }
            }
        }
        Self { values, path }
    }

    pub fn get(&self, section: &str, key: &str) -> Option<String> {
        self.values.get(&format!("{section}/{key}")).cloned()
    }

    pub fn get_or(&self, section: &str, key: &str, default: &str) -> String {
        self.get(section, key).unwrap_or_else(|| default.to_string())
    }

    pub fn set(&mut self, section: &str, key: &str, value: impl ToString) {
        let value = value.to_string();
        let canonical = format!("{section}/{key}");
        // 原版同时维护点号段（[basic.interface.theme] value=…），写设置时一并同步，
        // 避免扁平段与 DSettings 段不一致；点号段不存在时不新建。
        let dotted = format!("{section}.{key}/value");
        if value.is_empty() {
            self.values.remove(&canonical);
            self.values.remove(&dotted);
        } else {
            self.values.insert(canonical, value.clone());
            if self.values.contains_key(&dotted) {
                self.values.insert(dotted, value);
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut sections: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
        for (full, value) in &self.values {
            let (section, key) = match full.rsplit_once('/') {
                Some((prefix, _)) if prefix.contains('/') => (full.as_str(), "value"),
                Some((section, key)) => (section, key),
                None => ("", full.as_str()),
            };
            sections.entry(section).or_default().push((key, value));
        }
        let mut out = String::new();
        for (section, mut entries) in sections {
            if !section.is_empty() {
                out.push_str(&format!("[{section}]\n"));
            }
            entries.sort_by_key(|e| e.0);
            for (key, value) in entries {
                out.push_str(&format!("{key}={value}\n"));
            }
            out.push('\n');
        }
        fs::write(&self.path, out).with_context(|| format!("writing {:?}", self.path))?;
        Ok(())
    }
}

fn parse_bool(value: &str, default: bool) -> bool {
    match value.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => true,
        "false" | "0" | "no" => false,
        _ => default,
    }
}

fn parse_int(value: &str, default: i32) -> i32 {
    value.trim().parse().unwrap_or(default)
}

/// User-visible application settings.
#[derive(Clone, Debug)]
pub struct Settings {
    pub store: ConfigStore,
    pub opacity: i32,
    pub blurred_background: bool,
    pub font: String,
    pub font_size: i32,
    pub theme: String,
    pub expand_theme: String,
    pub tab_title_format: String,
    pub remote_tab_title_format: String,
    pub cursor_shape: i32,
    pub cursor_blink: bool,
    pub auto_copy_selection: bool,
    pub history_size: usize,
    pub scroll_on_key: bool,
    pub scroll_on_output: bool,
    pub ctrl_scroll_zoom: bool,
    pub shell: String,
    pub shortcuts: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self::load()
    }
}

impl Settings {
    pub fn load() -> Self {
        let store = ConfigStore::load(config_dir().join("config.conf"));
        let int = |section: &str, key: &str, default: i32| {
            parse_int(&store.get_or(section, key, &default.to_string()), default)
        };
        let boolean = |section: &str, key: &str, default: bool| {
            parse_bool(&store.get_or(section, key, &default.to_string()), default)
        };
        let shortcuts_keys = {
            let mut m = BTreeMap::new();
            let defaults = [
                ("terminal/copy", "Ctrl+Shift+C"),
                ("terminal/paste", "Ctrl+Shift+V"),
                ("terminal/find", "Ctrl+Alt+F"),
                ("terminal/zoom_in", "Ctrl+="),
                ("terminal/zoom_out", "Ctrl+-"),
                ("terminal/default_size", "Ctrl+0"),
                ("terminal/select_all", "Ctrl+Shift+A"),
                ("tab/new_tab", "Ctrl+Shift+T"),
                ("tab/close_tab", "Alt+W"),
                ("tab/close_other_tabs", "Ctrl+Shift+W"),
                ("tab/previous_tab", "Ctrl+Tab"),
                ("tab/next_tab", "Ctrl+Shift+Tab"),
                ("tab/vertical_split", "Ctrl+Shift+J"),
                ("tab/horizontal_split", "Ctrl+Shift+H"),
                ("tab/select_upper_workspace", "Alt+Up"),
                ("tab/select_lower_workspace", "Alt+Down"),
                ("tab/select_left_workspace", "Alt+Left"),
                ("tab/select_right_workspace", "Alt+Right"),
                ("tab/close_workspace", "Alt+Q"),
                ("tab/close_other_workspaces", "Ctrl+Shift+Q"),
                ("advanced/switch_fullscreen", "F11"),
                ("advanced/rename_title", "F2"),
                ("advanced/display_shortcuts", "Ctrl+Shift+?"),
                ("advanced/custom_command", "Alt+Ins"),
                ("advanced/remote_management", "Alt+Del"),
            ];
            for (key, default) in defaults {
                m.insert(key.to_string(), store.get_or("shortcuts", key, default));
            }
            for n in 1..=9 {
                let key = format!("tab/switch_label_win_{n}");
                let default = format!("Ctrl+Shift+{n}");
                let value = store.get_or("shortcuts", &key, &default);
                m.insert(key, value);
            }
            m
        };
        let shell = store.get_or("advanced.shell", "default_shell", "$SHELL");
        Self {
            opacity: int("basic.interface", "opacity", 100),
            blurred_background: boolean("basic.interface", "blurred_background", false),
            font: store.get_or("basic.interface", "font", "Noto Sans Mono"),
            font_size: int("basic.interface", "font_size", 11),
            theme: store.get_or("basic.interface", "theme", "Linux"),
            expand_theme: store.get_or("basic.interface", "expand_theme", ""),
            tab_title_format: store.get_or("basic.tab_title", "tab_title_format", "%w"),
            remote_tab_title_format: store
                .get_or("basic.tab_title", "remote_tab_title_format", "%U%h"),
            cursor_shape: int("advanced.cursor", "cursor_shape", 0),
            cursor_blink: boolean("advanced.cursor", "cursor_blink", true),
            auto_copy_selection: boolean("advanced.cursor", "auto_copy_selection", true),
            history_size: int("advanced.scroll", "history_size", 5000).max(0) as usize,
            scroll_on_key: boolean("advanced.scroll", "scroll_on_key", true),
            scroll_on_output: boolean("advanced.scroll", "scroll_on_output", true),
            ctrl_scroll_zoom: boolean("advanced.scroll", "zoom_on_ctrl_scrollwheel", true),
            shell,
            shortcuts: shortcuts_keys,
            store,
        }
    }

    pub fn save(&self) -> Result<()> {
        let mut store = self.store.clone();
        store.set("basic.interface", "opacity", self.opacity);
        store.set("basic.interface", "blurred_background", self.blurred_background);
        store.set("basic.interface", "font", &self.font);
        store.set("basic.interface", "font_size", self.font_size);
        store.set("basic.interface", "theme", &self.theme);
        store.set("basic.interface", "expand_theme", &self.expand_theme);
        store.set("basic.tab_title", "tab_title_format", &self.tab_title_format);
        store.set(
            "basic.tab_title",
            "remote_tab_title_format",
            &self.remote_tab_title_format,
        );
        store.set("advanced.cursor", "cursor_shape", self.cursor_shape);
        store.set("advanced.cursor", "cursor_blink", self.cursor_blink);
        store.set("advanced.cursor", "auto_copy_selection", self.auto_copy_selection);
        store.set("advanced.scroll", "history_size", self.history_size as i32);
        store.set("advanced.scroll", "scroll_on_key", self.scroll_on_key);
        store.set("advanced.scroll", "scroll_on_output", self.scroll_on_output);
        store.set("advanced.scroll", "zoom_on_ctrl_scrollwheel", self.ctrl_scroll_zoom);
        store.set("advanced.shell", "default_shell", &self.shell);
        for (key, value) in &self.shortcuts {
            store.set("shortcuts", key, value);
        }
        store.save()
    }

    pub fn shortcut(&self, name: &str) -> &str {
        self.shortcuts
            .get(name)
            .map(|s| s.as_str())
            .unwrap_or_default()
    }

    pub fn effective_shell(&self) -> String {
        let shell = if self.shell.is_empty() || self.shell == "$SHELL" {
            std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string())
        } else {
            self.shell.clone()
        };
        shell
    }
}

/// A saved SSH server entry (remote management panel).
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ServerEntry {
    pub name: String,
    pub address: String,
    pub port: u16,
    pub user: String,
    pub group: String,
    pub private_key: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct ServerConfig {
    pub servers: Vec<ServerEntry>,
    pub groups: Vec<String>,
}

impl ServerConfig {
    pub fn load() -> Self {
        let path = config_dir().join("server-config.conf");
        fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(text) = toml::to_string_pretty(self) {
            let path = config_dir().join("server-config.conf");
            let _ = fs::create_dir_all(path.parent().unwrap());
            let _ = fs::write(path, text);
        }
    }
}

/// A user-defined command (custom commands panel).
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct CommandEntry {
    pub name: String,
    pub command: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct CommandConfig {
    pub commands: Vec<CommandEntry>,
}

impl CommandConfig {
    pub fn load() -> Self {
        let path = config_dir().join("command-config.conf");
        fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(text) = toml::to_string_pretty(self) {
            let path = config_dir().join("command-config.conf");
            let _ = fs::create_dir_all(path.parent().unwrap());
            let _ = fs::write(path, text);
        }
    }
}

/// Window geometry persisted across restarts.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WindowState {
    pub width: f64,
    pub height: f64,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            width: 1000.0,
            height: 600.0,
            x: None,
            y: None,
        }
    }
}

impl WindowState {
    fn path() -> PathBuf {
        config_dir().join("window-state.json")
    }

    pub fn load() -> Self {
        let _ = fs::create_dir_all(config_dir());
        fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(text) = serde_json::to_string(self) {
            let _ = fs::write(Self::path(), text);
        }
    }
}


#[cfg(test)]
mod config_compat_tests {
    //! 原版配置兼容测试：fixtures 全部来自原版 deepin-terminal（见 tests/fixtures/README.md）。

    use super::*;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    /// 写回测试用的临时目录，位于 target/ 下（已被 .gitignore 忽略）。
    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("tmp");
        fs::create_dir_all(&dir).expect("创建 target/tmp");
        let path = dir.join(name);
        let _ = fs::remove_file(&path);
        path
    }

    #[test]
    fn config_compat_fixtures_are_complete() {
        for name in [
            "config.conf",
            "config-unknown.conf",
            "server-config.conf",
            "command-config.conf",
            "customTheme.colorscheme",
            "wininfo-config.conf",
        ] {
            let path = fixture(name);
            let meta = fs::metadata(&path).unwrap_or_else(|_| panic!("缺少 fixture: {}", path.display()));
            assert!(meta.len() > 0, "fixture 为空: {}", path.display());
        }
    }

    #[test]
    fn config_compat_reads_flat_and_dotted_sections() {
        let store = ConfigStore::load(fixture("config.conf"));

        // 扁平段（原版与 DSettings 段同时写出的一份）
        assert_eq!(store.get("basic.interface", "theme").as_deref(), Some("Light"));
        assert_eq!(store.get("advanced.scroll", "history_size").as_deref(), Some("5000"));
        assert_eq!(store.get("advanced.shell", "default_shell").as_deref(), Some("$SHELL"));

        // DSettings 点号段：[basic.interface.theme] value=Light
        assert_eq!(
            store.get("basic.interface.theme", "value").as_deref(),
            Some("Light")
        );

        // 快捷键：斜杠段 + value 键
        assert_eq!(store.get("shortcuts", "tab/new_tab").as_deref(), Some("Ctrl+Shift+T"));
    }

    #[test]
    fn config_compat_roundtrip_preserves_unknown_keys() {
        let path = scratch("config-roundtrip.conf");
        fs::copy(fixture("config-unknown.conf"), &path).expect("复制 fixture");

        let mut store = ConfigStore::load(path.clone());
        store.set("basic.interface", "theme", "Dark");
        store.save().expect("写回配置");

        let reloaded = ConfigStore::load(path);
        assert_eq!(reloaded.get("basic.interface", "theme").as_deref(), Some("Dark"));
        // 未知键/未知段必须原样保留
        assert_eq!(reloaded.get("basic.interface", "legacy_key").as_deref(), Some("keepme"));
        assert_eq!(reloaded.get("future.setting", "value").as_deref(), Some("keep"));
        // 未触碰的快捷键与点号段仍在（T7 起点号段还会与扁平段同步为 Dark）
        assert_eq!(
            reloaded.get("shortcuts", "terminal/copy").as_deref(),
            Some("Ctrl+Shift+C")
        );
        assert!(reloaded.get("basic.interface.theme", "value").is_some());
    }

    #[test]
    fn config_compat_writes_dotted_section_back() {
        let path = scratch("config-dotted.conf");
        fs::copy(fixture("config.conf"), &path).expect("复制 fixture");

        let mut store = ConfigStore::load(path.clone());
        store.set("basic.interface", "theme", "Dark");
        store.save().expect("写回配置");

        let reloaded = ConfigStore::load(path);
        assert_eq!(
            reloaded.get("basic.interface.theme", "value").as_deref(),
            Some("Dark"),
            "DSettings 点号段应与扁平段同步更新"
        );
        // 扁平段与点号段必须一致，原版 Qt 界面读点号段、终端读扁平段
        assert_eq!(reloaded.get("basic.interface", "theme").as_deref(), Some("Dark"));
    }

    #[test]
    fn config_compat_reads_dotted_only_section() {
        let path = scratch("config-dotted-only.conf");
        fs::write(&path, "[basic.interface.theme]\nvalue=Dark\n").expect("写入样本");

        let store = ConfigStore::load(path);
        assert_eq!(
            store.get("basic.interface", "theme").as_deref(),
            Some("Dark"),
            "只有点号段时也要能读到扁平键"
        );
    }

    #[test]
    fn config_compat_does_not_create_new_dotted_sections() {
        let path = scratch("config-no-new-dotted.conf");
        fs::copy(fixture("config.conf"), &path).expect("复制 fixture");

        let mut store = ConfigStore::load(path.clone());
        store.set("basic.interface", "font_size", "13");
        store.save().expect("写回配置");

        let reloaded = ConfigStore::load(path);
        assert_eq!(reloaded.get("basic.interface", "font_size").as_deref(), Some("13"));
        // 原版没有为 font_size 写点号段，我们不凭空新增
        assert!(reloaded.get("basic.interface.font_size", "value").is_none());
    }
}
