// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! PTY backend and terminal view. The emulation state lives in
//! `alacritty_terminal::Term`; this module feeds it from a PTY reader thread
//! and renders the grid with GPUI's text system on a canvas.

use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as TermPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::{Config as TermConfig, Term, TermMode};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::{
    ClearMode, Color, CursorShape as VteCursorShape, CursorStyle as VteCursorStyle, Handler,
    NamedColor, Processor, Rgb as VteRgb,
};
use anyhow::{Context as _, Result};
use async_channel::{Receiver, Sender, unbounded};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, AppContext, AsyncApp, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    Font, InteractiveElement, IntoElement, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, SharedString, ShapedLine, Styled, Task, TextAlign, TextRun,
    UnderlineStyle, Window, canvas, div, fill, font, hsla, px, size,
};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::Settings;
use crate::keys::{self, Modifiers as KeyModifiers};
use crate::theme::{self, ColorScheme};

/// Commands the terminal asks its containing window to perform.
#[derive(Clone, Debug)]
pub enum TerminalAction {
    NewTab,
    NewTerminal { vertical: bool },
    ClosePane,
    CloseOtherPanes,
    /// 由 M4 的分屏点击/焦点路径构造。
    #[allow(dead_code)]
    FocusPane(usize),
    FocusPaneRelative(i32),
    NextTab,
    PreviousTab,
    SwitchTab(usize),
    CloseOtherTabs,
    ToggleFullscreen,
    RenameTab,
    OpenFind,
    /// 由 M5 的设置快捷键构造。
    #[allow(dead_code)]
    OpenSettings,
    OpenRemote,
    OpenCommands,
    OpenHelp,
    /// 由 M7 的菜单/DBus 路径构造。
    #[allow(dead_code)]
    Quit,
}

type ActionHandler = Rc<dyn Fn(TerminalAction, &mut Window, &mut App)>;

/// 子进程退出且终端需要自动关闭时的回调：由窗口移除分屏/标签/窗口。
type ExitHandler = Rc<dyn Fn(usize, Option<i32>, &mut App)>;

/// 终端的启动参数。原版把 CLI 选项装进 `TermProperties`，只有窗口首标签
/// 带上 CLI 属性；新建标签/分屏一律用默认值（自动关闭）。
#[derive(Clone, Debug, Default)]
pub struct LaunchOptions {
    pub command: Option<Vec<String>>,
    pub workdir: Option<String>,
    pub title: Option<String>,
    /// 原版 `-C/--run-script`：shell 启动后送入的脚本内容。
    pub script: Option<String>,
    pub exit_policy: ExitPolicy,
}

/// 子进程退出后的处理策略，对应原版 `KeepOpen` 属性与 `Session::_autoClose`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExitPolicy {
    /// `--keep-open`/`-e` 置位：进程退出后终端保留，按任意键才关闭。
    pub keep_open: bool,
}

/// 自动关闭时，退出终端在窗口中的收尾方式（原版 `closeSplit` 分支）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitDisposition {
    /// 页面还有其他分屏：只移除退出的分屏。
    RemovePane,
    /// 页面只有这一个终端：关闭标签页。
    CloseTab,
    /// 这是最后一个标签页：关闭窗口。
    CloseWindow,
}

/// keep-open 时进程退出后的界面反馈（原版 `Session::done`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExitFeedback {
    /// 自动关闭：直接进入窗口收尾。
    AutoClose,
    /// 非 0 退出：原版把会话标题改为退出状态，不打印提示。
    Title(String),
    /// 正常退出：原版在终端里打印改为按键退出的提示。
    Hint(&'static str),
}

impl ExitPolicy {
    pub fn new(keep_open: bool) -> Self {
        Self { keep_open }
    }

    /// 原版 `setAutoClose(!KeepOpen)`。
    pub fn auto_close(self) -> bool {
        !self.keep_open
    }

    /// 原版 `-C`：脚本后补换行；非 keep-open 时再补 `exit`，让 shell 结束以触发自动关闭。
    pub fn script_payload(self, script: &str) -> String {
        let mut payload = String::from(script);
        payload.push('\n');
        if self.auto_close() {
            payload.push_str("exit\n");
        }
        payload
    }

    /// 退出后按原版逻辑决定收尾方式；`None` 表示 keep-open，保持终端。
    /// 应用端只在自动关闭终端上调用，单测覆盖 keep-open 分支。
    #[allow(dead_code)]
    pub fn disposition(self, pane_count: usize, tab_count: usize) -> Option<ExitDisposition> {
        if self.keep_open {
            return None;
        }
        Some(ExitDisposition::for_counts(pane_count, tab_count))
    }

    pub fn feedback(self, title: &str, exit_code: Option<i32>) -> ExitFeedback {
        if self.auto_close() {
            return ExitFeedback::AutoClose;
        }
        match exit_code {
            Some(code) if code != 0 => ExitFeedback::Title(format!(
                "Session '{title}' exited with status {code}."
            )),
            // 原版源码串未翻译，zh_CN 下同样显示英文（translations/*.ts 为 unfinished）。
            _ => ExitFeedback::Hint("Press any keys to exit"),
        }
    }
}

impl ExitDisposition {
    pub fn for_counts(pane_count: usize, tab_count: usize) -> Self {
        if pane_count > 1 {
            ExitDisposition::RemovePane
        } else if tab_count > 1 {
            ExitDisposition::CloseTab
        } else {
            ExitDisposition::CloseWindow
        }
    }
}

/// 搜索命中：网格绝对坐标，`end` 为包含端（与 alacritty 选择语义一致）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SearchMatch {
    start: TermPoint,
    end: TermPoint,
}

