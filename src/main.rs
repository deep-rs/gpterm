// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
mod cli;
mod config;
mod fonts;
mod icons;
mod keys;
mod plugins;
mod settings_ui;
mod shortcuts;
mod terminal;
mod theme;
mod titles;
mod window;

use crate::config::{Settings, WindowState};
use crate::window::WindowMode;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Point, SharedString, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};

/// 原版 `WINDOW_DEFAULT_WIDTH/HEIGHT`（`src/common/utils.h`）。
const DEFAULT_WINDOW_WIDTH: f32 = 1000.0;
const DEFAULT_WINDOW_HEIGHT: f32 = 600.0;
/// 原版 `WINDOW_MIN_WIDTH/HEIGHT`：`setMinimumSize(m_MinWidth, m_MinHeight)`。
const MIN_WINDOW_WIDTH: f32 = 610.0;
const MIN_WINDOW_HEIGHT: f32 = 300.0;

/// 主窗口启动（原版 `NormalWindow::initWindowAttribute`）：
/// - normal：读 `wininfo-config.conf` 尺寸，`singleFlagMove` 居中；
/// - maximum/fullscreen：`setDefaultLocation`（1000×600）+ 最大化/全屏；
/// - splitscreen：半屏尺寸（不居中，窗口管理器放置）。
pub(crate) fn window_options(settings: &Settings, mode: WindowMode, cx: &App) -> WindowOptions {
    window_options_impl(settings, mode, None, cx)
}

/// 新窗口不能正好落在现有窗口正后方（否则“新建窗口”菜单看起来没反应）。
/// 原版让窗口管理器放置新进程的窗口，这里用固定偏移近似；标签拖出时传释放点。
pub(crate) fn window_options_with_offset(
    settings: &Settings,
    mode: WindowMode,
    dx: f32,
    dy: f32,
    cx: &App,
) -> WindowOptions {
    let state = WindowState::load();
    let origin = match (state.x, state.y) {
        (Some(x), Some(y)) => Point::new(px((x as f32) + dx), px((y as f32) + dy)),
        _ => Point::new(px(dx), px(dy)),
    };
    window_options_impl(settings, mode, Some(origin), cx)
}

/// 指定窗口原点（标签拖出释放处，原版 `calculateDragDropWindowPosition`）。
pub(crate) fn window_options_at(
    settings: &Settings,
    mode: WindowMode,
    origin: Point<gpui_kit::Pixels>,
    cx: &App,
) -> WindowOptions {
    window_options_impl(settings, mode, Some(origin), cx)
}

fn window_options_impl(
    settings: &Settings,
    mode: WindowMode,
    requested_origin: Option<Point<gpui_kit::Pixels>>,
    cx: &App,
) -> WindowOptions {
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
    WindowOptions {
        window_bounds: Some(window_bounds_for(mode, requested_origin, cx)),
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

fn window_bounds_for(
    mode: WindowMode,
    requested_origin: Option<Point<gpui_kit::Pixels>>,
    cx: &App,
) -> WindowBounds {
    let display_bounds = cx.primary_display().map(|display| display.visible_bounds());
    let (available_width, available_height) = display_bounds
        .map(|bounds| {
            (
                bounds.size.width.as_f32() as f64,
                bounds.size.height.as_f32() as f64,
            )
        })
        .unwrap_or((1920.0, 1080.0));
    let default_origin = requested_origin.unwrap_or_else(|| Point::new(px(0.), px(0.)));
    let state = WindowState::load();
    match mode {
        WindowMode::Normal => {
            let width = (state.width as f32).clamp(MIN_WINDOW_WIDTH, 8192.0);
            let height = (state.height as f32).clamp(MIN_WINDOW_HEIGHT, 8192.0);
            let size = size(px(width), px(height));
            let origin = requested_origin
                .unwrap_or_else(|| centered_origin(display_bounds, size));
            WindowBounds::Windowed(Bounds { origin, size })
        }
        WindowMode::Maximum => {
            // 先按 `setDefaultLocation`（1000×600）建窗，最大化在窗口映射
            // 之后由 `MainWindow` 调 `zoom_window` 施加：GPUI 在创建时用
            // 客户端消息 max/fullscreen，但映射前窗管会丢弃该消息。
            let bounds = Bounds {
                origin: requested_origin
                    .unwrap_or_else(|| centered_origin(display_bounds, default_window_size())),
                size: default_window_size(),
            };
            WindowBounds::Windowed(bounds)
        }
        WindowMode::Fullscreen => {
            let bounds = Bounds {
                origin: requested_origin
                    .unwrap_or_else(|| centered_origin(display_bounds, default_window_size())),
                size: default_window_size(),
            };
            WindowBounds::Windowed(bounds)
        }
        WindowMode::SplitScreen => {
            let (half_width, half_height) = window::half_screen_size(
                available_width,
                available_height,
                dtk_gpui::widgets::window_effects::has_composite(),
            );
            // 原版 resize() 受 `setMinimumSize` 限制：小屏上半屏宽度可能低于
            // 最小宽度，按最小尺寸钳制。
            let width = (half_width as f32).clamp(MIN_WINDOW_WIDTH, 8192.0);
            let height = (half_height as f32).clamp(MIN_WINDOW_HEIGHT, 8192.0);
            WindowBounds::Windowed(Bounds {
                origin: default_origin,
                size: size(px(width), px(height)),
            })
        }
    }
}

fn default_window_size() -> gpui_kit::Size<gpui_kit::Pixels> {
    size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT))
}

/// 原版 `Dtk::Widget::moveToCenter`（单实例首次窗口）：在屏幕可用区域内居中。
fn centered_origin(
    display_bounds: Option<Bounds<gpui_kit::Pixels>>,
    size: gpui_kit::Size<gpui_kit::Pixels>,
) -> Point<gpui_kit::Pixels> {
    let Some(display) = display_bounds else {
        return Point::new(px(0.), px(0.));
    };
    Point::new(
        display.origin.x + (display.size.width - size.width) * 0.5,
        display.origin.y + (display.size.height - size.height) * 0.5,
    )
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
    // 原版 `optWindowState`：非法值 `parser.showHelp(); qApp->quit();`
    // （QCommandLineParser::showHelp 以 0 退出）。
    if let Some(raw) = cli.window_mode.as_deref() {
        if WindowMode::from_cli(raw).is_none() {
            cli::print_help();
            return;
        }
    }
    let settings = Settings::load();
    // 原版 `Settings` 构造首次运行会创建 customTheme.colorscheme
    //（“自定义主题”菜单项与编辑器都直接读这个文件）。
    let _ = theme::ensure_custom_theme_file();
    let mode = WindowMode::resolve(cli.window_mode.as_deref(), &settings.window_use_on_starting);
    // DTK 的应用级 paletteType 来自 DConfig `org.deepin.dtk.preference/themeType`
    // （跟随系统时还要看 `org.deepin.dde.appearance/Global_Theme`），
    // 终端配色由 (theme, expand_theme) 解析。
    let startup = theme::startup_theme(&settings.theme, &settings.expand_theme);
    let scheme = startup.scheme;
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        dtk_gpui::theme::DtkTheme::init(cx, theme::color_type(&scheme));
        dtk_gpui::icons::DtkIconState::init(cx);
        let options = window_options(&settings, mode, cx);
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
