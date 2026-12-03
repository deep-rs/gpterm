// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 终端字体规则：原版 6.5.22 的 pointSize 字号、单元格像素度量与等宽字体列表。
//!
//! 对照原版：
//! - `default-config.json`：`basic.interface.font` 默认 `Noto Sans Mono`，
//!   `basic.interface.font_size` 默认 11、范围 5..50；
//!   `settings.cpp` 在默认字体不可用时换成系统 fixed 字体。
//! - `QFont::setPointSize` 按逻辑 DPI 折算像素：`qRound(point * 96 / 72)`。
//! - `TerminalDisplay::fontChange`：`_fontHeight = fm.height() + _lineSpacing`
//!   （`_lineSpacing` 固定 0，即 ascent+descent+leading）；列宽取 REPCHAR
//!   平均 advance 后四舍五入。
//! - `Settings::createFontComBoBoxHandle`：字体下拉只列系统等宽字体。
//!
//! 说明：GPUI 的 `TextSystem` 只暴露 ascent/descent，没有 leading；等宽字体
//! 的 leading 通常为 0，这里按 ascent+descent 作为行高。

use gpui_kit::{Font, WindowTextSystem, font, px};

/// 原版 `default-config.json` 的默认字体族。
pub const DEFAULT_FONT_FAMILY: &str = "Noto Sans Mono";
/// 原版 `default-config.json` 的默认字号。
pub const DEFAULT_FONT_SIZE: i32 = 11;
/// 原版 `basic.interface.font_size` 的 min。
pub const MIN_FONT_SIZE: i32 = 5;
/// 原版 `basic.interface.font_size` 的 max。
pub const MAX_FONT_SIZE: i32 = 50;

/// 原版 `TerminalDisplay.cpp:85` 的 REPCHAR。第二段原版就拼作
/// `abcdefgjijklmnopqrstuvwxyz`（缺 h、多一个 j），这里保持原样，
/// 让非等宽字体的平均列宽与原版一致。
pub const REPCHAR: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefgjijklmnopqrstuvwxyz0123456789./+@";

/// 原版 `settings.cpp` 字体下拉在 DBus 不可用时使用的等宽字体名；
/// 另含 `FontFilter::compareWhiteList` 的固定白名单。
const KNOWN_MONOSPACE_FONTS: &[&str] = &[
    "Courier 10 Pitch",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Monospace",
    "Noto Mono",
    "Noto Sans Mono",
    "Noto Sans Mono CJK JP",
    "Noto Sans Mono CJK KR",
    "Noto Sans Mono CJK SC",
    "Noto Sans Mono CJK TC",
    "Unifont",
];

/// 默认字体不可用时的回退顺序：原版取系统 fixed 字体（fontconfig 的
/// `monospace` 匹配，本机通常是 Noto Mono）。
const DEFAULT_FALLBACK_FONTS: &[&str] = &[
    "Noto Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Courier 10 Pitch",
];

/// 字号限制在原版 spinbutton 的 5..50。
pub fn clamp_font_size(size: i32) -> i32 {
    size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
}

/// Qt 以 96 DPI 把 pointSize 折成像素：`qRound(point * 96 / 72)`。
/// GPUI 的 font_size 就是 em 像素，所以先折算再交给文本系统。
pub fn point_size_to_px(point_size: i32) -> f32 {
    (clamp_font_size(point_size) as f32 * 96.0 / 72.0).round()
}

/// 系统可用字体中挑默认字体：`Noto Sans Mono` 不可用时按原版规则回退
/// 到系统 fixed 字体（这里用已知等宽字体顺序近似 fontconfig 的 monospace）。
pub fn default_family(available: &[String]) -> String {
    if available.iter().any(|name| name == DEFAULT_FONT_FAMILY) {
        return DEFAULT_FONT_FAMILY.to_string();
    }
    for candidate in DEFAULT_FALLBACK_FONTS {
        if available.iter().any(|name| name == candidate) {
            return (*candidate).to_string();
        }
    }
    DEFAULT_FONT_FAMILY.to_string()
}

/// 设置对话框的字体候选：原版只列系统等宽字体。已知白名单里的族直接收录
/// （对齐原版 DBus 列表，CJK 等宽字体可能测不出 ASCII advance 一致），其余
/// 族用 [`is_fixed_pitch`] 实测。
///
/// `current` 总会保留在列表里，避免用户配置的字体不在检测结果中时下拉为空。
pub fn monospace_families(
    available: &[String],
    current: &str,
    is_fixed: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut families: Vec<String> = Vec::new();
    for family in available {
        if families
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(family))
        {
            continue;
        }
        if KNOWN_MONOSPACE_FONTS
            .iter()
            .any(|known| known.eq_ignore_ascii_case(family))
            || is_fixed(family)
        {
            families.push(family.clone());
        }
    }
    if !current.trim().is_empty()
        && !families
            .iter()
            .any(|family| family.eq_ignore_ascii_case(current))
    {
        families.push(current.to_string());
    }
    families.sort_by_key(|family| family.to_lowercase());
    families
}

