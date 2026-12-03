// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Main window shell: titlebar, tabs, split panes, menus, dialogs and panels.

use crate::cli::Cli;
use crate::config::{
    CommandConfig, CommandEntry, ServerConfig, ServerEntry, Settings, WindowState,
};
use crate::fonts;
use crate::terminal::{
    ExitDisposition, ExitPolicy, LaunchOptions, MenuContext, Terminal, TerminalAction,
};
use crate::theme::{self, ColorScheme, THEMES, THEME_LABELS};
use dtk_gpui::icons::DtkIcon;
use dtk_gpui::theme::{ActiveDtkTheme, DtkTheme, SizeMode};
use dtk_gpui::widgets::{
    AboutDialog, CheckBox, ComboBox, ComboBoxState, Dialog, DialogButton, IconButton, InputDialog,
    ListView, PushButton, Slider, TabBar, TabBarState, TabItem, Titlebar, TitlebarMenu,
    TitlebarMenuItem, default_window_buttons, line_edit,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderState, SliderValue};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, SharedString, Styled, WeakEntity, Window, div, hsla, px,
};
use gpui_kit::Focusable;
use std::rc::Rc;

/// 原版设置里光标形状 buttongroup 的四个选项（▐ _ | ▂）。
const CURSOR_SHAPE_LABELS: [&str; 4] = ["▐ 方块", "_ 下划线", "| I 型", "▂ 粗下划线"];

/// 原版 `MAXWIDGETCOUNT`（src/main/windowsmanager.h）：达到上限后右键菜单
/// 的新建标签页/分屏项置灰。原版是跨窗口全局计数，这里按窗口内终端数近似。
const MAX_TERMINAL_COUNT: usize = 190;

#[derive(Clone)]
enum DialogKind {
    Settings,
    Remote,
    Commands,
    RenameTab(usize),
    Help,
    About,
    ThemeMenu,
    Alert(String),
}

struct SplitNode {
    pane_id: usize,
    terminal: Entity<Terminal>,
    children: Vec<SplitNode>,
    vertical: bool,
    active: usize,
}

impl SplitNode {
    fn pane(pane_id: usize, terminal: Entity<Terminal>) -> Self {
        Self {
            pane_id,
            terminal,
            children: Vec::new(),
            vertical: true,
            active: 0,
        }
    }

    fn is_pane(&self) -> bool {
        self.children.is_empty()
    }

    fn active_terminal(&self) -> Entity<Terminal> {
        if self.is_pane() {
            return self.terminal.clone();
        }
        let index = self.active.min(self.children.len().saturating_sub(1));
        self.children[index].active_terminal()
    }

    fn focus_pane(&mut self, pane_id: usize) -> bool {
        if self.is_pane() {
            return self.pane_id == pane_id;
        }
        for (index, child) in self.children.iter_mut().enumerate() {
            if child.focus_pane(pane_id) {
                self.active = index;
                return true;
            }
        }
        false
    }

    fn split_active(&mut self, vertical: bool, new_node: SplitNode) -> bool {
        if self.is_pane() {
            let old = SplitNode::pane(self.pane_id, self.terminal.clone());
            self.children = if vertical {
                vec![old, new_node]
            } else {
                vec![old, new_node]
            };
            self.vertical = vertical;
            self.active = 0;
            self.pane_id = self.children[0].pane_id;
            self.terminal = self.children[0].terminal.clone();
            return true;
        }
        let index = self.active.min(self.children.len().saturating_sub(1));
        if self.children[index].split_active(vertical, new_node) {
            self.active = index;
            return true;
        }
        false
    }

    fn remove_pane(&mut self, pane_id: usize) -> bool {
        if self.is_pane() {
            return false;
        }
        let index = self.active.min(self.children.len().saturating_sub(1));
        if self.children[index].remove_pane(pane_id) || self.children[index].pane_id == pane_id {
            if self.children[index].is_pane() {
                self.children.remove(index);
            }
        } else {
            for i in (0..self.children.len()).rev() {
                if self.children[i].pane_id == pane_id {
                    self.children.remove(i);
                }
            }
        }
        if self.children.is_empty() {
            return true;
        }
        if self.children.len() == 1 {
            let only = self.children.remove(0);
            self.pane_id = only.pane_id;
            self.terminal = only.terminal.clone();
            self.children.clear();
            self.active = 0;
            return true;
        }
        self.active = self.active.min(self.children.len() - 1);
        self.pane_id = self.children[self.active].pane_id;
        self.terminal = self.children[self.active].terminal.clone();
        true
    }

    fn collect_terminals(&self, out: &mut Vec<Entity<Terminal>>) {
        if self.is_pane() {
            out.push(self.terminal.clone());
        } else {
            for child in &self.children {
                child.collect_terminals(out);
            }
        }
    }

    /// Returns the number of leaf panes in this subtree.
    fn pane_count(&self) -> usize {
        if self.is_pane() {
            1
        } else {
            self.children.iter().map(|c| c.pane_count()).sum()
        }
    }

    fn contains_pane(&self, pane_id: usize) -> bool {
        if self.is_pane() {
            return self.pane_id == pane_id;
        }
        self.children.iter().any(|child| child.contains_pane(pane_id))
    }

    fn collect_pane_ids(&self, out: &mut Vec<usize>) {
        if self.is_pane() {
            out.push(self.pane_id);
        } else {
            for child in &self.children {
                child.collect_pane_ids(out);
            }
        }
    }

    /// 是否有终端的右键菜单处于展开状态：窗口侧据此临时放开 overflow
    /// 裁切，让菜单可以盖到标题栏区域。
    fn any_context_menu_open(&self, cx: &App) -> bool {
        if self.is_pane() {
            return self.terminal.read(cx).context_menu_open();
        }
        self.children
            .iter()
            .any(|child| child.any_context_menu_open(cx))
    }

    /// Keeps only the active pane, removing all siblings in this subtree.
    fn keep_only_active(&mut self) {
        if self.is_pane() {
            return;
        }
        let index = self.active.min(self.children.len().saturating_sub(1));
        let mut kept = self.children.remove(index);
        kept.keep_only_active();
        *self = kept;
    }
}

struct TabState {
    title: String,
    root: SplitNode,
}

impl TabState {
    fn active_terminal(&self) -> Entity<Terminal> {
        self.root.active_terminal()
    }
}

struct Inputs {
    font: Entity<ComboBoxState>,
    font_size: Entity<InputState>,
    shell: Entity<InputState>,
    tab_title: Entity<InputState>,
    remote_title: Entity<InputState>,
    history: Entity<InputState>,
    opacity: Entity<SliderState>,
    server_name: Entity<InputState>,
    server_address: Entity<InputState>,
    server_port: Entity<InputState>,
    server_user: Entity<InputState>,
    command_name: Entity<InputState>,
    command_text: Entity<InputState>,
}

pub struct MainWindow {
    settings: Settings,
    scheme: ColorScheme,
    tabs: Vec<TabState>,
    active_tab: usize,
    tab_state: Entity<TabBarState>,
    next_pane_id: usize,
    /// 每个终端的右键菜单上下文句柄（pane_id → 共享单元）。分屏树变化时
    /// 直接写入，不借用终端实体（避免 double-lease）。
    menu_contexts: std::collections::HashMap<usize, Rc<std::cell::Cell<MenuContext>>>,
    /// 本窗口句柄：子进程退出后自动关闭最后一个标签时用它移除窗口。
    window_handle: gpui_kit::AnyWindowHandle,
    maximized: bool,
    /// Windowed geometry kept while maximized, so it is what gets persisted
    /// when the user closes a maximized window.
    restore_bounds: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
    /// Left button pressed on draggable titlebar chrome; the move starts on
    /// the first motion so a plain click or a titlebar double-click is not
    /// consumed by the WM.
    drag_pending: bool,
    menu_open: bool,
    dialog: Option<DialogKind>,
    search_open: bool,
    search_input: Entity<InputState>,
    search_case_sensitive: bool,
    rename_input: Entity<InputState>,
    inputs: Inputs,
    servers: ServerConfig,
    commands: CommandConfig,
    selected_server: Option<usize>,
    selected_command: Option<usize>,
    settings_theme: usize,
    cursor_shape: usize,
    auto_copy: bool,
    cursor_blink: bool,
    blur_background: bool,
    ctrl_scroll_zoom: bool,
    alert_text: String,
    _search_subscription: gpui_kit::Subscription,
}