/// 大小写不敏感比较：按字符折叠，不改变字符数量。
fn char_eq_fold(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// 一行可搜索文本：`(字符, 网格列)`。跳过宽字符占位单元（原版解码器按
/// 字符宽度推进），并裁掉行尾空白（`PlainTextDecoder` 默认不保留尾随空白）。
fn line_search_cells<T>(term: &Term<T>, line: Line, cols: usize) -> Vec<(char, usize)> {
    let row = &term.grid()[line];
    let mut cells = Vec::with_capacity(cols);
    for col in 0..cols {
        let cell = &row[Column(col)];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        cells.push((cell.c, col));
    }
    while matches!(cells.last(), Some((' ', _))) {
        cells.pop();
    }
    cells
}

/// 逐字符子串匹配，返回 `(起始列, 结束列)`（含结束列）。
/// 与原版 `HistorySearch` 一致：非正则、命中不重叠、可区分大小写。
fn find_cell_matches(
    cells: &[(char, usize)],
    needle: &[char],
    case_sensitive: bool,
) -> Vec<(usize, usize)> {
    if needle.is_empty() || cells.len() < needle.len() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut start = 0;
    while start + needle.len() <= cells.len() {
        let hit = needle.iter().enumerate().all(|(offset, expected)| {
            let actual = cells[start + offset].0;
            if case_sensitive {
                actual == *expected
            } else {
                char_eq_fold(actual, *expected)
            }
        });
        if hit {
            found.push((cells[start].1, cells[start + needle.len() - 1].1));
            // 原版下一个命中从本次结束之后继续，重叠命中会被跳过。
            start += needle.len();
        } else {
            start += 1;
        }
    }
    found
}

/// 遍历整个网格（scrollback + 屏幕），范围与原版 `HistorySearch` 相同。
fn search_term_matches<T>(
    term: &Term<T>,
    cols: usize,
    query: &str,
    case_sensitive: bool,
) -> Vec<SearchMatch> {
    let needle: Vec<char> = query.chars().collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let (top, bottom) = {
        let grid = term.grid();
        (grid.topmost_line().0, grid.bottommost_line().0)
    };
    let mut found = Vec::new();
    for line in top..=bottom {
        let cells = line_search_cells(term, Line(line), cols);
        for (start, end) in find_cell_matches(&cells, &needle, case_sensitive) {
            found.push(SearchMatch {
                start: TermPoint::new(Line(line), Column(start)),
                end: TermPoint::new(Line(line), Column(end)),
            });
        }
    }
    found
}

/// 原版方向语义：向后取严格在锚点之后的命中，向前取严格在锚点之前的命中，
/// 到端点回绕到另一端。锚点由当前命中或光标给出。
fn pick_search_match(
    matches: &[SearchMatch],
    anchor: TermPoint,
    backwards: bool,
) -> Option<SearchMatch> {
    if backwards {
        matches
            .iter()
            .rev()
            .find(|m| m.start < anchor)
            .or_else(|| matches.last())
            .copied()
    } else {
        matches
            .iter()
            .find(|m| m.start > anchor)
            .or_else(|| matches.first())
            .copied()
    }
}

#[derive(Clone)]
enum Notice {
    Title(String),
    ResetTitle,
    Clipboard(String),
    ClipboardLoad(Arc<dyn Fn(&str) -> String + Sync + Send + 'static>),
    ColorRequest(usize, Arc<dyn Fn(VteRgb) -> String + Sync + Send + 'static>),
    TextAreaSizeRequest(Arc<dyn Fn(WindowSize) -> String + Sync + Send + 'static>),
    PtyWrite(String),
    Bell,
    Wakeup,
    CursorBlinkingChange,
    MouseCursorDirty,
    Exit,
}

#[derive(Clone, Default)]
struct Listener(Arc<Mutex<Vec<Notice>>>);

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        let notice = match event {
            TermEvent::Title(title) => Notice::Title(title),
            TermEvent::ResetTitle => Notice::ResetTitle,
            TermEvent::ClipboardStore(_, text) => Notice::Clipboard(text),
            TermEvent::ClipboardLoad(_, fmt) => Notice::ClipboardLoad(fmt),
            TermEvent::ColorRequest(index, fmt) => Notice::ColorRequest(index, fmt),
            TermEvent::TextAreaSizeRequest(fmt) => Notice::TextAreaSizeRequest(fmt),
            TermEvent::PtyWrite(text) => Notice::PtyWrite(text),
            TermEvent::Bell => Notice::Bell,
            TermEvent::Wakeup => Notice::Wakeup,
            TermEvent::CursorBlinkingChange => Notice::CursorBlinkingChange,
            TermEvent::MouseCursorDirty | TermEvent::ChildExit(_) => Notice::MouseCursorDirty,
            TermEvent::Exit => Notice::Exit,
        };
        if let Ok(mut notices) = self.0.lock() {
            // Collapse redundant redraw notifications.
            if notices.len() < 64 {
                notices.push(notice);
            }
        }
    }
}

/// Dimensions passed to alacritty's grid, including scrollback.
struct TermDimensions {
    cols: usize,
    rows: usize,
    history: usize,
}

impl Dimensions for TermDimensions {
    fn total_lines(&self) -> usize {
        self.rows + self.history
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct StyleKey {
    fg: [u8; 4],
    bg: Option<[u8; 4]>,
    bold: bool,
    italic: bool,
    dim: bool,
    underline: bool,
    double_underline: bool,
    strike: bool,
    hidden: bool,
}

fn rgba(scheme_color: crate::theme::Rgb) -> [u8; 4] {
    [scheme_color.r, scheme_color.g, scheme_color.b, 255]
}

fn hsla_from(rgba_value: [u8; 4]) -> gpui_kit::Hsla {
    // 网格里存的是 RGBA；`gpui_kit::hsla` 的四个参数是 H/S/L/A，不能直接传。
    gpui_kit::Rgba {
        r: rgba_value[0] as f32 / 255.0,
        g: rgba_value[1] as f32 / 255.0,
        b: rgba_value[2] as f32 / 255.0,
        a: rgba_value[3] as f32 / 255.0,
    }
    .into()
}

pub struct Terminal {
    term: Term<Listener>,
    parser: Processor,
    listener: Listener,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Option<Box<dyn Child + Send + Sync>>,
    rx: Receiver<Vec<u8>>,
    cols: usize,
    rows: usize,
    history_size: usize,
    exited: bool,
    exit_code: Option<i32>,
    /// 退出处理只执行一次（`process`/EOF/写失败都可能先看到退出）。
    exit_notified: bool,
    /// keep-open 下进程已退出，按任意键关闭本终端。
    waiting_close: bool,
    exit_policy: ExitPolicy,
    exit_handler: Option<ExitHandler>,

    pub settings: Settings,
    pub scheme: ColorScheme,
    pub pane_id: usize,
    pub title: String,
    pub initial_title: Option<String>,
    pub command: Option<Vec<String>>,
    pub workdir: Option<String>,
    focus_handle: FocusHandle,
    bounds: Bounds<Pixels>,
    font_size: f32,
    cell_width: f32,
    line_height: f32,
    /// 创建 Term 时使用的配置，运行期改历史/光标样式时整体写回
    /// （`Term::set_options` 会同步 grid 的历史上限）。
    term_config: TermConfig,
    /// 光标闪烁相位锚点：原版 `_blinkCursorTimer->start()` 在创建、按键、焦点
    /// 变化时重置，使可见相位重新开始。
    blink_anchor: Instant,
    /// 上一次渲染时闪烁是否在计时（有焦点且开启闪烁）；后台任务据此决定是否重绘。
    blink_active: bool,
    blink_task: Task<()>,
    focus_subscriptions: Vec<gpui_kit::Subscription>,
    /// 触控板像素滚动的行累加器，凑满一行才滚动，避免每次事件抖动。
    scroll_accum: f32,
    selecting: bool,
    search_query: String,
    search_case_sensitive: bool,
    /// 上一次 next/prev 的命中：既作为高亮（选中）范围，也作为下一次搜索的锚点。
    search_current: Option<SearchMatch>,
    context_menu: Option<Point<Pixels>>,
    action_handler: Option<ActionHandler>,
}

impl Terminal {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        settings: &Settings,
        scheme: &ColorScheme,
        pane_id: usize,
        launch: LaunchOptions,
        cols: usize,
        rows: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Self> {
        let LaunchOptions {
            command,
            workdir,
            title,
            script,
            exit_policy,
        } = launch;
        let cols = cols.max(2);
        let rows = rows.max(2);
        let pty_size = PtySize {
            rows: rows as u16,
            cols: cols as u16,
            pixel_width: 0,
            pixel_height: 0,
        };
        let system = native_pty_system();
        let pair = system
            .openpty(pty_size)
            .context("creating pseudo terminal")?;
        let shell = settings.effective_shell();
        let mut cmd = match &command {
            Some(args) if !args.is_empty() => {
                let mut builder = CommandBuilder::new(&args[0]);
                for arg in &args[1..] {
                    builder.arg(arg);
                }
                builder
            }
            _ => {
                let mut builder = CommandBuilder::new(&shell);
                builder.arg("-l");
                builder
            }
        };
        let dir = workdir
            .clone()
            .filter(|d| !d.is_empty() && std::path::Path::new(d).is_dir())
            .or_else(|| std::env::var("PWD").ok())
            .unwrap_or_else(|| "/".to_string());
        cmd.cwd(&dir);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("SHELL", &shell);
        let child = pair
            .slave
            .spawn_command(cmd)
            .context("spawning shell")?;
        drop(pair.slave);
        let writer = pair.master.take_writer()?;
        let mut reader = pair.master.try_clone_reader()?;
        let (tx, rx): (Sender<Vec<u8>>, Receiver<Vec<u8>>) = unbounded();
        thread::Builder::new()
            .name("dt-terminal-reader".into())
            .spawn(move || {
                let mut buffer = [0u8; 16 * 1024];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx.send_blocking(buffer[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                let _ = tx.send_blocking(Vec::new());
            })?;

        let mut term_config = TermConfig::default();
        term_config.scrolling_history = settings.history_size;
        term_config.semantic_escape_chars = ",│`|:\"' ()[]{}<>\t".to_string();
        // 原版 TermWidget 构造：setHistorySize + setKeyboardCursorShape +
        // setBlinkingCursor。alacritty 把设置值作为默认光标样式，应用发来的
        // DECSCUSR 会写入 Term 内部的覆盖样式（与原版 cursorChanged 一致）。
        term_config.default_cursor_style = cursor_style_from_settings(settings);
        let term_size = TermDimensions {
            cols,
            rows,
            history: settings.history_size,
        };
        let listener = Listener::default();
        let term = Term::new(term_config.clone(), &term_size, listener.clone());

        let font_size = Self::font_px(settings.font_size);
        let cell_width = font_size * 0.62;
        let line_height = font_size * 1.35;
        let this = Self {
            term,
            parser: Processor::new(),
            listener,
            master: pair.master,
            writer,
            child: Some(child),
            rx,
            cols,
            rows,
            history_size: settings.history_size,
            exited: false,
            exit_code: None,
            exit_notified: false,
            waiting_close: false,
            exit_policy,
            exit_handler: None,
            settings: settings.clone(),
            scheme: scheme.clone(),
            pane_id,
            title: title.clone().unwrap_or_default(),
            initial_title: title,
            command,
            workdir,
            focus_handle: cx.focus_handle(),
            bounds: Bounds {
                origin: Point::new(px(0.), px(0.)),
                size: gpui_kit::size(px(800.), px(600.)),
            },
            font_size,
            cell_width,
            line_height,
            term_config,
            blink_anchor: Instant::now(),
            blink_active: false,
            blink_task: Task::ready(()),
            focus_subscriptions: Vec::new(),
            scroll_accum: 0.0,
            selecting: false,
            search_query: String::new(),
            // 原版 `HistorySearch` 固定 `Qt::CaseSensitive`；复选框默认勾选以保持默认行为一致。
            search_case_sensitive: true,
            search_current: None,
            context_menu: None,
            action_handler: None,
        };
        let mut this = this;
        // 原版 TerminalDisplay 在 focusIn 启动闪烁计时、focusOut 停止并显示实心
        // 光标；分屏里只有获得焦点的终端闪烁。窗口失活由渲染时的
        // `window.is_window_active()` 一并判断。
        let focus_sub = cx.on_focus(&this.focus_handle, window, |this, _window, cx| {
            this.reset_blink();
            cx.notify();
        });
        let blur_sub = cx.on_blur(&this.focus_handle, window, |this, _window, cx| {
            this.reset_blink();
            cx.notify();
        });
        this.focus_subscriptions = vec![focus_sub, blur_sub];
        this.start_blink(window, cx);
        // 原版 TermWidget 构造末尾把 `-C` 脚本直接送入终端；非 keep-open 时
        // payload 里已带 `exit`，脚本跑完即触发自动关闭。
        if let Some(script) = script {
            let payload = exit_policy.script_payload(&script);
            this.write(payload.as_bytes());
        }
        this.focus_handle.focus(window, cx);
        Ok(this)
    }

    pub fn set_exit_handler(&mut self, handler: ExitHandler) {
        self.exit_handler = Some(handler);
    }

    fn font_px(size: i32) -> f32 {
        (size.max(6) as f32) * 1.36 + 1.0
    }

    pub fn set_action_handler(&mut self, handler: ActionHandler) {
        self.action_handler = Some(handler);
    }

    pub fn start_reader(entity: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let weak = entity.downgrade();
        let rx = entity.read(cx).rx.clone();
        let window_handle = window.window_handle();
        cx.spawn(move |cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                while let Ok(bytes) = rx.recv().await {
                    let ended = bytes.is_empty();
                    let result = weak.update(&mut cx, |this, cx| {
                        if !ended {
                            this.process(&bytes, cx);
                        } else {
                            this.mark_exited(cx);
                        }
                        cx.notify();
                    });
                    let _ = cx.update_window(window_handle, |_, window, _| window.refresh());
                    if result.is_err() || ended {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    /// 原版 `_blinkCursorTimer->start()`：重新从可见相位开始计时。
    fn reset_blink(&mut self) {
        self.blink_anchor = Instant::now();
    }

    /// 原版闪烁相位：每 `cursorFlashTime()/2` 翻转一次，初始为可见。
    fn blink_visible(&self) -> bool {
        blink_phase_visible(self.blink_anchor.elapsed().as_millis())
    }

    /// 后台计时任务下一次唤醒的延迟。闪烁进行中精确对齐相位边界（原版计时器
    /// 每半周期触发一次），否则低频轮询，等设置/焦点变化后恢复。
    fn next_blink_delay(&self) -> Duration {
        if !self.blink_active {
            return Duration::from_millis(250);
        }
        let interval = BLINK_INTERVAL_MS as u128;
        let elapsed = self.blink_anchor.elapsed().as_millis();
        let to_boundary = interval - (elapsed % interval);
        Duration::from_millis(to_boundary.max(10) as u64)
    }

    fn start_blink(&mut self, window: &Window, cx: &mut Context<Self>) {
        let window_handle = window.window_handle();
        self.blink_task = cx.spawn(move |weak: gpui_kit::WeakEntity<Self>, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                loop {
                    let delay = match weak.update(&mut cx, |this, _| this.next_blink_delay()) {
                        Ok(delay) => delay,
                        Err(_) => break,
                    };
                    cx.background_executor().timer(delay).await;
                    let alive = weak.update(&mut cx, |this, cx| {
                        // 只在闪烁计时中重绘；相位由 `blink_anchor` 计算，
                        // 不会因任务唤醒时刻漂移而错位。
                        if this.blink_active {
                            cx.notify();
                        }
                    });
                    if alive.is_err() {
                        break;
                    }
                    let _ = cx.update_window(window_handle, |_, window, _| window.refresh());
                }
            }
        });
    }

    fn process(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        if !bytes.is_empty() {
            self.parser.advance(&mut self.term, bytes);
        }
        let notices = match self.listener.0.lock() {
            Ok(mut notices) => std::mem::take(&mut *notices),
            Err(_) => Vec::new(),
        };
        let mut scroll_to_bottom = false;
        for notice in notices {
            match notice {
                Notice::Title(title) => {
                    if self.initial_title.is_none() {
                        self.title = title;
                    }
                }
                Notice::ResetTitle => {
                    if self.initial_title.is_none() {
                        self.title.clear();
                    }
                }
                Notice::Clipboard(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                Notice::ClipboardLoad(fmt) => {
                    let value = cx
                        .read_from_clipboard()
                        .and_then(|item| item.text())
                        .unwrap_or_default();
                    self.write(fmt(&value).as_bytes());
                }
                Notice::ColorRequest(index, fmt) => {
                    let rgb = if index < 16 {
                        let c = self.scheme.colors[index];
                        VteRgb { r: c.r, g: c.g, b: c.b }
                    } else if index == 256 {
                        let c = self.scheme.foreground;
                        VteRgb { r: c.r, g: c.g, b: c.b }
                    } else {
                        let c = self.scheme.background;
                        VteRgb { r: c.r, g: c.g, b: c.b }
                    };
                    self.write(fmt(rgb).as_bytes());
                }
                Notice::TextAreaSizeRequest(fmt) => {
                    let value = fmt(WindowSize {
                        num_lines: self.rows as u16,
                        num_cols: self.cols as u16,
                        cell_width: self.cell_width.round().max(1.0) as u16,
                        cell_height: self.line_height.round().max(1.0) as u16,
                    });
                    self.write(value.as_bytes());
                }
                Notice::PtyWrite(text) => self.write(text.as_bytes()),
                Notice::Bell => {
                    self.title = format!("🔔 {}", self.display_title());
                }
                Notice::Wakeup | Notice::CursorBlinkingChange | Notice::MouseCursorDirty => {
                    scroll_to_bottom = true;
                }
                Notice::Exit => self.exited = true,
            }
        }
        if let Some(child) = self.child.as_mut() {
            if let Ok(Some(status)) = child.try_wait() {
                self.exited = true;
                self.exit_code = Some(status.exit_code() as i32);
            }
        }
        if scroll_to_bottom && self.settings.scroll_on_output && self.term.grid().display_offset() > 0
        {
            self.term.scroll_display(Scroll::Bottom);
        }
        if self.exited {
            self.mark_exited(cx);
        }
    }

    /// 进程退出只处理一次。自动关闭交给窗口回调做 `closeSplit` 收尾；
    /// keep-open 按原版保留终端：非 0 退出改标题，正常退出打印按键提示，
    /// 之后任意按键关闭（原版 `Session::almostFinished` 的按键连接）。
    fn mark_exited(&mut self, cx: &mut Context<Self>) {
        if self.exit_notified {
            return;
        }
        self.exit_notified = true;
        self.exited = true;
        if self.exit_code.is_none() {
            if let Some(child) = self.child.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    self.exit_code = Some(status.exit_code() as i32);
                }
            }
        }
        match self.exit_policy.feedback(&self.display_title(), self.exit_code) {
            ExitFeedback::AutoClose => {
                if let Some(handler) = self.exit_handler.clone() {
                    handler(self.pane_id, self.exit_code, cx);
                }
            }
            ExitFeedback::Title(title) => {
                self.waiting_close = true;
                if self.initial_title.is_none() {
                    self.title = title;
                }
                cx.notify();
            }
            ExitFeedback::Hint(hint) => {
                self.waiting_close = true;
                // 原版 `Session::sendText` 把提示写进终端显示而不是 shell。
                self.parser
                    .advance(&mut self.term, format!("\n{hint}").as_bytes());
                cx.notify();
            }
        }
    }

    fn write(&mut self, data: &[u8]) {
        if self.writer.write_all(data).is_err() {
            self.exited = true;
        }
        let _ = self.writer.flush();
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(2);
        let rows = rows.max(2);
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.term.resize(TermDimensions {
            cols,
            rows,
            history: self.history_size,
        });
        let _ = self.master.resize(PtySize {
            rows: rows as u16,
            cols: cols as u16,
            pixel_width: 0,
            pixel_height: 0,
        });
    }

    fn resize_to_bounds(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.bounds = bounds;
        let cols = ((bounds.size.width / px(self.cell_width)).floor() as usize).max(2);
        let rows = ((bounds.size.height / px(self.line_height)).floor() as usize).max(2);
        if cols != self.cols || rows != self.rows {
            self.resize(cols, rows);
            cx.notify();
        }
    }

    pub fn set_scheme(&mut self, scheme: ColorScheme, cx: &mut Context<Self>) {
        self.scheme = scheme;
        cx.notify();
    }

    pub fn set_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.font_size = Self::font_px(settings.font_size);
        // 原版这些设置都是实时生效的：setKeyboardCursorShape /
        // setBlinkingCursor / setHistorySize（termwidget.cpp:1251-1258, 240-245）。
        let config_changed = sync_term_config(&mut self.term_config, &settings);
        self.history_size = self.term_config.scrolling_history;
        if config_changed {
            // `set_options` 内部调用 `grid.update_history`：缩小时立即丢弃
            // 最旧的行，放大时保留现有内容并放宽上限（与原版 CompactHistory
            // 类型切换一致）。
            self.term.set_options(self.term_config.clone());
        }
        self.settings = settings;
        self.reset_blink();
        cx.notify();
    }

    pub fn display_title(&self) -> String {
        if let Some(title) = &self.initial_title {
            return title.clone();
        }
        if !self.title.is_empty() {
            return self.title.clone();
        }
        format!("{}@{}", whoami(), hostname())
    }

    pub fn working_directory(&self) -> String {
        if let Some(pid) = self.child.as_ref().and_then(|c| c.process_id()) {
            if let Ok(path) = std::fs::read_link(format!("/proc/{pid}/cwd")) {
                return path.to_string_lossy().to_string();
            }
        }
        self.workdir
            .clone()
            .unwrap_or_else(|| std::env::var("HOME").unwrap_or_else(|_| "/".to_string()))
    }

    /// 进程退出状态，由 M3 的“退出后自动关闭/提示”逻辑消费。
    #[allow(dead_code)]
    pub fn is_exited(&self) -> bool {
        self.exited
    }

    /// 同上，留给 M3 的退出码展示。
    #[allow(dead_code)]
    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub fn kill(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
        }
        self.exited = true;
        // 主动关闭由窗口负责移除，不再走退出策略（原版 `_wantedClose`）。
        self.exit_notified = true;
        self.waiting_close = false;
    }

    pub fn set_search(&mut self, query: String, case_sensitive: bool, cx: &mut Context<Self>) {
        if query.is_empty() {
            // 原版 `handleUpdateSearchKeyword`：关键词清空时清除选择与命中锚点。
            self.search_current = None;
            self.term.selection = None;
        }
        self.search_query = query;
        self.search_case_sensitive = case_sensitive;
        cx.notify();
    }

    /// 原版 `TermWidgetPage::handleFindNext/handleFindPrev` → `QTermWidget::search`。
    /// 搜索范围是全历史；next 从上次命中结束处继续，prev 从上次命中开始处往前找，
    /// 到端点回绕；命中后把该行滚到视口顶部并选中（高亮）。
    pub fn find_next(&mut self, backwards: bool, cx: &mut Context<Self>) {
        if self.search_query.is_empty() {
            return;
        }
        let matches = search_term_matches(
            &self.term,
            self.cols,
            &self.search_query,
            self.search_case_sensitive,
        );
        let cursor = self.term.grid().cursor.point;
        let anchor = self
            .search_current
            .map(|found| if backwards { found.start } else { found.end })
            .unwrap_or(cursor);
        let Some(found) = pick_search_match(&matches, anchor, backwards) else {
            // 原版 `noMatchFound`：清除旧选择（搜索框告警态待 dtk-gpui 支持）。
            self.search_current = None;
            self.term.selection = None;
            cx.notify();
            return;
        };
        self.search_current = Some(found);
        self.select_search_match(found);
        self.scroll_search_hit_to_top(found.start.line);
        cx.notify();
    }

    fn select_search_match(&mut self, found: SearchMatch) {
        let mut selection = Selection::new(SelectionType::Simple, found.start, Side::Left);
        selection.update(found.end, Side::Right);
        self.term.selection = Some(selection);
    }

    /// 原版 `ScreenWindow::scrollTo(startLine)`：命中行滚到视口顶部，越界钳制。
    fn scroll_search_hit_to_top(&mut self, line: Line) {
        let history = self.term.grid().history_size() as i32;
        let target = (-line.0).clamp(0, history);
        let current = self.term.grid().display_offset() as i32;
        self.term.scroll_display(Scroll::Delta(target - current));
    }

    fn paste_text(&mut self, text: &str) {
        if self.term.mode().contains(TermMode::BRACKETED_PASTE) {
            self.write(format!("\x1b[200~{text}\x1b[201~").as_bytes());
        } else {
            self.write(text.as_bytes());
        }
    }

    fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.term.selection_to_string() {
            if !text.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
        }
    }

    fn select_all(&mut self) {
        let mut selection = Selection::new(
            SelectionType::Simple,
            TermPoint::new(Line(0), Column(0)),
            Side::Left,
        );
        selection.include_all();
        self.term.selection = Some(selection);
    }

    fn clear(&mut self) {
        self.term.clear_screen(ClearMode::All);
    }

    fn cell_from_position(&self, position: Point<Pixels>) -> (TermPoint, Side) {
        let x = (position.x - self.bounds.origin.x).max(px(0.)).as_f32();
        let y = (position.y - self.bounds.origin.y).max(px(0.)).as_f32();
        let col = (x / self.cell_width).floor() as usize;
        let row = (y / self.line_height).floor() as usize;
        let offset = self.term.grid().display_offset();
        let viewport = alacritty_terminal::index::Point::new(
            row.min(self.rows.saturating_sub(1)),
            Column(col.min(self.cols.saturating_sub(1))),
        );
        let point = alacritty_terminal::term::viewport_to_point(offset, viewport);
        let side = if x - col as f32 * self.cell_width < self.cell_width / 2.0 {
            Side::Left
        } else {
            Side::Right
        };
        (point, side)
    }

    fn mouse_report(&mut self, position: Point<Pixels>, button: u8, press: bool, mods: KeyModifiers) {
        let mode = self.term.mode();
        if !mode.intersects(TermMode::MOUSE_MODE) {
            return;
        }
        let (point, _) = self.cell_from_position(position);
        let vp = self::term_viewport_row(&self.term, point).unwrap_or(0);
        let x = point.column.0 as u16 + 1;
        let y = vp as u16 + 1;
        let bytes = if mode.contains(TermMode::SGR_MOUSE) {
            let cb = if !press { button + 3 } else { button };
            format!("\x1b[<{};{};{}{}", cb, x, y, if press { 'M' } else { 'm' }).into_bytes()
        } else {
            let mut cb = if !press { button + 3 } else { button };
            if mods.shift { cb |= 4; }
            if mods.meta { cb |= 8; }
            if mods.control { cb |= 16; }
            format!("\x1b[M{}{}{}", (cb + 32) as u8 as char, (x + 32) as u8 as char, (y + 32) as u8 as char).into_bytes()
        };
        self.write(&bytes);
    }

    /// 备用屏幕没有回滚区：原版 `TerminalDisplay::wheelEvent` 模拟 Up/Down
    /// 按键（每格 3 个），交给 less/vim 之类的程序自己滚动。
    fn send_scroll_keys(&mut self, lines: i32) {
        let key = if lines > 0 { "Up" } else { "Down" };
        // less/vim 会开启 DECCKM，此时方向键走 SS3；不区分模式会让滚轮
        // 在备用屏幕上完全无效。
        let app_cursor = self.term.mode().contains(TermMode::APP_CURSOR);
        for _ in 0..lines.abs().min(20) {
            if let Some(bytes) = keys::encode_with_mode(key, KeyModifiers::default(), app_cursor)
            {
                self.write(&bytes);
            }
        }
    }

    /// 程序开启鼠标上报时，滚轮按原版编码为 64/65 号按钮（`Vt102Emulation::
    /// sendMouseEvent`：滚轮 cb>=4 时加 0x3c），不滚动本地历史。
    fn wheel_report(&mut self, position: Point<Pixels>, up: bool) {
        let (point, _) = self.cell_from_position(position);
        let vp = self::term_viewport_row(&self.term, point).unwrap_or(0);
        let x = point.column.0 as u16 + 1;
        let y = vp as u16 + 1;
        let cb = if up { 64 } else { 65 };
        let bytes = if self.term.mode().contains(TermMode::SGR_MOUSE) {
            format!("\x1b[<{};{};{}M", cb, x, y).into_bytes()
        } else {
            format!(
                "\x1b[M{}{}{}",
                (cb + 32) as u8 as char,
                (x + 32) as u8 as char,
                (y + 32) as u8 as char
            )
            .into_bytes()
        };
        self.write(&bytes);
    }

    fn action(&self, action: TerminalAction, window: &mut Window, cx: &mut App) {
        if let Some(handler) = &self.action_handler {
            handler(action, window, cx);
        }
    }

    fn matches(&self, shortcut: &str, keystroke: &Keystroke) -> bool {
        keys::matches_shortcut(
            self.settings.shortcut(shortcut),
            &keystroke.key.to_lowercase(),
            keystroke.modifiers.control,
            keystroke.modifiers.shift,
            keystroke.modifiers.alt,
            keystroke.modifiers.platform,
        )
    }

    fn handle_key(
        &mut self,
        event: &gpui_kit::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keystroke = &event.keystroke;
        window.prevent_default();
        cx.stop_propagation();
        // 原版每次按键都会重启闪烁计时，让光标先保持可见半个周期。
        self.reset_blink();
        if keys::is_modifier_key(&keystroke.key) {
            return;
        }

        if self.waiting_close {
            // keep-open 下进程已退出：任意键关闭本终端（原版 keyPressedSignal →
            // Session::finished → onTermClosed）。
            self.action(TerminalAction::ClosePane, window, cx);
            return;
        }

        if self.matches("terminal/copy", keystroke) {
            self.copy_selection(cx);
            return;
        }
        if self.matches("terminal/paste", keystroke) {
            let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
            self.paste_text(&text);
            return;
        }
        if self.matches("terminal/find", keystroke) {
            self.action(TerminalAction::OpenFind, window, cx);
            return;
        }
        if self.matches("terminal/select_all", keystroke) {
            self.select_all();
            cx.notify();
            return;
        }
        if self.matches("terminal/zoom_in", keystroke) {
            self.settings.font_size = (self.settings.font_size + 1).min(48);
            self.font_size = Self::font_px(self.settings.font_size);
            cx.notify();
            return;
        }
        if self.matches("terminal/zoom_out", keystroke) {
            self.settings.font_size = (self.settings.font_size - 1).max(6);
            self.font_size = Self::font_px(self.settings.font_size);
            cx.notify();
            return;
        }
        if self.matches("terminal/default_size", keystroke) {
            self.settings.font_size = 11;
            self.font_size = Self::font_px(self.settings.font_size);
            cx.notify();
            return;
        }
        if self.matches("tab/new_tab", keystroke) {
            self.action(TerminalAction::NewTab, window, cx);
            return;
        }
        if self.matches("tab/close_tab", keystroke) {
            self.action(TerminalAction::ClosePane, window, cx);
            return;
        }
        if self.matches("tab/close_other_tabs", keystroke) {
            self.action(TerminalAction::CloseOtherTabs, window, cx);
            return;
        }
        if self.matches("tab/previous_tab", keystroke) {
            self.action(TerminalAction::PreviousTab, window, cx);
            return;
        }
        if self.matches("tab/next_tab", keystroke) {
            self.action(TerminalAction::NextTab, window, cx);
            return;
        }
        // Ctrl+Shift+1..9: switch to the N-th tab.
        if keystroke.modifiers.control && keystroke.modifiers.shift && !keystroke.modifiers.alt {
            let candidates = [
                keystroke.key.as_str(),
                keystroke.key_char.as_deref().unwrap_or(""),
            ];
            let mut switched = false;
            for candidate in candidates {
                if let Some(digit) = candidate.strip_prefix('f') {
                    if let Ok(n) = digit.parse::<usize>() {
                        if (1..=9).contains(&n) {
                            self.action(TerminalAction::SwitchTab(n - 1), window, cx);
                            switched = true;
                            break;
                        }
                    }
                }
                if let Ok(n) = candidate.parse::<usize>() {
                    if (1..=9).contains(&n) {
                        self.action(TerminalAction::SwitchTab(n - 1), window, cx);
                        switched = true;
                        break;
                    }
                }
            }
            if switched {
                return;
            }
        }
        if self.matches("tab/select_upper_workspace", keystroke)
            || self.matches("tab/select_left_workspace", keystroke)
        {
            self.action(TerminalAction::FocusPaneRelative(-1), window, cx);
            return;
        }
        if self.matches("tab/select_lower_workspace", keystroke)
            || self.matches("tab/select_right_workspace", keystroke)
        {
            self.action(TerminalAction::FocusPaneRelative(1), window, cx);
            return;
        }
        if self.matches("tab/close_other_workspaces", keystroke) {
            self.action(TerminalAction::CloseOtherPanes, window, cx);
            return;
        }
        if self.matches("tab/vertical_split", keystroke) {
            self.action(TerminalAction::NewTerminal { vertical: true }, window, cx);
            return;
        }
        if self.matches("tab/horizontal_split", keystroke) {
            self.action(TerminalAction::NewTerminal { vertical: false }, window, cx);
            return;
        }
        if self.matches("advanced/switch_fullscreen", keystroke) {
            self.action(TerminalAction::ToggleFullscreen, window, cx);
            return;
        }
        if self.matches("advanced/rename_title", keystroke) {
            self.action(TerminalAction::RenameTab, window, cx);
            return;
        }
        if self.matches("advanced/custom_command", keystroke) {
            self.action(TerminalAction::OpenCommands, window, cx);
            return;
        }
        if self.matches("advanced/remote_management", keystroke) {
            self.action(TerminalAction::OpenRemote, window, cx);
            return;
        }
        if self.matches("advanced/display_shortcuts", keystroke) {
            self.action(TerminalAction::OpenHelp, window, cx);
            return;
        }
        let mods = KeyModifiers {
            control: keystroke.modifiers.control,
            shift: keystroke.modifiers.shift,
            alt: keystroke.modifiers.alt,
            meta: keystroke.modifiers.platform,
        };
        let key = if let Some(ch) = keystroke.key_char.as_deref() {
            if !mods.control && !mods.meta {
                ch.to_string()
            } else {
                keystroke.key.clone()
            }
        } else {
            keystroke.key.clone()
        };
        let app_cursor = self.term.mode().contains(TermMode::APP_CURSOR);
        if let Some(bytes) = keys::encode_with_mode(&key, mods, app_cursor) {
            self.write(&bytes);
            // 原版“按键滚动”：按键送到终端后回到最新输出（修饰键除外）。
            if self.settings.scroll_on_key {
                self.term.scroll_display(Scroll::Bottom);
                cx.notify();
            }
        }
    }

    fn resolve_color(&self, color: Color) -> crate::theme::Rgb {
        match color {
            Color::Spec(rgb) => crate::theme::Rgb::new(rgb.r, rgb.g, rgb.b),
            Color::Indexed(i) => {
                if (i as usize) < self.scheme.colors.len() {
                    self.scheme.colors[i as usize]
                } else {
                    self.scheme.foreground
                }
            }
            Color::Named(named) => match named {
                NamedColor::Foreground | NamedColor::BrightForeground => self.scheme.foreground,
                NamedColor::Background => self.scheme.background,
                NamedColor::Cursor => self.scheme.cursor,
                NamedColor::Black => self.scheme.colors[0],
                NamedColor::Red => self.scheme.colors[1],
                NamedColor::Green => self.scheme.colors[2],
                NamedColor::Yellow => self.scheme.colors[3],
                NamedColor::Blue => self.scheme.colors[4],
                NamedColor::Magenta => self.scheme.colors[5],
                NamedColor::Cyan => self.scheme.colors[6],
                NamedColor::White => self.scheme.colors[7],
                NamedColor::BrightBlack => self.scheme.colors[8],
                NamedColor::BrightRed => self.scheme.colors[9],
                NamedColor::BrightGreen => self.scheme.colors[10],
                NamedColor::BrightYellow => self.scheme.colors[11],
                NamedColor::BrightBlue => self.scheme.colors[12],
                NamedColor::BrightMagenta => self.scheme.colors[13],
                NamedColor::BrightCyan => self.scheme.colors[14],
                NamedColor::BrightWhite => self.scheme.colors[15],
                _ => self.scheme.foreground,
            },
        }
    }

    fn build_rows(&self, font: Font, font_size: Pixels, window: &mut Window) -> Vec<ShapedLine> {
        let content = self.term.renderable_content();
        let offset = self.term.grid().display_offset();
        let mut rows: Vec<Vec<alacritty_terminal::grid::Indexed<&Cell>>> =
            Vec::new();
        for cell in content.display_iter {
            // display_iter 给出网格绝对行（滚动到历史时为负），渲染要按视口行分组。
            let Some(viewport) = alacritty_terminal::term::point_to_viewport(offset, cell.point)
            else {
                continue;
            };
            let row = viewport.line;
            while rows.len() <= row {
                rows.push(Vec::new());
            }
            rows[row].push(cell);
        }

        rows.into_iter()
            .map(|cells| {
                let mut text = String::new();
                let mut runs: Vec<TextRun> = Vec::new();
                let mut current: Option<(StyleKey, usize)> = None;
                let bg_default = rgba(self.scheme.background);
                let fg_default = rgba(self.scheme.foreground);

                let push_run = |runs: &mut Vec<TextRun>, key: StyleKey, len: usize| {
                    if len == 0 {
                        return;
                    }
                    let mut run_font = font.clone();
                    if key.bold {
                        run_font = run_font.bold();
                    }
                    if key.italic {
                        run_font = run_font.italic();
                    }
                    let color = hsla_from(key.fg);
                    let underline = if key.double_underline {
                        Some(UnderlineStyle {
                            thickness: px(2.),
                            color: Some(color),
                            wavy: false,
                        })
                    } else if key.underline {
                        Some(UnderlineStyle {
                            thickness: px(1.),
                            color: Some(color),
                            wavy: false,
                        })
                    } else {
                        None
                    };
                    runs.push(TextRun {
                        len,
                        font: run_font,
                        color,
                        background_color: key.bg.map(hsla_from),
                        underline,
                        strikethrough: if key.strike {
                            Some(gpui_kit::StrikethroughStyle {
                                thickness: px(1.),
                                color: Some(color),
                            })
                        } else {
                            None
                        },
                    });
                };

                for cell in cells {
                    if cell.flags.contains(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                        continue;
                    }
                    let inverse = cell.flags.contains(Flags::INVERSE);
                    let mut fg = self.resolve_color(cell.fg);
                    let mut bg = self.resolve_color(cell.bg);
                    if inverse {
                        std::mem::swap(&mut fg, &mut bg);
                    }
                    let mut fg_bytes = rgba(fg);
                    let bg_bytes = rgba(bg);
                    if cell.flags.contains(Flags::DIM) {
                        fg_bytes = rgba(fg.blend(bg, 0.45));
                    }
                    let bg = if bg_bytes == bg_default { None } else { Some(bg_bytes) };
                    let style = StyleKey {
                        fg: fg_bytes,
                        bg,
                        bold: cell.flags.contains(Flags::BOLD | Flags::BOLD_ITALIC | Flags::DIM_BOLD),
                        italic: cell.flags.contains(Flags::ITALIC | Flags::BOLD_ITALIC),
                        dim: cell.flags.contains(Flags::DIM),
                        underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
                        double_underline: cell.flags.contains(Flags::DOUBLE_UNDERLINE),
                        strike: cell.flags.contains(Flags::STRIKEOUT),
                        hidden: cell.flags.contains(Flags::HIDDEN),
                    };
                    let mut chunk = if style.hidden {
                        " ".to_string()
                    } else {
                        let mut s = cell.c.to_string();
                        if let Some(zero) = cell.zerowidth() {
                            for c in zero {
                                s.push(*c);
                            }
                        }
                        s
                    };
                    if chunk.is_empty() {
                        chunk.push(' ');
                    }
                    let len = chunk.len();
                    match current.as_mut() {
                        Some((key, current_len)) if *key == style => {
                            *current_len += len;
                            text.push_str(&chunk);
                        }
                        Some((key, current_len)) => {
                            push_run(&mut runs, *key, *current_len);
                            text.push_str(&chunk);
                            current = Some((style, len));
                        }
                        None => {
                            text.push_str(&chunk);
                            current = Some((style, len));
                        }
                    }
                }
                if let Some((key, len)) = current {
                    push_run(&mut runs, key, len);
                }
                let _ = fg_default;
                if runs.is_empty() {
                    runs.push(TextRun {
                        len: text.len(),
                        font: font.clone(),
                        color: hsla_from(rgba(self.scheme.foreground)),
                        ..Default::default()
                    });
                }
                // `force_width` 语义是**单个字符**的步进宽度（GPUI 内部按
                // `glyph_pos * force_width` 对齐），不是整行宽度；传整行宽会
                // 让超过半行宽的文字被错误地“跳”到屏幕外（路径末尾丢失）。
                window.text_system().shape_line(
                    SharedString::from(text),
                    font_size,
                    &runs,
                    Some(px(self.cell_width)),
                )
            })
            .collect()
    }

    fn selection_rects(&self) -> Vec<(usize, usize, usize, usize)> {
        let Some(selection) = self.term.selection.as_ref() else {
            return Vec::new();
        };
        let Some(range) = selection.to_range(&self.term) else {
            return Vec::new();
        };
        let offset = self.term.grid().display_offset();
        let start = alacritty_terminal::term::point_to_viewport(offset, range.start);
        let end = alacritty_terminal::term::point_to_viewport(offset, range.end);
        let (Some(start), Some(end)) = (start, end) else {
            return Vec::new();
        };
        if range.is_block {
            vec![(
                start.line.min(end.line),
                start.column.min(end.column).0,
                start.line.max(end.line),
                start.column.max(end.column).0.saturating_add(1),
            )]
        } else {
            vec![(
                start.line.min(end.line),
                start.column.0,
                end.line.max(start.line),
                end.column.0.saturating_add(1),
            )]
        }
    }

    fn search_ranges(&self) -> Vec<Vec<(usize, usize)>> {
        let needle: Vec<char> = self.search_query.chars().collect();
        if needle.is_empty() {
            return Vec::new();
        }
        let offset = self.term.grid().display_offset();
        (0..self.rows)
            .map(|row| {
                let line = alacritty_terminal::term::viewport_to_point(
                    offset,
                    alacritty_terminal::index::Point::new(row, Column(0)),
                )
                .line;
                let cells = line_search_cells(&self.term, line, self.cols);
                find_cell_matches(&cells, &needle, self.search_case_sensitive)
            })
            .collect()
    }

    fn paint_context_menu(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        use dtk_gpui::widgets::{TitlebarMenu, TitlebarMenuItem};
        let weak = cx.weak_entity();
        TitlebarMenu::new("terminal-context-menu")
            .items(vec![
                TitlebarMenuItem::new("复制"),
                TitlebarMenuItem::new("粘贴"),
                TitlebarMenuItem::new("全选"),
                TitlebarMenuItem::new("搜索").separator_before(),
                TitlebarMenuItem::new("清除"),
                TitlebarMenuItem::new("新建终端").separator_before(),
                TitlebarMenuItem::new("水平分屏"),
                TitlebarMenuItem::new("垂直分屏"),
                TitlebarMenuItem::new("关闭终端"),
            ])
            .on_item(move |index, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.context_menu = None;
                    match index {
                        0 => this.copy_selection(cx),
                        1 => {
                            let text = cx.read_from_clipboard().and_then(|i| i.text()).unwrap_or_default();
                            this.paste_text(&text);
                        }
                        2 => this.select_all(),
                        3 => this.action(TerminalAction::OpenFind, window, cx),
                        4 => this.clear(),
                        5 => this.action(TerminalAction::NewTerminal { vertical: false }, window, cx),
                        6 => this.action(TerminalAction::NewTerminal { vertical: false }, window, cx),
                        7 => this.action(TerminalAction::NewTerminal { vertical: true }, window, cx),
                        8 => this.action(TerminalAction::ClosePane, window, cx),
                        _ => {}
                    }
                    cx.notify();
                });
            })
            .into_any_element()
    }
}

impl Focusable for Terminal {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let font_family = self.settings.font.clone();
        let face = font(if font_family.trim().is_empty() {
            "Noto Sans Mono".to_string()
        } else {
            font_family
        });
        let font_id = window.text_system().resolve_font(&face);
        let font_px = px(self.font_size);
        self.cell_width = window
            .text_system()
            .ch_advance(font_id, font_px)
            .unwrap_or(font_px * 0.62)
            .as_f32()
            .max(1.0);
        self.line_height = (font_px.as_f32() * 1.38).max(self.cell_width * 1.2);
        let line_height_px = px(self.line_height);
        let rows = self.build_rows(face, font_px, window);
        let selection = self.selection_rects();
        let search = self.search_ranges();
        // 原版仅在窗口特效开启时应用不透明度：`setTermOpacity` 在没有
        // `hasBlurWindow()` 的环境里强制 1.0（termwidget.cpp:1153-1166）。
        let opacity =
            dtk_gpui::widgets::window_effects::effective_opacity(self.settings.opacity);
        let background = theme::terminal_background(&self.scheme, opacity);
        let selection_color = hsla_from([
            self.scheme.colors[4].r,
            self.scheme.colors[4].g,
            self.scheme.colors[4].b,
            90,
        ]);
        let search_color = hsla(1.0, 0.75, 0.15, 0.35);
        // 原版光标：形状/闪烁来自设置（DECSCUSR 可覆盖），只有获得焦点的
        // TerminalDisplay 才闪烁；失焦时画实心（块光标改为描边）。
        let focused = self.focus_handle.is_focused(window) && window.is_window_active();
        let cursor_style = self.term.cursor_style();
        let blinking = cursor_style.blinking;
        self.blink_active = blinking && focused;
        let blink_visible = self.blink_visible();
        let cursor = {
            let content = self.term.renderable_content();
            alacritty_terminal::term::point_to_viewport(
                self.term.grid().display_offset(),
                content.cursor.point,
            )
            .map(|p| (p.line, p.column, content.cursor.shape))
        };
        // 0=方块 1=下划线 2=I 型 3=粗下划线（原版四种，alacritty 没有粗下划线，
        // 用它自己的样式时按设置值区分粗细）。
        let default_style = cursor_style_from_settings(&self.settings);
        let cursor_kind = if cursor_style == default_style {
            self.settings.cursor_shape.clamp(0, 3)
        } else {
            match cursor_style.shape {
                VteCursorShape::Block | VteCursorShape::HollowBlock => 0,
                VteCursorShape::Underline => 1,
                VteCursorShape::Beam => 2,
                VteCursorShape::Hidden => -1,
            }
        };
        let show_cursor = match cursor {
            Some((_, _, VteCursorShape::Hidden)) => false,
            Some(_) => cursor_kind >= 0 && (!blinking || !focused || blink_visible),
            None => false,
        };
        let cursor_color = self.scheme.cursor.hsla();
        let weak = cx.weak_entity();
        let cell_width = self.cell_width;
        let row_height = self.line_height;
        let cols = self.cols;

        let canvas_element = canvas(
            move |bounds, _window, cx| {
                let _ = weak.update(cx, |this, cx| this.resize_to_bounds(bounds, cx));
                bounds
            },
            move |bounds, _, window, cx| {
                // 背景由外层 root div 的 `.bg(background)` 负责：canvas 里再铺
                // 一层同色会让半透明背景叠加两次（不透明度越叠越深）。
                // 原版 drawTextFragment 先画光标再画字符（块光标下字符仍以
                // 前景色覆盖在光标上）；闪烁隐藏相位只跳过光标本身。
                if show_cursor {
                    if let Some((row, col, _)) = cursor {
                        if row < (bounds.size.height.as_f32() / row_height.max(1.0)) as usize {
                            let x = bounds.origin.x + px(col.0 as f32 * cell_width);
                            let y = bounds.origin.y + px(row as f32 * row_height);
                            let cell = Bounds {
                                origin: Point::new(x, y),
                                size: size(px(cell_width), line_height_px),
                            };
                            match cursor_kind {
                                // 方块：有焦点实心填充，失焦描边（TerminalDisplay::drawCursor）。
                                0 if focused => window.paint_quad(fill(cell, cursor_color)),
                                0 => window.paint_quad(gpui_kit::outline(
                                    cell,
                                    cursor_color,
                                    gpui_kit::BorderStyle::Solid,
                                )),
                                // 下划线：1px 底边。
                                1 => window.paint_quad(fill(
                                    Bounds {
                                        origin: Point::new(x, y + line_height_px - px(1.)),
                                        size: size(px(cell_width), px(1.)),
                                    },
                                    cursor_color,
                                )),
                                // I 型：1px 左边竖线。
                                2 => window.paint_quad(fill(
                                    Bounds {
                                        origin: Point::new(x, y),
                                        size: size(px(1.), line_height_px),
                                    },
                                    cursor_color,
                                )),
                                // 粗下划线：底部 min(4px, 行高) 的厚条。
                                _ => {
                                    let thickness = px(line_height_px.as_f32().min(4.0));
                                    window.paint_quad(fill(
                                        Bounds {
                                            origin: Point::new(
                                                x,
                                                y + line_height_px - thickness,
                                            ),
                                            size: size(px(cell_width), thickness),
                                        },
                                        cursor_color,
                                    ));
                                }
                            }
                        }
                    }
                }
                for (row, line) in rows.iter().enumerate() {
                    let origin = Point::new(
                        bounds.origin.x,
                        bounds.origin.y + px(row_height * row as f32),
                    );
                    let _ = line.paint(origin, line_height_px, TextAlign::Left, None, window, cx);
                }
                for (row, ranges) in search.iter().enumerate() {
                    for (start, end) in ranges {
                        let rect = Bounds {
                            origin: Point::new(
                                bounds.origin.x + px(*start as f32 * cell_width),
                                bounds.origin.y + px(row as f32 * row_height),
                            ),
                            size: size(px((end + 1 - start) as f32 * cell_width), line_height_px),
                        };
                        window.paint_quad(fill(rect, search_color));
                    }
                }
                // 选中的命中（上一次 next/prev 结果）画在黄色搜索高亮之上。
                for (start_row, start_col, end_row, end_col) in selection {
                    for row in start_row..=end_row {
                        if row >= (bounds.size.height.as_f32() / row_height) as usize {
                            break;
                        }
                        let x = bounds.origin.x + px(start_col as f32 * cell_width);
                        let width = if start_row == end_row {
                            px((end_col.saturating_sub(start_col)) as f32 * cell_width)
                        } else {
                            px((cols.saturating_sub(start_col)) as f32 * cell_width)
                        };
                        let y = bounds.origin.y + px(row as f32 * row_height);
                        window.paint_quad(fill(
                            Bounds {
                                origin: Point::new(x, y),
                                size: size(width, line_height_px),
                            },
                            selection_color,
                        ));
                    }
                }
            },
        )
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.));

        let mut root = div()
            .id(("terminal", self.pane_id))
            .flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .bg(background)
            .track_focus(&self.focus_handle)
            .child(canvas_element);

        if let Some(position) = self.context_menu {
            root = root.child(
                div()
                    .absolute()
                    .left(position.x)
                    .top(position.y)
                    .child(self.paint_context_menu(window, cx)),
            );
        }

        root.on_key_down(cx.listener(Self::handle_key))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.context_menu = None;
                this.focus_handle.focus(window, cx);
                let mods = KeyModifiers {
                    control: event.modifiers.control,
                    shift: event.modifiers.shift,
                    alt: event.modifiers.alt,
                    meta: event.modifiers.platform,
                };
                if this.term.mode().intersects(TermMode::MOUSE_MODE) {
                    this.mouse_report(event.position, 0, true, mods);
                    return;
                }
                let (point, side) = this.cell_from_position(event.position);
                let ty = match event.click_count {
                    0..=1 => SelectionType::Simple,
                    2 => SelectionType::Semantic,
                    _ => SelectionType::Lines,
                };
                this.term.selection = Some(Selection::new(ty, point, side));
                this.selecting = true;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Middle, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    this.paste_text(&text);
                }
                let _ = event;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.focus_handle.focus(window, cx);
                let mods = KeyModifiers {
                    control: event.modifiers.control,
                    shift: event.modifiers.shift,
                    alt: event.modifiers.alt,
                    meta: event.modifiers.platform,
                };
                this.mouse_report(event.position, 2, true, mods);
                if !this.term.mode().intersects(TermMode::MOUSE_MODE) {
                    let parent = window.bounds().origin;
                    this.context_menu = Some(Point::new(
                        event.position.x - parent.x,
                        event.position.y - parent.y,
                    ));
                }
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let mods = KeyModifiers {
                    control: event.modifiers.control,
                    shift: event.modifiers.shift,
                    alt: event.modifiers.alt,
                    meta: event.modifiers.platform,
                };
                if let Some(button) = event.pressed_button {
                    let btn = match button {
                        MouseButton::Left => 0,
                        MouseButton::Middle => 1,
                        MouseButton::Right => 2,
                        _ => 0,
                    };
                    this.mouse_report(event.position, btn, true, mods);
                }
                if this.selecting {
                    let (point, side) = this.cell_from_position(event.position);
                    if let Some(selection) = this.term.selection.as_mut() {
                        selection.update(point, side);
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, event: &MouseUpEvent, _, cx| {
                let mods = KeyModifiers {
                    control: event.modifiers.control,
                    shift: event.modifiers.shift,
                    alt: event.modifiers.alt,
                    meta: event.modifiers.platform,
                };
                this.mouse_report(event.position, 0, false, mods);
                if this.selecting {
                    this.selecting = false;
                    if this.settings.auto_copy_selection {
                        this.copy_selection(cx);
                    }
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Right, cx.listener(|this, event: &MouseUpEvent, _, _cx| {
                let mods = KeyModifiers {
                    control: event.modifiers.control,
                    shift: event.modifiers.shift,
                    alt: event.modifiers.alt,
                    meta: event.modifiers.platform,
                };
                this.mouse_report(event.position, 2, false, mods);
            }))
            .on_scroll(cx.listener(|this, event: &gpui_kit::ScrollEvent, window, cx| {
                this.reset_blink();
                let dy = match event.delta {
                    gpui_kit::ScrollDelta::Pixels(point) => point.y.as_f32(),
                    gpui_kit::ScrollDelta::Lines(point) => point.y,
                };
                let focused =
                    this.focus_handle.is_focused(window) && window.is_window_active();
                // 原版 TermWidget::wheelEvent：只有获得焦点的终端把 Ctrl+滚轮
                // 用于缩放（且要求恰好 Ctrl，不带其他修饰键）；其余情况
                // TerminalDisplay 不再滚动历史。
                if event.modifiers.control
                    && !event.modifiers.shift
                    && !event.modifiers.alt
                    && !event.modifiers.platform
                {
                    if focused && this.settings.ctrl_scroll_zoom && dy != 0.0 {
                        // 原版 zoomIn/zoomOut：滚轮向上放大、向下缩小，步长 1。
                        let delta = if dy > 0.0 { 1 } else { -1 };
                        this.settings.font_size = (this.settings.font_size + delta).clamp(6, 48);
                        this.font_size = Self::font_px(this.settings.font_size);
                        cx.notify();
                    }
                    return;
                }
                let lines =
                    wheel_scroll_lines(&event.delta, this.line_height, &mut this.scroll_accum);
                if lines == 0 {
                    return;
                }
                if this.term.mode().intersects(TermMode::MOUSE_MODE) {
                    // 程序要鼠标事件：上报滚轮，不滚动本地回滚区。
                    this.wheel_report(event.position, lines > 0);
                } else if this.term.mode().contains(TermMode::ALT_SCREEN) {
                    // 备用屏幕（less/vim）没有回滚：发送方向键。
                    this.send_scroll_keys(lines);
                } else {
                    this.term.scroll_display(Scroll::Delta(lines));
                }
                cx.notify();
            }))
    }
}

fn whoami() -> String {
    std::env::var("USER").unwrap_or_else(|_| "user".to_string())
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "localhost".to_string())
}

