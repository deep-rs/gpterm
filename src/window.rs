// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 窗口模式与几何持久化规则（原版 `mainwindow.cpp` 的
//! `getConfigWindowState` / `NormalWindow::initWindowAttribute` /
//! `NormalWindow::saveWindowSize` / `MainWindow::halfScreenSize`）。
//!
//! 纯计算放在这里，窗口构建与落盘分别由 `main.rs` / `app.rs` 调用，
//! 这样半屏尺寸与保存过滤条件可以脱离 GPUI 单测。

/// 启动窗口模式。原版内部值：`window_normal|window_maximum|fullscreen|
/// split_screen`；命令行 `-m` 用 `normal|maximum|fullscreen|splitscreen`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowMode {
    Normal,
    Maximum,
    Fullscreen,
    SplitScreen,
}

impl WindowMode {
    /// 设置项 `advanced.window.use_on_starting` 的默认值。
    pub(crate) const SETTING_DEFAULT: &'static str = "window_normal";

    /// 设置值 → 模式。原版 `initWindowAttribute` 的 else 分支按普通窗口处理，
    /// 因此未知值（含损坏的配置）一律回退 normal。
    pub(crate) fn from_setting(value: &str) -> Self {
        match value {
            "window_maximum" => Self::Maximum,
            "fullscreen" => Self::Fullscreen,
            "split_screen" => Self::SplitScreen,
            _ => Self::Normal,
        }
    }

    /// 原版 `optWindowState` 的合法值；非法值由调用方打印 help 后退出。
    pub(crate) fn from_cli(value: &str) -> Option<Self> {
        match value {
            "normal" => Some(Self::Normal),
            "maximum" => Some(Self::Maximum),
            "fullscreen" => Some(Self::Fullscreen),
            "splitscreen" => Some(Self::SplitScreen),
            _ => None,
        }
    }

    /// 命令行优先于设置项（原版 `getConfigWindowState`）。
    pub(crate) fn resolve(cli: Option<&str>, setting: &str) -> Self {
        cli.and_then(Self::from_cli)
            .unwrap_or_else(|| Self::from_setting(setting))
    }

    /// 原版 `setWindowRadius(0)`：半屏启动的窗口不裁圆角。
    pub(crate) fn is_split_screen(self) -> bool {
        matches!(self, Self::SplitScreen)
    }

    /// 原版 `m_IfUseLastSize`：只有普通模式启动的窗口才把尺寸写回
    /// `wininfo-config.conf`；maximum/fullscreen/splitscreen 启动的窗口关闭时
    /// 不落盘（避免把撑满/半屏尺寸当成下次启动的普通尺寸）。
    pub(crate) fn persists_geometry(self) -> bool {
        matches!(self, Self::Normal)
    }
}

/// 原版 `MainWindow::halfScreenSize()`。`available_*` 是屏幕可用区域
/// （`QScreen::availableGeometry`，不含任务栏）。整数除法后再减偏移：
/// 有合成器 `(w / 2, h - 1)`，无合成器 `(w / 2 - 2, h - 3)`。
pub(crate) fn half_screen_size(
    available_width: f64,
    available_height: f64,
    composite: bool,
) -> (f64, f64) {
    let width = available_width.floor();
    let height = available_height.floor();
    let half_width = (width * 0.5).floor();
    if composite {
        (half_width, height - 1.0)
    } else {
        (half_width - 2.0, height - 3.0)
    }
}

/// 原版 `saveWindowSize()` 的过滤：窗口恰好是半屏大小（或高度 +1，拖动到
/// 半屏时触发）时不记录，否则“半屏启动 → 最大化 → 关闭”后无法正常还原。
pub(crate) fn is_half_screen_size(width: f64, height: f64, half: (f64, f64)) -> bool {
    let size = (width.round(), height.round());
    let half = (half.0.round(), half.1.round());
    size == half || size == (half.0, half.1 + 1.0)
}

#[cfg(test)]
mod window_mode_tests {
    use super::{WindowMode, half_screen_size, is_half_screen_size};

    #[test]
    fn cli_mode_values_match_original() {
        assert_eq!(WindowMode::from_cli("normal"), Some(WindowMode::Normal));
        assert_eq!(WindowMode::from_cli("maximum"), Some(WindowMode::Maximum));
        assert_eq!(
            WindowMode::from_cli("fullscreen"),
            Some(WindowMode::Fullscreen)
        );
        assert_eq!(
            WindowMode::from_cli("splitscreen"),
            Some(WindowMode::SplitScreen)
        );
        assert_eq!(WindowMode::from_cli("window_maximum"), None);
        assert_eq!(WindowMode::from_cli(""), None);
    }

    #[test]
    fn cli_overrides_setting_and_unknown_setting_is_normal() {
        assert_eq!(
            WindowMode::resolve(Some("maximum"), "split_screen"),
            WindowMode::Maximum
        );
        assert_eq!(
            WindowMode::resolve(None, "split_screen"),
            WindowMode::SplitScreen
        );
        assert_eq!(WindowMode::resolve(None, "bogus"), WindowMode::Normal);
        assert_eq!(
            WindowMode::resolve(None, WindowMode::SETTING_DEFAULT),
            WindowMode::Normal
        );
    }

    #[test]
    fn only_normal_start_persists_geometry() {
        assert!(WindowMode::Normal.persists_geometry());
        assert!(!WindowMode::Maximum.persists_geometry());
        assert!(!WindowMode::Fullscreen.persists_geometry());
        assert!(!WindowMode::SplitScreen.persists_geometry());
    }

    #[test]
    fn half_screen_size_matches_original_offsets() {
        // 1920x1080 可用区域：有合成器 (960, 1079)，无合成器 (958, 1077)。
        assert_eq!(half_screen_size(1920.0, 1080.0, true), (960.0, 1079.0));
        assert_eq!(half_screen_size(1920.0, 1080.0, false), (958.0, 1077.0));
        // 奇数宽度按 C++ 整数除法向下取整。
        assert_eq!(half_screen_size(1365.0, 768.0, true), (682.0, 767.0));
    }

    #[test]
    fn half_screen_size_is_not_persisted() {
        let half = half_screen_size(1920.0, 1080.0, true);
        assert!(is_half_screen_size(960.0, 1079.0, half));
        // 拖动到半屏时高度会多 1px（原版 `halfScreenSize() + QSize(0, 1)`）。
        assert!(is_half_screen_size(960.0, 1080.0, half));
        assert!(!is_half_screen_size(961.0, 1079.0, half));
        assert!(!is_half_screen_size(960.0, 1078.0, half));
    }
}
