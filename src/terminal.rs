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
    Color, CursorShape as VteCursorShape, CursorStyle as VteCursorStyle,
    NamedColor, Processor, Rgb as VteRgb,
};
use anyhow::{Context as _, Result};
use async_channel::{Receiver, Sender, unbounded};
use dtk_gpui::theme::ActiveDtkTheme as _;
use encoding_rs::{Decoder, Encoding, UTF_8};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, ClipboardItem, Context, CursorStyle,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, Font,
    InteractiveElement, IntoElement, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, SharedString, ShapedLine, Styled, Task, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, canvas, deferred, div, fill, font, hsla, px, size,
};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use regex::Regex;
use std::io::{Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::config::Settings;
use crate::fonts;
use crate::keys::{self, Modifiers as KeyModifiers};
use crate::theme::{self, ColorScheme};
use crate::titles::{self, TitleArgs};

/// 分屏工作区的四方向焦点导航（原版 `TermWidgetPage::focusNavigation`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Commands the terminal asks its containing window to perform.
#[derive(Clone, Debug)]
pub enum TerminalAction {
    NewTab,
    NewTerminal { vertical: bool },
    ClosePane,
    /// 插件标签的 TUI 已退出：按键重启而不是关闭（标签不可关闭）。
    RestartPane,
    CloseOtherPanes,
    /// 由 M4 的分屏点击/焦点路径构造。
    #[allow(dead_code)]
    FocusPane(usize),
    FocusPaneDirection(FocusDirection),
    NextTab,
    PreviousTab,
    /// `shortcuts.tab.switch_label_win_N`（1..=9）：原版
    /// `slotShortcutSwitchActivated`，9 且标签数 > 9 时选最后一个。
    SwitchTabLabel(usize),
    CloseOtherTabs,
    ToggleFullscreen,
    RenameTab,
    OpenFind,
    /// 终端右键菜单即将弹出：原版 `customContextMenuCall` 里的
    /// `showPlugin(PLUGIN_TYPE_NONE)`，窗口侧收起搜索栏等插件面板。
    ContextMenuRequested,
    /// 终端左键按下（原版 `TerminalDisplay::mousePressEvent` 的
    /// `leftMouseClick`）：窗口侧收起查找栏与右侧插件。
    LeftClicked,
    /// 右键菜单“编码”：打开编码面板（M7 实现具体切换）。
    OpenEncoding,
    /// 右键菜单“上传文件/下载文件”：仅远端会话出现（M7 接入 sz/rz）。
    UploadFile,
    DownloadFile,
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
    /// 插件标签：keep-open 提示出现后，按任意键重启而不是关闭。
    pub restart_on_exit: bool,
    /// 由远程管理面板发起的会话（原版 `setIsConnectRemote(true)`）：
    /// 决定右键菜单是否提供上传/下载入口。
    pub remote: bool,
}

/// 子进程退出后的处理策略，对应原版 `KeepOpen` 属性与 `Session::_autoClose`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExitPolicy {
    /// `--keep-open`/`-e` 置位：进程退出后终端保留，按任意键才关闭。
    pub keep_open: bool,
}

/// 鼠标上报事件类型，对应原版 `Vt102Emulation::sendMouseEvent` 的
/// `eventType`（0 按下 / 1 移动 / 2 松开）。
///
/// 移动必须单独区分：xterm 协议用按钮号 + 32 表示“按住按钮移动”，
/// 若按普通按下编码，TUI（herdr、tmux、vim 等）会把拖拽当成连续点击，
/// 拖拽选择/拖动分屏线就全部失效，而双击（按下+松开）仍然正常。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MouseReportKind {
    Press,
    Motion,
    Release,
}

/// 按 xterm 协议编码一次鼠标上报，对应原版 `Vt102Emulation::sendMouseEvent`
/// 加各调用点的 `cb` 组装。
///
/// `button`：0/1/2 左/中/右，滚轮 64/65。`x`/`y` 是 1 起的单元格坐标。
/// 程序未开启鼠标上报时返回 `None`。
fn encode_mouse_report(
    mode: TermMode,
    button: u8,
    kind: MouseReportKind,
    x: u16,
    y: u16,
    mods: KeyModifiers,
) -> Option<Vec<u8>> {
    if !mode.intersects(TermMode::MOUSE_MODE) {
        return None;
    }
    // 只有 1002/1003 才把移动标记为 motion（原版 sendMouseEvent 同）。
    let motion =
        kind == MouseReportKind::Motion && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION);
    if mode.contains(TermMode::SGR_MOUSE) {
        // 1006：松开用 'm' 结尾，按钮号保持原值（原版 sendMouseEvent：
        // 只有非 1006 才把松开改写成 3）。
        let mut cb = button;
        if motion {
            cb += 32;
        }
        let end = if kind == MouseReportKind::Release { 'm' } else { 'M' };
        Some(format!("\x1b[<{};{};{}{}", cb, x, y, end).into_bytes())
    } else {
        // X10 兼容编码：松开一律是 3；移动在按钮号上加 32。
        let mut cb = match kind {
            MouseReportKind::Press | MouseReportKind::Motion => button,
            MouseReportKind::Release => 3,
        };
        if motion {
            cb += 32;
        }
        if mods.shift { cb |= 4; }
        if mods.meta { cb |= 8; }
        if mods.control { cb |= 16; }
        // X10 坐标只有 5 位有效位（原版 `cx <= 223 && cy <= 223` 才发送）；
        // SGR 没有这个限制。
        if x > 223 || y > 223 {
            return None;
        }
        Some(vec![
            0x1b,
            b'[',
            b'M',
            cb + 32,
            (x + 32) as u8,
            (y + 32) as u8,
        ])
    }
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
            _ => ExitFeedback::Hint(crate::t!("按任意键退出")),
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

/// 终端右键菜单需要的窗口侧上下文：由 `MainWindow` 在分屏树变化时写入。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuContext {
    /// 同一标签页内的终端数（原版 `parentPage()->getTerminalCount()`）。
    pub pane_count: usize,
    /// 终端在标签页分屏树中的层级（原版 `TermWidget::getTermLayer()`）：
    /// 1 = 页面里只有一个终端，2 = 页面级分屏的子项，更深的分屏不再提供分屏项。
    pub layer: usize,
    /// `layer == 2` 时父分割器的方向：`true` = 左右排列（原版 `Qt::Horizontal`），
    /// `false` = 上下排列（原版 `Qt::Vertical`）。
    pub parent_vertical: Option<bool>,
    /// 原版 `Service::isCountEnable()`：未达终端数上限时“新建标签页/分屏”可用。
    pub can_create: bool,
    /// 雷神窗口不提供全屏/退出全屏项（原版 `addMenuActions` 的
    /// `!parentMainWindow()->isQuakeMode()` 条件）。
    pub quake: bool,
}

impl Default for MenuContext {
    fn default() -> Self {
        Self {
            pane_count: 1,
            layer: 1,
            parent_vertical: None,
            can_create: true,
            quake: false,
        }
    }
}

/// 右键落点上的链接热区（原版 `UrlFilter::HotSpot`）：决定菜单顶部是否出现
/// “打开链接/复制链接”（邮箱为“发送邮件到.../复制邮箱地址”）。
#[derive(Clone, Debug, PartialEq, Eq)]
struct LinkHotspot {
    text: String,
    email: bool,
}

impl LinkHotspot {
    /// 原版 `UrlFilter::HotSpot::activate`：无协议的 `www.` 补 `http://`，
    /// 邮箱补 `mailto:`。
    fn target(&self) -> String {
        if self.email {
            format!("mailto:{}", self.text)
        } else if self.text.contains("://") {
            self.text.clone()
        } else {
            format!("http://{}", self.text)
        }
    }
}

/// 右键菜单动作 id：菜单项随选区/分屏/远端状态增减，用固定 id 派发，
/// 不能依赖位置下标（原版靠 `QAction` 对象区分）。
mod menu_action {
    pub const LINK_OPEN: usize = 1;
    pub const LINK_COPY: usize = 2;
    pub const COPY: usize = 3;
    pub const PASTE: usize = 4;
    pub const OPEN_FILE: usize = 5;
    pub const OPEN_FILE_MANAGER: usize = 6;
    pub const SPLIT_HORIZONTAL: usize = 7;
    pub const SPLIT_VERTICAL: usize = 8;
    pub const CLOSE_WORKSPACE: usize = 9;
    pub const CLOSE_OTHER_WORKSPACES: usize = 10;
    pub const NEW_TAB: usize = 11;
    pub const FULLSCREEN: usize = 12;
    pub const FIND: usize = 13;
    pub const SEARCH_BING: usize = 14;
    pub const SEARCH_BAIDU: usize = 15;
    pub const SEARCH_GITHUB: usize = 16;
    pub const SEARCH_STACK_OVERFLOW: usize = 17;
    pub const ENCODING: usize = 18;
    pub const CUSTOM_COMMANDS: usize = 19;
    pub const REMOTE_MANAGEMENT: usize = 20;
    pub const UPLOAD: usize = 21;
    pub const DOWNLOAD: usize = 22;
    pub const SETTINGS: usize = 23;
}

/// 菜单项的纯数据形式：与 GPUI 元素解耦，便于单测逐项核对顺序/显隐/使能。
#[derive(Clone, Debug, PartialEq, Eq)]
struct MenuEntry {
    label: &'static str,
    separator_before: bool,
    disabled: bool,
    action: usize,
    children: Vec<MenuEntry>,
}

impl MenuEntry {
    fn new(label: &'static str, action: usize) -> Self {
        Self {
            label: crate::i18n::tr(label),
            separator_before: false,
            disabled: false,
            action,
            children: Vec::new(),
        }
    }

    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    fn with_children(mut self, children: Vec<MenuEntry>) -> Self {
        self.children = children;
        self
    }
}

/// 构建右键菜单所需的实时状态。字段与 `TermWidget::addMenuActions` 里的
/// 条件一一对应，便于按原版逐条核对。
struct MenuParams {
    link: Option<LinkHotspot>,
    has_selection: bool,
    clipboard_nonempty: bool,
    /// 选中文本解析出的文件存在且非远端会话（原版“打开”项的条件）。
    open_file: bool,
    remote: bool,
    layer: usize,
    parent_vertical: Option<bool>,
    pane_count: usize,
    can_create: bool,
    fullscreen: bool,
    quake: bool,
}

/// 按 `TermWidget::addMenuActions` 的顺序与条件生成菜单项：
///
/// 链接动作 → 复制 → 粘贴 → 打开 → 在文件管理器中打开 → [分隔]
/// → 横向分屏 → 纵向分屏 → 关闭工作区 → 关闭其他工作区 → [分隔]
/// → 新建标签页 → [分隔] → 全屏/退出全屏 → 查找 → [有选区时：分隔 + 搜索子菜单]
/// → 编码 → 自定义命令 → 远程管理 → [远端：分隔 + 上传/下载] → [分隔] → 设置。
fn context_menu_entries(p: &MenuParams) -> Vec<MenuEntry> {
    use menu_action::*;
    let mut items: Vec<MenuEntry> = Vec::new();
    // 原版逐段 `addSeparator()`：分隔线落在下一项之前；若该段没有产生任何
    // 项，就把分隔线留给后面的项（与原版 `addSeparator` 紧跟 addAction 一致）。
    let mut pending_separator = false;
    let push = |items: &mut Vec<MenuEntry>, entry: MenuEntry, separator: bool| {
        let mut entry = entry;
        entry.separator_before = separator && !items.is_empty();
        items.push(entry);
    };

    if let Some(link) = &p.link {
        let (open, copy) = if link.email {
            ("发送邮件到...", "复制邮箱地址")
        } else {
            ("打开链接", "复制链接")
        };
        push(&mut items, MenuEntry::new(open, LINK_OPEN), false);
        push(&mut items, MenuEntry::new(copy, LINK_COPY), false);
        pending_separator = true;
    }
    if p.has_selection {
        push(&mut items, MenuEntry::new("复制", COPY), pending_separator);
        pending_separator = false;
    }
    if p.clipboard_nonempty {
        push(&mut items, MenuEntry::new("粘贴", PASTE), pending_separator);
        pending_separator = false;
    }
    if p.open_file {
        push(&mut items, MenuEntry::new("打开", OPEN_FILE), pending_separator);
        pending_separator = false;
    }
    push(
        &mut items,
        MenuEntry::new("在文件管理器中打开", OPEN_FILE_MANAGER),
        pending_separator,
    );
    pending_separator = true;

    // 原版 `getTermLayer()` 规则：第一层两种分屏都提供；第二层只提供与父
    // 分割器“同名”的那种（菜单名指分割线方向，实际生成的是垂直嵌套）。
    let horizontal_split = p.layer == 1 || (p.layer == 2 && p.parent_vertical == Some(true));
    let vertical_split = p.layer == 1 || (p.layer == 2 && p.parent_vertical == Some(false));
    if horizontal_split {
        push(
            &mut items,
            MenuEntry::new("横向分屏", SPLIT_HORIZONTAL).disabled(!p.can_create),
            pending_separator,
        );
        pending_separator = false;
    }
    if vertical_split {
        push(
            &mut items,
            MenuEntry::new("纵向分屏", SPLIT_VERTICAL).disabled(!p.can_create),
            pending_separator,
        );
        pending_separator = false;
    }
    push(
        &mut items,
        MenuEntry::new("关闭工作区", CLOSE_WORKSPACE),
        pending_separator,
    );
    if p.pane_count > 1 {
        push(
            &mut items,
            MenuEntry::new("关闭其他工作区", CLOSE_OTHER_WORKSPACES),
            false,
        );
    }
    pending_separator = true;
    push(
        &mut items,
        MenuEntry::new("新建标签页", NEW_TAB).disabled(!p.can_create),
        pending_separator,
    );
    pending_separator = true;
    if !p.quake {
        let fullscreen_label = if p.fullscreen { "退出全屏" } else { "全屏" };
        push(
            &mut items,
            MenuEntry::new(fullscreen_label, FULLSCREEN),
            pending_separator,
        );
        pending_separator = false;
    }
    push(&mut items, MenuEntry::new("查找", FIND), pending_separator);
    // 原版在“查找”后无条件 addSeparator：无选区时“编码”前也有分隔线。
    pending_separator = true;
    if p.has_selection {
        // 原版：有选区时先 addSeparator，再挂“搜索”子菜单。
        push(
            &mut items,
            MenuEntry::new("搜索", 0).with_children(vec![
                MenuEntry::new("Bing", SEARCH_BING),
                MenuEntry::new("Baidu", SEARCH_BAIDU),
                MenuEntry::new("Github", SEARCH_GITHUB),
                MenuEntry::new("Stack Overflow", SEARCH_STACK_OVERFLOW),
            ]),
            true,
        );
        pending_separator = true;
    }
    push(&mut items, MenuEntry::new("编码", ENCODING), pending_separator);
    pending_separator = false;
    push(
        &mut items,
        MenuEntry::new("自定义命令", CUSTOM_COMMANDS),
        pending_separator,
    );
    push(
        &mut items,
        MenuEntry::new("远程管理", REMOTE_MANAGEMENT),
        pending_separator,
    );
    pending_separator = true;
    if p.remote {
        push(&mut items, MenuEntry::new("上传文件", UPLOAD), true);
        push(&mut items, MenuEntry::new("下载文件", DOWNLOAD), false);
        pending_separator = true;
    }
    push(&mut items, MenuEntry::new("设置", SETTINGS), pending_separator);
    items
}