/// Convert an absolute terminal point to a viewport row (0-based).
pub fn term_viewport_row<T>(term: &Term<T>, point: TermPoint) -> Option<usize> {
    let p = alacritty_terminal::term::point_to_viewport(term.grid().display_offset(), point)?;
    Some(p.line)
}

/// 光标闪烁半周期。原版计时器周期是 `QApplication::cursorFlashTime()/2`，
/// 桌面默认 `cursorFlashTime` 为 1000ms。
const BLINK_INTERVAL_MS: u64 = 500;

/// 闪烁相位：0 开始可见，每半周期翻转（原版 `_cursorBlinking` 初始为 false，
/// 即先显示后隐藏）。
fn blink_phase_visible(elapsed_ms: u128) -> bool {
    (elapsed_ms / BLINK_INTERVAL_MS as u128) % 2 == 0
}

/// 设置里的光标形状 0..3（原版 `advanced.cursor.cursor_shape`，buttongroup
/// 顺序 ▐ _ | ▂）映射到 alacritty 的形状。alacritty 没有粗下划线，映射为
/// Underline，绘制时按设置值加粗。
fn cursor_shape_from_setting(shape: i32) -> VteCursorShape {
    match shape {
        1 => VteCursorShape::Underline,
        2 => VteCursorShape::Beam,
        3 => VteCursorShape::Underline,
        _ => VteCursorShape::Block,
    }
}

