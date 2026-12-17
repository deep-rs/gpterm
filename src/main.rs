// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
mod cli;
mod config;
mod fonts;
mod i18n;
mod icons;
mod integration;
mod keys;
mod plugins;
mod quake;
mod session;
mod settings_ui;
mod shortcuts;
mod single_instance;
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

/// `GPUI_TERM_LOG=1` 时把 `log` 记录打到 stderr。
///
/// GPUI/wgpu 的适配器选择、surface 配置与 present 失败只走 `log`；不装
/// logger 时这些诊断全部丢失（窗口空白时无从判断是哪一层失败）。默认关闭，
/// 避免污染正常启动。
struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Debug
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "[{} {}] {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

static STDERR_LOGGER: StderrLogger = StderrLogger;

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
    base_window_options(
        settings,
        Some(window_bounds_for(mode, requested_origin, cx)),
        cx,
    )
}

/// 普通窗口与雷神窗口共用的表面/标题栏/图标选项。
pub(crate) fn base_window_options(
    settings: &Settings,
    window_bounds: Option<WindowBounds>,
    _cx: &App,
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
        window_bounds,
        // X11 的 WM_CLASS（Wayland 的 app_id）。任务栏靠它把窗口归到已驻留的
        // 应用图标下；不设置时窗口没有 WM_CLASS，会被当成另一个应用“新起”
        // 一个图标，而不是并到原图标上。
        app_id: Some("gpterm".to_string()),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from(crate::t!("gpterm"))),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background,
        icon: dtk_gpui::icons::render::rasterize_svg(
            include_bytes!("../assets/icons/logo/gpterm.svg"),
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

/// 打开一个终端窗口：首实例按当前窗口模式居中（原版 `EntryTerminal`），
/// DBus 转发来的新实例按固定偏移放置并激活（原版 `createNormalWindow`）。
fn open_terminal_window(
    cx: &mut App,
    cli: &cli::Cli,
    settings: &Settings,
    scheme: &theme::ColorScheme,
    initial: bool,
) {
    if cli.quake_mode {
        open_quake_window(cx, cli, settings, scheme);
        return;
    }
    let mode = WindowMode::resolve(cli.window_mode.as_deref(), &settings.window_use_on_starting);
    let options = if initial {
        window_options(settings, mode, cx)
    } else {
        window_options_with_offset(settings, mode, 48.0, 48.0, cx)
    };
    // 直接用 App::open_window，不走 gpui_kit::open_window：后者会再包一层
    // gpui-base Root + gpui-component WindowState，其中 WindowBorder 给窗口
    // 加 20px 内边距并在内容背后画半透明阴影——终端透明区域会把阴影透出来
    // （整面 alpha≈0.33 黑底）。顶窗圆角/阴影由根容器圆角 + 合成器负责
    // （与 dtk-gpui 的 `WindowFrame::top_level` 同一策略）。
    let cli = cli.clone();
    let settings = settings.clone();
    let scheme = scheme.clone();
    // gpui 0.3.16 起 open_window 是异步的（返回 Task）：句柄要等窗口真正建好
    // 才能拿到，后续激活放在 spawn 里做；丢弃 Task 会取消打开请求，必须 detach。
    let task = cx.open_window(options, move |window, cx| {
        cx.new(|cx| app::MainWindow::new(&cli, settings, scheme, initial, window, cx))
    });
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => {
            if !initial {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            }
        }
        Err(error) => eprintln!(
            "gpterm: {}",
            crate::i18n::tr_args("无法打开窗口: {}", &[std::borrow::Cow::Owned(error.to_string())])
        ),
    })
    .detach();
}

