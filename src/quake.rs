// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 雷神（Quake）窗口的几何、单例状态与 X11 置顶（对齐原版
//! `WindowsManager::runQuakeWindow` / `QuakeWindow`）。
//!
//! 原版行为：
//! - 进程内只有一个 `QuakeWindow`；首次 `-q` 创建，再次 `-q`（Alt+F2 由系统
//!   快捷键再次启动本程序并经 DBus 转发）切换显隐；
//! - 宽度固定为位于 (0,0) 的屏幕宽度，位置 (0,0)；
//! - 高度读 `wininfo-config.conf [General] quake_window_height`，缺省屏高 1/3，
//!   最小 `(WINDOW_MIN_HEIGHT - 50) / 2 + 60`，最大屏高 2/3；
//! - 置顶、方角、无系统标题栏、禁止移动、`auto_hide_raytheon_window` 开启时
//!   失焦自动隐藏。

use gpui_kit::{
    AnyWindowHandle, App, Bounds, Global, Pixels, Window, WindowBounds, WindowOptions, point, px,
    size,
};

use std::time::Duration;

use crate::config::{Settings, WindowState};

/// 原版 `WIN_TITLE_BAR_HEIGHT`（雷神最小高度公式里的 50）。
const QUAKE_TITLEBAR_HEIGHT: f32 = 50.0;
/// 原版 `WINDOW_MIN_HEIGHT`（`src/common/utils.h`，与 main.rs 一致）。
const WINDOW_MIN_HEIGHT: f32 = 300.0;

/// 雷神窗口单例状态（应用级全局）。
#[derive(Default)]
pub struct QuakeState {
    pub handle: Option<AnyWindowHandle>,
    /// 本移植用最小化近似原版 `hide()`；记录逻辑上的显隐状态。
    pub hidden: bool,
}

impl Global for QuakeState {}

pub fn init(cx: &mut App) {
    cx.set_global(QuakeState::default());
}

/// 原版 `setWindowMinHeightForFont`：`(m_MinHeight - 50) / 2 + 60`。
pub fn min_height() -> f32 {
    (WINDOW_MIN_HEIGHT - QUAKE_TITLEBAR_HEIGHT) / 2.0 + 60.0
}

/// “位于 (0,0) 的屏幕”的宽度（原版 `initWindowAttribute` 遍历 `qApp->screens()`
/// 找 `rect.x()==0 && rect.y()==0`，回退 `screens()[0]`）。
fn screen_width(cx: &App) -> f32 {
    let display = cx
        .displays()
        .into_iter()
        .find(|display| {
            let bounds = display.bounds();
            bounds.origin.x.as_f32() == 0.0 && bounds.origin.y.as_f32() == 0.0
        })
        .or_else(|| cx.primary_display());
    display
        .map(|display| display.bounds().size.width.as_f32())
        .unwrap_or(1920.0)
}

/// 原版 `getQuakeHeight` / `setMaximumHeight` 用主屏几何高度（不是可用区域），
/// 与宽度取“位于 (0,0) 的屏幕”不同。
fn primary_screen_height(cx: &App) -> f32 {
    cx.primary_display()
        .map(|display| display.bounds().size.height.as_f32())
        .unwrap_or(1080.0)
}

/// 原版 `getQuakeHeight` 的落值规则：缺省屏高 1/3，钳制到
/// `[最小高度, 屏高*2/3]`，再四舍五入到整数像素。
pub fn clamp_height(saved: Option<f32>, screen_height: f32) -> f32 {
    let min_height = min_height();
    let max_height = (screen_height * 2.0 / 3.0).max(min_height);
    saved
        .unwrap_or(screen_height / 3.0)
        .clamp(min_height, max_height)
        .round()
}

/// 原版 `QuakeWindow::getQuakeHeight` + `initWindowAttribute`：
/// 返回初始 bounds 与最小高度（宽度固定为屏宽）。
pub fn geometry(cx: &App) -> (Bounds<Pixels>, f32) {
    let width = screen_width(cx);
    let screen_height = primary_screen_height(cx);
    let min_height = min_height();
    let saved = WindowState::load_quake_height().map(|height| height as f32);
    let height = clamp_height(saved, screen_height);
    (
        Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(width), px(height)),
        },
        min_height,
    )
}