fn cursor_style_from_settings(settings: &Settings) -> VteCursorStyle {
    VteCursorStyle {
        shape: cursor_shape_from_setting(settings.cursor_shape),
        blinking: settings.cursor_blink,
    }
}

/// 把设置同步进 Term 配置；返回是否需要 `Term::set_options`。
fn sync_term_config(config: &mut TermConfig, settings: &Settings) -> bool {
    sync_term_config_values(
        config,
        settings.history_size,
        settings.cursor_shape,
        settings.cursor_blink,
    )
}

fn sync_term_config_values(
    config: &mut TermConfig,
    history_size: usize,
    cursor_shape: i32,
    cursor_blink: bool,
) -> bool {
    let mut changed = false;
    let cursor_style = VteCursorStyle {
        shape: cursor_shape_from_setting(cursor_shape),
        blinking: cursor_blink,
    };
    if config.default_cursor_style != cursor_style {
        config.default_cursor_style = cursor_style;
        changed = true;
    }
    if config.scrolling_history != history_size {
        config.scrolling_history = history_size;
        changed = true;
    }
    changed
}

/// 滚轮增量换算成带符号行数：正值向历史回滚（滚轮向上）。
/// gpui X11 后端一格滚轮 = `ScrollDelta::Lines(3)`；原版 QScrollBar 单步为 1、
/// 每格滚动 `wheelScrollLines`（默认 3）行，两者一致。触控板的像素增量按
/// 行高累加，凑满整行才滚动。
fn wheel_scroll_lines(
    delta: &gpui_kit::ScrollDelta,
    cell_height: f32,
    accum: &mut f32,
) -> i32 {
    let dy = match delta {
        gpui_kit::ScrollDelta::Pixels(point) => point.y.as_f32() / cell_height.max(1.0),
        // 忽略水平滚动：原版 wheelEvent 只处理垂直方向。
        gpui_kit::ScrollDelta::Lines(point) => point.y,
    };
    if !dy.is_finite() || dy == 0.0 {
        return 0;
    }
    *accum += dy;
    let lines = accum.trunc() as i32;
    *accum -= lines as f32;
    lines
}

