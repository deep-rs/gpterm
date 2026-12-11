// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Terminal color schemes, ported from the Qt implementation's `.colorscheme`
//! files. Those files are embedded at build time so the Rust binary has no
//! runtime dependency on the C++ source tree.
//!
//! 主题菜单/跟随系统/自定义主题的语义对齐原版：
//! - 菜单结构见 `MainWindow::addThemeMenuItems`（浅色/深色/跟随系统、
//!   `addSeparator`、10 套内置、社区版动态配色、底部自定义主题）；
//! - “跟随系统”不写进 `config.conf`，而是 DTK 应用级 DConfig
//!   `org.deepin.dtk.preference/themeType`（0 跟随 / 1 浅色 / 2 深色），
//!   与 `DGuiApplicationHelper::setPaletteType` 的落点一致；
//! - 自定义主题文件是 `$XDG_CONFIG_HOME/deepin/deepin-terminal/customTheme.colorscheme`
//!   （QSettings IniFormat），首次运行由原版 `Settings` 构造写入默认配色。

use dtk_gpui::theme::ColorType;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn hsla(self) -> gpui_kit::Hsla {
        // 不能走 `gpui_kit::hsla(r, g, b, a)`：那个函数四个参数是 H/S/L/A。
        // 配色方案里存的是 RGB，必须先按 RGB 构造再转 HSL。
        gpui_kit::Rgba {
            r: self.r as f32 / 255.0,
            g: self.g as f32 / 255.0,
            b: self.b as f32 / 255.0,
            a: 1.0,
        }
        .into()
    }

    pub fn blend(self, other: Rgb, alpha: f64) -> Rgb {
        let mix = |a: u8, b: u8| {
            (a as f64 * (1.0 - alpha) + b as f64 * alpha).round().clamp(0.0, 255.0) as u8
        };
        Rgb::new(mix(self.r, other.r), mix(self.g, other.g), mix(self.b, other.b))
    }
}

/// xterm 256 色中 16..=255 的标准调色板（与 VTE/QTermWidget 一致）：
/// 16..232 是 6×6×6 色立方（分量 0/95/135/175/215/255），232..256 是
/// 8..238 的灰阶（步长 10）。0..16 由主题的 ANSI 配色决定，不走这里。
pub fn indexed_color(index: u8) -> Rgb {
    debug_assert!(index >= 16, "0..16 应使用主题配色");
    match index {
        16..=231 => {
            const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
            let i = index as usize - 16;
            Rgb::new(
                LEVELS[i / 36],
                LEVELS[(i / 6) % 6],
                LEVELS[i % 6],
            )
        }
        232..=255 => {
            let level = 8 + (index as u16 - 232) * 10;
            Rgb::new(level as u8, level as u8, level as u8)
        }
        _ => Rgb::new(0, 0, 0),
    }
}

#[derive(Clone, Debug)]
pub struct ColorScheme {
    pub light_ui: bool,
    pub background: Rgb,
    pub foreground: Rgb,
    /// 16 ANSI colors; indices 8..15 are the "bright" variants.
    pub colors: [Rgb; 16],
    pub cursor: Rgb,
}

/// 原版 `MainWindow::THEME_ONE`..`THEME_TEN`（菜单里的 10 套内置主题）。
pub const BUILTIN_THEMES: [&str; 10] = [
    "Theme1", "Theme2", "Theme3", "Theme4", "Theme5", "Theme6", "Theme7", "Theme8", "Theme9",
    "Theme10",
];

/// 内置主题菜单文案（原版 `THEME_ONE_NAME`..`THEME_TEN_NAME`，未翻译）。
pub const BUILTIN_THEME_LABELS: [&str; 10] = [
    "Elementary",
    "Empathy",
    "Tomorrow night blue",
    "Bim",
    "Freya",
    "Hybrid",
    "Ocean dark",
    "Deepin",
    "Ura",
    "One light",
];

/// 社区版 `MainWindow::addThemeFromConfig` 动态追加的配色（
/// `QTermWidget::availableColorSchemes()` 排序后过滤掉 Light/Dark/
/// customTheme/Theme1..10；本仓内置的 21 个 `.colorscheme` 中剩下的 9 个）。
pub const DYNAMIC_THEMES: [&str; 9] = [
    "BlackOnRandomLight",
    "BreezeModified",
    "DarkPastels",
    "GreenOnBlack",
    "Linux",
    "Solarized",
    "SolarizedLight",
    "Tango",
    "Ubuntu",
];