impl MainWindow {
    pub fn new(
        cli: &Cli,
        mut settings: Settings,
        scheme: ColorScheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // 原版 settings.cpp:111-118：只有“使用默认字体”时才检查默认字体是否
        // 可用，不可用换成系统 fixed 字体；用户显式配置的字体不动。
        let available_fonts = window.text_system().all_font_names();
        if !settings.font_from_config {
            settings.font = fonts::default_family(&available_fonts);
        }
        // 原版设置对话框的字体下拉只列系统等宽字体（createFontComBoBoxHandle），
        // 这里按 FontFilter 的规则实测 REPCHAR 宽度。
        let font_families =
            fonts::monospace_families(&available_fonts, &settings.font, |family| {
                fonts::is_fixed_pitch(window.text_system(), family)
            });
        let font_items: Vec<SharedString> = font_families
            .iter()
            .map(|family| SharedString::from(family.clone()))
            .collect();
        let font_index = font_families
            .iter()
            .position(|family| family == &settings.font)
            .unwrap_or(0);
        let tab_state = cx.new(|_| TabBarState::new(Vec::new()));
        let make_input = |value: &str, placeholder: &str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                state.set_value(value, window, cx);
                state
            })
        };
        let opacity_value = settings.opacity.clamp(20, 100) as f32;
        let inputs = Inputs {
            font: cx.new(|cx| {
                let mut state = ComboBoxState::with_items(font_items, cx);
                state.model_mut().select(font_index);
                state
            }),
            font_size: make_input(&settings.font_size.to_string(), "字号", window, cx),
            shell: make_input(&settings.shell, "$SHELL", window, cx),
            tab_title: make_input(&settings.tab_title_format, "%w", window, cx),
            remote_title: make_input(&settings.remote_tab_title_format, "%U%h", window, cx),
            history: make_input(&settings.history_size.to_string(), "5000", window, cx),
            opacity: cx.new(|cx| {
                let mut state = SliderState::new().min(20.0).max(100.0).step(1.0);
                state.set_value(opacity_value, window, cx);
                state
            }),
            server_name: make_input("", "名称", window, cx),
            server_address: make_input("", "主机地址", window, cx),
            server_port: make_input("22", "端口", window, cx),
            server_user: make_input("root", "用户名", window, cx),
            command_name: make_input("", "名称", window, cx),
            command_text: make_input("", "命令", window, cx),
        };
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索"));
        let rename_input = cx.new(|cx| InputState::new(window, cx).placeholder("新标题"));
        let search = search_input.clone();
        // 注意：订阅回调的第一个参数就是 MainWindow 的可变借用。
        // 这里不能再 `weak.update(...)` 原地更新自己，否则 GPUI 会报
        // “cannot update MainWindow while it is already being updated”。
        let search_subscription = cx.subscribe(&search_input, move |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = search.read(cx).value().to_string();
                if let Some(term) = this.active_terminal() {
                    term.update(cx, |term, cx| {
                        term.set_search(query, this.search_case_sensitive, cx)
                    });
                }
            }
        });

        // 原版把内置主题存进 expand_theme、Light/Dark 存进 theme，
        // 菜单勾选以 expand_theme 优先。
        let selected_theme = if settings.expand_theme.is_empty() {
            settings.theme.as_str()
        } else {
            settings.expand_theme.as_str()
        };
        let settings_theme = THEMES
            .iter()
            .position(|t| *t == selected_theme)
            .or_else(|| THEMES.iter().position(|t| *t == settings.theme))
            .unwrap_or(1);
        // 对话框的临时状态从已保存配置恢复，否则打开设置再点“确定”会把
        // 用户设置重置成默认值。
        let dialog_cursor_shape = settings.cursor_shape.clamp(0, 3) as usize;
        let dialog_auto_copy = settings.auto_copy_selection;
        let dialog_cursor_blink = settings.cursor_blink;
        let dialog_blur = settings.blurred_background;
        let dialog_ctrl_scroll = settings.ctrl_scroll_zoom;
        let mut this = Self {
            settings,
            scheme,
            tabs: Vec::new(),
            active_tab: 0,
            tab_state,
            next_pane_id: 1,
            menu_contexts: std::collections::HashMap::new(),
            window_handle: window.window_handle(),
            maximized: false,
            restore_bounds: None,
            drag_pending: false,
            menu_open: false,
            dialog: None,
            search_open: false,
            search_input,
            // 原版搜索固定区分大小写（`Qt::CaseSensitive`），默认勾选保持一致。
            search_case_sensitive: true,
            rename_input,
            inputs,
            servers: ServerConfig::load(),
            commands: CommandConfig::load(),
            selected_server: None,
            selected_command: None,
            settings_theme,
            cursor_shape: dialog_cursor_shape,
            auto_copy: dialog_auto_copy,
            cursor_blink: dialog_cursor_blink,
            blur_background: dialog_blur,
            ctrl_scroll_zoom: dialog_ctrl_scroll,
            alert_text: String::new(),
            _search_subscription: search_subscription,
        };
        // 原版只有窗口首标签继承 CLI 的 TermProperties（含 KeepOpen 与 -C 脚本），
        // 之后新建的标签/分屏一律用默认属性（自动关闭）。
        let launch = LaunchOptions {
            command: cli.command.clone(),
            workdir: cli.workdir.clone(),
            title: cli.title.clone(),
            script: cli.script.clone(),
            exit_policy: ExitPolicy::new(cli.keep_open),
            remote: false,
        };
        this.new_tab_with(launch, window, cx);
        this
    }

    fn active_terminal(&self) -> Option<Entity<Terminal>> {
        self.tabs.get(self.active_tab).map(|tab| tab.active_terminal())
    }

    fn create_terminal(
        &mut self,
        launch: LaunchOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Terminal> {
        let settings = self.settings.clone();
        let scheme = self.scheme.clone();
        let pane_id = self.next_pane_id;
        self.next_pane_id += 1;
        let terminal = cx.new(|cx| {
            Terminal::new(&settings, &scheme, pane_id, launch, 80, 24, window, cx)
                .expect("failed to start terminal")
        });
        // 右键菜单上下文句柄：分屏树变化时由窗口侧直接写入共享单元。
        self.menu_contexts
            .insert(pane_id, terminal.read(cx).menu_context_handle());
        let weak: WeakEntity<Self> = cx.weak_entity();
        let exit_weak = weak.clone();
        terminal.update(cx, |term, _| {
            term.set_action_handler(Rc::new(move |action, window, cx| {
                let _ = weak.update(cx, |this, cx| this.handle_terminal_action(action, window, cx));
            }));
            // 进程退出后的自动关闭：原版 finished → onTermClosed → closeSplit。
            term.set_exit_handler(Rc::new(move |pane_id, exit_code, cx| {
                let _ = exit_weak.update(cx, |this, cx| {
                    this.handle_child_exit(pane_id, exit_code, cx)
                });
            }));
        });
        Terminal::start_reader(&terminal, window, cx);
        terminal
    }

    fn new_tab_with(
        &mut self,
        launch: LaunchOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let terminal = self.create_terminal(launch, window, cx);
        let tab = TabState {
            title: terminal.read(cx).display_title(),
            root: SplitNode::pane(terminal.read(cx).pane_id, terminal),
        };
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.sync_tab_state(cx);
        cx.notify();
    }

    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_tab_with(LaunchOptions::default(), window, cx);
    }

    fn split_active(&mut self, vertical: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            self.new_tab(window, cx);
            return;
        }
        let terminal = self.create_terminal(LaunchOptions::default(), window, cx);
        let pane_id = terminal.read(cx).pane_id;
        let tab = &mut self.tabs[self.active_tab];
        tab.root.split_active(vertical, SplitNode::pane(pane_id, terminal));
        self.sync_tab_state(cx);
        cx.notify();
    }

    fn close_active_pane(&mut self, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        let pane_id = self.tabs[self.active_tab].active_terminal().read(cx).pane_id;
        if self.tabs[self.active_tab].root.children.is_empty() {
            let terminal = self.tabs[self.active_tab].active_terminal();
            terminal.update(cx, |term, _| term.kill());
            self.tabs.remove(self.active_tab);
            if self.active_tab >= self.tabs.len() && !self.tabs.is_empty() {
                self.active_tab = self.tabs.len() - 1;
            }
        } else {
            let terminal = self.tabs[self.active_tab].active_terminal();
            terminal.update(cx, |term, _| term.kill());
            self.tabs[self.active_tab].root.remove_pane(pane_id);
        }
        self.sync_tab_state(cx);
        cx.notify();
        self.close_window_if_empty(cx);
    }

    fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let terminals = {
            let mut out = Vec::new();
            self.tabs[index].root.collect_terminals(&mut out);
            out
        };
        for term in terminals {
            term.update(cx, |term, _| term.kill());
        }
        self.tabs.remove(index);
        if index < self.active_tab {
            self.active_tab -= 1;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len().saturating_sub(1);
        }
        self.sync_tab_state(cx);
        cx.notify();
        self.close_window_if_empty(cx);
    }

    /// 最后一个标签页移除后关闭窗口（原版 `closeTab` 末尾的 `close()`）。
    /// 事件回调执行时窗口正被借用（`update_window` 会拿不到窗口），因此用
    /// `defer` 排到本次更新之后再关；GPUI 在最后一个窗口移除后自动退出。
    fn close_window_if_empty(&mut self, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            return;
        }
        let handle = self.window_handle;
        let restore_bounds = self.restore_bounds;
        cx.defer(move |cx| {
            let _ = cx.update_window(handle, move |_, window, _| {
                save_window_state(restore_bounds.unwrap_or_else(|| window.bounds()));
                window.remove_window();
            });
        });
    }

    /// 子进程退出且策略为自动关闭时的收尾，等价原版
    /// `TermWidgetPage::onTermClosed → closeSplit`：页面还有分屏就只移除该分屏；
    /// 否则关闭标签；最后一个标签则关闭窗口。keep-open 终端不会走到这里。
    fn handle_child_exit(
        &mut self,
        pane_id: usize,
        _exit_code: Option<i32>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_index) = self
            .tabs
            .iter()
            .position(|tab| tab.root.contains_pane(pane_id))
        else {
            return;
        };
        let pane_count = self.tabs[tab_index].root.pane_count();
        match ExitDisposition::for_counts(pane_count, self.tabs.len()) {
            ExitDisposition::RemovePane => {
                self.tabs[tab_index].root.remove_pane(pane_id);
                self.sync_tab_state(cx);
                cx.notify();
            }
            ExitDisposition::CloseTab => {
                self.tabs.remove(tab_index);
                if tab_index < self.active_tab {
                    self.active_tab -= 1;
                } else if self.active_tab >= self.tabs.len() {
                    self.active_tab = self.tabs.len().saturating_sub(1);
                }
                self.sync_tab_state(cx);
                cx.notify();
            }
            ExitDisposition::CloseWindow => {
                self.tabs.remove(tab_index);
                self.close_window_if_empty(cx);
            }
        }
    }

    /// 关窗时持久化几何，保持与原版 `wininfo-config.conf` 的读写一致。
    fn save_window_state(&self, window: &Window) {
        save_window_state(self.restore_bounds.unwrap_or_else(|| window.bounds()));
    }

    fn sync_tab_state(&mut self, cx: &mut Context<Self>) {
        self.sync_menu_context(cx);
        let items: Vec<TabItem> = self
            .tabs
            .iter()
            .map(|tab| TabItem::new(tab.title.clone()))
            .collect();
        let selected = self.active_tab.min(self.tabs.len().saturating_sub(1));
        self.tab_state.update(cx, |state, cx| {
            state.tabs = items;
            state.selected = selected;
            cx.notify();
        });
    }

    /// 把分屏层级/方向与终端总数写进每个终端的共享上下文，供右键菜单
    /// 决定分屏项显隐、“关闭其他工作区”与终端数上限置灰。
    fn sync_menu_context(&mut self, _cx: &mut Context<Self>) {
        let mut total = 0;
        for tab in &self.tabs {
            total += tab.root.pane_count();
        }
        let can_create = total < MAX_TERMINAL_COUNT;
        let mut live = Vec::new();
        for tab in &self.tabs {
            let pane_count = tab.root.pane_count();
            sync_node_menu_context(
                &tab.root,
                1,
                None,
                pane_count,
                can_create,
                &self.menu_contexts,
                &mut live,
            );
        }
        // 关闭的分屏/标签从映射里清掉。
        self.menu_contexts
            .retain(|pane_id, _| live.contains(pane_id));
    }

    fn refresh_titles(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        for tab in &mut self.tabs {
            let terminal = tab.active_terminal();
            let title = terminal.read(cx).display_title();
            let format = if terminal.read(cx).command.is_some() {
                self.settings.remote_tab_title_format.clone()
            } else {
                self.settings.tab_title_format.clone()
            };
            let expanded = expand_title(&format, &title, &terminal.read(cx).working_directory());
            if expanded != tab.title {
                tab.title = expanded;
                changed = true;
            }
        }
        if changed {
            self.sync_tab_state(cx);
        }
    }

    fn set_theme(&mut self, id: &str, cx: &mut Context<Self>) {
        // 按原版键位持久化：theme 只存 Light/Dark，内置主题存 expand_theme。
        let (title, expand_theme) = theme::selection(id);
        self.settings.theme = title.to_string();
        self.settings.expand_theme = expand_theme;
        self.scheme = theme::resolve(&self.settings.theme, &self.settings.expand_theme);
        self.settings_theme = THEMES.iter().position(|t| *t == id).unwrap_or(0);
        DtkTheme::set_color_type(cx, theme::color_type(&self.scheme));
        let scheme = self.scheme.clone();
        for tab in &self.tabs {
            let mut terminals = Vec::new();
            tab.root.collect_terminals(&mut terminals);
            for terminal in terminals {
                terminal.update(cx, |term, cx| term.set_scheme(scheme.clone(), cx));
            }
        }
        let _ = self.settings.save();
        self.dialog = None;
        cx.notify();
    }

    fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 字体下拉只列等宽字体；空列表/空选择时保留原字体。
        let selected_font = self.inputs.font.read(cx).model().selected_text().to_string();
        if !selected_font.trim().is_empty() {
            self.settings.font = selected_font;
        }
        // 原版 spinbutton 的 min/max 是 5..50；文本框输入按同一范围校验。
        let font_size = self
            .inputs
            .font_size
            .read(cx)
            .value()
            .trim()
            .parse::<i32>()
            .unwrap_or(self.settings.font_size);
        self.settings.font_size = fonts::clamp_font_size(font_size);
        self.settings.shell = self.inputs.shell.read(cx).value().to_string();
        self.settings.tab_title_format = self.inputs.tab_title.read(cx).value().to_string();
        self.settings.remote_tab_title_format =
            self.inputs.remote_title.read(cx).value().to_string();
        self.settings.history_size = self
            .inputs
            .history
            .read(cx)
            .value()
            .parse()
            .unwrap_or(5000);
        self.settings.opacity = match self.inputs.opacity.read(cx).value() {
            SliderValue::Single(v) => v.round() as i32,
            SliderValue::Range(a, _) => a.round() as i32,
        };
        self.settings.cursor_shape = (self.cursor_shape as i32).clamp(0, 3);
        self.settings.cursor_blink = self.cursor_blink;
        self.settings.auto_copy_selection = self.auto_copy;
        self.settings.blurred_background = self.blur_background;
        self.settings.ctrl_scroll_zoom = self.ctrl_scroll_zoom;
        let theme_id = THEMES[self.settings_theme.min(THEMES.len() - 1)];
        let (title, expand_theme) = theme::selection(theme_id);
        self.settings.theme = title.to_string();
        self.settings.expand_theme = expand_theme;
        self.scheme = theme::resolve(&self.settings.theme, &self.settings.expand_theme);
        DtkTheme::set_color_type(cx, theme::color_type(&self.scheme));
        let _ = self.settings.save();
        let settings = self.settings.clone();
        let scheme = self.scheme.clone();
        for tab in &self.tabs {
            let mut terminals = Vec::new();
            tab.root.collect_terminals(&mut terminals);
            for terminal in terminals {
                terminal.update(cx, |term, cx| {
                    term.set_settings(settings.clone(), cx);
                    term.set_scheme(scheme.clone(), cx);
                });
            }
        }
        self.refresh_titles(cx);
        self.dialog = None;
        window.refresh();
        cx.notify();
    }

    /// 打开设置对话框：把临时控件还原成已保存的配置。取消过编辑、或在终端里
    /// Ctrl+滚轮缩放过字号后，对话框不能沿用上一次的临时值。
    fn sync_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        let font_size = settings.font_size.to_string();
        self.inputs
            .font_size
            .update(cx, |state, cx| state.set_value(font_size, window, cx));
        let font = settings.font.clone();
        self.inputs.font.update(cx, |state, _| {
            if let Some(index) = state
                .model()
                .items()
                .iter()
                .position(|item| item.as_ref() == font)
            {
                state.model_mut().select(index);
            }
        });
        let shell = settings.shell.clone();
        self.inputs
            .shell
            .update(cx, |state, cx| state.set_value(shell, window, cx));
        let tab_title = settings.tab_title_format.clone();
        self.inputs
            .tab_title
            .update(cx, |state, cx| state.set_value(tab_title, window, cx));
        let remote_title = settings.remote_tab_title_format.clone();
        self.inputs
            .remote_title
            .update(cx, |state, cx| state.set_value(remote_title, window, cx));
        let history = settings.history_size.to_string();
        self.inputs
            .history
            .update(cx, |state, cx| state.set_value(history, window, cx));
        self.inputs.opacity.update(cx, |state, cx| {
            state.set_value(settings.opacity.clamp(20, 100) as f32, window, cx)
        });
        let selected_theme = if settings.expand_theme.is_empty() {
            settings.theme.as_str()
        } else {
            settings.expand_theme.as_str()
        };
        self.settings_theme = THEMES
            .iter()
            .position(|theme| *theme == selected_theme)
            .or_else(|| THEMES.iter().position(|theme| *theme == settings.theme))
            .unwrap_or(1);
        self.cursor_shape = settings.cursor_shape.clamp(0, 3) as usize;
        self.auto_copy = settings.auto_copy_selection;
        self.cursor_blink = settings.cursor_blink;
        self.blur_background = settings.blurred_background;
        self.ctrl_scroll_zoom = settings.ctrl_scroll_zoom;
    }

    fn open_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_settings_dialog(window, cx);
        self.dialog = Some(DialogKind::Settings);
        cx.notify();
    }

    fn handle_terminal_action(
        &mut self,
        action: TerminalAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            TerminalAction::NewTab => self.new_tab(window, cx),
            TerminalAction::NewTerminal { vertical } => self.split_active(vertical, window, cx),
            TerminalAction::ClosePane => self.close_active_pane(cx),
            TerminalAction::CloseOtherPanes => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    // Kill all terminals except the active one before pruning the tree.
                    let active_id = tab.active_terminal().read(cx).pane_id;
                    let mut terminals = Vec::new();
                    tab.root.collect_terminals(&mut terminals);
                    for term in terminals {
                        if term.read(cx).pane_id != active_id {
                            term.update(cx, |term, _| term.kill());
                        }
                    }
                    tab.root.keep_only_active();
                }
                cx.notify();
            }
            TerminalAction::FocusPane(pane_id) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    tab.root.focus_pane(pane_id);
                }
                // 当前工作区切换后标签标题跟随；菜单上下文重算。
                self.sync_tab_state(cx);
                cx.notify();
            }
            TerminalAction::FocusPaneRelative(delta) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let count = tab.root.pane_count();
                    if count > 1 {
                        // Flatten panes in tree order and move by one.
                        let mut panes = Vec::new();
                        tab.root.collect_pane_ids(&mut panes);
                        if let Some(pos) = panes.iter().position(|id| *id == tab.active_terminal().read(cx).pane_id) {
                            let next = (pos as i32 + delta).rem_euclid(count as i32) as usize;
                            tab.root.focus_pane(panes[next]);
                        }
                    }
                }
                cx.notify();
            }
            TerminalAction::NextTab => {
                if !self.tabs.is_empty() {
                    self.active_tab = (self.active_tab + 1) % self.tabs.len();
                    self.sync_tab_state(cx);
                    cx.notify();
                }
            }
            TerminalAction::PreviousTab => {
                if !self.tabs.is_empty() {
                    self.active_tab = (self.active_tab + self.tabs.len() - 1) % self.tabs.len();
                    self.sync_tab_state(cx);
                    cx.notify();
                }
            }
            TerminalAction::SwitchTab(index) => {
                if index < self.tabs.len() {
                    self.active_tab = index;
                    self.sync_tab_state(cx);
                    cx.notify();
                }
            }
            TerminalAction::CloseOtherTabs => {
                let keep = self.active_tab;
                let mut kept = None;
                let mut removed = Vec::new();
                for (i, tab) in std::mem::take(&mut self.tabs).into_iter().enumerate() {
                    if i == keep {
                        kept = Some(tab);
                    } else {
                        removed.push(tab);
                    }
                }
                for tab in &removed {
                    let mut terminals = Vec::new();
                    tab.root.collect_terminals(&mut terminals);
                    for term in terminals {
                        term.update(cx, |term, _| term.kill());
                    }
                }
                self.tabs = kept.into_iter().collect();
                self.active_tab = 0;
                self.sync_tab_state(cx);
                cx.notify();
            }
            TerminalAction::ToggleFullscreen => {
                window.toggle_fullscreen();
                cx.notify();
            }
            TerminalAction::RenameTab => {
                if let Some(tab) = self.tabs.get(self.active_tab) {
                    let title = tab.title.clone();
                    self.rename_input.update(cx, |state, cx| {
                        state.set_value(title, window, cx);
                    });
                }
                self.dialog = Some(DialogKind::RenameTab(self.active_tab));
                cx.notify();
            }
            TerminalAction::OpenFind => {
                self.search_open = true;
                cx.focus_view(&self.search_input, window);
                cx.notify();
            }
            // 原版 customContextMenuCall 里的 `showPlugin(PLUGIN_TYPE_NONE)`：
            // 右键终端时收起搜索栏（只隐藏，不清空查询/高亮，与
            // SearchBar_FocusOut 一致），焦点已由终端侧 setFocus 抢回。
            TerminalAction::ContextMenuRequested => {
                if self.search_open {
                    self.search_open = false;
                    cx.notify();
                }
            }
            // 编码面板与 sz/rz 传输是 M7 的范围：右键菜单入口先与原版一致，
            // 点击给出明确反馈而不是静默无响应。
            TerminalAction::OpenEncoding => {
                self_alert(self, "编码切换功能尚未实现", cx);
            }
            TerminalAction::UploadFile => {
                self_alert(self, "远程文件上传功能尚未实现", cx);
            }
            TerminalAction::DownloadFile => {
                self_alert(self, "远程文件下载功能尚未实现", cx);
            }
            TerminalAction::OpenSettings => {
                self.open_settings_dialog(window, cx);
            }
            TerminalAction::OpenRemote => {
                self.dialog = Some(DialogKind::Remote);
                cx.notify();
            }
            TerminalAction::OpenCommands => {
                self.dialog = Some(DialogKind::Commands);
                cx.notify();
            }
            TerminalAction::OpenHelp => {
                self.dialog = Some(DialogKind::Help);
                cx.notify();
            }
            TerminalAction::Quit => cx.quit(),
        }
    }

    fn open_new_window(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        let scheme = self.scheme.clone();
        let cli = Cli::default();
        // Offset like a freshly launched terminal process would be placed by
        // the WM; otherwise the new window sits pixel-for-pixel behind this
        // one and the menu click appears to do nothing.
        //
        // 与 main.rs 同一条路径：不经 gpui_kit::open_window 的 Root/WindowBorder，
        // 否则新窗口会多出 20px 内边距和整面半透明阴影，透明度/圆角与主窗口
        // 不一致。
        let result = cx.open_window(
            crate::window_options_with_offset(&settings, 48.0, 48.0),
            |window, cx| cx.new(|cx| MainWindow::new(&cli, settings, scheme, window, cx)),
        );
        match result {
            Ok(handle) => {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            }
            Err(_) => self_alert(self, "无法打开新窗口", cx),
        }
    }

    fn toggle_maximize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_maximized = self.maximized || window.is_maximized();
        if !was_maximized {
            // Remember the windowed geometry so closing while maximized does
            // not persist a full-screen size as the next launch's geometry.
            self.restore_bounds = Some(window.bounds());
        }
        window.zoom_window();
        self.maximized = !was_maximized;
        if !self.maximized {
            self.restore_bounds = None;
        }
        cx.notify();
    }

    fn connect_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.selected_server else {
            self_alert(self, "请选择要连接的服务器", cx);
            return;
        };
        let Some(server) = self.servers.servers.get(index).cloned() else {
            return;
        };
        let port = if server.port == 0 { 22 } else { server.port };
        let target = if server.user.is_empty() {
            server.address.clone()
        } else {
            format!("{}@{}", server.user, server.address)
        };
        let command = vec!["ssh".to_string(), "-p".to_string(), port.to_string(), target];
        self.new_tab_with(
            LaunchOptions {
                command: Some(command),
                title: Some(server.name),
                // 远程管理发起的会话（原版 remoteManagementPlugin 里
                // `setIsConnectRemote(true)`）：右键菜单提供上传/下载。
                remote: true,
                ..LaunchOptions::default()
            },
            window,
            cx,
        );
        self.dialog = None;
    }

    fn run_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.selected_command else {
            self_alert(self, "请选择要执行的命令", cx);
            return;
        };
        let Some(entry) = self.commands.commands.get(index).cloned() else {
            return;
        };
        let command = vec!["/bin/bash".to_string(), "-lc".to_string(), entry.command];
        self.new_tab_with(
            LaunchOptions {
                command: Some(command),
                title: Some(entry.name),
                ..LaunchOptions::default()
            },
            window,
            cx,
        );
        self.dialog = None;
    }

    fn add_server(&mut self, cx: &mut Context<Self>) {
        let name = self.inputs.server_name.read(cx).value().to_string();
        let address = self.inputs.server_address.read(cx).value().to_string();
        if name.is_empty() || address.is_empty() {
            return;
        }
        let port = self
            .inputs
            .server_port
            .read(cx)
            .value()
            .parse()
            .unwrap_or(22);
        let user = self.inputs.server_user.read(cx).value().to_string();
        self.servers.servers.push(ServerEntry {
            name,
            address,
            port,
            user,
            ..ServerEntry::default()
        });
        self.servers.save();
        self.selected_server = Some(self.servers.servers.len() - 1);
        cx.notify();
    }

    fn add_command(&mut self, cx: &mut Context<Self>) {
        let name = self.inputs.command_name.read(cx).value().to_string();
        let command = self.inputs.command_text.read(cx).value().to_string();
        if name.is_empty() || command.is_empty() {
            return;
        }
        self.commands.commands.push(CommandEntry {
            name,
            command,
            ..CommandEntry::default()
        });
        self.commands.save();
        self.selected_command = Some(self.commands.commands.len() - 1);
        cx.notify();
    }

    fn menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        TitlebarMenu::new("main-menu")
            .items(vec![
                TitlebarMenuItem::new("新建窗口"),
                TitlebarMenuItem::new("自定义命令"),
                TitlebarMenuItem::new("远程管理"),
                TitlebarMenuItem::new("设置"),
                TitlebarMenuItem::new("主题").submenu().separator_before(),
                TitlebarMenuItem::new("帮助").separator_before(),
                TitlebarMenuItem::new("关于"),
                TitlebarMenuItem::new("退出"),
            ])
            .on_item(move |index, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.menu_open = false;
                    match index {
                        0 => this.open_new_window(cx),
                        1 => this.dialog = Some(DialogKind::Commands),
                        2 => this.dialog = Some(DialogKind::Remote),
                        3 => this.open_settings_dialog(window, cx),
                        4 => this.dialog = Some(DialogKind::ThemeMenu),
                        5 => this.dialog = Some(DialogKind::Help),
                        6 => this.dialog = Some(DialogKind::About),
                        7 => cx.quit(),
                        _ => {}
                    }
                    cx.notify();
                });
            })
            .into_any_element()
    }

    fn render_search_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(40.))
            .px(px(12.))
            .bg(cx.dtk_palette().window().to_hsla())
            .border_b_1()
            .child(line_edit(&self.search_input, cx).w(px(280.)))
            .child(
                CheckBox::new("search-case")
                    .label("区分大小写")
                    .checked(self.search_case_sensitive)
                    .on_change(move |checked, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.search_case_sensitive = *checked;
                            if let Some(term) = this.active_terminal() {
                                let query = this.search_input.read(cx).value().to_string();
                                term.update(cx, |term, cx| term.set_search(query, *checked, cx));
                            }
                            cx.notify();
                        });
                    }),
            )
            .child(
                PushButton::new("search-prev", "上一个")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(term) = this.active_terminal() {
                            term.update(cx, |term, cx| term.find_next(true, cx));
                        }
                    })),
            )
            .child(
                PushButton::new("search-next", "下一个")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(term) = this.active_terminal() {
                            term.update(cx, |term, cx| term.find_next(false, cx));
                        }
                    })),
            )
            .child(
                IconButton::new("search-close", DtkIcon::from_theme("window-close"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.search_open = false;
                        if let Some(term) = this.active_terminal() {
                            term.update(cx, |term, cx| term.set_search(String::new(), false, cx));
                        }
                        cx.focus_view(&term_handle(this), window);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn render_pane_node(
        &self,
        node: &SplitNode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if node.is_pane() {
            let mut wrapper = div()
                .flex()
                .flex_1()
                .min_w(px(0.))
                .min_h(px(0.));
            // 右键菜单展开时放开裁切，让菜单可以越过终端区顶端。
            if !node.terminal.read(cx).context_menu_open() {
                wrapper = wrapper.overflow_hidden();
            }
            return wrapper.child(node.terminal.clone()).into_any_element();
        }
        let mut container = div().flex_1().min_w(px(0.)).min_h(px(0.)).gap(px(1.));
        if node.vertical {
            container = container.flex_row();
        } else {
            container = container.flex_col();
        }
        for child in &node.children {
            container = container.child(self.render_pane_node(child, window, cx));
        }
        container.bg(cx.dtk_palette().frame_border().to_hsla()).into_any_element()
    }

    fn render_settings_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        // 原版按 `hasComposite()` 显隐“不透明度/背景模糊”两项
        // （service.cpp showHideOpacityAndBlurOptions）。
        let effects_available = dtk_gpui::widgets::window_effects::has_composite();
        let font_size = self.settings.font_size.to_string();
        let theme_index = self.settings_theme;
        let opacity = match self.inputs.opacity.read(cx).value() {
            SliderValue::Single(v) => v,
            SliderValue::Range(a, _) => a,
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(18.))
            .w(px(620.))
            .child(div().text_xl().child("设置"))
            .child(
                div().flex().items_center().gap(px(10.)).child(
                    div().w(px(110.)).child("字体"),
                ).child(
                    // 原版是 DComboBox（字体族）+ DSettings spinbutton（字号 5..50）。
                    ComboBox::new("settings-font", &self.inputs.font).width(220.0),
                )
                .child(div().w(px(60.)).child("字号"))
                .child(dialog_field(&self.inputs.font_size, 60., cx)),
            )
            .child(
                div().flex().items_center().gap(px(10.)).child(
                    div().w(px(110.)).child("主题"),
                ).child(
                    ListView::new(
                        "settings-theme",
                        THEME_LABELS
                            .iter()
                            .map(|label| SharedString::from(label.to_string()))
                            .collect(),
                    )
                    .selected(Some(theme_index))
                    .width(220.0)
                    .view_height(140.0)
                    .on_select(move |index, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.settings_theme = *index;
                            cx.notify();
                        });
                    }),
                ),
            )
            .when(effects_available, |d| {
                d.child(
                    div().flex().items_center().gap(px(10.)).child(
                        div().w(px(110.)).child("不透明度"),
                    ).child(Slider::new(&self.inputs.opacity).length(240.0))
                    .child(format!("{}%", opacity.round() as i32)),
                )
            })
            .child(
                div().flex().items_center().gap(px(10.)).child(
                    div().w(px(110.)).child("默认 Shell"),
                ).child(dialog_field(&self.inputs.shell, 300., cx)),
            )
            .child(
                div().flex().items_center().gap(px(10.)).child(
                    div().w(px(110.)).child("标签标题"),
                ).child(dialog_field(&self.inputs.tab_title, 160., cx))
                .child(div().w(px(60.)).child("远程"))
                .child(dialog_field(&self.inputs.remote_title, 160., cx)),
            )
            .child(
                div().flex().items_center().gap(px(10.)).child(
                    div().w(px(110.)).child("历史行数"),
                ).child(dialog_field(&self.inputs.history, 100., cx))
                .child(div().child(format!("默认字号 {font_size}"))),
            )
            .child(
                div().flex().gap(px(18.)).child(
                    CheckBox::new("settings-cursor-blink").label("光标闪烁")
                        .checked(self.cursor_blink)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.cursor_blink = *checked;
                            cx.notify();
                        })),
                ).child(
                    CheckBox::new("settings-auto-copy").label("选中即复制")
                        .checked(self.auto_copy)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.auto_copy = *checked;
                            cx.notify();
                        })),
                )
                .when(effects_available, |d| {
                    d.child(
                        CheckBox::new("settings-blur").label("背景模糊")
                            .checked(self.blur_background)
                            .on_change(cx.listener(|this, checked, _, cx| {
                                this.blur_background = *checked;
                                cx.notify();
                            })),
                    )
                }).child(
                    CheckBox::new("settings-ctrl-scroll").label("Ctrl+滚轮缩放")
                        .checked(self.ctrl_scroll_zoom)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.ctrl_scroll_zoom = *checked;
                            cx.notify();
                        })),
                ),
            )
            .child(
                div().flex().gap(px(8.)).child(
                    PushButton::new("settings-cursor-shape", "光标形状")
                        .on_click(cx.listener(|this, _, _, cx| {
                            // 原版 advanced.cursor.cursor_shape 是 4 选一：
                            // ▐ 方块 / _ 下划线 / | I 型 / ▂ 粗下划线。
                            this.cursor_shape = (this.cursor_shape + 1) % CURSOR_SHAPE_LABELS.len();
                            cx.notify();
                        })),
                ).child(CURSOR_SHAPE_LABELS[self.cursor_shape.min(3)]),
            )
            .child(
                div().flex().justify_end().gap(px(8.)).mt(px(10.))
                    .child(PushButton::new("settings-cancel", "取消").on_click(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    })))
                    .child(PushButton::suggest("settings-ok", "确定").on_click(cx.listener(|this, _, window, cx| {
                        this.apply_settings(window, cx);
                    }))),
            );
        self.modal(cx, "settings-dialog", body).into_any_element()
    }

    fn render_remote_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        let items: Vec<SharedString> = self
            .servers
            .servers
            .iter()
            .map(|s| SharedString::from(format!("{}  {}@{}:{}", s.name, s.user, s.address, s.port)))
            .collect();
        let selected = self.selected_server;
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(18.))
            .w(px(620.))
            .child(div().text_xl().child("远程管理"))
            .child(
                div().flex().gap(px(12.))
                    .child(
                        ListView::new("server-list", items)
                            .selected(selected)
                            .width(360.0)
                            .view_height(180.0)
                            .on_select(move |index, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.selected_server = Some(*index);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div().flex().flex_col().gap(px(6.))
                            .child(dialog_field(&self.inputs.server_name, 220., cx))
                            .child(dialog_field(&self.inputs.server_address, 220., cx))
                            .child(div().flex().gap(px(4.))
                                .child(dialog_field(&self.inputs.server_user, 105., cx))
                                .child(dialog_field(&self.inputs.server_port, 60., cx)))
                            .child(PushButton::new("server-add", "添加").on_click(cx.listener(|this, _, _, cx| {
                                this.add_server(cx);
                            }))),
                    ),
            )
            .child(
                div().flex().justify_end().gap(px(8.))
                    .child(PushButton::new("remote-close", "关闭").on_click(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    })))
                    .child(PushButton::suggest("remote-connect", "连接").on_click(cx.listener(|this, _, window, cx| {
                        this.connect_server(window, cx);
                    }))),
            );
        self.modal(cx, "remote-dialog", body).into_any_element()
    }

    fn render_commands_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        let items: Vec<SharedString> = self
            .commands
            .commands
            .iter()
            .map(|c| SharedString::from(format!("{}  {}", c.name, c.command)))
            .collect();
        let selected = self.selected_command;
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(18.))
            .w(px(620.))
            .child(div().text_xl().child("自定义命令"))
            .child(
                div().flex().gap(px(12.))
                    .child(
                        ListView::new("command-list", items)
                            .selected(selected)
                            .width(360.0)
                            .view_height(180.0)
                            .on_select(move |index, _, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.selected_command = Some(*index);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        div().flex().flex_col().gap(px(6.))
                            .child(dialog_field(&self.inputs.command_name, 220., cx))
                            .child(dialog_field(&self.inputs.command_text, 220., cx))
                            .child(PushButton::new("command-add", "添加").on_click(cx.listener(|this, _, _, cx| {
                                this.add_command(cx);
                            }))),
                    ),
            )
            .child(
                div().flex().justify_end().gap(px(8.))
                    .child(PushButton::new("command-close", "关闭").on_click(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    })))
                    .child(PushButton::suggest("command-run", "执行").on_click(cx.listener(|this, _, window, cx| {
                        this.run_command(window, cx);
                    }))),
            );
        self.modal(cx, "commands-dialog", body).into_any_element()
    }

    fn render_help_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let lines = [
            "新建标签页      Ctrl+Shift+T",
            "关闭标签页      Alt+W",
            "复制            Ctrl+Shift+C",
            "粘贴            Ctrl+Shift+V",
            "查找            Ctrl+Alt+F",
            "新建水平分屏    Ctrl+Shift+H",
            "新建垂直分屏    Ctrl+Shift+J",
            "重命名标题      F2",
            "全屏            F11",
            "设置            菜单 → 设置",
        ];
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(18.))
            .w(px(460.))
            .child(div().text_xl().child("快捷键"));
        for line in lines {
            body = body.child(div().child(line));
        }
        body = body.child(
            div().flex().justify_end().mt(px(10.)).child(
                PushButton::new("help-close", "关闭").on_click(cx.listener(|this, _, _, cx| {
                    this.dialog = None;
                    cx.notify();
                })),
            ),
        );
        self.modal(cx, "help-dialog", body).into_any_element()
    }

    fn render_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.dialog.as_ref() {
            None => div().into_any_element(),
            Some(DialogKind::Settings) => self.render_settings_dialog(cx),
            Some(DialogKind::Remote) => self.render_remote_dialog(cx),
            Some(DialogKind::Commands) => self.render_commands_dialog(cx),
            Some(DialogKind::Help) => self.render_help_dialog(cx),
            Some(DialogKind::ThemeMenu) => {
                let weak = cx.weak_entity();
                self.modal(
                    cx,
                    "theme-dialog",
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .p(px(18.))
                        .w(px(360.))
                        .child(div().text_xl().child("主题"))
                        .child(
                            ListView::new(
                                "theme-list",
                                THEME_LABELS
                                    .iter()
                                    .map(|s| SharedString::from(s.to_string()))
                                    .collect(),
                            )
                            .selected(Some(self.settings_theme))
                            .width(320.0)
                            .view_height(360.0)
                            .on_select(move |index, _, cx| {
                                let id = THEMES[*index.min(&(THEMES.len() - 1))];
                                let _ = weak.update(cx, |this, cx| this.set_theme(id, cx));
                            }),
                        ),
                )
                .into_any_element()
            }
            Some(DialogKind::About) => {
                let product_icon = crate::icons::app_icon(128.0, window, cx);
                AboutDialog::new("about-dialog")
                    .title("关于深度终端")
                    .product_icon(product_icon)
                    .product_name("深度终端")
                    .version("6.6.0")
                    .description(
                        "深度终端是深度科技为深度操作系统量身打造的终端模拟器，\
                         支持分屏、远程管理、自定义主题等特性。",
                    )
                    .website_name("深度科技")
                    .website_link("https://www.deepin.org/")
                    .license("本程序遵循 GPL-3.0-or-later 授权协议发布。")
                    .on_close(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    }))
                    .into_any_element()
            }
            Some(DialogKind::RenameTab(index)) => {
                let index = *index;
                let input = self.rename_input.clone();
                let weak = cx.weak_entity();
                let accept_weak = weak.clone();
                let accept_input = input.clone();
                InputDialog::new("rename-dialog", input)
                    .title("重命名")
                    .message("请输入新的标签页标题")
                    .on_accept(move |_, _, cx| {
                        let value = accept_input.read(cx).value().to_string();
                        let _ = accept_weak.update(cx, |this, cx| {
                            if let Some(tab) = this.tabs.get_mut(index) {
                                tab.title = value;
                            }
                            this.dialog = None;
                            this.sync_tab_state(cx);
                            cx.notify();
                        });
                    })
                    .on_cancel(move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.dialog = None;
                            cx.notify();
                        });
                    })
                    .into_any_element()
            }
            Some(DialogKind::Alert(message)) => {
                let message = message.clone();
                Dialog::new("alert-dialog")
                    .title("提示")
                    .message(message)
                    .button(DialogButton::new("alert-ok", "确定"))
                    .on_close(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    }))
                    .into_any_element()
            }
        }
    }

    fn modal(&self, cx: &mut Context<Self>, id: &'static str, content: impl IntoElement) -> AnyElement {
        let panel_bg = cx.dtk_palette().window().to_hsla();
        // 弹窗是绝对定位叠层：鼠标事件默认还会继续分发给它下面（终端）
        // 的命中框，点弹窗里的输入框/按钮时终端会同时收到一次点击并把
        // 焦点抢回去。冒泡到叠层这里截断，弹窗外的内容不再响应
        // （与菜单 scrim 是同一策略）。
        div()
            .id(id)
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0.0, 0.0, 0.0, 0.42))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .bg(panel_bg)
                    .rounded(px(10.))
                    .child(content),
            )
            .into_any_element()
    }
}

