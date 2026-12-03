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
        gpui_kit::hsla(
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            1.0,
        )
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
    pub id: &'static str,
    pub label: &'static str,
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
                    if let Some(index) = section.strip_prefix("Color").and_then(|s| s.parse::<usize>().ok()) {
                        if index < 16 {
                            colors[index] = rgb;
                        }
                    }
                }
            }
        }
    }
    (background, foreground, colors)
}

pub fn scheme(id: &str) -> ColorScheme {
    for (key, label, light_ui, source) in SOURCES {
        if key == id {
            let (background, foreground, colors) = parse_scheme(source);
            let cursor = if light_ui { Rgb::new(0, 0, 0) } else { foreground };
            return ColorScheme {
                id: key,
                label,
                light_ui,
                background,
                foreground,
                colors,
                cursor,
            };
        }
    }
    scheme("Light")
}

/// Custom theme file written by the settings dialog.
pub fn custom_scheme() -> Option<ColorScheme> {
    let path = crate::config::config_dir().join("custom-theme.conf");
    let text = std::fs::read_to_string(path).ok()?;
    let (background, foreground, colors) = parse_scheme(&text);
    let light_ui = text
        .lines()
        .find(|l| l.trim_start().to_ascii_lowercase().starts_with("titlestyle="))
        .map(|l| l.split_once('=').unwrap().1.trim().eq_ignore_ascii_case("light"))
        .unwrap_or(false);
    Some(ColorScheme {
        id: "Custom Theme",
        label: "自定义主题",
        light_ui,
        background,
        foreground,
        colors,
        cursor: foreground,
    })
}

pub fn resolve(theme: &str, expand_theme: &str) -> ColorScheme {
    if expand_theme == "Custom Theme" {
        if let Some(s) = custom_scheme() {
            return s;
        }
    }
    if !expand_theme.is_empty() && THEMES.contains(&expand_theme) {
        return scheme(expand_theme);
    }
    scheme(theme)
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