/// 内置/动态主题的配色来源。`light_ui` 只对 Light / Theme9 / Theme10 为真：
/// 原版动态主题在 `switchThemeAction` 里不改 DTK 色型，重启后
/// `addThemeMenuItems` 对非 9/10 的内置与动态主题统一 `setPaletteType(Dark)`。
const SOURCES: [(&str, bool, &str); 21] = [
    ("Light", true, include_str!("../assets/color-schemes/Light.colorscheme")),
    ("Dark", false, include_str!("../assets/color-schemes/Dark.colorscheme")),
    ("Theme1", false, include_str!("../assets/color-schemes/Theme1.colorscheme")),
    ("Theme2", false, include_str!("../assets/color-schemes/Theme2.colorscheme")),
    ("Theme3", false, include_str!("../assets/color-schemes/Theme3.colorscheme")),
    ("Theme4", false, include_str!("../assets/color-schemes/Theme4.colorscheme")),
    ("Theme5", false, include_str!("../assets/color-schemes/Theme5.colorscheme")),
    ("Theme6", false, include_str!("../assets/color-schemes/Theme6.colorscheme")),
    ("Theme7", false, include_str!("../assets/color-schemes/Theme7.colorscheme")),
    ("Theme8", false, include_str!("../assets/color-schemes/Theme8.colorscheme")),
    ("Theme9", true, include_str!("../assets/color-schemes/Theme9.colorscheme")),
    ("Theme10", true, include_str!("../assets/color-schemes/Theme10.colorscheme")),
    ("BlackOnRandomLight", false, include_str!("../assets/color-schemes/BlackOnRandomLight.colorscheme")),
    ("BreezeModified", false, include_str!("../assets/color-schemes/BreezeModified.colorscheme")),
    ("DarkPastels", false, include_str!("../assets/color-schemes/DarkPastels.colorscheme")),
    ("GreenOnBlack", false, include_str!("../assets/color-schemes/GreenOnBlack.colorscheme")),
    ("Linux", false, include_str!("../assets/color-schemes/Linux.colorscheme")),
    ("Solarized", false, include_str!("../assets/color-schemes/Solarized.colorscheme")),
    ("SolarizedLight", false, include_str!("../assets/color-schemes/SolarizedLight.colorscheme")),
    ("Tango", false, include_str!("../assets/color-schemes/Tango.colorscheme")),
    ("Ubuntu", false, include_str!("../assets/color-schemes/Ubuntu.colorscheme")),
];

fn parse_rgb(value: &str, fallback: Rgb) -> Rgb {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    if parts.len() < 3 {
        return fallback;
    }
    let parse = |v: &str| v.parse::<u8>().unwrap_or(0);
    Rgb::new(parse(parts[0]), parse(parts[1]), parse(parts[2]))
}

/// Parse a Konsole-style `.colorscheme` file.
fn parse_scheme(source: &str) -> (Rgb, Rgb, [Rgb; 16]) {
    let mut background = Rgb::new(0, 0, 0);
    let mut foreground = Rgb::new(255, 255, 255);
    let mut colors = [Rgb::new(0, 0, 0); 16];
    let mut section = String::new();
    for line in source.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = rest.trim().to_string();
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if !key.trim().eq_ignore_ascii_case("color") {
                continue;
            }
            let rgb = parse_rgb(value.trim(), Rgb::new(0, 0, 0));
            match section.as_str() {
                "Background" => background = rgb,
                "Foreground" => foreground = rgb,
                _ => {
                    // Konsole 配色方案用 [Color0..Color7] 表示常规色、
                    // [ColorNIntense] 表示对应的亮色（ANSI 8..15）。
                    if let Some(rest) = section.strip_prefix("Color") {
                        let (number, intense) = match rest.strip_suffix("Intense") {
                            Some(number) => (number.parse::<usize>().ok(), true),
                            None => (rest.parse::<usize>().ok(), false),
                        };
                        if let Some(number) = number {
                            let index = if intense { number + 8 } else { number };
                            if index < 16 {
                                colors[index] = rgb;
                            }
                        }
                    }
                }
            }
        }
    }
    (background, foreground, colors)
}

fn scheme_by_id(id: &str) -> Option<ColorScheme> {
    for (key, light_ui, source) in SOURCES {
        if key == id {
            let (background, foreground, colors) = parse_scheme(source);
            let cursor = if light_ui { Rgb::new(0, 0, 0) } else { foreground };
            return Some(ColorScheme {
                light_ui,
                background,
                foreground,
                colors,
                cursor,
            });
        }
    }
    None
}

pub fn scheme(id: &str) -> ColorScheme {
    // 未知 id 与原版 QTermWidget 一致退回默认深色。
    scheme_by_id(id).unwrap_or_else(|| scheme("Dark"))
}

/// 原版自定义主题文件：`$XDG_CONFIG_HOME/deepin/deepin-terminal/customTheme.colorscheme`。
pub fn custom_theme_path() -> PathBuf {
    crate::config::config_dir().join("customTheme.colorscheme")
}