#[cfg(test)]
mod exit_policy_tests {
    use super::{ExitDisposition, ExitFeedback, ExitPolicy};

    #[test]
    fn exit_policy_defaults_to_auto_close() {
        let policy = ExitPolicy::default();
        assert!(policy.auto_close());
        assert!(!policy.keep_open);
    }

    #[test]
    fn exit_policy_keep_open_keeps_terminal() {
        let policy = ExitPolicy::new(true);
        assert!(!policy.auto_close());
        // 单分屏、单标签也不收尾：原版 keep-open 等按键。
        assert_eq!(policy.disposition(1, 1), None);
        assert_eq!(policy.disposition(2, 3), None);
    }

    #[test]
    fn exit_policy_auto_close_disposition_matches_close_split() {
        let policy = ExitPolicy::new(false);
        // 页面还有分屏：只移除该分屏。
        assert_eq!(policy.disposition(2, 1), Some(ExitDisposition::RemovePane));
        assert_eq!(policy.disposition(3, 4), Some(ExitDisposition::RemovePane));
        // 页面最后一个终端、还有其它标签：关闭标签。
        assert_eq!(policy.disposition(1, 2), Some(ExitDisposition::CloseTab));
        // 最后一个标签：关闭窗口。
        assert_eq!(policy.disposition(1, 1), Some(ExitDisposition::CloseWindow));
    }

