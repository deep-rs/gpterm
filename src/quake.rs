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

/// 原版 `initWindowAttribute` 的 `move(0, 0)`。KWin 对无位置提示的普通
/// 窗口会居中放置（失焦恢复后也会重新居中），这里在映射/恢复后显式归位。
#[cfg(target_os = "linux")]
pub fn place_at_origin(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt;

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let xid = match handle.as_raw() {
        RawWindowHandle::Xlib(handle) => handle.window as u32,
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        _ => return,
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
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt;

    // GPU I Window 自身的 `window_handle()` 返回 GPUI 的 AnyWindowHandle；
    // 原始 XID 必须显式走 raw-window-handle trait。
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let xid = match handle.as_raw() {
        RawWindowHandle::Xlib(handle) => handle.window as u32,
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        _ => return,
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
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::connection::Connection;
    use x11rb::properties::WmSizeHints;

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let xid = match handle.as_raw() {
        RawWindowHandle::Xlib(handle) => handle.window as u32,
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        _ => return,
    };
    let Ok((connection, _)) = x11rb::connect(None) else {
        return;
    };
    let width = screen_width(cx).round() as i32;
    let min_height = min_height().round() as i32;
    let max_height = (primary_screen_height(cx) * 2.0 / 3.0)
        .round()
        .max(min_height as f32) as i32;
    let mut hints = WmSizeHints::get_normal_hints(&connection, xid)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .flatten()
        .unwrap_or_default();
    hints.min_size = Some((width, min_height));
    hints.max_size = Some((width, max_height));
    let _ = hints.set_normal_hints(&connection, xid);
    let _ = connection.flush();
}

#[cfg(not(target_os = "linux"))]
pub fn apply_height_limit(_window: &Window, _cx: &App) {}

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
}