/// 自定义主题文件的绝对路径（`expand_theme` 存的就是它，与原版
/// `Settings::m_configCustomThemePath` 一致）。
pub fn custom_theme_path_string() -> String {
    custom_theme_path().to_string_lossy().into_owned()
}

/// 从指定路径读取原版 customTheme.colorscheme（QSettings IniFormat）：
/// `[Background]/[Foreground]/[ColorN]/[ColorNIntense]` 的 `Color=r, g, b`，
/// 标题栏风格在 `[CustomTheme] TitleStyle=Dark|Light`。
pub fn custom_scheme_from(path: &Path) -> Option<ColorScheme> {
    let text = std::fs::read_to_string(path).ok()?;
    let (background, foreground, colors) = parse_scheme(&text);
    // 标题栏风格只认 [CustomTheme] TitleStyle，与原版 themeSetting->value 一致。
    let mut section = String::new();
    let mut light_ui = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = rest.trim().to_string();
            continue;
        }
        if section == "CustomTheme" {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim().eq_ignore_ascii_case("TitleStyle") {
                    light_ui = value.trim().eq_ignore_ascii_case("Light");
                }
            }
        }
    }
    Some(ColorScheme {
        light_ui,
        background,
        foreground,
        colors,
        cursor: foreground,
    })
}

/// 把配色写回原版 customTheme.colorscheme：只更新
/// `[Background]/[Foreground]/[ColorN]/[ColorNIntense]` 的 `Color` 与
/// `[CustomTheme] TitleStyle`，其余键与段落原样保留（原版 QSettings 仍可解析）。
pub fn save_custom_scheme(path: &Path, scheme: &ColorScheme) -> std::io::Result<()> {
    use std::collections::BTreeMap;

    // QSettings 把 QStringList 写成逗号分隔、逗号后带空格。
    let color = |rgb: Rgb| format!("{}, {}, {}", rgb.r, rgb.g, rgb.b);
    let mut sections: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        for (section, entries) in crate::config::parse_ini_sections(&text) {
            sections.insert(section, entries);
        }
    }
    let mut put = |section: &str, key: &str, value: String| {
        let entries = sections.entry(section.to_string()).or_default();
        crate::config::upsert_ini_entry(entries, key, value);
    };
    put("Background", "Color", color(scheme.background));
    put("Foreground", "Color", color(scheme.foreground));
    for index in 0..8 {
        put(&format!("Color{index}"), "Color", color(scheme.colors[index]));
        put(
            &format!("Color{index}Intense"),
            "Color",
            color(scheme.colors[index + 8]),
        );
    }
    put(
        "CustomTheme",
        "TitleStyle",
        if scheme.light_ui { "Light" } else { "Dark" }.to_string(),
    );
    crate::config::write_ini_sections_with(path, &sections, "=")
}

/// 原版 `Settings` 构造里首次运行写入的自定义主题默认值
/// （`settings.cpp:196-260`，含未在对话框里编辑、但供 python 取色的配色）。
pub fn default_custom_scheme() -> ColorScheme {
    let mut colors = [Rgb::new(0, 0, 0); 16];
    // Color0 原版不写，QTermWidget 默认表就是黑色。
    colors[0] = Rgb::new(0, 0, 0);
    colors[1] = Rgb::new(178, 24, 24);
    colors[2] = Rgb::new(24, 178, 24);
    colors[3] = Rgb::new(255, 192, 5);
    colors[4] = Rgb::new(24, 24, 178);
    colors[5] = Rgb::new(236, 0, 72);
    colors[6] = Rgb::new(42, 167, 231);
    colors[7] = Rgb::new(242, 242, 242);
    // Color0Intense 同样不写（默认表黑色）。
    colors[8] = Rgb::new(0, 0, 0);
    colors[9] = Rgb::new(255, 84, 84);
    colors[10] = Rgb::new(133, 153, 0);
    colors[11] = Rgb::new(255, 192, 5);
    colors[12] = Rgb::new(52, 101, 164);
    colors[13] = Rgb::new(236, 0, 72);
    colors[14] = Rgb::new(42, 167, 231);
    colors[15] = Rgb::new(242, 242, 242);
    ColorScheme {
        light_ui: false,
        background: Rgb::new(37, 37, 37),
        foreground: Rgb::new(0, 255, 0),
        colors,
        cursor: Rgb::new(0, 255, 0),
    }
}

