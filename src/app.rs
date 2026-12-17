// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Main window shell: titlebar, tabs, split panes, menus, dialogs and panels.

use crate::cli::Cli;
use crate::config::{CommandConfig, ServerConfig, Settings, WindowState};
use crate::fonts;
use crate::integration::{HERDR_PLUGIN_ID, IntegrationSettings, IntegrationStatus};
use crate::keys;
use crate::plugins::{self, ItemKind, PanelItem, PanelPage, PluginKind};
use crate::session;
use crate::settings_ui::{self, RowKind};
use crate::shortcuts;
use crate::terminal::{
    ExitDisposition, ExitPolicy, FocusDirection, LaunchOptions, MenuContext, Terminal,
    TerminalAction,
};
use crate::theme::{self, ColorScheme, ThemeChoice};
use crate::titles;
use crate::window::{self, WindowMode};
use dtk_gpui::icons::DtkIcon;
use dtk_gpui::theme::{ActiveDtkTheme, DtkTheme, SizeMode};
use dtk_gpui::widgets::{
    AboutDialog, CheckBox, ComboBox, ComboBoxState, CommandLinkButton, Dialog, DialogButton,
    EchoMode, EditableComboBox, EditableComboBoxState, IconButton, KeySequenceEdit,
    KeySequenceEditState, KeySequenceEvent, PushButton, RadioButton, ScrollArea, ScrollAreaState,
    SegmentedControl, SegmentedControlState, Slider, TabBar, TabBarState, TabItem, Titlebar,
    TitlebarMenu, TitlebarMenuItem, alert_background, default_window_buttons,
    file_chooser_edit, floating_box_shadow, line_edit, line_edit_height_for, password_edit,
    search_edit,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderState, SliderValue};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, Bounds, Context, CursorStyle, Entity, FocusHandle,
    FontWeight, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels,
    Point, SharedString, Styled, Task, WeakEntity, Window, div, hsla, px,
};
use gpui_kit::Focusable;
use herdr_plugin::download::Fetcher;
use herdr_plugin::runtime::{RestartDecision, RestartPolicy};
use herdr_plugin::{AgentSummary, State, format_title};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// 原版 `MAXWIDGETCOUNT`（src/main/windowsmanager.h）：达到上限后右键菜单
/// 的新建标签页/分屏项置灰。原版是跨窗口全局计数，这里按窗口内终端数近似。
const MAX_TERMINAL_COUNT: usize = 190;

#[derive(Clone)]
enum DialogKind {
    Settings,
    RenameTab(usize),
    Help,
    About,
    /// 自定义主题编辑（原版 `CustomThemeSettingDialog`）。
    CustomTheme,
    Alert(String),
    /// 关闭前确认（原版 `Utils::showExitConfirmDialog`）：有前台进程在跑时
    /// 关闭标签/分屏/其他标签/其他分屏都必须先确认。
    ConfirmClose {
        kind: CloseKind,
        count: usize,
        tab: usize,
        /// 分屏类关闭的目标（`CloseKind::Pane` 是要关的窗格，
        /// `CloseKind::OtherPanes` 是要保留的窗格）。
        pane: Option<usize>,
    },
    /// 添加/编辑服务器（原版 `ServerConfigOptDlg`）。
    ServerConfig(ServerDialog),
    /// 添加/编辑分组（原版 `GroupConfigOptDlg`）。
    GroupConfig(GroupDialog),
    /// 添加/编辑自定义命令（原版 `CustomCommandOptDlg`）。
    CommandConfig(CommandDialog),
    /// 删除服务器/取消服务器组/自定义命令确认（原版 `ListView::deleteItem`）。
    DeleteItem(DeleteItem),
}

/// `CustomCommandOptDlg` 的编辑态；输入实体在 [`CommandDialogInputs`]。
#[derive(Clone)]
struct CommandDialog {
    /// 编辑模式下的旧命令名；`None` = 添加。
    editing: Option<String>,
    /// 字段校验提示。
    error: Option<plugins::CommandFormError>,
    /// 最近一次校验通过的快捷键（冲突时还原到它）。
    shortcut: String,
    /// 重名警告（原版 `Utils::showSameNameDialog`）。
    duplicate_alert: bool,
}

/// `ServerConfigOptDlg` 的编辑态；字段实体在 [`ServerDialogInputs`]。
#[derive(Clone)]
struct ServerDialog {
    /// 编辑模式下的旧服务器名；`None` = 添加。
    editing: Option<String>,
    /// 高级选项是否展开（行 6-12）。
    advanced: bool,
    /// 字段校验提示（原版 `DLineEdit::showAlertMessage`）。
    error: Option<plugins::ServerFormError>,
    /// 重名警告（原版 `Utils::showSameNameDialog`，单独一层 DDialog）。
    duplicate_alert: bool,
}

/// `GroupConfigOptDlg` 的编辑态。
#[derive(Clone)]
struct GroupDialog {
    /// 被编辑的旧分组名；空串 = 新建。
    editing: String,
    /// 勾选的服务器名（原版条目里的 DCheckBox）。
    checked: BTreeSet<String>,
    /// 分组名校验提示。
    error: Option<&'static str>,
}

/// 删除确认目标（服务器、分组或自定义命令）。
#[derive(Clone)]
struct DeleteItem {
    plugin: PluginKind,
    kind: ItemKind,
    name: String,
    /// 来自编辑对话框的“删除命令”链接：原版另起一个只有标题
    /// “您确定要删除 X 吗？”、按钮为 取消/确认 的 DDialog。
    from_edit: bool,
}

/// 服务器对话框的全部输入实体（构造一次，反复打开时只改值）。
struct ServerDialogInputs {
    name: Entity<InputState>,
    address: Entity<InputState>,
    port: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    password_echo: Rc<Cell<EchoMode>>,
    private_key: Entity<InputState>,
    group: Entity<EditableComboBoxState>,
    path: Entity<InputState>,
    command: Entity<InputState>,
    encoding: Entity<ComboBoxState>,
    backspace: Entity<ComboBoxState>,
    delete: Entity<ComboBoxState>,
}

/// 自定义命令对话框的输入实体（原版 DLineEdit ×2 + DKeySequenceEdit）。
struct CommandDialogInputs {
    name: Entity<InputState>,
    command: Entity<InputState>,
    shortcut: Entity<KeySequenceEditState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CloseKind {
    Tab,
    OtherTabs,
    Pane,
    OtherPanes,
}

/// 设置页改快捷键冲突时弹出的提示（原版 Service::showShortcutConflictMsgbox）：
/// 前缀 + 红色按键 + 后缀，单独一层盖在设置对话框上。
struct ShortcutConflict {
    before: &'static str,
    key: String,
    after: &'static str,
}

/// 右侧插件面板（原版 `RightPanel` + `RemoteManagementTopPanel` /
/// `CustomCommandTopPanel` + `CommonPanel`）。
struct PluginPanel {
    kind: PluginKind,
    /// 当前页（主列表或搜索结果）。
    page: PanelPage,
    /// 进入动画代次：每次打开/重开递增，重放 250ms 滑入。
    enter_seq: usize,
    /// 退出动画代次。
    close_seq: usize,
    closing: bool,
    /// 页内切换：上一页 + 代次（`None` = 静止/动画结束）。
    prev_page: Option<PanelPage>,
    page_seq: usize,
    /// 列表选中项（键盘导航）与悬停项（显隐编辑/删除按钮）。
    selected: Option<usize>,
    hovered: Option<usize>,
    /// 键盘 Right 后焦点落在服务器条目的功能键上（原版
    /// `m_funcButton->setFocus()`）；此时 Enter/Space 打开编辑对话框。
    func_focus: Option<usize>,
    /// 页内返回栈（原版 `m_prevPanelStack`）：主列表 → 分组/搜索 → 组内搜索。
    history: Vec<PanelPage>,
}

/// 自定义主题对话框的编辑态（原版 `CustomThemeSettingDialog` 的成员）。
struct CustomThemeEditor {
    draft: theme::CustomThemeDraft,
    /// 正在取色的目标；`Some` 时最上层画色板弹层（原版非模态 DColorDialog）。
    picking: Option<theme::CustomColor>,
}

/// 标签条/“插入”按钮弹出的菜单（QMenu 弹层：窗口级遮罩 + 点击位置锚定）。
#[derive(Clone, Copy)]
enum PopupKind {
    /// 标签右键菜单（下标为标签）。
    Tab(usize),
    /// 重命名对话框的“插入”菜单（0 普通格式 / 1 远程格式）。
    Insert(usize),
    /// 设置对话框“标签标题格式”行的“插入”菜单（0/1 同上）。
    InsertSettings(usize),
}

/// 分屏线拖动（原版 `QSplitter` handle 拖拽）：只记录起始状态，
/// 移动时按容器像素跨度换算比例。`path` 是分屏树内该内部节点的下标路径。
#[derive(Clone)]
struct SplitDrag {
    tab: usize,
    path: Vec<usize>,
    vertical: bool,
    start_pos: f32,
    start_ratio: f32,
    span: f32,
}

/// 拖动后的分屏比例：按像素位移线性换算，并保证两侧至少
/// [`SPLIT_MIN_PANE_PX`]（窗口极窄时退化为 5%/95%）。
fn split_ratio_from_drag(start_ratio: f32, delta: f32, span: f32) -> f32 {
    if span <= 0.0 {
        return start_ratio;
    }
    let min = (SPLIT_MIN_PANE_PX / span).min(0.45);
    (start_ratio + delta / span).clamp(min, 1.0 - min)
}

/// 分屏两侧最小可见像素（原版 QSplitter 由子控件 minimumSize 约束）。
const SPLIT_MIN_PANE_PX: f32 = 40.0;

/// 雷神抽屉动画：原版对窗口高度做线性动画（1 ↔ 雷神高度），
/// 展开是 `topToBottomAnimation`，收起是 `bottomToTopAnimation`。
struct QuakeAnim {
    started: Instant,
    from: f32,
    to: f32,
    duration: Duration,
    /// 收起动画结束后最小化窗口（原版动画 finished 后 `hide()`）。
    hide_when_done: bool,
    /// 动画期间钉住的终端内容高度：窗口变矮只做裁切，不重排终端
    /// （原版 `currentPage()->setMinimumHeight(page 高度)`，避免动画时
    /// 终端反复改尺寸、给 shell 刷一串 SIGWINCH）。
    pin_content: f32,
}

#[derive(Clone, Copy)]
struct PopupMenuState {
    kind: PopupKind,
    position: Point<Pixels>,
    /// 每次打开自增：菜单元素 id 随打开次数变化，避免上次的悬停状态残留。
    seq: usize,
}

/// “插入”菜单的占位符条目：（文案，插入的占位符）。
/// 文案与既有中文翻译（tabrenamewidget.cpp）一致。
const NORMAL_INSERT_ITEMS: [(&str, &str); 7] = [
    ("程序名：%n", "%n"),
    ("当前目录（短）：%d", "%d"),
    ("当前目录（长）：%D", "%D"),
    ("会话编号：%#", "%#"),
    ("用户名：%u", "%u"),
    ("本地主机：%h", "%h"),
    ("shell设定的窗口标题：%w", "%w"),
];

const REMOTE_INSERT_ITEMS: [(&str, &str); 5] = [
    ("用户名：%u", "%u"),
    ("用户名@：%U", "%U"),
    ("远程主机：%h", "%h"),
    ("会话编号：%#", "%#"),
    ("shell设定的窗口标题：%w", "%w"),
];

/// 自定义主题取色弹层的色板（原版用系统 `DColorDialog`；本移植用固定的
/// 6×8 标准色块替代，覆盖默认配色与常用 ANSI 色）。
const CUSTOM_THEME_PALETTE: [[theme::Rgb; 8]; 6] = [
    [
        theme::Rgb::new(0, 0, 0),
        theme::Rgb::new(30, 30, 30),
        theme::Rgb::new(60, 60, 60),
        theme::Rgb::new(90, 90, 90),
        theme::Rgb::new(120, 120, 120),
        theme::Rgb::new(150, 150, 150),
        theme::Rgb::new(180, 180, 180),
        theme::Rgb::new(255, 255, 255),
    ],
    [
        theme::Rgb::new(255, 0, 0),
        theme::Rgb::new(255, 127, 0),
        theme::Rgb::new(255, 255, 0),
        theme::Rgb::new(0, 255, 0),
        theme::Rgb::new(0, 255, 255),
        theme::Rgb::new(0, 0, 255),
        theme::Rgb::new(127, 0, 255),
        theme::Rgb::new(255, 0, 255),
    ],
    [
        theme::Rgb::new(139, 0, 0),
        theme::Rgb::new(139, 69, 19),
        theme::Rgb::new(139, 139, 0),
        theme::Rgb::new(34, 139, 34),
        theme::Rgb::new(0, 139, 139),
        theme::Rgb::new(0, 0, 139),
        theme::Rgb::new(75, 0, 130),
        theme::Rgb::new(139, 0, 139),
    ],
    [
        theme::Rgb::new(255, 153, 153),
        theme::Rgb::new(255, 192, 153),
        theme::Rgb::new(255, 255, 153),
        theme::Rgb::new(153, 255, 153),
        theme::Rgb::new(153, 255, 255),
        theme::Rgb::new(153, 153, 255),
        theme::Rgb::new(204, 153, 255),
        theme::Rgb::new(255, 153, 255),
    ],
    [
        theme::Rgb::new(102, 0, 0),
        theme::Rgb::new(102, 51, 0),
        theme::Rgb::new(102, 102, 0),
        theme::Rgb::new(0, 102, 0),
        theme::Rgb::new(0, 102, 102),
        theme::Rgb::new(0, 0, 102),
        theme::Rgb::new(51, 0, 102),
        theme::Rgb::new(102, 0, 102),
    ],
    [
        theme::Rgb::new(37, 37, 37),
        theme::Rgb::new(0, 255, 0),
        theme::Rgb::new(133, 153, 0),
        theme::Rgb::new(52, 101, 164),
        theme::Rgb::new(42, 42, 42),
        theme::Rgb::new(64, 64, 64),
        theme::Rgb::new(85, 85, 85),
        theme::Rgb::new(106, 106, 106),
    ],
];

/// 分屏树：叶节点是一个窗格（生产代码里 `terminal` 是终端实体），内部节点
/// 按 `vertical` 方向排布子节点（true=左右并排，对应原版 Qt Horizontal
/// 分割器；false=上下叠放）。泛型只为让树算法可以脱离 GPUI 单测。
struct SplitNode<T> {
    pane_id: usize,
    terminal: T,
    children: Vec<SplitNode<T>>,
    vertical: bool,
    active: usize,
    /// 第一/第二个孩子的空间比例（原版 `QSplitter::setSizes`）。
    /// 拖分屏线时更新；新建分屏默认 0.5（QSplitter 平均分配）。
    ratio: f32,
}

impl<T: Clone> SplitNode<T> {
    fn pane(pane_id: usize, terminal: T) -> Self {
        Self {
            pane_id,
            terminal,
            children: Vec::new(),
            vertical: true,
            active: 0,
            ratio: 0.5,
        }
    }

    fn is_pane(&self) -> bool {
        self.children.is_empty()
    }

