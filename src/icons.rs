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

