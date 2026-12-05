// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! App icons rendered from the original Deepin Terminal SVG assets.
//!
//! The reference application resolves `deepin-terminal` through the system
//! XDG/DCI icon theme.  To keep the port self-contained and independent from
//! whichever icon theme happens to be installed, we embed the original SVG
//! files from `assets/icons/` and rasterize them with the same renderer that
//! dtk-gpui uses for its own theme icons.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use gpui_kit::{AnyElement, App, IntoElement, RenderImage, Window, img, px};
use gpui_kit::prelude::*;

/// Cache keyed by (logical size in px, device pixel ratio).
static IMAGE_CACHE: OnceLock<Mutex<HashMap<(u32, u32), Option<Arc<RenderImage>>>>> = OnceLock::new();

fn rasterize_svg_cached(
    bytes: &'static [u8],
    logical_size: f32,
    window: &Window,
    key_seed: u32,
) -> Option<Arc<RenderImage>> {
    // Rasterize at *physical* resolution (logical size × device pixel
    // ratio) exactly like dtk-gpui's own icon path; the image is then
    // downscaled 1:1 into the logical box by GPUI, keeping HiDPI icons
    // crisp. Rasterizing at the logical size would upscale ×dpr → blurry.
    let scale = window.scale_factor().max(0.25);
    let target = ((logical_size.max(1.0)) * scale).round().max(1.0) as u32;
    let dpr = (scale * 100.0).round() as u32;
    let key = (key_seed.wrapping_mul(1_000_000).wrapping_add(target), dpr);
    let cache = IMAGE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache.lock().unwrap();
    cache
        .entry(key)
        .or_insert_with(|| {
            let frame = dtk_gpui::icons::render::rasterize_svg(bytes, None, target)?;
            Some(Arc::new(RenderImage::new(vec![
                dtk_gpui::icons::render::to_gpui_frame(frame),
            ])))
        })
        .clone()
}

/// The application logo (`assets/icons/logo/deepin-terminal.svg`).
pub fn app_icon(size: f32, window: &mut Window, _cx: &mut App) -> AnyElement {
    const LOGO: &[u8] = include_bytes!("../assets/icons/logo/deepin-terminal.svg");
    match rasterize_svg_cached(LOGO, size, window, 1) {
        Some(image) => img(image).w(px(size)).h(px(size)).into_any_element(),
        None => gpui_kit::div().w(px(size)).h(px(size)).into_any_element(),
    }
}

/// 自定义主题对话框预览区的标题栏图片
/// （原版 `ThemePreviewArea` 的 `:/logo/headbar-light.svg` / `headbar-dark.svg`，
/// 439×35）。
pub fn headbar(light: bool, window: &Window, _cx: &mut App) -> AnyElement {
    const LIGHT: &[u8] = include_bytes!("../assets/icons/logo/headbar-light.svg");
    const DARK: &[u8] = include_bytes!("../assets/icons/logo/headbar-dark.svg");
    let (bytes, seed) = if light { (LIGHT, 2) } else { (DARK, 3) };
    match rasterize_svg_cached(bytes, 439.0, window, seed) {
        Some(image) => img(image).w(px(439.)).h(px(35.)).into_any_element(),
        None => gpui_kit::div().w(px(439.)).h(px(35.)).into_any_element(),
    }
}