/// 原版 URL 过滤正则（`UrlFilter::FullUrlRegExp` + `EmailAddressRegExp`）。
/// Rust regex 不支持 `(?!\.)` 负向断言，`www.` 后直接接主机名，效果等价。
static LINK_PATTERN: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new(concat!(
        r"(?:www\.[\w.@-]+|[a-z][a-z0-9+.-]*://[\w.@-]+)",
        r"(?::[0-9]{1,5})?",
        r"(?:/[\w\-@?^=%&/~+#.]+)?",
        r"|\b[\w.-]+@[\w.-]+\.\w+\b",
    ))
    .expect("valid link regex")
});

/// 原版 `TerminalDisplay::filterActions`：右键落点所在字符若是链接/邮箱，
/// 返回其文本。只匹配点击行（跨行折行的链接极少见，且原版热区也按行切分）。
fn link_hotspot_at<T>(term: &Term<T>, cols: usize, point: TermPoint) -> Option<LinkHotspot> {
    let cells = line_search_cells(term, point.line, cols);
    if cells.is_empty() {
        return None;
    }
    let text: String = cells.iter().map(|(c, _)| *c).collect();
    for found in LINK_PATTERN.find_iter(&text) {
        let start = text[..found.start()].chars().count();
        let end = text[..found.end()].chars().count();
        if start >= cells.len() || end == 0 || end > cells.len() {
            continue;
        }
        let start_col = cells[start].1;
        let end_col = cells[end - 1].1;
        if point.column.0 >= start_col && point.column.0 <= end_col {
            let matched = found.as_str();
            return Some(LinkHotspot {
                email: !matched.contains("://") && !matched.starts_with("www."),
                text: matched.to_string(),
            });
        }
    }
    None
}

/// 原版 `getFormatFileName`：去首尾空白，成对引号包住时去掉引号。
fn strip_wrapping_quotes(text: &str) -> &str {
    let text = text.trim();
    if text.len() >= 2
        && ((text.starts_with('\'') && text.ends_with('\''))
            || (text.starts_with('"') && text.ends_with('"')))
    {
        &text[1..text.len() - 1]
    } else {
        text
    }
}

/// 原版 `getFilePath` + `QFileInfo::exists()`：相对路径按终端工作目录解析。
fn open_file_from_selection(cwd: &str, selection: &str) -> Option<PathBuf> {
    let name = strip_wrapping_quotes(selection);
    if name.is_empty() {
        return None;
    }
    let path = if name.starts_with('/') {
        PathBuf::from(name)
    } else {
        Path::new(cwd).join(name)
    };
    path.exists().then_some(path)
}

