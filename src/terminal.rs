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
use alacritty_terminal::term::cell::Cell;
use alacritty_terminal::vte::ansi::{
    ClearMode, Color, Handler, NamedColor, Processor, Rgb as VteRgb,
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
    hsla(
        rgba_value[0] as f32 / 255.0,
        rgba_value[1] as f32 / 255.0,
        rgba_value[2] as f32 / 255.0,
        rgba_value[3] as f32 / 255.0,
    )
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
    cursor_visible: bool,
    blink_task: Task<()>,
    selecting: bool,
    search_query: String,
    search_case_sensitive: bool,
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
        let term_size = TermDimensions {
            cols,
            rows,
            history: settings.history_size,
        };
        let listener = Listener::default();
        let term = Term::new(term_config, &term_size, listener.clone());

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
            cursor_visible: true,
            blink_task: Task::ready(()),
            selecting: false,
            search_query: String::new(),
            search_case_sensitive: false,
            context_menu: None,
            action_handler: None,
        };
        let mut this = this;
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

    fn start_blink(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.settings.cursor_blink {
            return;
        }
        let window_handle = window.window_handle();
        self.blink_task = cx.spawn(move |weak: gpui_kit::WeakEntity<Self>, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(530))
                        .await;
                    let alive = weak.update(&mut cx, |this, cx| {
                        this.cursor_visible = !this.cursor_visible;
                        cx.notify();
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
        self.settings = settings;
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
        self.search_query = query;
        self.search_case_sensitive = case_sensitive;
        cx.notify();
    }

    pub fn find_next(&mut self, backwards: bool, cx: &mut Context<Self>) {
        if self.search_query.is_empty() {
            return;
        }
        let needle = if self.search_case_sensitive {
            self.search_query.clone()
        } else {
            self.search_query.to_lowercase()
        };
        let offset = self.term.grid().display_offset();
        let lines = self.rows;
        let cols = self.cols;
        let mut matches = Vec::new();
        for row in 0..lines {
            let mut text = String::new();
            for col in 0..cols {
                let point = alacritty_terminal::term::viewport_to_point(
                    offset,
                    alacritty_terminal::index::Point::new(row, Column(col)),
                );
                text.push(self.term.grid()[point].c);
            }
            let haystack = if self.search_case_sensitive {
                text.clone()
            } else {
                text.to_lowercase()
            };
            let mut start = 0;
            while let Some(pos) = haystack[start..].find(&needle) {
                let byte = start + pos;
                let col = text[..byte].chars().count();
                matches.push((row, col));
                start = byte + needle.len().max(1);
                if matches.len() > 10000 {
                    break;
                }
            }
        }
        if matches.is_empty() {
            return;
        }
        let cursor = self.term.grid().cursor.point;
        let cursor_row = self::term_viewport_row(&self.term, cursor).unwrap_or(0);
        let cursor_col = cursor.column.0;
        let chosen = if backwards {
            matches
                .iter()
                .rev()
                .find(|(r, c)| *r < cursor_row || (*r == cursor_row && *c < cursor_col))
                .or_else(|| matches.last())
                .copied()
        } else {
            matches
                .iter()
                .find(|(r, c)| *r > cursor_row || (*r == cursor_row && *c > cursor_col))
                .or_else(|| matches.first())
                .copied()
        };
        if let Some((row, col)) = chosen {
            let point = alacritty_terminal::term::viewport_to_point(offset, alacritty_terminal::index::Point::new(row, Column(col)));
            self.term.grid_mut().cursor.point = point;
            self.term.scroll_display(Scroll::Bottom);
            cx.notify();
        }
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

    fn scroll_by(&mut self, lines: i32, cx: &mut Context<Self>) {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            let key = if lines > 0 { "Up" } else { "Down" };
            for _ in 0..lines.abs().min(20) {
                if let Some(bytes) = keys::encode(key, KeyModifiers::default()) {
                    self.write(&bytes);
                }
            }
        } else {
            self.term.scroll_display(Scroll::Delta(lines.max(-10000).min(10000)));
        }
        cx.notify();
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
        if let Some(bytes) = keys::encode(&key, mods) {
            self.write(&bytes);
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
        use alacritty_terminal::term::cell::Flags;

        let content = self.term.renderable_content();
        let mut rows: Vec<Vec<alacritty_terminal::grid::Indexed<&Cell>>> =
            Vec::new();
        for cell in content.display_iter {
            let row = cell.point.line.0;
            if row < 0 {
                continue;
            }
            let row = row as usize;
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
        if self.search_query.is_empty() {
            return Vec::new();
        }
        let needle = if self.search_case_sensitive {
            self.search_query.clone()
        } else {
            self.search_query.to_lowercase()
        };
        if needle.is_empty() {
            return Vec::new();
        }
        (0..self.rows)
            .map(|row| {
                let mut text = String::new();
                for col in 0..self.cols {
                    let point = alacritty_terminal::term::viewport_to_point(
                        self.term.grid().display_offset(),
                        alacritty_terminal::index::Point::new(row, Column(col)),
                    );
                    text.push(self.term.grid()[point].c);
                }
                let haystack = if self.search_case_sensitive {
                    text.clone()
                } else {
                    text.to_lowercase()
                };
                let mut ranges = Vec::new();
                let mut start = 0;
                while let Some(pos) = haystack[start..].find(&needle) {
                    let byte = start + pos;
                    let col = text[..byte].chars().count();
                    ranges.push((col, col + needle.chars().count()));
                    start = byte + needle.len().max(1);
                }
                ranges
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
        let background = theme::terminal_background(&self.scheme, self.settings.opacity);
        let selection_color = hsla(
            self.scheme.colors[4].r as f32 / 255.0,
            self.scheme.colors[4].g as f32 / 255.0,
            self.scheme.colors[4].b as f32 / 255.0,
            0.35,
        );
        let search_color = hsla(1.0, 0.75, 0.15, 0.35);
        let cursor = {
            let content = self.term.renderable_content();
            let shape = content.cursor.shape;
            alacritty_terminal::term::point_to_viewport(
                self.term.grid().display_offset(),
                content.cursor.point,
            )
            .map(|p| (p.line, p.column, shape))
        };
        let cursor_color = self.scheme.cursor.hsla();
        let show_cursor = self.settings.cursor_shape != 3
            && (!self.settings.cursor_blink || self.cursor_visible)
            && !self.context_menu.is_some();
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
                window.paint_quad(fill(bounds, background));
                for (row, line) in rows.iter().enumerate() {
                    let origin = Point::new(
                        bounds.origin.x,
                        bounds.origin.y + px(row_height * row as f32),
                    );
                    let _ = line.paint(origin, line_height_px, TextAlign::Left, None, window, cx);
                }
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
                for (row, ranges) in search.iter().enumerate() {
                    for (start, end) in ranges {
                        let rect = Bounds {
                            origin: Point::new(
                                bounds.origin.x + px(*start as f32 * cell_width),
                                bounds.origin.y + px(row as f32 * row_height),
                            ),
                            size: size(px((end - start) as f32 * cell_width), line_height_px),
                        };
                        window.paint_quad(fill(rect, search_color));
                    }
                }
                if show_cursor {
                    if let Some((row, col, shape)) = cursor {
                        if row < (bounds.size.height.as_f32() / row_height.max(1.0)) as usize {
                            let x = bounds.origin.x + px(col.0 as f32 * cell_width);
                            let y = bounds.origin.y + px(row as f32 * row_height);
                            match shape {
                                alacritty_terminal::vte::ansi::CursorShape::Block
                                | alacritty_terminal::vte::ansi::CursorShape::HollowBlock => {
                                    let rect = Bounds {
                                        origin: Point::new(x, y),
                                        size: size(px(cell_width), line_height_px),
                                    };
                                    if matches!(shape, alacritty_terminal::vte::ansi::CursorShape::HollowBlock) {
                                        window.paint_quad(gpui_kit::outline(rect, cursor_color, gpui_kit::BorderStyle::Solid));
                                    } else {
                                        window.paint_quad(fill(rect, cursor_color.alpha(0.65)));
                                    }
                                }
                                alacritty_terminal::vte::ansi::CursorShape::Underline => {
                                    window.paint_quad(fill(
                                        Bounds {
                                            origin: Point::new(x, y + line_height_px - px(2.)),
                                            size: size(px(cell_width), px(2.)),
                                        },
                                        cursor_color,
                                    ));
                                }
                                alacritty_terminal::vte::ansi::CursorShape::Beam => {
                                    window.paint_quad(fill(
                                        Bounds {
                                            origin: Point::new(x, y + px(1.)),
                                            size: size(px(2.), line_height_px - px(2.)),
                                        },
                                        cursor_color,
                                    ));
                                }
                                alacritty_terminal::vte::ansi::CursorShape::Hidden => {}
                            }
                        }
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
            .on_scroll(cx.listener(|this, event: &gpui_kit::ScrollEvent, _, cx| {
                let (dx, dy) = match event.delta {
                    gpui_kit::ScrollDelta::Pixels(point) => (point.x.as_f32(), point.y.as_f32()),
                    gpui_kit::ScrollDelta::Lines(point) => (point.x, point.y),
                };
                if event.modifiers.control && this.settings.ctrl_scroll_zoom {
                    this.settings.font_size = (this.settings.font_size + if dy > 0.0 { -1 } else { 1 })
                        .clamp(6, 48);
                    this.font_size = Self::font_px(this.settings.font_size);
                } else {
                    let lines = if dy.abs() > 0.5 { (-dy / 3.0).round() as i32 } else { (-dx / 3.0).round() as i32 };
                    this.scroll_by(lines, cx);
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