/// 原版 `FontFilter::compareWhiteList` 的判定：REPCHAR 里每个字符的
/// advance 都相同才算等宽（按整数像素比较）。缺字形的族按非等宽处理。
pub fn is_fixed_pitch(text_system: &WindowTextSystem, family: &str) -> bool {
    let font_id = text_system.resolve_font(&font(family.to_string()));
    let size = px(16.0);
    let mut expected = None;
    for ch in REPCHAR.chars() {
        let Ok(advance) = text_system.advance(font_id, size, ch) else {
            return false;
        };
        match expected {
            None => expected = Some(advance.width),
            Some(width) if width != advance.width => return false,
            _ => {}
        }
    }
    expected.is_some()
}

/// 单元格度量（逻辑像素，已按原版四舍五入）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellMetrics {
    /// GPUI 渲染用的 em 像素（未取整）。
    pub font_px: f32,
    /// 列宽：REPCHAR 平均 advance 四舍五入。
    pub cell_width: f32,
    /// 行高：ascent+descent（对应 `QFontMetrics::height()`）四舍五入。
    pub line_height: f32,
}

/// 按原版 `TerminalDisplay::fontChange` 计算单元格度量。
pub fn measure_cell(
    text_system: &WindowTextSystem,
    face: &Font,
    point_size: i32,
) -> CellMetrics {
    let font_px = point_size_to_px(point_size);
    let font_id = text_system.resolve_font(face);
    let size = px(font_px);
    let ascent = text_system.ascent(font_id, size).as_f32();
    // 后端（cosmic-text/swash）把 descent 报成带符号值，这里取绝对值：
    // Qt 的 `QFontMetrics::descent()` 是基线以下的像素高度，正数。
    let descent = text_system.descent(font_id, size).as_f32().abs();
    let line_height = (ascent + descent).round().max(1.0);

    let mut total = 0.0f64;
    let mut count = 0usize;
    for ch in REPCHAR.chars() {
        if let Ok(advance) = text_system.advance(font_id, size, ch) {
            total += advance.width.as_f32() as f64;
            count += 1;
        }
    }
    let cell_width = if count > 0 {
        (total / count as f64).round() as f32
    } else {
        font_px * 0.62
    };
    CellMetrics {
        font_px,
        cell_width: cell_width.max(1.0),
        line_height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_size_matches_qt_96dpi_rounding() {
        // qRound(point * 96 / 72)
        assert_eq!(point_size_to_px(5), 7.0);
        assert_eq!(point_size_to_px(11), 15.0);
        assert_eq!(point_size_to_px(12), 16.0);
        assert_eq!(point_size_to_px(50), 67.0);
    }

    #[test]
    fn font_size_is_clamped_to_original_range() {
        assert_eq!(clamp_font_size(0), 5);
        assert_eq!(clamp_font_size(4), 5);
        assert_eq!(clamp_font_size(11), 11);
        assert_eq!(clamp_font_size(51), 50);
        assert_eq!(point_size_to_px(-10), 7.0);
        assert_eq!(point_size_to_px(100), 67.0);
    }

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn default_family_prefers_noto_sans_mono_then_fixed_fonts() {
        assert_eq!(
            default_family(&names(&["Noto Sans Mono", "Noto Mono"])),
            "Noto Sans Mono"
        );
        assert_eq!(
            default_family(&names(&["DejaVu Sans", "Noto Mono"])),
            "Noto Mono"
        );
        assert_eq!(
            default_family(&names(&["DejaVu Sans Mono", "Noto Mono"])),
            "Noto Mono"
        );
        assert_eq!(
            default_family(&names(&["DejaVu Sans Mono"])),
            "DejaVu Sans Mono"
        );
        // 没有任何已知等宽字体时保留原版默认值，交给字体系统回退。
        assert_eq!(default_family(&names(&["DejaVu Sans"])), "Noto Sans Mono");
    }

    #[test]
    fn monospace_families_keeps_known_names_and_measured_widths() {
        let available = names(&[
            "DejaVu Sans",       // 非等宽，不在白名单
            "DejaVu Sans Mono",  // 已知白名单
            "Fira Code",         // 实测等宽
            "Noto Sans Mono CJK SC", // 已知白名单
        ]);
        let families = monospace_families(&available, "Fira Code", |family| {
            family != "DejaVu Sans"
        });
        assert_eq!(
            families,
            names(&[
                "DejaVu Sans Mono",
                "Fira Code",
                "Noto Sans Mono CJK SC",
            ])
        );
    }

    #[test]
    fn monospace_families_always_contains_current_font() {
        let available = names(&["DejaVu Sans Mono"]);
        let families = monospace_families(&available, "Some Custom Mono", |_| false);
        assert_eq!(
            families,
            names(&["DejaVu Sans Mono", "Some Custom Mono"])
        );
    }

    #[test]
    fn monospace_families_sorts_case_insensitively_without_duplicates() {
        let available = names(&["zeta mono", "Alpha Mono", "alpha mono"]);
        let families = monospace_families(&available, "zeta mono", |_| true);
        assert_eq!(families, names(&["Alpha Mono", "zeta mono"]));
    }

    #[test]
    fn repchar_matches_original_source() {
        // 原版 TerminalDisplay.cpp:85-87（含原版的拼写）。
        assert_eq!(REPCHAR.len(), 66);
        assert!(REPCHAR.contains("abcdefgjijklmnopqrstuvwxyz"));
        assert!(!REPCHAR.contains('h'));
    }
}