/// `QDesktopServices::openUrl` / `QProcess::startDetached` 的近似：脱离终端
/// 会话启动，独立线程回收子进程，避免僵尸进程。
fn spawn_detached<I, S>(program: &str, args: I)
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let spawned = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut child) = spawned {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

fn open_external(target: &str) {
    spawn_detached("xdg-open", [target]);
}

/// 原版 `TermWidget::onOpenFileInFileManager`：无选区（或选区不是已存在的
/// 文件/目录）打开工作目录，否则定位到该文件。
fn open_in_file_manager(cwd: &str, selection: &str) {
    if selection.is_empty() {
        spawn_detached("dde-file-manager", ["-n", cwd]);
        return;
    }
    // 原版直接拼 `workingDirectory() + "/" + selectedText()`，不做引号/绝对
    // 路径解析；这里保持同样的相对路径语义。
    let candidate = format!("{cwd}/{selection}");
    if Path::new(&candidate).exists() {
        spawn_detached("dde-file-manager", ["--show-item", candidate.as_str()]);
    } else {
        spawn_detached("dde-file-manager", ["-n", cwd]);
    }
}

/// 原版 `QUrl` 的查询串编码：保留 RFC 3986 unreserved，其余按 UTF-8 百分号编码。
fn url_encode_query(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// 菜单宽度估算：只用于贴边翻转定位，精确宽度由 `TitlebarMenu` 自己测量。
/// 中文按 16px、ASCII 按 8px（菜单字号 16）。
pub(crate) fn approximate_text_width(text: &str) -> f64 {
    text.chars()
        .map(|c| if c.is_ascii() { 8.0 } else { 16.0 })
        .sum()
}

/// 原版搜索子菜单的四个引擎地址。
fn search_engine_url(action: usize, selection: &str) -> Option<String> {    use menu_action::*;
    let base = match action {
        SEARCH_BING => "https://cn.bing.com/search?q=",
        SEARCH_BAIDU => "https://www.baidu.com/s?wd=",
        SEARCH_GITHUB => "https://github.com/search?q=",
        SEARCH_STACK_OVERFLOW => "https://stackoverflow.com/search?q=",
        _ => return None,
    };
    Some(format!("{base}{}", url_encode_query(selection)))
}

/// 大小写不敏感比较：按字符折叠，不改变字符数量。
fn char_eq_fold(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// 原版 `TermWidget::setBackspaceMode/setDeleteMode` 的选项 → 字节序列。
/// `tty` 为 `getErase()`（termios VERASE）；取值顺序与 `termwidget.cpp` 一致。
fn resolve_erase_sequence(mode: &str, tty_erase: Option<u8>, backspace: bool) -> Vec<u8> {
    match mode {
        "control-h" => vec![0x08],
        "ascii-del" => vec![0x7f],
        "auto" if backspace => vec![tty_erase.unwrap_or(0x08)],
        "auto" => b"\x1b[3~".to_vec(),
        "tty" => vec![tty_erase.unwrap_or(if backspace { 0x08 } else { 0x7f })],
        "escape-sequence" => b"\x1b[3~".to_vec(),
        _ => {
            // 未知值退回 TermWidget 的默认：退格 ascii-del、删除 escape-sequence。
            if backspace {
                vec![0x7f]
            } else {
                b"\x1b[3~".to_vec()
            }
        }
    }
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

/// DTK 调色板颜色（0..1 浮点）→ 终端用的 8 位 RGB。
fn dtk_rgb(color: dtk_gpui::theme::DtkColor) -> crate::theme::Rgb {
    let channel = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    crate::theme::Rgb::new(channel(color.r), channel(color.g), channel(color.b))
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

// ---------------------------------------------------------------------------
// 盒绘字符矢量补画
// ---------------------------------------------------------------------------

/// 一行里需要用矢量补画的盒绘单元格。
struct BoxCell {
    /// 视口列号（0 起）。
    column: usize,
    /// 需要画出的半段方向位掩码，见 [`box_segments`]。
    segments: u8,
    color: gpui_kit::Hsla,
}

const BOX_UP: u8 = 1;
const BOX_DOWN: u8 = 2;
const BOX_LEFT: u8 = 4;
const BOX_RIGHT: u8 = 8;

/// 轻线盒绘字符 → 四个半段方向。
///
/// 字体里的盒绘字形常留侧边距，连续边框会在单元格之间露缝；TUI（herdr、
/// vim 等）的边框看起来就是虚线。这里只负责识别，绘制时按方向补满整格。
/// 粗线/双线等未收录的字符仍按普通文字渲染。
fn box_segments(ch: char) -> Option<u8> {
    Some(match ch {
        '─' => BOX_LEFT | BOX_RIGHT,
        '│' => BOX_UP | BOX_DOWN,
        '┌' | '╭' => BOX_DOWN | BOX_RIGHT,
        '┐' | '╮' => BOX_DOWN | BOX_LEFT,
        '└' | '╰' => BOX_UP | BOX_RIGHT,
        '┘' | '╯' => BOX_UP | BOX_LEFT,
        '├' => BOX_UP | BOX_DOWN | BOX_RIGHT,
        '┤' => BOX_UP | BOX_DOWN | BOX_LEFT,
        '┬' => BOX_DOWN | BOX_LEFT | BOX_RIGHT,
        '┴' => BOX_UP | BOX_LEFT | BOX_RIGHT,
        '┼' => BOX_UP | BOX_DOWN | BOX_LEFT | BOX_RIGHT,
        _ => return None,
    })
}

/// 在一个单元格里按半段方向补画 1px 实线（覆盖字体原本带缝的字形）。
fn paint_box_segments(
    window: &mut Window,
    origin: Point<Pixels>,
    cell: (f32, f32),
    segments: u8,
    color: gpui_kit::Hsla,
) {
    let (width, height) = cell;
    let center_x = (width * 0.5).round();
    let center_y = (height * 0.5).round();
    let mut rects = Vec::with_capacity(4);
    if segments & BOX_UP != 0 {
        rects.push(Bounds {
            origin: Point::new(origin.x + px(center_x), origin.y),
            size: size(px(1.), px(center_y)),
        });
    }
    if segments & BOX_DOWN != 0 {
        rects.push(Bounds {
            origin: Point::new(origin.x + px(center_x), origin.y + px(center_y)),
            size: size(px(1.), px(height - center_y)),
        });
    }
    if segments & BOX_LEFT != 0 {
        rects.push(Bounds {
            origin: Point::new(origin.x, origin.y + px(center_y)),
            size: size(px(center_x), px(1.)),
        });
    }
    if segments & BOX_RIGHT != 0 {
        rects.push(Bounds {
            origin: Point::new(origin.x + px(center_x), origin.y + px(center_y)),
            size: size(px(width - center_x), px(1.)),
        });
    }
    for rect in rects {
        window.paint_quad(fill(rect, color));
    }
}

/// 编码名 → `encoding_rs` 编码。`Utils::encodeList()` 里有几个 Qt 名称
/// 与 WHATWG 标签不同，这里做别名归一；真正不支持的（IBM864/IBM855 等）
/// 返回 `None`，编码面板按“系统可用列表”过滤。
pub fn encoding_for_name(name: &str) -> Option<&'static Encoding> {
    let label = if name.eq_ignore_ascii_case("MAC-CYRILLIC") {
        "x-mac-cyrillic"
    } else if name.eq_ignore_ascii_case("x-MacUkraine") {
        "x-mac-ukrainian"
    } else {
        name
    };
    Encoding::for_label(label.as_bytes())
}

/// 编码面板显示的列表：原版顺序中本机解码器支持的项。
pub fn supported_encodings() -> impl Iterator<Item = &'static str> {
    crate::plugins::ENCODINGS
        .iter()
        .copied()
        .filter(|name| encoding_for_name(name).is_some())
}

/// 增量解码（含跨块多字节字符）；非法序列替换为 U+FFFD。
fn decode_chunk(decoder: &mut Decoder, bytes: &[u8]) -> Vec<u8> {
    let mut out = String::with_capacity(bytes.len() * 3 + 16);
    let mut read = 0;
    while read < bytes.len() {
        let (result, consumed, _) = decoder.decode_to_string(&bytes[read..], &mut out, false);
        read += consumed;
        match result {
            encoding_rs::CoderResult::InputEmpty => break,
            encoding_rs::CoderResult::OutputFull => {
                out.reserve((bytes.len() - read).max(16));
            }
        }
    }
    out.into_bytes()
}

/// 输入文本按编码转字节；UTF-8 直接透传。
fn encode_text(encoding: &'static Encoding, text: &str) -> Vec<u8> {
    if encoding == UTF_8 {
        text.as_bytes().to_vec()
    } else {
        encoding.encode(text).0.into_owned()
    }
}

/// 原版下载输入提示（`read -e -a files -p "<path>: "` + 回车）。
const DOWNLOAD_PROMPT: &str = "read -e -a files -p \"请输入下载文件的路径: \"\n";

/// 原版上传命令：`sz <file1> <file2> `（每个路径后带空格，无引号）。
fn upload_command(files: &[std::path::PathBuf]) -> Option<String> {
    if files.is_empty() {
        return None;
    }
    let mut command = String::from("sz ");
    for file in files {
        command.push_str(&file.to_string_lossy());
        command.push(' ');
    }
    Some(command)
}

/// 原版 `executeDownloadFile`：cd 到下载目录后执行 `rz -be`。
fn download_finish_commands(dir: &str) -> (String, &'static str) {
    (format!("cd {dir}"), "\r\nrz -be")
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
    /// keep-open 下进程已退出，按任意键关闭本终端（插件标签则重启）。
    waiting_close: bool,
    exit_policy: ExitPolicy,
    /// 插件标签：等待关闭态下按键重启而不是关闭。
    restart_on_exit: bool,
    exit_handler: Option<ExitHandler>,

    pub settings: Settings,
    pub scheme: ColorScheme,
    pub pane_id: usize,
    pub title: String,
    pub initial_title: Option<String>,
    pub workdir: Option<String>,
    focus_handle: FocusHandle,
    bounds: Bounds<Pixels>,
    /// 最近一次渲染的窗口句柄：终端收到 BEL 时用它播放系统铃
    /// （原版 `QApplication::beep()` 是窗口级行为）。
    window_handle: Option<AnyWindowHandle>,
    /// 原版 `TerminalDisplay::_allowBell`：连续铃事件 500ms 内只响一次，
    /// 避免 readline 连续响铃变成噪音。
    bell_muted_until: Option<Instant>,
    cell_width: f32,
    line_height: f32,
    /// 当前显示的 pointSize 字号。原版 Ctrl+滚轮/缩放快捷键只改终端自己的
    /// QFont（`QTermWidget::setZoom` → `setVTFont`），不写设置；设置里的
    /// `basic.interface.font_size` 变化时才重新套用。
    font_point_size: i32,
    /// 创建 Term 时使用的配置，运行期改历史/光标样式时整体写回
    /// （`Term::set_options` 会同步 grid 的历史上限）。
    term_config: TermConfig,
    /// 光标闪烁相位锚点：原版 `_blinkCursorTimer->start()` 在创建、按键、焦点
    /// 变化时重置，使可见相位重新开始。
    blink_anchor: Instant,
    /// 上一次渲染时闪烁是否在计时（有焦点且开启闪烁）；后台任务据此决定是否重绘。
    blink_active: bool,
    blink_task: Task<()>,
    /// 最近一次观察到的光标位置（viewport 行, 列），用于判断是否需要把
    /// 输入法候选窗位置推给平台。GPUI 只在窗口获得焦点、创建 XIM IC 时
    /// 读一次位置，之后不会跟随光标；`None` 表示当前没有可用的记录
    /// （失焦/光标不可见），下次聚焦要重新推送。
    ime_spot: Option<(usize, usize)>,
    focus_subscriptions: Vec<gpui_kit::Subscription>,
    /// 触控板像素滚动的行累加器，凑满一行才滚动，避免每次事件抖动。
    scroll_accum: f32,
    selecting: bool,
    search_query: String,
    search_case_sensitive: bool,
    /// 上一次 next/prev 的命中：既作为高亮（选中）范围，也作为下一次搜索的锚点。
    search_current: Option<SearchMatch>,
    /// 右键落点（**窗口坐标**）。渲染时再减去窗格原点：原版
    /// `customContextMenuCall` 会先 `showPlugin(NONE)` 收起搜索栏，
    /// 布局变化后窗格原点也会移动，按窗口坐标锚定才能贴近鼠标。
    context_menu: Option<Point<Pixels>>,
    /// 右键落点命中的链接：菜单顶部据此提供“打开链接/复制链接”。
    context_link: Option<LinkHotspot>,
    /// “搜索”子菜单的展开状态（`TitlebarMenu` 由调用方状态驱动）。
    context_submenu: Option<usize>,
    /// 每次打开菜单自增：菜单元素 id 随打开次数变化，避免上次的悬停状态残留。
    context_menu_seq: usize,
    /// 窗口侧右键菜单上下文（分屏层级、终端数、创建上限）。用共享单元
    /// 存放：`MainWindow` 在分屏树变化时直接写入，避免在终端自身的事件
    /// 回调里对同一实体做嵌套 `Entity::update`（会触发 gpui 的 double-lease panic）。
    menu_context: Rc<std::cell::Cell<MenuContext>>,
    /// 远程管理面板发起的会话（原版 `isConnectRemote()`）。
    remote: bool,
    /// 远程标签标题参数（原版 `m_remoteTabArgs`）：用户名与主机名。
    remote_tab_args: Option<(String, String)>,
    /// 原版 `inputRemotePassword`：等待 ssh 提示符后把密码写入 pty。
    remote_password: Option<String>,
    remote_password_ready: bool,
    remote_main_pid: Option<i32>,
    /// 原版 `setBackspaceMode`/`setDeleteMode` 解析出的字节序列。
    backspace_seq: Vec<u8>,
    delete_seq: Vec<u8>,
    /// 原版 `setRemoteEncode` 记录的远程编码名。
    remote_encoding: String,
    /// 原版 `m_encode`：本地终端编码，默认 UTF-8。
    local_encoding: String,
    /// 增量解码器：PTY 输出按当前编码转成 UTF-8 后交给 alacritty。
    /// 多字节字符可能跨 read 边界，必须保留解码状态。
    decoder: Decoder,
    /// 原版 `m_enterSzCommand`：下载时等待用户输入远端文件路径。
    enter_sz_command: bool,
    /// 下载目录（原版 `MainWindow::downloadFilePath`，按当前终端保存即可）。
    download_dir: Option<String>,
    /// 原版 `initTabTitle` 的全局会话编号（`%#`）：每个终端创建时自增。
    pub session_number: u32,
    /// 标签重命名后的本终端格式（原版 `renameTabFormat` 的 `isGlobal=false`）。
    /// `None` 表示跟随设置里的全局格式。
    custom_tab_title_format: Option<String>,
    custom_remote_tab_title_format: Option<String>,
    action_handler: Option<ActionHandler>,
}

/// 全局会话编号：原版 `static ushort sessionNumber`，跨窗口/分屏递增。
static SESSION_COUNTER: AtomicU32 = AtomicU32::new(0);

fn next_session_number() -> u32 {
    SESSION_COUNTER.fetch_add(1, Ordering::Relaxed) + 1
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
            restart_on_exit,
            remote,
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

        // 原版 TermWidget 构造末尾：setFamily + setPointSize 后由
        // TerminalDisplay::fontChange 换算单元格度量。
        let font_point_size = fonts::clamp_font_size(settings.font_size);
        let metrics = fonts::measure_cell(
            window.text_system(),
            &Self::terminal_font(&settings.font),
            font_point_size,
        );
        let (cell_width, line_height) = (metrics.cell_width, metrics.line_height);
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
            restart_on_exit,
            exit_handler: None,
            settings: settings.clone(),
            scheme: scheme.clone(),
            pane_id,
            title: title.clone().unwrap_or_default(),
            initial_title: title,
            workdir,
            focus_handle: cx.focus_handle(),
            bounds: Bounds {
                origin: Point::new(px(0.), px(0.)),
                size: gpui_kit::size(px(800.), px(600.)),
            },
            window_handle: None,
            bell_muted_until: None,
            cell_width,
            line_height,
            font_point_size,
            term_config,
            blink_anchor: Instant::now(),
            blink_active: false,
            ime_spot: None,
            blink_task: Task::ready(()),
            focus_subscriptions: Vec::new(),
            scroll_accum: 0.0,
            selecting: false,
            search_query: String::new(),
            // 原版 `HistorySearch` 固定 `Qt::CaseSensitive`；复选框默认勾选以保持默认行为一致。
            search_case_sensitive: true,
            search_current: None,
            context_menu: None,
            context_link: None,
            context_submenu: None,
            context_menu_seq: 0,
            menu_context: Rc::new(std::cell::Cell::new(MenuContext::default())),
            remote,
            remote_tab_args: None,
            remote_password: None,
            remote_password_ready: false,
            remote_main_pid: None,
            // 原版 TermWidget 默认 m_backspaceMode=Ascii_Delete、
            // m_deleteMode=Escape_Sequeue（termwidget.h）。
            backspace_seq: vec![0x7f],
            delete_seq: b"\x1b[3~".to_vec(),
            remote_encoding: "UTF-8".to_string(),
            local_encoding: "UTF-8".to_string(),
            decoder: UTF_8.new_decoder(),
            enter_sz_command: false,
            download_dir: None,
            session_number: next_session_number(),
            custom_tab_title_format: None,
            custom_remote_tab_title_format: None,
            action_handler: None,
        };
        let mut this = this;
        // 原版 TerminalDisplay 在 focusIn 启动闪烁计时、focusOut 停止并显示实心
        // 光标；分屏里只有获得焦点的终端闪烁。窗口失活由渲染时的
        // `window.is_window_active()` 一并判断。
        let focus_sub = cx.on_focus(&this.focus_handle, window, |this, window, cx| {
            this.reset_blink();
            // 原版 `customContextMenuCall` 先 `setFocus()`：获得焦点的
            // TermWidget 同时成为页面当前工作区。分屏树的 `active` 必须
            // 跟随鼠标焦点，否则右键菜单的关闭/分屏动作会落到别的分屏。
            this.action(TerminalAction::FocusPane(this.pane_id), window, cx);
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
            this.write_text(&payload);
        }
        this.focus_handle.focus(window, cx);
        Ok(this)
    }

    pub fn set_exit_handler(&mut self, handler: ExitHandler) {
        self.exit_handler = Some(handler);
    }

    /// 终端渲染用的字体：空值回退原版默认族（配置被清空时不至于用 UI 字体）。
    fn terminal_font(family: &str) -> Font {
        let family = if family.trim().is_empty() {
            fonts::DEFAULT_FONT_FAMILY
        } else {
            family
        };
        font(family.to_string())
    }

    /// 原版 `QTermWidget::setZoom`：只改本终端的 pointSize，不写设置；
    /// `setVTFont` 对 5..50 之外的字号直接忽略（不夹到边界）。
    fn zoom_font(&mut self, delta: i32, cx: &mut Context<Self>) {
        let next = self.font_point_size + delta;
        if (fonts::MIN_FONT_SIZE..=fonts::MAX_FONT_SIZE).contains(&next) {
            self.font_point_size = next;
            cx.notify();
        }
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
            let decoded = self.decode_output(bytes);
            if !decoded.is_empty() {
                self.parser.advance(&mut self.term, &decoded);
            }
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
                Notice::PtyWrite(text) => self.write_text(&text),
                Notice::Bell => self.ring_bell(cx),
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

    /// 分屏树/终端数变化时由 `MainWindow` 写入（见 [`MenuContext`]）。
    /// 共享句柄让窗口侧无需借用终端实体即可更新。
    pub fn menu_context_handle(&self) -> Rc<std::cell::Cell<MenuContext>> {
        self.menu_context.clone()
    }

    /// 右键菜单是否展开：窗口侧据此临时放开 overflow 裁切，让菜单能像
    /// QMenu 一样盖到标题栏区域（默认窗口高度下菜单可能比终端区更高）。
    pub fn context_menu_open(&self) -> bool {
        self.context_menu.is_some()
    }

    /// 窗格在窗口坐标系里的矩形（canvas 每帧 prepaint 时写入）。分屏的
    /// 四方向焦点导航按原版 `TermWidgetPage::GetRect` 用它做几何判断。
    pub fn window_bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    pub fn set_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        // 原版 setTermFontSize 只由字号设置项触发；改字体族时
        // setTermFont 保留当前（可能被 Ctrl+滚轮缩放过的）字号。
        if settings.font_size != self.settings.font_size {
            self.font_point_size = fonts::clamp_font_size(settings.font_size);
        }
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

    pub fn is_remote(&self) -> bool {
        self.remote
    }

    /// 原版 `setIsConnectRemote(true)` + `modifyRemoteTabTitle(config)`：
    /// 连接成功后标记为远程会话，标签标题的 `%u/%U/%h` 改用服务器信息。
    pub fn set_remote_server(&mut self, user: &str, host: &str, cx: &mut Context<Self>) {
        self.remote = true;
        self.remote_tab_args = Some((user.to_string(), host.to_string()));
        // 连接远端后显示编码改用 m_remoteEncode（默认 UTF-8，随后由
        // `set_remote_encoding` 换成服务器配置里的编码）。
        self.decoder = encoding_for_name(&self.remote_encoding)
            .unwrap_or(UTF_8)
            .new_decoder();
        cx.notify();
    }

    /// 原版 `isInRemoteServer`：前台进程的 comm 是 `expect` 即视为已连接
    /// （连接失败/退出后前台回到 shell）。
    pub fn is_in_remote_server(&self) -> bool {
        self.foreground_pid()
            .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
            .is_some_and(|comm| comm.trim() == "expect")
    }

    /// 原版 `inputRemotePassword`：前台进程变为 expect 后，在 1s 内轮询
    /// 终端输出；出现 password/passphrase 提示时写入密码一次，出现
    /// `yes/no` 时自动回车 yes。超时后放弃（用户可手动输入）。
    pub fn input_remote_password(&mut self, password: String, cx: &mut Context<Self>) {
        self.remote_main_pid = self.foreground_pid();
        self.remote_password = Some(password);
        self.remote_password_ready = true;
        cx.spawn(async move |weak, cx| {
            for _ in 0..20 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(50))
                    .await;
                let done = match weak.update(cx, |this, cx| this.poll_remote_prompt(cx)) {
                    Ok(done) => done,
                    Err(_) => return,
                };
                if done {
                    break;
                }
            }
            let _ = weak.update(cx, |this, _| {
                this.remote_password = None;
                this.remote_password_ready = false;
            });
        })
        .detach();
    }

    /// 一次提示符轮询。返回 true 表示密码已发送（或确认远程进程已退出）。
    fn poll_remote_prompt(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.remote_password_ready {
            return true;
        }
        let Some(main_pid) = self.remote_main_pid else {
            return true;
        };
        let Some(foreground) = self.foreground_pid() else {
            return true;
        };
        if foreground == main_pid {
            // 远程进程已退出（例如连接刚开始就被 Ctrl+C）。
            return true;
        }
        let tail = self.recent_screen_text(8).to_lowercase();
        // 原版 expect 脚本只在 `string length $password` 非空时才处理
        // yes/no 与密码提示；密码为空时全部交给用户手动输入。
        let has_password = self
            .remote_password
            .as_deref()
            .is_some_and(|password| !password.is_empty());
        if has_password && tail.contains("yes/no") {
            self.write(b"yes\r");
            return false;
        }
        if tail.contains("password:") || tail.contains("enter passphrase for key") {
            if let Some(password) = self.remote_password.clone() {
                if !password.is_empty() {
                    self.write_text(&password);
                    self.write(b"\r");
                }
            }
            self.remote_password = None;
            cx.notify();
            return true;
        }
        false
    }

    /// 最近 `lines` 行屏幕文本（跳过宽字符占位、裁掉行尾空白）。
    fn recent_screen_text(&self, lines: i32) -> String {
        let grid = self.term.grid();
        let bottom = grid.bottommost_line().0;
        let top = (bottom - lines + 1).max(grid.topmost_line().0);
        let mut out = String::new();
        for line in top..=bottom {
            let cells = line_search_cells(&self.term, Line(line), self.cols);
            out.extend(cells.iter().map(|(c, _)| *c));
            out.push('\n');
        }
        out
    }

    /// 原版 `sendText`：把文本直接写入 pty（连接命令/自定义命令使用）。
    pub fn send_text(&mut self, text: &str) {
        self.write_text(text);
    }

    /// 原版 `pressCtrlU`：清空当前输入行。
    pub fn clear_input_line(&mut self) {
        self.write(b"\x15");
    }

    /// 原版 `setBackspaceMode` / `setDeleteMode`。
    pub fn apply_erase_modes(&mut self, backspace: &str, delete: &str) {
        let tty = self.tty_erase_byte();
        self.backspace_seq = resolve_erase_sequence(backspace, tty, true);
        self.delete_seq = resolve_erase_sequence(delete, tty, false);
    }

    /// 原版 `setRemoteEncode`：记录服务器配置里的编码名。
    pub fn set_remote_encoding(&mut self, encoding: &str) {
        self.remote_encoding = encoding.to_string();
        if self.remote {
            self.decoder = encoding_for_name(encoding).unwrap_or(UTF_8).new_decoder();
        }
    }

    /// 当前编码名：本地读 `m_encode`，远程读 `m_remoteEncode`。
    pub fn current_encoding(&self) -> &str {
        if self.remote {
            &self.remote_encoding
        } else {
            &self.local_encoding
        }
    }

    /// 原版 `TermWidget::selectEncode`：切换当前终端的显示/输入编码。
    pub fn select_encoding(&mut self, encoding: &str, cx: &mut Context<Self>) {
        let resolved = encoding_for_name(encoding);
        if self.remote {
            self.remote_encoding = encoding.to_string();
        } else {
            self.local_encoding = encoding.to_string();
        }
        self.decoder = resolved.unwrap_or(UTF_8).new_decoder();
        cx.notify();
    }

    /// 原版 `m_enterSzCommand` 的下载输入阶段：向远端 shell 输入读取文件
    /// 路径的命令，等待用户回车后执行 sz/rz 流程。
    pub fn begin_download_prompt(&mut self, download_dir: &str) {
        self.write_text(DOWNLOAD_PROMPT);
        self.enter_sz_command = true;
        self.download_dir = Some(download_dir.to_string());
    }

    /// 原版右键“上传文件”：Ctrl+@ 切到本地侧后发送 `sz <文件...>`。
    pub fn remote_upload(&mut self, files: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let Some(command) = upload_command(files) else {
            return;
        };
        self.write(b"\x00");
        cx.spawn(move |weak: gpui_kit::WeakEntity<Self>, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let _ = weak.update(&mut cx, |this, _| {
                    this.write_text(&command);
                    this.write(b"\n");
                });
            }
        })
        .detach();
    }

    /// 下载回车后的收尾（原版 `executeDownloadFile`）：
    /// `\r\n` → 等 1s → Ctrl+@（zssh 切本地）→ 等 100ms → `cd 目录` →
    /// `\r\nrz -be`。定时任务持有弱引用，终端关闭后自然停止。
    fn schedule_download_finish(&mut self, dir: String, cx: &mut Context<Self>) {
        cx.spawn(move |weak: gpui_kit::WeakEntity<Self>, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                cx.background_executor()
                    .timer(Duration::from_millis(1000))
                    .await;
                if weak.update(&mut cx, |this, _| this.write(b"\x00")).is_err() {
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let _ = weak.update(&mut cx, |this, _| {
                    let (cd, rz) = download_finish_commands(&dir);
                    this.write_text(&cd);
                    this.write_text(rz);
                });
            }
        })
        .detach();
    }

    /// 当前编码（未支持的名称按 UTF-8 处理，与原版找不到 codec 时回退默认一致）。
    fn active_encoding(&self) -> &'static Encoding {
        encoding_for_name(self.current_encoding()).unwrap_or(UTF_8)
    }

    /// PTY 输出按当前编码增量转 UTF-8。`Decoder` 保留跨 read 的半截多字节
    /// 字符；非法序列按 REPLACEMENT CHARACTER 处理。
    fn decode_output(&mut self, bytes: &[u8]) -> Vec<u8> {
        decode_chunk(&mut self.decoder, bytes)
    }

    /// 用户输入/粘贴按当前编码写回 PTY（原版 `QTextCodec::fromUnicode`）。
    fn encode_input(&self, text: &str) -> Vec<u8> {
        encode_text(self.active_encoding(), text)
    }

    fn write_text(&mut self, text: &str) {
        let bytes = self.encode_input(text);
        self.write(&bytes);
    }

    /// 原版 `TerminalDisplay::bell`（默认 `SystemBeepBell`）：播放系统铃，
    /// 500ms 内连续铃事件只响一次。旧实现把 `🔔` 拼进标签标题，readline
    /// 在空行按退格连续响铃时标题会变成一串铃铛。
    fn ring_bell(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.bell_muted_until.is_some_and(|until| now < until) {
            return;
        }
        self.bell_muted_until = Some(now + Duration::from_millis(500));
        if let Some(handle) = self.window_handle {
            let _ = cx.update_window(handle, |_, window, _| window.play_system_bell());
        }
    }

    /// 从 pty 的 termios 读取 VERASE（原版 `getErase()`）。
    fn tty_erase_byte(&self) -> Option<u8> {
        let fd = self.master.as_raw_fd()?;
        // SAFETY: fd 来自仍存活的 pty master；tcgetattr 只写入调用方提供的
        // termios 结构，失败时返回 -1（不改内存）。
        let mut termios: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut termios) } != 0 {
            return None;
        }
        let erase = termios.c_cc[libc::VERASE];
        (erase != 0).then_some(erase)
    }

    /// 原版 `QTermWidget::hasRunningProcess()`：前台进程组与 shell 不同，
    /// 即终端里还有命令在跑（关闭标签/窗口前的确认依据）。
    pub fn has_running_process(&self) -> bool {
        let Some(foreground) = self.foreground_pid() else {
            return false;
        };
        match self.child.as_ref().and_then(|child| child.process_id()) {
            Some(shell) => foreground != shell as i32,
            None => false,
        }
    }

    /// 前台进程组组长（`tcgetpgrp`，原版 `Pty::foregroundProcessGroup`）。
    fn foreground_pid(&self) -> Option<i32> {
        self.master.process_group_leader()
    }

    /// 标签标题参数（原版 `m_tabArgs` / `m_remoteTabArgs`）。
    ///
    /// 目录与程序名取前台进程：原版 `Session::getProcessInfo()` 在前台进程
    /// 活跃时用前台进程、否则退回 shell 进程；`tcgetpgrp` 在提示符下就是
    /// shell 自己，天然覆盖两种情况。
    pub fn title_args(&self) -> TitleArgs {
        let home = std::env::var("HOME").unwrap_or_default();
        let dir = self.title_directory();
        let program = self
            .foreground_pid()
            .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_default();
        let shell_title = self
            .initial_title
            .clone()
            .filter(|title| !title.is_empty())
            .or_else(|| (!self.title.is_empty()).then(|| self.title.clone()))
            .unwrap_or_default();
        // %w 默认格式展示 shell 标题：`user@host: ~/work/repo` 在标签上
        // 只显示最后一段目录名（完整标题仍留在 self.title，退出提示等
        // 场景不受影响）。
        let shell_title = titles::short_shell_title(&shell_title);
        TitleArgs {
            program,
            dir_short: titles::short_dir(&dir, &home),
            dir_long: titles::long_dir(&dir, &home),
            session: self.session_number,
            // 远程会话的 %u/%U/%h 用服务器用户名/地址（原版 m_remoteTabArgs）。
            user: self
                .remote_tab_args
                .as_ref()
                .map(|(user, _)| user.clone())
                .unwrap_or_else(whoami),
            host: self
                .remote_tab_args
                .as_ref()
                .map(|(_, host)| host.clone())
                .unwrap_or_else(hostname),
            shell_title,
        }
    }

    /// 标题里的当前目录：前台进程的 cwd，取不到时退回 shell 的 cwd。
    fn title_directory(&self) -> String {
        for pid in [
            self.foreground_pid(),
            self.child.as_ref().and_then(|child| child.process_id()).map(|pid| pid as i32),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(path) = std::fs::read_link(format!("/proc/{pid}/cwd")) {
                return path.to_string_lossy().to_string();
            }
        }
        self.workdir
            .clone()
            .unwrap_or_else(|| std::env::var("HOME").unwrap_or_else(|_| "/".to_string()))
    }

    /// 当前生效的标签格式：重命名过的终端优先用本终端格式（原版
    /// `m_tabFormat.currentTabFormat`），否则跟随设置。
    pub fn tab_title_format(&self, settings: &Settings) -> String {
        self.custom_tab_title_format
            .clone()
            .unwrap_or_else(|| settings.tab_title_format.clone())
    }

    pub fn remote_tab_title_format(&self, settings: &Settings) -> String {
        self.custom_remote_tab_title_format
            .clone()
            .unwrap_or_else(|| settings.remote_tab_title_format.clone())
    }

    /// 原版 `TermWidget::renameTabFormat`：只作用于当前终端（isGlobal=false），
    /// 之后全局设置变化不再覆盖它。
    pub fn rename_tab_format(
        &mut self,
        tab_format: String,
        remote_tab_format: String,
        cx: &mut Context<Self>,
    ) {
        self.custom_tab_title_format = Some(tab_format);
        self.custom_remote_tab_title_format = Some(remote_tab_format);
        cx.notify();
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
    ///
    /// 返回是否命中：窗口侧据此设置查找栏的 `setMismatchAlert` 告警态。
    pub fn find_next(&mut self, backwards: bool, cx: &mut Context<Self>) -> bool {
        if self.search_query.is_empty() {
            return false;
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
            // 原版 `noMatchFound`：清除旧选择并给搜索框告警态。
            self.search_current = None;
            self.term.selection = None;
            cx.notify();
            return false;
        };
        self.search_current = Some(found);
        self.select_search_match(found);
        self.scroll_search_hit_to_top(found.start.line);
        cx.notify();
        true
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
            self.write_text(&format!("\x1b[200~{text}\x1b[201~"));
        } else {
            self.write_text(text);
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

    fn mouse_report(
        &mut self,
        position: Point<Pixels>,
        button: u8,
        kind: MouseReportKind,
        mods: KeyModifiers,
    ) {
        let mode = self.term.mode();
        if !mode.intersects(TermMode::MOUSE_MODE) {
            return;
        }
        let (point, _) = self.cell_from_position(position);
        let vp = self::term_viewport_row(&self.term, point).unwrap_or(0);
        let x = point.column.0 as u16 + 1;
        let y = vp as u16 + 1;
        if let Some(bytes) = encode_mouse_report(*mode, button, kind, x, y, mods) {
            self.write(&bytes);
        }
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
        if let Some(bytes) = encode_mouse_report(
            *self.term.mode(),
            cb,
            MouseReportKind::Press,
            x,
            y,
            KeyModifiers::default(),
        ) {
            self.write(&bytes);
        }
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

        // QMenu 弹出期间键盘被抓取：Esc 关闭菜单，其余按键只用于菜单导航，
        // 不能穿透写进 PTY。
        if self.context_menu.is_some() {
            if keystroke.key == "escape" {
                self.close_context_menu(cx);
            }
            return;
        }

        if self.waiting_close {
            // keep-open 下进程已退出：普通标签任意键关闭（原版 keyPressedSignal →
            // Session::finished → onTermClosed）；插件标签改为重启（不可关闭）。
            let action = if self.restart_on_exit {
                TerminalAction::RestartPane
            } else {
                TerminalAction::ClosePane
            };
            self.action(action, window, cx);
            return;
        }

        // 原版 `MainWindow::eventFilter` 的下载输入拦截：用户按回车后先注入
        // `sz "${files[@]}"` 触发远端发送，再走 Ctrl+@/cd/rz 的本地接收流程。
        if self.enter_sz_command {
            let enter = keystroke.key.eq_ignore_ascii_case("enter")
                || keystroke.key.eq_ignore_ascii_case("return");
            if enter {
                self.enter_sz_command = false;
                let dir = self.download_dir.take().unwrap_or_default();
                self.write_text("\nsz \"${files[@]}\"");
                self.write(b"\r");
                self.write(b"\r\n");
                self.schedule_download_finish(dir, cx);
                return;
            }
            // 原版：Ctrl+C / Ctrl+D 取消等待下载输入，按键本身继续送给终端。
            if keystroke.modifiers.control
                && !keystroke.modifiers.shift
                && !keystroke.modifiers.alt
                && !keystroke.modifiers.platform
                && matches!(keystroke.key.to_ascii_lowercase().as_str(), "c" | "d")
            {
                self.enter_sz_command = false;
                self.download_dir = None;
            }
        }

        // 原版内置 QShortcut（MainWindow::QKEYSEQUENCE_*_BUILTIN），不可改键：
        // Shift+Ins 粘贴、Ctrl+Ins 复制。
        if keys::matches_shortcut(
            "Shift+Ins",
            &keystroke.key.to_lowercase(),
            keystroke.modifiers.control,
            keystroke.modifiers.shift,
            keystroke.modifiers.alt,
            keystroke.modifiers.platform,
        ) {
            let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
            self.paste_text(&text);
            return;
        }
        if keys::matches_shortcut(
            "Ctrl+Ins",
            &keystroke.key.to_lowercase(),
            keystroke.modifiers.control,
            keystroke.modifiers.shift,
            keystroke.modifiers.alt,
            keystroke.modifiers.platform,
        ) {
            self.copy_selection(cx);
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
            self.zoom_font(1, cx);
            return;
        }
        if self.matches("terminal/zoom_out", keystroke) {
            self.zoom_font(-1, cx);
            return;
        }
        if self.matches("terminal/default_size", keystroke) {
            // 原版 Ctrl+0：page->setFontSize(Settings::fontSize())，回到设置里的字号。
            self.font_point_size = fonts::clamp_font_size(self.settings.font_size);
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
        // 切换到标签 1..9 走配置（原版 createNewShotcut("shortcuts.tab.
        // switch_label_win_N")，不是写死的 Ctrl+Shift+数字）。
        const SWITCH_LABEL_SHORTCUTS: [&str; 9] = [
            "tab/switch_label_win_1",
            "tab/switch_label_win_2",
            "tab/switch_label_win_3",
            "tab/switch_label_win_4",
            "tab/switch_label_win_5",
            "tab/switch_label_win_6",
            "tab/switch_label_win_7",
            "tab/switch_label_win_8",
            "tab/switch_label_win_9",
        ];
        for (index, name) in SWITCH_LABEL_SHORTCUTS.iter().enumerate() {
            if self.matches(name, keystroke) {
                self.action(TerminalAction::SwitchTabLabel(index + 1), window, cx);
                return;
            }
        }
        if self.matches("tab/select_upper_workspace", keystroke) {
            self.action(
                TerminalAction::FocusPaneDirection(FocusDirection::Up),
                window,
                cx,
            );
            return;
        }
        if self.matches("tab/select_lower_workspace", keystroke) {
            self.action(
                TerminalAction::FocusPaneDirection(FocusDirection::Down),
                window,
                cx,
            );
            return;
        }
        if self.matches("tab/select_left_workspace", keystroke) {
            self.action(
                TerminalAction::FocusPaneDirection(FocusDirection::Left),
                window,
                cx,
            );
            return;
        }
        if self.matches("tab/select_right_workspace", keystroke) {
            self.action(
                TerminalAction::FocusPaneDirection(FocusDirection::Right),
                window,
                cx,
            );
            return;
        }
        if self.matches("tab/close_workspace", keystroke) {
            self.action(TerminalAction::ClosePane, window, cx);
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
        // 原版键名就是拼错的 `horionzal_split`（default-config.json / mainwindow.cpp）。
        if self.matches("tab/horionzal_split", keystroke) {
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
        // 远程服务器可配置退格/删除键序列（原版 setBackspaceMode/setDeleteMode，
        // 连接成功后按 server-config 应用）。无修饰的这两个键走配置序列。
        if !mods.control && !mods.shift && !mods.alt && !mods.meta {
            let lower = keystroke.key.to_ascii_lowercase();
            let sequence = match lower.as_str() {
                "backspace" => Some(self.backspace_seq.clone()),
                "delete" => Some(self.delete_seq.clone()),
                _ => None,
            };
            if let Some(bytes) = sequence {
                self.write(&bytes);
                if self.settings.scroll_on_key {
                    self.term.scroll_display(Scroll::Bottom);
                    cx.notify();
                }
                return;
            }
        }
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
            // 非 UTF-8 编码下把可打印字符按当前编码写回（原版 setTextCodec
            // 同时作用于输入方向）；控制序列是 ASCII，转码后保持不变。
            let bytes = match std::str::from_utf8(&bytes) {
                Ok(text) if self.active_encoding() != UTF_8 => self.encode_input(text),
                _ => bytes,
            };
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
                    // 16..=255 是标准 xterm 色立方/灰阶；herdr、256 色
                    // LS_COLORS 等大量程序依赖它，不能退回前景色。
                    crate::theme::indexed_color(i)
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

    fn build_rows(
        &self,
        font: Font,
        font_size: Pixels,
        window: &mut Window,
        selection: &[(usize, usize, usize)],
        selection_colors: (crate::theme::Rgb, crate::theme::Rgb),
    ) -> (Vec<ShapedLine>, Vec<Vec<BoxCell>>) {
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
            .enumerate()
            .map(|(row, cells)| {
                let mut text = String::new();
                let mut runs: Vec<TextRun> = Vec::new();
                let mut boxes: Vec<BoxCell> = Vec::new();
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
                    let column = cell.point.column.0;
                    let selected = selection
                        .iter()
                        .any(|(r, start, end)| *r == row && column >= *start && column < *end);
                    let inverse = cell.flags.contains(Flags::INVERSE);
                    let mut fg = self.resolve_color(cell.fg);
                    let mut bg = self.resolve_color(cell.bg);
                    if inverse {
                        std::mem::swap(&mut fg, &mut bg);
                    }
                    let mut fg_bytes = rgba(fg);
                    let bg_bytes = rgba(bg);
                    if cell.flags.contains(Flags::DIM) && !selected {
                        fg_bytes = rgba(fg.blend(bg, 0.45));
                    }
                    // 选中单元直接换成系统高亮前景/背景（Qt 的
                    // Highlight/HighlightedText），保证任何配色下都可见。
                    let bg = if selected {
                        fg_bytes = rgba(selection_colors.0);
                        Some(rgba(selection_colors.1))
                    } else if bg_bytes == bg_default {
                        None
                    } else {
                        Some(bg_bytes)
                    };
                    // 盒绘字符记下来，稍后用矢量线覆盖字体自带的有缝字形。
                    if !cell.flags.contains(Flags::HIDDEN)
                        && let Some(segments) = box_segments(cell.c)
                    {
                        boxes.push(BoxCell {
                            column,
                            segments,
                            color: hsla_from(fg_bytes),
                        });
                    }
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
                let shaped = window.text_system().shape_line(
                    SharedString::from(text),
                    font_size,
                    &runs,
                    Some(px(self.cell_width)),
                );
                (shaped, boxes)
            })
            .collect::<Vec<(ShapedLine, Vec<BoxCell>)>>()
            .into_iter()
            .unzip()
    }

    /// 选区按视口行展开为 `(行, 起始列, 结束列[不含])`。
    ///
    /// 多行普通选区首行从起点列到行末、末行从 0 到终点列；块选区每行都取
    /// 相同的列区间。逐行给区间而不是一个大矩形，才能只高亮真正选中的格。
    fn selection_rows(&self) -> Vec<(usize, usize, usize)> {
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
        let first = start.line.min(end.line);
        let last = start.line.max(end.line);
        if range.is_block {
            let from = start.column.min(end.column).0;
            let to = start.column.max(end.column).0.saturating_add(1);
            return (first..=last).map(|row| (row, from, to)).collect();
        }
        // 普通选区：起点/终点可能在跨越行后互换。
        let (head_line, head_col, tail_line, tail_col) = if start.line <= end.line {
            (start.line, start.column.0, end.line, end.column.0)
        } else {
            (end.line, end.column.0, start.line, start.column.0)
        };
        (first..=last)
            .map(|row| {
                let from = if row == head_line { head_col } else { 0 };
                let to = if row == tail_line {
                    tail_col.saturating_add(1)
                } else {
                    self.cols
                };
                (row, from, to)
            })
            .collect()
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

    /// 当前选区文本（原版 `MainWindow::selectedText()`，自定义命令“添加”
    /// 对话框用它预填命令框）；空选区返回空串。
    pub fn selected_text(&self) -> String {
        self.selection_text().unwrap_or_default()
    }

    /// 当前选区文本（原版 `TerminalDisplay::selectedText()`）；空选区视为无。
    fn selection_text(&self) -> Option<String> {
        self.term
            .selection_to_string()
            .filter(|text| !text.is_empty())
    }

    fn clipboard_has_text(cx: &App) -> bool {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .map(|text| !text.is_empty())
            .unwrap_or(false)
    }

    fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.context_submenu = None;
        self.context_link = None;
        cx.notify();
    }

    /// 菜单项被点击：只收起菜单，保留 `context_link` 供随后的
    /// 延迟动作（“打开链接/复制链接”）使用。
    fn dismiss_context_menu(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.context_submenu = None;
        cx.notify();
    }

    /// 采集构建右键菜单所需的实时状态（与 `MenuParams` 字段一一对应）。
    fn menu_params(&self, window: &Window, cx: &App) -> MenuParams {
        let selection = self.selection_text().unwrap_or_default();
        let cwd = self.working_directory();
        let context = self.menu_context.get();
        MenuParams {
            link: self.context_link.clone(),
            has_selection: !selection.is_empty(),
            clipboard_nonempty: Self::clipboard_has_text(cx),
            open_file: !self.remote
                && !selection.is_empty()
                && open_file_from_selection(&cwd, &selection).is_some(),
            remote: self.remote,
            layer: context.layer,
            parent_vertical: context.parent_vertical,
            pane_count: context.pane_count,
            can_create: context.can_create,
            fullscreen: window.is_fullscreen(),
            quake: context.quake,
        }
    }

    /// 处理菜单项。复制/粘贴/打开/链接/搜索等只涉及终端自身的动作在这里
    /// 直接完成；需要窗口侧执行的动作（分屏/关标签/查找/设置等）原样返回，
    /// 由调用方在**终端实体借用释放后**派发——窗口侧处理这些动作时会
    /// 读取/更新同一个 Terminal，在实体更新回调里同步调用会触发
    /// “cannot read ... while it is already being updated” panic。
    fn context_menu_action(
        &mut self,
        action: usize,
        cx: &mut Context<Self>,
    ) -> Option<TerminalAction> {
        use menu_action::*;
        self.context_menu = None;
        self.context_submenu = None;
        let link = self.context_link.take();
        let selection = self.selection_text();
        match action {
            LINK_OPEN => {
                if let Some(link) = link {
                    open_external(&link.target());
                }
            }
            LINK_COPY => {
                if let Some(link) = link {
                    cx.write_to_clipboard(ClipboardItem::new_string(link.text));
                }
            }
            COPY => self.copy_selection(cx),
            PASTE => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.paste_text(&text);
                }
            }
            OPEN_FILE => {
                let cwd = self.working_directory();
                if let Some(path) = selection
                    .as_deref()
                    .and_then(|text| open_file_from_selection(&cwd, text))
                {
                    spawn_detached("xdg-open", [path.as_os_str()]);
                }
            }
            OPEN_FILE_MANAGER => {
                let cwd = self.working_directory();
                open_in_file_manager(&cwd, selection.as_deref().unwrap_or(""));
            }
            SPLIT_HORIZONTAL => {
                return Some(TerminalAction::NewTerminal { vertical: false });
            }
            SPLIT_VERTICAL => {
                return Some(TerminalAction::NewTerminal { vertical: true });
            }
            CLOSE_WORKSPACE => return Some(TerminalAction::ClosePane),
            CLOSE_OTHER_WORKSPACES => return Some(TerminalAction::CloseOtherPanes),
            NEW_TAB => return Some(TerminalAction::NewTab),
            FULLSCREEN => return Some(TerminalAction::ToggleFullscreen),
            FIND => return Some(TerminalAction::OpenFind),
            SEARCH_BING | SEARCH_BAIDU | SEARCH_GITHUB | SEARCH_STACK_OVERFLOW => {
                if let Some(selection) = selection {
                    if let Some(url) = search_engine_url(action, &selection) {
                        open_external(&url);
                    }
                }
            }
            ENCODING => return Some(TerminalAction::OpenEncoding),
            CUSTOM_COMMANDS => return Some(TerminalAction::OpenCommands),
            REMOTE_MANAGEMENT => return Some(TerminalAction::OpenRemote),
            UPLOAD => return Some(TerminalAction::UploadFile),
            DOWNLOAD => return Some(TerminalAction::DownloadFile),
            SETTINGS => return Some(TerminalAction::OpenSettings),
            _ => {}
        }
        cx.notify();
        None
    }

    /// 把纯数据菜单项转换成 dtk-gpui 菜单元素；`submenu_left` 控制“搜索”
    /// 子菜单的展开方向（靠近窗格右缘时向左）。
    fn paint_context_menu(
        &mut self,
        entries: Vec<MenuEntry>,
        submenu_left: bool,
        max_height: gpui_kit::Pixels,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        use dtk_gpui::widgets::{TitlebarMenu, TitlebarMenuItem};
        fn to_item(entry: &MenuEntry) -> TitlebarMenuItem {
            let mut item = TitlebarMenuItem::new(entry.label);
            if entry.separator_before {
                item = item.separator_before();
            }
            item = item.disabled(entry.disabled).action(entry.action);
            if !entry.children.is_empty() {
                item = item.children(entry.children.iter().map(to_item));
            }
            item
        }
        let weak = cx.weak_entity();
        let item_weak = weak.clone();
        let hover_weak = weak.clone();
        let close_weak = weak;
        // 窗口侧动作在实体借用之外派发（见 `context_menu_action` 注释）。
        let action_handler = self.action_handler.clone();
        TitlebarMenu::new(format!(
            "terminal-context-menu-{}-{}",
            self.pane_id, self.context_menu_seq
        ))
        .items(entries.iter().map(to_item))
        .open_submenu(self.context_submenu)
        .submenu_left(submenu_left)
        .max_height(max_height)
        .on_item(move |action, window, cx| {
            // 先同步收起菜单（短借用），再在下一帧处理动作。
            let menu_weak = item_weak.clone();
            let _ = menu_weak.update(cx, |this, cx| this.dismiss_context_menu(cx));
            let action_weak = item_weak.clone();
            let handler = action_handler.clone();
            window.defer(cx, move |window, cx| {
                let pending = action_weak
                    .update(cx, |this, cx| this.context_menu_action(action, cx))
                    .ok()
                    .flatten();
                if let Some(action) = pending {
                    if let Some(handler) = handler {
                        handler(action, window, cx);
                    }
                }
            });
        })
        .on_hover_item(move |index, _, cx| {
            let _ = hover_weak.update(cx, |this, cx| {
                if this.context_submenu != Some(index) {
                    this.context_submenu = Some(index);
                    cx.notify();
                }
            });
        })
        .on_close_submenu(move |_, cx| {
            let _ = close_weak.update(cx, |this, cx| {
                if this.context_submenu.take().is_some() {
                    cx.notify();
                }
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

/// 输入法提交桥接。
///
/// 原版 QTermWidget 通过 `inputMethodEvent` 接收输入法提交文本并写进 PTY；
/// GPUI 对应的是 `EntityInputHandler`（由 `window.handle_input` 在绘制帧
/// 注册）。终端没有编辑器式文本缓冲区，因此这里只实现提交与光标定位：
/// - 预编辑（拼音）只由输入法候选窗展示，不写 PTY；
/// - 回车选定候选词后 `replace_text_in_range` 拿到提交文本，按终端编码写入。
impl EntityInputHandler for Terminal {
    fn text_for_range(
        &mut self,
        _range: Range<usize>,
        _adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        // 终端没有文档偏移；返回 0..0，候选窗位置由 bounds_for_range 给出。
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            return;
        }
        self.write_text(text);
        self.reset_blink();
        if self.settings.scroll_on_key {
            self.term.scroll_display(Scroll::Bottom);
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        _new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        // 预编辑文本只在输入法候选窗里显示；提交前的拼音不能发给 shell。
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let content = self.term.renderable_content();
        let viewport = alacritty_terminal::term::point_to_viewport(
            self.term.grid().display_offset(),
            content.cursor.point,
        )?;
        Some(Bounds {
            origin: Point::new(
                element_bounds.origin.x
                    + px(viewport.column.0 as f32 * self.cell_width),
                element_bounds.origin.y + px(viewport.line as f32 * self.line_height),
            ),
            size: size(
                px(self.cell_width.max(1.0)),
                px(self.line_height.max(1.0)),
            ),
        })
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        !self.exited
    }
}

impl Terminal {
    /// 延后补推输入法候选窗位置。
    ///
    /// XIM 的输入上下文（IC）在窗口获得焦点时异步创建：创建完成前发
    /// `SetIcValues` 会被服务器拒绝，并让后续 XIM 请求/应答错位（输入法
    /// 从此失效）。等一小段时间、IC 建好后再推首个位置。
    fn schedule_ime_settle_push(&self, window: &mut Window, cx: &mut Context<Self>) {
        const IME_IC_SETTLE: Duration = Duration::from_millis(300);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(IME_IC_SETTLE).await;
            let _ = this.update_in(cx, |_, window, _| {
                window.invalidate_character_coordinates();
            });
        })
        .detach();
    }
}

impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let face = Self::terminal_font(&self.settings.font);
        // 原版 TerminalDisplay::fontChange：行高 = ascent+descent、
        // 列宽 = REPCHAR 平均 advance 四舍五入（见 `fonts::measure_cell`）。
        let metrics = fonts::measure_cell(window.text_system(), &face, self.font_point_size);
        self.cell_width = metrics.cell_width;
        self.line_height = metrics.line_height;
        // 记下窗口句柄：process() 里收到 BEL 时没有 Window 参数，靠它回调
        // `play_system_bell`。
        self.window_handle = Some(window.window_handle());
        let font_px = px(metrics.font_px);
        let line_height_px = px(metrics.line_height);
        // 选区按 Qt 的 Highlight/HighlightedText 配色渲染：只叠一层半透明色
        // 在用户看来几乎等于没有选中效果。
        let palette = cx.dtk_palette().clone();
        let selection_colors = (
            dtk_rgb(palette.highlighted_text()),
            dtk_rgb(palette.highlight()),
        );
        let selection = self.selection_rows();
        let (rows, box_rows) =
            self.build_rows(face, font_px, window, &selection, selection_colors);
        let search = self.search_ranges();
        // 原版仅在窗口特效开启时应用不透明度：`setTermOpacity` 在没有
        // `hasBlurWindow()` 的环境里强制 1.0（termwidget.cpp:1153-1166）。
        let opacity =
            dtk_gpui::widgets::window_effects::effective_opacity(self.settings.opacity);
        let background = theme::terminal_background(&self.scheme, opacity);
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
        // 输入法候选窗要贴着终端光标。GPUI 只在窗口获得焦点、创建 XIM IC 时
        // 读一次位置（`get_ime_area`），之后不会跟随光标；位置变了必须由应用
        // 主动 `invalidate_character_coordinates`。这里只记录“需要推送”，
        // 真正调用放在 canvas paint 里：那时本帧的 InputHandler 刚注册完，
        // 平台下一帧回调一定能拿到它（首次聚焦时上一帧还没有 handler）。
        let ime_push = match cursor {
            Some((row, col, _)) if focused => {
                let spot = (row, col.0);
                let first = self.ime_spot.is_none();
                let changed = !first && self.ime_spot != Some(spot);
                self.ime_spot = Some(spot);
                if first {
                    // 刚获得焦点时 IC 还在异步创建，立刻推送会被 XIM 服务器
                    // 拒绝，所以首个位置延后补推（见 `schedule_ime_settle_push`）。
                    self.schedule_ime_settle_push(window, cx);
                }
                changed
            }
            _ => {
                // 失焦或光标不在视口内：清掉记录，下次聚焦时重新推送。
                self.ime_spot = None;
                false
            }
        };
        let cursor_color = self.scheme.cursor.hsla();
        let weak = cx.weak_entity();
        // IME：GPUI 把 XIM/输入法的提交文本交给当前帧注册的 InputHandler。
        // 终端没有文本编辑器式的“文档”，但仍要把提交文本写入 PTY——不注册
        // 时中文输入法回车确认的文字会被直接丢弃（只表现为输入法候选窗消失）。
        let ime_entity = cx.entity();
        let ime_focus = self.focus_handle.clone();
        let cell_width = self.cell_width;
        let row_height = self.line_height;

        let canvas_element = canvas(
            move |bounds, _window, cx| {
                let _ = weak.update(cx, |this, cx| this.resize_to_bounds(bounds, cx));
                bounds
            },
            move |bounds, _, window, cx| {
                window.handle_input(
                    &ime_focus,
                    ElementInputHandler::new(bounds, ime_entity.clone()),
                    cx,
                );
                if ime_push {
                    window.invalidate_character_coordinates();
                }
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
                // GPUI 的 ShapedLine::paint 只画字形/装饰，不画 TextRun 的背景；
                // 背景必须单独走 paint_background。漏掉这一步时，反色（nvtop
                // 选中行）和选区背景都会被静默丢弃。
                for (row, line) in rows.iter().enumerate() {
                    let origin = Point::new(
                        bounds.origin.x,
                        bounds.origin.y + px(row_height * row as f32),
                    );
                    let _ = line.paint_background(
                        origin,
                        line_height_px,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
                // 高亮先画、文字后画：选区/搜索命中是文字的背景色。反过来
                // （先画文字再盖高亮）选中区域的字符会被高亮色遮住，nvtop 等
                // 程序的选中行和复制选区都会“只剩高亮、看不见字”。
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
                for (row, line) in rows.iter().enumerate() {
                    let origin = Point::new(
                        bounds.origin.x,
                        bounds.origin.y + px(row_height * row as f32),
                    );
                    let _ = line.paint(origin, line_height_px, TextAlign::Left, None, window, cx);
                }
                // 盒绘字符补画在文字之上：字体字形不跨满单元格时，
                // herdr/vim 的边框会断成一截一截，矢量线把半段补齐。
                for (row, cells) in box_rows.iter().enumerate() {
                    let y = bounds.origin.y + px(row_height * row as f32);
                    for cell in cells {
                        let x = bounds.origin.x + px(cell.column as f32 * cell_width);
                        paint_box_segments(
                            window,
                            Point::new(x, y),
                            (cell_width, line_height_px.as_f32()),
                            cell.segments,
                            cell.color,
                        );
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
            .bg(background)
            .track_focus(&self.focus_handle)
            .child(canvas_element);
        // 菜单展开时放开裁切，让菜单可以越出终端区画到标题栏（见下方
        // y 的窗口级钳制）；其余时间终端内容必须裁在窗格内。
        if self.context_menu.is_none() {
            root = root.overflow_hidden();
        }

        if let Some(anchor) = self.context_menu {
            // 锚点存窗口坐标，渲染时换算成窗格内坐标（见字段注释）。
            let position = Point::new(
                anchor.x - self.bounds.origin.x,
                anchor.y - self.bounds.origin.y,
            );
            let entries = context_menu_entries(&self.menu_params(window, cx));
            let width = dtk_gpui::widgets::menu_width_for_items(
                entries.iter().map(|entry| (entry.label, !entry.children.is_empty())),
                approximate_text_width,
            ) as f32;
            let separator_count = entries.iter().filter(|entry| entry.separator_before).count();
            let height = dtk_gpui::widgets::menu_height_for(entries.len(), separator_count) as f32;
            let pane_width = self.bounds.size.width.as_f32();
            // 菜单打开时窗口侧会放开 overflow 裁切，纵向可以越过终端区顶端
            // 画到标题栏上（QMenu 是屏幕级弹窗，不受父窗口裁剪）。纵向范围
            // 以整个窗口为界；横向仍限制在窗格内，避免叠加到相邻分屏之上。
            let pane_top = self.bounds.origin.y.as_f32();
            let viewport_height = window.viewport_size().height.as_f32();
            let min_y = -pane_top;
            let max_y = (viewport_height - pane_top - height).max(min_y);
            let x = position
                .x
                .as_f32()
                .min((pane_width - width).max(0.0))
                .max(0.0);
            let y = position.y.as_f32().clamp(min_y, max_y);
            // 雷神窗很矮时（最小 185px）菜单比窗口还高：QMenu 是屏幕级弹窗，
            // 可以越出窗口；窗口内叠层只能把菜单限制在视口内并滚动。
            let menu_top = (pane_top + y).max(0.0);
            let menu_max_height = (viewport_height - menu_top - 4.0).max(0.0);
            let submenu_left = x + width * 2.0 > pane_width;
            // 透明遮罩盖住整个窗格：菜单打开期间点击外部只关闭菜单，
            // 不触发选区/输入（QMenu 的弹出抓取语义）。纵向延伸到标题栏，
            // 与菜单可越过终端区顶端保持一致。
            root = root.child(
                div()
                    .id(("context-menu-scrim", self.pane_id))
                    .absolute()
                    .left(px(0.))
                    .top(px(-pane_top))
                    .right(px(0.))
                    .bottom(px(0.))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.close_context_menu(cx);
                        cx.stop_propagation();
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| {
                        this.close_context_menu(cx);
                        cx.stop_propagation();
                    })),
            );
            root = root.child(deferred(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    // 终端根节点是 I 型指针，菜单恢复普通箭头。
                    .cursor(CursorStyle::Arrow)
                    // 菜单内部自己处理点击；不能冒泡到终端根节点的选区/按键处理。
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(self.paint_context_menu(
                        entries,
                        submenu_left,
                        px(menu_max_height),
                        cx,
                    )),
            ));
        }

        root.on_key_down(cx.listener(Self::handle_key))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.close_context_menu(cx);
                this.focus_handle.focus(window, cx);
                // 原版 TerminalDisplay::mousePressEvent 先 emit leftMouseClick：
                // 窗口侧据此 showPlugin(NONE)，收起查找栏/右侧插件。
                this.action(TerminalAction::LeftClicked, window, cx);
                let mods = KeyModifiers {
                    control: event.modifiers.control,
                    shift: event.modifiers.shift,
                    alt: event.modifiers.alt,
                    meta: event.modifiers.platform,
                };
                // 原版 TerminalDisplay：程序请求鼠标上报且未按 Shift 时把左键
                // 交给程序；Shift 强制恢复本地选区。
                if this.term.mode().intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
                    this.mouse_report(event.position, 0, MouseReportKind::Press, mods);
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
                // 原版 customContextMenuCall：先 setFocus()，再 showPlugin(NONE)
                // 收起搜索栏等插件，最后弹菜单。
                this.focus_handle.focus(window, cx);
                let mods = KeyModifiers {
                    control: event.modifiers.control,
                    shift: event.modifiers.shift,
                    alt: event.modifiers.alt,
                    meta: event.modifiers.platform,
                };
                // 原版 TerminalDisplay::mousePressEvent：`_mouseMarks || Shift`
                // 时发 `configureRequest` 弹菜单，否则把右键上报给程序。
                if this.term.mode().intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
                    this.mouse_report(event.position, 2, MouseReportKind::Press, mods);
                    cx.notify();
                    return;
                }
                this.action(TerminalAction::ContextMenuRequested, window, cx);
                let (point, _) = this.cell_from_position(event.position);
                this.context_link = link_hotspot_at(&this.term, this.cols, point);
                this.context_submenu = None;
                this.context_menu_seq += 1;
                // 存窗口坐标：收起搜索栏后窗格原点会变，渲染时再换算
                //（见 `context_menu` 字段注释）。
                this.context_menu = Some(event.position);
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
                    // Shift 在原版里临时屏蔽鼠标上报（用于本地选词）；
                    // 选区拖拽开始后也不再上报，避免程序收到无配对的移动事件。
                    if !event.modifiers.shift && !this.selecting {
                        this.mouse_report(event.position, btn, MouseReportKind::Motion, mods);
                    }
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
                // 选区拖拽（Shift 强制本地选词）没有向程序发过 press，
                // 也就不能发孤立的 release。
                if !this.selecting {
                    this.mouse_report(event.position, 0, MouseReportKind::Release, mods);
                }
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
                // 只有右键被上报给程序时才发 release（Shift 弹菜单时程序
                // 没收到 press，也不能收到孤立的 release）。
                if this.term.mode().intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
                    this.mouse_report(event.position, 2, MouseReportKind::Release, mods);
                }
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
                        // 原版 zoomIn/zoomOut：滚轮向上放大、向下缩小，步长 1，
                        // 只改本终端显示字号（不写回设置）。
                        let delta = if dy > 0.0 { 1 } else { -1 };
                        this.zoom_font(delta, cx);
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
            // 终端文本区的鼠标指针是文本输入形（I 型）；herdr 等 TUI 打开鼠标
            // 上报时也不改变，程序想改指针只能靠 OSC 22（原版同样不支持）。
            .cursor(CursorStyle::IBeam)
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
            ExitFeedback::Hint(crate::t!("按任意键退出"))
        );
        assert_eq!(
            ExitPolicy::new(true).feedback("Terminal", None),
            ExitFeedback::Hint(crate::t!("按任意键退出"))
        );
    }
}

#[cfg(test)]
mod mouse_report_tests {
    use super::{MouseReportKind, encode_mouse_report};
    use crate::keys::Modifiers;
    use alacritty_terminal::term::TermMode;

    fn mode(bits: &[TermMode]) -> TermMode {
        bits.iter().fold(TermMode::empty(), |acc, bit| acc | *bit)
    }

    #[test]
    fn sgr_motion_carries_the_xterm_motion_bit() {
        // 1002 按钮事件跟踪 + 1006：移动必须是 button+32。修复前移动被编码成
        // 新的按下，herdr 等 TUI 会把拖拽当成连点，拖拽选择完全失效。
        let m = mode(&[TermMode::MOUSE_DRAG, TermMode::SGR_MOUSE]);
        assert_eq!(
            encode_mouse_report(m, 0, MouseReportKind::Press, 10, 5, Modifiers::default())
                .unwrap(),
            b"\x1b[<0;10;5M"
        );
        assert_eq!(
            encode_mouse_report(m, 0, MouseReportKind::Motion, 10, 5, Modifiers::default())
                .unwrap(),
            b"\x1b[<32;10;5M"
        );
        // 1006 松开：按钮号保持原值、以 'm' 结尾（原版 sendMouseEvent）。
        assert_eq!(
            encode_mouse_report(m, 0, MouseReportKind::Release, 10, 5, Modifiers::default())
                .unwrap(),
            b"\x1b[<0;10;5m"
        );
        assert_eq!(
            encode_mouse_report(m, 1, MouseReportKind::Release, 10, 5, Modifiers::default())
                .unwrap(),
            b"\x1b[<1;10;5m"
        );
    }

    #[test]
    fn x10_motion_and_release_match_original() {
        let m = mode(&[TermMode::MOUSE_DRAG]);
        // X10：首字节 = cb + 32；坐标也是 +32（1,1 → '!'）。
        assert_eq!(
            encode_mouse_report(m, 0, MouseReportKind::Press, 1, 1, Modifiers::default())
                .unwrap(),
            b"\x1b[M !!"
        );
        // 移动 = (0 + 32) + 32 = 64 = '@'。
        assert_eq!(
            encode_mouse_report(m, 0, MouseReportKind::Motion, 1, 1, Modifiers::default())
                .unwrap(),
            b"\x1b[M@!!"
        );
        // 松开一律编码为 3，与按的是哪个键无关。
        assert_eq!(
            encode_mouse_report(m, 2, MouseReportKind::Release, 1, 1, Modifiers::default())
                .unwrap(),
            b"\x1b[M#!!"
        );
    }

    #[test]
    fn motion_bit_requires_button_event_tracking() {
        // 只开 1000（按下/松开）时没有 motion 语义：保持原版行为不加 32。
        let m = mode(&[TermMode::MOUSE_REPORT_CLICK]);
        assert_eq!(
            encode_mouse_report(m, 0, MouseReportKind::Motion, 1, 1, Modifiers::default())
                .unwrap(),
            b"\x1b[M !!"
        );
        // 1003（任意移动）同样算 motion。
        let m = mode(&[TermMode::MOUSE_MOTION]);
        assert_eq!(
            encode_mouse_report(m, 0, MouseReportKind::Motion, 1, 1, Modifiers::default())
                .unwrap(),
            b"\x1b[M@!!"
        );
    }

    #[test]
    fn x10_modifiers_and_wheel_match_original() {
        let m = mode(&[TermMode::MOUSE_DRAG]);
        // Shift 加 4，Ctrl 加 16（X10 路径）。
        let shift = Modifiers { shift: true, ..Modifiers::default() };
        assert_eq!(
            encode_mouse_report(m, 0, MouseReportKind::Press, 1, 1, shift).unwrap(),
            b"\x1b[M$!!"
        );
        // 滚轮 64/65：首字节 64+32 = 96 = '`'。
        assert_eq!(
            encode_mouse_report(m, 64, MouseReportKind::Press, 1, 1, Modifiers::default())
                .unwrap(),
            b"\x1b[M`!!"
        );
        // 未开启鼠标上报时不产生任何字节。
        assert!(
            encode_mouse_report(
                TermMode::empty(),
                0,
                MouseReportKind::Press,
                1,
                1,
                Modifiers::default()
            )
            .is_none()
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

#[cfg(test)]
mod context_menu_tests {
    use super::menu_action;
    use super::{
        LinkHotspot, Listener, MenuEntry, MenuParams, TermDimensions, context_menu_entries,
        link_hotspot_at, open_file_from_selection, search_engine_url, strip_wrapping_quotes,
        url_encode_query,
    };
    use alacritty_terminal::index::{Column, Line, Point};
    use alacritty_terminal::term::{Config as TermConfig, Term};
    use alacritty_terminal::vte::ansi::Processor;
    use std::path::PathBuf;

    fn base_params() -> MenuParams {
        MenuParams {
            link: None,
            has_selection: false,
            clipboard_nonempty: false,
            open_file: false,
            remote: false,
            layer: 1,
            parent_vertical: None,
            pane_count: 1,
            can_create: true,
            fullscreen: false,
            quake: false,
        }
    }

    fn labels(entries: &[MenuEntry]) -> Vec<&'static str> {
        entries.iter().map(|entry| entry.label).collect()
    }

    fn separators(entries: &[MenuEntry]) -> Vec<&'static str> {
        entries
            .iter()
            .filter(|entry| entry.separator_before)
            .map(|entry| entry.label)
            .collect()
    }

    #[test]
    fn default_menu_matches_original_order_and_separators() {
        let entries = context_menu_entries(&base_params());
        assert_eq!(
            labels(&entries),
            vec![
                "在文件管理器中打开",
                "横向分屏",
                "纵向分屏",
                "关闭工作区",
                "新建标签页",
                "全屏",
                "查找",
                "编码",
                "自定义命令",
                "远程管理",
                "设置",
            ]
        );
        // 原版 addSeparator 位置：分屏组前、新建标签页前、全屏前、
        // 查找后（无条件）与设置前。
        assert_eq!(
            separators(&entries),
            vec!["横向分屏", "新建标签页", "全屏", "编码", "设置"]
        );
        // 无选区时“编码”前的分隔线来自“查找”后的无条件 addSeparator。
        let find = entries.iter().position(|entry| entry.label == "查找").unwrap();
        assert!(!entries[find].separator_before);
        assert_eq!(entries[find + 1].label, "编码");
        assert!(entries[find + 1].separator_before);
    }

    #[test]
    fn link_only_menu_puts_separator_before_open_in_file_manager() {
        // 链接动作后原版 addSeparator；其后没有任何可选项时，分隔线落在
        // “在文件管理器中打开”之前（不能因为中间项被跳过就丢掉）。
        let mut params = base_params();
        params.link = Some(LinkHotspot {
            text: "www.deepin.org".to_string(),
            email: false,
        });
        let entries = context_menu_entries(&params);
        assert_eq!(entries[0].label, "打开链接");
        assert_eq!(entries[1].label, "复制链接");
        assert_eq!(entries[2].label, "在文件管理器中打开");
        assert!(entries[2].separator_before);
    }

    #[test]
    fn selection_clipboard_link_and_open_items_follow_original_conditions() {
        let mut params = base_params();
        params.link = Some(LinkHotspot {
            text: "https://example.com".to_string(),
            email: false,
        });
        params.has_selection = true;
        params.clipboard_nonempty = true;
        params.open_file = true;
        let entries = context_menu_entries(&params);
        assert_eq!(
            labels(&entries),
            vec![
                "打开链接",
                "复制链接",
                "复制",
                "粘贴",
                "打开",
                "在文件管理器中打开",
                "横向分屏",
                "纵向分屏",
                "关闭工作区",
                "新建标签页",
                "全屏",
                "查找",
                "搜索",
                "编码",
                "自定义命令",
                "远程管理",
                "设置",
            ]
        );
        // 链接块后的分隔线落在“复制”之前；搜索子菜单前后各有一条分隔线
        // （原版在选区分支里 addSeparator 后才加“编码”）。
        assert_eq!(
            separators(&entries),
            vec!["复制", "横向分屏", "新建标签页", "全屏", "搜索", "编码", "设置"]
        );
        let search = entries.iter().find(|entry| entry.label == "搜索").unwrap();
        assert_eq!(
            search
                .children
                .iter()
                .map(|entry| entry.label)
                .collect::<Vec<_>>(),
            vec!["Bing", "Baidu", "Github", "Stack Overflow"]
        );

        // 邮箱热区换用邮件文案。
        params.link = Some(LinkHotspot {
            text: "user@example.com".to_string(),
            email: true,
        });
        let entries = context_menu_entries(&params);
        assert_eq!(entries[0].label, "发送邮件到...");
        assert_eq!(entries[1].label, "复制邮箱地址");
    }

    #[test]
    fn quake_menu_hides_fullscreen_entry() {
        let mut params = base_params();
        params.quake = true;
        let names = labels(&context_menu_entries(&params));
        assert!(!names.contains(&"全屏"));
        assert!(!names.contains(&"退出全屏"));
        assert!(names.contains(&"编码"));
        assert!(names.contains(&"设置"));
    }

    #[test]
    fn remote_sessions_add_upload_and_download_entries() {
        let mut params = base_params();
        params.remote = true;
        params.pane_count = 2;
        let entries = context_menu_entries(&params);
        let names = labels(&entries);
        let upload = names.iter().position(|label| *label == "上传文件").unwrap();
        assert_eq!(names[upload - 1], "远程管理");
        assert_eq!(names[upload + 1], "下载文件");
        assert_eq!(names[upload + 2], "设置");
        assert!(entries[upload].separator_before);
        assert!(entries[upload + 2].separator_before);
        // “关闭其他工作区”只在页面内多于一个终端时出现，紧跟“关闭工作区”。
        let close = names.iter().position(|label| *label == "关闭工作区").unwrap();
        assert_eq!(names[close + 1], "关闭其他工作区");
    }

    #[test]
    fn split_entries_follow_term_layer_rules() {
        // 第 2 层：只提供与父分割器同名的那种分屏。
        let mut params = base_params();
        params.layer = 2;
        params.parent_vertical = Some(true);
        let names = labels(&context_menu_entries(&params));
        assert!(names.contains(&"横向分屏"));
        assert!(!names.contains(&"纵向分屏"));

        params.parent_vertical = Some(false);
        let names = labels(&context_menu_entries(&params));
        assert!(!names.contains(&"横向分屏"));
        assert!(names.contains(&"纵向分屏"));

        // 第 3 层及更深：原版不提供分屏项。
        params.layer = 3;
        params.parent_vertical = None;
        let names = labels(&context_menu_entries(&params));
        assert!(!names.contains(&"横向分屏"));
        assert!(!names.contains(&"纵向分屏"));
    }

    #[test]
    fn count_limit_disables_create_entries() {
        let mut params = base_params();
        params.can_create = false;
        let entries = context_menu_entries(&params);
        for label in ["横向分屏", "纵向分屏", "新建标签页"] {
            let entry = entries.iter().find(|entry| entry.label == label).unwrap();
            assert!(entry.disabled, "{label} should be disabled at the limit");
        }
        assert!(!entries[0].disabled);
    }

    #[test]
    fn fullscreen_label_tracks_window_state() {
        let mut params = base_params();
        params.fullscreen = true;
        let labels = labels(&context_menu_entries(&params));
        assert!(labels.contains(&"退出全屏"));
        assert!(!labels.contains(&"全屏"));
    }

    fn term_with_line(text: &str) -> Term<Listener> {
        let mut term = Term::new(
            TermConfig::default(),
            &TermDimensions {
                cols: 80,
                rows: 4,
                history: 10,
            },
            Listener::default(),
        );
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, format!("{text}\r\n").as_bytes());
        term
    }

    #[test]
    fn link_hotspot_detects_url_under_pointer() {
        let term = term_with_line("see https://example.com/x now");
        // 列 4..24 是 URL；指针落在任意列都返回同一热区。
        let found = link_hotspot_at(&term, 80, Point::new(Line(0), Column(10))).unwrap();
        assert_eq!(found.text, "https://example.com/x");
        assert!(!found.email);
        assert_eq!(found.target(), "https://example.com/x");
        // 链接外不产生热区。
        assert!(link_hotspot_at(&term, 80, Point::new(Line(0), Column(1))).is_none());
        // 末尾之后的空白也不产生。
        assert!(link_hotspot_at(&term, 80, Point::new(Line(0), Column(30))).is_none());
    }

    #[test]
    fn link_hotspot_handles_www_and_email() {
        let term = term_with_line("go www.deepin.org now");
        let found = link_hotspot_at(&term, 80, Point::new(Line(0), Column(5))).unwrap();
        assert_eq!(found.text, "www.deepin.org");
        // 无协议补 http://（原版 UrlFilter::HotSpot::activate）。
        assert_eq!(found.target(), "http://www.deepin.org");

        let term = term_with_line("mail user@example.com end");
        let found = link_hotspot_at(&term, 80, Point::new(Line(0), Column(8))).unwrap();
        assert!(found.email);
        assert_eq!(found.text, "user@example.com");
        assert_eq!(found.target(), "mailto:user@example.com");
    }

    #[test]
    fn file_selection_strips_quotes_and_respects_cwd() {
        let cwd = env!("CARGO_MANIFEST_DIR");
        assert_eq!(
            open_file_from_selection(cwd, "  \"Cargo.toml\"  "),
            Some(PathBuf::from(cwd).join("Cargo.toml"))
        );
        assert_eq!(
            open_file_from_selection(cwd, "'Cargo.toml'"),
            Some(PathBuf::from(cwd).join("Cargo.toml"))
        );
        assert_eq!(
            open_file_from_selection(cwd, "Cargo.toml"),
            Some(PathBuf::from(cwd).join("Cargo.toml"))
        );
        let abs = PathBuf::from(cwd).join("Cargo.toml");
        assert_eq!(
            open_file_from_selection(cwd, abs.to_str().unwrap()),
            Some(abs)
        );
        assert_eq!(open_file_from_selection(cwd, "definitely-missing-xyz"), None);
        assert_eq!(open_file_from_selection(cwd, "''"), None);
        // 引号不配对时原样保留。
        assert_eq!(strip_wrapping_quotes("'abc\""), "'abc\"");
    }

    #[test]
    fn search_and_query_encoding() {
        assert_eq!(url_encode_query("a b/中"), "a%20b%2F%E4%B8%AD");
        assert_eq!(
            search_engine_url(menu_action::SEARCH_BING, "rust 教程").as_deref(),
            Some("https://cn.bing.com/search?q=rust%20%E6%95%99%E7%A8%8B")
        );
        assert_eq!(
            search_engine_url(menu_action::SEARCH_BAIDU, "x").as_deref(),
            Some("https://www.baidu.com/s?wd=x")
        );
        assert_eq!(
            search_engine_url(menu_action::SEARCH_GITHUB, "x").as_deref(),
            Some("https://github.com/search?q=x")
        );
        assert_eq!(
            search_engine_url(menu_action::SEARCH_STACK_OVERFLOW, "x").as_deref(),
            Some("https://stackoverflow.com/search?q=x")
        );
        assert_eq!(search_engine_url(menu_action::COPY, "x"), None);
    }
}

#[cfg(test)]
mod encoding_tests {
    use super::{decode_chunk, encode_text, encoding_for_name, supported_encodings};
    use encoding_rs::{GBK, UTF_8};

    #[test]
    fn gbk_decoding_is_incremental_across_read_boundaries() {
        let mut decoder = GBK.new_decoder();
        // “你” = C4 E3，“好” = BA C3；先喂半个字符。
        assert!(decode_chunk(&mut decoder, &[0xC4]).is_empty());
        let rest = decode_chunk(&mut decoder, &[0xE3, 0xBA, 0xC3]);
        assert_eq!(String::from_utf8(rest).unwrap(), "你好");
    }

    #[test]
    fn gbk_input_is_encoded_for_pty() {
        assert_eq!(encode_text(GBK, "你好"), vec![0xC4, 0xE3, 0xBA, 0xC3]);
        // ASCII/控制序列在单字节兼容编码下不变。
        assert_eq!(encode_text(GBK, "ls\r\n"), b"ls\r\n".to_vec());
    }

    #[test]
    fn utf8_passthrough_and_invalid_sequences_are_replaced() {
        let mut decoder = UTF_8.new_decoder();
        assert_eq!(
            String::from_utf8(decode_chunk(&mut decoder, "中文".as_bytes())).unwrap(),
            "中文"
        );
        let replaced = String::from_utf8(decode_chunk(&mut decoder, &[0xFF])).unwrap();
        assert!(replaced.contains('\u{FFFD}'));
        assert_eq!(encode_text(UTF_8, "中文"), "中文".as_bytes().to_vec());
    }

    #[test]
    fn sz_rz_commands_match_original_strings() {
        use std::path::PathBuf;
        assert_eq!(super::DOWNLOAD_PROMPT, "read -e -a files -p \"请输入下载文件的路径: \"\n");
        assert_eq!(
            super::upload_command(&[PathBuf::from("/tmp/a b"), PathBuf::from("/tmp/c")]),
            Some("sz /tmp/a b /tmp/c ".to_string())
        );
        assert_eq!(super::upload_command(&[]), None);
        let (cd, rz) = super::download_finish_commands("/tmp/dl");
        assert_eq!(cd, "cd /tmp/dl");
        assert_eq!(rz, "\r\nrz -be");
    }

    #[test]
    fn encoding_names_cover_original_list_and_aliases() {
        assert!(encoding_for_name("UTF-8").is_some());
        assert!(encoding_for_name("GBK").is_some());
        // GB2312 在 WHATWG 中由 GBK 超集处理。
        assert!(encoding_for_name("GB2312").is_some());
        assert!(encoding_for_name("MAC-CYRILLIC").is_some());
        assert!(encoding_for_name("x-MacUkraine").is_some());
        // Qt 列表里有、encoding_rs 不支持的编码不进入面板。
        assert!(encoding_for_name("IBM864").is_none());
        let names: Vec<_> = supported_encodings().collect();
        assert_eq!(names.first(), Some(&"UTF-8"));
        assert!(names.contains(&"GBK"));
        assert!(!names.contains(&"IBM864"));
    }
}

#[cfg(test)]
mod box_drawing_tests {
    use super::*;

    #[test]
    fn box_segments_cover_herdr_border_chars() {
        assert_eq!(box_segments('─'), Some(BOX_LEFT | BOX_RIGHT));
        assert_eq!(box_segments('│'), Some(BOX_UP | BOX_DOWN));
        assert_eq!(box_segments('┌'), Some(BOX_DOWN | BOX_RIGHT));
        assert_eq!(box_segments('┐'), Some(BOX_DOWN | BOX_LEFT));
        assert_eq!(box_segments('└'), Some(BOX_UP | BOX_RIGHT));
        assert_eq!(box_segments('┘'), Some(BOX_UP | BOX_LEFT));
        assert_eq!(
            box_segments('┼'),
            Some(BOX_UP | BOX_DOWN | BOX_LEFT | BOX_RIGHT)
        );
        // 非盒绘字符与未收录的粗线仍按普通文字渲染。
        assert_eq!(box_segments('a'), None);
        assert_eq!(box_segments('━'), None);
    }
}