    #[test]
    fn exit_policy_script_appends_exit_unless_keep_open() {
        assert_eq!(
            ExitPolicy::new(false).script_payload("echo hi"),
            "echo hi\nexit\n"
        );
        assert_eq!(
            ExitPolicy::new(true).script_payload("echo hi"),
            "echo hi\n"
        );
    }

    #[test]
    fn exit_policy_feedback_matches_session_done() {
        // 自动关闭：直接 finished，无提示。
        assert_eq!(
            ExitPolicy::new(false).feedback("Terminal", Some(1)),
            ExitFeedback::AutoClose
        );
        // keep-open + 非 0：原版改会话标题，含退出码。
        assert_eq!(
            ExitPolicy::new(true).feedback("Terminal", Some(2)),
            ExitFeedback::Title("Session 'Terminal' exited with status 2.".to_string())
        );
        // keep-open + 0/未知：打印按键退出提示。
        assert_eq!(
            ExitPolicy::new(true).feedback("Terminal", Some(0)),
            ExitFeedback::Hint("Press any keys to exit")
        );
        assert_eq!(
            ExitPolicy::new(true).feedback("Terminal", None),
            ExitFeedback::Hint("Press any keys to exit")
        );
    }
}

#[cfg(test)]
mod search_tests {
    use super::{
        Listener, SearchMatch, char_eq_fold, find_cell_matches, pick_search_match,
        search_term_matches,
    };
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line, Point};
    use alacritty_terminal::term::{Config as TermConfig, Term};
    use alacritty_terminal::vte::ansi::Processor;

    fn cells(text: &str) -> Vec<(char, usize)> {
        text.chars()
            .enumerate()
            .map(|(index, c)| (c, index))
            .collect()
    }

    fn needle(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    fn found(line: i32, col: usize, len: usize) -> SearchMatch {
        SearchMatch {
            start: Point::new(Line(line), Column(col)),
            end: Point::new(Line(line), Column(col + len - 1)),
        }
    }

    #[test]
    fn search_matches_substring_without_overlap() {
        let hay = cells("aaaa");
        assert_eq!(
            find_cell_matches(&hay, &needle("aa"), true),
            vec![(0, 1), (2, 3)]
        );
        assert!(find_cell_matches(&hay, &needle("aaaaa"), true).is_empty());
        assert!(find_cell_matches(&hay, &needle(""), true).is_empty());
    }

    #[test]
    fn search_case_sensitivity_option() {
        let hay = cells("Hello hello");
        assert_eq!(
            find_cell_matches(&hay, &needle("hello"), true),
            vec![(6, 10)]
        );
        assert_eq!(
            find_cell_matches(&hay, &needle("hello"), false),
            vec![(0, 4), (6, 10)]
        );
        assert!(char_eq_fold('Ä', 'ä'));
        assert!(!char_eq_fold('Ä', 'b'));
    }

    #[test]
    fn search_maps_wide_chars_to_grid_columns() {
        // 宽字符占位单元已跳过：字符序列第 3 个（a）在网格列 4。
        let hay = vec![('中', 0), ('文', 2), ('a', 4), ('b', 5)];
        assert_eq!(find_cell_matches(&hay, &needle("ab"), true), vec![(4, 5)]);
        assert_eq!(find_cell_matches(&hay, &needle("中文"), true), vec![(0, 2)]);
    }

    #[test]
    fn search_trims_trailing_blank_cells() {
        let mut hay = cells("abc   ");
        while matches!(hay.last(), Some((' ', _))) {
            hay.pop();
        }
        assert!(find_cell_matches(&hay, &needle("abc   "), true).is_empty());
        assert_eq!(find_cell_matches(&hay, &needle("abc"), true), vec![(0, 2)]);
    }

    #[test]
    fn search_next_and_prev_wrap_across_history() {
        // 历史行 -3 也在候选里：搜索范围是全历史而非视口。
        let matches = vec![found(-3, 2, 3), found(0, 1, 3), found(1, 4, 3)];
        let cursor = Point::new(Line(0), Column(0));

        // next 从光标之后开始：命中 (0,1)。
        assert_eq!(pick_search_match(&matches, cursor, false), Some(matches[1]));
        // 从最后一处 next：回绕到最早一处。
        assert_eq!(
            pick_search_match(&matches, matches[2].end, false),
            Some(matches[0])
        );
        // prev 从光标往前：先命中历史里较早的一处。
        assert_eq!(pick_search_match(&matches, cursor, true), Some(matches[0]));
        // 从中间命中 prev：取前一处。
        assert_eq!(
            pick_search_match(&matches, matches[1].start, true),
            Some(matches[0])
        );
        // 从最早一处 prev：回绕到最后一处。
        assert_eq!(
            pick_search_match(&matches, matches[0].start, true),
            Some(matches[2])
        );
    }

    #[test]
    fn search_next_starts_after_current_match_end() {
        // 原版 next 从 endColumn+1 开始，紧邻的命中算下一个。
        let matches = vec![found(0, 5, 2), found(0, 7, 2)];
        assert_eq!(
            pick_search_match(&matches, matches[0].end, false),
            Some(matches[1])
        );
    }

    struct TestDimensions {
        screen: usize,
        columns: usize,
        history: usize,
    }

    impl Dimensions for TestDimensions {
        fn total_lines(&self) -> usize {
            self.screen + self.history
        }

        fn screen_lines(&self) -> usize {
            self.screen
        }

        fn columns(&self) -> usize {
            self.columns
        }
    }

    #[test]
    fn search_scans_scrollback_history() {
        let dimensions = TestDimensions {
            screen: 2,
            columns: 20,
            history: 10,
        };
        let config = TermConfig {
            scrolling_history: dimensions.history,
            ..TermConfig::default()
        };
        let mut term = Term::new(config, &dimensions, Listener::default());
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, b"alpha\r\nbeta\r\ngamma");

        // alpha 已被顶进 scrollback（Line(-1)），仍能被找到。
        let matches = search_term_matches(&term, dimensions.columns, "alpha", true);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].start, Point::new(Line(-1), Column(0)));

        let matches = search_term_matches(&term, dimensions.columns, "gamma", true);
        assert_eq!(matches, vec![found(1, 0, 5)]);
    }
}