/// 原版 `WindowsManager::runQuakeWindow`：已有雷神窗则切换显隐，否则创建。
/// 首次创建后由 DBus 转发的 `-q`/Alt+F2 再次进入这里切换。
fn open_quake_window(
    cx: &mut App,
    cli: &cli::Cli,
    settings: &Settings,
    scheme: &theme::ColorScheme,
) {
    if let Some(handle) = cx.global::<quake::QuakeState>().handle {
        let active = handle
            .update(cx, |_, window, _| window.is_window_active())
            .ok();
        if let Some(active) = active {
            let hidden = cx.global::<quake::QuakeState>().hidden;
            if hidden {
                // 原版：不可见 → show + 动画 + activateWindow。
                cx.global_mut::<quake::QuakeState>().hidden = false;
                let _ = handle.update(cx, |view, window, cx| {
                    let Ok(main) = view.downcast::<app::MainWindow>() else {
                        return;
                    };
                    let _ = main.update(cx, |main, cx| {
                        window.activate_window();
                        // 窗管恢复窗口是异步的，位置放在下一帧再钉一次，避免被
                        // 它恢复的位置覆盖（雷神窗必须贴屏幕顶部）。
                        window.defer(cx, |window, _| {
                            quake::place_at_origin(window);
                            quake::set_always_on_top(window);
                        });
                        main.start_quake_show(window, cx);
                    });
                });
            } else if !active {
                // 原版：可见但未激活 → 只激活并聚焦当前页。
                let _ = handle.update(cx, |_, window, cx| {
                    window.activate_window();
                    window.defer(cx, |window, _| {
                        quake::place_at_origin(window);
                        quake::set_always_on_top(window);
                    });
                });
            } else {
                // 原版：可见且已激活 → hideQuakeWindow（动画后 hide）。
                let _ = handle.update(cx, |view, window, cx| {
                    let Ok(main) = view.downcast::<app::MainWindow>() else {
                        return;
                    };
                    let _ = main.update(cx, |main, cx| {
                        quake::save_height(window);
                        main.start_quake_hide(window, cx);
                    });
                });
                cx.global_mut::<quake::QuakeState>().hidden = true;
            }
            return;
        }
        // 窗口已被销毁：清掉句柄后重建。
        cx.global_mut::<quake::QuakeState>().handle = None;
        cx.global_mut::<quake::QuakeState>().hidden = false;
    }

    let options = quake::window_options(settings, cx);
    let cli = cli.clone();
    let settings = settings.clone();
    let scheme = scheme.clone();
    let task = cx.open_window(options, move |window, cx| {
        cx.new(|cx| app::MainWindow::new(&cli, settings, scheme, false, window, cx))
    });
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => {
            cx.update_global::<quake::QuakeState, _>(|state, _| {
                state.handle = Some(handle.into());
                state.hidden = false;
            });
            let _ = handle.update(cx, |main, window, cx| {
                window.defer(cx, |window, cx| {
                    // 窗口映射后再设置 WM 状态/位置，避免窗管忽略创建前的请求。
                    quake::place_at_origin(window);
                    quake::apply_height_limit(window, cx);
                    quake::set_always_on_top(window);
                    window.activate_window();
                });
                // 首次显示同样是从上到下的抽屉动画（原版 runQuakeWindow）。
                main.start_quake_show(window, cx);
            });
        }
        Err(error) => eprintln!(
            "gpterm: {}",
            crate::i18n::tr_args("无法打开雷神窗口: {}", &[std::borrow::Cow::Owned(error.to_string())])
        ),
    })
    .detach();
}