/// 首次运行创建 customTheme.colorscheme（原版 `Settings` 构造行为）。
/// 返回是否新建了文件。
pub fn ensure_custom_theme_file() -> std::io::Result<bool> {
    let path = custom_theme_path();
    if path.exists() {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    save_custom_scheme(&path, &default_custom_scheme())?;
    Ok(true)
}

/// 原版主题解析（Settings 构造 + TermWidget::setColorScheme 语义）：
/// - `expand_theme` 为空：`theme` 为 Light 时浅色，其它值（含未配置/损坏）一律深色；
/// - `expand_theme` 是内置/动态主题名：直接使用该配色；
/// - `expand_theme` 是路径（原版选“自定义主题”时存 customTheme.colorscheme 绝对路径）：
///   按 .colorscheme 文件加载，文件缺失/损坏时退回深色。
pub fn resolve(theme: &str, expand_theme: &str) -> ColorScheme {
    let expand = expand_theme.trim();
    let custom = if !expand.is_empty() && scheme_by_id(expand).is_none() {
        custom_scheme_from(Path::new(expand))
    } else {
        None
    };
    resolve_with(theme, expand_theme, custom)
}

pub fn resolve_with(theme: &str, expand_theme: &str, custom: Option<ColorScheme>) -> ColorScheme {
    let expand = expand_theme.trim();
    if expand.is_empty() {
        // 原版 Settings 构造：colorScheme 非 Light 即按 Dark 处理。
        return match theme.trim() {
            "Light" => scheme("Light"),
            _ => scheme("Dark"),
        };
    }
    if let Some(scheme) = scheme_by_id(expand) {
        return scheme;
    }
    custom.unwrap_or_else(|| scheme("Dark"))
}

/// 把内置/动态/自定义主题映射为原版两个设置项：`theme` 只存 Light/Dark，
/// 内置主题与自定义主题写入 `expand_theme`。
pub fn selection(id: &str) -> (&'static str, String) {
    match id {
        "Light" => ("Light", String::new()),
        "Dark" => ("Dark", String::new()),
        other => {
            let light = scheme_by_id(other).map(|s| s.light_ui).unwrap_or(false);
            (if light { "Light" } else { "Dark" }, other.to_string())
        }
    }
}

pub fn color_type(s: &ColorScheme) -> ColorType {
    if s.light_ui {
        ColorType::Light
    } else {
        ColorType::Dark
    }
}

/// UI opacity slider value (20..100) honors the old terminal behavior: the
/// terminal background is blended with the window background.
pub fn terminal_background(s: &ColorScheme, opacity: i32) -> gpui_kit::Hsla {
    let mut hsla = s.background.hsla();
    hsla.a = (opacity.clamp(20, 100) as f32) / 100.0;
    hsla
}

// ---------------------------------------------------------------------------
// 主题菜单
// ---------------------------------------------------------------------------

/// 菜单项对应的主题选择（原版 `QActionGroup` 里的各个动作）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    Light,
    Dark,
    Auto,
    Builtin(usize),
    Dynamic(usize),
    Custom,
}

/// 主题菜单动作 id 的基址，避免与标题栏菜单顶级项下标冲突。
pub const THEME_ACTION_BASE: usize = 1000;

const ACTION_LIGHT: usize = THEME_ACTION_BASE;
const ACTION_DARK: usize = THEME_ACTION_BASE + 1;
const ACTION_AUTO: usize = THEME_ACTION_BASE + 2;
const ACTION_CUSTOM: usize = THEME_ACTION_BASE + 3;
const ACTION_BUILTIN: usize = THEME_ACTION_BASE + 10;
const ACTION_DYNAMIC: usize = THEME_ACTION_BASE + 100;

impl ThemeChoice {
    pub fn action(self) -> usize {
        match self {
            ThemeChoice::Light => ACTION_LIGHT,
            ThemeChoice::Dark => ACTION_DARK,
            ThemeChoice::Auto => ACTION_AUTO,
            ThemeChoice::Custom => ACTION_CUSTOM,
            ThemeChoice::Builtin(index) => ACTION_BUILTIN + index,
            ThemeChoice::Dynamic(index) => ACTION_DYNAMIC + index,
        }
    }