#[cfg(test)]
mod cursor_scroll_tests {
    use super::{
        BLINK_INTERVAL_MS, blink_phase_visible, cursor_shape_from_setting, sync_term_config_values,
        wheel_scroll_lines,
    };
    use alacritty_terminal::term::Config as TermConfig;
    use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};
    use gpui_kit::{Point, ScrollDelta, px};

    #[test]
    fn blink_phase_starts_visible_and_flips_each_half_period() {
        let half = BLINK_INTERVAL_MS as u128;
        assert!(blink_phase_visible(0));
        assert!(blink_phase_visible(half - 1));
        assert!(!blink_phase_visible(half));
        assert!(!blink_phase_visible(half * 2 - 1));
        assert!(blink_phase_visible(half * 2));
    }

    #[test]
    fn cursor_shape_setting_maps_all_four_options() {
        assert_eq!(cursor_shape_from_setting(0), CursorShape::Block);
        assert_eq!(cursor_shape_from_setting(1), CursorShape::Underline);
        assert_eq!(cursor_shape_from_setting(2), CursorShape::Beam);
        // 粗下划线 alacritty 没有对应形状，用 Underline 加粗绘制。
        assert_eq!(cursor_shape_from_setting(3), CursorShape::Underline);
        // 越界值回退方块，避免旧配置里的脏值。
        assert_eq!(cursor_shape_from_setting(9), CursorShape::Block);
    }

    #[test]
    fn wheel_notch_scrolls_three_lines_per_notch() {
        let mut accum = 0.0;
        // gpui X11 一格滚轮 = Lines(3)，原版每格 3 行。
        assert_eq!(
            wheel_scroll_lines(&ScrollDelta::Lines(Point::new(0.0, 3.0)), 20.0, &mut accum),
            3
        );
        assert_eq!(
            wheel_scroll_lines(&ScrollDelta::Lines(Point::new(0.0, -3.0)), 20.0, &mut accum),
            -3
        );
        // 水平滚动原版忽略。
        assert_eq!(
            wheel_scroll_lines(&ScrollDelta::Lines(Point::new(3.0, 0.0)), 20.0, &mut accum),
            0
        );
    }

    #[test]
    fn pixel_scroll_accumulates_to_whole_lines() {
        let mut accum = 0.0;
        let pixel = |h: f32| ScrollDelta::Pixels(Point::new(px(0.), px(h)));
        // 行高 20：9px 不足半行，两次仍不足一行，第三次凑满 1 行。
        assert_eq!(wheel_scroll_lines(&pixel(9.0), 20.0, &mut accum), 0);
        assert_eq!(wheel_scroll_lines(&pixel(9.0), 20.0, &mut accum), 0);
        assert_eq!(wheel_scroll_lines(&pixel(9.0), 20.0, &mut accum), 1);
        // 反向滚动把剩余小数抵消回去。
        assert_eq!(wheel_scroll_lines(&pixel(-20.0), 20.0, &mut accum), 0);
    }

    #[test]
    fn changing_settings_requires_term_reconfigure() {
        let mut config = TermConfig::default();
        config.scrolling_history = 5000;
        // 默认块光标 + 不闪烁，与 TermConfig 默认光标样式一致。
        assert!(!sync_term_config_values(&mut config, 5000, 0, false));
        assert!(sync_term_config_values(&mut config, 2000, 0, false));
        assert_eq!(config.scrolling_history, 2000);
        assert!(sync_term_config_values(&mut config, 2000, 2, false));
        assert_eq!(
            config.default_cursor_style,
            CursorStyle {
                shape: CursorShape::Beam,
                blinking: false,
            }
        );
    }
}