fn main() {
    if std::env::var_os("GPUI_TERM_LOG").is_some() {
        let _ = log::set_logger(&STDERR_LOGGER);
        log::set_max_level(log::LevelFilter::Debug);
    }
    // 原版 main()：先把 dsg-terminal-exec:// 转成 `-e`，并在未指定工作目录时
    // 补当前目录；这串参数也用于转发给已运行实例。
    let mut raw_args = std::env::args();
    // QCommandLineParser 的 usage 行使用 argv[0]（原版 showHelp 同）。
    let program = raw_args
        .next()
        .unwrap_or_else(|| "gpterm".to_string());
    let raw_args: Vec<String> = raw_args.collect();
    // 必须在 normalize_launch_args 补 `-w 当前目录` 之前判定：会话恢复要知道
    // 工作目录是不是用户显式指定的。
    let workdir_explicit = single_instance::has_explicit_workdir(&raw_args);
    let launch_args = single_instance::normalize_launch_args(raw_args);
    let mut cli = cli::parse_from(launch_args.clone());
    cli.workdir_explicit = workdir_explicit;
    // 原版 `optWindowState` 的非法值检查发生在 parser.process 之前：
    // `-m` 缺值（value="") 或非法值都打印 help 并以 0 退出。
    if let Some(raw) = cli.window_mode.as_deref() {
        if WindowMode::from_cli(raw).is_none() {
            cli::print_help(&program);
            return;
        }
    }
    // parser.process：解析错误优先于 version/help（stderr + 退出 1）。
    if let Some(error) = cli.error.as_deref() {
        eprintln!("gpterm: {error}");
        std::process::exit(1);
    }
    // 原版 process 先处理 version，再处理 help/help-all。
    if cli.version {
        cli::print_version();
        return;
    }
    if cli.help || cli.help_all {
        cli::print_help(&program);
        return;
    }
    // DTK/gpui-kit 组件的内置文案（关于对话框 tips 等）与终端 UI 同语言。
    // 必须在任何窗口/控件创建前设置；rust-i18n 的 locale 是进程级全局。
    dtk_gpui::widgets::i18n::set_locale(if crate::i18n::is_english() {
        "en"
    } else {
        "zh-CN"
    });
    let settings = Settings::load();
    // 原版 `Settings` 构造首次运行会创建 customTheme.colorscheme
    //（“自定义主题”菜单项与编辑器都直接读这个文件）。
    let _ = theme::ensure_custom_theme_file();
    // DTK 的应用级 paletteType 来自 DConfig `org.deepin.dtk.preference/themeType`
    // （跟随系统时还要看 `org.deepin.dde.appearance/Global_Theme`），
    // 终端配色由 (theme, expand_theme) 解析。
    let startup = theme::startup_theme(&settings.theme, &settings.expand_theme);
    let scheme = startup.scheme;
    let (entry_tx, entry_rx) = async_channel::bounded(8);
    match single_instance::start(entry_tx) {
        single_instance::Role::Primary => {}
        single_instance::Role::AlreadyRunning => {
            // 原版 `DBusManager::callTerminalEntry`：转发后本进程退出。
            let _ = single_instance::forward(&launch_args);
            return;
        }
        single_instance::Role::BusUnavailable(error) => {
            // 原版 session bus 不可用时 registerService 同样失败，走“已有实例”
            // 分支：尝试转发后退出，不在此进程开窗。
            eprintln!(
                "gpterm: {}",
                crate::i18n::tr_args("session bus 不可用: {}", &[std::borrow::Cow::Owned(error.to_string())])
            );
            let _ = single_instance::forward(&launch_args);
            return;
        }
    }
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        dtk_gpui::theme::DtkTheme::init(cx, theme::color_type(&scheme));
        dtk_gpui::icons::DtkIconState::init(cx);
        quake::init(cx);
        open_terminal_window(cx, &cli, &settings, &scheme, true);
        // DBus `entry(as)` 的接收端：每条参数在已有进程里新开一个窗口
        // （原版 `Service::Entry` → `createNormalWindow`）。
        let settings = settings.clone();
        let scheme = scheme.clone();
        cx.spawn(async move |cx| {
            while let Ok(raw) = entry_rx.recv().await {
                // 原版 `Service::EntryTerminal` 以 appControl=false 调用
                // parseCommandLine：不再处理 help/version，也不校验 `-m`；
                // 即使解析报错也继续按已解析出的属性建窗。
                let cli = cli::parse_from(raw);
                let settings = settings.clone();
                let scheme = scheme.clone();
                cx.update(|cx| {
                    open_terminal_window(cx, &cli, &settings, &scheme, false);
                });
            }
        })
        .detach();
    });
}
