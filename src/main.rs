// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
mod cli;
mod config;
mod icons;
mod keys;
mod terminal;
mod theme;

use crate::config::{Settings, WindowState};
use gpui_kit::prelude::*;
use gpui_kit::{
    Bounds, SharedString, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, px, size,
};

pub(crate) fn window_options(settings: &Settings) -> WindowOptions {
    window_options_with_offset(settings, 0.0, 0.0)
}

/// New windows must not land exactly behind the existing one: that makes the
/// “新建窗口” menu item look like it did nothing. The reference terminal lets
/// the WM place a fresh process, so offset our in-process window similarly.
pub(crate) fn window_options_with_offset(_settings: &Settings, dx: f32, dy: f32) -> WindowOptions {
    let state = WindowState::load();
    let width = state.width.clamp(610.0, 8192.0) as f32;
    let height = state.height.clamp(300.0, 8192.0) as f32;
    let origin = match (state.x, state.y) {
        (Some(x), Some(y)) => gpui_kit::Point::new(px((x as f32) + dx), px((y as f32) + dy)),
        _ => gpui_kit::Point::new(px(dx), px(dy)),
    };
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
        let cli = cli.clone();
        let settings_for_window = settings.clone();
        let scheme_for_window = scheme.clone();
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| app::MainWindow::new(&cli, settings_for_window, scheme_for_window, window, cx))
        })
        .expect("failed to open main window");
    });
}
