// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings persistence. The layout follows the existing user configuration
//! files, so settings written by earlier versions are picked up when running
//! this implementation.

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

    pub fn contains(&self, section: &str, key: &str) -> bool {
        self.values.contains_key(&format!("{section}/{key}"))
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

/// User-visible application settings（键/默认值对齐原版
/// `src/assets/other/default-config.json`；顺序也按原版分组）。
#[derive(Clone, Debug)]
pub struct Settings {
    pub store: ConfigStore,
    // basic.interface
    pub opacity: i32,
    pub blurred_background: bool,
    pub font: String,
    pub font_size: i32,
    /// 配置文件里是否显式写过 `basic.interface.font`。原版只在“使用默认字体”
    /// 时检查字体是否可用并换成系统 fixed 字体，用户显式设置的值不动。
    pub font_from_config: bool,
    pub theme: String,
    pub expand_theme: String,
    // basic.tab_title
    pub tab_title_format: String,
    pub remote_tab_title_format: String,
    // advanced.cursor
    pub cursor_shape: i32,
    /// 原版 `advanced.cursor.include_special_characters_in_double_click_selections`
    /// （默认 `:@-./_~`）：双击选择时额外归入单词的特殊字符集合。
    pub special_characters: String,
    pub cursor_blink: bool,
    pub auto_copy_selection: bool,
    /// 原版 `advanced.cursor.set_cursor_position`：Ctrl+左键设置光标位置。
    pub set_cursor_position: bool,
    // advanced.scroll
    pub history_size: usize,
    pub scroll_on_key: bool,
    pub scroll_on_output: bool,
    pub ctrl_scroll_zoom: bool,
    /// 原版 `advanced.scroll.opacity_on_ctrl_shift_updown`。
    pub opacity_on_ctrl_shift_updown: bool,
    // advanced.window
    /// 原版 `advanced.window.use_on_starting`：启动窗口模式内部值
    /// （`window_normal|window_maximum|fullscreen|split_screen`）。
    pub window_use_on_starting: String,
    /// 原版 `advanced.window.auto_hide_raytheon_window`（雷神窗口，M7）。
    pub window_auto_hide_raytheon: bool,
    /// 原版 `advanced.window.quake_window_animation_duration`：存的是
    /// valslider 的档位（2..=9），实际时长 = 档位 × step(50ms)。
    pub quake_animation_duration: i32,
    /// `advanced.window.restore_session`：下次启动恢复上次退出时的
    /// 标签/分屏/目录现场（本仓新增，原版没有）。
    pub restore_session: bool,
    // advanced.shell
    pub shell: String,
    /// 原版 `advanced.shell.enable_ctrl_flow`：勾选表示禁用 Ctrl+S/Ctrl+Q
    /// 流控制（`setFlowControlEnabled(!value)`）。
    pub enable_ctrl_flow: bool,
    // advanced.debuginfod
    pub enable_debuginfod: bool,
    pub debuginfod_urls: String,
    // shortcuts
    pub shortcuts: BTreeMap<String, String>,
}

/// 原版 default-config.json 的默认值（设置对话框“恢复默认”与新建配置共用）。
pub mod defaults {
    pub const OPACITY: i32 = 100;
    pub const BLURRED_BACKGROUND: bool = false;
    pub const TAB_TITLE_FORMAT: &str = "%w";
    pub const REMOTE_TAB_TITLE_FORMAT: &str = "%U%h";
    pub const CURSOR_SHAPE: i32 = 0;
    pub const SPECIAL_CHARACTERS: &str = ":@-./_~";
    pub const CURSOR_BLINK: bool = true;
    pub const AUTO_COPY_SELECTION: bool = true;
    pub const SET_CURSOR_POSITION: bool = false;
    pub const HISTORY_SIZE: i32 = 5000;
    pub const SCROLL_ON_KEY: bool = true;
    pub const SCROLL_ON_OUTPUT: bool = true;
    pub const CTRL_SCROLL_ZOOM: bool = true;
    pub const OPACITY_ON_CTRL_SHIFT_UPDOWN: bool = true;
    pub const WINDOW_USE_ON_STARTING: &str = crate::window::WindowMode::SETTING_DEFAULT;
    pub const WINDOW_AUTO_HIDE_RAYTHEON: bool = false;
    pub const QUAKE_ANIMATION_DURATION: i32 = 9;
    pub const RESTORE_SESSION: bool = true;
    pub const SHELL: &str = "$SHELL";
    pub const ENABLE_CTRL_FLOW: bool = false;
    pub const ENABLE_DEBUGINFOD: bool = true;
    pub const DEBUGINFOD_URLS: &str = "https://debuginfod.deepin.com";
    /// 原版 JSON 里键名就是拼错的 `horionzal_split`，配置兼容必须原样读写。
    pub const SHORTCUTS: &[(&str, &str)] = &[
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
        ("tab/horionzal_split", "Ctrl+Shift+H"),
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
        Self::from_store(ConfigStore::load(path))
    }

    /// 用空值表构造一份“全部默认值”的设置，但保留文件路径（用于“恢复默认”）。
    pub fn reset_to_defaults(&mut self) {
        let path = self.store.path.clone();
        let defaults = Self::from_store(ConfigStore {
            values: BTreeMap::new(),
            path,
        });
        // 保留原配置里我们不认识的键（未知段/未知键），与原版 QSettings 行为一致。
        let old_store = self.store.clone();
        *self = defaults;
        self.store = old_store;
        self.font_from_config = false;
    }

    fn from_store(store: ConfigStore) -> Self {
        let int = |section: &str, key: &str, default: i32| {
            parse_int(&store.get_or(section, key, &default.to_string()), default)
        };
        let boolean = |section: &str, key: &str, default: bool| {
            parse_bool(&store.get_or(section, key, &default.to_string()), default)
        };
        let shortcuts_keys = {
            let mut m = BTreeMap::new();
            for (key, default) in defaults::SHORTCUTS {
                m.insert(key.to_string(), store.get_or("shortcuts", key, default));
            }
            // 旧版本的本仓实现把原版拼错的 `horionzal_split` 写成了
            // `horizontal_split`；原版只认前者，这里兼容读取后统一写原版键。
            if !store.contains("shortcuts", "tab/horionzal_split") {
                if let Some(value) = store.get("shortcuts", "tab/horizontal_split") {
                    m.insert("tab/horionzal_split".to_string(), value);
                }
            }
            for n in 1..=9 {
                let key = format!("tab/switch_label_win_{n}");
                let default = format!("Ctrl+Shift+{n}");
                let value = store.get_or("shortcuts", &key, &default);
                m.insert(key, value);
            }
            m
        };
        let shell = store.get_or("advanced.shell", "default_shell", defaults::SHELL);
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
            opacity: int("basic.interface", "opacity", defaults::OPACITY).clamp(20, 100),
            blurred_background: boolean(
                "basic.interface",
                "blurred_background",
                defaults::BLURRED_BACKGROUND,
            ),
            font: configured_font.unwrap_or_else(|| fonts::DEFAULT_FONT_FAMILY.to_string()),
            font_size: fonts::clamp_font_size(int(
                "basic.interface",
                "font_size",
                fonts::DEFAULT_FONT_SIZE,
            )),
            font_from_config,
            theme,
            expand_theme,
            tab_title_format: store.get_or(
                "basic.tab_title",
                "tab_title_format",
                defaults::TAB_TITLE_FORMAT,
            ),
            remote_tab_title_format: store.get_or(
                "basic.tab_title",
                "remote_tab_title_format",
                defaults::REMOTE_TAB_TITLE_FORMAT,
            ),
            cursor_shape: int("advanced.cursor", "cursor_shape", defaults::CURSOR_SHAPE),
            special_characters: store.get_or(
                "advanced.cursor",
                "include_special_characters_in_double_click_selections",
                defaults::SPECIAL_CHARACTERS,
            ),
            cursor_blink: boolean("advanced.cursor", "cursor_blink", defaults::CURSOR_BLINK),
            auto_copy_selection: boolean(
                "advanced.cursor",
                "auto_copy_selection",
                defaults::AUTO_COPY_SELECTION,
            ),
            set_cursor_position: boolean(
                "advanced.cursor",
                "set_cursor_position",
                defaults::SET_CURSOR_POSITION,
            ),
            history_size: int("advanced.scroll", "history_size", defaults::HISTORY_SIZE).max(0)
                as usize,
            scroll_on_key: boolean("advanced.scroll", "scroll_on_key", defaults::SCROLL_ON_KEY),
            scroll_on_output: boolean(
                "advanced.scroll",
                "scroll_on_output",
                defaults::SCROLL_ON_OUTPUT,
            ),
            ctrl_scroll_zoom: boolean(
                "advanced.scroll",
                "zoom_on_ctrl_scrollwheel",
                defaults::CTRL_SCROLL_ZOOM,
            ),
            opacity_on_ctrl_shift_updown: {
                // 原版兼容读旧键：优先新键，其次 shift_scrollwheel / ctrl_alt_scrollwheel。
                let value = store
                    .get("advanced.scroll", "opacity_on_ctrl_shift_updown")
                    .or_else(|| store.get("advanced.scroll", "opacity_on_shift_scrollwheel"))
                    .or_else(|| store.get("advanced.scroll", "opacity_on_ctrl_alt_scrollwheel"));
                match value {
                    Some(value) => parse_bool(
                        &value,
                        defaults::OPACITY_ON_CTRL_SHIFT_UPDOWN,
                    ),
                    None => defaults::OPACITY_ON_CTRL_SHIFT_UPDOWN,
                }
            },
            shell,
            window_use_on_starting: store.get_or(
                "advanced.window",
                "use_on_starting",
                defaults::WINDOW_USE_ON_STARTING,
            ),
            window_auto_hide_raytheon: boolean(
                "advanced.window",
                "auto_hide_raytheon_window",
                defaults::WINDOW_AUTO_HIDE_RAYTHEON,
            ),
            quake_animation_duration: int(
                "advanced.window",
                "quake_window_animation_duration",
                defaults::QUAKE_ANIMATION_DURATION,
            )
            .clamp(2, 9),
            restore_session: boolean(
                "advanced.window",
                "restore_session",
                defaults::RESTORE_SESSION,
            ),
            enable_ctrl_flow: boolean(
                "advanced.shell",
                "enable_ctrl_flow",
                defaults::ENABLE_CTRL_FLOW,
            ),
            enable_debuginfod: boolean(
                "advanced.debuginfod",
                "enable_debuginfod",
                defaults::ENABLE_DEBUGINFOD,
            ),
            debuginfod_urls: store.get_or(
                "advanced.debuginfod",
                "debuginfod_urls",
                defaults::DEBUGINFOD_URLS,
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
        store.set(
            "advanced.cursor",
            "include_special_characters_in_double_click_selections",
            &self.special_characters,
        );
        store.set("advanced.cursor", "cursor_blink", self.cursor_blink);
        store.set("advanced.cursor", "auto_copy_selection", self.auto_copy_selection);
        store.set("advanced.cursor", "set_cursor_position", self.set_cursor_position);
        store.set("advanced.scroll", "history_size", self.history_size as i32);
        store.set("advanced.scroll", "scroll_on_key", self.scroll_on_key);
        store.set("advanced.scroll", "scroll_on_output", self.scroll_on_output);
        store.set("advanced.scroll", "zoom_on_ctrl_scrollwheel", self.ctrl_scroll_zoom);
        store.set(
            "advanced.scroll",
            "opacity_on_ctrl_shift_updown",
            self.opacity_on_ctrl_shift_updown,
        );
        store.set(
            "advanced.window",
            "use_on_starting",
            &self.window_use_on_starting,
        );
        store.set(
            "advanced.window",
            "auto_hide_raytheon_window",
            self.window_auto_hide_raytheon,
        );
        store.set(
            "advanced.window",
            "quake_window_animation_duration",
            self.quake_animation_duration,
        );
        store.set(
            "advanced.window",
            "restore_session",
            self.restore_session,
        );
        store.set("advanced.shell", "default_shell", &self.shell);
        store.set("advanced.shell", "enable_ctrl_flow", self.enable_ctrl_flow);
        store.set(
            "advanced.debuginfod",
            "enable_debuginfod",
            self.enable_debuginfod,
        );
        store.set(
            "advanced.debuginfod",
            "debuginfod_urls",
            &self.debuginfod_urls,
        );
        for (key, value) in &self.shortcuts {
            store.set("shortcuts", key, value);
            // 较新版本把键名修正为 horizontal_split；若用户配置里已有该键，
            // 同步写回，避免新旧版本读到不一致的值。
            if key == "tab/horionzal_split" && store.contains("shortcuts", "tab/horizontal_split") {
                store.set("shortcuts", "tab/horizontal_split", value);
            }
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
    /// 密码只保留在内存里：原版也不把密码写进 `server-config.conf`
    /// （由 DBus Secret Service 保存），写回时必须丢弃。
    pub password: String,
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
            // 原版对话框两个下拉的初始项：退格 ascii-del、删除 escape-sequence
            // （服务器条目缺省这些键时取下拉第 0 项）。
            backspace: "ascii-del".to_string(),
            delete: "escape-sequence".to_string(),
            password: String::new(),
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
                    // 旧版配置里可能还有明文密码：读入内存，写回时丢弃。
                    "Password" => entry.password = value,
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

    /// 保存到原版 `server-config.conf`；密码不落盘（原版由 Secret Service 保存）。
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

    /// 按服务器名查找（原版 `ServerConfigManager::getServerConfig(key)`）。
    pub fn find(&self, name: &str) -> Option<&ServerEntry> {
        self.servers.iter().find(|server| server.name == name)
    }

    pub fn find_index(&self, name: &str) -> Option<usize> {
        self.servers.iter().position(|server| server.name == name)
    }

    /// 原版 `saveServerConfig`：追加服务器并登记分组。
    pub fn add(&mut self, entry: ServerEntry) {
        if !entry.group.is_empty() {
            self.upsert_group(&entry.group);
        }
        self.servers.push(entry);
    }

    /// 原版 `modifyServerConfig`（del + save）：按旧名替换，并同步分组集合。
    pub fn update(&mut self, old_name: &str, entry: ServerEntry) {
        let Some(index) = self.find_index(old_name) else {
            self.add(entry);
            return;
        };
        let old_group = self.servers[index].group.clone();
        if !entry.group.is_empty() {
            self.upsert_group(&entry.group);
        }
        self.servers[index] = entry;
        self.prune_group(&old_group);
    }

    /// 原版 `delServerConfig`：移除服务器；组内最后一个服务器删除后组消失。
    pub fn remove(&mut self, name: &str) {
        let Some(index) = self.find_index(name) else {
            return;
        };
        let group = self.servers[index].group.clone();
        self.servers.remove(index);
        self.prune_group(&group);
    }

    /// 组内服务器数（原版 `getServerCount`）。
    pub fn group_server_count(&self, group: &str) -> usize {
        self.servers
            .iter()
            .filter(|server| server.group == group)
            .count()
    }

    /// 分组对话框保存：`old_group` 页里勾选的服务器改到 `new_group`，
    /// 未勾选的旧成员退回未分组。原版 GroupConfigOptDlg 只列出
    /// 被编辑组（新建时为未分组）的服务器，其它组不受影响。
    pub fn set_group_membership(&mut self, old_group: &str, new_group: &str, checked: &[String]) {
        for server in &mut self.servers {
            if checked.iter().any(|name| name == &server.name) {
                server.group = new_group.to_string();
            } else if server.group == old_group {
                server.group.clear();
            }
        }
        self.rebuild_groups();
        if !new_group.is_empty() && self.group_server_count(new_group) > 0 {
            self.upsert_group(new_group);
        }
    }

    fn upsert_group(&mut self, group: &str) {
        if !self.groups.iter().any(|name| name == group) {
            self.groups.push(group.to_string());
            self.groups.sort();
        }
    }

    fn prune_group(&mut self, group: &str) {
        if group.is_empty() {
            return;
        }
        if self.group_server_count(group) == 0 {
            self.groups.retain(|name| name != group);
        }
    }

    fn rebuild_groups(&mut self) {
        let mut groups: BTreeSet<String> = self
            .groups
            .iter()
            .filter(|group| self.group_server_count(group) > 0)
            .cloned()
            .collect();
        for server in &self.servers {
            if !server.group.is_empty() {
                groups.insert(server.group.clone());
            }
        }
        self.groups = groups.into_iter().collect();
    }
}

/// A user-defined command (custom commands panel).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandEntry {
    pub name: String,
    pub command: String,
    pub shortcut: String,
}

/// 原版 `SettingIO::escapedString`：QSettings INI 值转义。
///
/// 命令文本可能包含引号、反斜杠、`=`/`;`/`,`/`#` 或换行（从选区预填），
/// 原版写文件时会转义并视情况加引号，这里保持一致以互相可读。
fn escape_ini_value(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut needs_quotes = false;
    for ch in src.chars() {
        if matches!(ch, ';' | ',' | '=' | '#') {
            needs_quotes = true;
        }
        match ch {
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '"' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            ch if (ch as u32) <= 0x1f => {
                out.push_str("\\x");
                out.push_str(&format!("{:x}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    if out.starts_with(' ') || out.ends_with(' ') {
        needs_quotes = true;
    }
    if needs_quotes {
        format!("\"{out}\"")
    } else {
        out
    }
}

/// 原版 `SettingIO::unescapedString` 的常用转义（`\xHH` 与八进制）。
fn unescape_ini_value(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let Some(esc) = chars.next() else {
            break;
        };
        match esc {
            'a' => out.push('\u{7}'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'v' => out.push('\u{b}'),
            '"' => out.push('"'),
            's' => out.push(' '),
            '?' => out.push('?'),
            '\'' => out.push('\''),
            '\\' => out.push('\\'),
            'x' | 'X' => {
                let mut value = 0u32;
                let mut digits = 0;
                while digits < 2 {
                    let Some(&next) = chars.peek() else {
                        break;
                    };
                    let Some(digit) = next.to_digit(16) else {
                        break;
                    };
                    chars.next();
                    value = value * 16 + digit;
                    digits += 1;
                }
                if let Some(ch) = char::from_u32(value) {
                    out.push(ch);
                }
            }
            '0'..='7' => {
                let mut value = esc.to_digit(8).unwrap_or(0);
                for _ in 0..2 {
                    let Some(&next) = chars.peek() else {
                        break;
                    };
                    let Some(digit) = next.to_digit(8) else {
                        break;
                    };
                    chars.next();
                    value = value * 8 + digit;
                }
                if let Some(ch) = char::from_u32(value) {
                    out.push(ch);
                }
            }
            // 原版对未知转义是跳过反斜杠、保留字符。
            other => out.push(other),
        }
    }
    out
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
                        entry.command = unescape_ini_value(&value);
                        has_command = true;
                    }
                    "Shortcut" => entry.shortcut = unescape_ini_value(&value),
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

    /// 保存到原版 `command-config.conf`（命令名分组 + Command/Shortcut 键）。
    pub fn save(&self) {
        Self::save_to(self, &Self::path());
    }

    pub fn save_to(&self, path: &Path) {
        let mut sections: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for command in &self.commands {
            // 原版 `saveCustomCommandToConfig` 无条件写 Command/Shortcut
            // 两个键（未绑定时 Shortcut 为空值），这里保持一致。
            let entries = vec![
                (
                    "Command".to_string(),
                    escape_ini_value(&command.command),
                ),
                (
                    "Shortcut".to_string(),
                    escape_ini_value(&command.shortcut),
                ),
            ];
            sections.insert(command.name.clone(), entries);
        }
        write_ini_sections(path, &sections);
    }

    /// 按命令名查找（原版 `ShortcutManager::findActionByKey`）。
    pub fn find(&self, name: &str) -> Option<&CommandEntry> {
        self.commands.iter().find(|command| command.name == name)
    }

    fn find_index(&self, name: &str) -> Option<usize> {
        self.commands.iter().position(|command| command.name == name)
    }

    /// 原版 `addCustomCommand`：追加命令。
    pub fn add(&mut self, entry: CommandEntry) {
        self.commands.push(entry);
    }

    /// 原版 `modifyServerConfig` 式的 del + add：按旧名替换。
    pub fn update(&mut self, old_name: &str, entry: CommandEntry) {
        match self.find_index(old_name) {
            Some(index) => self.commands[index] = entry,
            None => self.add(entry),
        }
    }

    /// 原版 `delCustomCommand`：按命令名移除。
    pub fn remove(&mut self, name: &str) {
        if let Some(index) = self.find_index(name) {
            self.commands.remove(index);
        }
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

/// 原版 INI 写回（server-config/command-config）。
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

    /// 读-改-写：保留原版写入的其他键（如 quake_window_height）。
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

    /// 原版 `QuakeWindow::getQuakeHeight`：读 `[General] quake_window_height`，
    /// 缺省/非法时调用方按屏高 1/3 处理。原版键名历史上有 `quake_window_Height`
    /// 大小写差异，这里两者都认，写回统一用现行 `quake_window_height`。
    pub fn load_quake_height() -> Option<f64> {
        Self::load_quake_height_from(&Self::path())
    }

    pub fn load_quake_height_from(path: &Path) -> Option<f64> {
        let text = fs::read_to_string(path).ok()?;
        for (section, entries) in parse_ini_sections(&text) {
            if !section.eq_ignore_ascii_case("General") {
                continue;
            }
            for (key, value) in entries {
                if key.eq_ignore_ascii_case("quake_window_height") {
                    let height = value.trim().parse::<f64>().ok()?;
                    if height > 0.0 {
                        return Some(height);
                    }
                }
            }
        }
        None
    }

    /// 原版 `QuakeWindow::saveWindowSize`：只写雷神高度，不碰普通窗口几何。
    pub fn save_quake_height(height: f64) {
        Self::save_quake_height_to(height, &Self::path());
    }

    pub fn save_quake_height_to(height: f64, path: &Path) {
        let mut sections: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        if let Ok(text) = fs::read_to_string(path) {
            for (section, entries) in parse_ini_sections(&text) {
                sections.insert(section, entries);
            }
        }
        let general = sections.entry("General".to_string()).or_default();
        // 统一迁移到现行键名，避免旧 `quake_window_Height` 与新键并存。
        general.retain(|(key, _)| !key.eq_ignore_ascii_case("quake_window_height"));
        upsert_ini_entry(
            general,
            "quake_window_height",
            (height.round() as i64).to_string(),
        );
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
    //! 配置兼容测试：fixtures 全部来自历史用户配置（见 tests/fixtures/README.md）。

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
    fn config_compat_settings_roundtrip_all_options() {
        let path = scratch("config-all-settings.conf");
        let mut settings = Settings::load_from(path.clone());
        // 默认值来自原版 default-config.json。
        assert_eq!(settings.special_characters, ":@-./_~");
        assert!(!settings.set_cursor_position);
        assert!(settings.opacity_on_ctrl_shift_updown);
        assert!(!settings.window_auto_hide_raytheon);
        assert_eq!(settings.quake_animation_duration, 9);
        // 现场恢复默认开启（没有配置键时也恢复）。
        assert!(settings.restore_session);
        assert!(!settings.enable_ctrl_flow);
        assert!(settings.enable_debuginfod);
        assert_eq!(settings.debuginfod_urls, "https://debuginfod.deepin.com");

        settings.opacity = 60;
        settings.blurred_background = true;
        settings.font_size = 13;
        settings.tab_title_format = "%n:%d".to_string();
        settings.remote_tab_title_format = "%U%h".to_string();
        settings.cursor_shape = 2;
        settings.special_characters = "abc".to_string();
        settings.cursor_blink = false;
        settings.auto_copy_selection = false;
        settings.set_cursor_position = true;
        settings.history_size = 2000;
        settings.scroll_on_key = false;
        settings.scroll_on_output = false;
        settings.ctrl_scroll_zoom = false;
        settings.opacity_on_ctrl_shift_updown = false;
        settings.window_use_on_starting = "window_maximum".to_string();
        settings.window_auto_hide_raytheon = true;
        settings.quake_animation_duration = 4;
        settings.restore_session = false;
        settings.shell = "/bin/zsh".to_string();
        settings.enable_ctrl_flow = true;
        settings.enable_debuginfod = false;
        settings.debuginfod_urls = "https://example.test".to_string();
        settings
            .shortcuts
            .insert("tab/horionzal_split".to_string(), "Ctrl+Alt+H".to_string());
        settings.save().expect("写回配置");

        let reloaded = Settings::load_from(path.clone());
        assert_eq!(reloaded.opacity, 60);
        assert!(reloaded.blurred_background);
        assert_eq!(reloaded.font_size, 13);
        assert_eq!(reloaded.tab_title_format, "%n:%d");
        assert_eq!(reloaded.cursor_shape, 2);
        assert_eq!(reloaded.special_characters, "abc");
        assert!(!reloaded.cursor_blink);
        assert!(!reloaded.auto_copy_selection);
        assert!(reloaded.set_cursor_position);
        assert_eq!(reloaded.history_size, 2000);
        assert!(!reloaded.scroll_on_key);
        assert!(!reloaded.scroll_on_output);
        assert!(!reloaded.ctrl_scroll_zoom);
        assert!(!reloaded.opacity_on_ctrl_shift_updown);
        assert_eq!(reloaded.window_use_on_starting, "window_maximum");
        assert!(reloaded.window_auto_hide_raytheon);
        assert_eq!(reloaded.quake_animation_duration, 4);
        assert!(!reloaded.restore_session);
        assert_eq!(reloaded.shell, "/bin/zsh");
        assert!(reloaded.enable_ctrl_flow);
        assert!(!reloaded.enable_debuginfod);
        assert_eq!(reloaded.debuginfod_urls, "https://example.test");
        assert_eq!(
            reloaded.shortcut("tab/horionzal_split"),
            "Ctrl+Alt+H",
            "横向分屏必须写回原版拼错的 horionzal_split 键"
        );
    }

    #[test]
    fn config_compat_reads_legacy_horizontal_split_and_mirrors_it() {
        let path = scratch("config-legacy-horizontal.conf");
        fs::write(
            &path,
            "[shortcuts/tab/horizontal_split]\nvalue=Ctrl+Alt+H\n",
        )
        .expect("写入样本");
        let mut settings = Settings::load_from(path.clone());
        assert_eq!(settings.shortcut("tab/horionzal_split"), "Ctrl+Alt+H");
        settings
            .shortcuts
            .insert("tab/horionzal_split".to_string(), "Ctrl+Alt+K".to_string());
        settings.save().expect("写回配置");
        let reloaded = ConfigStore::load(path);
        // 新键写入；旧键若已存在也同步，两个版本都能读到新值。
        assert_eq!(
            reloaded.get("shortcuts", "tab/horionzal_split").as_deref(),
            Some("Ctrl+Alt+K")
        );
        assert_eq!(
            reloaded.get("shortcuts", "tab/horizontal_split").as_deref(),
            Some("Ctrl+Alt+K")
        );
    }

    #[test]
    fn config_compat_reset_to_defaults() {
        let path = scratch("config-reset.conf");
        let mut settings = Settings::load_from(path.clone());
        settings.opacity = 40;
        settings.special_characters = "x".to_string();
        settings.window_use_on_starting = "fullscreen".to_string();
        settings.debuginfod_urls = "https://example.test".to_string();
        settings
            .shortcuts
            .insert("tab/new_tab".to_string(), "Ctrl+T".to_string());
        settings.reset_to_defaults();
        assert_eq!(settings.opacity, 100);
        assert_eq!(settings.special_characters, ":@-./_~");
        assert_eq!(settings.window_use_on_starting, "window_normal");
        assert_eq!(settings.debuginfod_urls, "https://debuginfod.deepin.com");
        assert_eq!(settings.shortcut("tab/new_tab"), "Ctrl+Shift+T");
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
    fn server_password_read_but_never_written() {
        let path = scratch("server-password.conf");
        fs::write(
            &path,
            "[root@pw.example.com@22@旧密码机]\nuserName = root\nPassword = secret\n",
        )
        .expect("写入样本");

        let config = ServerConfig::load_from(&path);
        assert_eq!(config.servers[0].password, "secret", "旧配置明文密码可读入内存");

        let out = scratch("server-password-out.conf");
        config.save_to(&out);
        let text = fs::read_to_string(&out).expect("读取写回文件");
        assert!(
            !text.to_lowercase().contains("password"),
            "密码绝不能写回 server-config.conf"
        );
        assert!(ServerConfig::load_from(&out).servers[0].password.is_empty());
    }

    #[test]
    fn server_config_crud_keeps_groups_in_sync() {
        let mut config = ServerConfig::default();
        let mut entry = ServerEntry {
            name: "a".to_string(),
            user: "root".to_string(),
            address: "a.example.com".to_string(),
            group: "g1".to_string(),
            ..ServerEntry::default()
        };
        config.add(entry.clone());
        assert_eq!(config.groups, ["g1"]);

        entry.name = "b".to_string();
        entry.address = "b.example.com".to_string();
        config.add(entry.clone());
        assert_eq!(config.group_server_count("g1"), 2);

        // 改名 + 换组：旧组没有成员后消失，新组出现。
        let mut moved = entry.clone();
        moved.name = "b2".to_string();
        moved.group = "g2".to_string();
        config.update("b", moved);
        assert!(config.find("b").is_none());
        assert_eq!(config.find("b2").map(|s| s.group.as_str()), Some("g2"));
        assert_eq!(config.groups, ["g1", "g2"]);

        config.remove("a");
        assert_eq!(config.groups, ["g2"], "组内最后一个服务器删除后组消失");
        config.remove("b2");
        assert!(config.groups.is_empty());
    }

    #[test]
    fn group_membership_moves_checked_and_ungroups_unchecked() {
        let mut config = ServerConfig::default();
        for (name, group) in [("a", "old"), ("b", "old"), ("c", ""), ("d", "")] {
            config.add(ServerEntry {
                name: name.to_string(),
                user: "root".to_string(),
                address: format!("{name}.example.com"),
                group: group.to_string(),
                ..ServerEntry::default()
            });
        }
        assert_eq!(config.groups, ["old"]);

        // 编辑组 old → new：勾选 a/c，未勾选的旧成员 b 退回未分组；d 本来就没组。
        config.set_group_membership("old", "new", &["a".to_string(), "c".to_string()]);
        assert_eq!(config.find("a").unwrap().group, "new");
        assert_eq!(config.find("c").unwrap().group, "new");
        assert_eq!(config.find("b").unwrap().group, "", "未勾选旧成员退回未分组");
        assert_eq!(config.find("d").unwrap().group, "");
        assert_eq!(config.groups, ["new"], "旧组没有成员后消失");
        assert_eq!(config.group_server_count("new"), 2);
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

    #[test]
    fn command_config_crud_roundtrip() {
        let mut config = CommandConfig::default();
        config.add(CommandEntry {
            name: "ls".to_string(),
            command: "ls -al".to_string(),
            shortcut: "Ctrl+Shift+L".to_string(),
        });
        config.add(CommandEntry {
            name: "top".to_string(),
            command: "top".to_string(),
            shortcut: String::new(),
        });
        assert_eq!(config.find("ls").expect("ls").command, "ls -al");

        // 改名 + 改命令 + 清空快捷键。
        config.update(
            "ls",
            CommandEntry {
                name: "list".to_string(),
                command: "ls -alh".to_string(),
                shortcut: String::new(),
            },
        );
        assert!(config.find("ls").is_none());
        assert_eq!(config.find("list").expect("list").command, "ls -alh");

        config.remove("top");
        assert!(config.find("top").is_none());
        assert_eq!(config.commands.len(), 1);

        let path = scratch("command-crud.conf");
        config.save_to(&path);
        let reloaded = CommandConfig::load_from(&path);
        assert_eq!(reloaded, config, "CRUD 后写回/读回必须一致");
        let text = fs::read_to_string(&path).expect("读取写回文件");
        assert!(text.contains("Shortcut = "), "未绑定也写空 Shortcut 键");
        assert!(!text.contains("Shortcut = Ctrl"), "清空后不再保留旧快捷键");
    }

    #[test]
    fn command_config_roundtrips_qsettings_escaping() {
        // 原版 QSettings/SettingIO 会转义引号、反斜杠、换行与特殊字符。
        let mut config = CommandConfig::default();
        config.add(CommandEntry {
            name: "带引号的命令".to_string(),
            command: "printf \"a\\nb\" && echo x=y; echo done\nnext".to_string(),
            shortcut: "Ctrl+Alt+F".to_string(),
        });
        let path = scratch("command-escape.conf");
        config.save_to(&path);
        let text = fs::read_to_string(&path).expect("读取写回文件");
        assert!(
            text.contains("Command = \"printf \\\"a\\\\nb\\\" && echo x=y; echo done\\nnext\""),
            "特殊字符按原版规则加引号并转义：{text}"
        );
        assert_eq!(CommandConfig::load_from(&path), config);

        // 手工按原版风格写出的文件也要能读。
        let manual = scratch("command-manual.conf");
        fs::write(
            &manual,
            "[say]\nCommand=\"echo \\\"hi\\\"\\\\path\"\nShortcut=Ctrl+Alt+S\n",
        )
        .expect("写入手工配置");
        let reloaded = CommandConfig::load_from(&manual);
        assert_eq!(reloaded.commands.len(), 1);
        assert_eq!(reloaded.commands[0].command, "echo \"hi\"\\path");
        assert_eq!(reloaded.commands[0].shortcut, "Ctrl+Alt+S");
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

    #[test]
    fn quake_height_roundtrip_and_preserves_normal_geometry() {
        let path = scratch("quake-height.conf");
        fs::write(
            &path,
            "[General]\nwindow_width=1000\nwindow_height=600\nquake_window_Height=321\n\n[Other]\nkeep=1\n",
        )
        .expect("写入样本");

        // 原版历史键名 `quake_window_Height` 也要能读。
        assert_eq!(WindowState::load_quake_height_from(&path), Some(321.0));

        WindowState::save_quake_height_to(400.0, &path);
        assert_eq!(WindowState::load_quake_height_from(&path), Some(400.0));

        let text = fs::read_to_string(&path).expect("读取写回文件");
        assert!(text.contains("quake_window_height=400"));
        assert!(!text.contains("quake_window_Height=321"), "旧键名应迁移：{text}");
        assert!(text.contains("window_width=1000"));
        assert!(text.contains("window_height=600"));
        assert!(text.contains("[Other]"));
        assert!(text.contains("keep=1"));
    }

    #[test]
    fn wininfo_missing_file_reads_defaults_and_first_save_creates_it() {
        // scratch 会删掉同名文件：模拟首次运行（还没有 wininfo-config.conf）。
        let path = scratch("wininfo-missing.conf");
        assert!(!path.exists());

        // 文件不存在：普通窗口用默认尺寸，雷神高度无值（调用方按屏高 1/3）。
        let state = WindowState::load_from(&path);
        assert_eq!(state.width, 1000.0);
        assert_eq!(state.height, 600.0);
        assert_eq!(WindowState::load_quake_height_from(&path), None);

        // 首次保存普通窗口几何：创建文件并可读回。
        WindowState {
            width: 1200.0,
            height: 800.0,
            ..state
        }
        .save_to(&path);
        assert!(path.exists(), "首次保存应创建文件");
        let reloaded = WindowState::load_from(&path);
        assert_eq!(reloaded.width, 1200.0);
        assert_eq!(reloaded.height, 800.0);

        // 之后保存雷神高度：追加到同一文件，且不破坏普通窗口几何。
        WindowState::save_quake_height_to(333.0, &path);
        assert_eq!(WindowState::load_quake_height_from(&path), Some(333.0));
        let reloaded = WindowState::load_from(&path);
        assert_eq!(reloaded.width, 1200.0);
        assert_eq!(reloaded.height, 800.0);
    }
}