/// 雷神窗口选项：普通窗口基础上禁止移动、固定最小尺寸。
pub fn window_options(settings: &Settings, cx: &App) -> WindowOptions {
    let (bounds, min_height) = geometry(cx);
    let screen_width = bounds.size.width;
    let mut options =
        crate::base_window_options(settings, Some(WindowBounds::Windowed(bounds)), cx);
    options.is_movable = false;
    options.window_min_size = Some(size(screen_width, px(min_height)));
    options
}

/// 保存当前雷神高度（原版 `saveWindowSize`）。
pub fn save_height(window: &Window) {
    WindowState::save_quake_height(window.bounds().size.height.as_f32() as f64);
}

/// 雷神窗的 X11 窗口 id（GPUI 的 `Window` 只暴露原始句柄）。
#[cfg(target_os = "linux")]
fn x_window_id(window: &Window) -> Option<u32> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Xlib(handle) => Some(handle.window as u32),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

/// 原版 `initWindowAttribute` 的 `move(0, 0)`。KWin 对无位置提示的普通
/// 窗口会居中放置（失焦恢复后也会重新居中），这里在映射/恢复后显式归位。
#[cfg(target_os = "linux")]
pub fn place_at_origin(window: &Window) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt;

    let Some(xid) = x_window_id(window) else {
        return;
    };
    let Ok((connection, _)) = x11rb::connect(None) else {
        return;
    };
    let aux = x11rb::protocol::xproto::ConfigureWindowAux::new().x(0).y(0);
    let _ = connection.configure_window(xid, &aux);
    let _ = connection.flush();
}

#[cfg(not(target_os = "linux"))]
pub fn place_at_origin(_window: &Window) {}

/// X11 `_NET_WM_STATE_ABOVE`：原版 `Qt::WindowStaysOnTopHint`。
/// Wayland/非 X11 环境静默跳过（deepin 桌面走 X11 时生效）。
#[cfg(target_os = "linux")]
pub fn set_always_on_top(window: &Window) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt;

    let Some(xid) = x_window_id(window) else {
        return;
    };
    let Ok((connection, screen_num)) = x11rb::connect(None) else {
        return;
    };
    let root = connection.setup().roots[screen_num].root;
    let Ok(wm_state) = connection.intern_atom(false, b"_NET_WM_STATE") else {
        return;
    };
    let Ok(above) = connection.intern_atom(false, b"_NET_WM_STATE_ABOVE") else {
        return;
    };
    let Ok(wm_state) = wm_state.reply() else {
        return;
    };
    let Ok(above) = above.reply() else {
        return;
    };
    // _NET_WM_STATE_ADD(1), property 1 = ABOVE, source indication = 1 (应用)。
    let event = x11rb::protocol::xproto::ClientMessageEvent::new(
        32,
        xid,
        wm_state.atom,
        [1, above.atom, 0, 1, 0],
    );
    let _ = connection.send_event(
        false,
        root,
        x11rb::protocol::xproto::EventMask::SUBSTRUCTURE_REDIRECT
            | x11rb::protocol::xproto::EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    );
    let _ = connection.flush();
}

#[cfg(not(target_os = "linux"))]
pub fn set_always_on_top(_window: &Window) {}

/// 原版 `initWindowAttribute` 的 `setFixedWidth(屏宽)` + `setMaximumHeight(屏高*2/3)`
/// 与 `setWindowMinHeightForFont`。GPUI 的 `WindowOptions` 只有最小尺寸，没有
/// 最大尺寸，这里在窗口映射后改写 `WM_NORMAL_HINTS`，让窗管在拖拽时也遵守
/// 雷神窗的固定宽度和高度上限。
#[cfg(target_os = "linux")]
pub fn apply_height_limit(window: &Window, cx: &App) {
    write_size_hints(window, cx, None);
}

/// 抽屉动画期间的尺寸提示：原版动画前 `setMinimumHeight(0)`（结束后
/// `updateMinHeight()` 恢复），否则窗管会按最小高度挡住窗口从 1px 长高/缩回。
#[cfg(target_os = "linux")]
pub fn set_animation_size_hints(window: &Window, cx: &App, animating: bool) {
    write_size_hints(window, cx, animating.then_some(1));
}

