// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings persistence. The layout follows the original deepin-terminal
//! `~/.config/deepin/deepin-terminal/*.conf` files, so existing user settings are
//! picked up when running this implementation.

use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::fonts;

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
    /// 配置文件里是否显式写过 `basic.interface.font`。原版只在“使用默认字体”
    /// 时检查字体是否可用并换成系统 fixed 字体，用户显式设置的值不动。
    pub font_from_config: bool,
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
    /// 原版 `advanced.window.use_on_starting`：启动窗口模式内部值
    /// （`window_normal|window_maximum|fullscreen|split_screen`）。
    pub window_use_on_starting: String,
    pub shortcuts: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self::load()
    }
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(config_dir().join("config.conf"))
    }

    pub(crate) fn load_from(path: PathBuf) -> Self {
        let store = ConfigStore::load(path);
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
        // 字体默认值与原版一致；是否“使用默认字体”要留给窗口层判断，
        // 系统没有 Noto Sans Mono 时换成系统 fixed 字体（settings.cpp:111-118）。
        let configured_font = store.get("basic.interface", "font");
        let font_from_config = configured_font.is_some();
        // 原版 Settings 构造：colorScheme 非 Light/Dark 时强制 Dark 并清空扩展主题
        // （首次运行默认值 Linux、配置文件损坏都走这条路径）。
        let raw_theme = store.get_or("basic.interface", "theme", "Dark");
        let (theme, expand_theme) = match raw_theme.as_str() {
            "Light" | "Dark" => (
                raw_theme,
                store.get_or("basic.interface", "expand_theme", ""),
            ),
            _ => ("Dark".to_string(), String::new()),
        };
        Self {
            opacity: int("basic.interface", "opacity", 100),
            blurred_background: boolean("basic.interface", "blurred_background", false),
            font: configured_font.unwrap_or_else(|| fonts::DEFAULT_FONT_FAMILY.to_string()),
            font_size: fonts::clamp_font_size(int(
                "basic.interface",
                "font_size",
                fonts::DEFAULT_FONT_SIZE,
            )),
            font_from_config,
            theme,
            expand_theme,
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
            window_use_on_starting: store.get_or(
                "advanced.window",
                "use_on_starting",
                crate::window::WindowMode::SETTING_DEFAULT,
            ),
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
        store.set(
            "advanced.window",
            "use_on_starting",
            &self.window_use_on_starting,
        );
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
/// 字段与原版 server-config.conf 的键一一对应，写回时不能丢字段。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerEntry {
    pub name: String,
    pub address: String,
    pub port: u16,
    pub user: String,
    pub group: String,
    pub private_key: String,
    pub command: String,
    pub path: String,
    pub encoding: String,
    pub backspace: String,
    pub delete: String,
}

impl Default for ServerEntry {
    fn default() -> Self {
        Self {
            name: String::new(),
            address: String::new(),
            port: 22,
            user: String::new(),
            group: String::new(),
            private_key: String::new(),
            command: String::new(),
            path: String::new(),
            encoding: "UTF-8".to_string(),
            backspace: "0".to_string(),
            delete: "0".to_string(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerConfig {
    pub servers: Vec<ServerEntry>,
    pub groups: Vec<String>,
}

impl ServerConfig {
    fn path() -> PathBuf {
        config_dir().join("server-config.conf")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    /// 原版格式：QSettings INI 分组，分组名 `userName@address@port@serverName`，
    /// 键为 userName/address/port/Name/GroupName/Command/Path/Encode/Backspace/Del/PrivateKey。
    /// 旧版分组可能只有 `userName@address@port` 三段，需兼容。
    pub fn load_from(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap_or_default();
        let mut servers = Vec::new();
        let mut groups = BTreeSet::new();
        for (section, entries) in parse_ini_sections(&text) {
            let parts: Vec<&str> = section.splitn(4, '@').collect();
            if parts.len() < 3 {
                continue;
            }
            let mut entry = ServerEntry {
                user: parts[0].to_string(),
                address: parts[1].to_string(),
                port: parts[2].parse().unwrap_or(22),
                name: parts.get(3).map(|s| s.to_string()).unwrap_or_default(),
                ..ServerEntry::default()
            };
            for (key, value) in entries {
                match key.as_str() {
                    "userName" => entry.user = value,
                    "address" => entry.address = value,
                    "port" => entry.port = value.parse().unwrap_or(entry.port),
                    "Name" => entry.name = value,
                    "GroupName" => entry.group = value,
                    "Command" => entry.command = value,
                    "Path" => entry.path = value,
                    "Encode" => entry.encoding = value,
                    "Backspace" => entry.backspace = value,
                    "Del" => entry.delete = value,
                    "PrivateKey" => entry.private_key = value,
                    _ => {}
                }
            }
            if !entry.group.is_empty() {
                groups.insert(entry.group.clone());
            }
            servers.push(entry);
        }
        Self {
            servers,
            groups: groups.into_iter().collect(),
        }
    }

    pub fn save(&self) {
        Self::save_to(self, &Self::path());
    }

    pub fn save_to(&self, path: &Path) {
        let mut sections: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for server in &self.servers {
            let group = format!(
                "{}@{}@{}@{}",
                server.user, server.address, server.port, server.name
            );
            let entries = vec![
                ("Backspace".to_string(), server.backspace.clone()),
                ("Command".to_string(), server.command.clone()),
                ("Del".to_string(), server.delete.clone()),
                ("Encode".to_string(), server.encoding.clone()),
                ("GroupName".to_string(), server.group.clone()),
                ("Name".to_string(), server.name.clone()),
                ("Path".to_string(), server.path.clone()),
                ("PrivateKey".to_string(), server.private_key.clone()),
                ("address".to_string(), server.address.clone()),
                ("port".to_string(), server.port.to_string()),
                ("userName".to_string(), server.user.clone()),
            ];
            sections.insert(group, entries);
        }
        write_ini_sections(path, &sections);
    }
}

/// A user-defined command (custom commands panel).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandEntry {
    pub name: String,
    pub command: String,
    pub shortcut: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandConfig {
    pub commands: Vec<CommandEntry>,
}

impl CommandConfig {
    fn path() -> PathBuf {
        config_dir().join("command-config.conf")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    /// 原版格式：QSettings INI 分组，分组名 = 命令名，键为 Command / Shortcut。
    pub fn load_from(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap_or_default();
        let mut commands = Vec::new();
        for (name, entries) in parse_ini_sections(&text) {
            let mut entry = CommandEntry {
                name,
                ..CommandEntry::default()
            };
            let mut has_command = false;
            for (key, value) in entries {
                match key.as_str() {
                    "Command" => {
                        entry.command = value;
                        has_command = true;
                    }
                    "Shortcut" => entry.shortcut = value,
                    _ => {}
                }
            }
            // 原版跳过缺少 Command 的分组
            if has_command {
                commands.push(entry);
            }
        }
        Self { commands }
    }

    pub fn save(&self) {
        Self::save_to(self, &Self::path());
    }

    pub fn save_to(&self, path: &Path) {
        let mut sections: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for command in &self.commands {
            let mut entries = vec![("Command".to_string(), command.command.clone())];
            if !command.shortcut.is_empty() {
                entries.push(("Shortcut".to_string(), command.shortcut.clone()));
            }
            sections.insert(command.name.clone(), entries);
        }
        write_ini_sections(path, &sections);
    }
}

/// 原版 SettingIO 用 0x01 转义分组名中的 '/'（BUG58747），读写两侧保持一致。
const SECTION_SLASH: char = '\u{1}';

pub(crate) fn parse_ini_sections(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut sections = Vec::new();
    let mut current: Option<(String, Vec<(String, String)>)> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if let Some(section) = current.take() {
                sections.push(section);
            }
            current = Some((rest.trim().replace(SECTION_SLASH, "/"), Vec::new()));
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if let Some((_, entries)) = current.as_mut() {
                let trimmed = value.trim();
                let value = if trimmed.len() > 1
                    && trimmed.starts_with('"')
                    && trimmed.ends_with('"')
                {
                    &trimmed[1..trimmed.len() - 1]
                } else {
                    trimmed
                };
                entries.push((key.trim().to_string(), value.to_string()));
            }
        }
    }
    if let Some(section) = current.take() {
        sections.push(section);
    }
    sections
}

fn write_ini_sections(path: &Path, sections: &BTreeMap<String, Vec<(String, String)>>) {
    // 自定义命令/远程管理用原版 SettingIO 的 `key = value` 风格。
    let _ = write_ini_sections_with(path, sections, " = ");
}

pub(crate) fn write_ini_sections_with(
    path: &Path,
    sections: &BTreeMap<String, Vec<(String, String)>>,
    separator: &str,
) -> std::io::Result<()> {
    let mut out = String::new();
    for (index, (section, entries)) in sections.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push('[');
        out.push_str(&section.replace('/', &SECTION_SLASH.to_string()));
        out.push_str("]\n");
        for (key, value) in entries {
            out.push_str(key);
            out.push_str(separator);
            out.push_str(value);
            out.push('\n');
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, out)
}

/// Window geometry persisted across restarts.
#[derive(Clone, Debug)]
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
        config_dir().join("wininfo-config.conf")
    }

    /// 原版 wininfo-config.conf：QSettings INI，`[General] window_width/window_height`。
    /// 原版不持久化窗口坐标，x/y 仅保留在内存中（M4 再评估）。
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        let text = fs::read_to_string(path).unwrap_or_default();
        let mut state = Self::default();
        for (section, entries) in parse_ini_sections(&text) {
            if !section.eq_ignore_ascii_case("General") {
                continue;
            }
            for (key, value) in entries {
                match key.as_str() {
                    "window_width" => {
                        if let Ok(width) = value.parse::<f64>() {
                            if width > 0.0 {
                                state.width = width;
                            }
                        }
                    }
                    "window_height" => {
                        if let Ok(height) = value.parse::<f64>() {
                            if height > 0.0 {
                                state.height = height;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        state
    }

    pub fn save(&self) {
        Self::save_to(self, &Self::path());
    }

    /// 读-改-写：保留原版写入的其他键（如 quake_window_Height）。
    pub fn save_to(&self, path: &Path) {
        let mut sections: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        if let Ok(text) = fs::read_to_string(path) {
            for (section, entries) in parse_ini_sections(&text) {
                sections.insert(section, entries);
            }
        }
        let general = sections.entry("General".to_string()).or_default();
        upsert_ini_entry(general, "window_width", (self.width.round() as i64).to_string());
        upsert_ini_entry(general, "window_height", (self.height.round() as i64).to_string());
        // wininfo-config.conf 由原版普通 QSettings 写出，风格是 `key=value`。
        let _ = write_ini_sections_with(path, &sections, "=");
    }
}

pub(crate) fn upsert_ini_entry(entries: &mut Vec<(String, String)>, key: &str, value: String) {
    if let Some(entry) = entries.iter_mut().find(|(k, _)| k == key) {
        entry.1 = value;
    } else {
        entries.push((key.to_string(), value));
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
    fn config_compat_window_use_on_starting_roundtrip() {
        let path = scratch("config-window-start.conf");
        fs::write(
            &path,
            "[advanced.window]\nuse_on_starting=split_screen\n\n\
             [advanced.window.use_on_starting]\nvalue=split_screen\n\n",
        )
        .expect("写测试配置");

        let mut settings = Settings::load_from(path.clone());
        assert_eq!(settings.window_use_on_starting, "split_screen");

        settings.window_use_on_starting = "window_maximum".to_string();
        settings.save().expect("写回配置");

        let reloaded = Settings::load_from(path);
        assert_eq!(reloaded.window_use_on_starting, "window_maximum");
    }

    #[test]
    fn config_compat_window_use_on_starting_default() {
        let path = scratch("config-window-start-empty.conf");
        let settings = Settings::load_from(path);
        assert_eq!(settings.window_use_on_starting, "window_normal");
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

#[cfg(test)]
mod server_config_tests {
    //! server-config.conf / command-config.conf 的原版 INI 分组兼容测试。

    use super::*;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("tmp");
        fs::create_dir_all(&dir).expect("创建 target/tmp");
        let path = dir.join(name);
        let _ = fs::remove_file(&path);
        path
    }

    fn sorted_servers(mut config: ServerConfig) -> ServerConfig {
        config.servers.sort_by(|a, b| {
            (&a.user, &a.address, a.port, &a.name).cmp(&(&b.user, &b.address, b.port, &b.name))
        });
        config
    }

    #[test]
    fn server_config_reads_ini_groups() {
        let config = ServerConfig::load_from(&fixture("server-config.conf"));
        assert_eq!(config.servers.len(), 3);

        let prod = config
            .servers
            .iter()
            .find(|s| s.name == "生产机")
            .expect("生产机");
        assert_eq!(prod.user, "admin");
        assert_eq!(prod.address, "192.0.2.10");
        assert_eq!(prod.port, 22);
        assert_eq!(prod.group, "生产环境");
        assert_eq!(prod.path, "/home/admin");
        assert_eq!(prod.private_key, "/home/admin/.ssh/id_rsa");
        assert_eq!(prod.encoding, "UTF-8");

        let files = config
            .servers
            .iter()
            .find(|s| s.name == "文件服务器")
            .expect("文件服务器");
        assert_eq!(files.group, "", "未分组服务器的 GroupName 为空");

        let test = config
            .servers
            .iter()
            .find(|s| s.name == "测试服务器")
            .expect("测试服务器");
        assert_eq!(test.port, 2222);
        assert_eq!(test.command, "top -b -n 1");

        assert_eq!(config.groups.len(), 2);
        assert!(config.groups.contains(&"生产环境".to_string()));
        assert!(config.groups.contains(&"测试组".to_string()));
    }

    #[test]
    fn server_config_roundtrip_preserves_all_fields() {
        let original = sorted_servers(ServerConfig::load_from(&fixture("server-config.conf")));
        let path = scratch("server-roundtrip.conf");
        original.save_to(&path);

        let text = fs::read_to_string(&path).expect("读取写回文件");
        assert!(text.contains("[admin@192.0.2.10@22@生产机]"), "分组名格式应为 userName@address@port@serverName");
        assert!(text.contains("userName = admin"));
        assert!(text.contains("Command = top -b -n 1"));

        let reloaded = sorted_servers(ServerConfig::load_from(&path));
        assert_eq!(reloaded, original, "往返后所有字段必须一致");
    }

    #[test]
    fn server_config_reads_legacy_three_part_group() {
        let path = scratch("server-legacy.conf");
        fs::write(&path, "[root@legacy.example.com@2200]\nuserName = root\n").expect("写入样本");

        let config = ServerConfig::load_from(&path);
        assert_eq!(config.servers.len(), 1);
        assert_eq!(config.servers[0].user, "root");
        assert_eq!(config.servers[0].address, "legacy.example.com");
        assert_eq!(config.servers[0].port, 2200);
        assert_eq!(config.servers[0].name, "", "旧格式没有服务器名字段");
    }

    #[test]
    fn server_config_custom_commands_roundtrip() {
        let original = CommandConfig::load_from(&fixture("command-config.conf"));
        assert_eq!(original.commands.len(), 3);

        let disk = original
            .commands
            .iter()
            .find(|c| c.name == "查看磁盘空间")
            .expect("查看磁盘空间");
        assert_eq!(disk.command, "df -h");
        assert_eq!(disk.shortcut, "Ctrl+Shift+D");

        let net = original
            .commands
            .iter()
            .find(|c| c.name == "重启网络")
            .expect("重启网络");
        assert_eq!(net.shortcut, "");

        let path = scratch("command-roundtrip.conf");
        original.save_to(&path);
        let text = fs::read_to_string(&path).expect("读取写回文件");
        assert!(text.contains("[查看磁盘空间]"));
        assert!(text.contains("Command = df -h"));

        let mut reloaded = CommandConfig::load_from(&path);
        let mut expected = original;
        reloaded.commands.sort_by(|a, b| a.name.cmp(&b.name));
        expected.commands.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(reloaded, expected, "往返后命令与快捷键必须一致");
    }
}

#[cfg(test)]
mod theme_compat_tests {
    //! customTheme.colorscheme / expand_theme / wininfo-config.conf 兼容测试。

    use super::*;
    use crate::theme::{self, Rgb};

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("tmp");
        fs::create_dir_all(&dir).expect("创建 target/tmp");
        let path = dir.join(name);
        let _ = fs::remove_file(&path);
        path
    }

    #[test]
    fn theme_compat_reads_original_custom_theme() {
        let scheme =
            theme::custom_scheme_from(&fixture("customTheme.colorscheme")).expect("自定义主题文件");
        assert_eq!(scheme.background, Rgb::new(37, 37, 37));
        assert_eq!(scheme.foreground, Rgb::new(0, 255, 0));
        // ColorN 为常规色，ColorNIntense 为对应的 ANSI 亮色（8..15）
        assert_eq!(scheme.colors[1], Rgb::new(178, 24, 24));
        assert_eq!(scheme.colors[9], Rgb::new(255, 84, 84));
        assert_eq!(scheme.colors[15], Rgb::new(242, 242, 242));
        assert!(!scheme.light_ui, "[CustomTheme] TitleStyle=Dark 应识别为深色");
    }

    #[test]
    fn theme_compat_resolves_custom_and_expand_theme() {
        let custom_path = fixture("customTheme.colorscheme");
        let custom = theme::custom_scheme_from(&custom_path).expect("自定义主题");

        // 原版选“自定义主题”时 expand_theme 存的是 customTheme.colorscheme 绝对路径。
        let resolved = theme::resolve_with(
            "Dark",
            custom_path.to_str().expect("fixture 路径"),
            Some(custom),
        );
        assert_eq!(resolved.background, Rgb::new(37, 37, 37));
        assert_eq!(resolved.colors[9], Rgb::new(255, 84, 84));

        // 自定义主题文件缺失时退回深色（QTermWidget defaultColorScheme 语义）
        let fallback = theme::resolve_with("Dark", "/nonexistent/customTheme.colorscheme", None);
        assert_eq!(fallback.background, theme::scheme("Dark").background);

        // expand_theme 为内置主题名时优先生效（原版 extendColorScheme 语义）
        let expanded = theme::resolve_with("Light", "Theme4", None);
        assert_eq!(expanded.background, theme::scheme("Theme4").background);

        // expand_theme 为空时 theme 只认 Light/Dark，其它值按原版规则退回深色。
        let plain = theme::resolve_with("Light", "", None);
        assert_eq!(plain.background, theme::scheme("Light").background);
        let invalid = theme::resolve_with("Linux", "", None);
        assert_eq!(invalid.background, theme::scheme("Dark").background);
    }

    #[test]
    fn theme_compat_selection_uses_original_keys() {
        // theme 只存 Light/Dark；内置主题写 expand_theme。
        assert_eq!(theme::selection("Light"), ("Light", String::new()));
        assert_eq!(theme::selection("Dark"), ("Dark", String::new()));
        assert_eq!(theme::selection("Theme4"), ("Dark", "Theme4".to_string()));
        assert_eq!(theme::selection("Theme9"), ("Light", "Theme9".to_string()));
    }

    #[test]
    fn theme_compat_writes_custom_theme_preserving_unknown_keys() {
        let path = scratch("customTheme-roundtrip.colorscheme");
        let mut source = fs::read_to_string(fixture("customTheme.colorscheme")).expect("读取 fixture");
        source.push_str("\n[Unknown]\nKeep=1\n");
        fs::write(&path, source).expect("写入样本");

        let mut scheme = theme::custom_scheme_from(&path).expect("读取自定义主题");
        scheme.background = Rgb::new(10, 20, 30);
        scheme.colors[9] = Rgb::new(200, 100, 50);
        theme::save_custom_scheme(&path, &scheme).expect("写回自定义主题");

        let reloaded = theme::custom_scheme_from(&path).expect("重新读取");
        assert_eq!(reloaded.background, Rgb::new(10, 20, 30));
        assert_eq!(reloaded.colors[9], Rgb::new(200, 100, 50));
        assert_eq!(reloaded.foreground, Rgb::new(0, 255, 0));

        let text = fs::read_to_string(&path).expect("读取写回文件");
        // 未知键/未知段必须保留，原版 QSettings 仍可解析
        assert!(text.contains("[Unknown]"), "未知段必须保留：{text}");
        assert!(text.contains("Keep=1"), "未知键必须保留：{text}");
        assert!(text.contains("[CustomTheme]\nTitleStyle=Dark"), "标题栏风格必须保留：{text}");
        assert!(text.contains("[Color2Intense]\nColor=133, 153, 0"));
    }

    #[test]
    fn theme_compat_wininfo_roundtrip_preserves_unknown_keys() {
        let path = scratch("wininfo-roundtrip.conf");
        fs::write(
            &path,
            "[General]\nwindow_height=900\nwindow_width=1538\nquake_window_Height=300\n\n[QuakeMode]\nenabled=true\n",
        )
        .expect("写入样本");

        let state = WindowState::load_from(&path);
        assert_eq!(state.width, 1538.0);
        assert_eq!(state.height, 900.0);

        let updated = WindowState {
            width: 1200.0,
            height: 800.0,
            ..state
        };
        updated.save_to(&path);

        let reloaded = WindowState::load_from(&path);
        assert_eq!(reloaded.width, 1200.0);
        assert_eq!(reloaded.height, 800.0);

        let text = fs::read_to_string(&path).expect("读取写回文件");
        assert!(text.contains("quake_window_Height=300"), "未知键必须保留：{text}");
        assert!(text.contains("[QuakeMode]"), "未知段必须保留：{text}");
        assert!(text.contains("enabled=true"));
        assert!(text.contains("window_width=1200"));
    }
}
