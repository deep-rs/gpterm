// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
mod cli;
mod config;
mod fonts;
mod icons;
mod keys;
mod terminal;
mod theme;
mod titles;

use crate::config::{Settings, WindowState};
use gpui_kit::prelude::*;
use gpui_kit::{
    Bounds, SharedString, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};

pub(crate) fn window_options(settings: &Settings) -> WindowOptions {
    window_options_with_offset(settings, 0.0, 0.0)
}

/// New windows must not land exactly behind the existing one: that makes the
/// “新建窗口” menu item look like it did nothing. The reference terminal lets
/// the WM place a fresh process, so offset our in-process window similarly.
pub(crate) fn window_options_with_offset(settings: &Settings, dx: f32, dy: f32) -> WindowOptions {
    let state = WindowState::load();
    let origin = match (state.x, state.y) {
        (Some(x), Some(y)) => gpui_kit::Point::new(px((x as f32) + dx), px((y as f32) + dy)),
        _ => gpui_kit::Point::new(px(dx), px(dy)),
    };
    window_options_at_origin(settings, origin)
}

/// 指定窗口原点（标签拖出释放处，原版 `calculateDragDropWindowPosition`）。
pub(crate) fn window_options_at(
    settings: &Settings,
    origin: gpui_kit::Point<gpui_kit::Pixels>,
) -> WindowOptions {
    window_options_at_origin(settings, origin)
}

fn window_options_at_origin(
    settings: &Settings,
    origin: gpui_kit::Point<gpui_kit::Pixels>,
) -> WindowOptions {
    let state = WindowState::load();
    // 有合成器时窗口表面保持 ARGB：顶窗四角由根容器圆角裁切透出桌面。
    // 不透明度 < 100 时终端区域还要靠这层 alpha 混合，模糊由窗管协议处理。
    let surface_transparent = dtk_gpui::widgets::window_effects::has_composite();
    let window_background = if surface_transparent
        && settings.blurred_background
        && settings.opacity.clamp(20, 100) < 100
    {
        WindowBackgroundAppearance::Blurred
    } else if surface_transparent {
        WindowBackgroundAppearance::Transparent
    } else {
        WindowBackgroundAppearance::Opaque
    };
    let width = state.width.clamp(610.0, 8192.0) as f32;
    let height = state.height.clamp(300.0, 8192.0) as f32;
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin,
            size: size(px(width), px(height)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from("深度终端")),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background,
        icon: dtk_gpui::icons::render::rasterize_svg(
            include_bytes!("../assets/icons/logo/deepin-terminal.svg"),
            None,
            64,
        )
        .map(|frame| std::sync::Arc::new(frame.into_buffer())),
        ..Default::default()
    }
}

fn main() {
    let cli = cli::parse();
    if cli.help {
        cli::print_help();
        return;
    }
    if cli.version {
        println!("deepin-terminal {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let settings = Settings::load();
    let scheme = theme::resolve(&settings.theme, &settings.expand_theme);
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        dtk_gpui::theme::DtkTheme::init(cx, theme::color_type(&scheme));
        dtk_gpui::icons::DtkIconState::init(cx);
        let options = window_options(&settings);
        // 直接用 App::open_window，不走 gpui_kit::open_window：后者会再包一层
        // gpui-base Root + gpui-component WindowState，其中 WindowBorder 给窗口
        // 加 20px 内边距并在内容背后画半透明阴影——终端透明区域会把阴影透出来
        // （整面 alpha≈0.33 黑底）。顶窗圆角/阴影由根容器圆角 + 合成器负责
        // （与 dtk-gpui 的 `WindowFrame::top_level` 同一策略）。
        let cli = cli.clone();
        let settings_for_window = settings.clone();
        let scheme_for_window = scheme.clone();
        cx.open_window(options, move |window, cx| {
            cx.new(|cx| app::MainWindow::new(&cli, settings_for_window, scheme_for_window, window, cx))
        })
        .expect("failed to open main window");
    });
}