/// 写 `WM_NORMAL_HINTS`：固定宽度、高度上/下限（`min_override` 用于动画期间
/// 临时放宽下限），并声明位置由程序指定。
///
/// 注意单位：gpui 的布局值是**逻辑像素**，而 X11 的窗口属性是**物理像素**，
/// 必须乘 scale factor（HiDPI 下不换算会把窗口卡在 2/3 屏宽并让窗管重新摆放）。
#[cfg(target_os = "linux")]
fn write_size_hints(window: &Window, cx: &App, min_override: Option<i32>) {
    use x11rb::connection::Connection;
    use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification};

    let Some(xid) = x_window_id(window) else {
        return;
    };
    let Ok((connection, _)) = x11rb::connect(None) else {
        return;
    };
    let scale = window.scale_factor();
    let width = (screen_width(cx) * scale).round() as i32;
    let min_height = min_override.unwrap_or_else(|| min_height().round() as i32);
    let min_height = (min_height as f32 * scale).round() as i32;
    let max_height = (primary_screen_height(cx) * 2.0 / 3.0 * scale)
        .round()
        .max(min_height as f32) as i32;
    let mut hints = WmSizeHints::get_normal_hints(&connection, xid)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .flatten()
        .unwrap_or_default();
    // 位置由程序指定（原版 `move(0, 0)`）：不声明时窗管会按自己的策略摆放
    // （KWin 居中最常见），雷神窗就不在屏幕顶部了。
    hints.position = Some((WmSizeHintsSpecification::ProgramSpecified, 0, 0));
    hints.min_size = Some((width, min_height));
    hints.max_size = Some((width, max_height));
    let _ = hints.set_normal_hints(&connection, xid);
    let _ = connection.flush();
}

#[cfg(not(target_os = "linux"))]
pub fn apply_height_limit(_window: &Window, _cx: &App) {}

#[cfg(not(target_os = "linux"))]
pub fn set_animation_size_hints(_window: &Window, _cx: &App, _animating: bool) {}

/// 原版 `getQuakeAnimationTime`：总时长 D 的 2/3 为基础时间，剩余 1/3 按
/// “雷神高度 / 屏幕高度”分配并乘 1.5。D 取设置值 × 50ms（DSettings 的 step，
/// 范围 2..9 → 100..450ms）。
pub fn animation_duration(duration_setting: u32, cx: &App, quake_height: f32) -> Duration {
    Duration::from_millis(animation_millis(
        duration_setting,
        quake_height,
        primary_screen_height(cx),
    ))
}

/// [`animation_duration`] 的纯计算部分（便于单测）。
fn animation_millis(duration_setting: u32, quake_height: f32, screen_height: f32) -> u64 {
    let total = (duration_setting.clamp(2, 9) * 50) as f32;
    let base = total * 2.0 / 3.0;
    let high_distribution = total / 3.0;
    let millis =
        base + 1.5 * high_distribution * quake_height / screen_height.max(1.0);
    millis.round().max(1.0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quake_min_height_matches_original_formula() {
        // (300 - 50) / 2 + 60
        assert_eq!(min_height(), 185.0);
    }

    #[test]
    fn quake_height_defaults_and_clamps() {
        // 缺省 = 屏高 1/3。
        assert_eq!(clamp_height(None, 900.0), 300.0);
        // 下限 185，上限屏高 2/3。
        assert_eq!(clamp_height(Some(100.0), 900.0), 185.0);
        assert_eq!(clamp_height(Some(1000.0), 900.0), 600.0);
        // 四舍五入到整数像素。
        assert_eq!(clamp_height(Some(300.4), 900.0), 300.0);
        assert_eq!(clamp_height(Some(300.6), 900.0), 301.0);
        // 屏幕很矮时下限优先。
        assert_eq!(clamp_height(None, 300.0), 185.0);
    }

    #[test]
    fn quake_animation_duration_matches_original_formula() {
        // D = 9 * 50 = 450ms：基础 300ms + 1/3 分布（150ms）× 1.5 × 高度占比。
        assert_eq!(animation_millis(9, 0.0, 1080.0), 300);
        assert_eq!(animation_millis(9, 360.0, 1080.0), 375);
        assert_eq!(animation_millis(9, 720.0, 1080.0), 450);
        // 设置值 2..9 → 100..450ms。
        assert_eq!(animation_millis(2, 0.0, 1080.0), 67);
        // 设置值越界时按范围钳制。
        assert_eq!(animation_millis(0, 0.0, 1080.0), animation_millis(2, 0.0, 1080.0));
        assert_eq!(animation_millis(99, 0.0, 1080.0), animation_millis(9, 0.0, 1080.0));
    }
}