/// 弹窗里的行编辑：点击时在事件阶段补一次对 `InputState` 的聚焦。
///
/// 弹窗叠层下方的终端也会收到同一次点击并抢走焦点（见 `modal()` 的
/// 冒泡截断），只靠 `Input` 内部的编辑器聚焦不足以稳定拿到文本输入，
/// 这里统一由外层容器再聚焦一次。输入框本体仍是 `dtk_gpui` 的
/// `line_edit`，视觉不变。
fn dialog_field(state: &Entity<InputState>, width: f32, cx: &App) -> impl IntoElement {
    let state = state.clone();
    let focus_state = state.clone();
    div()
        .w(px(width))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            Focusable::focus_handle(focus_state.read(cx), cx).focus(window, cx);
        })
        .child(line_edit(&state, cx).w(px(width)))
}

fn self_alert(this: &mut MainWindow, message: &str, cx: &mut Context<MainWindow>) {
    this.alert_text = message.to_string();
    this.dialog = Some(DialogKind::Alert(message.to_string()));
    cx.notify();
}

/// 递归写入右键菜单上下文：`layer` 从 1（未分屏）开始，`parent_vertical`
/// 只在第 2 层有意义（原版 `getTermLayer()` 只看页面级分割器方向）。
/// 用共享句柄写入，不借用终端实体。
fn sync_node_menu_context(
    node: &SplitNode,
    layer: usize,
    parent_vertical: Option<bool>,
    pane_count: usize,
    can_create: bool,
    contexts: &std::collections::HashMap<usize, Rc<std::cell::Cell<MenuContext>>>,
    live: &mut Vec<usize>,
) {
    if node.is_pane() {
        live.push(node.pane_id);
        if let Some(context) = contexts.get(&node.pane_id) {
            context.set(MenuContext {
                pane_count,
                layer,
                parent_vertical: if layer == 2 { parent_vertical } else { None },
                can_create,
            });
        }
        return;
    }
    for child in &node.children {
        sync_node_menu_context(
            child,
            layer + 1,
            Some(node.vertical),
            pane_count,
            can_create,
            contexts,
            live,
        );
    }
}

