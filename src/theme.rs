// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Terminal color schemes, ported from the Qt implementation's `.colorscheme`
//! files. Those files are embedded at build time so the Rust binary has no
//! runtime dependency on the C++ source tree.

use dtk_gpui::theme::ColorType;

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

#[derive(Clone, Debug)]
pub struct ColorScheme {
    pub light_ui: bool,
    pub background: Rgb,
    pub foreground: Rgb,
    /// 16 ANSI colors; indices 8..15 are the "bright" variants.
    pub colors: [Rgb; 16],
    pub cursor: Rgb,
}

/// The menu order from MainWindow::addThemeMenuItems.
pub const THEMES: [&str; 15] = [
    "Light",
    "Dark",
    "Theme1",
    "Theme2",
    "Theme3",
    "Theme4",
    "Theme5",
    "Theme6",
    "Theme7",
    "Theme8",
    "Theme9",
    "Theme10",
    "Linux",
    "Solarized",
    "SolarizedLight",
];

pub const THEME_LABELS: [&str; 15] = [
    "浅色",
    "深色",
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
    "Linux",
    "Solarized",
    "Solarized Light",
];

const SOURCES: [(&str, &str, bool, &str); 15] = [
    ("Light", "浅色", true, include_str!("../assets/color-schemes/Light.colorscheme")),
    ("Dark", "深色", false, include_str!("../assets/color-schemes/Dark.colorscheme")),
    ("Theme1", "Elementary", false, include_str!("../assets/color-schemes/Theme1.colorscheme")),
    ("Theme2", "Empathy", false, include_str!("../assets/color-schemes/Theme2.colorscheme")),
    ("Theme3", "Tomorrow night blue", false, include_str!("../assets/color-schemes/Theme3.colorscheme")),
    ("Theme4", "Bim", false, include_str!("../assets/color-schemes/Theme4.colorscheme")),
    ("Theme5", "Freya", false, include_str!("../assets/color-schemes/Theme5.colorscheme")),
    ("Theme6", "Hybrid", false, include_str!("../assets/color-schemes/Theme6.colorscheme")),
    ("Theme7", "Ocean dark", false, include_str!("../assets/color-schemes/Theme7.colorscheme")),
    ("Theme8", "Deepin", false, include_str!("../assets/color-schemes/Theme8.colorscheme")),
    ("Theme9", "Ura", true, include_str!("../assets/color-schemes/Theme9.colorscheme")),
    ("Theme10", "One light", true, include_str!("../assets/color-schemes/Theme10.colorscheme")),
    ("Linux", "Linux", false, include_str!("../assets/color-schemes/Linux.colorscheme")),
    ("Solarized", "Solarized", false, include_str!("../assets/color-schemes/Solarized.colorscheme")),
    ("SolarizedLight", "Solarized Light", true, include_str!("../assets/color-schemes/SolarizedLight.colorscheme")),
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
    for (key, _label, light_ui, source) in SOURCES {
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
#[allow(dead_code)] // M5 自定义主题编辑对话框使用
pub fn custom_theme_path() -> std::path::PathBuf {
    crate::config::config_dir().join("customTheme.colorscheme")
}

/// 从指定路径读取原版 customTheme.colorscheme（QSettings IniFormat）：
/// `[Background]/[Foreground]/[ColorN]/[ColorNIntense]` 的 `Color=r, g, b`，
/// 标题栏风格在 `[CustomTheme] TitleStyle=Dark|Light`。
pub fn custom_scheme_from(path: &std::path::Path) -> Option<ColorScheme> {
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
#[allow(dead_code)] // M5 自定义主题编辑对话框使用
pub fn save_custom_scheme(path: &std::path::Path, scheme: &ColorScheme) -> std::io::Result<()> {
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

/// 原版主题解析（Settings 构造 + TermWidget::setColorScheme 语义）：
/// - `expand_theme` 为空：`theme` 为 Light 时浅色，其它值（含未配置/损坏）一律深色；
/// - `expand_theme` 是内置主题名：直接使用该内置主题；
/// - `expand_theme` 是路径（原版选“自定义主题”时存 customTheme.colorscheme 绝对路径）：
///   按 .colorscheme 文件加载，文件缺失/损坏时退回深色。
pub fn resolve(theme: &str, expand_theme: &str) -> ColorScheme {
    let expand = expand_theme.trim();
    let custom = if !expand.is_empty() && scheme_by_id(expand).is_none() {
        custom_scheme_from(std::path::Path::new(expand))
    } else {
        None
    };
    resolve_with(theme, expand_theme, custom)
}

pub fn resolve_with(
    theme: &str,
    expand_theme: &str,
    custom: Option<ColorScheme>,
) -> ColorScheme {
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

/// 把主题菜单项映射为原版两个设置项：`theme`（标题栏/DTK 调色板）只存
/// Light/Dark，内置主题与自定义主题写入 `expand_theme`。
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
}