    pub fn from_action(action: usize) -> Option<Self> {
        match action {
            ACTION_LIGHT => Some(ThemeChoice::Light),
            ACTION_DARK => Some(ThemeChoice::Dark),
            ACTION_AUTO => Some(ThemeChoice::Auto),
            ACTION_CUSTOM => Some(ThemeChoice::Custom),
            a if (ACTION_BUILTIN..ACTION_BUILTIN + BUILTIN_THEMES.len()).contains(&a) => {
                Some(ThemeChoice::Builtin(a - ACTION_BUILTIN))
            }
            a if (ACTION_DYNAMIC..ACTION_DYNAMIC + DYNAMIC_THEMES.len()).contains(&a) => {
                Some(ThemeChoice::Dynamic(a - ACTION_DYNAMIC))
            }
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            // 文案来自 DTK `TitleBarMenu` 上下文（dtkwidget_zh_CN.qm）。
            ThemeChoice::Light => crate::t!("浅色"),
            ThemeChoice::Dark => crate::t!("深色"),
            ThemeChoice::Auto => crate::t!("跟随系统"),
            ThemeChoice::Custom => crate::t!("自定义主题"),
            ThemeChoice::Builtin(index) => BUILTIN_THEME_LABELS
                .get(index)
                .copied()
                .unwrap_or("Theme"),
            ThemeChoice::Dynamic(index) => DYNAMIC_THEMES.get(index).copied().unwrap_or("Theme"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeMenuItem {
    pub choice: ThemeChoice,
    pub checked: bool,
    pub separator_before: bool,
}

impl ThemeMenuItem {
    pub fn label(&self) -> &'static str {
        self.choice.label()
    }

    pub fn action(&self) -> usize {
        self.choice.action()
    }
}

/// 按原版 `addThemeMenuItems` 构造主题子菜单：
/// 浅色、深色、跟随系统、分隔线、Theme1..Theme10、动态配色、自定义主题。
/// `expand_theme` 优先于 `theme` 决定勾选；`follow_system` 来自 DTK DConfig。
pub fn menu_items(
    theme: &str,
    expand_theme: &str,
    follow_system: bool,
    custom_path: &str,
) -> Vec<ThemeMenuItem> {
    let expand = expand_theme.trim();
    let checked = if expand.is_empty() {
        Some(if follow_system {
            ThemeChoice::Auto
        } else if theme.trim() == "Light" {
            ThemeChoice::Light
        } else {
            ThemeChoice::Dark
        })
    } else if expand == custom_path {
        Some(ThemeChoice::Custom)
    } else if let Some(index) = BUILTIN_THEMES.iter().position(|id| *id == expand) {
        Some(ThemeChoice::Builtin(index))
    } else {
        DYNAMIC_THEMES
            .iter()
            .position(|id| *id == expand)
            .map(ThemeChoice::Dynamic)
    };

    let mut items = Vec::new();
    let mut push = |choice: ThemeChoice, separator_before: bool| {
        items.push(ThemeMenuItem {
            choice,
            checked: checked == Some(choice),
            separator_before,
        });
    };
    push(ThemeChoice::Light, false);
    push(ThemeChoice::Dark, false);
    push(ThemeChoice::Auto, false);
    for index in 0..BUILTIN_THEMES.len() {
        push(ThemeChoice::Builtin(index), index == 0);
    }
    for index in 0..DYNAMIC_THEMES.len() {
        push(ThemeChoice::Dynamic(index), false);
    }
    push(ThemeChoice::Custom, false);
    items
}

/// 选择提交后要写入 `config.conf` 的 (theme, expand_theme)。
/// 跟随系统取当前系统色型；自定义主题按文件 `TitleStyle` 决定。
pub fn selection_for_choice(
    choice: ThemeChoice,
    custom_path: &str,
    system_light: bool,
) -> (&'static str, String) {
    match choice {
        ThemeChoice::Auto => (if system_light { "Light" } else { "Dark" }, String::new()),
        ThemeChoice::Light => ("Light", String::new()),
        ThemeChoice::Dark => ("Dark", String::new()),
        ThemeChoice::Custom => {
            let light = custom_scheme_from(Path::new(custom_path))
                .map(|scheme| scheme.light_ui)
                .unwrap_or(false);
            (if light { "Light" } else { "Dark" }, custom_path.to_string())
        }
        ThemeChoice::Builtin(index) => BUILTIN_THEMES
            .get(index)
            .map(|id| selection(id))
            .unwrap_or(("Dark", String::new())),
        ThemeChoice::Dynamic(index) => DYNAMIC_THEMES
            .get(index)
            .map(|id| selection(id))
            .unwrap_or(("Dark", String::new())),
    }
}

// ---------------------------------------------------------------------------
// DTK 应用级主题类型（跟随系统 / 浅色 / 深色）
// ---------------------------------------------------------------------------

/// DTK 应用级 DConfig `org.deepin.dtk.preference/themeType`。
/// 原版通过 `DGuiApplicationHelper::setPaletteType` 落盘，`config.conf`
/// 本身无法表达“跟随系统”（`basic.interface.theme` 只存 Light/Dark）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppThemeType {
    FollowSystem,
    Light,
    Dark,
}

impl AppThemeType {
    pub fn dconfig_value(self) -> &'static str {
        match self {
            AppThemeType::FollowSystem => "0",
            AppThemeType::Light => "1",
            AppThemeType::Dark => "2",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().trim_matches('"') {
            "0" => Some(AppThemeType::FollowSystem),
            "1" => Some(AppThemeType::Light),
            "2" => Some(AppThemeType::Dark),
            _ => None,
        }
    }
}

fn dde_config(args: &[&str]) -> Option<String> {
    let output = Command::new("dde-dconfig").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// 终端的 DConfig 应用 id。原版是 `org.deepin.terminal`（`DSGApplication::id()`
/// 由应用管理器给出，不是二进制名）；本项目改名 gpterm 后用
/// `org.velaos.term`，避免与原版共用同一份 DTK 偏好设置。
const APP_ID: &str = "org.velaos.term";
const DTK_PREFERENCE: &str = "org.deepin.dtk.preference";

/// 读取本应用的 DTK 主题类型（`themeType`：0 跟随 / 1 浅色 / 2 深色）。
/// `dde-dconfig` 不可用时返回 `None`，调用方退回 `config.conf` 的语义。
pub fn read_app_theme_type() -> Option<AppThemeType> {
    let text = dde_config(&[
        "get",
        "-a",
        APP_ID,
        "-r",
        DTK_PREFERENCE,
        "-k",
        "themeType",
    ])?;
    AppThemeType::parse(&text)
}

/// 写入 DTK 主题类型（原版 `setPaletteType` 的持久化落点）。
pub fn write_app_theme_type(kind: AppThemeType) -> bool {
    dde_config(&[
        "set",
        "-a",
        APP_ID,
        "-r",
        DTK_PREFERENCE,
        "-k",
        "themeType",
        "-v",
        kind.dconfig_value(),
    ])
    .is_some()
}

/// 系统全局主题（`org.deepin.dde.appearance/Global_Theme`，如 `custom.light`）
/// 是否为浅色。失败返回 `None`。
pub fn detect_system_light() -> Option<bool> {
    let text = dde_config(&[
        "get",
        "-a",
        "org.deepin.dde.appearance",
        "-r",
        "org.deepin.dde.appearance",
        "-k",
        "Global_Theme",
    ])?;
    parse_global_theme(&text)
}

pub fn parse_global_theme(text: &str) -> Option<bool> {
    let lower = text.to_lowercase();
    if lower.contains("light") {
        Some(true)
    } else if lower.contains("dark") {
        Some(false)
    } else {
        None
    }
}

/// 启动时解析出的主题运行态。
#[derive(Clone, Debug)]
pub struct StartupTheme {
    pub scheme: ColorScheme,
    pub follow_system: bool,
    pub system_light: bool,
}

/// 启动主题解析：
/// - 有 DTK DConfig 时以 `themeType` 为准（原版 `checkThemeItem` 读的是
///   `DGuiApplicationHelper::paletteType()`）；
/// - 跟随系统时取 `Global_Theme` 的浅/深；
/// - `dde-dconfig` 不可用时退回 `config.conf`（`theme` 只认 Light/Dark）。
pub fn startup_theme(theme: &str, expand_theme: &str) -> StartupTheme {
    let app_type = read_app_theme_type();
    let system_light = detect_system_light().unwrap_or(false);
    let expand_empty = expand_theme.trim().is_empty();
    let follow_system = app_type == Some(AppThemeType::FollowSystem) && expand_empty;
    let effective = if !expand_empty {
        theme.trim().to_string()
    } else {
        match app_type {
            Some(AppThemeType::FollowSystem) => {
                if system_light { "Light" } else { "Dark" }.to_string()
            }
            Some(AppThemeType::Light) => "Light".to_string(),
            Some(AppThemeType::Dark) => "Dark".to_string(),
            None => theme.trim().to_string(),
        }
    };
    let scheme = resolve(&effective, expand_theme);
    StartupTheme {
        scheme,
        follow_system,
        system_light,
    }
}

// ---------------------------------------------------------------------------
// 自定义主题编辑草稿
// ---------------------------------------------------------------------------

/// 自定义主题对话框里可编辑的四个颜色（原版 `CustomThemeSettingDialog`：
/// 前景色、背景色、PS1=Color2Intense、PS2=Color4Intense）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomColor {
    Foreground,
    Background,
    Ps1,
    Ps2,
}

/// 对话框编辑态。`scheme` 保留文件里的其他 12 个颜色，确认时原样写回。
#[derive(Clone, Debug)]
pub struct CustomThemeDraft {
    pub scheme: ColorScheme,
}

impl CustomThemeDraft {
    pub fn load(path: &Path) -> Self {
        Self::from_scheme(custom_scheme_from(path).unwrap_or_else(default_custom_scheme))
    }

    pub fn from_scheme(scheme: ColorScheme) -> Self {
        Self { scheme }
    }

    pub fn color(&self, target: CustomColor) -> Rgb {
        match target {
            CustomColor::Foreground => self.scheme.foreground,
            CustomColor::Background => self.scheme.background,
            CustomColor::Ps1 => self.scheme.colors[10],
            CustomColor::Ps2 => self.scheme.colors[12],
        }
    }

    pub fn set_color(&mut self, target: CustomColor, rgb: Rgb) {
        match target {
            CustomColor::Foreground => {
                self.scheme.foreground = rgb;
                self.scheme.cursor = rgb;
            }
            CustomColor::Background => self.scheme.background = rgb,
            CustomColor::Ps1 => self.scheme.colors[10] = rgb,
            CustomColor::Ps2 => self.scheme.colors[12] = rgb,
        }
    }

    pub fn light_ui(&self) -> bool {
        self.scheme.light_ui
    }

    pub fn set_light_ui(&mut self, light: bool) {
        self.scheme.light_ui = light;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 终端背景 alpha 跟随（已按窗口特效门控的）不透明度，并钳制 20..100。
    #[test]
    fn terminal_background_alpha_tracks_opacity() {
        let scheme = resolve("Dark", "");
        assert!((terminal_background(&scheme, 100).a - 1.0).abs() < 1e-6);
        assert!((terminal_background(&scheme, 60).a - 0.6).abs() < 1e-6);
        assert!((terminal_background(&scheme, 0).a - 0.2).abs() < 1e-6);
        assert!((terminal_background(&scheme, 130).a - 1.0).abs() < 1e-6);
    }

    /// 256 色的标准色立方与灰阶（xterm 公式）。
    #[test]
    fn indexed_colors_use_xterm_cube_and_grayscale() {
        assert_eq!(indexed_color(16), Rgb::new(0, 0, 0));
        assert_eq!(indexed_color(196), Rgb::new(255, 0, 0));
        assert_eq!(indexed_color(46), Rgb::new(0, 255, 0));
        assert_eq!(indexed_color(21), Rgb::new(0, 0, 255));
        assert_eq!(indexed_color(231), Rgb::new(255, 255, 255));
        assert_eq!(indexed_color(232), Rgb::new(8, 8, 8));
        assert_eq!(indexed_color(255), Rgb::new(238, 238, 238));
        // 灰阶严格递增，且与色立方末端（231=白）不混淆。
        assert!(indexed_color(233).r > indexed_color(232).r);
        assert_eq!(indexed_color(244), Rgb::new(128, 128, 128));
    }

    #[test]
    fn menu_items_follow_original_order_and_checks() {
        let custom = "/tmp/customTheme.colorscheme";
        let items = menu_items("Dark", "", false, custom);
        assert_eq!(items.len(), 3 + 10 + DYNAMIC_THEMES.len() + 1);
        assert_eq!(items[0].choice, ThemeChoice::Light);
        assert_eq!(items[1].choice, ThemeChoice::Dark);
        assert_eq!(items[2].choice, ThemeChoice::Auto);
        assert!(items[1].checked);
        // 分隔线在 Theme1 前（浅色/深色/跟随系统之后）。
        assert!(items[3].separator_before);
        assert_eq!(items[3].choice, ThemeChoice::Builtin(0));
        assert_eq!(items[3].label(), "Elementary");
        assert_eq!(items.last().unwrap().choice, ThemeChoice::Custom);
        assert_eq!(items.last().unwrap().label(), "自定义主题");

        let auto = menu_items("Light", "", true, custom);
        assert!(auto[2].checked);
        assert!(!auto[0].checked);

        let builtin = menu_items("Dark", "Theme4", false, custom);
        assert!(builtin[3 + 3].checked, "Theme4 应勾选");
        let light_builtin = menu_items("Light", "Theme9", false, custom);
        assert!(light_builtin[3 + 8].checked, "Theme9 应勾选");

        let dynamic = menu_items("Dark", "Solarized", false, custom);
        let solarized = dynamic
            .iter()
            .find(|item| item.choice == ThemeChoice::Dynamic(5))
            .unwrap();
        assert!(solarized.checked);
        assert_eq!(solarized.label(), "Solarized");

        let custom_items = menu_items("Dark", custom, false, custom);
        assert!(custom_items.last().unwrap().checked);
        // expand 为空且非跟随系统时，theme 只认 Light，其余按深色勾选。
        let odd = menu_items("Linux", "", false, custom);
        assert!(odd[1].checked);
    }

    #[test]
    fn menu_action_ids_roundtrip() {
        for choice in [
            ThemeChoice::Light,
            ThemeChoice::Dark,
            ThemeChoice::Auto,
            ThemeChoice::Custom,
            ThemeChoice::Builtin(0),
            ThemeChoice::Builtin(9),
            ThemeChoice::Dynamic(0),
            ThemeChoice::Dynamic(DYNAMIC_THEMES.len() - 1),
        ] {
            assert_eq!(ThemeChoice::from_action(choice.action()), Some(choice));
        }
        assert_eq!(ThemeChoice::from_action(0), None);
        assert_eq!(ThemeChoice::from_action(999), None);
        assert_eq!(ThemeChoice::from_action(1200), None);
    }

    #[test]
    fn selection_for_choice_maps_settings_pairs() {
        let custom = "/tmp/customTheme.colorscheme";
        assert_eq!(
            selection_for_choice(ThemeChoice::Light, custom, false),
            ("Light", String::new())
        );
        assert_eq!(
            selection_for_choice(ThemeChoice::Auto, custom, true),
            ("Light", String::new())
        );
        assert_eq!(
            selection_for_choice(ThemeChoice::Auto, custom, false),
            ("Dark", String::new())
        );
        assert_eq!(
            selection_for_choice(ThemeChoice::Builtin(3), custom, false),
            ("Dark", "Theme4".to_string())
        );
        assert_eq!(
            selection_for_choice(ThemeChoice::Builtin(8), custom, false),
            ("Light", "Theme9".to_string())
        );
        assert_eq!(
            selection_for_choice(ThemeChoice::Dynamic(4), custom, false),
            ("Dark", "Linux".to_string())
        );
    }

    #[test]
    fn app_theme_type_and_global_theme_parsing() {
        assert_eq!(AppThemeType::parse("\"0\""), Some(AppThemeType::FollowSystem));
        assert_eq!(AppThemeType::parse("\"1\""), Some(AppThemeType::Light));
        assert_eq!(AppThemeType::parse("\"2\""), Some(AppThemeType::Dark));
        assert_eq!(AppThemeType::parse("value error key"), None);
        assert_eq!(parse_global_theme("\"custom.light\""), Some(true));
        assert_eq!(parse_global_theme("\"custom.dark\""), Some(false));
        assert_eq!(parse_global_theme("\"nirvana\""), None);
    }

    #[test]
    fn custom_theme_defaults_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "dt-theme-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("customTheme.colorscheme");
        if path.exists() {
            std::fs::remove_file(&path).unwrap();
        }
        save_custom_scheme(&path, &default_custom_scheme()).unwrap();
        let loaded = custom_scheme_from(&path).unwrap();
        assert!(!loaded.light_ui);
        assert_eq!(loaded.background, Rgb::new(37, 37, 37));
        assert_eq!(loaded.foreground, Rgb::new(0, 255, 0));
        assert_eq!(loaded.colors[1], Rgb::new(178, 24, 24));
        assert_eq!(loaded.colors[10], Rgb::new(133, 153, 0));
        assert_eq!(loaded.colors[12], Rgb::new(52, 101, 164));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[CustomTheme]"));
        assert!(text.contains("TitleStyle=Dark"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn custom_draft_edits_only_the_four_dialog_colors() {
        let mut draft = CustomThemeDraft::from_scheme(default_custom_scheme());
        let before = draft.scheme.clone();
        draft.set_color(CustomColor::Foreground, Rgb::new(1, 2, 3));
        draft.set_color(CustomColor::Background, Rgb::new(4, 5, 6));
        draft.set_color(CustomColor::Ps1, Rgb::new(7, 8, 9));
        draft.set_color(CustomColor::Ps2, Rgb::new(10, 11, 12));
        assert_eq!(draft.color(CustomColor::Foreground), Rgb::new(1, 2, 3));
        assert_eq!(draft.color(CustomColor::Background), Rgb::new(4, 5, 6));
        assert_eq!(draft.color(CustomColor::Ps1), Rgb::new(7, 8, 9));
        assert_eq!(draft.color(CustomColor::Ps2), Rgb::new(10, 11, 12));
        // PS1/PS2 落到 Color2Intense/Color4Intense，其他 ANSI 色不变。
        assert_eq!(draft.scheme.colors[10], Rgb::new(7, 8, 9));
        assert_eq!(draft.scheme.colors[12], Rgb::new(10, 11, 12));
        for index in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 13, 14, 15] {
            assert_eq!(draft.scheme.colors[index], before.colors[index]);
        }
        draft.set_light_ui(true);
        assert!(draft.light_ui());
    }

    /// 全部内置/动态主题 id 都能解析（防止资产/id 表漏项）。
    #[test]
    fn every_menu_theme_resolves() {
        for id in BUILTIN_THEMES.iter().chain(DYNAMIC_THEMES.iter()) {
            let scheme = scheme(id);
            assert!(
                SOURCES.iter().any(|(key, _, _)| key == id),
                "{id} 未内置"
            );
            // 至少有一个非零色，避免解析失败静默退回全黑。
            assert!(
                scheme.background != Rgb::new(0, 0, 0)
                    || scheme.foreground != Rgb::new(0, 0, 0),
                "{id} 解析结果为空"
            );
        }
        assert!(scheme_by_id("Dark").unwrap().background != scheme_by_id("Light").unwrap().background);
    }
}