/// 持久化窗口尺寸（原版不保存坐标，x/y 仅供内存与 M4 参考）。
fn save_window_state(bounds: gpui_kit::Bounds<gpui_kit::Pixels>) {
    WindowState {
        width: bounds.size.width.as_f32() as f64,
        height: bounds.size.height.as_f32() as f64,
        x: Some(bounds.origin.x.as_f32() as f64),
        y: Some(bounds.origin.y.as_f32() as f64),
    }
    .save();
}

fn term_handle(this: &MainWindow) -> Entity<Terminal> {
    this.active_terminal().expect("no active terminal")
}

fn expand_title(format: &str, title: &str, cwd: &str) -> String {
    let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
    let host = std::fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "localhost".to_string());
    let dir = std::path::Path::new(cwd)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| cwd.to_string());
    format
        .replace("%w", &dir)
        .replace("%U", &user)
        .replace("%h", &host)
        .replace("%t", title)
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.dtk_palette().clone();
        // 原版窗口特效：不透明度只在特效开启时生效；窗口透明/背景模糊由
        // mainwindow.cpp 的 setEnableBlurWindow + setTermOpacity 驱动。
        // 探测任务跟随 Control Center 的窗口特效开关实时刷新。
        dtk_gpui::widgets::window_effects::ensure_watcher(cx);
        dtk_gpui::widgets::window_effects::sync_window_effects(
            window,
            self.settings.opacity,
            self.settings.blurred_background,
        );
        let transparent =
            dtk_gpui::widgets::window_effects::window_is_transparent(self.settings.opacity);
        // 窗口不用 gpui-component 的 WindowBorder 壳（见 main.rs）：根容器自己
        // 按系统圆角裁切；无合成器时 live_window_radius() 为 0，退化为方角。
        let window_radius = dtk_gpui::widgets::live_window_radius();
        let screen_filled = dtk_gpui::widgets::window_is_screen_filled(window, cx);
        let mode = cx.dtk_theme().size_mode();
        let tb_h = dtk_gpui::widgets::titlebar_height_for(mode);
        let tab_h = if matches!(mode, SizeMode::Compact) { 24.0 } else { 36.0 };
        let weak = cx.weak_entity();
        self.refresh_titles(cx);
        let active_title = self
            .tabs
            .get(self.active_tab)
            .map(|t| t.title.clone())
            .unwrap_or_else(|| "深度终端".to_string());
        window.set_window_title(&active_title);
        let tab_weak = weak.clone();
        let tabbar = TabBar::new("main-tabbar", &self.tab_state)
            .closable(true)
            .add_button(true)
            .on_change(move |index, _, cx| {
                let _ = tab_weak.update(cx, |this, cx| {
                    this.active_tab = *index;
                    this.sync_tab_state(cx);
                    cx.notify();
                });
            })
            .on_close({
                let weak = weak.clone();
                move |index, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.close_tab(*index, cx));
                }
            })
            .on_add({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, cx| this.new_tab(window, cx));
                }
            });
        let titlebar = Titlebar::new("main-titlebar")
            .height(tb_h)
            .icon(crate::icons::app_icon(
                if matches!(mode, SizeMode::Compact) { 20. } else { 24. },
                window,
                cx,
            ))
            .title(active_title)
            .center(600.0, div().h(px(tab_h)).overflow_hidden().child(tabbar))
            .buttons(default_window_buttons(true))
            .maximized(self.maximized)
            .separator_visible(true)
            .on_menu({
                let weak = weak.clone();
                move |_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.menu_open = !this.menu_open;
                        this.dialog = None;
                        cx.notify();
                    });
                }
            })
            .on_min(|window, _| window.minimize_window())
            .on_max({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, cx| this.toggle_maximize(window, cx));
                }
            })
            .on_close({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, _cx| this.save_window_state(window));
                    let _ = weak.update(cx, |this, cx| {
                        this.menu_open = false;
                        this.dialog = None;
                        cx.notify();
                    });
                    cx.quit();
                }
            })
            .on_double_click({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, cx| this.toggle_maximize(window, cx));
                }
            });

        // Client-side decoration: the titlebar drives the window move itself
        // (`start_window_move`). The tab strip and the window-button cluster
        // are excluded because they own their own press/drag gestures (tab
        // selection & reorder, close/min/max), and dragging there would make
        // the compositor swallow those clicks.
        let tb_h_f = tb_h as f32;
        let tab_h_f = tab_h as f32;
        let titlebar = div()
            .w_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, _cx| {
                    if event.click_count != 1 || window.default_prevented() {
                        return;
                    }
                    let win_w = window.bounds().size.width.as_f32();
                    let x = event.position.x.as_f32();
                    let y = event.position.y.as_f32();
                    // Window buttons: 4 buttons of `tb_h` on the right edge.
                    let buttons_w = 4.0 * tb_h_f;
                    if x >= win_w - buttons_w {
                        return;
                    }
                    // Centered 600px tab strip slot, only within the tab row.
                    let tab_left = (win_w - 600.0) / 2.0;
                    let tab_right = tab_left + 600.0;
                    let in_tab_row = y >= (tb_h_f - tab_h_f) / 2.0
                        && y <= (tb_h_f + tab_h_f) / 2.0;
                    if in_tab_row && x >= tab_left && x <= tab_right {
                        return;
                    }
                    // Arm only; starting on press would swallow the second
                    // click of a titlebar double-click (maximize/restore).
                    this.drag_pending = true;
                }),
            )
            .child(titlebar);

        let panes = if let Some(tab) = self.tabs.get(self.active_tab) {
            self.render_pane_node(&tab.root, window, cx)
        } else {
            div().flex_1().into_any_element()
        };

        let mut root = div()
            .flex()
            .flex_col()
            .size_full()
            // 透明终端区域要透出桌面（窗口 surface 已切到 ARGB）：根容器
            // 不能再铺不透明窗口底色，否则 canvas 的 alpha 被挡在后面。
            // 标题栏/搜索栏/菜单/对话框各自有不透明底色，不受影响。
            .when(!transparent, |d| d.bg(p.window().to_hsla()))
            .text_color(p.text().to_hsla())
            .font_family("Noto Sans CJK SC")
            // The listener lives on the window root, not just the titlebar,
            // so a fast drag that immediately leaves the titlebar still
            // reaches the compositor move loop.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, _cx| {
                if this.drag_pending && event.pressed_button == Some(MouseButton::Left) {
                    this.drag_pending = false;
                    window.start_window_move();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _window, _cx| {
                this.drag_pending = false;
            }))
            .child(titlebar);
        if self.search_open {
            root = root.child(self.render_search_bar(cx));
        }
        // 终端右键菜单展开时本层不能裁切：菜单比终端区高时允许盖到标题栏。
        let any_context_menu = self
            .tabs
            .iter()
            .any(|tab| tab.root.any_context_menu_open(cx));
        let mut content = div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .relative();
        if !any_context_menu {
            content = content.overflow_hidden();
        }
        root = root.child(content.child(panes));
        if self.menu_open {
            // Transparent full-window scrim behind the popup: it swallows
            // every pointer event so the terminal/dialogs underneath never
            // react while the menu is open, and a click anywhere outside
            // the menu dismisses it (standard QMenu popup semantics). The
            // menu is added afterwards, so it is painted and hit-tested on
            // top of the scrim.
            root = root.child(
                div()
                    .id("main-menu-scrim")
                    .absolute()
                    .left(px(0.))
                    .top(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _window, cx| {
                        this.menu_open = false;
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _window, cx| {
                        this.menu_open = false;
                        cx.stop_propagation();
                        cx.notify();
                    })),
            );
            root = root.child(
                div()
                    .absolute()
                    .right(px(120.))
                    .top(px((tb_h - 1.0) as f32))
                    .child(self.menu(cx)),
            );
        }
        root = root.child(self.render_dialog(window, cx));
        // 顶窗圆角：有合成器时按系统圆角裁切整窗（无合成器 live_window_radius
        // 为 0），与 DTK DXcb 的 windowRadius 行为一致。
        if window_radius > 0.0 && !screen_filled {
            root = root.rounded(px(window_radius as f32)).overflow_hidden();
        }
        // gpui-base Root 的 Tab 焦点环由 WindowBorder 一起丢掉（本窗口不挂
        // Root），这里补回 Tab/Shift-Tab 逐焦点移动；终端聚焦时 Tab 先被
        // 终端消费（写入 PTY），不会走到这里。
        root.on_key_down(cx.listener(|_, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "tab" {
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
            }
        }))
        .into_any_element()
    }
}