/// 右侧插件面板条目图标（原版 `ListView::setItemIcon` 的
/// `dt_server` / `dt_server_group` / `dt_command`，44×44）。
pub fn panel_item_icon(name: &'static str, dark: bool, size: f32, window: &Window) -> AnyElement {
    // 三套 44px 图标各取亮/暗版本；seed 按名字区分，避免缓存串图。
    const SERVER_LIGHT: &[u8] = include_bytes!("../assets/icons/builtin/light/icons/dt_server_44px.svg");
    const SERVER_DARK: &[u8] = include_bytes!("../assets/icons/builtin/dark/icons/dt_server_44px.svg");
    const GROUP_LIGHT: &[u8] =
        include_bytes!("../assets/icons/builtin/light/icons/dt_server_group_44px.svg");
    const GROUP_DARK: &[u8] =
        include_bytes!("../assets/icons/builtin/dark/icons/dt_server_group_44px.svg");
    const COMMAND_LIGHT: &[u8] =
        include_bytes!("../assets/icons/builtin/light/icons/dt_command_44px.svg");
    const COMMAND_DARK: &[u8] =
        include_bytes!("../assets/icons/builtin/dark/icons/dt_command_44px.svg");
    let (bytes, seed) = match (name, dark) {
        ("dt_server_group", true) => (GROUP_DARK, 12),
        ("dt_server_group", false) => (GROUP_LIGHT, 13),
        ("dt_command", true) => (COMMAND_DARK, 14),
        ("dt_command", false) => (COMMAND_LIGHT, 15),
        (_, true) => (SERVER_DARK, 10),
        (_, false) => (SERVER_LIGHT, 11),
    };
    match rasterize_svg_cached(bytes, size, window, seed) {
        Some(image) => img(image).w(px(size)).h(px(size)).into_any_element(),
        None => gpui_kit::div().w(px(size)).h(px(size)).into_any_element(),
    }
}

/// 插件面板条目的 20px 功能键图标（原版 `dt_edit` / `dt_arrow_right` /
/// `edit-delete`）。删除键用 Lucide `trash-2`（ISC）换成明暗两套硬编码描边色：
/// 本机 bloom 主题把 `edit-delete` 画成一条横线，不能作为可用删除图标。
pub fn panel_action_icon(name: &'static str, dark: bool, size: f32, window: &Window) -> AnyElement {
    const EDIT_LIGHT: &[u8] =
        include_bytes!("../assets/icons/builtin/light/icons/dt_edit_20px.svg");
    const EDIT_DARK: &[u8] =
        include_bytes!("../assets/icons/builtin/dark/icons/dt_edit_20px.svg");
    const ARROW_LIGHT: &[u8] =
        include_bytes!("../assets/icons/builtin/light/icons/dt_arrow_right_20px.svg");
    const ARROW_DARK: &[u8] =
        include_bytes!("../assets/icons/builtin/dark/icons/dt_arrow_right_20px.svg");
    const DELETE_LIGHT: &[u8] =
        include_bytes!("../assets/icons/builtin/light/icons/edit-delete_20px.svg");
    const DELETE_DARK: &[u8] =
        include_bytes!("../assets/icons/builtin/dark/icons/edit-delete_20px.svg");
    let (bytes, seed) = match (name, dark) {
        ("dt_arrow_right", true) => (ARROW_DARK, 16),
        ("dt_arrow_right", false) => (ARROW_LIGHT, 17),
        ("edit-delete", true) => (DELETE_DARK, 22),
        ("edit-delete", false) => (DELETE_LIGHT, 23),
        (_, true) => (EDIT_DARK, 18),
        (_, false) => (EDIT_LIGHT, 19),
    };
    match rasterize_svg_cached(bytes, size, window, seed) {
        Some(image) => img(image).w(px(size)).h(px(size)).into_any_element(),
        None => gpui_kit::div().w(px(size)).h(px(size)).into_any_element(),
    }
}

/// 插件面板空态插图（原版 `:/other/command.svg` / `:/other/server_group.svg`，88×88）。
pub fn panel_empty_icon(commands: bool, window: &Window) -> AnyElement {
    const COMMAND: &[u8] = include_bytes!("../assets/other/command.svg");
    const SERVER_GROUP: &[u8] = include_bytes!("../assets/other/server_group.svg");
    let (bytes, seed) = if commands {
        (COMMAND, 20)
    } else {
        (SERVER_GROUP, 21)
    };
    match rasterize_svg_cached(bytes, 88.0, window, seed) {
        Some(image) => img(image).w(px(88.)).h(px(88.)).into_any_element(),
        None => gpui_kit::div().w(px(88.)).h(px(88.)).into_any_element(),
    }
}