    fn active_terminal(&self) -> T {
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

    fn split_active(&mut self, vertical: bool, new_node: SplitNode<T>) -> bool {
        if self.is_pane() {
            let old = SplitNode::pane(self.pane_id, self.terminal.clone());
            self.children = vec![old, new_node];
            self.vertical = vertical;
            self.ratio = 0.5;
            // 原版 `createSubSplit` 里 `setCurrentTerminal(newTerm)`：新分屏
            // 创建后立即成为当前工作区并获得焦点。
            self.active = 1;
            self.sync_summary();
            return true;
        }
        let index = self.active.min(self.children.len().saturating_sub(1));
        if self.children[index].split_active(vertical, new_node) {
            self.active = index;
            self.sync_summary();
            return true;
        }
        false
    }

    /// 按路径设置内部节点的分屏比例（空路径=当前节点）；叶节点忽略。
    fn set_ratio_at(&mut self, path: &[usize], ratio: f32) -> bool {
        if self.is_pane() {
            return false;
        }
        if path.is_empty() {
            self.ratio = ratio.clamp(0.05, 0.95);
            return true;
        }
        let Some(child) = self.children.get_mut(path[0]) else {
            return false;
        };
        child.set_ratio_at(&path[1..], ratio)
    }

    /// 移除指定叶窗格；分屏容器只剩一个孩子时把该孩子提升上来
    /// （原版 `closeSplit` 的 `replaceWidget`）。返回是否找到并移除。
    ///
    /// 提升后由兄弟子树的第一个终端接管焦点（原版 `nextTerm =
    /// upSplit->findChild<TermWidget *>()` 后 `setFocus`），因此这里把
    /// 兄弟的当前工作区重置为它的第一个叶窗格。
    fn remove_pane(&mut self, pane_id: usize) -> bool {
        if self.is_pane() {
            return false;
        }
        let Some(index) = self
            .children
            .iter()
            .position(|child| child.is_pane() && child.pane_id == pane_id)
        else {
            let Some(index) = self
                .children
                .iter()
                .position(|child| child.contains_pane(pane_id))
            else {
                return false;
            };
            if !self.children[index].remove_pane(pane_id) {
                return false;
            }
            // 被移除窗格所在的子容器已收缩；活动索引仍指向同一孩子。
            self.sync_summary();
            return true;
        };
        self.children.remove(index);
        if index < self.active {
            self.active -= 1;
        } else if self.active >= self.children.len() {
            self.active = self.children.len().saturating_sub(1);
        }
        if self.children.len() == 1 {
            let mut only = self.children.remove(0);
            only.select_first();
            *self = only;
            return true;
        }
        self.sync_summary();
        true
    }

    /// 内部节点的 `pane_id`/`terminal` 只是活动叶的镜像，随 `active` 重算。
    fn sync_summary(&mut self) {
        if self.is_pane() || self.children.is_empty() {
            return;
        }
        let index = self.active.min(self.children.len() - 1);
        self.pane_id = self.children[index].pane_id;
        self.terminal = self.children[index].terminal.clone();
    }

    /// 把当前工作区路径重置为子树里的第一个叶窗格（原版 `findChild`
    /// 取到的第一个 TermWidget）。
    fn select_first(&mut self) {
        if self.is_pane() {
            return;
        }
        self.active = 0;
        self.children[0].select_first();
        self.sync_summary();
    }

    /// 原版 `TermWidget::getTermLayer()` 的层级与父分割器方向：
    /// `layer` 从 1（未分屏）开始；`parent_vertical` 表示父容器是否左右
    /// 排布（原版 `Qt::Horizontal` 分割器），只对第 2 层有意义。
    fn pane_layout(&self, pane_id: usize) -> Option<(usize, Option<bool>)> {
        fn walk<T: Clone>(
            node: &SplitNode<T>,
            pane_id: usize,
            depth: usize,
            parent_vertical: Option<bool>,
        ) -> Option<(usize, Option<bool>)> {
            if node.is_pane() {
                return (node.pane_id == pane_id).then_some((depth, parent_vertical));
            }
            for child in &node.children {
                if let Some(found) = walk(child, pane_id, depth + 1, Some(node.vertical)) {
                    return Some(found);
                }
            }
            None
        }
        walk(self, pane_id, 1, None)
    }

    /// 找到叶窗格对应的终端实体（分屏树中每个 pane_id 唯一）。
    fn terminal_for(&self, pane_id: usize) -> Option<&T> {
        if self.is_pane() {
            return (self.pane_id == pane_id).then_some(&self.terminal);
        }
        self.children
            .iter()
            .find_map(|child| child.terminal_for(pane_id))
    }

    fn collect_terminals(&self, out: &mut Vec<T>) {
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

impl SplitNode<Entity<Terminal>> {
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
}

/// 把分屏树拍平成会话布局：叶窗格记录当前目录，容器记录方向/比例/选中孩子。
fn capture_layout<T: Clone>(
    node: &SplitNode<T>,
    cwd_of: &mut dyn FnMut(&T) -> String,
) -> session::Layout {
    if node.is_pane() {
        return session::Layout::Pane {
            cwd: cwd_of(&node.terminal),
        };
    }
    session::Layout::Split {
        vertical: node.vertical,
        ratio: node.ratio,
        active: node.active,
        children: node
            .children
            .iter()
            .map(|child| capture_layout(child, cwd_of))
            .collect(),
    }
}

/// 由会话布局重建分屏树；`make` 负责为每个窗格创建终端并返回
/// `(pane_id, 终端)`。布局已经过 `sanitize`，容器至少有两个孩子。
fn restore_layout<T: Clone>(
    layout: &session::Layout,
    make: &mut dyn FnMut(&str) -> (usize, T),
) -> SplitNode<T> {
    match layout {
        session::Layout::Pane { cwd } => {
            let (pane_id, terminal) = make(cwd);
            SplitNode::pane(pane_id, terminal)
        }
        session::Layout::Split {
            vertical,
            ratio,
            active,
            children,
        } => {
            let mut iter = children.iter();
            let first = iter.next().expect("sanitized split has children");
            let mut node = restore_layout(first, make);
            for child in iter {
                // split_active 把新孩子挂在当前活动叶上：原版每次分屏都是
                // [旧, 新] 二分结构，依次分裂即可还原（多于两个孩子时退化为
                // 左倾树，仍保留全部窗格）。
                node.split_active(*vertical, restore_layout(child, make));
            }
            node.vertical = *vertical;
            node.ratio = session::clamp_ratio(*ratio);
            node.active = (*active).min(node.children.len().saturating_sub(1));
            node.sync_summary();
            node
        }
    }
}

struct TabState {
    title: String,
    root: SplitNode<Entity<Terminal>>,
    /// 插件接管的标签：不可关闭、不可拖出，生命周期归插件。
    plugin: Option<PluginTab>,
}

/// 插件标签的元数据。
struct PluginTab {
    /// 归属插件 id（当前只有 herdr）。
    plugin_id: String,
    /// 原始启动参数（重启时复用）。
    launch: LaunchOptions,
    /// 子进程退出后自动重启。
    restart_on_exit: bool,
    /// 连续失败计数与停止态。
    policy: RestartPolicy,
}

impl TabState {
    fn active_terminal(&self) -> Entity<Terminal> {
        self.root.active_terminal()
    }

    /// 普通标签才可关闭/拖出/被自动收尾。
    fn is_closable(&self) -> bool {
        self.plugin.is_none()
    }
}

/// 「关闭其他标签页」保留的下标（保持原顺序）：目标标签与全部不可关闭标签。
/// `closable[i]` 表示第 i 个标签是否可关闭。
fn close_others_keep(closable: &[bool], keep: usize) -> Vec<usize> {
    closable
        .iter()
        .enumerate()
        .filter(|(index, closable)| *index == keep || !**closable)
        .map(|(index, _)| index)
        .collect()
}

/// 插件标签在子进程退出后是否保留：页内还有其他分屏时照常移除该分屏，
/// 最后一个 pane 退出时不关闭标签/窗口，交给重启策略。
fn plugin_tab_kept_on_exit(is_plugin: bool, disposition: ExitDisposition) -> bool {
    is_plugin && disposition != ExitDisposition::RemovePane
}

/// 设置对话框里的文本输入（原版 QLineEdit 类选项，Enter/关闭对话框时提交）。
#[derive(Clone, Copy)]
enum SettingsTextField {
    FontSize,
    TabTitle,
    RemoteTitle,
    History,
    SpecialCharacters,
    DebuginfodUrls,
}

/// 原版 `/etc/shells` 解析（`Service::getShells`）：返回
/// `(下拉显示项, 对应完整路径, 当前选中下标)`；首项固定 `$SHELL`。
fn shell_combo_items(current: &str) -> (Vec<SharedString>, Vec<String>, usize) {
    let mut items = vec![SharedString::from("$SHELL")];
    let mut paths = vec!["$SHELL".to_string()];
    if let Ok(text) = std::fs::read_to_string("/etc/shells") {
        let mut entries: Vec<(String, String)> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .filter_map(|line| {
                let name = line.rsplit('/').next().unwrap_or(line);
                (!name.is_empty()).then(|| (name.to_string(), line.to_string()))
            })
            .collect();
        // QMap 遍历按显示名排序；同一个 basename 只保留第一次出现的路径。
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries.dedup_by(|a, b| a.0 == b.0);
        for (name, path) in entries {
            items.push(SharedString::from(name));
            paths.push(path);
        }
    }
    // 配置里的 shell 不在 /etc/shells 时也保留为一项，避免下拉丢值。
    if !current.is_empty() && !paths.iter().any(|path| path == current) {
        let name = current.rsplit('/').next().unwrap_or(current).to_string();
        items.push(SharedString::from(name));
        paths.push(current.to_string());
    }
    let index = if current.is_empty() {
        0
    } else {
        paths
            .iter()
            .position(|path| path == current)
            .unwrap_or(0)
    };
    (items, paths, index)
}

struct Inputs {
    font: Entity<ComboBoxState>,
    font_size: Entity<InputState>,
    shell: Entity<ComboBoxState>,
    tab_title: Entity<InputState>,
    remote_title: Entity<InputState>,
    history: Entity<InputState>,
    opacity: Entity<SliderState>,
    /// `advanced.cursor.include_special_characters_in_double_click_selections`
    special_chars: Entity<InputState>,
    /// `advanced.debuginfod.debuginfod_urls`
    debuginfod_urls: Entity<InputState>,
    /// `advanced.window.use_on_starting`
    window_mode: Entity<ComboBoxState>,
    /// `advanced.window.quake_window_animation_duration`（档位 2..=9）
    quake: Entity<SliderState>,
    /// `advanced.cursor.cursor_shape`（buttongroup 四选一）
    cursor_shape: Entity<SegmentedControlState>,
    /// 快捷键页每一行的 KeySequenceEdit（键 = 配置名 `terminal/copy`）。
    shortcuts: BTreeMap<String, Entity<KeySequenceEditState>>,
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
    /// 当前窗口是否全屏（F11 / 原版 `switchFullscreen`）。全屏与最大化的
    /// 还原尺寸都记在 `restore_bounds`，关闭时只写还原尺寸。
    fullscreen: bool,
    /// 启动模式（原版 `m_IfUseLastSize` 的来源）：maximum/fullscreen/
    /// splitscreen 启动的窗口关闭时不写 `wininfo-config.conf`。
    mode: WindowMode,
    /// 雷神窗口（原版 `m_isQuakeWindow`）：自绘标题栏只有标签条、方角、
    /// 失焦自动隐藏、关闭时只写 quake 高度。
    quake_mode: bool,
    /// 失焦隐藏轮询用：窗口本轮是否曾经处于激活态（避免创建/恢复瞬间误隐藏）。
    quake_was_active: bool,
    /// 雷神抽屉动画的进行状态（原版 `topToBottomAnimation` /
    /// `bottomToTopAnimation`）：窗口高度在 1 与雷神高度之间线性变化。
    quake_anim: Option<QuakeAnim>,
    /// 动画结束后仍保留的内容钉住高度（窗口隐藏时保持，展开时清掉）：
    /// 收起动画的最后一帧窗口高度是 0，不钉住的话终端会被缩成 2 行、
    /// 给 shell 发一次假的 SIGWINCH。
    quake_pin_content: Option<f32>,
    /// 上一次尝试纠正的雷神窗原点：窗管把窗口摆到别处后重钉一次，
    /// 同一个错误位置只尝试一次（见 render）。
    quake_origin_fix: Option<Point<Pixels>>,
    /// 驱动 `quake_anim` 的任务；重新开始时丢弃旧任务即取消它。
    quake_anim_task: Option<Task<()>>,
    /// Windowed geometry kept while maximized, so it is what gets persisted
    /// when the user closes a maximized window.
    restore_bounds: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
    /// 正在拖动的分屏线（原版 QSplitter handle 拖拽）。
    split_drag: Option<SplitDrag>,
    menu_open: bool,
    dialog: Option<DialogKind>,
    /// 标签右键菜单 / 重命名“插入”菜单（同一时刻最多一个）。
    popup_menu: Option<PopupMenuState>,
    popup_seq: usize,
    search_open: bool,
    search_input: Entity<InputState>,
    /// 查找栏无匹配告警（原版 `PageSearchBar::setNoMatchAlert`）。
    find_alert: bool,
    /// 当前右侧插件面板；`None` = 未打开。
    plugin_panel: Option<PluginPanel>,
    /// 面板内搜索框（原版 CommonPanel 的 `m_searchEdit`，打开时清空）。
    panel_search: Entity<InputState>,
    /// 搜索结果页的返回按钮焦点（原版 `onFocusInBackButton`）。
    panel_back_focus: FocusHandle,
    /// 重命名对话框的两个格式输入（原版 TabRenameDlg 普通/远程两行）。
    rename_normal: Entity<InputState>,
    rename_remote: Entity<InputState>,
    /// 服务器添加/编辑对话框的输入实体（原版 ServerConfigOptDlg）。
    server_inputs: ServerDialogInputs,
    /// 分组添加/编辑对话框的名称输入（原版 GroupConfigOptDlg）。
    group_name_input: Entity<InputState>,
    /// 自定义命令添加/编辑对话框的输入实体（原版 CustomCommandOptDlg）。
    command_inputs: CommandDialogInputs,
    /// 自定义命令快捷键录制事件订阅（组件 update 内同步派发，defer 处理）。
    _command_shortcut_subscription: gpui_kit::Subscription,
    /// 面板列表的键盘焦点（Up/Down/Home/End/Enter/Right）。
    panel_list_focus: FocusHandle,
    inputs: Inputs,
    servers: ServerConfig,
    commands: CommandConfig,
    /// 当前是否“跟随系统”（DTK DConfig `themeType == 0` 且未选扩展主题）。
    follow_system: bool,
    /// 系统全局主题是否浅色（`org.deepin.dde.appearance/Global_Theme`）。
    system_light: bool,
    /// “主题”子菜单是否展开（标题栏菜单下标）。
    menu_submenu: Option<usize>,
    /// 标题栏菜单打开次数：元素 id 随之变化，避免上次的悬停高亮残留
    ///（QMenu 每次弹出都是新的 QAction 状态）。
    menu_seq: usize,
    /// 悬停预览中的主题；`None` = 显示已提交主题。
    preview_theme: Option<ThemeChoice>,
    /// 自定义主题编辑对话框的编辑态。
    custom_theme: Option<CustomThemeEditor>,
    /// 设置对话框内容区滚动状态（原版 QScrollArea，侧栏选中跟随偏移）。
    settings_scroll: Entity<ScrollAreaState>,
    /// 点击侧栏后的选中项：优先于按滚动偏移推导，直到用户滚动内容。
    /// 末尾分组的标题永远滚不到视口顶部，只看偏移会把点击项算成最后一项。
    settings_nav: Option<usize>,
    /// 点击侧栏刚写入的滚动偏移；观察者据此区分程序滚动与用户滚动。
    settings_nav_offset: Option<f64>,
    /// Shell 下拉项对应的可执行文件路径（下标与 `inputs.shell` 一致）。
    shell_paths: Vec<String>,
    /// 设置对话框控件的即时生效订阅（下拉/滑杆/文本提交/快捷键录制）。
    _settings_subscriptions: Vec<gpui_kit::Subscription>,
    /// 快捷键冲突提示（盖在设置对话框之上，确定后回到设置页）。
    shortcut_conflict: Option<ShortcutConflict>,
    alert_text: String,
    /// herdr 集成配置（`~/.config/gpterm/integrations.json`）。
    herdr: IntegrationSettings,
    /// 设置页展示的集成状态。
    herdr_status: IntegrationStatus,
    /// 探测到的 herdr 版本（设置页状态行显示）。
    herdr_version: Option<String>,
    /// 状态轮询任务是否在跑（防止重复起任务）。
    herdr_poll_active: bool,
    /// herdr 下载任务是否在跑（防止重复下载）。
    herdr_download_active: bool,
    /// 最近一次下载/启动失败的原因（设置页状态行展示）。
    herdr_error: Option<String>,
    _search_subscription: gpui_kit::Subscription,
    _panel_search_subscription: gpui_kit::Subscription,
}

impl MainWindow {
    pub fn new(
        cli: &Cli,
        settings: Settings,
        scheme: ColorScheme,
        initial: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_with_tabs(cli, settings, scheme, Vec::new(), initial, window, cx)
    }

    /// 新建窗口；`initial` 表示这是进程启动的第一个窗口（只有它恢复现场、
    /// 挂载集成）；`initial_tabs` 非空时接管这些标签（标签拖出成新窗口，
    /// 原版 `MainWindow` + `addTabWithTermPage` 复用同一个 `TermWidgetPage`）。
    fn new_with_tabs(
        cli: &Cli,
        mut settings: Settings,
        scheme: ColorScheme,
        initial_tabs: Vec<TabState>,
        initial: bool,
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
        // 原版 shell 下拉读 /etc/shells：显示 basename、保存完整路径；
        // 首项固定 `$SHELL`（`Settings::shellPath` 遇到它再取环境变量）。
        let (shell_items, shell_paths, shell_index) = shell_combo_items(&settings.shell);
        let window_mode_items: Vec<SharedString> = settings_ui::WINDOW_MODE_ITEMS
            .iter()
            .map(|(_, label)| SharedString::from(crate::i18n::tr(*label)))
            .collect();
        let window_mode_index = settings_ui::WINDOW_MODE_ITEMS
            .iter()
            .position(|(key, _)| *key == settings.window_use_on_starting)
            .unwrap_or(0);
        let cursor_shape_index = settings.cursor_shape.clamp(0, 3) as usize;
        let quake_value = settings.quake_animation_duration.clamp(2, 9) as f32;
        // 快捷键页每行一个 KeySequenceEdit；未绑定（shortcut_null）保持提示态。
        let shortcut_inputs: BTreeMap<String, Entity<KeySequenceEditState>> =
            settings_ui::shortcut_keys()
                .into_iter()
                .map(|key| {
                    let name = shortcuts::config_name(key);
                    let value = settings.shortcut(&name).to_string();
                    let state = cx.new(|cx| {
                        let mut state =
                            KeySequenceEditState::new(window, cx).with_hint(crate::t!("输入新快捷键"));
                        if !shortcuts::is_disabled(&value) {
                            state.set_sequence(&value);
                        }
                        state
                    });
                    (name, state)
                })
                .collect();
        let inputs = Inputs {
            font: cx.new(|cx| {
                let mut state = ComboBoxState::with_items(font_items, cx);
                state.model_mut().select(font_index);
                state
            }),
            font_size: make_input(&settings.font_size.to_string(), crate::t!("字号"), window, cx),
            shell: cx.new(|cx| {
                let mut state = ComboBoxState::with_items(shell_items, cx);
                state.model_mut().select(shell_index);
                state
            }),
            tab_title: make_input(&settings.tab_title_format, "%w", window, cx),
            remote_title: make_input(&settings.remote_tab_title_format, "%U%h", window, cx),
            history: make_input(&settings.history_size.to_string(), "5000", window, cx),
            opacity: cx.new(|cx| {
                let mut state = SliderState::new().min(20.0).max(100.0).step(1.0);
                state.set_value(opacity_value, window, cx);
                state
            }),
            special_chars: make_input(
                &settings.special_characters,
                ":@-./_~",
                window,
                cx,
            ),
            debuginfod_urls: make_input(
                &settings.debuginfod_urls,
                "https://debuginfod.deepin.com",
                window,
                cx,
            ),
            window_mode: cx.new(|cx| {
                let mut state = ComboBoxState::with_items(window_mode_items, cx);
                state.model_mut().select(window_mode_index);
                state
            }),
            quake: cx.new(|cx| {
                let mut state = SliderState::new().min(2.0).max(9.0).step(1.0);
                state.set_value(quake_value, window, cx);
                state
            }),
            cursor_shape: cx.new(|cx| {
                let labels: Vec<SharedString> = settings_ui::CURSOR_SHAPE_GLYPHS
                    .iter()
                    .map(|glyph| SharedString::from(*glyph))
                    .collect();
                let mut state = SegmentedControlState::new(labels, cx);
                state.model_mut().set_selected(cursor_shape_index);
                state
            }),
            shortcuts: shortcut_inputs,
        };
        // 设置对话框即时生效（原版 DSettingsDialog 没有确定/取消，改动立刻写回）：
        // 下拉在选中变化时观察、滑杆订阅事件、文本在 Enter 提交（关闭对话框时
        // 统一 flush 一次，等价原版 lineedit 的 editingFinished）。
        let mut settings_subscriptions = Vec::new();
        settings_subscriptions.push(cx.observe(&inputs.font, |this, state, cx| {
            let selected = state.read(cx).model().selected_text().to_string();
            if !selected.trim().is_empty() && selected != this.settings.font {
                this.settings.font = selected;
                this.apply_settings_live(cx);
            }
        }));
        let shell_combo = inputs.shell.clone();
        settings_subscriptions.push(cx.observe(&shell_combo, |this, state, cx| {
            let index = state.read(cx).model().selected_index();
            let Some(path) = this.shell_paths.get(index).cloned() else {
                return;
            };
            if path != this.settings.shell {
                this.settings.shell = path;
                this.apply_settings_live(cx);
            }
        }));
        settings_subscriptions.push(cx.observe(&inputs.window_mode, |this, state, cx| {
            let index = state.read(cx).model().selected_index();
            let Some((key, _)) = settings_ui::WINDOW_MODE_ITEMS.get(index) else {
                return;
            };
            if *key != this.settings.window_use_on_starting {
                this.settings.window_use_on_starting = (*key).to_string();
                this.apply_settings_live(cx);
            }
        }));
        settings_subscriptions.push(cx.observe(&inputs.cursor_shape, |this, state, cx| {
            if let Some(index) = state.read(cx).model().selected() {
                let shape = index as i32;
                if shape != this.settings.cursor_shape {
                    this.settings.cursor_shape = shape;
                    this.apply_settings_live(cx);
                }
            }
        }));
        // dtk-gpui 的 Slider 直接改 SliderState 不发 SliderEvent，这里用
        // observe 读最新值（拖动每一步都会 notify）。
        settings_subscriptions.push(cx.observe(&inputs.opacity, |this, state, cx| {
            let SliderValue::Single(value) = state.read(cx).value() else {
                return;
            };
            let opacity = value.round() as i32;
            if opacity != this.settings.opacity {
                this.settings.opacity = opacity.clamp(20, 100);
                this.apply_settings_live(cx);
            }
        }));
        settings_subscriptions.push(cx.observe(&inputs.quake, |this, state, cx| {
            let SliderValue::Single(value) = state.read(cx).value() else {
                return;
            };
            let duration = value.round() as i32;
            if duration != this.settings.quake_animation_duration {
                this.settings.quake_animation_duration = duration.clamp(2, 9);
                this.apply_settings_live(cx);
            }
        }));
        for (input, field) in [
            (&inputs.font_size, SettingsTextField::FontSize),
            (&inputs.tab_title, SettingsTextField::TabTitle),
            (&inputs.remote_title, SettingsTextField::RemoteTitle),
            (&inputs.history, SettingsTextField::History),
            (&inputs.special_chars, SettingsTextField::SpecialCharacters),
            (&inputs.debuginfod_urls, SettingsTextField::DebuginfodUrls),
        ] {
            let input = input.clone();
            settings_subscriptions.push(cx.subscribe(
                &input,
                move |this, _, event: &InputEvent, cx| {
                    // 原版 QLineEdit 在 editingFinished（回车/失焦）时写回。
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.commit_settings_text_field(field, cx);
                    }
                },
            ));
        }
        // 快捷键录制：KeySequenceEdit 只捕获键序列，校验/写回/冲突提示都在
        // 窗口侧完成。事件在组件自己的 update 里同步派发，回调里读写同一实体
        // 会 double-lease，因此统一 defer 到下一帧。
        for (name, state) in &inputs.shortcuts {
            let name = name.clone();
            let emitter = state.clone();
            let weak = cx.weak_entity();
            settings_subscriptions.push(cx.subscribe(
                state,
                move |_this, _state, _event: &KeySequenceEvent, cx| {
                    let name = name.clone();
                    let emitter = emitter.clone();
                    let weak = weak.clone();
                    cx.defer(move |cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.apply_shortcut_edit(&name, &emitter, cx);
                        });
                    });
                },
            ));
        }
        let settings_scroll = cx.new(|_| ScrollAreaState::default());
        let scroll_observer = settings_scroll.clone();
        settings_subscriptions.push(cx.observe(&scroll_observer, |this, state, cx| {
            // 内容滚动后侧栏高亮要跟着变（原版 content.scrollToGroup 联动）。
            // 点击侧栏自己写入的偏移不算：否则靠后的分组（其标题永远滚不到
            // 顶部）会被“滚到底高亮最后一项”的规则抢走选中态。
            if this.settings_nav_offset != Some(state.read(cx).offset) {
                this.settings_nav = None;
            }
            this.settings_nav_offset = None;
            cx.notify();
        }));

        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder(crate::t!("搜索")));
        let panel_search = cx.new(|cx| InputState::new(window, cx).placeholder(crate::t!("搜索")));
        let panel_back_focus = cx.focus_handle();
        let rename_normal = cx.new(|cx| InputState::new(window, cx).placeholder("%n:%d"));
        let rename_remote = cx.new(|cx| InputState::new(window, cx).placeholder("%U%h"));
        // 原版 ServerConfigOptDlg 的字段实体：对话框反复打开时只重置值/选中项。
        let server_inputs = ServerDialogInputs {
            name: make_input("", crate::t!("必填"), window, cx),
            address: make_input("", crate::t!("必填"), window, cx),
            port: make_input("22", "", window, cx),
            user: make_input("", crate::t!("必填"), window, cx),
            password: make_input("", "", window, cx),
            password_echo: Rc::new(Cell::new(EchoMode::Password)),
            private_key: make_input("", "", window, cx),
            group: cx.new(|cx| EditableComboBoxState::new(window, cx, crate::t!("无分组"))),
            path: make_input("", "", window, cx),
            command: make_input("", "", window, cx),
            encoding: encoding_combo(cx),
            // 原版 getBackSpaceKey / getDeleteKey 的项顺序。
            backspace: key_combo(plugins::BACKSPACE_KEYS, cx),
            delete: key_combo(plugins::DELETE_KEYS, cx),
        };
        let group_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(crate::t!("组名称（必填）")));
        // 原版 CustomCommandOptDlg：名称/命令两个 DLineEdit + DKeySequenceEdit。
        let command_inputs = CommandDialogInputs {
            name: make_input("", crate::t!("必填"), window, cx),
            command: make_input("", crate::t!("必填"), window, cx),
            shortcut: cx.new(|cx| {
                KeySequenceEditState::new(window, cx)
                    .with_hint(crate::t!("输入新快捷键"))
                    .with_alignment_left()
            }),
        };
        // 快捷键录制事件在组件自身 update 里同步派发：defer 到下一帧再
        // 校验/还原，避免读写同一实体触发 double-lease（T20 设置页同策略）。
        let command_shortcut_subscription = {
            let emitter = command_inputs.shortcut.clone();
            let weak = cx.weak_entity();
            cx.subscribe(
                &command_inputs.shortcut,
                move |_this, _state, _event: &KeySequenceEvent, cx| {
                    let emitter = emitter.clone();
                    let weak = weak.clone();
                    cx.defer(move |cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.apply_command_shortcut(&emitter, cx);
                        });
                    });
                },
            )
        };
        let panel_list_focus = cx.focus_handle();
        let search = search_input.clone();
        // 注意：订阅回调的第一个参数就是 MainWindow 的可变借用。
        // 这里不能再 `weak.update(...)` 原地更新自己，否则 GPUI 会报
        // “cannot update MainWindow while it is already being updated”。
        //
        // 原版 PageSearchBar 不实时搜索：输入只清告警（空串同时清选区），
        // Enter / Shift+Enter（以及上/下按钮）才触发 QTermWidget::search。
        let search_subscription = cx.subscribe(&search_input, move |this, _, event: &InputEvent, cx| {
            match event {
                InputEvent::Change => {
                    this.find_alert = false;
                    let query = search.read(cx).value().to_string();
                    if query.is_empty() {
                        // 原版 handleUpdateSearchKeyword：关键词清空时只清选区。
                        if let Some(term) = this.active_terminal() {
                            term.update(cx, |term, cx| {
                                term.set_search(String::new(), plugins::FIND_CASE_SENSITIVE, cx)
                            });
                        }
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { shift, .. } => {
                    this.run_find(*shift, cx);
                }
                _ => {}
            }
        });
        // 面板搜索框：只有 Enter 才进入搜索结果页（原版 DSearchEdit::returnPressed）。
        let panel_input = panel_search.clone();
        let panel_search_subscription =
            cx.subscribe(&panel_search, move |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    let filter = panel_input.read(cx).value().to_string();
                    if !filter.is_empty() {
                        this.open_panel_search(filter, cx);
                    }
                }
            });

        // 原版把内置主题存进 expand_theme、Light/Dark 存进 theme，
        // 菜单勾选以 expand_theme 优先；“跟随系统”与系统浅/深由 DTK
        // DConfig 给出（`checkThemeItem` 读 paletteType）。
        let startup = theme::startup_theme(&settings.theme, &settings.expand_theme);
        // 原版 `initWindowAttribute` 与窗口构建（`main.rs`）使用同一套解析：
        // 命令行 `-m` 优先，其次 `advanced.window.use_on_starting`。
        // 雷神窗口忽略启动模式（QuakeWindow::initWindowAttribute 自己算几何）。
        let quake_mode = cli.quake_mode;
        let mode = if quake_mode {
            WindowMode::Normal
        } else {
            WindowMode::resolve(cli.window_mode.as_deref(), &settings.window_use_on_starting)
        };
        let mut this = Self {
            settings,
            scheme,
            tabs: Vec::new(),
            active_tab: 0,
            tab_state,
            next_pane_id: 1,
            menu_contexts: std::collections::HashMap::new(),
            window_handle: window.window_handle(),
            // 启动即最大化/全屏时，先把逻辑状态置位，标题栏按钮与关闭过滤
            // 不必等窗管事件回填（X11 上 `is_maximized()` 是异步的）。
            maximized: mode == WindowMode::Maximum,
            fullscreen: mode == WindowMode::Fullscreen,
            mode,
            quake_mode,
            quake_was_active: false,
            quake_anim: None,
            quake_anim_task: None,
            quake_pin_content: None,
            quake_origin_fix: None,
            restore_bounds: None,
            split_drag: None,
            menu_open: false,
            dialog: None,
            popup_menu: None,
            popup_seq: 0,
            search_open: false,
            search_input,
            find_alert: false,
            plugin_panel: None,
            panel_search,
            panel_back_focus,
            rename_normal,
            rename_remote,
            server_inputs,
            group_name_input,
            command_inputs,
            _command_shortcut_subscription: command_shortcut_subscription,
            panel_list_focus,
            inputs,
            servers: ServerConfig::load(),
            commands: CommandConfig::load(),
            follow_system: startup.follow_system,
            system_light: startup.system_light,
            menu_submenu: None,
            menu_seq: 0,
            preview_theme: None,
            custom_theme: None,
            settings_scroll,
            settings_nav: None,
            settings_nav_offset: None,
            shell_paths,
            _settings_subscriptions: settings_subscriptions,
            shortcut_conflict: None,
            alert_text: String::new(),
            herdr: IntegrationSettings::load(),
            herdr_status: IntegrationStatus::Disabled,
            herdr_version: None,
            herdr_poll_active: false,
            herdr_download_active: false,
            herdr_error: None,
            _search_subscription: search_subscription,
            _panel_search_subscription: panel_search_subscription,
        };
        // 原版只有窗口首标签继承 CLI 的 TermProperties（含 KeepOpen 与 -C 脚本），
        // 之后新建的标签/分屏一律用默认属性（自动关闭）。
        let launch = LaunchOptions {
            command: cli.command.clone(),
            workdir: cli.workdir.clone(),
            // 原版命令行没有 -t/--title；标题只由标题格式与 shell 标题决定。
            title: None,
            script: cli.script.clone(),
            exit_policy: ExitPolicy::new(cli.keep_open),
            restart_on_exit: false,
            remote: false,
        };
        if initial_tabs.is_empty() {
            // 首次启动且命令行没有指定目录/命令时，恢复上次退出的现场；
            // 没有现场（首次运行、文件损坏）就开一个默认标签。
            let restore = initial
                && this.settings.restore_session
                && !cli.workdir_explicit
                && cli.command.is_none()
                && cli.script.is_none()
                && !cli.keep_open;
            let restored = restore && this.restore_saved_session(window, cx);
            if restored {
                this.focus_active_terminal(window, cx);
            } else {
                this.new_tab_with(launch, window, cx);
            }
        } else {
            this.adopt_tabs(initial_tabs, cx);
            // 原版 `createWindowFromTermPage` 创建窗口后 `show()`：Qt 会把焦点
            // 交给当前终端页；接管的终端实体不会重新构造，这里显式交还。
            this.focus_active_terminal(window, cx);
        }
        // 集成只在首个普通窗口挂载（D4），且由配置开关决定（默认关）。
        if initial && this.herdr.enabled {
            this.enable_herdr(window, cx);
        }
        // 原版 `initWindowAttribute`：maximum 走
        // `setWindowState(WindowMaximized)`，fullscreen 走 `switchFullscreen(true)`。
        // 这里必须等窗口映射后再发客户端消息（GPUI 在 `Window::new` 末尾
        // MapWindow；创建时 `WindowBounds::Maximized` 的消息会被窗管丢弃）。
        match this.mode {
            WindowMode::Maximum => window.zoom_window(),
            // 全屏会触发窗口尺寸重算；在构造过程（root 尚未替换）里同步
            // 切换会让 GPUI 在绘制前访问空的根节点，推迟到本次更新结束。
            WindowMode::Fullscreen => {
                window.defer(cx, |window, _| window.toggle_fullscreen());
            }
            _ => {}
        }
        // 窗管发起的关闭（`WM_DELETE_WINDOW` / Alt+F4 / 任务栏）也要像 Qt
        // `closeEvent` 一样持久化几何；自绘标题栏的关闭按钮走 on_close。
        let close_weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            // 原版 onMainwindowClosed：怕的是关闭的窗口已在退出流程里，
            // 只要还有其它窗口（含隐藏雷神窗）就不退出进程。
            let last_window = cx.windows().len() <= 1;
            let _ = close_weak.update(cx, |this, cx| {
                this.save_window_state(window, cx);
                if last_window {
                    // 进程即将退出：把标签/分屏/目录现场落盘，下次启动恢复。
                    this.save_session(cx);
                }
                if this.quake_mode {
                    // 原版析构时 WindowsManager 把 m_quakeWindow 置空。
                    cx.global_mut::<crate::quake::QuakeState>().handle = None;
                    cx.global_mut::<crate::quake::QuakeState>().hidden = false;
                }
            });
            if last_window {
                cx.defer(|cx| cx.quit());
            }
            true
        });
        if this.quake_mode {
            this.spawn_quake_auto_hide(window, cx);
        }
        this
    }

    /// 原版 `QuakeWindow::onAppFocusChangeForQuake`：开启
    /// `advanced.window.auto_hide_raytheon_window` 时，窗口从激活变成失活后
    /// 自动隐藏。GPUI 没有窗口级激活回调，这里用 250ms 轮询（商品机开销可忽略）。
    fn spawn_quake_auto_hide(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let Ok(()) = this.update_in(cx, |this, window, cx| {
                    if !this.quake_mode {
                        return;
                    }
                    let active = window.is_window_active();
                    let visible = window.is_visible();
                    if active {
                        this.quake_was_active = true;
                    } else if this.quake_was_active
                        && visible
                        && this.settings.window_auto_hide_raytheon
                    {
                        this.hide_quake(window, cx);
                        this.quake_was_active = false;
                    } else if !visible {
                        this.quake_was_active = false;
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
    }

    fn hide_quake(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::quake::save_height(window);
        cx.global_mut::<crate::quake::QuakeState>().hidden = true;
        // 原版 hideQuakeWindow：先播收起动画，动画结束才隐藏窗口。
        self.start_quake_hide(window, cx);
    }

    /// 展开雷神抽屉（原版 `topToBottomAnimation`）：高度从 1 长到雷神高度。
    pub fn start_quake_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (bounds, _) = crate::quake::geometry(cx);
        let target = bounds.size.height.as_f32().max(1.0);
        self.begin_quake_animation(window, cx, 1.0, target, target, false);
    }

    /// 收起雷神抽屉（原版 `bottomToTopAnimation`）：高度缩到 0 后隐藏窗口。
    pub fn start_quake_hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = window.bounds().size.height.as_f32();
        self.begin_quake_animation(window, cx, current, 0.0, current, true);
    }

    fn begin_quake_animation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        from: f32,
        to: f32,
        pin_height: f32,
        hide_when_done: bool,
    ) {
        let bounds = window.bounds();
        let tab_height = dtk_gpui::widgets::titlebar_height_for(cx.dtk_theme().size_mode());
        // 动画期间窗管最小高度要放宽（原版 `setMinimumHeight(0)`），否则窗口
        // 从 1px 长高或缩回 1px 都会被 WM_NORMAL_HINTS 挡住。
        crate::quake::set_animation_size_hints(window, cx, true);
        window.resize(gpui_kit::size(bounds.size.width, px(from)));
        self.quake_pin_content = None;
        self.quake_anim = Some(QuakeAnim {
            started: Instant::now(),
            from,
            to,
            duration: crate::quake::animation_duration(
                self.settings.quake_animation_duration.max(0) as u32,
                cx,
                from.max(to),
            ),
            hide_when_done,
            pin_content: (pin_height - tab_height as f32).max(1.0),
        });
        // 窗口高低的插值不能放在 render 里（gpui 的窗口方法只能在本帧的
        // layout/prepaint/paint 阶段调用），用一个 16ms 步进的动画任务推进。
        // 重新赋值会丢弃旧任务（Task 丢弃即取消），避免两次动画叠加。
        self.quake_anim_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let Ok(done) =
                    this.update_in(cx, |this, window, cx| this.step_quake_animation(window, cx))
                else {
                    break;
                };
                if done {
                    break;
                }
            }
        }));
    }

    /// 推进一帧抽屉动画：按已过时间线性插值窗口高度（原版 QPropertyAnimation
    /// 用 Linear 缓动），结束后恢复正常尺寸提示，收起动画则隐藏窗口。
    /// 返回动画是否已经结束。
    fn step_quake_animation(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(anim) = self.quake_anim.as_ref() else {
            return true;
        };
        let progress = (anim.started.elapsed().as_secs_f32()
            / anim.duration.as_secs_f32().max(f32::EPSILON))
        .min(1.0);
        let height = anim.from + (anim.to - anim.from) * progress;
        let width = window.bounds().size.width;
        window.resize(gpui_kit::size(width, px(height)));
        if progress < 1.0 {
            // 每帧重写一次放宽后的提示：映射后的 apply_height_limit 可能把
            // 最小高度写回 185，下一帧再被它挡住动画就断了。
            crate::quake::set_animation_size_hints(window, cx, true);
            return false;
        }
        let anim = self.quake_anim.take().expect("checked above");
        crate::quake::set_animation_size_hints(window, cx, false);
        if anim.hide_when_done {
            // 保持钉住到下次展开：最小化前后可能还有一帧窗口高度是 0。
            self.quake_pin_content = Some(anim.pin_content);
            window.minimize_window();
            // 隐藏后恢复完整高度：退出时保存的雷神高度才是正常值。
            let (bounds, _) = crate::quake::geometry(cx);
            window.resize(gpui_kit::size(width, bounds.size.height));
        }
        cx.notify();
        true
    }

    /// 接管从其他窗口拖出的标签：终端实体本身可跨窗口复用（GPUI 实体是
    /// 应用级的），但动作/退出回调与右键菜单上下文要改指本窗口。
    fn adopt_tabs(&mut self, tabs: Vec<TabState>, cx: &mut Context<Self>) {
        let mut pane_terminals = Vec::new();
        let mut next_pane_id = 1;
        for tab in &tabs {
            let mut terminals = Vec::new();
            tab.root.collect_terminals(&mut terminals);
            for terminal in terminals {
                let pane_id = terminal.read(cx).pane_id;
                next_pane_id = next_pane_id.max(pane_id + 1);
                pane_terminals.push((pane_id, terminal));
            }
        }
        self.tabs = tabs;
        self.active_tab = 0;
        self.next_pane_id = next_pane_id;
        for (pane_id, terminal) in pane_terminals {
            self.menu_contexts
                .insert(pane_id, terminal.read(cx).menu_context_handle());
            self.bind_terminal_handlers(&terminal, cx);
        }
        self.sync_tab_state(cx);
    }

    /// 接管拖入的单个标签（跨窗口合并，原版 `insertFromMimeData`）：
    /// 保留终端实体/分屏树，只把窗口侧回调改指本窗口，插到 `index` 并选中。
    fn adopt_tab_at(&mut self, tab: TabState, index: usize, cx: &mut Context<Self>) {
        let mut terminals = Vec::new();
        tab.root.collect_terminals(&mut terminals);
        for terminal in terminals {
            let pane_id = terminal.read(cx).pane_id;
            self.next_pane_id = self.next_pane_id.max(pane_id + 1);
            self.menu_contexts
                .insert(pane_id, terminal.read(cx).menu_context_handle());
            self.bind_terminal_handlers(&terminal, cx);
        }
        let index = index.min(self.tabs.len());
        self.tabs.insert(index, tab);
        self.active_tab = index;
        self.sync_tab_state(cx);
        self.focus_active_terminal_deferred(cx);
        cx.notify();
    }

    /// 绑定终端的窗口侧回调（动作/退出）。动作统一推迟到本次更新结束之后
    /// 再执行：键盘/焦点路径是在 Terminal 自己的 update 里同步派发的，而
    /// 窗口侧处理分屏/关闭/焦点时会读取或更新同一个终端实体，直接在借用
    /// 内执行会触发 gpui 的 double-lease panic（与右键菜单动作同一原因）。
    fn bind_terminal_handlers(&self, terminal: &Entity<Terminal>, cx: &mut Context<Self>) {
        let weak: WeakEntity<Self> = cx.weak_entity();
        let exit_weak = weak.clone();
        terminal.update(cx, |term, _| {
            term.set_action_handler(Rc::new(move |action, window, cx| {
                let weak = weak.clone();
                window.defer(cx, move |window, cx| {
                    let _ = weak
                        .update(cx, |this, cx| this.handle_terminal_action(action, window, cx));
                });
            }));
            // 进程退出后的自动关闭：原版 finished → onTermClosed → closeSplit。
            term.set_exit_handler(Rc::new(move |pane_id, exit_code, cx| {
                let _ = exit_weak.update(cx, |this, cx| {
                    this.handle_child_exit(pane_id, exit_code, cx)
                });
            }));
        });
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
        self.bind_terminal_handlers(&terminal, cx);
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
            plugin: None,
        };
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.sync_tab_state(cx);
        cx.notify();
    }

    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 原版 beginAddTab：showPlugin(PLUGIN_TYPE_NONE)。
        self.hide_plugin(false, window, cx);
        self.new_tab_with(LaunchOptions::default(), window, cx);
    }

    /// 读取上次退出时的现场并重建标签/分屏；没有可恢复内容时返回 false。
    /// 每个窗格按保存的目录开一个 shell，目录不可用则退回 `$HOME`。
    fn restore_saved_session(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(saved_session) = session::Session::load() else {
            return false;
        };
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        let mut tabs = Vec::with_capacity(saved_session.tabs.len());
        for saved in &saved_session.tabs {
            let root = restore_layout(&saved.layout, &mut |cwd| {
                let launch = LaunchOptions {
                    workdir: Some(session::usable_cwd(cwd, &home)),
                    ..LaunchOptions::default()
                };
                let terminal = self.create_terminal(launch, window, cx);
                (terminal.read(cx).pane_id, terminal)
            });
            tabs.push(TabState {
                title: root.active_terminal().read(cx).display_title(),
                root,
                plugin: None,
            });
        }
        if tabs.is_empty() {
            return false;
        }
        self.tabs = tabs;
        self.active_tab = saved_session.active_tab.min(self.tabs.len() - 1);
        self.sync_tab_state(cx);
        true
    }

    /// 记录现场：标签顺序、选中项、分屏结构与每个窗格的当前目录。
    /// 插件标签（herdr）不属于用户现场，跳过；雷神窗口不参与。
    fn save_session(&self, cx: &App) {
        if self.quake_mode {
            return;
        }
        let mut tabs = Vec::new();
        let mut active_tab = 0;
        for (index, tab) in self.tabs.iter().enumerate() {
            if tab.plugin.is_some() {
                continue;
            }
            if index == self.active_tab {
                active_tab = tabs.len();
            }
            tabs.push(session::TabSession {
                layout: capture_layout(&tab.root, &mut |terminal| {
                    terminal.read(cx).working_directory()
                }),
            });
        }
        session::Session { active_tab, tabs }.save();
    }

    /// 最后一个窗口关闭时（进程即将退出）才写现场：多窗口下不会把先关掉的
    /// 窗口状态覆盖成半截会话。
    fn save_session_if_last_window(&self, cx: &App) {
        if cx.windows().len() <= 1 {
            self.save_session(cx);
        }
    }

    /// herdr 集成标签在标签列表中的下标。
    fn herdr_tab_index(&self) -> Option<usize> {
        self.tabs.iter().position(|tab| {
            tab.plugin
                .as_ref()
                .is_some_and(|plugin| plugin.plugin_id == HERDR_PLUGIN_ID)
        })
    }

    /// 启用集成：创建不可关闭的 herdr 标签（已存在则只刷新状态）。
    fn enable_herdr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.herdr_tab_index().is_some() {
            self.herdr_status = IntegrationStatus::Running;
            return;
        }
        let Some(herdr) = herdr_binary() else {
            // 未安装：后台从上游 Release 下载，装好后自动建标签。
            self.herdr_status = IntegrationStatus::Downloading;
            self.spawn_herdr_download(cx);
            return;
        };
        self.herdr_error = None;
        self.herdr_version = herdr_version(&herdr);
        let launch = LaunchOptions {
            command: Some(vec![herdr.display().to_string()]),
            // 与 `-e` 一致：退出后终端保留；插件标签按键重启而不是关闭。
            exit_policy: ExitPolicy::new(true),
            restart_on_exit: true,
            ..LaunchOptions::default()
        };
        let terminal = self.create_terminal(launch.clone(), window, cx);
        let pane_id = terminal.read(cx).pane_id;
        // 固定标签：herdr 永远在 0 位（应用图标右侧），不随新建标签后移。
        let had_tabs = !self.tabs.is_empty();
        self.tabs.insert(
            0,
            TabState {
                title: "herdr".to_string(),
                root: SplitNode::pane(pane_id, terminal),
                plugin: Some(PluginTab {
                    plugin_id: HERDR_PLUGIN_ID.to_string(),
                    launch,
                    restart_on_exit: self.herdr.restart_on_exit,
                    policy: RestartPolicy::default(),
                }),
            },
        );
        if had_tabs {
            // 当前页索引右移，保持用户原来看到的标签不变。
            self.active_tab += 1;
        }
        // D3：不抢当前焦点（只是插到 0 位，选中项仍指向原标签）。
        self.herdr_status = IntegrationStatus::Running;
        self.sync_tab_state(cx);
        self.spawn_herdr_status_poll(cx);
        cx.notify();
    }

    /// 停用集成：关闭 herdr 标签（它本身不可关闭，这里是唯一的移除入口）。
    fn disable_herdr(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.herdr_tab_index() {
            let mut terminals = Vec::new();
            self.tabs[index].root.collect_terminals(&mut terminals);
            for terminal in terminals {
                terminal.update(cx, |term, _| term.kill());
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
        self.herdr_status = IntegrationStatus::Disabled;
    }

    /// 设置页开关：写配置并立即生效。
    fn set_herdr_enabled(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.herdr.enabled == enabled {
            return;
        }
        self.herdr.enabled = enabled;
        if let Err(error) = self.herdr.save() {
            log::warn!("herdr: 保存集成配置失败: {error}");
        }
        if enabled {
            self.enable_herdr(window, cx);
        } else {
            self.disable_herdr(cx);
        }
    }

    /// 周期刷新 herdr 标签标题（agent 数 / blocked 摘要）。
    /// 集成关闭或标签消失后任务自行退出。
    fn spawn_herdr_status_poll(&mut self, cx: &mut Context<Self>) {
        if self.herdr_poll_active {
            return;
        }
        self.herdr_poll_active = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(5))
                    .await;
                let keep = this
                    .update(cx, |this, _| {
                        this.herdr.enabled
                            && this.herdr.show_agent_status
                            && this.herdr_tab_index().is_some()
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
                // 子进程调用放后台线程，避免阻塞 UI。
                let summary = cx.background_spawn(async { herdr_agent_summary() }).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(summary) = summary {
                        this.apply_herdr_summary(summary, cx);
                    }
                });
            }
            let _ = this.update(cx, |this, _| this.herdr_poll_active = false);
        })
        .detach();
    }

    /// 把 agent 摘要写进 herdr 标签标题。
    fn apply_herdr_summary(&mut self, summary: AgentSummary, cx: &mut Context<Self>) {
        let Some(index) = self.herdr_tab_index() else {
            return;
        };
        let state = if self.herdr_status == IntegrationStatus::Stopped {
            State::Stopped
        } else {
            State::Running
        };
        self.tabs[index].title = format_title(summary, state, self.herdr.show_agent_status);
        self.sync_tab_state(cx);
        cx.notify();
    }

    /// herdr 缺失时的自动下载（后台任务；完成后自动建标签）。
    fn spawn_herdr_download(&mut self, cx: &mut Context<Self>) {
        if self.herdr_download_active {
            return;
        }
        self.herdr_download_active = true;
        let handle = self.window_handle;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async { herdr_download_sync() })
                .await;
            let _ = this.update(cx, |this, _| {
                this.herdr_download_active = false;
            });
            match result {
                Ok(version) => {
                    let _ = cx.update_window(handle, move |view, window, cx| {
                        let Ok(main) = view.downcast::<MainWindow>() else {
                            return;
                        };
                        let _ = main.update(cx, |this, cx| {
                            this.herdr_version = Some(version);
                            if this.herdr.enabled {
                                this.enable_herdr(window, cx);
                            }
                        });
                    });
                }
                Err(error) => {
                    log::warn!("herdr: 自动下载失败: {error}");
                    let _ = this.update(cx, |this, _| {
                        this.herdr_status = IntegrationStatus::Missing;
                        this.herdr_error = Some(error);
                    });
                }
            }
        })
        .detach();
    }

    /// 分屏（原版 `TermWidgetPage::split` + `slotShortcut*Split`）：
    /// - 终端总数达到 `MAXWIDGETCOUNT` 时静默忽略（原版 `isCountEnable`）；
    /// - 第 1 层两种方向都可分；第 2 层只能分与父分割器垂直的方向
    ///   （原版 `getTermLayer` + 父 splitter 方向限制），保证最多 2×2；
    /// - 新终端继承当前工作目录，创建后成为当前工作区并获得焦点；
    /// - 分屏线 1px，颜色取 DTK Highlight（原版 `setSplitStyle`）。
    fn split_active(&mut self, vertical: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            self.new_tab(window, cx);
            return;
        }
        // 插件标签不支持分屏：herdr 自身就是多路复用器，且重启策略按单 pane 设计。
        if !self.tabs[self.active_tab].is_closable() {
            return;
        }
        let total: usize = self.tabs.iter().map(|tab| tab.root.pane_count()).sum();
        if total >= MAX_TERMINAL_COUNT {
            return;
        }
        let tab = &self.tabs[self.active_tab];
        let active = tab.active_terminal();
        let pane_id = active.read(cx).pane_id;
        let allowed = split_allowed(tab.root.pane_layout(pane_id), vertical);
        if !allowed {
            return;
        }
        let workdir = active.read(cx).working_directory();
        let launch = LaunchOptions {
            workdir: Some(workdir),
            ..LaunchOptions::default()
        };
        let terminal = self.create_terminal(launch, window, cx);
        let new_pane = terminal.read(cx).pane_id;
        let tab = &mut self.tabs[self.active_tab];
        tab.root
            .split_active(vertical, SplitNode::pane(new_pane, terminal.clone()));
        self.sync_tab_state(cx);
        self.refresh_titles(cx);
        cx.focus_view(&terminal, window);
        cx.notify();
    }

    /// “关闭工作区”（原版 `closeSplit`）：页内还有分屏时只关当前分屏
    /// （有前台进程先确认）；只剩一个终端时等价于关闭标签页（由标签页的
    /// 关闭流程统一确认运行进程数）。
    fn request_close_pane(&mut self, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        let tab_index = self.active_tab;
        let tab = &self.tabs[tab_index];
        let pane_id = tab.active_terminal().read(cx).pane_id;
        if tab.root.is_pane() {
            self.request_close_tab(tab_index, cx);
            return;
        }
        let running = tab.active_terminal().read(cx).has_running_process();
        if running {
            self.dialog = Some(DialogKind::ConfirmClose {
                kind: CloseKind::Pane,
                count: 1,
                tab: tab_index,
                pane: Some(pane_id),
            });
            cx.notify();
            return;
        }
        self.close_pane(tab_index, pane_id, cx);
    }

    /// 关闭页内一个分屏：终止终端并收缩分屏树；焦点交给兄弟子树的第一个
    /// 终端（由 `SplitNode::remove_pane` 重置活动路径）。
    fn close_pane(&mut self, tab_index: usize, pane_id: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(tab_index) else {
            return;
        };
        let Some(terminal) = tab.root.terminal_for(pane_id).cloned() else {
            return;
        };
        terminal.update(cx, |term, _| term.kill());
        self.tabs[tab_index].root.remove_pane(pane_id);
        self.sync_tab_state(cx);
        self.refresh_titles(cx);
        self.focus_active_terminal_deferred(cx);
        cx.notify();
    }

    /// “关闭其他工作区”（原版 `closeOtherTerminal`）：先按其他分屏里
    /// 前台进程数提示一次，确认后全部关闭并回到当前分屏。
    fn request_close_other_panes(&mut self, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        let tab_index = self.active_tab;
        let tab = &self.tabs[tab_index];
        let keep = tab.active_terminal().read(cx).pane_id;
        let mut terminals = Vec::new();
        tab.root.collect_terminals(&mut terminals);
        let running = terminals
            .iter()
            .filter(|terminal| {
                let term = terminal.read(cx);
                term.pane_id != keep && term.has_running_process()
            })
            .count();
        if running > 0 {
            self.dialog = Some(DialogKind::ConfirmClose {
                kind: CloseKind::OtherPanes,
                count: running,
                tab: tab_index,
                pane: Some(keep),
            });
            cx.notify();
            return;
        }
        self.close_other_panes(tab_index, keep, cx);
    }

    fn close_other_panes(&mut self, tab_index: usize, keep: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(tab_index) else {
            return;
        };
        if !tab.root.contains_pane(keep) {
            return;
        }
        tab.root.focus_pane(keep);
        let mut terminals = Vec::new();
        tab.root.collect_terminals(&mut terminals);
        for terminal in terminals {
            if terminal.read(cx).pane_id != keep {
                terminal.update(cx, |term, _| term.kill());
            }
        }
        tab.root.keep_only_active();
        self.sync_tab_state(cx);
        self.refresh_titles(cx);
        self.focus_active_terminal_deferred(cx);
        cx.notify();
    }

    /// 四方向焦点导航（原版 `focusNavigation`）：按窗口坐标几何判断。
    fn focus_pane_direction(
        &mut self,
        direction: FocusDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return;
        };
        let current = tab.active_terminal().read(cx).pane_id;
        let mut panes = Vec::new();
        tab.root.collect_pane_ids(&mut panes);
        let mut rects = Vec::with_capacity(panes.len());
        for id in panes {
            if let Some(terminal) = tab.root.terminal_for(id) {
                rects.push((id, terminal.read(cx).window_bounds()));
            }
        }
        let Some(target) = navigation_target(&rects, current, direction) else {
            return;
        };
        if target == current {
            return;
        }
        self.tabs[self.active_tab].root.focus_pane(target);
        self.sync_tab_state(cx);
        self.refresh_titles(cx);
        self.focus_active_terminal(window, cx);
        cx.notify();
    }

    fn focus_active_terminal(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(terminal) = self.active_terminal() {
            cx.focus_view(&terminal, window);
        }
    }

    /// 退出回调等拿不到 `Window` 的路径：帧末再交还键盘焦点。
    fn focus_active_terminal_deferred(&self, cx: &mut Context<Self>) {
        let Some(terminal) = self.active_terminal() else {
            return;
        };
        let handle = self.window_handle;
        cx.defer(move |cx| {
            let _ = cx.update_window(handle, move |_, window, cx| {
                let focus = terminal.focus_handle(cx);
                window.focus(&focus, cx);
            });
        });
    }

    fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        // 防御：插件标签不可关闭（正常入口已在 request_close_tab 拦截）。
        if !self.tabs[index].is_closable() {
            return;
        }
        // 原版 closeTab：showPlugin(PLUGIN_TYPE_NONE)。
        self.hide_plugin_deferred(cx);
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

    /// 标签条拖动重排（原版 `tabMoved` + `m_tabIdentifierList.swap`）。
    fn reorder_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to.min(self.tabs.len()), tab);
        // 选中项跟随原标签（与 dtk-gpui `remap_index` 同一规则）。
        self.active_tab = dtk_gpui::widgets::remap_index(self.active_tab, from, to);
        self.sync_tab_state(cx);
        cx.notify();
    }

    /// 标签拖出成新窗口（原版 `handleTabReleased → createWindowFromTermPage`）：
    /// 新窗口接管该标签的页面，原窗口移除标签；原窗口没有标签时关闭，
    /// 且不保存被拖走窗口的尺寸（原版 `m_IfUseLastSize = false`，bug#55552）。
    fn detach_tab(
        &mut self,
        index: usize,
        drop_position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.tabs.len() {
            return;
        }
        // 插件标签不可拖出：它的归属与重启策略留在本窗口。
        if !self.tabs[index].is_closable() {
            return;
        }
        let mut tab = Some(self.tabs.remove(index));
        if index < self.active_tab {
            self.active_tab -= 1;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len().saturating_sub(1);
        }
        // 跨窗口合并（原版 `insertFromMimeData`）：释放点落在另一个普通
        // 终端窗口上时，把页面插入目标标签条，而不是新建窗口。雷神窗口
        // 不接收普通标签（原版 QuakeWindow 不参与多窗口拖放）。
        let screen = window.bounds().origin + drop_position;
        let source_handle = window.window_handle();
        let mut target_handle = None;
        for handle in cx.windows() {
            if handle == source_handle {
                continue;
            }
            let Some(candidate) = handle.downcast::<MainWindow>() else {
                continue;
            };
            let Ok((bounds, quake)) =
                candidate.update(cx, |main, target_window, _| {
                    (target_window.bounds(), main.quake_mode)
                })
            else {
                continue;
            };
            if !quake && bounds.contains(&screen) {
                target_handle = Some(candidate);
                break;
            }
        }
        if let Some(handle) = target_handle {
            let moved = handle.update(cx, |target, target_window, cx| {
                let Some(tab) = tab.take() else {
                    return;
                };
                let local_x = (screen.x - target_window.bounds().origin.x).as_f32();
                let mode = cx.dtk_theme().size_mode();
                let insert = target.tab_state.read(cx).external_insert_index(
                    local_x,
                    cx,
                    target_window,
                    true,
                    mode,
                );
                target.adopt_tab_at(tab, insert, cx);
                target_window.activate_window();
            });
            if moved.is_ok() {
                self.sync_tab_state(cx);
                cx.notify();
                self.close_window_if_empty_keep_size(cx);
                return;
            }
            // 目标窗口在检查后关闭：退回新建窗口（极窄竞争窗口）。
            let Some(tab) = tab else {
                return;
            };
            self.tabs.insert(index.min(self.tabs.len()), tab);
            self.sync_tab_state(cx);
            return;
        }
        let Some(tab) = tab else {
            return;
        };
        // 原版 `calculateDragDropWindowPosition`：新窗口落在鼠标释放处。
        let origin = window.bounds().origin + drop_position;
        let settings = self.settings.clone();
        let scheme = self.scheme.clone();
        let cli = Cli::default();
        let mode = WindowMode::resolve(None, &settings.window_use_on_starting);
        let options = crate::window_options_at(&settings, mode, origin, cx);
        let task = cx.open_window(options, move |window, cx| {
            cx.new(|cx| MainWindow::new_with_tabs(&cli, settings, scheme, vec![tab], false, window, cx))
        });
        // open_window 在 gpui 0.3.16 起是异步的；detach 否则请求被取消。
        cx.spawn(async move |this, cx| match task.await {
            Ok(handle) => {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            }
            Err(_) => {
                let _ = this.update(cx, |this, cx| self_alert(this, crate::t!("无法打开新窗口"), cx));
            }
        })
        .detach();
        self.sync_tab_state(cx);
        cx.notify();
        self.close_window_if_empty_keep_size(cx);
    }

    /// 关闭标签前的运行进程确认（原版 `MainWindow::closeTab` 的
    /// `showExitConfirmDialog(CloseType_Tab, ...)`）。
    fn request_close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        // 插件标签不可关闭：所有关闭入口（关闭钮、右键、快捷键、菜单）统一在此拦截。
        if !self.tabs[index].is_closable() {
            return;
        }
        let count = running_terminal_count(&self.tabs[index], cx);
        if count > 0 {
            self.dialog = Some(DialogKind::ConfirmClose {
                kind: CloseKind::Tab,
                count,
                tab: index,
                pane: None,
            });
            cx.notify();
        } else {
            self.close_tab(index, cx);
        }
    }

    /// “关闭其他标签页”（原版 `MainWindow::closeOtherTab`）：先统计其他标签
    /// 里前台进程总数，只提示一次；确认后逐一关闭并回到原标签。
    fn request_close_other_tabs(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let count: usize = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, tab)| running_terminal_count(tab, cx))
            .sum();
        if count > 0 {
            self.dialog = Some(DialogKind::ConfirmClose {
                kind: CloseKind::OtherTabs,
                count,
                tab: index,
                pane: None,
            });
            cx.notify();
        } else {
            self.close_other_tabs(index, cx);
        }
    }

    fn close_other_tabs(&mut self, keep: usize, cx: &mut Context<Self>) {
        if keep >= self.tabs.len() {
            return;
        }
        // 插件标签不可关闭：除目标标签外一律保留。
        let closable: Vec<bool> = self.tabs.iter().map(TabState::is_closable).collect();
        let kept_indices = close_others_keep(&closable, keep);
        let active = kept_indices
            .iter()
            .position(|index| *index == keep)
            .unwrap_or(0);
        let mut kept = Vec::with_capacity(kept_indices.len());
        for (index, tab) in std::mem::take(&mut self.tabs).into_iter().enumerate() {
            if kept_indices.contains(&index) {
                kept.push(tab);
                continue;
            }
            let mut terminals = Vec::new();
            tab.root.collect_terminals(&mut terminals);
            for terminal in terminals {
                terminal.update(cx, |term, _| term.kill());
            }
        }
        self.tabs = kept;
        self.active_tab = active;
        self.sync_tab_state(cx);
        cx.notify();
        self.close_window_if_empty(cx);
    }

    /// 打开重命名对话框（原版 `TermWidgetPage::showRenameTitleDialog`）：
    /// 输入框从当前终端已生效的格式填充，远程会话聚焦远程格式行并全选。
    fn open_rename_dialog(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let terminal = tab.active_terminal();
        let (normal, remote, is_remote) = {
            let term = terminal.read(cx);
            (
                term.tab_title_format(&self.settings),
                term.remote_tab_title_format(&self.settings),
                term.is_remote(),
            )
        };
        self.rename_normal
            .update(cx, |state, cx| state.set_value(normal, window, cx));
        self.rename_remote
            .update(cx, |state, cx| state.set_value(remote, window, cx));
        self.popup_menu = None;
        self.dialog = Some(DialogKind::RenameTab(index));
        cx.notify();
        let input = if is_remote {
            self.rename_remote.clone()
        } else {
            self.rename_normal.clone()
        };
        cx.focus_view(&input, window);
        input.update(cx, |state, cx| state.select_all(window, cx));
    }

    /// 最后一个标签页移除后关闭窗口（原版 `closeTab` 末尾的 `close()`）。
    /// 事件回调执行时窗口正被借用（`update_window` 会拿不到窗口），因此用
    /// `defer` 排到本次更新之后再关；GPUI 在最后一个窗口移除后自动退出。
    fn close_window_if_empty(&mut self, cx: &mut Context<Self>) {
        self.close_window_if_empty_impl(true, cx);
    }

    /// 拖出标签后原窗口若已空则关闭，但不保存几何（原版
    /// `removeTermWidgetPage` 里 `m_IfUseLastSize = false`，bug#55552：
    /// 拖动标签过程中销毁窗口时不能把临时尺寸写进 wininfo）。
    fn close_window_if_empty_keep_size(&mut self, cx: &mut Context<Self>) {
        self.close_window_if_empty_impl(false, cx);
    }

    fn close_window_if_empty_impl(&mut self, save_geometry: bool, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            return;
        }
        // 标签已清空：如果是最后一个窗口，现场也一并清掉（下次启动回到
        // 默认单标签），不能让上次的标签在“全都退出”后又冒出来。
        self.save_session_if_last_window(cx);
        let handle = self.window_handle;
        // 拖出标签关原窗（原版 `m_IfUseLastSize=false`）与半屏/最大化启动的
        // 窗口都不写几何；最大化/全屏时写最大化前的还原尺寸。
        // 雷神窗的尺寸归 `quake_window_height` 管（原版 QuakeWindow::
        // saveWindowSize），不能把抽屉的宽高写进普通窗口的 window_*。
        let enabled = save_geometry && self.mode.persists_geometry() && !self.quake_mode;
        let stretched = self.maximized || self.fullscreen;
        let restore_bounds = if stretched { self.restore_bounds } else { None };
        cx.defer(move |cx| {
            let _ = cx.update_window(handle, move |_, window, app| {
                if enabled {
                    let bounds = if stretched {
                        restore_bounds
                    } else if window.is_maximized() || window.is_fullscreen() {
                        None
                    } else {
                        Some(window.bounds())
                    };
                    if let Some(bounds) = bounds {
                        let half = half_screen_size_for(app);
                        if !window::is_half_screen_size(
                            bounds.size.width.as_f32() as f64,
                            bounds.size.height.as_f32() as f64,
                            half,
                        ) {
                            save_window_state(bounds);
                        }
                    }
                }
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
        exit_code: Option<i32>,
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
        let disposition = ExitDisposition::for_counts(pane_count, self.tabs.len());
        // 插件标签不可关闭：最后一个 pane 退出时保留标签，交给重启策略（T7）。
        if plugin_tab_kept_on_exit(!self.tabs[tab_index].is_closable(), disposition) {
            self.on_plugin_tab_exit(tab_index, pane_id, exit_code, cx);
            return;
        }
        match disposition {
            ExitDisposition::RemovePane => {
                self.tabs[tab_index].root.remove_pane(pane_id);
                self.sync_tab_state(cx);
                self.refresh_titles(cx);
                // 原版 closeSplit 最后 `nextTerm->setFocus()`。
                self.focus_active_terminal_deferred(cx);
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
                self.focus_active_terminal_deferred(cx);
                cx.notify();
            }
            ExitDisposition::CloseWindow => {
                self.tabs.remove(tab_index);
                self.close_window_if_empty(cx);
            }
        }
    }

    /// 插件标签内的 TUI 退出：按策略退避重启，或停在停止态等手动重启。
    fn on_plugin_tab_exit(
        &mut self,
        tab_index: usize,
        pane_id: usize,
        code: Option<i32>,
        cx: &mut Context<Self>,
    ) {
        let Some(plugin) = self.tabs[tab_index].plugin.as_mut() else {
            return;
        };
        match plugin.policy.on_exit(code, plugin.restart_on_exit) {
            RestartDecision::Stop => {
                self.tabs[tab_index].title =
                    format_title(AgentSummary::default(), State::Stopped, true);
                self.herdr_status = IntegrationStatus::Stopped;
                self.sync_tab_state(cx);
                cx.notify();
            }
            RestartDecision::RestartAfter(delay) => {
                self.tabs[tab_index].title = "herdr（重启中…）".to_string();
                self.herdr_status = IntegrationStatus::Running;
                self.sync_tab_state(cx);
                cx.notify();
                self.schedule_plugin_restart(pane_id, delay, cx);
            }
        }
    }

    /// 退避后在原标签内重启 TUI（子进程退出回调里没有窗口，用窗口句柄调度）。
    fn schedule_plugin_restart(
        &mut self,
        pane_id: usize,
        delay: Duration,
        cx: &mut Context<Self>,
    ) {
        let handle = self.window_handle;
        cx.spawn(async move |_this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = cx.update_window(handle, move |view, window, cx| {
                let Ok(main) = view.downcast::<MainWindow>() else {
                    return;
                };
                let _ = main.update(cx, |this, cx| this.restart_plugin_tab(pane_id, window, cx));
            });
        })
        .detach();
    }

    /// 在插件标签内重新拉起启动命令：旧终端替换为新终端。
    fn restart_plugin_tab(
        &mut self,
        pane_id: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_index) = self
            .tabs
            .iter()
            .position(|tab| tab.root.contains_pane(pane_id))
        else {
            return;
        };
        let Some(launch) = self.tabs[tab_index]
            .plugin
            .as_ref()
            .map(|plugin| plugin.launch.clone())
        else {
            return;
        };
        if let Some(plugin) = self.tabs[tab_index].plugin.as_mut() {
            plugin.policy.reset();
        }
        let terminal = self.create_terminal(launch, window, cx);
        let new_pane = terminal.read(cx).pane_id;
        self.menu_contexts.remove(&pane_id);
        self.tabs[tab_index].root = SplitNode::pane(new_pane, terminal);
        self.tabs[tab_index].title = "herdr".to_string();
        self.sync_tab_state(cx);
        self.focus_active_terminal_deferred(cx);
        cx.notify();
    }

    /// 关窗时持久化几何，保持与原版 `wininfo-config.conf` 的读写一致。
    /// 原版 `NormalWindow::saveWindowSize` 的三条过滤：
    /// 1. `m_IfUseLastSize=false`（maximum/fullscreen/splitscreen 启动）不写；
    /// 2. 窗口恰好是半屏尺寸（或高度 +1）不写；
    /// 3. 最大化/全屏/最小化状态下不写被撑满的尺寸，写最大化前的还原尺寸。
    fn save_window_state(&self, window: &Window, cx: &App) {
        // 原版 QuakeWindow::saveWindowSize 只写 quake_window_height。
        if self.quake_mode {
            crate::quake::save_height(window);
            return;
        }
        if !self.mode.persists_geometry() {
            return;
        }
        let bounds = if self.maximized || self.fullscreen || window.is_maximized() {
            match self.restore_bounds {
                Some(bounds) => bounds,
                // 启动即最大化/全屏（此时上面已被 persists_geometry 拦下）
                // 或 WM 直接最大化：没有可还原的普通尺寸就不写。
                None => return,
            }
        } else if window.is_fullscreen() {
            return;
        } else {
            window.bounds()
        };
        if window::is_half_screen_size(
            bounds.size.width.as_f32() as f64,
            bounds.size.height.as_f32() as f64,
            half_screen_size_for(cx),
        ) {
            return;
        }
        save_window_state(bounds);
    }

    /// herdr 是固定标签：始终钉在 0 位（应用图标右侧）。
    ///
    /// 新建标签、拖动重排或「关闭其他标签页」都可能改变它的下标，这里统一
    /// 复位，并同步修正当前选中项，避免切错页。
    fn pin_herdr_first(&mut self) {
        let Some(index) = self.herdr_tab_index() else {
            return;
        };
        if index == 0 {
            return;
        }
        let tab = self.tabs.remove(index);
        self.tabs.insert(0, tab);
        if self.active_tab == index {
            self.active_tab = 0;
        } else if self.active_tab < index {
            self.active_tab += 1;
        }
    }

    fn sync_tab_state(&mut self, cx: &mut Context<Self>) {
        self.pin_herdr_first();
        self.sync_menu_context(cx);
        // 原版 `Service::currentTermChange`：编码面板显示时切换终端，
        // 勾选/焦点跟随新终端的当前编码。
        if self
            .plugin_panel
            .as_ref()
            .is_some_and(|panel| panel.kind == PluginKind::Encoding)
        {
            let labels: Vec<&'static str> = crate::terminal::supported_encodings().collect();
            if let Some(index) = self.active_encoding_index(&labels, cx) {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(index);
                }
            }
        }
        let items: Vec<TabItem> = self
            .tabs
            .iter()
            .map(|tab| {
                // 插件标签不可关闭：不显示关闭钮（所有关闭入口也已在
                // request_close_tab 统一拦截）。
                let mut item = TabItem::new(tab.title.clone()).closable(tab.is_closable());
                if tab
                    .plugin
                    .as_ref()
                    .is_some_and(|plugin| plugin.plugin_id == HERDR_PLUGIN_ID)
                {
                    // 官方 herdr 图标（安装在 hicolor 主题下）：比 DTK 默认
                    // 14px 略大，并与标题作为一个整体居中，避免短标题时图标
                    // 与文字之间留下大片空白。
                    item = item
                        .icon(DtkIcon::from_theme("herdr-app"))
                        .icon_size(18.0)
                        .icon_inline(true);
                }
                item
            })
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
                self.quake_mode,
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
            // 插件标签的标题由插件管理（herdr 状态摘要），不被 TUI 的终端标题覆盖。
            if tab.plugin.is_some() {
                continue;
            }
            let terminal = tab.active_terminal();
            let (format, args) = {
                let term = terminal.read(cx);
                let format = if term.is_remote() {
                    term.remote_tab_title_format(&self.settings)
                } else {
                    term.tab_title_format(&self.settings)
                };
                (format, term.title_args())
            };
            let expanded = titles::expand(&format, &args);
            if expanded != tab.title {
                tab.title = expanded;
                changed = true;
            }
        }
        if changed {
            self.sync_tab_state(cx);
        }
    }

    /// 应用一套配色到窗口/所有终端，并重建 DTK 调色板（不写配置）。
    fn apply_scheme(&mut self, scheme: ColorScheme, cx: &mut Context<Self>) {
        self.scheme = scheme;
        DtkTheme::set_color_type(cx, theme::color_type(&self.scheme));
        let scheme = self.scheme.clone();
        for tab in &self.tabs {
            let mut terminals = Vec::new();
            tab.root.collect_terminals(&mut terminals);
            for terminal in terminals {
                terminal.update(cx, |term, cx| term.set_scheme(scheme.clone(), cx));
            }
        }
        cx.notify();
    }

    /// 已提交主题的配色。跟随系统时 `config.conf` 的 `theme` 保持原值
    /// （原版 auto 分支不写 colorScheme），实际配色取系统浅/深。
    fn committed_scheme(&self) -> ColorScheme {
        if self.settings.expand_theme.trim().is_empty() && self.follow_system {
            theme::scheme(if self.system_light { "Light" } else { "Dark" })
        } else {
            theme::resolve(&self.settings.theme, &self.settings.expand_theme)
        }
    }

    /// 悬停预览（原版 `themeActionHoveredSlot` + `bSwitchTheme = false`）：
    /// 只套用配色，不写 `config.conf`、不写 DConfig，离开菜单时由
    /// [`Self::restore_theme_preview`] 还原。
    fn preview_theme(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        if self.preview_theme == Some(choice) {
            return;
        }
        self.preview_theme = Some(choice);
        let custom_path = theme::custom_theme_path_string();
        let (theme, expand) =
            theme::selection_for_choice(choice, &custom_path, self.system_light);
        let scheme = theme::resolve(&theme, &expand);
        self.apply_scheme(scheme, cx);
    }

    /// 还原到已提交主题（原版 `setThemeCheckItemSlot` / `menuHideSetThemeSlot`）。
    fn restore_theme_preview(&mut self, cx: &mut Context<Self>) {
        if self.preview_theme.take().is_none() {
            return;
        }
        let scheme = self.committed_scheme();
        self.apply_scheme(scheme, cx);
    }

    /// 提交主题选择（原版 `themeActionTriggeredSlot` + `switchThemeAction`）：
    /// 写 `config.conf` 的两个键、DTK DConfig 的 `themeType`，并立即生效。
    fn commit_theme(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        let custom_path = theme::custom_theme_path_string();
        let (theme, expand) =
            theme::selection_for_choice(choice, &custom_path, self.system_light);
        self.settings.theme = theme.to_string();
        self.settings.expand_theme = expand;
        let scheme = theme::resolve(&self.settings.theme, &self.settings.expand_theme);
        // 原版 setPaletteType 把应用级主题类型写进 DConfig：跟随系统 0、
        // 浅色 1、深色 2（内置 9/10 与自定义浅色 Titlestyle 为 1，其余 2）。
        let app_type = if choice == ThemeChoice::Auto {
            theme::AppThemeType::FollowSystem
        } else if scheme.light_ui {
            theme::AppThemeType::Light
        } else {
            theme::AppThemeType::Dark
        };
        theme::write_app_theme_type(app_type);
        let _ = self.settings.save();
        self.follow_system = choice == ThemeChoice::Auto;
        self.preview_theme = None;
        self.menu_open = false;
        self.menu_submenu = None;
        self.apply_scheme(scheme, cx);
    }

    /// “自定义主题”菜单项：打开编辑对话框（原版 `Service::showCustomThemeSettingDialog`，
    /// 非模态单例；本实现用窗口内叠层）。
    fn open_custom_theme_dialog(&mut self, cx: &mut Context<Self>) {
        self.custom_theme = Some(CustomThemeEditor {
            draft: theme::CustomThemeDraft::load(&theme::custom_theme_path()),
            picking: None,
        });
        self.preview_theme = None;
        self.menu_open = false;
        self.menu_submenu = None;
        self.dialog = Some(DialogKind::CustomTheme);
        cx.notify();
    }

    /// 取消自定义主题编辑：丢弃草稿并还原已提交主题（原版 `reject()`）。
    fn cancel_custom_theme_dialog(&mut self, cx: &mut Context<Self>) {
        self.custom_theme = None;
        self.dialog = None;
        let scheme = self.committed_scheme();
        self.apply_scheme(scheme, cx);
    }

    /// 确认自定义主题编辑：写回 `customTheme.colorscheme` 并切换到自定义主题
    /// （原版确认按钮 + `slotCustomThemeSettingDialogFinished(Accepted)`）。
    fn confirm_custom_theme_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.custom_theme.take() else {
            return;
        };
        let path = theme::custom_theme_path();
        let _ = theme::save_custom_scheme(&path, &editor.draft.scheme);
        self.dialog = None;
        self.commit_theme(ThemeChoice::Custom, cx);
    }

    /// 标题栏菜单“主题”子菜单的展开/收起（原版 `QMenu` 悬停展开）。
    fn open_menu_submenu(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.menu_submenu != Some(index) {
            self.menu_submenu = Some(index);
            cx.notify();
        }
    }

    /// 指针离开“主题”子菜单：收起并还原预览（原版 `SwitchThemeMenu::leaveEvent`）。
    fn close_menu_submenu(&mut self, cx: &mut Context<Self>) {
        if self.menu_submenu.take().is_some() {
            self.restore_theme_preview(cx);
            cx.notify();
        }
    }

    /// 设置对话框的即时生效（原版 DSettingsDialog 没有确定/取消）：每次控件
    /// 变化先写回 `self.settings`，然后保存并同步给所有终端。
    fn apply_settings_live(&mut self, cx: &mut Context<Self>) {
        let _ = self.settings.save();
        let settings = self.settings.clone();
        for tab in &self.tabs {
            let mut terminals = Vec::new();
            tab.root.collect_terminals(&mut terminals);
            for terminal in terminals {
                terminal.update(cx, |term, cx| term.set_settings(settings.clone(), cx));
            }
        }
        self.refresh_titles(cx);
        cx.notify();
    }

    /// 快捷键录制完成（原版 `createShortcutEditOptionHandle` 的
    /// `editingFinished` 处理）：
    /// - `Esc` 取消、还原旧值；
    /// - `Backspace` 清空并写 `shortcut_null`；
    /// - 其余先做单键/小键盘/内置/设置内/自定义命令冲突校验，通过才写回。
    fn apply_shortcut_edit(
        &mut self,
        name: &str,
        state: &Entity<KeySequenceEditState>,
        cx: &mut Context<Self>,
    ) {
        let sequence = state
            .read(cx)
            .key_sequence()
            .unwrap_or_default()
            .to_string();
        let saved = self.settings.shortcut(name).to_string();
        if sequence == "Esc" {
            Self::restore_shortcut_input(state, &saved, cx);
            return;
        }
        if sequence == "Backspace" {
            state.update(cx, |state, cx| {
                state.clear();
                cx.notify();
            });
            self.settings
                .shortcuts
                .insert(name.to_string(), shortcuts::SHORTCUT_NULL.to_string());
            self.apply_settings_live(cx);
            return;
        }
        let custom_shortcuts: Vec<(&str, &str)> = self
            .commands
            .commands
            .iter()
            .filter(|command| !command.shortcut.is_empty())
            .map(|command| (command.name.as_str(), command.shortcut.as_str()))
            .collect();
        let check = shortcuts::check_shortcut(
            name,
            &sequence,
            self.settings
                .shortcuts
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str())),
            &custom_shortcuts,
        );
        match check {
            Ok(()) => {
                self.settings
                    .shortcuts
                    .insert(name.to_string(), sequence.clone());
                self.apply_settings_live(cx);
                // 写回后按配置重设标签（Return→Enter 等显示替换与配置一致）。
                Self::restore_shortcut_input(state, &sequence, cx);
            }
            Err(problem) => {
                // 原版先还原界面数据，再弹“快捷键冲突”提示。
                Self::restore_shortcut_input(state, &saved, cx);
                let (before, key, after) = shortcuts::conflict_message_parts(problem, &sequence);
                self.shortcut_conflict = Some(ShortcutConflict { before, key, after });
                cx.notify();
            }
        }
    }

    /// 把快捷键编辑控件还原成配置值；`shortcut_null` 回到“输入新快捷键”提示态。
    fn restore_shortcut_input(
        state: &Entity<KeySequenceEditState>,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        let value = value.to_string();
        state.update(cx, |state, cx| {
            if shortcuts::is_disabled(&value) {
                state.clear();
            } else {
                let _ = state.set_sequence(&value);
            }
            cx.notify();
        });
    }

    /// 提交单个文本类设置（原版 lineedit editingFinished）。
    fn commit_settings_text_field(&mut self, field: SettingsTextField, cx: &mut Context<Self>) {
        match field {
            SettingsTextField::FontSize => {
                let value = self.inputs.font_size.read(cx).value().trim().to_string();
                if let Ok(size) = value.parse::<i32>() {
                    self.settings.font_size = fonts::clamp_font_size(size);
                }
            }
            SettingsTextField::TabTitle => {
                self.settings.tab_title_format =
                    self.inputs.tab_title.read(cx).value().to_string();
            }
            SettingsTextField::RemoteTitle => {
                self.settings.remote_tab_title_format =
                    self.inputs.remote_title.read(cx).value().to_string();
            }
            SettingsTextField::History => {
                let value = self.inputs.history.read(cx).value().trim().to_string();
                if let Ok(size) = value.parse::<i32>() {
                    // spinbutton 范围 1000..10000（default-config.json）。
                    self.settings.history_size = size.clamp(1000, 10000) as usize;
                }
            }
            SettingsTextField::SpecialCharacters => {
                self.settings.special_characters =
                    self.inputs.special_chars.read(cx).value().to_string();
            }
            SettingsTextField::DebuginfodUrls => {
                self.settings.debuginfod_urls =
                    self.inputs.debuginfod_urls.read(cx).value().to_string();
            }
        }
        self.apply_settings_live(cx);
    }

    /// 关闭设置对话框/恢复默认前，把所有文本输入按当前值提交一次，等价原版
    /// `editingFinished`（焦点离开输入框时写回）。
    fn flush_settings_inputs(&mut self, cx: &mut Context<Self>) {
        for field in [
            SettingsTextField::FontSize,
            SettingsTextField::TabTitle,
            SettingsTextField::RemoteTitle,
            SettingsTextField::History,
            SettingsTextField::SpecialCharacters,
            SettingsTextField::DebuginfodUrls,
        ] {
            // commit 内部会 apply/save 六次；这里合并成一次写入更省，但代码
            // 路径保持一致（配置很小，六次写盘在对话框关闭时不可感知）。
            self.commit_settings_text_field(field, cx);
        }
    }

    /// 设置对话框“恢复默认”（原版 `settings->reset()`：所有选项回到
    /// default-config.json 的默认值，主题也回到默认深色）。
    fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.reset_to_defaults();
        // 原版启动时默认字体不可用会换成系统 fixed 字体；恢复默认同理。
        let available = window.text_system().all_font_names();
        self.settings.font = fonts::default_family(&available);
        self.scheme = theme::resolve(&self.settings.theme, &self.settings.expand_theme);
        DtkTheme::set_color_type(cx, theme::color_type(&self.scheme));
        // 恢复默认主题（深色）时同步 DTK 应用级主题类型，避免重启后
        // DConfig 里残留的浅色/跟随系统覆盖 `config.conf`。
        theme::write_app_theme_type(theme::AppThemeType::Dark);
        self.follow_system = false;
        self.preview_theme = None;
        self.custom_theme = None;
        self.menu_submenu = None;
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
        let _ = self.settings.save();
        self.sync_settings_dialog(window, cx);
        self.refresh_titles(cx);
        window.refresh();
        cx.notify();
    }

    /// 打开设置对话框：控件还原成已保存的配置（原版重新打开时滚动到顶部）。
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
        // Shell 选项在打开时重新读取 /etc/shells（原版 reloadShellOptions）。
        let (shell_items, shell_paths, shell_index) = shell_combo_items(&settings.shell);
        self.shell_paths = shell_paths;
        self.inputs.shell.update(cx, |state, _| {
            state.model_mut().set_items(shell_items);
            state.model_mut().select(shell_index);
        });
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
        let special = settings.special_characters.clone();
        self.inputs
            .special_chars
            .update(cx, |state, cx| state.set_value(special, window, cx));
        let urls = settings.debuginfod_urls.clone();
        self.inputs
            .debuginfod_urls
            .update(cx, |state, cx| state.set_value(urls, window, cx));
        self.inputs.opacity.update(cx, |state, cx| {
            state.set_value(settings.opacity.clamp(20, 100) as f32, window, cx)
        });
        let quake = settings.quake_animation_duration.clamp(2, 9) as f32;
        self.inputs
            .quake
            .update(cx, |state, cx| state.set_value(quake, window, cx));
        self.inputs.window_mode.update(cx, |state, _| {
            if let Some(index) = settings_ui::WINDOW_MODE_ITEMS
                .iter()
                .position(|(key, _)| *key == settings.window_use_on_starting)
            {
                state.model_mut().select(index);
            }
        });
        let cursor_shape = settings.cursor_shape.clamp(0, 3) as usize;
        self.inputs.cursor_shape.update(cx, |state, cx| {
            state.model_mut().set_selected(cursor_shape);
            cx.notify();
        });
        // 快捷键编辑控件按配置重建标签；清空过的项回到提示态。
        for (name, state) in &self.inputs.shortcuts {
            let value = settings.shortcut(name).to_string();
            let state = state.clone();
            state.update(cx, |state, cx| {
                if shortcuts::is_disabled(&value) {
                    state.clear();
                } else {
                    let _ = state.set_sequence(&value);
                }
                cx.notify();
            });
        }
        // 菜单勾选以 expand_theme 优先；“跟随系统”与系统浅/深由 DTK
        // DConfig 给出（原版 `checkThemeItem` 读 `paletteType()`）。
        self.follow_system = theme::read_app_theme_type()
            == Some(theme::AppThemeType::FollowSystem)
            && settings.expand_theme.trim().is_empty();
        self.system_light = theme::detect_system_light().unwrap_or(self.system_light);
        // 原版再次打开设置窗口时把内容滚动条置 0。
        self.settings_scroll.update(cx, |state, cx| {
            state.offset = 0.0;
            cx.notify();
        });
    }

    fn open_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcut_conflict = None;
        self.sync_settings_dialog(window, cx);
        self.dialog = Some(DialogKind::Settings);
        cx.notify();
    }

    /// 切到第 `index` 个标签并交还键盘焦点（越界/已是当前标签则不动）。
    fn switch_to_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.tabs.len() && index != self.active_tab {
            self.active_tab = index;
            self.sync_tab_state(cx);
            self.focus_active_terminal(window, cx);
            cx.notify();
        }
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
            TerminalAction::ClosePane => self.request_close_pane(cx),
            TerminalAction::RestartPane => {
                if let Some(terminal) = self.active_terminal() {
                    let pane_id = terminal.read(cx).pane_id;
                    self.restart_plugin_tab(pane_id, window, cx);
                }
            }
            TerminalAction::CloseOtherPanes => self.request_close_other_panes(cx),
            TerminalAction::FocusPane(pane_id) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    tab.root.focus_pane(pane_id);
                }
                // 当前工作区切换后标签标题跟随；菜单上下文重算。
                self.refresh_titles(cx);
                self.sync_tab_state(cx);
                cx.notify();
            }
            TerminalAction::FocusPaneDirection(direction) => {
                self.focus_pane_direction(direction, window, cx)
            }
            TerminalAction::NextTab => {
                if !self.tabs.is_empty() {
                    self.active_tab = (self.active_tab + 1) % self.tabs.len();
                    self.sync_tab_state(cx);
                    // 原版切换标签后 `focusCurrentPage` 把焦点交给当前工作区。
                    self.focus_active_terminal(window, cx);
                    cx.notify();
                }
            }
            TerminalAction::PreviousTab => {
                if !self.tabs.is_empty() {
                    self.active_tab = (self.active_tab + self.tabs.len() - 1) % self.tabs.len();
                    self.sync_tab_state(cx);
                    self.focus_active_terminal(window, cx);
                    cx.notify();
                }
            }
            TerminalAction::SwitchTabLabel(label) => {
                // 原版 slotShortcutSwitchActivated：第 9 个快捷键在标签数
                // 超过 9 时选最后一个标签。
                let index = if label == 9 && self.tabs.len() > 9 {
                    self.tabs.len() - 1
                } else {
                    label.saturating_sub(1)
                };
                self.switch_to_tab(index, window, cx);
            }
            TerminalAction::CloseOtherTabs => {
                // 与「关闭其他标签页」菜单共用实现：插件标签不可关闭，必须保留。
                self.close_other_tabs(self.active_tab, cx);
            }
            TerminalAction::ToggleFullscreen => {
                self.toggle_fullscreen(window, cx);
            }
            TerminalAction::RenameTab => {
                self.open_rename_dialog(self.active_tab, window, cx);
            }
            TerminalAction::OpenFind => {
                self.open_find_bar(window, cx);
            }
            // 原版 customContextMenuCall 里的 `showPlugin(PLUGIN_TYPE_NONE)`：
            // 右键终端时收起查找栏与右侧插件（只隐藏，不清查询/高亮）。
            TerminalAction::ContextMenuRequested => {
                self.close_find_bar(false, window, cx);
                self.hide_plugin(false, window, cx);
            }
            // 原版 TerminalDisplay 左键按下：`leftMouseClick` → showPlugin(NONE)。
            TerminalAction::LeftClicked => {
                self.close_find_bar(false, window, cx);
                self.hide_plugin(false, window, cx);
            }
            // 编码面板与 sz/rz 传输是 M7 的范围：右键菜单入口先与原版一致，
            // 点击给出明确反馈而不是静默无响应。
            TerminalAction::OpenEncoding => {
                // 原版 showPluginChanged：雷神窗太矮时先扩到 LISTMINHEIGHT(222)
                // 再显示编码面板，避免列表不可用。
                if self.quake_mode {
                    let bounds = window.bounds();
                    if bounds.size.height.as_f32() < plugins::LIST_MIN_HEIGHT as f32 {
                        window.resize(gpui_kit::size(
                            bounds.size.width,
                            px(plugins::LIST_MIN_HEIGHT as f32),
                        ));
                    }
                }
                self.show_plugin(PluginKind::Encoding, true, window, cx);
            }
            TerminalAction::UploadFile => {
                self.open_upload_dialog(window, cx);
            }
            TerminalAction::DownloadFile => {
                self.open_download_dialog(window, cx);
            }
            TerminalAction::OpenSettings => {
                self.open_settings_dialog(window, cx);
            }
            // 原版右键菜单项/快捷键都走 showPlugin：快捷键在插件已显示时
            // 收起（slotShortcutRemoteManage），右键路径因菜单弹出前已 showPlugin(NONE)
            // 所以总是打开。两种入口都以“当前是否同一插件”判定。
            TerminalAction::OpenRemote => {
                if self
                    .plugin_panel
                    .as_ref()
                    .is_some_and(|panel| panel.kind == PluginKind::Remote && !panel.closing)
                {
                    self.hide_plugin(true, window, cx);
                } else {
                    self.show_plugin(PluginKind::Remote, false, window, cx);
                }
            }
            TerminalAction::OpenCommands => {
                if self
                    .plugin_panel
                    .as_ref()
                    .is_some_and(|panel| panel.kind == PluginKind::Commands && !panel.closing)
                {
                    self.hide_plugin(true, window, cx);
                } else {
                    self.show_plugin(PluginKind::Commands, false, window, cx);
                }
            }
            TerminalAction::OpenHelp => {
                self.dialog = Some(DialogKind::Help);
                cx.notify();
            }
            TerminalAction::Quit => {
                // 直接退出进程不经过窗口关闭回调，现场要在这里先落盘。
                self.save_session(cx);
                cx.quit()
            }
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
        // 原版 `createNormalWindow` 不带 StartWindowState 时由设置项决定窗口
        // 模式（`getConfigWindowState` 的默认分支）。
        let mode = WindowMode::resolve(None, &settings.window_use_on_starting);
        let options = crate::window_options_with_offset(&settings, mode, 48.0, 48.0, cx);
        let task = cx.open_window(
            options,
            move |window, cx| cx.new(|cx| MainWindow::new(&cli, settings, scheme, false, window, cx)),
        );
        cx.spawn(async move |this, cx| match task.await {
            Ok(handle) => {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            }
            Err(_) => {
                let _ = this.update(cx, |this, cx| self_alert(this, crate::t!("无法打开新窗口"), cx));
            }
        })
        .detach();
    }

    fn toggle_maximize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 原版 QuakeWindow 不提供最大化/全屏（switchFullscreen 直接 return）。
        if self.quake_mode {
            return;
        }
        // 全屏时最大/还原按钮仍可见（DTK 全屏标题栏保留按钮组）；不叠加
        // 最大化，避免把撑满的尺寸写成还原尺寸。
        if self.fullscreen || window.is_fullscreen() {
            return;
        }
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

    /// 原版 `NormalWindow::switchFullscreen`：全屏同样不把撑满的尺寸写进
    /// wininfo；退出全屏后焦点交还终端。标题栏的“退出全屏”按钮与 F11 共用。
    fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quake_mode {
            return;
        }
        let was_fullscreen = self.fullscreen || window.is_fullscreen();
        if !was_fullscreen && !self.maximized && self.restore_bounds.is_none() {
            self.restore_bounds = Some(window.bounds());
        }
        window.toggle_fullscreen();
        self.fullscreen = !was_fullscreen;
        if !self.fullscreen && !self.maximized {
            self.restore_bounds = None;
        }
        self.focus_active_terminal_deferred(cx);
        cx.notify();
    }

    /// 原版快捷键是窗口级 QShortcut：焦点在插件面板/查找栏里时也要响应。
    /// 这里用设置里的快捷键规格匹配（与终端 `matches()` 同一套规则）。
    fn shortcut_matches(&self, name: &str, keystroke: &gpui_kit::Keystroke) -> bool {
        keys::matches_shortcut(
            self.settings.shortcut(name),
            &keystroke.key.to_lowercase(),
            keystroke.modifiers.control,
            keystroke.modifiers.shift,
            keystroke.modifiers.alt,
            keystroke.modifiers.platform,
        )
    }

    /// 匹配自定义命令的快捷键（原版每条命令注册一个 QAction；
    /// `shortcut_null`/空值表示未绑定）。
    fn custom_command_for(&self, keystroke: &gpui_kit::Keystroke) -> Option<String> {
        self.commands
            .commands
            .iter()
            .find(|command| {
                !shortcuts::is_disabled(&command.shortcut)
                    && keys::matches_shortcut(
                        &command.shortcut,
                        &keystroke.key.to_lowercase(),
                        keystroke.modifiers.control,
                        keystroke.modifiers.shift,
                        keystroke.modifiers.alt,
                        keystroke.modifiers.platform,
                    )
            })
            .map(|command| command.name.clone())
    }

    /// 原版 `refreshSearchState`：列表数量 >= 2 时显示搜索框。
    /// 远程管理页总会加“分组/服务器”两个标签，因此搜索框恒显示。
    /// `CommonPanel::refreshSearchState`：列表计数 >= 2 才显示搜索框。
    /// 主列表页带“分组/服务器”两个标签行，远程管理页恒显示；分组页按组内
    /// 服务器数判断；搜索结果页没有搜索框。
    fn page_search_visible(&self, kind: PluginKind, page: &PanelPage) -> bool {
        match page {
            PanelPage::Manage => match kind {
                PluginKind::Remote => true,
                PluginKind::Commands => self.commands.commands.len() >= 2,
                PluginKind::Encoding => false,
            },
            PanelPage::Group { name } => self.servers.group_server_count(name) >= 2,
            PanelPage::Search { .. } => false,
        }
    }

    fn panel_search_visible(&self, kind: PluginKind) -> bool {
        self.page_search_visible(kind, &PanelPage::Manage)
    }

    /// 原版 `MainWindow::showPlugin`：打开右侧插件；查找栏与插件互斥。
    /// `focus_panel` 对应原版“调用时焦点不在终端”的 `bSetFocus`。
    fn show_plugin(
        &mut self,
        kind: PluginKind,
        focus_panel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // 原版 slotShowPluginChanged：显示插件时先隐藏查找栏。
        self.search_open = false;
        self.find_alert = false;
        self.panel_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        match self.plugin_panel.as_mut() {
            Some(panel) => {
                // 原版每次 show() 都回到主页面、清空搜索并重放滑入。
                panel.kind = kind;
                panel.page = PanelPage::Manage;
                panel.prev_page = None;
                panel.history.clear();
                panel.selected = None;
                panel.hovered = None;
                panel.func_focus = None;
                panel.closing = false;
                panel.enter_seq += 1;
                panel.page_seq += 1;
            }
            None => {
                self.plugin_panel = Some(PluginPanel {
                    kind,
                    page: PanelPage::Manage,
                    enter_seq: 1,
                    close_seq: 0,
                    closing: false,
                    prev_page: None,
                    page_seq: 1,
                    selected: None,
                    hovered: None,
                    func_focus: None,
                    history: Vec::new(),
                });
            }
        }
        if kind == PluginKind::Encoding {
            // 原版 `setCurrentTermEncode`：打开时勾选当前终端编码并聚焦列表。
            let labels: Vec<&'static str> = crate::terminal::supported_encodings().collect();
            let current = self.active_encoding_index(&labels, cx).unwrap_or(0);
            if let Some(panel) = self.plugin_panel.as_mut() {
                panel.selected = (!labels.is_empty()).then_some(current);
            }
        }
        if focus_panel && kind == PluginKind::Encoding {
            self.focus_panel_list_deferred(cx);
        } else if focus_panel && self.panel_search_visible(kind) {
            let search = self.panel_search.clone();
            self.focus_input_deferred(search, cx);
        } else {
            self.focus_active_terminal(window, cx);
        }
        cx.notify();
    }

    /// 原版 `RightPanel::hideAnim`：250ms 滑出后隐藏；焦点回终端。
    fn hide_plugin(&mut self, focus_terminal: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.plugin_panel.as_mut() {
            if panel.closing {
                return;
            }
            panel.closing = true;
            panel.close_seq += 1;
            panel.prev_page = None;
            let seq = panel.close_seq;
            cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(plugins::PANEL_ANIM_MS))
                    .await;
                let _ = weak.update(cx, |this, cx| {
                    if this
                        .plugin_panel
                        .as_ref()
                        .is_some_and(|panel| panel.closing && panel.close_seq == seq)
                    {
                        this.plugin_panel = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        if focus_terminal {
            self.focus_active_terminal(window, cx);
        }
        cx.notify();
    }

    /// 关闭标签等拿不到 `Window` 的路径：只启动退出动画，焦点帧末归还。
    fn hide_plugin_deferred(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.plugin_panel.as_mut() else {
            return;
        };
        if panel.closing {
            return;
        }
        panel.closing = true;
        panel.close_seq += 1;
        panel.prev_page = None;
        let seq = panel.close_seq;
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(plugins::PANEL_ANIM_MS))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this
                    .plugin_panel
                    .as_ref()
                    .is_some_and(|panel| panel.closing && panel.close_seq == seq)
                {
                    this.plugin_panel = None;
                    cx.notify();
                }
            });
        })
        .detach();
        self.focus_active_terminal_deferred(cx);
        cx.notify();
    }

    /// 原版 `showCurSearchResult`：面板搜索框回车进入搜索结果页。
    /// 分组页里搜索是组内搜索（原版 `refreshDataByGroupAndFilter`）。
    fn open_panel_search(&mut self, filter: String, cx: &mut Context<Self>) {
        let Some(panel) = self.plugin_panel.as_mut() else {
            return;
        };
        if panel.closing || matches!(panel.page, PanelPage::Search { .. }) {
            return;
        }
        let group = match &panel.page {
            PanelPage::Group { name } => Some(name.clone()),
            _ => None,
        };
        panel.history.push(panel.page.clone());
        panel.prev_page = Some(panel.page.clone());
        panel.page = PanelPage::Search { filter, group };
        panel.selected = None;
        panel.hovered = None;
        panel.func_focus = None;
        panel.page_seq += 1;
        let seq = panel.page_seq;
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(plugins::PAGE_ANIM_MS))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(panel) = this.plugin_panel.as_mut() {
                    if panel.page_seq == seq {
                        panel.prev_page = None;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        // 原版 onFocusInBackButton：焦点落在返回键上。
        self.focus_panel_back_deferred(cx);
        cx.notify();
    }

    /// 原版 `RemoteManagementTopPanel::showGroupPanel`：进入分组页。
    /// `focus_panel` 对应原版 “键盘触发/焦点在列表上”（焦点落到返回键）。
    fn show_group_page(
        &mut self,
        name: &str,
        focus_panel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.plugin_panel.as_mut() else {
            return;
        };
        if panel.closing {
            return;
        }
        panel.history.push(panel.page.clone());
        panel.prev_page = Some(panel.page.clone());
        panel.page = PanelPage::Group {
            name: name.to_string(),
        };
        panel.selected = None;
        panel.hovered = None;
        panel.func_focus = None;
        panel.page_seq += 1;
        let seq = panel.page_seq;
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(plugins::PAGE_ANIM_MS))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(panel) = this.plugin_panel.as_mut() {
                    if panel.page_seq == seq {
                        panel.prev_page = None;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        // 原版 refreshData → refreshSearchState → clearEdit。
        self.panel_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        if focus_panel {
            self.focus_panel_back_deferred(cx);
        } else {
            self.focus_active_terminal(window, cx);
        }
        cx.notify();
    }

    /// 搜索结果页/分组页返回上一页（原版 `showPrevPanel`）。
    fn back_to_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 原版用 `m_listWidget->getFocusState()` 决定返回后是否把焦点还给
        // 列表：分组页的返回键有焦点 ↔ 当初是从键盘进入的。
        let back_was_focused = self.panel_back_focus.is_focused(window);
        let Some(panel) = self.plugin_panel.as_mut() else {
            return;
        };
        if panel.closing || matches!(panel.page, PanelPage::Manage) {
            return;
        }
        let kind = panel.kind;
        let from = panel.page.clone();
        let mut next = panel.history.pop().unwrap_or(PanelPage::Manage);
        // 分组最后一个服务器被删除/移走后，原版分组页自动退回上一页。
        if let PanelPage::Group { name } = &next {
            if self.servers.group_server_count(name) == 0 {
                next = PanelPage::Manage;
            }
        }
        panel.prev_page = Some(panel.page.clone());
        panel.page = next.clone();
        panel.selected = None;
        panel.hovered = None;
        panel.func_focus = None;
        panel.page_seq += 1;
        let seq = panel.page_seq;
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(plugins::PAGE_ANIM_MS))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(panel) = this.plugin_panel.as_mut() {
                    if panel.page_seq == seq {
                        panel.prev_page = None;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        // 原版 `refreshPanel()` / `refreshData()` → `clearSearchInfo()`。
        self.panel_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        // 返回后的焦点落点（原版 `setFocusBack` / `setFocusInPanel`）：
        // - 回到主列表（来自分组）且有焦点：选中原分组条目；
        // - 有搜索框：聚焦搜索框；
        // - 回到分组页且无搜索框：选中组内第一项；
        // - 否则交回终端/返回键。
        let restore_group = match (&next, &from) {
            (PanelPage::Manage, PanelPage::Group { name }) if back_was_focused => Some(name.clone()),
            _ => None,
        };
        if let Some(name) = restore_group {
            let items = self.panel_items_for_page();
            let target = items
                .iter()
                .position(|item| item.kind == ItemKind::Group && item.title == name)
                .or_else(|| (!items.is_empty()).then_some(0));
            if let Some(index) = target {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(index);
                }
                self.focus_panel_list_deferred(cx);
            } else {
                self.focus_active_terminal(window, cx);
            }
        } else if self.page_search_visible(kind, &next) {
            let search = self.panel_search.clone();
            self.focus_input_deferred(search, cx);
        } else if matches!(next, PanelPage::Group { .. })
            && !self.panel_items_for_page().is_empty()
        {
            if let Some(panel) = self.plugin_panel.as_mut() {
                panel.selected = Some(0);
            }
            self.focus_panel_list_deferred(cx);
        } else if matches!(next, PanelPage::Manage) {
            self.focus_active_terminal(window, cx);
        } else {
            self.focus_panel_back_deferred(cx);
        }
        cx.notify();
    }

    fn focus_panel_back_deferred(&self, cx: &mut Context<Self>) {
        let handle = self.window_handle;
        let focus = self.panel_back_focus.clone();
        cx.defer(move |cx| {
            let _ = cx.update_window(handle, move |_, window, cx| {
                window.focus(&focus, cx);
            });
        });
    }

    /// 当前面板页的条目（键盘导航/回车执行使用）。
    fn panel_items_for_page(&self) -> Vec<PanelItem> {
        let Some(panel) = self.plugin_panel.as_ref() else {
            return Vec::new();
        };
        match (&panel.page, panel.kind) {
            (PanelPage::Manage, PluginKind::Remote) => plugins::remote_manage_items(&self.servers),
            (PanelPage::Manage, PluginKind::Commands) => plugins::command_items(&self.commands),
            (PanelPage::Manage, PluginKind::Encoding) => Vec::new(),
            (PanelPage::Group { name }, _) => plugins::remote_group_items(&self.servers, name),
            (PanelPage::Search { filter, group }, PluginKind::Remote) => {
                plugins::remote_search_items(&self.servers, filter, group.as_deref())
            }
            (PanelPage::Search { filter, .. }, PluginKind::Commands) => {
                plugins::command_search_items(&self.commands, filter)
            }
            (PanelPage::Search { .. }, PluginKind::Encoding) => Vec::new(),
        }
    }

    /// 列表键盘（原版 `ListView::keyPressEvent` + `ItemWidget::keyPressEvent`）：
    /// Up/Down/Home/End 移动选中项并在两端截停；Enter/Space 执行；
    /// Right 对分组是进入、对服务器是编辑（原版聚焦编辑键后回车）。
    fn panel_list_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = match self.plugin_panel.as_ref() {
            Some(panel) if !panel.closing => panel.kind,
            _ => return,
        };
        if kind == PluginKind::Encoding {
            self.encoding_panel_key(event, window, cx);
            return;
        }
        let Some(panel) = self.plugin_panel.as_ref() else {
            return;
        };
        let selected = panel.selected.unwrap_or(0);
        let items = self.panel_items_for_page();
        if items.is_empty() {
            return;
        }
        let last = items.len() - 1;
        let key = event.keystroke.key.as_str();
        match key {
            "up" => {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(selected.saturating_sub(1));
                    panel.func_focus = None;
                }
            }
            "down" => {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some((selected + 1).min(last));
                    panel.func_focus = None;
                }
            }
            "home" => {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(0);
                    panel.func_focus = None;
                }
            }
            "end" => {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(last);
                    panel.func_focus = None;
                }
            }
            "left" => {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.func_focus = None;
                }
            }
            "enter" | "space" | "right" => {
                let item = items[selected.min(last)].clone();
                if matches!(
                    item.kind,
                    ItemKind::GroupLabel | ItemKind::ItemLabel
                ) {
                    return;
                }
                let func_focused = self
                    .plugin_panel
                    .as_ref()
                    .is_some_and(|panel| panel.func_focus == Some(selected.min(last)));
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(selected.min(last));
                }
                match (kind, key, item.kind) {
                    // 原版 ItemWidget::rightKeyPress：分组 Right 与 Enter
                    // 一样打开分组页；服务器 Right 只把焦点移到铅笔按钮，
                    // 再按 Enter/Space 才打开编辑对话框。
                    (PluginKind::Remote, "right", ItemKind::Group) => {
                        self.show_group_page(&item.title, true, window, cx);
                    }
                    (PluginKind::Remote, "right", _) => {
                        if let Some(panel) = self.plugin_panel.as_mut() {
                            panel.func_focus = Some(selected.min(last));
                        }
                    }
                    (PluginKind::Remote, _, ItemKind::Group) => {
                        self.show_group_page(&item.title, true, window, cx);
                    }
                    (PluginKind::Remote, _, _) if func_focused => {
                        self.open_server_dialog(Some(item.title.clone()), window, cx);
                    }
                    (PluginKind::Remote, _, _) => {
                        self.connect_server(&item.title, window, cx);
                    }
                    // 自定义命令没有分组：Right 只把焦点移到铅笔按钮，
                    // Enter/Space 在铅笔上打开编辑对话框，否则执行命令
                    // （原版 ItemWidget::rightKeyPress + onItemClicked）。
                    (PluginKind::Commands, "right", _) => {
                        if let Some(panel) = self.plugin_panel.as_mut() {
                            panel.func_focus = Some(selected.min(last));
                        }
                    }
                    (PluginKind::Commands, _, _) if func_focused => {
                        self.open_command_dialog(Some(item.title.clone()), window, cx);
                    }
                    (PluginKind::Commands, _, _) => {
                        self.execute_command(&item.title, window, cx);
                    }
                    (PluginKind::Encoding, _, _) => {}
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// 当前活动终端的编码在面板列表中的下标。
    fn active_encoding_index(&self, labels: &[&str], cx: &App) -> Option<usize> {
        let term = self.active_terminal()?;
        let current = term.read(cx).current_encoding().to_string();
        labels
            .iter()
            .position(|name| name.eq_ignore_ascii_case(&current))
    }

    /// 原版 `EncodeListView::onListViewClicked`：切换当前终端编码。
    fn apply_encoding(&mut self, encoding: &str, cx: &mut Context<Self>) {
        let Some(term) = self.active_terminal() else {
            return;
        };
        term.update(cx, |term, cx| term.select_encoding(encoding, cx));
        cx.notify();
    }

    /// 编码面板键盘：Up/Down/Home/End 移动，Enter/Space 应用（原版 DListView）。
    fn encoding_panel_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let labels: Vec<&'static str> = crate::terminal::supported_encodings().collect();
        if labels.is_empty() {
            return;
        }
        let last = labels.len() - 1;
        let current = self
            .active_encoding_index(&labels, cx)
            .unwrap_or(0);
        let selected = self
            .plugin_panel
            .as_ref()
            .and_then(|panel| panel.selected)
            .unwrap_or(current)
            .min(last);
        match event.keystroke.key.as_str() {
            "up" => {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(selected.saturating_sub(1));
                }
            }
            "down" => {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some((selected + 1).min(last));
                }
            }
            "home" => {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(0);
                }
            }
            "end" => {
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(last);
                }
            }
            "enter" | "space" => {
                self.apply_encoding(labels[selected], cx);
                if let Some(panel) = self.plugin_panel.as_mut() {
                    panel.selected = Some(selected);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// 原版 `MainWindow::remoteUploadFile()`：选择本地文件后发送
    /// `sz <文件...>`（仅远端会话可触发，菜单已按 remote 过滤）。
    fn open_upload_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(term) = self.active_terminal() else {
            return;
        };
        if !term.read(cx).is_remote() {
            return;
        }
        let task = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(SharedString::from(crate::t!("选择要上传的文件"))),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = task.await {
                let _ = weak.update(cx, |this, cx| {
                    let Some(term) = this.active_terminal() else {
                        return;
                    };
                    term.update(cx, |term, cx| term.remote_upload(&paths, cx));
                });
            }
        })
        .detach();
    }

    /// 原版 `MainWindow::remoteDownloadFile()`：选择本地保存目录后，在远端
    /// shell 输入 `read ...` 等待用户输入要下载的远端路径。
    fn open_download_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(term) = self.active_terminal() else {
            return;
        };
        if !term.read(cx).is_remote() {
            return;
        }
        let task = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(SharedString::from(crate::t!("选择下载文件的保存目录"))),
        });
        cx.spawn(async move |weak, cx| {
            let Ok(Ok(Some(paths))) = task.await else {
                return;
            };
            let Some(dir) = paths.first() else {
                return;
            };
            let dir = dir.to_string_lossy().to_string();
            let _ = weak.update(cx, |this, cx| {
                let Some(term) = this.active_terminal() else {
                    return;
                };
                term.update(cx, |term, _| term.begin_download_prompt(&dir));
            });
        })
        .detach();
    }

    /// 打开服务器添加/编辑对话框（原版 `ServerConfigOptDlg`）。
    fn open_server_dialog(
        &mut self,
        editing: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entry = editing
            .as_ref()
            .and_then(|name| self.servers.find(name).cloned());
        let inputs = &self.server_inputs;
        let mut set = |state: &Entity<InputState>, value: &str, cx: &mut Context<Self>| {
            state.update(cx, |state, cx| state.set_value(value, window, cx));
        };
        match &entry {
            Some(entry) => {
                set(&inputs.name, &entry.name, cx);
                set(&inputs.address, &entry.address, cx);
                set(&inputs.port, &entry.port.to_string(), cx);
                set(&inputs.user, &entry.user, cx);
                set(&inputs.password, &entry.password, cx);
                set(&inputs.private_key, &entry.private_key, cx);
                set(&inputs.path, &entry.path, cx);
                set(&inputs.command, &entry.command, cx);
                inputs.group.update(cx, |state, cx| {
                    state.set_text(&entry.group, window, cx);
                    cx.notify();
                });
                select_combo(&self.server_inputs.encoding, &entry.encoding, cx);
                select_combo(&self.server_inputs.backspace, &entry.backspace, cx);
                select_combo(&self.server_inputs.delete, &entry.delete, cx);
            }
            None => {
                set(&inputs.name, "", cx);
                set(&inputs.address, "", cx);
                set(&inputs.port, "22", cx);
                set(&inputs.user, "", cx);
                set(&inputs.password, "", cx);
                set(&inputs.private_key, "", cx);
                set(&inputs.path, "", cx);
                set(&inputs.command, "", cx);
                inputs.group.update(cx, |state, cx| {
                    state.set_text("", window, cx);
                    cx.notify();
                });
                select_combo(&self.server_inputs.encoding, "UTF-8", cx);
                select_combo(
                    &self.server_inputs.backspace,
                    plugins::BACKSPACE_KEYS[0],
                    cx,
                );
                select_combo(&self.server_inputs.delete, plugins::DELETE_KEYS[0], cx);
            }
        }
        // 分组下拉的候选项 = 现有分组（原版 getServerConfigs().keys()）。
        let groups: Vec<SharedString> = self
            .servers
            .groups
            .iter()
            .map(|group| SharedString::from(group.clone()))
            .collect();
        inputs.group.update(cx, |state, _| {
            state.set_items(groups);
        });
        inputs.password_echo.set(EchoMode::Password);
        dtk_gpui::widgets::sync_password_masked(
            &inputs.password,
            &inputs.password_echo,
            window,
            cx,
        );
        self.dialog = Some(DialogKind::ServerConfig(ServerDialog {
            editing,
            advanced: false,
            error: None,
            duplicate_alert: false,
        }));
        let name_input = self.server_inputs.name.clone();
        self.focus_input_deferred(name_input, cx);
        cx.notify();
    }

    /// 保存服务器（原版 `slotAddSaveButtonClicked`）：校验顺序、重名单独弹窗。
    fn save_server_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DialogKind::ServerConfig(dialog)) = self.dialog.clone() else {
            return;
        };
        let inputs = &self.server_inputs;
        let name = inputs.name.read(cx).value().to_string();
        let address = inputs.address.read(cx).value().to_string();
        let port = inputs.port.read(cx).value().to_string();
        let user = inputs.user.read(cx).value().to_string();
        if let Some(error) = plugins::validate_server(
            &self.servers,
            dialog.editing.as_deref(),
            &name,
            &address,
            &port,
            &user,
        ) {
            if let Some(state) = self.dialog.as_mut() {
                if let DialogKind::ServerConfig(dialog) = state {
                    if error == plugins::ServerFormError::DuplicateName {
                        dialog.duplicate_alert = true;
                    } else {
                        dialog.error = Some(error);
                    }
                }
            }
            cx.notify();
            return;
        }
        let entry = crate::config::ServerEntry {
            name: name.trim().to_string(),
            address: address.trim().to_string(),
            port: port.trim().parse().unwrap_or(22),
            user: user.trim().to_string(),
            group: inputs.group.read(cx).text(cx).trim().to_string(),
            private_key: inputs.private_key.read(cx).value().to_string(),
            command: inputs.command.read(cx).value().to_string(),
            path: inputs.path.read(cx).value().to_string(),
            encoding: inputs
                .encoding
                .read(cx)
                .model()
                .selected_text()
                .to_string(),
            backspace: inputs
                .backspace
                .read(cx)
                .model()
                .selected_text()
                .to_string(),
            delete: inputs.delete.read(cx).model().selected_text().to_string(),
            password: inputs.password.read(cx).value().to_string(),
        };
        if let Some(old_name) = dialog.editing.as_deref() {
            self.servers.update(old_name, entry);
        } else {
            self.servers.add(entry);
        }
        self.servers.save();
        self.dialog = None;
        self.ensure_group_page_valid();
        self.focus_panel_list_deferred(cx);
        window.refresh();
        cx.notify();
    }

    /// 分组页的最后一个服务器被删除/移走后自动退回主列表
    /// （原版 `ServerConfigGroupPanel::onRefreshList`）。
    fn ensure_group_page_valid(&mut self) {
        let empty = match self.plugin_panel.as_ref().map(|panel| &panel.page) {
            Some(PanelPage::Group { name }) => self.servers.group_server_count(name) == 0,
            _ => false,
        };
        if !empty {
            return;
        }
        if let Some(panel) = self.plugin_panel.as_mut() {
            panel.page = PanelPage::Manage;
            panel.history.clear();
            panel.selected = None;
            panel.hovered = None;
            panel.func_focus = None;
            panel.page_seq += 1;
        }
    }

    /// 打开分组添加/编辑对话框（原版 `GroupConfigOptDlg`）。
    fn open_group_dialog(
        &mut self,
        editing: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let checked: BTreeSet<String> = if editing.is_empty() {
            // 新建分组：只列未分组服务器，默认全不勾。
            BTreeSet::new()
        } else {
            self.servers
                .servers
                .iter()
                .filter(|server| server.group == editing)
                .map(|server| server.name.clone())
                .collect()
        };
        self.group_name_input.update(cx, |state, cx| {
            state.set_value(editing, window, cx)
        });
        self.dialog = Some(DialogKind::GroupConfig(GroupDialog {
            editing: editing.to_string(),
            checked,
            error: None,
        }));
        let name_input = self.group_name_input.clone();
        self.focus_input_deferred(name_input, cx);
        cx.notify();
    }

    /// 保存分组（原版 lambda）：勾选的服务器改到新组名，未勾选的旧成员退回未分组。
    fn save_group_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DialogKind::GroupConfig(dialog)) = self.dialog.clone() else {
            return;
        };
        let name = self
            .group_name_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if let Some(error) = plugins::validate_group_name(&name) {
            if let Some(DialogKind::GroupConfig(dialog)) = self.dialog.as_mut() {
                dialog.error = Some(error);
            }
            cx.notify();
            return;
        }
        let checked: Vec<String> = dialog.checked.iter().cloned().collect();
        self.servers
            .set_group_membership(&dialog.editing, &name, &checked);
        self.servers.save();
        self.dialog = None;
        self.focus_panel_list_deferred(cx);
        window.refresh();
        cx.notify();
    }

    /// 请求删除（原版 `ListView::deleteItem` 的确认弹窗）。
    fn request_delete(&mut self, plugin: PluginKind, kind: ItemKind, name: &str, cx: &mut Context<Self>) {
        self.dialog = Some(DialogKind::DeleteItem(DeleteItem {
            plugin,
            kind,
            name: name.to_string(),
            from_edit: false,
        }));
        cx.notify();
    }

    /// 打开自定义命令添加/编辑对话框（原版 `CustomCommandOptDlg`）。
    fn open_command_dialog(
        &mut self,
        editing: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entry = editing
            .as_ref()
            .and_then(|name| self.commands.find(name).cloned());
        let (name, command, shortcut) = match &entry {
            Some(entry) => (
                entry.name.clone(),
                entry.command.clone(),
                entry.shortcut.clone(),
            ),
            None => {
                // 原版“添加”用当前终端选区预填命令框（`selectedText().trimmed()`）。
                let selected = self
                    .active_terminal()
                    .map(|terminal| terminal.read(cx).selected_text())
                    .unwrap_or_default();
                (String::new(), selected.trim().to_string(), String::new())
            }
        };
        self.command_inputs
            .name
            .update(cx, |state, cx| state.set_value(&name, window, cx));
        self.command_inputs
            .command
            .update(cx, |state, cx| state.set_value(&command, window, cx));
        Self::restore_command_shortcut(&self.command_inputs.shortcut, &shortcut, cx);
        self.dialog = Some(DialogKind::CommandConfig(CommandDialog {
            editing,
            error: None,
            shortcut,
            duplicate_alert: false,
        }));
        let name_input = self.command_inputs.name.clone();
        self.focus_input_deferred(name_input, cx);
        cx.notify();
    }

    /// 保存自定义命令（原版 `slotAddSaveButtonClicked`）。
    fn save_command_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DialogKind::CommandConfig(dialog)) = self.dialog.clone() else {
            return;
        };
        let name = self
            .command_inputs
            .name
            .read(cx)
            .value()
            .trim()
            .to_string();
        // 原版只对空值做 trim 判断，写回时命令保留用户输入的原文。
        let command = self.command_inputs.command.read(cx).value().to_string();
        if let Some(error) =
            plugins::validate_command(&self.commands, dialog.editing.as_deref(), &name, &command)
        {
            if let Some(DialogKind::CommandConfig(dialog)) = self.dialog.as_mut() {
                if error == plugins::CommandFormError::DuplicateName {
                    dialog.duplicate_alert = true;
                } else {
                    dialog.error = Some(error);
                }
            }
            cx.notify();
            return;
        }
        let entry = crate::config::CommandEntry {
            name,
            command,
            shortcut: dialog.shortcut.clone(),
        };
        if let Some(old_name) = dialog.editing.as_deref() {
            self.commands.update(old_name, entry);
        } else {
            self.commands.add(entry);
        }
        self.commands.save();
        // 原版 `refreshCmdSearchState`：列表 >=2 时每次刷新都清空搜索框。
        if self.commands.commands.len() >= 2 {
            self.panel_search
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.dialog = None;
        self.focus_panel_list_deferred(cx);
        window.refresh();
        cx.notify();
    }

    /// 自定义命令快捷键录制结束（原版 `slotShortCutLineEditingFinished`）。
    fn apply_command_shortcut(
        &mut self,
        state: &Entity<KeySequenceEditState>,
        cx: &mut Context<Self>,
    ) {
        let Some(DialogKind::CommandConfig(dialog)) = self.dialog.clone() else {
            return;
        };
        let sequence = state
            .read(cx)
            .key_sequence()
            .unwrap_or_default()
            .to_string();
        if sequence == "Esc" {
            // 原版 BUG27554：快捷键框里按 Esc 还原后直接关闭对话框。
            Self::restore_command_shortcut(state, &dialog.shortcut, cx);
            self.dialog = None;
            self.focus_panel_list_deferred(cx);
            cx.notify();
            return;
        }
        if sequence == "Backspace" || sequence.is_empty() {
            state.update(cx, |state, cx| {
                state.clear();
                cx.notify();
            });
            if let Some(DialogKind::CommandConfig(dialog)) = self.dialog.as_mut() {
                dialog.shortcut.clear();
            }
            cx.notify();
            return;
        }
        let editing_name = dialog.editing.clone().unwrap_or_default();
        let custom_shortcuts: Vec<(&str, &str)> = self
            .commands
            .commands
            .iter()
            .filter(|command| !command.shortcut.is_empty())
            .map(|command| (command.name.as_str(), command.shortcut.as_str()))
            .collect();
        let check = shortcuts::check_shortcut(
            &editing_name,
            &sequence,
            self.settings
                .shortcuts
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str())),
            &custom_shortcuts,
        );
        match check {
            Ok(()) => {
                if let Some(DialogKind::CommandConfig(dialog)) = self.dialog.as_mut() {
                    dialog.shortcut = sequence;
                }
                cx.notify();
            }
            Err(problem) => {
                Self::restore_command_shortcut(state, &dialog.shortcut, cx);
                let (before, key, after) =
                    shortcuts::conflict_message_parts(problem, &sequence);
                self.shortcut_conflict = Some(ShortcutConflict { before, key, after });
                cx.notify();
            }
        }
    }

    /// 把命令对话框快捷键控件还原成已校验的值；空值回到提示态。
    fn restore_command_shortcut(
        state: &Entity<KeySequenceEditState>,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        let value = value.to_string();
        state.update(cx, |state, cx| {
            if value.is_empty() {
                state.clear();
            } else {
                let _ = state.set_sequence(&value);
            }
            cx.notify();
        });
    }

    /// 执行自定义命令（原版 `CustomCommandPanel::doCustomCommand`）：
    /// 命令末尾补 `\n` 发到当前终端，收起面板并聚焦终端。
    fn execute_command(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self.commands.find(name).cloned() else {
            return;
        };
        let mut text = command.command;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        if let Some(terminal) = self.active_terminal() {
            terminal.update(cx, |terminal, _| terminal.send_text(&text));
        }
        self.hide_plugin(true, window, cx);
        self.focus_active_terminal(window, cx);
    }

    /// 确认删除服务器/取消分组。
    fn confirm_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DialogKind::DeleteItem(target)) = self.dialog.clone() else {
            return;
        };
        match (target.plugin, target.kind) {
            (PluginKind::Remote, ItemKind::Group) => {
                // 原版 delServerGroupConfig：组内服务器逐个取消分组。
                self.servers
                    .set_group_membership(&target.name, "", &[]);
                self.servers.save();
            }
            (PluginKind::Remote, _) => {
                self.servers.remove(&target.name);
                self.servers.save();
            }
            (PluginKind::Commands, _) => {
                self.commands.remove(&target.name);
                self.commands.save();
                // 原版删除后同样刷新并清空搜索框（>=2 条时）。
                if self.commands.commands.len() >= 2 {
                    self.panel_search
                        .update(cx, |state, cx| state.set_value("", window, cx));
                }
            }
            (PluginKind::Encoding, _) => {}
        }
        self.dialog = None;
        // 分组页被清空时退回上一页（原版 GroupPanel::onRefreshList）。
        self.ensure_group_page_valid();
        self.focus_panel_list_deferred(cx);
        window.refresh();
        cx.notify();
    }

    /// 焦点切到输入框：延后到本帧末尾。点击本身可能已经在同一帧里改过焦点，
    /// 直接再 `focus_view` 会触发 gpui 的 “set_focus called more than once”。
    fn focus_input_deferred(&self, target: Entity<InputState>, cx: &mut Context<Self>) {
        let handle = self.window_handle;
        cx.defer(move |cx| {
            let _ = cx.update_window(handle, move |_, window, cx| {
                let focus = Focusable::focus_handle(target.read(cx), cx);
                window.focus(&focus, cx);
            });
        });
    }

    fn focus_panel_list_deferred(&mut self, cx: &mut Context<Self>) {
        // 对话框关闭后焦点回到条目本体（原版 `itemWidget->getFocus()`），
        // 不再停在铅笔/垃圾桶上；否则接着按 Enter 会重新打开编辑框。
        if let Some(panel) = self.plugin_panel.as_mut() {
            panel.func_focus = None;
        }
        let handle = self.window_handle;
        let focus = self.panel_list_focus.clone();
        cx.defer(move |cx| {
            let _ = cx.update_window(handle, move |_, window, cx| {
                window.focus(&focus, cx);
            });
        });
    }

    /// 原版 `RemoteManagementPlugin::doCennectServer`：生成 expect 脚本、清空
    /// 当前输入行、发送连接命令、按提示符注入密码，100ms 后标记远程会话。
    fn connect_server(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.servers.find(name).cloned() else {
            return;
        };
        if let Some(terminal) = self.active_terminal() {
            if terminal.read(cx).has_running_process() {
                // 原版 createCurrentTerminalProperties：新标签继承当前工作目录。
                let workdir = terminal.read(cx).working_directory();
                self.new_tab_with(
                    LaunchOptions {
                        workdir: Some(workdir),
                        ..LaunchOptions::default()
                    },
                    window,
                    cx,
                );
            }
        }
        let Some(terminal) = self.active_terminal() else {
            return;
        };
        let script = match ssh_login_command(&entry) {
            Ok(command) => command,
            Err(error) => {
                self_alert(
                    self,
                    &crate::i18n::tr_args(
                        "无法创建远程连接脚本：{}",
                        &[std::borrow::Cow::Owned(error.to_string())],
                    ),
                    cx,
                );
                return;
            }
        };
        let command = format!("{script}\n");
        terminal.update(cx, |term, _| term.clear_input_line());
        // 原版 showPlugin(PLUGIN_TYPE_NONE) + focusCurrentPage。
        self.hide_plugin(false, window, cx);
        self.focus_active_terminal(window, cx);
        let user = entry.user.clone();
        let host = entry.address.clone();
        let password = entry.password.clone();
        let backspace = entry.backspace.clone();
        let delete = entry.delete.clone();
        let encoding = entry.encoding.clone();
        let weak = cx.weak_entity();
        cx.spawn(async move |_weak, cx| {
            // 原版 sleep(100)：等 Ctrl+U 生效后再发连接命令。
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let _ = terminal.update(cx, |term, cx| {
                term.send_text(&command);
                term.input_remote_password(password, cx);
            });
            // 原版连接后 100ms 判断前台进程是否是 expect。
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let connected = terminal.update(cx, |term, _| term.is_in_remote_server());
            if connected {
                terminal.update(cx, |term, cx| {
                    term.set_remote_server(&user, &host, cx);
                    term.apply_erase_modes(&backspace, &delete);
                    term.set_remote_encoding(&encoding);
                });
                let _ = weak.update(cx, |this, cx| this.refresh_titles(cx));
            }
        })
        .detach();
    }

    /// 原版 `slotShortcutFind` / 右键“查找”：打开 PageSearchBar。
    fn open_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 原版 showPlugin(SEARCHBAR)：右侧插件隐藏。
        self.hide_plugin(false, window, cx);
        self.search_open = true;
        self.find_alert = false;
        cx.focus_view(&self.search_input, window);
        cx.notify();
    }

    /// 原版 SearchBar_Hide / FocusOut：只隐藏，不清查询与命中高亮。
    fn close_find_bar(&mut self, focus_terminal: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search_open {
            return;
        }
        self.search_open = false;
        self.find_alert = false;
        if focus_terminal {
            self.focus_active_terminal(window, cx);
        }
        cx.notify();
    }

    /// 原版 `handleFindNext/handleFindPrev`：按钮/回车触发一次 QTermWidget 搜索；
    /// 无匹配时给搜索框红色告警（`sig_noMatchFound` → `setMismatchAlert(true)`）。
    fn run_find(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).value().to_string();
        if query.is_empty() {
            self.find_alert = false;
            cx.notify();
            return;
        }
        let found = self
            .active_terminal()
            .map(|term| {
                term.update(cx, |term, cx| {
                    term.set_search(query, plugins::FIND_CASE_SENSITIVE, cx);
                    term.find_next(backwards, cx)
                })
            })
            .unwrap_or(false);
        self.find_alert = !found;
        cx.notify();
    }

    fn menu(&self, anchor_y: f32, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        // 原版 `addThemeMenuItems`：浅色/深色/跟随系统 → 分隔线 → 10 套内置
        // → 社区版动态配色 → 自定义主题；勾选态由 (theme, expand_theme) 决定。
        let custom_path = theme::custom_theme_path_string();
        let theme_items: Vec<TitlebarMenuItem> = theme::menu_items(
            &self.settings.theme,
            &self.settings.expand_theme,
            self.follow_system,
            &custom_path,
        )
        .into_iter()
        .map(|item| {
            let entry = TitlebarMenuItem::new(item.label())
                .action(item.action())
                .checked(item.checked);
            if item.separator_before {
                entry.separator_before()
            } else {
                entry
            }
        })
        .collect();
        let hover_weak = cx.weak_entity();
        let close_weak = cx.weak_entity();
        let leaf_weak = cx.weak_entity();
        TitlebarMenu::new(format!("main-menu-{}", self.menu_seq))
            .items(vec![
                TitlebarMenuItem::new(crate::t!("新建窗口")).action(0),
                TitlebarMenuItem::new(crate::t!("自定义命令")).action(1),
                TitlebarMenuItem::new(crate::t!("远程管理")).action(2),
                TitlebarMenuItem::new(crate::t!("设置")).action(3),
                // 子菜单默认向右展开；主菜单贴在窗口右侧，必须向左展开
                //（QMenu 在空间不足时的翻转行为）。
                TitlebarMenuItem::new(crate::t!("主题"))
                    .children(theme_items)
                    .separator_before(),
                TitlebarMenuItem::new(crate::t!("帮助")).action(5).separator_before(),
                TitlebarMenuItem::new(crate::t!("关于")).action(6),
                TitlebarMenuItem::new(crate::t!("退出")).action(7),
            ])
            .open_submenu(self.menu_submenu)
            .submenu_left(true)
            .anchor_y(px(anchor_y))
            .on_hover_item(move |index, _, cx| {
                let _ = hover_weak.update(cx, |this, cx| this.open_menu_submenu(index, cx));
            })
            .on_close_submenu(move |_, cx| {
                let _ = close_weak.update(cx, |this, cx| this.close_menu_submenu(cx));
            })
            .on_hover_leaf(move |action, entered, _, cx| {
                // 只有“进入”需要预览；离开由子菜单面板的延迟收起统一还原
                //（原版 `switchThemeMenu->hoveredThemeStr` 的去重语义）。
                if !entered {
                    return;
                }
                let Some(choice) = ThemeChoice::from_action(action) else {
                    return;
                };
                let _ = leaf_weak.update(cx, |this, cx| this.preview_theme(choice, cx));
            })
            .on_item(move |action, window, cx| {
                menu_trace(format_args!("item action={action}"));
                let _ = weak.update(cx, |this, cx| {
                    this.menu_open = false;
                    this.menu_submenu = None;
                    if let Some(choice) = ThemeChoice::from_action(action) {
                        if choice == ThemeChoice::Custom {
                            this.open_custom_theme_dialog(cx);
                        } else {
                            this.commit_theme(choice, cx);
                            this.focus_active_terminal(window, cx);
                        }
                        cx.notify();
                        return;
                    }
                    // 点其它菜单项前可能还停在主题子菜单上：先把预览还原。
                    this.restore_theme_preview(cx);
                    match action {
                        0 => this.open_new_window(cx),
                        1 => this.show_plugin(PluginKind::Commands, true, window, cx),
                        2 => this.show_plugin(PluginKind::Remote, true, window, cx),
                        3 => this.open_settings_dialog(window, cx),
                        5 => this.dialog = Some(DialogKind::Help),
                        6 => this.dialog = Some(DialogKind::About),
                        7 => {
                            // 同 TerminalAction::Quit：退出前先记录现场。
                            this.save_session(cx);
                            cx.quit()
                        }
                        _ => {}
                    }
                    cx.notify();
                });
            })
            .into_any_element()
    }

    /// 右侧插件面板（原版 `RightPanel` + `RemoteManagementTopPanel` /
    /// `CustomCommandTopPanel`）：260px 覆盖在终端区右侧，250ms OutQuad 滑入；
    /// 页内切换 300ms（旧页往左/右移出、新页从另一侧进入）。
    /// 原版 `EncodePanel`：260px 右侧面板，220×60 圆角条目、右侧对勾。
    fn render_encoding_panel(&self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(panel) = self.plugin_panel.as_ref() else {
            return div().into_any_element();
        };
        let enter_seq = panel.enter_seq;
        let close_seq = panel.close_seq;
        let closing = panel.closing;
        let selected = panel.selected;
        let p = cx.dtk_palette().clone();
        let width = plugins::PANEL_WIDTH as f32;
        let compact = matches!(cx.dtk_theme().size_mode(), SizeMode::Compact);
        let item_height = if compact { 50.0 } else { 60.0 };
        let labels: Vec<&'static str> = crate::terminal::supported_encodings().collect();
        let current = self.active_encoding_index(&labels, cx);
        let selected = selected
            .or(current)
            .unwrap_or(0)
            .min(labels.len().saturating_sub(1));
        let item_bg = p.item_background().to_hsla();
        let hover_bg = p.obvious_background().to_hsla();
        let highlight = p.highlight().to_hsla();
        let mut column = div().flex().flex_col().w_full();
        for (index, label) in labels.iter().enumerate() {
            let checked = current == Some(index);
            let active = selected == index && !labels.is_empty();
            let weak = cx.weak_entity();
            let focus = self.panel_list_focus.clone();
            let name = *label;
            let text = SharedString::from(*label);
            column = column.child(
                div()
                    .id(("encoding-item", index))
                    .w(px(plugins::ITEM_WIDTH as f32))
                    .h(px(item_height))
                    .flex()
                    .items_center()
                    .px(px(10.))
                    .rounded(px(8.))
                    .bg(item_bg)
                    .hover(move |style| style.bg(hover_bg))
                    .when(active, move |row| row.border_2().border_color(highlight))
                    .on_click(move |_, window, cx| {
                        window.focus(&focus, cx);
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(panel) = this.plugin_panel.as_mut() {
                                panel.selected = Some(index);
                            }
                            this.apply_encoding(name, cx);
                        });
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(if compact { 14. } else { 15. }))
                            .text_color(p.text().to_hsla())
                            .text_ellipsis()
                            .child(text),
                    )
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(px(16.))
                            .text_color(highlight)
                            .child(if checked { "✓" } else { "" }),
                    ),
            );
        }
        let list = div()
            .id(("panel-encoding-list", enter_seq))
            .track_focus(&self.panel_list_focus)
            .focusable()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .p(px(10.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.panel_list_key(event, window, cx);
            }))
            .child(column);
        let body = div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(p.base().to_hsla())
            .child(list);
        let layer = div()
            .id(("encoding-panel", enter_seq))
            .occlude()
            .absolute()
            .top(px(0.))
            .bottom(px(0.))
            .w(px(width))
            .child(body);
        if closing {
            layer
                .with_animation(
                    ("panel-slide-out", close_seq),
                    Animation::new(Duration::from_millis(plugins::PANEL_ANIM_MS))
                        .with_easing(plugins::ease_out_quad),
                    move |el, t| el.right(px(-width * t)),
                )
                .into_any_element()
        } else {
            layer
                .with_animation(
                    ("panel-slide-in", enter_seq),
                    Animation::new(Duration::from_millis(plugins::PANEL_ANIM_MS))
                        .with_easing(plugins::ease_out_quad),
                    move |el, t| el.right(px(-width * (1.0 - t))),
                )
                .into_any_element()
        }
    }

    fn render_plugin_panel(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(panel) = self.plugin_panel.as_ref() else {
            return div().into_any_element();
        };
        let kind = panel.kind;
        if kind == PluginKind::Encoding {
            return self.render_encoding_panel(window, cx);
        }
        let page = panel.page.clone();
        let prev_page = panel.prev_page.clone();
        let page_seq = panel.page_seq;
        let enter_seq = panel.enter_seq;
        let close_seq = panel.close_seq;
        let closing = panel.closing;
        let selected = panel.selected;
        let hovered = panel.hovered;
        let func_focus = panel.func_focus;
        let p = cx.dtk_palette().clone();
        let width = plugins::PANEL_WIDTH as f32;

        // 转场方向：进入更深一页（分组/搜索）时新页自右进、旧页往左出；
        // 返回上一页（上一页是分组/搜索）时相反。
        let direction = match &prev_page {
            Some(PanelPage::Manage) => 1.0f32,
            Some(PanelPage::Group { .. } | PanelPage::Search { .. }) => -1.0f32,
            None => 0.0,
        };
        let current =
            self.render_panel_page(kind, &page, selected, hovered, func_focus, page_seq, window, cx);
        let current_page = if direction == 0.0 {
            div()
                .absolute()
                .size_full()
                .child(current)
                .into_any_element()
        } else {
            div()
                .absolute()
                .size_full()
                .child(current)
                .with_animation(
                    ("panel-page-in", page_seq),
                    Animation::new(Duration::from_millis(plugins::PAGE_ANIM_MS))
                        .with_easing(plugins::ease_out_quad),
                    move |el, t| el.left(px(direction * width * (1.0 - t))),
                )
                .into_any_element()
        };
        let prev = prev_page.as_ref().map(|prev| {
            let out = self.render_panel_page(
                kind, prev, selected, hovered, func_focus, page_seq, window, cx,
            );
            div()
                .absolute()
                .size_full()
                .child(out)
                .with_animation(
                    ("panel-page-out", page_seq),
                    Animation::new(Duration::from_millis(plugins::PAGE_ANIM_MS))
                        .with_easing(plugins::ease_out_quad),
                    move |el, t| el.left(px(-direction * width * t)),
                )
                .into_any_element()
        });

        let mut body = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(p.base().to_hsla());
        if let Some(prev) = prev {
            body = body.child(prev);
        }
        body = body.child(current_page);

        let layer = div()
            .id(("plugin-panel", enter_seq))
            // 面板本体没有鼠标处理器，只有 id 不会生成 hitbox（gpui 的
            // `should_insert_hitbox`），点击会穿透到下层终端并触发
            // `leftMouseClick` 收起面板。occlude 让整块面板挡住下层点击，
            // 面板内的输入框/按钮仍有自己的 hitbox，交互不受影响。
            .occlude()
            .absolute()
            .top(px(0.))
            .bottom(px(0.))
            .w(px(width))
            .child(body);
        if closing {
            layer
                .with_animation(
                    ("panel-slide-out", close_seq),
                    Animation::new(Duration::from_millis(plugins::PANEL_ANIM_MS))
                        .with_easing(plugins::ease_out_quad),
                    move |el, t| el.right(px(-width * t)),
                )
                .into_any_element()
        } else {
            layer
                .with_animation(
                    ("panel-slide-in", enter_seq),
                    Animation::new(Duration::from_millis(plugins::PANEL_ANIM_MS))
                        .with_easing(plugins::ease_out_quad),
                    move |el, t| el.right(px(-width * (1.0 - t))),
                )
                .into_any_element()
        }
    }

    fn render_panel_page(
        &self,
        kind: PluginKind,
        page: &PanelPage,
        selected: Option<usize>,
        hovered: Option<usize>,
        func_focus: Option<usize>,
        page_seq: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match page {
            PanelPage::Manage => {
                self.render_manage_page(kind, selected, hovered, func_focus, page_seq, window, cx)
            }
            PanelPage::Group { name } => self.render_group_page(
                kind, name, selected, hovered, func_focus, page_seq, window, cx,
            ),
            PanelPage::Search { filter, group } => self.render_search_page(
                kind,
                filter,
                group.as_deref(),
                selected,
                hovered,
                func_focus,
                page_seq,
                window,
                cx,
            ),
        }
    }

    /// `CommonPanel` 主列表页：搜索框（按需显示）+ 列表/空态 + 底部按钮。
    fn render_manage_page(
        &self,
        kind: PluginKind,
        selected: Option<usize>,
        hovered: Option<usize>,
        func_focus: Option<usize>,
        page_seq: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let items = match kind {
            PluginKind::Remote => plugins::remote_manage_items(&self.servers),
            PluginKind::Commands => plugins::command_items(&self.commands),
            PluginKind::Encoding => Vec::new(),
        };
        let mut page = div()
            .flex()
            .flex_col()
            .size_full()
            .pt(px(plugins::SPACE as f32))
            .pb(px(plugins::SPACE as f32))
            .gap(px(plugins::SPACE as f32));
        // 原版 `refreshSearchState`：列表数量 >= 2 时显示搜索框；远程管理页
        // 恒有两个标签，所以搜索框总在。
        if self.page_search_visible(kind, &PanelPage::Manage) {
            page = page.child(
                div()
                    .px(px(plugins::SPACE as f32))
                    .h(px(line_edit_height_for(cx) as f32))
                    .child(search_edit(&self.panel_search, cx).w_full()),
            );
        }
        if items.is_empty() {
            page = page.child(self.render_panel_empty(kind, window, cx));
        } else {
            let list_id = match kind {
                PluginKind::Remote => "panel-remote-list",
                PluginKind::Commands => "panel-command-list",
                PluginKind::Encoding => "panel-encoding-list",
            };
            let mut column = div()
                .flex()
                .flex_col()
                .w_full()
                .gap(px(plugins::SPACE as f32));
            for (index, item) in items.iter().enumerate() {
                column = column.child(self.render_panel_item(
                    item,
                    index,
                    kind,
                    page_seq,
                    selected == Some(index),
                    hovered == Some(index),
                    func_focus == Some(index),
                    window,
                    cx,
                ));
            }
            page = page.child(
                div()
                    .id((list_id, page_seq))
                    .track_focus(&self.panel_list_focus)
                    .focusable()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(plugins::SPACE as f32))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        this.panel_list_key(event, window, cx);
                    }))
                    .child(column),
            );
        }
        // 原版按钮行：边距 10、按钮间距 10；按钮按可用宽度等分。
        let buttons = match kind {
            PluginKind::Remote => {
                let add_server = cx.weak_entity();
                let add_group = cx.weak_entity();
                div()
                    .flex()
                    .gap(px(plugins::SPACE as f32))
                    .px(px(plugins::SPACE as f32))
                    .child(
                        PushButton::new("panel-add-server", crate::t!("添加服务器"))
                            .stretch()
                            .on_click(move |_, window, cx| {
                                let _ = add_server.update(cx, |this, cx| {
                                    this.open_server_dialog(None, window, cx)
                                });
                            }),
                    )
                    .child(
                        PushButton::new("panel-add-group", crate::t!("添加分组"))
                            .stretch()
                            .on_click(move |_, window, cx| {
                                let _ = add_group.update(cx, |this, cx| {
                                    this.open_group_dialog("", window, cx)
                                });
                            }),
                    )
                    .into_any_element()
            }
            PluginKind::Commands => {
                let add_command = cx.weak_entity();
                div()
                    .px(px(plugins::SPACE as f32))
                    .child(
                        PushButton::new("panel-add-command", crate::t!("添加命令"))
                            .stretch()
                            .on_click(move |_, window, cx| {
                                let _ = add_command.update(cx, |this, cx| {
                                    this.open_command_dialog(None, window, cx)
                                });
                            }),
                    )
                    .into_any_element()
            }
            PluginKind::Encoding => div().into_any_element(),
        };
        page.child(buttons).into_any_element()
    }

    /// 空列表插图（原版 `m_backLayout`：88×88 图 + T6 文案，上下留白居中）。
    fn render_panel_empty(
        &self,
        kind: PluginKind,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(plugins::SPACE as f32))
            .child(crate::icons::panel_empty_icon(
                kind == PluginKind::Commands,
                window,
            ))
            .child(
                div()
                    .text_size(px(16.))
                    .text_color(p.text().to_hsla())
                    .child(kind.empty_text()),
            )
            .into_any_element()
    }

    /// 搜索结果页（`RemoteManagementSearchPanel` / `CustomCommandSearchRstPanel`）：
    /// 返回键 + “搜索：过滤词”标签 + 结果列表。
    fn render_search_page(
        &self,
        kind: PluginKind,
        filter: &str,
        group: Option<&str>,
        selected: Option<usize>,
        hovered: Option<usize>,
        func_focus: Option<usize>,
        page_seq: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let items = match kind {
            PluginKind::Remote => plugins::remote_search_items(&self.servers, filter, group),
            PluginKind::Commands => plugins::command_search_items(&self.commands, filter),
            PluginKind::Encoding => Vec::new(),
        };
        let p = cx.dtk_palette().clone();
        let label_color = plugins::search_label_color(cx.dtk_is_dark());
        let back_focused = self.panel_back_focus.is_focused(window);
        let back_weak = cx.weak_entity();
        let back_focus = self.panel_back_focus.clone();
        let back = div()
            .id("panel-back")
            .track_focus(&back_focus)
            .focusable()
            .w(px(36.))
            .h(px(36.))
            .rounded(px(8.))
            .when(back_focused, |d| {
                d.border_2().border_color(p.highlight().to_hsla())
            })
            // 原版 IconButton：Enter/Space 点击；Left 发射 preFocus 直接返回。
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space" | "left") {
                    this.back_to_panel(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                IconButton::new("panel-back-button", DtkIcon::from_theme("go-previous"))
                    .circle(false)
                    .on_click(move |_, window, cx| {
                        let _ = back_weak.update(cx, |this, cx| this.back_to_panel(window, cx));
                    }),
            );
        let header = div()
            .flex()
            .items_center()
            .h(px(36.))
            .pl(px(plugins::SPACE as f32))
            .child(back)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .max_w(px(plugins::TEXT_MAX_WIDTH as f32))
                            .text_size(px(15.))
                            .text_ellipsis_middle()
                            .text_color(label_color)
                            .child(plugins::search_label(filter)),
                    ),
            );
        let mut page = div()
            .flex()
            .flex_col()
            .size_full()
            .pt(px(plugins::SPACE as f32))
            .gap(px(plugins::SPACE as f32))
            .child(header);
        let list_id = match kind {
            PluginKind::Remote => "panel-remote-search-list",
            PluginKind::Commands => "panel-command-search-list",
            PluginKind::Encoding => "panel-encoding-search-list",
        };
        let mut column = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(plugins::SPACE as f32));
        for (index, item) in items.iter().enumerate() {
            column = column.child(self.render_panel_item(
                item,
                index,
                kind,
                page_seq,
                selected == Some(index),
                hovered == Some(index),
                func_focus == Some(index),
                window,
                cx,
            ));
        }
        page = page.child(
            div()
                .id((list_id, page_seq))
                .track_focus(&self.panel_list_focus)
                .focusable()
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .px(px(plugins::SPACE as f32))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.panel_list_key(event, window, cx);
                }))
                .child(column),
        );
        page.into_any_element()
    }

    /// 分组页（原版 `ServerConfigGroupPanel`）：返回键 + 固定 172 宽搜索框
    /// （组内服务器 >= 2 才显示）+ 组内服务器列表。
    fn render_group_page(
        &self,
        kind: PluginKind,
        group: &str,
        selected: Option<usize>,
        hovered: Option<usize>,
        func_focus: Option<usize>,
        page_seq: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let items = plugins::remote_group_items(&self.servers, group);
        let p = cx.dtk_palette().clone();
        let back_focused = self.panel_back_focus.is_focused(window);
        let back_weak = cx.weak_entity();
        let back_focus = self.panel_back_focus.clone();
        let back = div()
            .id("panel-group-back")
            .track_focus(&back_focus)
            .focusable()
            .w(px(36.))
            .h(px(36.))
            .rounded(px(8.))
            .when(back_focused, |d| {
                d.border_2().border_color(p.highlight().to_hsla())
            })
            // 原版 IconButton：Enter/Space 点击；Left 发射 preFocus 直接返回。
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space" | "left") {
                    this.back_to_panel(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                IconButton::new("panel-group-back-button", DtkIcon::from_theme("go-previous"))
                    .circle(false)
                    .on_click(move |_, window, cx| {
                        let _ = back_weak.update(cx, |this, cx| this.back_to_panel(window, cx));
                    }),
            );
        let mut header = div()
            .flex()
            .items_center()
            .h(px(36.))
            .gap(px(plugins::SPACE as f32))
            .pl(px(plugins::SPACE as f32))
            .child(back);
        if self.page_search_visible(kind, &PanelPage::Group { name: group.to_string() }) {
            header = header.child(
                div()
                    .w(px(plugins::GROUP_SEARCH_WIDTH as f32))
                    .h(px(line_edit_height_for(cx) as f32))
                    .child(search_edit(&self.panel_search, cx).w_full()),
            );
        }
        let mut column = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(plugins::SPACE as f32));
        for (index, item) in items.iter().enumerate() {
            column = column.child(self.render_panel_item(
                item,
                index,
                kind,
                page_seq,
                selected == Some(index),
                hovered == Some(index),
                func_focus == Some(index),
                window,
                cx,
            ));
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .pt(px(plugins::SPACE as f32))
            .gap(px(plugins::SPACE as f32))
            .child(header)
            .child(
                div()
                    .id(("panel-group-list", page_seq))
                    .track_focus(&self.panel_list_focus)
                    .focusable()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(plugins::SPACE as f32))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        this.panel_list_key(event, window, cx);
                    }))
                    .child(column),
            )
            .into_any_element()
    }

    /// 单个列表条目（原版 `ItemWidget`）：
    /// - 标签行（分组/服务器）：40px 高、透明底、T7 单行；
    /// - 条目/分组：60px（紧凑 52）高、Base+ItemBackground 圆角底；图标 44，
    ///   两行文本（T7/T8），文本宽 138、超出省略；悬停换 ObviousBackground；
    /// - 悬停/选中时显示 20px 功能键（分组箭头/服务器铅笔）和删除键；
    ///   分组箭头常显（原版 `setFuncIcon(Group)` 初始化即 show）。
    fn render_panel_item(
        &self,
        item: &PanelItem,
        index: usize,
        kind: PluginKind,
        page_seq: usize,
        selected: bool,
        hovered: bool,
        func_focused: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        let compact = matches!(cx.dtk_theme().size_mode(), SizeMode::Compact);
        if matches!(item.kind, ItemKind::GroupLabel | ItemKind::ItemLabel) {
            return div()
                .h(px(plugins::LABEL_HEIGHT as f32))
                .w(px(plugins::ITEM_WIDTH as f32))
                .flex()
                .items_center()
                .text_size(px(if compact { 16. } else { 15. }))
                .text_color(p.text().to_hsla())
                .child(
                    div()
                        .max_w(px(plugins::TEXT_MAX_WIDTH as f32))
                        .text_ellipsis()
                        .child(item.title.clone()),
                )
                .into_any_element();
        }
        let height = if compact {
            plugins::ITEM_HEIGHT_COMPACT
        } else {
            plugins::ITEM_HEIGHT
        };
        let icon = match item.kind {
            ItemKind::Group => {
                crate::icons::panel_item_icon("dt_server_group", cx.dtk_is_dark(), 44., window)
            }
            _ => match kind {
                PluginKind::Remote => {
                    crate::icons::panel_item_icon("dt_server", cx.dtk_is_dark(), 44., window)
                }
                PluginKind::Commands => {
                    crate::icons::panel_item_icon("dt_command", cx.dtk_is_dark(), 44., window)
                }
                PluginKind::Encoding => {
                    crate::icons::panel_item_icon("dt_command", cx.dtk_is_dark(), 44., window)
                }
            },
        };
        let hover_bg = p.obvious_background().to_hsla();
        let highlight = p.highlight().to_hsla();
        let group = item.kind == ItemKind::Group;
        let title = item.title.clone();
        let remote = kind == PluginKind::Remote;
        let command = kind == PluginKind::Commands;
        let item_kind = item.kind;

        let weak = cx.weak_entity();
        let focus = self.panel_list_focus.clone();
        let body_title = title.clone();
        let body_group = group;
        let body_kind = kind;
        let body_weak = weak.clone();
        let mut root = div()
            .id(("panel-item", page_seq * 1000 + index))
            .relative()
            .w(px(plugins::ITEM_WIDTH as f32))
            .h(px(height as f32))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(p.item_background().to_hsla())
            .hover(move |s| s.bg(hover_bg))
            .when(selected, move |d| {
                d.border_2().border_color(highlight)
            });
        if remote || command {
            root = root
                .on_hover(cx.listener(move |this, entered: &bool, _, cx| {
                    let target = entered.then_some(index);
                    if let Some(panel) = this.plugin_panel.as_mut() {
                        if panel.hovered != target {
                            panel.hovered = target;
                            cx.notify();
                        }
                    }
                }))
                .on_click(move |_, window, cx| {
                    window.focus(&focus, cx);
                    let _ = body_weak.update(cx, |this, cx| {
                        if let Some(panel) = this.plugin_panel.as_mut() {
                            panel.selected = Some(index);
                            panel.func_focus = None;
                            cx.notify();
                        }
                        match body_kind {
                            // 原版 ListView::itemClicked 直接执行自定义命令。
                            PluginKind::Commands => {
                                this.execute_command(&body_title, window, cx);
                            }
                            PluginKind::Remote if body_group => {
                                // 鼠标点击分组不抢焦点（原版 isFocusOn=false）。
                                this.show_group_page(&body_title, false, window, cx);
                            }
                            PluginKind::Remote => {
                                this.connect_server(&body_title, window, cx);
                            }
                            PluginKind::Encoding => {}
                        }
                    });
                });
        }

        root = root
            .child(
                div()
                    .w(px(60.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon),
            )
            .child(
                div()
                    .w(px(138.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .max_w(px(138.))
                            .text_size(px(if compact { 16. } else { 15. }))
                            .text_ellipsis()
                            .child(item.title.clone()),
                    )
                    .child(
                        div()
                            .max_w(px(138.))
                            .text_size(px(if compact { 15. } else { 14. }))
                            .text_color(p.text_tips().to_hsla())
                            .text_ellipsis()
                            .child(item.subtitle.clone()),
                    ),
            );
        if (remote || command) && (hovered || selected || group || func_focused) {
            // 功能键：分组是箭头（打开分组），服务器/自定义命令是铅笔（编辑）。
            let func_icon = if group {
                crate::icons::panel_action_icon("dt_arrow_right", cx.dtk_is_dark(), 20., window)
            } else {
                crate::icons::panel_action_icon("dt_edit", cx.dtk_is_dark(), 20., window)
            };
            let func_weak = weak.clone();
            let func_title = title.clone();
            let func_hover = p.obvious_background().to_hsla();
            let func_kind = kind;
            // Right 把焦点落到功能键时画 DTK 焦点框（原版 setFocus 效果）。
            let func_ring = func_focused.then_some(highlight);
            root = root.child(
                div()
                    .absolute()
                    .right(px(26.))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id(("panel-item-func", page_seq * 1000 + index))
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .when_some(func_ring, |d, ring| {
                                d.border_1().border_color(ring)
                            })
                            .hover(move |s| s.bg(func_hover))
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                let _ = func_weak.update(cx, |this, cx| {
                                    if group {
                                        this.open_group_dialog(&func_title, window, cx);
                                    } else if func_kind == PluginKind::Commands {
                                        this.open_command_dialog(
                                            Some(func_title.clone()),
                                            window,
                                            cx,
                                        );
                                    } else {
                                        this.open_server_dialog(
                                            Some(func_title.clone()),
                                            window,
                                            cx,
                                        );
                                    }
                                });
                            })
                            .child(func_icon),
                    ),
            );
        }
        if (remote || command) && (hovered || selected || func_focused) {
            let delete_weak = weak.clone();
            let delete_title = title.clone();
            let delete_kind = kind;
            let delete_hover = p.obvious_background().to_hsla();
            root = root.child(
                div()
                    .absolute()
                    .right(px(2.))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id(("panel-item-delete", page_seq * 1000 + index))
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(delete_hover))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let _ = delete_weak.update(cx, |this, cx| {
                                    this.request_delete(
                                        delete_kind,
                                        item_kind,
                                        &delete_title,
                                        cx,
                                    );
                                });
                            })
                            .child(crate::icons::panel_action_icon(
                                "edit-delete",
                                cx.dtk_is_dark(),
                                20.,
                                window,
                            )),
                    ),
            );
        }
        root.into_any_element()
    }

    /// 原版 `PageSearchBar`（DFloatingWidget）：382×62（含 6px 阴影边距），
    /// 停在终端区右上角；body 透明，只有阴影 + 搜索框 + 上/下按钮。
    /// 搜索框 264×36；两个 36×36 非 flat 方形图标按钮；输入不自动查找。
    fn render_search_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.dtk_palette().clone();
        let mode = cx.dtk_theme().size_mode();
        let compact = matches!(mode, SizeMode::Compact);
        let (bar_w, bar_h, shadow_margin, margins, spacing, btn_w, btn_h, icon) = if compact {
            // 紧凑：363×40，阴影边距 3，内容边距 11/0/10/0，间距 9，按钮 24×22。
            (
                363.0f32, 40.0f32, 3.0f32, (11.0f32, 0.0f32, 10.0f32, 0.0f32), 9.0f32,
                24.0f32, 22.0f32, 12.0f32,
            )
        } else {
            (
                plugins::FIND_BAR_WIDTH as f32,
                plugins::FIND_BAR_HEIGHT as f32,
                6.0f32,
                (7.0f32, 7.0f32, 7.0f32, 7.0f32),
                10.0f32,
                plugins::COMMON_HEIGHT as f32,
                plugins::COMMON_HEIGHT as f32,
                16.0f32,
            )
        };
        let input = search_edit(&self.search_input, cx);
        let input = if self.find_alert {
            // 原版 `setNoMatchAlert`：DAlertControl 把输入底色切成告警色。
            input.bg(alert_background(&p).to_hsla())
        } else {
            input
        };
        div()
            .id("find-bar")
            // 同右侧面板：浮动条本体要挡住下层终端的点击，否则点空白处
            // 会穿透并触发终端左键收起查找栏。
            .occlude()
            .absolute()
            .right(px(0.))
            .top(px(0.))
            .w(px(bar_w))
            .h(px(bar_h))
            .shadow(vec![floating_box_shadow(mode)])
            .p(px(shadow_margin))
            .opacity(0.9)
            .child(
                div()
                    .flex()
                    .items_center()
                    .size_full()
                    .pl(px(margins.0))
                    .pr(px(margins.2))
                    .pt(px(margins.1))
                    .pb(px(margins.3))
                    .gap(px(spacing))
                    .child(div().flex_1().min_w(px(0.)).child(input))
                    .child(
                        div()
                            .w(px(btn_w))
                            .h(px(btn_h))
                            .child(
                                IconButton::new("find-prev", DtkIcon::from_theme("go-up"))
                                    .flat(false)
                                    .circle(false)
                                    .icon_size(px(icon))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.run_find(true, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .w(px(btn_w))
                            .h(px(btn_h))
                            .child(
                                IconButton::new("find-next", DtkIcon::from_theme("go-down"))
                                    .flat(false)
                                    .circle(false)
                                    .icon_size(px(icon))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.run_find(false, cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_pane_node(
        &self,
        node: &SplitNode<Entity<Terminal>>,
        path: &[usize],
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
        // `.flex()` 不能少：display 默认是 Block，子窗格会按块级流排成
        // 全宽、零高并叠在同一原点（分屏后整页空白的根因）。
        let vertical = node.vertical;
        let mut container = div().flex().flex_1().min_w(px(0.)).min_h(px(0.));
        if vertical {
            container = container.flex_row();
        } else {
            container = container.flex_col();
        }
        if node.children.len() == 2 {
            // 原版 QSplitter：两个子窗格按 setSizes 比例分配，handle 宽 1px。
            let ratio = node.ratio.clamp(0.05, 0.95);
            let span = node_span_px(node, cx).max(1.0);
            let tab = self.active_tab;
            let drag_path = path.to_vec();
            let pointer_path = path.to_vec();
            let mut first = div()
                .flex()
                .flex_grow(ratio)
                .flex_basis(px(0.))
                .flex_shrink_1()
                .min_w(px(0.))
                .min_h(px(0.));
            first = first.child(self.render_pane_node(&node.children[0], &{
                let mut p = path.to_vec();
                p.push(0);
                p
            }, window, cx));
            let mut second = div()
                .flex()
                .flex_grow(1.0 - ratio)
                .flex_basis(px(0.))
                .flex_shrink_1()
                .min_w(px(0.))
                .min_h(px(0.));
            second = second.child(self.render_pane_node(&node.children[1], &{
                let mut p = path.to_vec();
                p.push(1);
                p
            }, window, cx));
            let highlight = cx.dtk_palette().highlight().to_hsla();
            let mut divider = div()
                .id(SharedString::from(format!(
                    "split-handle-{tab}-{pointer_path:?}"
                )))
                .flex_shrink_0()
                // 1px 的分屏线必须显式 occlude：gpui 只有 id 不生成 hitbox，
                // 否则按下事件会穿透到左右终端的文本选区。
                .occlude()
                .bg(highlight)
                .cursor(if vertical {
                    CursorStyle::ResizeLeftRight
                } else {
                    CursorStyle::ResizeUpDown
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                        // 1px 的 handle 与原版一致；命中后由窗口根节点继续
                        // 接收 move/up（指针离开 handle 也不会丢拖动）。
                        this.split_drag = Some(SplitDrag {
                            tab,
                            path: drag_path.clone(),
                            vertical,
                            start_pos: if vertical {
                                event.position.x.as_f32()
                            } else {
                                event.position.y.as_f32()
                            },
                            start_ratio: ratio,
                            span,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
            divider = if vertical {
                divider.w(px(1.)).h_full()
            } else {
                divider.h(px(1.)).w_full()
            };
            container = container.child(first).child(divider).child(second);
            return container.into_any_element();
        }
        // 正常树只有两个孩子；保留通用分支兜底。
        for (index, child) in node.children.iter().enumerate() {
            let mut p = path.to_vec();
            p.push(index);
            container = container.child(self.render_pane_node(child, &p, window, cx));
        }
        container
            .gap(px(1.))
            .bg(cx.dtk_palette().highlight().to_hsla())
            .into_any_element()
    }

    /// 原版 DSettingsDialog 等价界面（dtkwidget `dsettingsdialog.cpp` /
    /// `private/settings/content.cpp`）：
    /// - 顶部 40px 标题栏（图标 + 关闭按钮）；
    /// - 左侧 190px 侧栏列出顶级/二级分组，点击滚动到对应标题；
    /// - 右侧可滚动内容：分组标题（带分隔线）、子分组标题、设置行
    ///   （标签 2/5 + 控件 3/5；复选框文字即标签）；
    /// - 底部“恢复默认”（`settings->reset()`）。
    ///
    /// 与原版一致没有确定/取消：控件改动即时写回（`apply_settings_live`），
    /// 文本框在 Enter / 关闭对话框时提交（等价 QLineEdit editingFinished）。
    fn render_settings_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.dtk_palette().clone();
        // 原版按 `hasComposite()` 隐藏透明度/背景模糊（service.cpp），
        // debuginfod URLs 跟随 enable_debuginfod 显隐。
        let visibility = settings_ui::Visibility {
            composite: dtk_gpui::widgets::window_effects::has_composite(),
            debuginfod_urls: self.settings.enable_debuginfod,
        };
        let layout = settings_ui::layout(visibility);
        let offset = self.settings_scroll.read(cx).offset as f32;
        let content_width = settings_ui::DIALOG_WIDTH
            - settings_ui::NAV_WIDTH
            - 2.0 * settings_ui::CONTENT_MARGIN;
        let view_height = settings_ui::DIALOG_HEIGHT
            - settings_ui::HEADER_HEIGHT
            - 2.0 * settings_ui::CONTENT_MARGIN;
        // 侧栏包含原版分组和追加在内容末尾的「集成」大项。
        let nav = settings_ui::nav_entries(&layout);
        // 点击过的项优先（点击时已直接选中）；否则按内容滚动偏移推导。
        let current_nav = self.settings_nav.unwrap_or_else(|| {
            settings_ui::nav_index_for_offset(&nav, offset, view_height)
        });

        let status = {
            let base = match &self.herdr_version {
                Some(version) => format!("{} · herdr {}", self.herdr_status.label(), version),
                None => self.herdr_status.label().to_string(),
            };
            match &self.herdr_error {
                Some(error) => format!("{base} · {error}"),
                None => base,
            }
        };
        let integration_rows = settings_ui::integration_rows(self.herdr.enabled, &status);
        let integration_height =
            settings_ui::integration_group_height(integration_rows.len());

        let mut content = div().flex().flex_col().w_full();
        for group in &layout.groups {
            content = content.child(self.render_settings_group(group, cx));
        }
        content = content
            .child(self.render_integration_group(&integration_rows, cx))
            .child(self.render_settings_reset(cx));
        let scroll = ScrollArea::new(
            "settings-scroll",
            &self.settings_scroll,
            view_height as f64,
            (layout.total_height + integration_height) as f64,
        )
        .width(content_width as f64)
        .child(content);

        let header = div()
            .h(px(settings_ui::HEADER_HEIGHT))
            .flex()
            .items_center()
            .px(px(12.))
            .gap(px(8.))
            .border_b_1()
            .border_color(p.frame_border().to_hsla())
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text_title().to_hsla())
                    .child(crate::t!("设置")),
            )
            .child(div().flex_1())
            .child(
                IconButton::new("settings-close", DtkIcon::from_theme("window-close")).on_click(
                    cx.listener(|this, _, window, cx| {
                        // 关窗等价原版焦点离开输入框：先提交全部文本项。
                        this.flush_settings_inputs(cx);
                        this.dialog = None;
                        this.focus_active_terminal(window, cx);
                        window.refresh();
                        cx.notify();
                    }),
                ),
            );

        let body = div()
            .w(px(settings_ui::DIALOG_WIDTH))
            .h(px(settings_ui::DIALOG_HEIGHT))
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_settings_sidebar(&nav, current_nav, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .p(px(settings_ui::CONTENT_MARGIN))
                            .child(scroll),
                    ),
            );
        self.modal(cx, "settings-dialog", body).into_any_element()
    }

    /// 快捷键冲突提示（原版 `Service::showShortcutConflictMsgbox`）：
    /// 警告图标 + “快捷键<红色按键>已被占用，请重新设置” + 单个“确定”按钮。
    fn render_shortcut_conflict(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(conflict) = self.shortcut_conflict.as_ref() else {
            return div().into_any_element();
        };
        let p = cx.dtk_palette().clone();
        let mut message = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .w_full()
            .pt(px(12.))
            .text_size(px(14.))
            .text_color(p.text().to_hsla());
        if !conflict.before.is_empty() {
            message = message.child(conflict.before);
        }
        // 原版用 `rgba(255, 87, 54, 1)` 高亮冲突的按键。
        message = message.child(
            div()
                // 原版 rgba(255, 87, 54, 1) ≈ hsl(9.85°, 100%, 60.6%)。
                .text_color(hsla(9.8507 / 360.0, 1.0, 0.6059, 1.0))
                .child(conflict.key.clone()),
        );
        message = message.child(conflict.after);
        let dialog = Dialog::new("shortcut-conflict-dialog")
            .icon(DtkIcon::from_theme("dialog-warning").size(px(28.)))
            .content(message)
            .button(DialogButton::new("shortcut-conflict-ok", crate::t!("确定")).on_click(
                cx.listener(|this, _, _, cx| {
                    this.shortcut_conflict = None;
                    cx.notify();
                }),
            ))
            .on_close(cx.listener(|this, _, _, cx| {
                this.shortcut_conflict = None;
                cx.notify();
            }));
        self.modal(cx, "shortcut-conflict-layer", dialog)
            .into_any_element()
    }

    fn render_settings_sidebar(
        &self,
        nav: &[settings_ui::NavEntry],
        current: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        let mut column = div()
            .w(px(settings_ui::NAV_WIDTH))
            .h_full()
            .py(px(8.))
            .flex()
            .flex_col();
        for (index, entry) in nav.iter().enumerate() {
            let selected = index == current;
            let weak = cx.weak_entity();
            let target = entry.offset as f64;
            column = column.child(
                div()
                    .id(("settings-nav", index))
                    .h(px(36.))
                    .mx(px(8.))
                    .flex()
                    .items_center()
                    .pl(px(if entry.level == 1 { 2.0 } else { 22.0 }))
                    .pr(px(8.))
                    .text_size(px(if entry.level == 1 {
                        settings_ui::NAV_L1_FONT_SIZE
                    } else {
                        settings_ui::NAV_L2_FONT_SIZE
                    }))
                    .when(entry.level == 1, |d| d.font_weight(FontWeight::MEDIUM))
                    // 原版导航选中项是实心高亮底 + 高亮前景色文字
                    // （navigationdelegate.cpp 直接画选中态）。
                    .when(selected, |d| {
                        d.rounded(px(6.)).bg(p.highlight().to_hsla())
                    })
                    .text_color(if selected {
                        p.highlighted_text().to_hsla()
                    } else {
                        p.text().to_hsla()
                    })
                    .child(crate::i18n::tr(entry.label))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            // 直接选中点击项：滚动偏移会被 ScrollArea 夹取，
                            // 靠后的分组无法只凭偏移推导出来。
                            this.settings_nav = Some(index);
                            this.settings_nav_offset = Some(target);
                            this.settings_scroll.update(cx, |state, cx| {
                                state.offset = target;
                                cx.notify();
                            });
                            cx.notify();
                        });
                    }),
            );
        }
        column.into_any_element()
    }

    fn render_settings_group(
        &self,
        layout: &settings_ui::GroupLayout,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        let mut group = div()
            .h(px(layout.height))
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(settings_ui::TITLE_L1_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(settings_ui::TITLE_L1_FONT_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text_title().to_hsla())
                            .child(crate::i18n::tr(layout.group.label)),
                    )
                    .child(div().flex_1().h(px(1.)).bg(p.frame_border().to_hsla())),
            )
            .child(div().h(px(settings_ui::BLOCK_GAP)));
        for subgroup in &layout.subgroups {
            let mut rows = div().w_full().flex().flex_col();
            for row in &subgroup.rows {
                rows = rows.child(self.render_settings_row(row, cx));
            }
            group = group.child(
                div()
                    .h(px(subgroup.height))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(settings_ui::TITLE_L2_HEIGHT))
                            .flex()
                            .items_center()
                            .pl(px(10.))
                            .text_size(px(settings_ui::TITLE_L2_FONT_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text_title().to_hsla())
                            .child(crate::i18n::tr(subgroup.subgroup.label)),
                    )
                    .child(div().h(px(settings_ui::BLOCK_GAP)))
                    .child(rows),
            );
        }
        group.into_any_element()
    }

    /// gpterm 扩展的「集成」分组（不在原版 DSettings 里，追加在内容区最后）。
    fn render_integration_group(
        &self,
        rows: &[settings_ui::IntegrationRow],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        let height = settings_ui::integration_group_height(rows.len());
        let mut rows_el = div().w_full().flex().flex_col();
        for row in rows {
            rows_el = rows_el.child(self.render_integration_row(row, cx));
        }
        div()
            .h(px(height))
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(settings_ui::TITLE_L1_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(settings_ui::TITLE_L1_FONT_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text_title().to_hsla())
                            .child(crate::i18n::tr(settings_ui::INTEGRATION_GROUP_LABEL)),
                    )
                    .child(div().flex_1().h(px(1.)).bg(p.frame_border().to_hsla())),
            )
            .child(div().h(px(settings_ui::BLOCK_GAP)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(settings_ui::TITLE_L2_HEIGHT))
                            .flex()
                            .items_center()
                            .pl(px(10.))
                            .text_size(px(settings_ui::TITLE_L2_FONT_SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text_title().to_hsla())
                            .child(crate::i18n::tr(settings_ui::INTEGRATION_SUBGROUP_LABEL)),
                    )
                    .child(div().h(px(settings_ui::BLOCK_GAP)))
                    .child(rows_el),
            )
            .into_any_element()
    }

    fn render_integration_row(
        &self,
        row: &settings_ui::IntegrationRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        let mut card = div()
            .h_full()
            .w_full()
            .flex()
            .items_center()
            .px(px(10.))
            .rounded(px(8.))
            .bg(p.base().to_hsla());
        match row.kind {
            settings_ui::IntegrationRowKind::Toggle => card = card.child(
                CheckBox::new("integration-herdr-enabled")
                    .label(row.label.clone())
                    .checked(row.checked)
                    .on_change(cx.listener(|this, checked, window, cx| {
                        this.set_herdr_enabled(*checked, window, cx);
                        cx.notify();
                    })),
            ),
            settings_ui::IntegrationRowKind::Status => {
                card = card
                    .gap(px(8.))
                    .child(
                        div()
                            .w(px(200.))
                            .text_color(p.text().to_hsla())
                            .child(row.label.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .items_center()
                            .text_color(p.text().to_hsla())
                            .child(row.detail.clone()),
                    );
            }
        }
        // 行槽固定 ROW_HEIGHT，卡片上下各 1px，相邻行之间留 2px。
        div()
            .h(px(settings_ui::ROW_HEIGHT))
            .w_full()
            .py(px(1.))
            .child(card)
            .into_any_element()
    }

    fn render_settings_row(
        &self,
        row: &'static settings_ui::Row,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        let mut card = div()
            .h_full()
            .w_full()
            .flex()
            .items_center()
            .px(px(10.))
            .rounded(px(8.))
            .bg(p.base().to_hsla());
        match row.kind {
            // 复选框行没有左侧标签：QCheckBox 自带文字，铺满整行（原版
            // createCheckboxOptionHandle 返回 (checkbox, nullptr)）。
            RowKind::Checkbox => card = card.child(self.render_settings_checkbox(row, cx)),
            _ => {
                card = card
                    .gap(px(8.))
                    .child(
                        div()
                            .w(px(200.))
                            .text_color(p.text().to_hsla())
                            .child(crate::i18n::tr(row.label)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .items_center()
                            .child(self.render_settings_control(row, cx)),
                    );
            }
        }
        // 行槽固定 ROW_HEIGHT，卡片上下各 1px，相邻行之间留 2px
        //（原版 DBackgroundGroup itemSpacing=1 的视觉近似）。
        div()
            .h(px(settings_ui::ROW_HEIGHT))
            .w_full()
            .py(px(1.))
            .child(card)
            .into_any_element()
    }

    fn render_settings_checkbox(
        &self,
        row: &'static settings_ui::Row,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let checked = match row.key {
            "basic.interface.blurred_background" => self.settings.blurred_background,
            "advanced.cursor.cursor_blink" => self.settings.cursor_blink,
            "advanced.cursor.auto_copy_selection" => self.settings.auto_copy_selection,
            "advanced.cursor.set_cursor_position" => self.settings.set_cursor_position,
            "advanced.scroll.scroll_on_key" => self.settings.scroll_on_key,
            "advanced.scroll.scroll_on_output" => self.settings.scroll_on_output,
            "advanced.scroll.zoom_on_ctrl_scrollwheel" => self.settings.ctrl_scroll_zoom,
            "advanced.scroll.opacity_on_ctrl_shift_updown" => {
                self.settings.opacity_on_ctrl_shift_updown
            }
            "advanced.window.auto_hide_raytheon_window" => {
                self.settings.window_auto_hide_raytheon
            }
            "advanced.window.restore_session" => self.settings.restore_session,
            "advanced.shell.enable_ctrl_flow" => self.settings.enable_ctrl_flow,
            "advanced.debuginfod.enable_debuginfod" => self.settings.enable_debuginfod,
            _ => false,
        };
        let key = row.key;
        CheckBox::new(key)
            .label(crate::i18n::tr(row.label))
            .checked(checked)
            .on_change(cx.listener(move |this, checked, _, cx| {
                match key {
                    "basic.interface.blurred_background" => {
                        this.settings.blurred_background = *checked
                    }
                    "advanced.cursor.cursor_blink" => this.settings.cursor_blink = *checked,
                    "advanced.cursor.auto_copy_selection" => {
                        this.settings.auto_copy_selection = *checked
                    }
                    "advanced.cursor.set_cursor_position" => {
                        this.settings.set_cursor_position = *checked
                    }
                    "advanced.scroll.scroll_on_key" => this.settings.scroll_on_key = *checked,
                    "advanced.scroll.scroll_on_output" => {
                        this.settings.scroll_on_output = *checked
                    }
                    "advanced.scroll.zoom_on_ctrl_scrollwheel" => {
                        this.settings.ctrl_scroll_zoom = *checked
                    }
                    "advanced.scroll.opacity_on_ctrl_shift_updown" => {
                        this.settings.opacity_on_ctrl_shift_updown = *checked
                    }
                    "advanced.window.auto_hide_raytheon_window" => {
                        this.settings.window_auto_hide_raytheon = *checked
                    }
                    "advanced.window.restore_session" => {
                        this.settings.restore_session = *checked
                    }
                    "advanced.shell.enable_ctrl_flow" => {
                        this.settings.enable_ctrl_flow = *checked
                    }
                    "advanced.debuginfod.enable_debuginfod" => {
                        this.settings.enable_debuginfod = *checked;
                        // URLs 行显隐由布局实时重算；滚动偏移超出新高度时
                        // ScrollArea 渲染会自行钳制，这里不必改写。
                    }
                    _ => {}
                }
                this.apply_settings_live(cx);
            }))
            .into_any_element()
    }

    fn render_settings_control(
        &self,
        row: &'static settings_ui::Row,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        match row.kind {
            RowKind::OpacitySlider => {
                let value = match self.inputs.opacity.read(cx).value() {
                    SliderValue::Single(v) => v,
                    SliderValue::Range(a, _) => a,
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(Slider::new(&self.inputs.opacity).length(240.0))
                    .child(
                        div()
                            .w(px(48.))
                            .text_color(p.text().to_hsla())
                            .child(format!("{}%", value.round() as i32)),
                    )
                    .into_any_element()
            }
            RowKind::FontCombo => {
                ComboBox::new("settings-font", &self.inputs.font)
                    .width(240.0)
                    .into_any_element()
            }
            RowKind::ShellCombo => ComboBox::new("settings-shell", &self.inputs.shell)
                .width(240.0)
                .into_any_element(),
            RowKind::WindowModeCombo => {
                ComboBox::new("settings-window-mode", &self.inputs.window_mode)
                    .width(240.0)
                    .into_any_element()
            }
            RowKind::Spin { min, max, .. } => {
                let input = if row.key == "advanced.scroll.history_size" {
                    &self.inputs.history
                } else {
                    &self.inputs.font_size
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(dialog_field(input, 100., cx))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.text_tips().to_hsla())
                            .child(format!("{min}–{max}")),
                    )
                    .into_any_element()
            }
            RowKind::TabTitle { remote } => {
                let which = usize::from(remote);
                let input = if remote {
                    &self.inputs.remote_title
                } else {
                    &self.inputs.tab_title
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(dialog_field(input, 170., cx))
                    .child(
                        PushButton::new(if remote {
                            "settings-insert-remote"
                        } else {
                            "settings-insert-normal"
                        }, crate::t!("插入"))
                        .on_click(cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                            let position = click_event_position(event);
                            this.open_popup(PopupKind::InsertSettings(which), position, cx);
                        })),
                    )
                    .into_any_element()
            }
            RowKind::Shortcut => {
                // 原版 KeySequenceEdit：点击进入录制态，按一个组合键后提交
                // （Esc 取消 / Backspace 清空由窗口侧处理）。
                let name = shortcuts::config_name(row.key);
                match self.inputs.shortcuts.get(&name) {
                    Some(state) => div()
                        .w(px(260.))
                        // 行键在设置表里唯一，直接用作元素 id。
                        .child(KeySequenceEdit::new(row.key, state))
                        .into_any_element(),
                    None => div().into_any_element(),
                }
            }
            RowKind::CursorShape => SegmentedControl::new(
                "settings-cursor-shape",
                &self.inputs.cursor_shape,
            )
            .width(260.)
            .into_any_element(),
            RowKind::LineEdit => {
                let input = if row.key == "advanced.debuginfod.debuginfod_urls" {
                    &self.inputs.debuginfod_urls
                } else {
                    &self.inputs.special_chars
                };
                dialog_field(input, 260., cx).into_any_element()
            }
            RowKind::QuakeSlider => div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.text_tips().to_hsla())
                        .child(crate::t!("快速")),
                )
                .child(Slider::new(&self.inputs.quake).length(200.0).ticks(8))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.text_tips().to_hsla())
                        .child(crate::t!("慢速")),
                )
                .into_any_element(),
            RowKind::Checkbox => div().into_any_element(),
        }
    }

    fn render_settings_reset(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .h(px(settings_ui::RESET_HEIGHT))
            .w_full()
            .flex()
            .items_start()
            .pt(px(20.))
            .child(
                div()
                    .max_w(px(settings_ui::RESET_MAX_WIDTH))
                    .child(PushButton::new("settings-reset", crate::t!("恢复默认")).on_click(
                        cx.listener(|this, _, window, cx| this.reset_settings(window, cx)),
                    )),
            )
            .into_any_element()
    }

    fn render_help_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let lines = [
            crate::t!("新建标签页      Ctrl+Shift+T"),
            crate::t!("关闭标签页      Alt+W"),
            crate::t!("复制            Ctrl+Shift+C"),
            crate::t!("粘贴            Ctrl+Shift+V"),
            crate::t!("查找            Ctrl+Alt+F"),
            crate::t!("新建水平分屏    Ctrl+Shift+H"),
            crate::t!("新建垂直分屏    Ctrl+Shift+J"),
            crate::t!("重命名标题      F2"),
            crate::t!("全屏            F11"),
            crate::t!("设置            菜单 → 设置"),
        ];
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(18.))
            .w(px(460.))
            .child(div().text_xl().child(crate::t!("快捷键")));
        for line in lines {
            body = body.child(div().child(line));
        }
        body = body.child(
            div().flex().justify_end().mt(px(10.)).child(
                PushButton::new("help-close", crate::t!("关闭")).on_click(cx.listener(|this, _, _, cx| {
                    this.dialog = None;
                    cx.notify();
                })),
            ),
        );
        self.modal(cx, "help-dialog", body).into_any_element()
    }

    /// 原版 `TabRenameDlg`：普通/远程两行“标题格式 + 插入”，取消/确定。
    /// 卡片沿用本仓设置对话框的样式（DDialog 外观统一随 M5 的 DSettings 细化）。
    fn render_rename_dialog(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let normal = self.rename_normal.clone();
        let remote = self.rename_remote.clone();
        let confirm_weak = cx.weak_entity();
        let normal_input = normal.clone();
        let remote_input = remote.clone();
        let normal_insert_weak = cx.weak_entity();
        let remote_insert_weak = cx.weak_entity();
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(18.))
            .w(px(459.))
            .child(div().text_xl().child(crate::t!("重命名标题")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().w(px(120.)).child(crate::t!("标签标题格式")))
                    .child(dialog_field(&normal, 172., cx))
                    .child(
                        PushButton::new("rename-insert-normal", crate::t!("插入")).on_click(
                            move |event: &gpui_kit::ClickEvent, _, cx| {
                                let position = click_event_position(event);
                                let _ = normal_insert_weak.update(cx, |this, cx| {
                                    this.open_popup(PopupKind::Insert(0), position, cx);
                                });
                            },
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().w(px(120.)).child(crate::t!("远程标签标题格式")))
                    .child(dialog_field(&remote, 172., cx))
                    .child(
                        PushButton::new("rename-insert-remote", crate::t!("插入")).on_click(
                            move |event: &gpui_kit::ClickEvent, _, cx| {
                                let position = click_event_position(event);
                                let _ = remote_insert_weak.update(cx, |this, cx| {
                                    this.open_popup(PopupKind::Insert(1), position, cx);
                                });
                            },
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .mt(px(10.))
                    .child(
                        PushButton::new("rename-cancel", crate::t!("取消")).on_click(cx.listener(
                            |this, _, window, cx| {
                                this.dialog = None;
                                this.popup_menu = None;
                                // 对话框关闭后焦点还给当前工作区（QDialog
                                // 关闭时把焦点交回父窗口）。
                                this.focus_active_terminal(window, cx);
                                cx.notify();
                            },
                        )),
                    )
                    .child(PushButton::suggest("rename-confirm", crate::t!("确定")).on_click(
                        move |_, window, cx| {
                            let normal = normal_input.read(cx).value().to_string();
                            let remote = remote_input.read(cx).value().to_string();
                            let _ = confirm_weak.update(cx, |this, cx| {
                                if let Some(tab) = this.tabs.get(index) {
                                    let terminal = tab.active_terminal();
                                    terminal.update(cx, |term, cx| {
                                        term.rename_tab_format(normal, remote, cx)
                                    });
                                }
                                this.dialog = None;
                                this.popup_menu = None;
                                this.focus_active_terminal(window, cx);
                                cx.notify();
                            });
                        },
                    )),
            );
        self.modal(cx, "rename-dialog", body).into_any_element()
    }

    /// 自定义主题编辑对话框（原版 `CustomThemeSettingDialog`）：
    /// 439×113 预览区 + 标题风格单选 + 前景/背景/PS1/PS2 四色 + 取消/确定。
    fn render_custom_theme_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(editor) = self.custom_theme.as_ref() else {
            return div().into_any_element();
        };
        let draft = &editor.draft;
        let dark_ui = cx.dtk_theme().color_type().is_dark();
        let title_color = if dark_ui {
            theme::Rgb::new(192, 198, 212)
        } else {
            theme::Rgb::new(0, 26, 46)
        };
        let frame_border = cx.dtk_palette().frame_border().to_hsla();
        // ColorPushButton 边框：深色 20% 白 / 浅色 5% 黑。
        let swatch_border = if dark_ui {
            hsla(0.0, 0.0, 1.0, 0.2)
        } else {
            hsla(0.0, 0.0, 0.0, 0.05)
        };
        let scheme = &draft.scheme;

        // 预览区：标题栏图片 + 终端背景 + PS1/前景/PS2 演示文本
        //（原版 ThemePreviewArea 的 439×113 布局与示例文案）。
        let preview = div()
            .flex()
            .flex_col()
            .w(px(439.))
            .h(px(113.))
            .rounded(px(8.))
            .border_1()
            .border_color(frame_border)
            .overflow_hidden()
            .child(crate::icons::headbar(scheme.light_ui, window, cx))
            .child(
                div()
                    .flex_1()
                    .bg(scheme.background.hsla())
                    .flex()
                    .flex_row()
                    .items_start()
                    .pt(px(10.))
                    .pl(px(10.))
                    .font_family("Menlo")
                    .text_size(px(11.))
                    .child(
                        div()
                            .w(px(90.))
                            .text_color(scheme.colors[10].hsla())
                            .child("hyde@hyde-PC"),
                    )
                    .child(
                        div()
                            .w(px(5.))
                            .text_color(scheme.foreground.hsla())
                            .child(":"),
                    )
                    .child(
                        div()
                            .w(px(65.))
                            .text_color(scheme.colors[12].hsla())
                            .child("~/Desktop "),
                    )
                    .child(
                        div()
                            .text_color(scheme.foreground.hsla())
                            .child("$  sudo  apt  install  gpterm"),
                    ),
            );

        let light_weak = cx.weak_entity();
        let dark_weak = cx.weak_entity();
        let style_row = div()
            .flex()
            .flex_row()
            .items_center()
            .mt(px(28.))
            .child(div().w(px(90.)).child(crate::t!("主题风格：")))
            .child(div().w(px(30.)))
            .child(div().w(px(74.)).child(
                RadioButton::new("custom-theme-style-light")
                    .label(crate::t!("浅色"))
                    .checked(draft.light_ui())
                    .on_change(move |checked, _, cx| {
                        if !*checked {
                            return;
                        }
                        let _ = light_weak.update(cx, |this, cx| {
                            if let Some(editor) = this.custom_theme.as_mut() {
                                editor.draft.set_light_ui(true);
                            }
                            cx.notify();
                        });
                    }),
            ))
            .child(div().w(px(24.)))
            .child(div().w(px(74.)).child(
                RadioButton::new("custom-theme-style-dark")
                    .label(crate::t!("深色"))
                    .checked(!draft.light_ui())
                    .on_change(move |checked, _, cx| {
                        if !*checked {
                            return;
                        }
                        let _ = dark_weak.update(cx, |this, cx| {
                            if let Some(editor) = this.custom_theme.as_mut() {
                                editor.draft.set_light_ui(false);
                            }
                            cx.notify();
                        });
                    }),
            ));

        // 四色按钮：外框 34×34 + 内缩 2px 色块（原版 ColorPushButton 28×28）。
        let swatch_weak = cx.weak_entity();
        let swatch = |id: &'static str, target: theme::CustomColor, color: theme::Rgb| {
            let weak = swatch_weak.clone();
            div()
                .id(id)
                .w(px(34.))
                .h(px(34.))
                .rounded(px(8.))
                .border_1()
                .border_color(swatch_border)
                .p(px(2.))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if let Some(editor) = this.custom_theme.as_mut() {
                            editor.picking = Some(target);
                        }
                        cx.notify();
                    });
                })
                .child(div().size_full().rounded(px(6.)).bg(color.hsla()))
        };
        let color_rows = div()
            .flex()
            .flex_col()
            .mt(px(12.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(div().w(px(114.)).child(crate::t!("前景色：")))
                    .child(swatch(
                        "custom-theme-foreground",
                        theme::CustomColor::Foreground,
                        draft.color(theme::CustomColor::Foreground),
                    ))
                    .child(div().w(px(62.)))
                    .child(div().w(px(114.)).child(crate::t!("背景色：")))
                    .child(swatch(
                        "custom-theme-background",
                        theme::CustomColor::Background,
                        draft.color(theme::CustomColor::Background),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .mt(px(14.))
                    .child(div().w(px(114.)).child(crate::t!("提示符PS1：")))
                    .child(swatch(
                        "custom-theme-ps1",
                        theme::CustomColor::Ps1,
                        draft.color(theme::CustomColor::Ps1),
                    ))
                    .child(div().w(px(62.)))
                    .child(div().w(px(114.)).child(crate::t!("提示符PS2：")))
                    .child(swatch(
                        "custom-theme-ps2",
                        theme::CustomColor::Ps2,
                        draft.color(theme::CustomColor::Ps2),
                    )),
            );

        let close_weak = cx.weak_entity();
        let cancel_weak = cx.weak_entity();
        let confirm_weak = cx.weak_entity();
        let body = div()
            .flex()
            .flex_col()
            .w(px(459.))
            .pb(px(11.))
            .child(
                // 标题栏：50 高，左侧留 50 占位（原版 logo 标签未设 pixmap），
                // 标题居中，关闭按钮右侧。
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h(px(50.))
                    .child(div().w(px(50.)).h(px(50.)))
                    .child(
                        div()
                            .flex_1()
                            .text_center()
                            .text_size(px(14.))
                            .text_color(title_color.hsla())
                            .child(crate::t!("自定义主题")),
                    )
                    .child(
                        IconButton::new("custom-theme-close", DtkIcon::from_theme("window-close"))
                            .on_click(move |_, _, cx| {
                                let _ = close_weak
                                    .update(cx, |this, cx| this.cancel_custom_theme_dialog(cx));
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px(px(10.))
                    .child(preview)
                    .child(style_row)
                    .child(color_rows)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .gap(px(9.))
                            .mt(px(18.))
                            .child(
                                div().w(px(209.)).flex().child(
                                    PushButton::new("custom-theme-cancel", crate::t!("取 消"))
                                        .stretch()
                                        .on_click(move |_, _, cx| {
                                            let _ = cancel_weak.update(cx, |this, cx| {
                                                this.cancel_custom_theme_dialog(cx)
                                            });
                                        }),
                                ),
                            )
                            .child(
                                div()
                                    .w(px(3.))
                                    .h(px(28.))
                                    .bg(cx.dtk_palette().item_background().to_hsla()),
                            )
                            .child(
                                div().w(px(209.)).flex().child(
                                    PushButton::suggest("custom-theme-confirm", crate::t!("确 定"))
                                        .stretch()
                                        .on_click(move |_, _, cx| {
                                            let _ = confirm_weak.update(cx, |this, cx| {
                                                this.confirm_custom_theme_dialog(cx)
                                            });
                                        }),
                                ),
                            ),
                    ),
            );

        let dialog = self.modal(cx, "custom-theme-dialog", body);
        if editor.picking.is_some() {
            // 取色弹层盖在编辑对话框之上（原版 DColorDialog 是独立窗口）。
            div()
                .relative()
                .size_full()
                .child(dialog)
                .child(self.render_custom_color_picker(cx))
                .into_any_element()
        } else {
            dialog
        }
    }

    /// 取色弹层（原版 `DColorDialog::getColor`）：6×8 色板 + 当前色预览。
    fn render_custom_color_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = self.custom_theme.as_ref() else {
            return div().into_any_element();
        };
        let Some(target) = editor.picking else {
            return div().into_any_element();
        };
        let current = editor.draft.color(target);
        let weak = cx.weak_entity();
        let mut grid = div().flex().flex_col().gap(px(6.));
        for row in CUSTOM_THEME_PALETTE {
            let mut line = div().flex().flex_row().gap(px(6.));
            for color in row {
                let weak = weak.clone();
                line = line.child(
                    div()
                        .w(px(24.))
                        .h(px(24.))
                        .rounded(px(4.))
                        .bg(color.hsla())
                        .border_1()
                        .border_color(hsla(0.0, 0.0, 0.0, 0.2))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if let Some(editor) = this.custom_theme.as_mut() {
                                    editor.draft.set_color(target, color);
                                    editor.picking = None;
                                }
                                cx.notify();
                            });
                        }),
                );
            }
            grid = grid.child(line);
        }
        let cancel_weak = cx.weak_entity();
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(18.))
            .w(px(300.))
            .child(div().text_xl().child(crate::t!("选择颜色")))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(div().child(crate::t!("当前颜色：")))
                    .child(
                        div()
                            .w(px(34.))
                            .h(px(34.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(hsla(0.0, 0.0, 0.0, 0.2))
                            .p(px(2.))
                            .child(div().size_full().rounded(px(6.)).bg(current.hsla())),
                    ),
            )
            .child(grid)
            .child(
                div().flex().justify_end().child(
                    PushButton::new("custom-theme-color-cancel", crate::t!("取 消")).on_click(
                        move |_, _, cx| {
                            let _ = cancel_weak.update(cx, |this, cx| {
                                if let Some(editor) = this.custom_theme.as_mut() {
                                    editor.picking = None;
                                }
                                cx.notify();
                            });
                        },
                    ),
                ),
            );
        self.modal(cx, "custom-theme-color-dialog", body)
            .into_any_element()
    }

    fn open_popup(
        &mut self,
        kind: PopupKind,
        position: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        self.popup_seq += 1;
        self.popup_menu = Some(PopupMenuState {
            kind,
            position: position.unwrap_or_default(),
            seq: self.popup_seq,
        });
        cx.notify();
    }

    /// 标签右键菜单与重命名“插入”菜单共用窗口级弹层（QMenu 语义：点击外部关闭）。
    fn render_popup_menu(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(popup) = self.popup_menu else {
            return div().into_any_element();
        };
        let popup_kind = popup.kind;
        let id = match popup.kind {
            PopupKind::Tab(index) => format!("tab-menu-{index}-{}", popup.seq),
            PopupKind::Insert(which) => format!("rename-insert-menu-{which}-{}", popup.seq),
            PopupKind::InsertSettings(which) => {
                format!("settings-insert-menu-{which}-{}", popup.seq)
            }
        };
        let close_weak = cx.weak_entity();
        let close_weak_right = close_weak.clone();
        let item_weak = cx.weak_entity();
        let items: Vec<TitlebarMenuItem> = match popup.kind {
            PopupKind::Tab(index) => {
                // 插件标签不可关闭：菜单项置灰（「关闭其他标签页」仍会保留它）。
                let closable = self.tabs.get(index).is_none_or(|tab| tab.is_closable());
                vec![
                    TitlebarMenuItem::new(crate::t!("关闭标签页"))
                        .action(0)
                        .disabled(!closable),
                    TitlebarMenuItem::new(crate::t!("关闭其他标签页"))
                        .action(1)
                        .disabled(self.tabs.len() < 2),
                    TitlebarMenuItem::new(crate::t!("重命名标题")).action(2),
                ]
            }
            PopupKind::Insert(0) | PopupKind::InsertSettings(0) => NORMAL_INSERT_ITEMS
                .iter()
                .enumerate()
                .map(|(i, (label, _))| TitlebarMenuItem::new(crate::i18n::tr(label)).action(i))
                .collect(),
            PopupKind::Insert(_) | PopupKind::InsertSettings(_) => REMOTE_INSERT_ITEMS
                .iter()
                .enumerate()
                .map(|(i, (label, _))| TitlebarMenuItem::new(crate::i18n::tr(label)).action(i))
                .collect(),
        };
        let width = dtk_gpui::widgets::menu_width_for_items(
            items.iter().map(|item| (item.label().as_ref(), false)),
            crate::terminal::approximate_text_width,
        ) as f32;
        let height = dtk_gpui::widgets::menu_height_for(items.len(), 0) as f32;
        let viewport = window.viewport_size();
        let max_x = (viewport.width.as_f32() - width).max(0.0);
        let max_y = (viewport.height.as_f32() - height).max(0.0);
        let x = popup.position.x.as_f32().clamp(0.0, max_x);
        let y = popup.position.y.as_f32().clamp(0.0, max_y);
        // 窗口很矮（雷神窗最小 185px）时菜单可能放不下：窗内叠层限制高度
        // 并滚动，避免项被窗口底边裁掉。
        let menu_max_height = (viewport.height.as_f32() - y - 4.0).max(0.0);
        let normal = self.rename_normal.clone();
        let remote = self.rename_remote.clone();
        // 设置对话框的“插入”菜单写的是设置里的两个标题格式输入框。
        let settings_normal = self.inputs.tab_title.clone();
        let settings_remote = self.inputs.remote_title.clone();
        let menu = TitlebarMenu::new(id)
            .items(items)
            .max_height(px(menu_max_height))
            .on_item(move |action, window, cx| {
                let _ = item_weak.update(cx, |this, cx| {
                    this.popup_menu = None;
                    match popup_kind {
                        PopupKind::Tab(index) => match action {
                            0 => this.request_close_tab(index, cx),
                            1 => this.request_close_other_tabs(index, cx),
                            _ => this.open_rename_dialog(index, window, cx),
                        },
                        PopupKind::Insert(0) => {
                            if let Some((_, token)) = NORMAL_INSERT_ITEMS.get(action) {
                                let token = token.to_string();
                                normal.update(cx, |state, cx| {
                                    state.insert(token, window, cx);
                                });
                                cx.focus_view(&normal, window);
                            }
                            cx.notify();
                        }
                        PopupKind::Insert(_) => {
                            if let Some((_, token)) = REMOTE_INSERT_ITEMS.get(action) {
                                let token = token.to_string();
                                remote.update(cx, |state, cx| {
                                    state.insert(token, window, cx);
                                });
                                cx.focus_view(&remote, window);
                            }
                            cx.notify();
                        }
                        PopupKind::InsertSettings(0) => {
                            if let Some((_, token)) = NORMAL_INSERT_ITEMS.get(action) {
                                let token = token.to_string();
                                settings_normal.update(cx, |state, cx| {
                                    state.insert(token, window, cx);
                                });
                                cx.focus_view(&settings_normal, window);
                            }
                            cx.notify();
                        }
                        PopupKind::InsertSettings(_) => {
                            if let Some((_, token)) = REMOTE_INSERT_ITEMS.get(action) {
                                let token = token.to_string();
                                settings_remote.update(cx, |state, cx| {
                                    state.insert(token, window, cx);
                                });
                                cx.focus_view(&settings_remote, window);
                            }
                            cx.notify();
                        }
                    }
                });
            })
            .into_any_element();
        div()
            .id("popup-menu-scrim")
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let _ = close_weak.update(cx, |this, cx| {
                    this.popup_menu = None;
                    cx.notify();
                });
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                let _ = close_weak_right.update(cx, |this, cx| {
                    this.popup_menu = None;
                    cx.notify();
                });
                cx.stop_propagation();
            })
            .child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .child(menu),
            )
            .into_any_element()
    }

    fn render_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.dialog.as_ref() {
            None => div().into_any_element(),
            Some(DialogKind::Settings) => self.render_settings_dialog(cx),
            Some(DialogKind::Help) => self.render_help_dialog(cx),
            Some(DialogKind::CustomTheme) => self.render_custom_theme_dialog(window, cx),
            Some(DialogKind::About) => {
                let product_icon = crate::icons::app_icon(128.0, window, cx);
                let dialog = AboutDialog::new("about-dialog")
                    .title(crate::t!("关于 gpterm"))
                    .product_icon(product_icon)
                    .product_name(crate::t!("gpterm"))
                    .version(env!("CARGO_PKG_VERSION"))
                    .description(crate::t!(
                        "gpterm 是基于 GPUI Kit 与 dtk-gpui 的终端模拟器，由 deep-rs 维护。"
                    ))
                    .website_name(crate::t!("项目主页"))
                    .website_link("https://github.com/deep-rs/gpterm")
                    .license(crate::t!("本程序遵循 GPL-3.0-or-later 授权协议发布。"))
                    .on_close(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    }));
                self.modal(cx, "about-modal", dialog)
            }
            Some(DialogKind::RenameTab(index)) => self.render_rename_dialog(*index, cx),
            Some(DialogKind::ServerConfig(dialog)) => {
                self.render_server_dialog(dialog, window, cx)
            }
            Some(DialogKind::GroupConfig(dialog)) => self.render_group_dialog(dialog, window, cx),
            Some(DialogKind::CommandConfig(dialog)) => {
                self.render_command_dialog(dialog, window, cx)
            }
            Some(DialogKind::DeleteItem(target)) => {
                let (title, message) =
                    plugins::delete_dialog_text(target.plugin, target.kind, &target.name);
                let from_edit = target.from_edit;
                let ok_label = if from_edit { crate::t!("确 认") } else { crate::t!("删 除") };
                let weak = cx.weak_entity();
                let mut dialog = Dialog::new("confirm-delete-item")
                    .icon(DtkIcon::from_theme("gpterm").size(px(28.)));
                dialog = if from_edit {
                    // 原版编辑对话框的删除链接：`dlgDelete->setTitle(...)`，
                    // 无正文，按钮是 取消 / 确认。
                    dialog.title(crate::i18n::tr_args("您确定要删除 {} 吗？", &[std::borrow::Cow::Borrowed(target.name.as_str())]))
                } else {
                    dialog.title(title).message(message)
                };
                let dialog = dialog
                    .button(
                        DialogButton::new("confirm-delete-cancel", crate::t!("取 消")).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.dialog = None;
                                this.focus_panel_list_deferred(cx);
                                cx.notify();
                            }),
                        ),
                    )
                    .button(
                        DialogButton::warning("confirm-delete-ok", ok_label).on_click(
                            move |_, window, cx| {
                                let _ = weak
                                    .update(cx, |this, cx| this.confirm_delete(window, cx));
                            },
                        ),
                    )
                    .on_close(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        this.focus_panel_list_deferred(cx);
                        cx.notify();
                    }));
                self.modal(cx, "confirm-delete-layer", dialog)
                    .into_any_element()
            }
            Some(DialogKind::ConfirmClose {
                kind,
                count,
                tab,
                pane,
            }) => {
                let kind = *kind;
                let count = *count;
                let tab = *tab;
                let pane = *pane;
                let (title, message) = close_confirm_text(kind, count);
                let confirm_weak = cx.weak_entity();
                let dialog = Dialog::new("confirm-close-dialog")
                    .icon(DtkIcon::from_theme("gpterm").size(px(28.)))
                    .title(title)
                    .message(message)
                    .button(DialogButton::new("confirm-close-cancel", crate::t!("取消")).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.dialog = None;
                            cx.notify();
                        }),
                    ))
                    .button(DialogButton::warning("confirm-close-ok", crate::t!("关闭")).on_click(
                        move |_, _, cx| {
                            let _ = confirm_weak.update(cx, |this, cx| {
                                this.dialog = None;
                                this.popup_menu = None;
                                match kind {
                                    CloseKind::Tab => this.close_tab(tab, cx),
                                    CloseKind::OtherTabs => this.close_other_tabs(tab, cx),
                                    CloseKind::Pane => {
                                        if let Some(pane) = pane {
                                            this.close_pane(tab, pane, cx);
                                        }
                                    }
                                    CloseKind::OtherPanes => {
                                        if let Some(pane) = pane {
                                            this.close_other_panes(tab, pane, cx);
                                        }
                                    }
                                }
                            });
                        },
                    ))
                    .on_close(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    }));
                self.modal(cx, "confirm-close-layer", dialog)
                    .into_any_element()
            }
            Some(DialogKind::Alert(message)) => {
                let message = message.clone();
                let dialog = Dialog::new("alert-dialog")
                    .title(crate::t!("提示"))
                    .message(message)
                    .button(DialogButton::new("alert-ok", crate::t!("确定")))
                    .on_close(cx.listener(|this, _, _, cx| {
                        this.dialog = None;
                        cx.notify();
                    }));
                self.modal(cx, "alert-layer", dialog).into_any_element()
            }
        }
    }

    /// 服务器添加/编辑对话框（原版 `ServerConfigOptDlg`，459 宽；收起 392、
    /// 展开高级选项 630/编辑 670）。
    fn render_server_dialog(
        &self,
        state: &ServerDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inputs = &self.server_inputs;
        let p = cx.dtk_palette().clone();
        let h = line_edit_height_for(cx) as f32;
        let editing = state.editing.is_some();
        let height = if state.advanced {
            if editing {
                plugins::SERVER_DIALOG_HEIGHT_ADVANCED_EDIT
            } else {
                plugins::SERVER_DIALOG_HEIGHT_ADVANCED_ADD
            }
        } else {
            plugins::SERVER_DIALOG_HEIGHT
        };
        // 原版对话框是独立顶层窗口，可以比主窗口高；这里的弹窗叠在窗口内，
        // 小窗口时把高度压到视口内，超出部分由表单滚动承接。
        let available = window.viewport_size().height.as_f32().max(240.0) - 16.0;
        let height = height.min(available as f64);
        let width = plugins::SERVER_DIALOG_WIDTH;
        let field_width = 307.0f32;
        let label = |text: &'static str| {
            div()
                .w(px(84.))
                .h(px(h))
                .flex()
                .items_center()
                .text_size(px(14.))
                .child(crate::i18n::tr(text))
        };

        let close_weak = cx.weak_entity();
        let header = div()
            .h(px(50.))
            .flex()
            .items_center()
            .pl(px(12.))
            .child(crate::icons::app_icon(36.0, window, cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .text_size(px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(if editing { crate::t!("编辑服务器") } else { crate::t!("添加服务器") }),
            )
            .child(
                IconButton::new("server-dialog-close", DtkIcon::from_theme("window-close")).on_click(
                    move |_, _, cx| {
                        let _ = close_weak.update(cx, |this, cx| {
                            this.dialog = None;
                            this.focus_panel_list_deferred(cx);
                            cx.notify();
                        });
                    },
                ),
            );

        let error = state.error.as_ref();
        let alert_field = error.map(|error| error.field());
        let alert_text = error.map(|error| error.message());
        let red = p.text_warning().to_hsla();
        let wrap = |field: plugins::ServerField, inner: AnyElement| {
            div()
                .w(px(field_width))
                .h(px(h))
                .rounded(px(8.))
                .when(alert_field == Some(field), |d| {
                    d.border_1().border_color(red)
                })
                .child(inner)
                .into_any_element()
        };

        let mut form = div()
            .id("server-dialog-form")
            .flex()
            .flex_col()
            .gap(px(10.))
            .pl(px(28.))
            .pr(px(30.))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();
        form = form
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(label("服务器名："))
                    .child(wrap(
                        plugins::ServerField::Name,
                        dialog_field(&inputs.name, field_width, cx).into_any_element(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(label("地址："))
                    .child(wrap(
                        plugins::ServerField::Address,
                        dialog_field(&inputs.address, 169., cx).into_any_element(),
                    ))
                    .child(div().w(px(48.)).text_size(px(14.)).child(crate::t!("端口：")))
                    .child(wrap(
                        plugins::ServerField::Port,
                        dialog_field(&inputs.port, 70., cx).into_any_element(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(label("用户名："))
                    .child(wrap(
                        plugins::ServerField::User,
                        dialog_field(&inputs.user, field_width, cx).into_any_element(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(label("密码："))
                    .child(div().w(px(field_width)).h(px(h)).child(password_edit(
                        &inputs.password,
                        &inputs.password_echo,
                        cx,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(label("证书："))
                    .child({
                        let private_key_input = inputs.private_key.clone();
                        let window_handle = self.window_handle;
                        div().w(px(field_width)).h(px(h)).child(file_chooser_edit(
                            "server-private-key",
                            &inputs.private_key,
                            cx,
                            move |_, _, cx: &mut App| {
                                let task = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: false,
                                    prompt: Some(SharedString::from(crate::t!("选择私钥文件"))),
                                });
                                let input = private_key_input.clone();
                                cx.spawn(async move |cx| {
                                    if let Ok(Ok(Some(paths))) = task.await {
                                        if let Some(path) = paths.first() {
                                            let value = path.to_string_lossy().to_string();
                                            let _ = cx.update_window(
                                                window_handle,
                                                move |_, window, cx| {
                                                    input.update(cx, |state, cx| {
                                                        state.set_value(
                                                            value.clone(),
                                                            window,
                                                            cx,
                                                        )
                                                    });
                                                },
                                            );
                                        }
                                    }
                                })
                                .detach();
                            },
                        ))
                    }),
            );
        if state.advanced {
            let group_items: Vec<SharedString> = self
                .servers
                .groups
                .iter()
                .map(|group| SharedString::from(group.clone()))
                .collect();
            inputs.group.update(cx, |combo, _| {
                combo.set_items(group_items);
            });
            form = form
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(label("分组："))
                        .child(div().w(px(field_width)).h(px(h)).child(
                            EditableComboBox::new("server-group", &inputs.group)
                                .width(field_width as f64),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(label("路径："))
                        .child(dialog_field(&inputs.path, field_width, cx)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(label("命令："))
                        .child(dialog_field(&inputs.command, field_width, cx)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(label("编码："))
                        .child(div().w(px(field_width)).h(px(h)).child(
                            ComboBox::new("server-encoding", &inputs.encoding)
                                .width(field_width as f64),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(label("退格键："))
                        .child(div().w(px(field_width)).h(px(h)).child(
                            ComboBox::new("server-backspace", &inputs.backspace)
                                .width(field_width as f64),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(label("删除键："))
                        .child(div().w(px(field_width)).h(px(h)).child(
                            ComboBox::new("server-delete", &inputs.delete)
                                .width(field_width as f64),
                        )),
                );
            if editing {
                let del_weak = cx.weak_entity();
                let del_name = state.editing.clone().unwrap_or_default();
                form = form.child(
                    div().h(px(30.)).flex().justify_center().child(
                        div()
                            .id("server-delete-link")
                            .cursor_pointer()
                            .text_color(red)
                            .text_size(px(14.))
                            .child(crate::t!("删除服务器"))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let _ = del_weak.update(cx, |this, cx| {
                                    this.dialog = None;
                                    this.request_delete(
                                        PluginKind::Remote,
                                        ItemKind::Item,
                                        &del_name,
                                        cx,
                                    );
                                });
                            }),
                    ),
                );
            }
        } else {
            let adv_weak = cx.weak_entity();
            form = form.child(
                div().h(px(30.)).flex().justify_center().child(
                    CommandLinkButton::new("server-advanced", crate::t!("高级选项")).on_click(
                        move |_, _, cx| {
                            let _ = adv_weak.update(cx, |this, cx| {
                                if let Some(DialogKind::ServerConfig(dialog)) =
                                    this.dialog.as_mut()
                                {
                                    dialog.advanced = true;
                                    dialog.error = None;
                                }
                                cx.notify();
                            });
                        },
                    ),
                ),
            );
        }

        let cancel_weak = cx.weak_entity();
        let save_weak = cx.weak_entity();
        let buttons = div()
            .flex()
            .gap(px(9.))
            .px(px(10.))
            .pb(px(10.))
            .child(
                PushButton::new("server-cancel", crate::t!("取 消"))
                    .stretch()
                    .on_click(move |_, _, cx| {
                        let _ = cancel_weak.update(cx, |this, cx| {
                            this.dialog = None;
                            this.focus_panel_list_deferred(cx);
                            cx.notify();
                        });
                    }),
            )
            .child(
                PushButton::suggest("server-save", if editing { crate::t!("保 存") } else { crate::t!("添 加") })
                    .stretch()
                    .on_click(move |_, window, cx| {
                        let _ =
                            save_weak.update(cx, |this, cx| this.save_server_dialog(window, cx));
                    }),
            );

        let body = div()
            .w(px(width as f32))
            .h(px(height as f32))
            .relative()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(header)
            .child(form)
            .child(buttons);
        // DAlertControl：提示浮在当前行下方，不改变布局高度。
        let body = if let (Some(field), Some(text)) = (alert_field, alert_text) {
            let row = match field {
                plugins::ServerField::Name => 0.0,
                plugins::ServerField::Address | plugins::ServerField::Port => 1.0,
                plugins::ServerField::User => 2.0,
            };
            let top = 50.0 + 10.0 + row * (h + 10.0) + h + 2.0;
            body.child(
                div()
                    .id("server-field-alert")
                    .occlude()
                    .absolute()
                    .left(px(122.))
                    .top(px(top))
                    .w(px(280.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(hsla(0.0, 0.75, 0.48, 0.96))
                    .text_size(px(12.))
                    .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                    .child(text),
            )
        } else {
            body
        };
        let base = self.modal(cx, "server-dialog", body);
        if state.duplicate_alert {
            let ok_weak = cx.weak_entity();
            let alert = Dialog::new("server-duplicate-alert")
                .icon(DtkIcon::from_theme("dialog-warning").size(px(28.)))
                .title(crate::t!("该服务器名已存在，请重新输入"))
                .button(DialogButton::new("server-duplicate-ok", crate::t!("确 定")).on_click(
                    move |_, _, cx| {
                        let _ = ok_weak.update(cx, |this, cx| {
                            if let Some(DialogKind::ServerConfig(dialog)) = this.dialog.as_mut()
                            {
                                dialog.duplicate_alert = false;
                            }
                            cx.notify();
                        });
                    },
                ))
                .on_close(cx.listener(|this, _, _, cx| {
                    if let Some(DialogKind::ServerConfig(dialog)) = this.dialog.as_mut() {
                        dialog.duplicate_alert = false;
                    }
                    cx.notify();
                }));
            div()
                // 两层弹窗都必须相对同一个全屏定位上下文锚定：裸 `div()`
                // 只有 0 高，absolute 子层会锚到它被放进流的那个位置。
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .size_full()
                .child(base)
                .child(self.modal(cx, "server-duplicate-layer", alert))
                .into_any_element()
        } else {
            base
        }
    }

    /// 分组添加/编辑对话框（原版 `GroupConfigOptDlg`）：组名 + 服务器勾选列表。
    fn render_group_dialog(
        &self,
        state: &GroupDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        let h = line_edit_height_for(cx) as f32;
        let editing = !state.editing.is_empty();
        let width = plugins::GROUP_DIALOG_WIDTH as f32;
        let servers = plugins::group_dialog_servers(&self.servers, &state.editing);
        let close_weak = cx.weak_entity();
        let header = div()
            .h(px(50.))
            .flex()
            .items_center()
            .pl(px(12.))
            .child(crate::icons::app_icon(36.0, window, cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .text_size(px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(if editing { crate::t!("编辑分组") } else { crate::t!("添加分组") }),
            )
            .child(
                IconButton::new("group-dialog-close", DtkIcon::from_theme("window-close")).on_click(
                    move |_, _, cx| {
                        let _ = close_weak.update(cx, |this, cx| {
                            this.dialog = None;
                            this.focus_panel_list_deferred(cx);
                            cx.notify();
                        });
                    },
                ),
            );

        let mut list = div()
            .id("group-dialog-list")
            .flex()
            .flex_col()
            .gap(px(10.))
            .max_h(px(plugins::GROUP_DIALOG_LIST_HEIGHT as f32))
            .overflow_y_scroll();
        for (index, (name, subtitle)) in servers.iter().enumerate() {
            let checked = state.checked.contains(name);
            let check_weak = cx.weak_entity();
            let key = name.clone();
            // 原版 UngroupedItem：点整行等同切换复选（复选框自身点击不冒泡）。
            let row_weak = cx.weak_entity();
            let row_key = name.clone();
            list = list.child(
                div()
                    .id(("group-dialog-row", index))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(60.))
                    .w(px(352.))
                    .rounded(px(8.))
                    .bg(p.item_background().to_hsla())
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let key = row_key.clone();
                        let _ = row_weak.update(cx, |this, cx| {
                            if let Some(DialogKind::GroupConfig(dialog)) = this.dialog.as_mut() {
                                if dialog.checked.contains(&key) {
                                    dialog.checked.remove(&key);
                                } else {
                                    dialog.checked.insert(key.clone());
                                }
                            }
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .id(("group-server-check-wrap", index))
                            .w(px(28.))
                            .flex()
                            .justify_center()
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .child(
                            CheckBox::new(("group-server-check", index))
                                .checked(checked)
                                .on_change(move |checked, _, cx| {
                                    let checked = *checked;
                                    let key = key.clone();
                                    let _ = check_weak.update(cx, |this, cx| {
                                        if let Some(DialogKind::GroupConfig(dialog)) =
                                            this.dialog.as_mut()
                                        {
                                            if checked {
                                                dialog.checked.insert(key.clone());
                                            } else {
                                                dialog.checked.remove(&key);
                                            }
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                    )
                    .child(
                        div().w(px(44.)).flex().justify_center().child(
                            crate::icons::panel_item_icon(
                                "dt_server",
                                cx.dtk_is_dark(),
                                44.,
                                window,
                            ),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .text_ellipsis()
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .text_color(p.text_tips().to_hsla())
                                    .text_ellipsis()
                                    .child(subtitle.clone()),
                            ),
                    ),
            );
        }

        let cancel_weak = cx.weak_entity();
        let save_weak = cx.weak_entity();
        let buttons = div()
            .flex()
            .gap(px(9.))
            .px(px(10.))
            .pb(px(10.))
            .child(
                PushButton::new("group-cancel", crate::t!("取 消"))
                    .stretch()
                    .on_click(move |_, _, cx| {
                        let _ = cancel_weak.update(cx, |this, cx| {
                            this.dialog = None;
                            this.focus_panel_list_deferred(cx);
                            cx.notify();
                        });
                    }),
            )
            .child(
                PushButton::suggest("group-save", if editing { crate::t!("保 存") } else { crate::t!("添 加") })
                    .stretch()
                    .on_click(move |_, window, cx| {
                        let _ = save_weak.update(cx, |this, cx| this.save_group_dialog(window, cx));
                    }),
            );

        let mut body = div()
            .w(px(width))
            .relative()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(header)
            .child(
                div().px(px(14.)).child(
                    div()
                        .h(px(h))
                        .child(dialog_field(&self.group_name_input, width - 28., cx)),
                ),
            )
            .child(div().px(px(14.)).child(list))
            .child(buttons);
        if let Some(error) = state.error {
            body = body.child(
                div()
                    .id("group-name-alert")
                    .occlude()
                    .absolute()
                    .left(px(24.))
                    .top(px(50.0 + 10.0 + h + 2.0))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(hsla(0.0, 0.75, 0.48, 0.96))
                    .text_size(px(12.))
                    .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                    .child(error),
            );
        }
        self.modal(cx, "group-dialog", body).into_any_element()
    }

    /// 自定义命令添加/编辑对话框（原版 `CustomCommandOptDlg`）：
    /// 459×(262|296)，名称/命令/快捷键三行 + （编辑时）删除命令 + 按钮。
    fn render_command_dialog(
        &self,
        state: &CommandDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.dtk_palette().clone();
        let compact = matches!(cx.dtk_theme().size_mode(), SizeMode::Compact);
        let h = line_edit_height_for(cx) as f32;
        let editing = state.editing.is_some();
        let width = plugins::COMMAND_DIALOG_WIDTH as f32;
        let close_weak = cx.weak_entity();
        let header = div()
            .h(px(50.))
            .flex()
            .items_center()
            .pl(px(12.))
            .child(crate::icons::app_icon(36.0, window, cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .text_size(px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(if editing { crate::t!("编辑命令") } else { crate::t!("添加命令") }),
            )
            .child(
                IconButton::new("command-dialog-close", DtkIcon::from_theme("window-close"))
                    .on_click(move |_, _, cx| {
                        let _ = close_weak.update(cx, |this, cx| {
                            this.dialog = None;
                            this.focus_panel_list_deferred(cx);
                            cx.notify();
                        });
                    }),
            );

        // 原版行布局：左右边距 28/30，标签固定区 + 285 宽输入框，行距 10。
        let row = |label: &'static str, field: AnyElement| {
            div()
                .h(px(h))
                .flex()
                .items_center()
                .pl(px(28.))
                .pr(px(30.))
                .child(
                    div()
                        .w(px(width - 28. - 30. - 285.))
                        .text_size(px(16.))
                        .child(crate::i18n::tr(label)),
                )
                .child(div().w(px(285.)).h(px(h)).child(field))
        };
        let name_row = row(
            "名称：",
            dialog_field(&self.command_inputs.name, 285., cx).into_any_element(),
        );
        let command_row = row(
            "命令：",
            dialog_field(&self.command_inputs.command, 285., cx).into_any_element(),
        );
        let shortcut_row = row(
            "快捷键：",
            div()
                .w(px(285.))
                .h(px(h))
                .child(KeySequenceEdit::new(
                    "command-shortcut-edit",
                    &self.command_inputs.shortcut,
                ))
                .into_any_element(),
        );

        let content = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(name_row)
            .child(command_row)
            .child(shortcut_row);

        let cancel_weak = cx.weak_entity();
        let save_weak = cx.weak_entity();
        let divider = div()
            .w(px(3.))
            .h(px(28.))
            .bg(p.item_background().to_hsla());
        let buttons = div()
            .flex()
            .items_center()
            .gap(px(9.))
            .px(px(10.))
            .pb(px(10.))
            .child(
                PushButton::new("command-cancel", crate::t!("取 消"))
                    .stretch()
                    .on_click(move |_, _, cx| {
                        let _ = cancel_weak.update(cx, |this, cx| {
                            this.dialog = None;
                            this.focus_panel_list_deferred(cx);
                            cx.notify();
                        });
                    }),
            )
            .child(divider)
            .child(
                PushButton::suggest("command-save", if editing { crate::t!("保 存") } else { crate::t!("添 加") })
                    .stretch()
                    .on_click(move |_, window, cx| {
                        let _ = save_weak
                            .update(cx, |this, cx| this.save_command_dialog(window, cx));
                    }),
            );

        let mut body = div()
            .w(px(width))
            .relative()
            .flex()
            .flex_col()
            .child(header)
            .child(content);
        if editing {
            // 原版 m_deleteCmdWidget：高 54，删除命令居中（红字链接）。
            let delete_weak = cx.weak_entity();
            let name = state.editing.clone().unwrap_or_default();
            body = body.child(
                div()
                    .h(px(54.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("command-delete-link")
                            .cursor_pointer()
                            .text_size(px(16.))
                            .text_color(p.text_warning().to_hsla())
                            .hover(|d| d.underline())
                            .on_click(move |_, _, cx| {
                                let name = name.clone();
                                let _ = delete_weak.update(cx, |this, cx| {
                                    // 原版 slotDelCurCustomCommand：reject 编辑
                                    // 对话框后弹“您确定要删除 X 吗？”确认框。
                                    this.dialog =
                                        Some(DialogKind::DeleteItem(DeleteItem {
                                            plugin: PluginKind::Commands,
                                            kind: ItemKind::Item,
                                            name,
                                            from_edit: true,
                                        }));
                                    cx.notify();
                                });
                            })
                            .child(crate::t!("删除命令")),
                    ),
            );
        }
        if compact {
            body = body.child(div().h(px(10.)));
        } else {
            // 原版非紧凑：添加 262 / 编辑 296 固定高，按钮贴底。
            body = body.h(px(if editing {
                plugins::COMMAND_DIALOG_HEIGHT_EDIT as f32
            } else {
                plugins::COMMAND_DIALOG_HEIGHT_ADD as f32
            }));
            body = body.child(div().flex_1());
        }
        body = body.child(buttons);

        // DAlertControl：提示浮在对应行下方，不改变布局高度。
        if let Some(error) = state.error.as_ref() {
            let row_index = match error.field() {
                plugins::CommandField::Name => 0.0,
                plugins::CommandField::Command => 1.0,
            };
            let top = 50.0 + row_index * (h + 10.0) + h + 2.0;
            body = body.child(
                div()
                    .id("command-field-alert")
                    .occlude()
                    .absolute()
                    .left(px(28.))
                    .top(px(top))
                    .w(px(285.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(hsla(0.0, 0.75, 0.48, 0.96))
                    .text_size(px(12.))
                    .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                    .child(error.message()),
            );
        }
        let base = self.modal(cx, "command-dialog", body);
        if state.duplicate_alert {
            let ok_weak = cx.weak_entity();
            let alert = Dialog::new("command-duplicate-alert")
                .icon(DtkIcon::from_theme("dialog-warning").size(px(28.)))
                .title(crate::t!("该名称已存在，请重新输入"))
                .button(DialogButton::new("command-duplicate-ok", crate::t!("确 定")).on_click(
                    move |_, _, cx| {
                        let _ = ok_weak.update(cx, |this, cx| {
                            if let Some(DialogKind::CommandConfig(dialog)) =
                                this.dialog.as_mut()
                            {
                                dialog.duplicate_alert = false;
                            }
                            cx.notify();
                        });
                    },
                ))
                .on_close(cx.listener(|this, _, _, cx| {
                    if let Some(DialogKind::CommandConfig(dialog)) = this.dialog.as_mut() {
                        dialog.duplicate_alert = false;
                    }
                    cx.notify();
                }));
            div()
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .size_full()
                .child(base)
                .child(self.modal(cx, "command-duplicate-layer", alert))
                .into_any_element()
        } else {
            base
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
            // 叠层盖住终端：终端根节点是 I 型指针，弹窗内恢复箭头
            // （文本框等控件会自行声明 I 型）。
            .cursor(CursorStyle::Arrow)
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

/// 原版分屏层级限制（`slotShortcut*Split` 的 layer/parent splitter 判断）：
/// 第 1 层两种方向都能分；第 2 层只能分与父分割器垂直的方向（保证 2×2）；
/// 第 3 层起不能再分。
fn split_allowed(layout: Option<(usize, Option<bool>)>, vertical: bool) -> bool {
    match layout {
        Some((1, _)) => true,
        Some((2, parent_vertical)) => parent_vertical == Some(!vertical),
        _ => false,
    }
}

/// 原版 `TermWidgetPage::focusNavigation` 的几何导航：从当前窗格相应边缘
/// 向外 1px 取探测点（`GetComparePoint`），返回树序中第一个矩形包含该点的
/// 其他窗格（`GetRect(term).contains(comparPoint)`）。
fn navigation_target(
    panes: &[(usize, Bounds<Pixels>)],
    current: usize,
    direction: FocusDirection,
) -> Option<usize> {
    let (_, rect) = panes.iter().find(|(id, _)| *id == current)?;
    let left = rect.origin.x.as_f32();
    let top = rect.origin.y.as_f32();
    let right = left + rect.size.width.as_f32();
    let bottom = top + rect.size.height.as_f32();
    let (x, y) = match direction {
        FocusDirection::Left => (left - 1.0, top + 1.0),
        FocusDirection::Right => (right + 1.0, top + 1.0),
        FocusDirection::Up => (left + 1.0, top - 1.0),
        FocusDirection::Down => (left + 1.0, bottom + 1.0),
    };
    panes.iter().find_map(|(id, rect)| {
        if *id == current {
            return None;
        }
        let l = rect.origin.x.as_f32();
        let t = rect.origin.y.as_f32();
        let r = l + rect.size.width.as_f32();
        let b = t + rect.size.height.as_f32();
        // Qt `QRect::contains(QPoint)` 含边界（右侧/下侧边缘也算在矩形内）。
        (x >= l && x <= r && y >= t && y <= b).then_some(*id)
    })
}

/// 编码下拉（原版 `getTextCodec`：`Utils::encodeList()` 的固定顺序）。
fn encoding_combo(cx: &mut Context<MainWindow>) -> Entity<ComboBoxState> {
    let items: Vec<SharedString> = plugins::ENCODINGS
        .iter()
        .map(|name| SharedString::from(*name))
        .collect();
    cx.new(|cx| ComboBoxState::with_items(items, cx))
}

/// 退格/删除键下拉。
fn key_combo(items: &[&str], cx: &mut Context<MainWindow>) -> Entity<ComboBoxState> {
    let items: Vec<SharedString> = items.iter().map(|name| SharedString::from(*name)).collect();
    cx.new(|cx| ComboBoxState::with_items(items, cx))
}

/// 按下拉项文本选中（找不到时回到第 0 项，与原版 `setCurrentIndex` 一致）。
fn select_combo(state: &Entity<ComboBoxState>, value: &str, cx: &mut Context<MainWindow>) {
    state.update(cx, |state, cx| {
        let index = state
            .model()
            .items()
            .iter()
            .position(|item| item.as_ref() == value)
            .unwrap_or(0);
        if state.model().selected_index() != index {
            state.model_mut().select(index);
            cx.notify();
        }
    });
}

/// 原版 `:/other/ssh_login.sh` 模板（expect 脚本，执行时自删）。
const SSH_LOGIN_TEMPLATE: &str = include_str!("../assets/other/ssh_login.sh");

/// 原版 `RemoteManagementPlugin::createShellFile`：把服务器配置写进临时
/// expect 脚本，返回要发给终端的完整命令行。
///
/// 密码按既有实现的处理**不**放在命令行里（`<<PASSWORD>>` 替换为空），
/// 由 `inputRemotePassword` 在前台进程变成 expect 后按提示符注入。
fn ssh_login_command(entry: &crate::config::ServerEntry) -> std::io::Result<String> {
    let use_key = !entry.private_key.trim().is_empty();
    let authentication = if use_key { "yes" } else { "no" };
    let private_key = if use_key {
        entry.private_key.as_str()
    } else {
        "NoPrivateKeyPath"
    };
    let warning = crate::t!("在您使用右键菜单进行上传和下载文件之前， 请先确保服务器已经安装了 rz和sz 命令。");
    let mut remote_command = format!("echo {warning} && ");
    if !entry.path.is_empty() {
        remote_command.push_str("cd ");
        remote_command.push_str(&entry.path);
        remote_command.push_str(" && ");
    }
    if !entry.command.is_empty() {
        remote_command.push_str(&entry.command);
        remote_command.push_str(" && ");
    }
    let script = SSH_LOGIN_TEMPLATE
        .replace("<<AUTHENTICATION>>", authentication)
        .replace("<<REMOTE_COMMAND>>", &remote_command);
    let path = std::env::temp_dir().join(format!("terminal-{}", random_token()));
    std::fs::write(&path, script)?;
    // 与原版拼参数顺序一致：user、address、port、private_key、password(空)。
    Ok(format!(
        "expect -f {} '{}' {} {} '{}' ''",
        path.display(),
        entry.user,
        entry.address,
        entry.port,
        private_key
    ))
}

/// 原版 `Utils::getRandString`：临时脚本名后缀（pid + 纳秒，避免碰撞）。
fn random_token() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{:x}{:x}", std::process::id(), nanos)
}

fn self_alert(this: &mut MainWindow, message: &str, cx: &mut Context<MainWindow>) {
    this.alert_text = message.to_string();
    this.dialog = Some(DialogKind::Alert(message.to_string()));
    cx.notify();
}

/// 分屏节点在窗口坐标里的像素跨度：沿分屏方向取所有叶窗格 bounds 的并集。
/// 拖动 handle 时用它把鼠标位移换算成比例（嵌套分屏也按各自容器宽度）。
fn node_span_px(node: &SplitNode<Entity<Terminal>>, cx: &App) -> f32 {
    fn walk(
        node: &SplitNode<Entity<Terminal>>,
        vertical: bool,
        cx: &App,
        min: &mut f32,
        max: &mut f32,
    ) {
        if node.is_pane() {
            let bounds = node.terminal.read(cx).window_bounds();
            let start = if vertical {
                bounds.origin.x.as_f32()
            } else {
                bounds.origin.y.as_f32()
            };
            let size = if vertical {
                bounds.size.width.as_f32()
            } else {
                bounds.size.height.as_f32()
            };
            *min = min.min(start);
            *max = max.max(start + size);
            return;
        }
        for child in &node.children {
            walk(child, vertical, cx, min, max);
        }
    }
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    walk(node, node.vertical, cx, &mut min, &mut max);
    (max - min).max(1.0)
}

/// 递归写入右键菜单上下文：`layer` 从 1（未分屏）开始，`parent_vertical`
/// 只在第 2 层有意义（原版 `getTermLayer()` 只看页面级分割器方向）。
/// 用共享句柄写入，不借用终端实体。
fn sync_node_menu_context(
    node: &SplitNode<Entity<Terminal>>,
    layer: usize,
    parent_vertical: Option<bool>,
    pane_count: usize,
    can_create: bool,
    quake: bool,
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
                quake,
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
            quake,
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

/// 当前屏幕可用区域的半屏尺寸（原版 `halfScreenSize()`；调用方比较保存过滤）。
fn half_screen_size_for(app: &App) -> (f64, f64) {
    let Some(display) = app.primary_display() else {
        return window::half_screen_size(1920.0, 1080.0, false);
    };
    let bounds = display.visible_bounds();
    window::half_screen_size(
        bounds.size.width.as_f32() as f64,
        bounds.size.height.as_f32() as f64,
        dtk_gpui::widgets::window_effects::has_composite(),
    )
}

/// 一个标签页里还有前台进程在跑的终端数（原版 `runningTerminalCount`）。
fn running_terminal_count(tab: &TabState, cx: &App) -> usize {
    let mut terminals = Vec::new();
    tab.root.collect_terminals(&mut terminals);
    terminals
        .iter()
        .filter(|terminal| terminal.read(cx).has_running_process())
        .count()
}

/// 菜单交互诊断：`GPUI_TERM_MENU_TRACE=1` 时把菜单命中/分发打到 stderr。
///
/// 用于区分“点击被遮罩层吃掉”（命中问题）与“回调已分发但界面无变化”
/// （渲染问题）——两者在用户环境里表现相同，日志能直接分辨。
fn menu_trace(args: std::fmt::Arguments<'_>) {
    if std::env::var_os("GPUI_TERM_MENU_TRACE").is_some() {
        eprintln!("[menu] {args}");
    }
}

/// 原版 `Utils::getExitDialogText` 的终端分支文案（zh_CN）：
/// 单进程与多进程的译文相同，只是源串不同。
fn close_confirm_text(_kind: CloseKind, count: usize) -> (&'static str, String) {
    (
        crate::t!("关闭此终端？"),
        crate::i18n::tr_args(
            "该终端中仍然有{}个进程在运行，关闭终端将杀死进程。",
            &[std::borrow::Cow::Owned(count.to_string())],
        ),
    )
}

/// 点击事件里的窗口坐标（键盘触发没有位置，用默认值）。
fn click_event_position(event: &gpui_kit::ClickEvent) -> Option<Point<Pixels>> {
    match event {
        gpui_kit::ClickEvent::Mouse(mouse) => Some(mouse.down.position),
        gpui_kit::ClickEvent::Touch(touch) => Some(touch.position),
        gpui_kit::ClickEvent::Keyboard(_) => None,
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.quake_mode {
            // 窗管是在窗口映射之后才摆放的，创建/显示时立即发出的 configure
            // 与置顶请求经常早于它生效（KWin 会把雷神窗摆到屏幕中间）。
            // 发现原点和期望不符时再钉一次；同一个错误位置只试一次，避免和
            // 窗管来回拉锯。
            let origin = window.bounds().origin;
            let expected = Point::new(px(0.0), px(0.0));
            if origin != expected && self.quake_origin_fix != Some(origin) {
                self.quake_origin_fix = Some(origin);
                crate::quake::place_at_origin(window);
                crate::quake::apply_height_limit(window, cx);
                crate::quake::set_always_on_top(window);
            }
        }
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
        // 半屏启动按原版 `setWindowRadius(0)` 强制方角。
        let window_radius = if self.mode.is_split_screen() || self.quake_mode {
            0.0
        } else {
            dtk_gpui::widgets::live_window_radius()
        };
        let screen_filled = dtk_gpui::widgets::window_is_screen_filled(window, cx);
        // 本窗口不用 WindowFrame 壳，必须自己声明客户端装饰：X11 下写
        // `_MOTIF_WM_HINTS` / `_DEEPIN_*` 抑制窗管服务端标题栏。否则无合成器
        // （或 gpui 判定不支持 CSD）时，窗管会在自绘标题栏上方再画一条。
        dtk_gpui::widgets::window_shape::sync_window_radius(window, window_radius);
        let mode = cx.dtk_theme().size_mode();
        let tb_h = dtk_gpui::widgets::titlebar_height_for(mode);
        // dtk-gpui DTabBar 的规格高度：普通 40 / 紧凑 32（见
        // widgets::tabbar::TAB_BAR_HEIGHT 与 sizemode::tab_bar_height）。
        // 原版固定 36/24，但组件内部命中/绘制矩形按自身高度计算，槽位
        // 矮于组件会把标签底部裁掉；高度差已记录在 M4 决策里。
        let tab_h = if matches!(mode, SizeMode::Compact) { 32.0 } else { 40.0 };
        let weak = cx.weak_entity();
        self.refresh_titles(cx);
        let active_title = self
            .tabs
            .get(self.active_tab)
            .map(|t| t.title.clone())
            .unwrap_or_else(|| crate::t!("gpterm").to_string());
        window.set_window_title(&active_title);
        let tab_weak = weak.clone();
        let tabbar = TabBar::new("main-tabbar", &self.tab_state)
            .closable(true)
            .movable(true)
            .add_button(true)
            // 原版 TabBar 构造里的标签宽度上下限。
            .min_tab_width(dtk_gpui::widgets::TAB_ITEM_MIN_WIDTH)
            .max_tab_width(dtk_gpui::widgets::TAB_ITEM_MAX_WIDTH)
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
                    let _ = weak.update(cx, |this, cx| this.request_close_tab(*index, cx));
                }
            })
            .on_add({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, cx| this.new_tab(window, cx));
                }
            })
            .on_reorder({
                let weak = weak.clone();
                move |from, to, _, cx| {
                    let _ = weak.update(cx, |this, cx| this.reorder_tab(*from, *to, cx));
                }
            })
            .on_context_menu({
                let weak = weak.clone();
                move |index, position, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.open_popup(PopupKind::Tab(*index), Some(*position), cx);
                    });
                }
            })
            .on_drag_out({
                let weak = weak.clone();
                move |index, position, window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        // 原版雷神窗口拖出标签时不移动/不新建普通窗口。
                        if !this.quake_mode {
                            this.detach_tab(*index, *position, window, cx);
                        }
                    });
                }
            });
        let titlebar = if self.quake_mode {
            // 原版 QuakeWindow 的自绘 TitleBar 只有标签条（系统标题栏高度置 0），
            // 没有应用图标、菜单和窗口按钮；标签条左对齐、整窗方角。
            div()
                .w_full()
                .h(px(tb_h as f32))
                .overflow_hidden()
                .bg(p.window().to_hsla())
                .child(tabbar)
                .into_any_element()
        } else {
            let titlebar = Titlebar::new("main-titlebar")
            .height(tb_h)
            .icon(crate::icons::app_icon(
                if matches!(mode, SizeMode::Compact) { 20. } else { 24. },
                window,
                cx,
            ))
            .title(active_title)
            // 中央槽铺满图标与窗口按钮之间的空间：原版
            // `titlebar()->setCustomWidget(m_titleBar)`，标签从左侧图标后开始
            // 排列并随窗口伸缩（固定宽度居中会让窗口变宽后标签条漂到中间）。
            .center_fill(
                div().w_full().h(px(tab_h)).overflow_hidden().child(tabbar),
            )
            .buttons(default_window_buttons(true))
            // 顶部圆角与根容器用同一判定：窗管最大化/平铺时 self.maximized
            // 可能滞后，而根容器已按实际几何画方角；只看自身状态会出现
            // “上面圆角、下面方角”的窗口。
            .maximized(self.maximized || window.is_maximized() || screen_filled)
            .fullscreen(self.fullscreen)
            .separator_visible(true)
            .on_menu({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.menu_open = !this.menu_open;
                        menu_trace(format_args!("toggle menu open={}", this.menu_open));
                        this.dialog = None;
                        this.custom_theme = None;
                        if this.menu_open {
                            // 原版 slotOptionButtonPressed 先 showPlugin(NONE)。
                            this.close_find_bar(false, window, cx);
                            this.hide_plugin(false, window, cx);
                            this.menu_seq += 1;
                            this.menu_submenu = None;
                            // 系统主题可能在应用运行期间被改过：每次打开菜单
                            // 重新取一次（原版 checkThemeItem 读 DTK 当前值）。
                            this.system_light =
                                theme::detect_system_light().unwrap_or(this.system_light);
                        } else {
                            this.restore_theme_preview(cx);
                        }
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
            .on_quit_full({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, cx| this.toggle_fullscreen(window, cx));
                }
            })
            .on_close({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.save_window_state(window, cx);
                        this.save_session_if_last_window(cx);
                    });
                    let _ = weak.update(cx, |this, cx| {
                        this.menu_open = false;
                        this.dialog = None;
                        cx.notify();
                    });
                    // 原版 WindowsManager：只关闭当前窗口；进程在最后一个普通
                    // 窗口/雷神窗口都释放后才退出。多窗口下不能直接 cx.quit()。
                    window.remove_window();
                }
            })
            .on_double_click({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, cx| this.toggle_maximize(window, cx));
                }
            });

            // 窗口拖动由 dtk-gpui 的 Titlebar 自己处理（空白区按下 + move 时
            // `start_window_move`；标签条/窗口按钮在自己的 mouse_down 里
            // `prevent_default` 消费按下）。应用层不再重复实现：两处都调用
            // `start_window_move` 会让第二次调用取消窗管已经开始的移动。
            titlebar.into_any_element()
        };

        let panes = if let Some(tab) = self.tabs.get(self.active_tab) {
            self.render_pane_node(&tab.root, &[], window, cx)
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
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                // 标签拖出：标签条自身离开 hover 后收不到 move，由窗口根节点
                // 继续喂给 TabBarState，释放时才知道要拖出成新窗口。
                if event.pressed_button == Some(MouseButton::Left) {
                    let mode = cx.dtk_theme().size_mode();
                    let state = this.tab_state.clone();
                    state.update(cx, |state, cx| {
                        if state.window_drag_update(
                            event.position.x.as_f32(),
                            event.position.y.as_f32(),
                            cx,
                            window,
                            true,
                            true,
                            mode,
                        ) {
                            cx.notify();
                        }
                    });
                }
                if let Some(drag) = this.split_drag.clone() {
                    if event.pressed_button == Some(MouseButton::Left) {
                        let pos = if drag.vertical {
                            event.position.x.as_f32()
                        } else {
                            event.position.y.as_f32()
                        };
                        let ratio = split_ratio_from_drag(
                            drag.start_ratio,
                            pos - drag.start_pos,
                            drag.span,
                        );
                        if let Some(tab) = this.tabs.get_mut(drag.tab) {
                            if tab.root.set_ratio_at(&drag.path, ratio) {
                                cx.notify();
                            }
                        }
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _window, _cx| {
                this.split_drag = None;
            }));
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
        content = content.child(panes);
        // 查找栏与右侧插件面板都浮在终端区上（原版都挂在 TermWidgetPage /
        // centralWidget 内），不挤压终端布局。
        if self.search_open {
            content = content.child(self.render_search_bar(cx));
        }
        if self.plugin_panel.is_some() {
            content = content.child(self.render_plugin_panel(window, cx));
        }
        if let Some(pin) = self
            .quake_anim
            .as_ref()
            .map(|anim| anim.pin_content)
            .or(self.quake_pin_content)
        {
            // 动画期间钉住内容高度：窗口变矮只裁切，终端不重排、PTY 不变尺寸
            // （原版 `currentPage()->setMinimumHeight(page 高度)`）。
            content = content.min_h(px(pin));
        }
        // 原版雷神窗的 TitleBar 是在 TermWidgetPage 之后加进布局的
        // （`QuakeWindow::initTitleBar` → `m_centralLayout->addWidget(m_titleBar)`），
        // 所以标签条在窗口下沿；雷神窗贴着屏幕顶部，整体看起来像“倒过来”的窗口。
        // 普通窗口仍然是标题栏在上。
        if self.quake_mode {
            root = root.child(content).child(titlebar);
        } else {
            root = root.child(titlebar).child(content);
        }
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
                        menu_trace(format_args!("scrim down left"));
                        this.menu_open = false;
                        this.menu_submenu = None;
                        this.restore_theme_preview(cx);
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _window, cx| {
                        menu_trace(format_args!("scrim down right"));
                        this.menu_open = false;
                        this.menu_submenu = None;
                        this.restore_theme_preview(cx);
                        cx.stop_propagation();
                        cx.notify();
                    })),
            );
            root = root.child(
                div()
                    .absolute()
                    .right(px(120.))
                    .top(px((tb_h - 1.0) as f32))
                    .child(self.menu((tb_h - 1.0) as f32, cx)),
            );
        }
        root = root.child(self.render_dialog(window, cx));
        if self.shortcut_conflict.is_some() {
            root = root.child(self.render_shortcut_conflict(cx));
        }
        if self.popup_menu.is_some() {
            root = root.child(self.render_popup_menu(window, cx));
        }
        // 顶窗圆角：有合成器时按系统圆角裁切整窗（无合成器 live_window_radius
        // 为 0），与 DTK DXcb 的 windowRadius 行为一致。
        if window_radius > 0.0 && !screen_filled {
            root = root.rounded(px(window_radius as f32)).overflow_hidden();
        }
        // gpui-base Root 的 Tab 焦点环由 WindowBorder 一起丢掉（本窗口不挂
        // Root），这里补回 Tab/Shift-Tab 逐焦点移动；终端聚焦时 Tab 先被
        // 终端消费（写入 PTY），不会走到这里。
        // 快捷键冲突提示是 DDialog 语义：Esc 关闭（设置对话框本身不响应 Esc）。
        // 自定义主题对话框：Esc 先关取色弹层、再取消对话框（原版 keyPressEvent）；
        // 回车等同“确定”（原版 DSuggestButton 是默认按钮）。
        //
        // 用捕获阶段：对话框打开时键盘焦点仍在终端，Escape 会被终端先消费
        // （写入 PTY），冒泡阶段收不到。Tab 仍留在冒泡阶段——终端聚焦时
        // Tab 必须写入 PTY，不能抢。
        root = root.capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            // 自定义命令快捷键：原版 ShortcutManager 给每条命令注册一个
            // WindowShortcut 的 QAction，窗口内任意焦点（终端/面板/搜索框）
            // 都生效；模态对话框或菜单抓键盘时不触发。
            if this.dialog.is_none()
                && !this.menu_open
                && this.popup_menu.is_none()
                && this.custom_theme.is_none()
                && this.shortcut_conflict.is_none()
            {
                if let Some(name) = this.custom_command_for(&event.keystroke) {
                    this.execute_command(&name, window, cx);
                    cx.stop_propagation();
                    return;
                }
            }
            if event.keystroke.key == "escape" && this.shortcut_conflict.is_some() {
                this.shortcut_conflict = None;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            // 原版 ServerConfigOptDlg / GroupConfigOptDlg / 删除确认 / 重命名
            // 都是独立 QDialog：Esc 走 QDialog::keyPressEvent → reject。这里
            // 合并在同一窗口内，用捕获阶段补回；重名告警是压在上面的
            // DDialog，先关它。
            if event.keystroke.key == "escape" {
                if let Some(DialogKind::ServerConfig(dialog)) = this.dialog.as_mut() {
                    if dialog.duplicate_alert {
                        dialog.duplicate_alert = false;
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                }
                if let Some(DialogKind::CommandConfig(dialog)) = this.dialog.as_mut() {
                    if dialog.duplicate_alert {
                        dialog.duplicate_alert = false;
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                }
                match this.dialog.as_ref() {
                    Some(DialogKind::ServerConfig(_))
                    | Some(DialogKind::GroupConfig(_))
                    | Some(DialogKind::CommandConfig(_)) => {
                        this.dialog = None;
                        this.focus_panel_list_deferred(cx);
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    Some(DialogKind::DeleteItem(_)) => {
                        this.dialog = None;
                        this.focus_panel_list_deferred(cx);
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    Some(DialogKind::RenameTab(_)) => {
                        this.dialog = None;
                        this.popup_menu = None;
                        this.focus_active_terminal(window, cx);
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            }
            if this.custom_theme.is_some() {
                let picking = this
                    .custom_theme
                    .as_ref()
                    .is_some_and(|editor| editor.picking.is_some());
                if event.keystroke.key == "escape" {
                    if picking {
                        if let Some(editor) = this.custom_theme.as_mut() {
                            editor.picking = None;
                        }
                        cx.notify();
                    } else {
                        this.cancel_custom_theme_dialog(cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                if event.keystroke.key == "enter" && !picking {
                    this.confirm_custom_theme_dialog(cx);
                    cx.stop_propagation();
                }
            }
            // 原版全局 Esc（`MainWindow::eventFilter`）：菜单/对话框打开时不处理；
            // 有查找栏或右侧插件时收起。焦点在终端上时 Esc 继续传给终端（不消费），
            // 焦点在面板/查找栏时先 focusCurrentPage 再消费。
            if event.keystroke.key == "escape"
                && this.dialog.is_none()
                && !this.menu_open
                && this.popup_menu.is_none()
                && (this.plugin_panel.is_some() || this.search_open)
            {
                let terminal_focused = this
                    .active_terminal()
                    .is_some_and(|term| term.read(cx).focus_handle(cx).is_focused(window));
                this.close_find_bar(false, window, cx);
                this.hide_plugin(false, window, cx);
                if !terminal_focused {
                    this.focus_active_terminal(window, cx);
                    cx.stop_propagation();
                }
                cx.notify();
            }
            // 焦点在插件面板/查找栏时，窗口级快捷键（原版 QShortcut）仍要可用：
            // 查找栏与右侧插件互斥，插件快捷键按原版 slotShortcut* 折叠/展开。
            let terminal_focused = this
                .active_terminal()
                .is_some_and(|term| term.read(cx).focus_handle(cx).is_focused(window));
            if !terminal_focused
                && this.dialog.is_none()
                && !this.menu_open
                && this.popup_menu.is_none()
                && (this.plugin_panel.is_some() || this.search_open)
            {
                let focus_panel = this.plugin_panel.is_some() || this.search_open;
                if this.shortcut_matches("terminal/find", &event.keystroke) {
                    this.open_find_bar(window, cx);
                    cx.stop_propagation();
                } else if this.shortcut_matches("advanced/custom_command", &event.keystroke) {
                    let open = this
                        .plugin_panel
                        .as_ref()
                        .is_some_and(|panel| panel.kind == PluginKind::Commands && !panel.closing);
                    if open {
                        this.hide_plugin(true, window, cx);
                    } else {
                        this.show_plugin(PluginKind::Commands, focus_panel, window, cx);
                    }
                    cx.stop_propagation();
                } else if this.shortcut_matches("advanced/remote_management", &event.keystroke) {
                    let open = this
                        .plugin_panel
                        .as_ref()
                        .is_some_and(|panel| panel.kind == PluginKind::Remote && !panel.closing);
                    if open {
                        this.hide_plugin(true, window, cx);
                    } else {
                        this.show_plugin(PluginKind::Remote, focus_panel, window, cx);
                    }
                    cx.stop_propagation();
                }
            }
        }));
        root.on_key_down(cx.listener(|_this, event: &KeyDownEvent, window, cx| {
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

/// 系统里可用的 herdr 可执行文件（PATH → ~/.local/bin → /usr/bin）。
fn herdr_binary() -> Option<std::path::PathBuf> {
    let home = dirs::home_dir()?;
    let path_env = std::env::var_os("PATH");
    let candidates = herdr_plugin::discovery::candidate_paths(path_env.as_deref(), &home);
    herdr_plugin::discovery::find_herdr(&candidates)
}

/// 下载 herdr 到 `~/.local/bin/herdr`，返回安装后的版本号（失败给出可读原因）。
///
/// GitHub 匿名 API 限额 60 次/小时，发布信息缓存 6 小时（XDG cache），
/// 过期才重新请求；镜像顺序见 `herdr_plugin::download::MIRRORS`。
fn herdr_download_sync() -> Result<String, String> {
    let home = dirs::home_dir().ok_or_else(|| "无法确定用户主目录".to_string())?;
    let workdir = home.join(".local/share/gpterm/downloads");
    std::fs::create_dir_all(&workdir).map_err(|error| error.to_string())?;
    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(|| home.join(".cache"))
        .join("gpterm");
    std::fs::create_dir_all(&cache_dir).map_err(|error| error.to_string())?;
    let api = cache_dir.join("herdr-release.json");
    let fresh = std::fs::metadata(&api)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age < std::time::Duration::from_secs(6 * 60 * 60));
    let fetcher = herdr_plugin::download::CommandFetcher::detect();
    if !fresh {
        fetcher
            .fetch(herdr_plugin::download::HERDR_RELEASE_API, &api)
            .map_err(|error| format!("获取发布信息失败: {error}"))?;
    }
    let text = std::fs::read_to_string(&api).map_err(|error| error.to_string())?;
    let assets = herdr_plugin::download::parse_release_assets(&text)
        .ok_or_else(|| "发布信息格式不正确".to_string())?;
    let target = herdr_plugin::download::install_release(
        &fetcher,
        &assets,
        std::env::consts::ARCH,
        &home,
    )?;
    Ok(herdr_version(&target).unwrap_or_else(|| "unknown".to_string()))
}

/// `herdr agent list` → 摘要（失败返回 None，标题保持不变）。
fn herdr_agent_summary() -> Option<AgentSummary> {
    let herdr = herdr_binary()?;
    let output = std::process::Command::new(herdr)
        .args(["agent", "list"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    herdr_plugin::summarize_agents(&String::from_utf8_lossy(&output.stdout))
}

/// `herdr --version` → `0.9.5`（失败返回 None；只在启用/启动时调用一次）。
fn herdr_version(path: &std::path::Path) -> Option<String> {
    let output = std::process::Command::new(path)
        .arg("--version")
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    herdr_plugin::discovery::parse_version(&text)
        .map(|(major, minor, patch)| format!("{major}.{minor}.{patch}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds {
            origin: Point::new(px(x), px(y)),
            size: size(px(w), px(h)),
        }
    }

    #[test]
    fn navigation_uses_edge_probe_point() {
        // 左右并排：右缘外 1px 落在右窗格左边界内（Qt contains 含左边界）。
        let row = [
            (1usize, rect(0., 0., 100., 80.)),
            (2usize, rect(101., 0., 100., 80.)),
        ];
        assert_eq!(navigation_target(&row, 1, FocusDirection::Right), Some(2));
        assert_eq!(navigation_target(&row, 2, FocusDirection::Left), Some(1));
        assert_eq!(navigation_target(&row, 1, FocusDirection::Left), None);
        assert_eq!(navigation_target(&row, 1, FocusDirection::Up), None);
        assert_eq!(navigation_target(&row, 1, FocusDirection::Down), None);

        // 上下叠放：下缘外 1px 落在下窗格上边界内。
        let column = [
            (1usize, rect(0., 0., 100., 80.)),
            (2usize, rect(0., 81., 100., 80.)),
        ];
        assert_eq!(navigation_target(&column, 1, FocusDirection::Down), Some(2));
        assert_eq!(navigation_target(&column, 2, FocusDirection::Up), Some(1));
    }

    #[test]
    fn navigation_picks_geometric_neighbour_in_2x2() {
        // 2×2 网格（树序：左上、右上、左下、右下）。
        let panes = [
            (1usize, rect(0., 0., 100., 80.)),
            (2usize, rect(101., 0., 100., 80.)),
            (3usize, rect(0., 81., 100., 80.)),
            (4usize, rect(101., 81., 100., 80.)),
        ];
        assert_eq!(navigation_target(&panes, 4, FocusDirection::Up), Some(2));
        assert_eq!(navigation_target(&panes, 4, FocusDirection::Left), Some(3));
        assert_eq!(navigation_target(&panes, 1, FocusDirection::Down), Some(3));
        assert_eq!(navigation_target(&panes, 1, FocusDirection::Right), Some(2));
        // 右缘外没有窗格时为 None（不环绕）。
        assert_eq!(navigation_target(&panes, 2, FocusDirection::Right), None);
        assert_eq!(navigation_target(&panes, 3, FocusDirection::Down), None);
    }

    #[test]
    fn split_rule_matches_original_layers() {
        // 未分屏：两个方向都可以分。
        assert!(split_allowed(Some((1, None)), true));
        assert!(split_allowed(Some((1, None)), false));
        // 第 2 层：只能分与父分割器垂直的方向。
        assert!(split_allowed(Some((2, Some(true))), false));
        assert!(!split_allowed(Some((2, Some(true))), true));
        assert!(split_allowed(Some((2, Some(false))), true));
        assert!(!split_allowed(Some((2, Some(false))), false));
        // 第 3 层起不能再分。
        assert!(!split_allowed(Some((3, Some(true))), true));
        assert!(!split_allowed(None, true));
    }

    #[test]
    fn split_makes_new_pane_current() {
        let mut root = SplitNode::pane(1, 1usize);
        assert!(root.split_active(true, SplitNode::pane(2, 2usize)));
        assert!(!root.is_pane());
        assert!(root.vertical);
        assert_eq!(root.active, 1);
        assert_eq!(root.active_terminal(), 2);
        assert_eq!(root.pane_count(), 2);
        // 活动窗格再分屏时，路径上的 active 指向包含新窗格的孩子。
        assert!(root.split_active(false, SplitNode::pane(3, 3usize)));
        assert_eq!(root.active, 1);
        assert_eq!(root.active_terminal(), 3);
        assert_eq!(root.pane_count(), 3);
        assert_eq!(root.pane_layout(3), Some((3, Some(false))));
        assert_eq!(root.pane_layout(1), Some((2, Some(true))));
    }

    #[test]
    fn split_ratio_updates_by_path_and_clamps() {
        let mut root = SplitNode::pane(1, 1usize);
        root.split_active(true, SplitNode::pane(2, 2usize));
        root.split_active(false, SplitNode::pane(3, 3usize));
        assert_eq!(root.ratio, 0.5);
        assert_eq!(root.children[1].ratio, 0.5);
        // 根节点与活动孩子各自独立。
        assert!(root.set_ratio_at(&[], 0.7));
        assert_eq!(root.ratio, 0.7);
        assert_eq!(root.children[1].ratio, 0.5);
        assert!(root.set_ratio_at(&[1], 0.3));
        assert_eq!(root.children[1].ratio, 0.3);
        // 越界夹取；叶节点/坏路径不生效。
        assert!(root.set_ratio_at(&[], 0.0));
        assert_eq!(root.ratio, 0.05);
        assert!(root.set_ratio_at(&[], 1.0));
        assert_eq!(root.ratio, 0.95);
        assert!(!root.set_ratio_at(&[0], 0.2));
        assert!(!root.set_ratio_at(&[9], 0.2));
    }

    #[test]
    fn session_layout_round_trips_split_tree() {
        // 与真实分屏相同的二分结构：根 [1, [2, 3]]，比例/选中项都保留。
        let mut root = SplitNode::pane(1, 1usize);
        root.split_active(true, SplitNode::pane(2, 2usize));
        root.split_active(false, SplitNode::pane(3, 3usize));
        root.ratio = 0.3;
        root.children[1].ratio = 0.7;
        root.children[1].active = 0;
        root.sync_summary();

        let captured = capture_layout(&root, &mut |id| format!("/tmp/{id}"));
        let mut next = 100;
        let restored = restore_layout(&captured, &mut |cwd| {
            next += 1;
            (next, cwd.to_string())
        });
        assert_eq!(restored.pane_count(), 3);
        assert!(restored.vertical);
        assert_eq!(restored.ratio, 0.3);
        assert!(!restored.children[1].vertical);
        assert_eq!(restored.children[1].ratio, 0.7);
        assert_eq!(restored.children[1].active, 0);
        // 叶窗格按保存的目录重建，pane_id 由 make 分配。
        assert_eq!(restored.children[1].children[0].terminal, "/tmp/2");
        assert_eq!(restored.active_terminal(), "/tmp/2");
    }

    #[test]
    fn session_layout_single_pane_round_trips() {
        let root = SplitNode::pane(7, 7usize);
        let captured = capture_layout(&root, &mut |id| format!("/{id}"));
        assert_eq!(captured, session::Layout::Pane { cwd: "/7".into() });
        let restored = restore_layout(&captured, &mut |cwd| (9, cwd.to_string()));
        assert!(restored.is_pane());
        assert_eq!(restored.pane_id, 9);
        assert_eq!(restored.terminal, "/7");
    }

    #[test]
    fn split_drag_maps_pixels_and_keeps_min_pane() {
        assert_eq!(split_ratio_from_drag(0.5, 100.0, 1000.0), 0.6);
        assert_eq!(split_ratio_from_drag(0.5, -100.0, 1000.0), 0.4);
        // 两侧至少 40px；1000px 跨度下夹到 [0.04, 0.96]。
        assert_eq!(split_ratio_from_drag(0.5, 2000.0, 1000.0), 0.96);
        assert_eq!(split_ratio_from_drag(0.5, -2000.0, 1000.0), 0.04);
        // 100px 容器两侧各至少 40px → 比例上限 0.6；再窄（<89px）时
        // 40px 约束会让区间倒挂，退化为 45%/55%。
        assert_eq!(split_ratio_from_drag(0.5, 2000.0, 100.0), 0.6);
        assert_eq!(split_ratio_from_drag(0.5, 2000.0, 40.0), 0.55);
        assert_eq!(split_ratio_from_drag(0.5, 2000.0, 0.0), 0.5);
    }

    #[test]
    fn remove_pane_collapses_and_selects_first_sibling() {
        let mut root = SplitNode::pane(1, 1usize);
        root.split_active(true, SplitNode::pane(2, 2usize));
        root.split_active(false, SplitNode::pane(3, 3usize));
        // 焦点切回第 1 个窗格，再重建 2×2：左列 1/4，右列 2/3。
        assert!(root.focus_pane(1));
        root.split_active(false, SplitNode::pane(4, 4usize));
        assert_eq!(root.pane_count(), 4);
        // 活动是 2（右下）；移除左侧子树里的非活动窗格 1。
        assert!(root.focus_pane(2));
        assert!(root.remove_pane(1));
        assert_eq!(root.pane_count(), 3);
        assert!(!root.contains_pane(1));
        // 左列容器收缩为窗格 4，活动路径仍在右侧子树（窗格 2）。
        assert_eq!(root.active_terminal(), 2);
        let mut left = Vec::new();
        root.children[0].collect_pane_ids(&mut left);
        assert_eq!(left, vec![4]);
    }

    #[test]
    fn remove_active_pane_focuses_sibling_first_leaf() {
        let mut root = SplitNode::pane(1, 1usize);
        root.split_active(false, SplitNode::pane(2, 2usize));
        root.split_active(false, SplitNode::pane(3, 3usize));
        // 右侧子树 [2,3] 的活动是 3；移除 3 后内层容器收缩为窗格 2，
        // 外层容器仍有 2 个终端，页内分屏结构保留（原版 replaceWidget）。
        assert_eq!(root.active_terminal(), 3);
        assert!(root.remove_pane(3));
        assert_eq!(root.active_terminal(), 2);
        assert_eq!(root.pane_count(), 2);
        assert!(!root.is_pane());
    }

    #[test]
    fn close_others_keeps_target_and_plugin_tabs() {
        // 三个普通标签：只留目标。
        assert_eq!(close_others_keep(&[true, true, true], 1), vec![1]);
        // 插件标签（不可关闭）无论位置都保留，顺序不变。
        assert_eq!(close_others_keep(&[false, true, true], 1), vec![0, 1]);
        assert_eq!(close_others_keep(&[true, true, false], 1), vec![1, 2]);
        assert_eq!(close_others_keep(&[false, true, false], 2), vec![0, 2]);
        // 目标本身即使是插件标签也保留。
        assert_eq!(close_others_keep(&[true, false], 1), vec![1]);
    }

    #[test]
    fn plugin_tab_survives_last_pane_exit() {
        assert!(!plugin_tab_kept_on_exit(false, ExitDisposition::CloseTab));
        assert!(plugin_tab_kept_on_exit(true, ExitDisposition::CloseTab));
        assert!(plugin_tab_kept_on_exit(true, ExitDisposition::CloseWindow));
        // 页内还有分屏：正常移除该分屏。
        assert!(!plugin_tab_kept_on_exit(true, ExitDisposition::RemovePane));
    }
}
