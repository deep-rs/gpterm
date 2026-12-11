# HANDOFF-010（会话 #16 → 下一会话）
会话：sess_adf7606d-345f-46fe-8872-fd1e012b423c  日期：2026-12-04  基线：`main` @ 8b94455（dtk-gpui @ 6add2de）

## 一句话状态
**M4/T16 已完成**：TabBar 拖拽排序、拖出成新窗口、右键菜单、内联重命名与 `%w`
标题语义全部落地（dtk-gpui `6add2de` + 本仓 `8b94455`），61 项应用单测 / 354 项
widgets 单测 / `check.sh` / `gate-all --skip-release` 全过，Xvfb 逐项实测。M4 还剩
**分屏白屏**（parity 2.6，T17 前置）、T17（四方向焦点/关闭语义）、T18（窗口模式与
几何持久化）。

## 已完成（含证据）
- `8b94455 feat(tabbar): 标签拖拽排序、拖出成新窗口、右键菜单与重命名`
  （`relay.js task done T16`，手动验收）：
  - **拖拽排序**：dtk-gpui `DragEnd::Reorder` → `MainWindow::reorder_tab`；
    `TabBarState::drag_to` 记录 `drag_out`，`drag_end` 返回
    `None/Reorder/Detach`。标签条左键按下 `window.prevent_default()` 防止
    Titlebar 启动窗口拖动；Titlebar 双击回调加 `!window.default_prevented()`。
  - **拖出成新窗口**：出条超过 10px（上下或左右）释放 → `DragEnd::Detach`
    → `MainWindow::detach_tab`。`MainWindow::new_with_tabs` 接管被拖走的
    `Terminal` 实体（`adopt_tabs` 重绑 action/exit/menu_contexts），窗口原点 =
    释放点（`main.rs window_options_at`）；原窗口无标签时关闭且
    `save_geometry=false`（不把被拖走窗口的几何写进配置）；拖出最后一个标签也
    如此，会话/滚动内容保留。
  - **右键菜单**（原版 `TabBar::handleRightButtonClick`）：关闭标签页 / 关闭
    其他标签页 / 重命名标题；单标签时“关闭其他”禁用。中键关闭标签（原版
    `handleMiddleButtonClick`）。
  - **关闭确认**：标签有前台进程（`tcgetpgrp` != shell pid）时弹原版
    `Utils::showExitConfirmDialog` 文案：“关闭此终端？”/“该终端中仍然有{count}
    个进程在运行，关闭终端将杀死进程。”，取消/关闭（关闭为警告红色）。
  - **重命名**：普通/远程两行标题格式 + “插入”占位符菜单（普通 7 项、远程 5
    项，zh_CN 文案），确定后写每终端自定义格式（`isGlobal=false` 语义）并即时
    刷新；默认取全局 `tab_title_format`/`remote_tab_title_format`。
  - **标题**：新增 `src/titles.rs`（4 单测）实现 `%n/%d/%D/%#/%u/%U/%h/%w`；
    `%w` 从 cwd 改为 shell 标题（修 T10 遗留），展开为空回退 `Terminal`；
    `%#` 为进程内全局自增会话号；`Terminal::title_args` 取前台进程 comm 与
    cwd（tcgetpgrp 回退 shell）。
  - **根因修复**：标签条自 M3 起**从未可见**——中心槽 wrapper 只有 `h(px)`
    没有 `w_full()`，TabBar 的 `w_full()` 解析为 0；补 `.w_full()` 后恢复。
    标签宽 clamp 110..450（原版 `minimum/maximumTabSizeHint`），标签条高
    40/32（原版 36/24，为容纳 32px 关闭按钮，已知差异）。
- `6add2de feat(tabbar): 拖出回调、右键菜单回调与标签宽上下限`（dtk-gpui）：
  `on_drag_out`/`on_context_menu`、`DragEnd`、`drag_out_of_bar`、
  `min_tab_width`/`max_tab_width`、`window_drag_update`/`is_dragging`、
  左键 `prevent_default`、Titlebar 双击守卫；+2 单测（354 项全过）。

## Xvfb 实测（隔离 `:181`，openbox，`XDG_CONFIG_HOME=~/tmp/dt-t16/config*`）
- 截图 `~/tmp/dt-t16/shots/`：
  - 03 标签条恢复（修复前宽 0）；04/33 右键菜单三项与单标签禁用态；
  - 05–09 重命名对话框 `%w`/`%U%h`、插入菜单 7 项、插入后格式
    `%#: %n - %d` → 标题 `1: bash - deepin-terminal`（验证 %#/%n/%d）；
  - 16–22 Ctrl+Shift+T 多标签、每标签自定义 `%d` 即时生效；
  - 27/31 拖拽排序（BBB 移到 AAA 前；日志 `reorder_tab 1 -> 0`）；
  - 30 最窄 110 / 最长标签 450 截断；
  - 32 三标签拖出 → 新窗口在释放点、原窗口保留其余标签、会话完整；
  - 34 关闭其他标签；37 运行中确认框居中、文案/按钮正确；
  - 39/40 单标签拖出后原窗口关闭；确认“关闭”后进程退出。
- 单测/门禁：应用 61 项（+4 titles）全过；`bash scripts/check.sh` 全部通过；
  dtk-gpui `cargo test -p widgets --offline` 354 项（+2）；`bash
  scripts/gate-all.sh --skip-release` PASS。

## 关键决策与事实（务必沿用）
- **标签条不可见的根因是布局宽度**：wrapper 必须 `w_full()`；任何
  `overflow_hidden` 的居中槽都要显式给宽，否则 `TabBar` 的 `w_full()`
  解析为 0（此前 T10/T14/T15 截图均无标签条，属同一 bug）。
- **GPUI 的 `window.prevent_default()` 是跨层协作**：子控件消费鼠标按下后，
  Titlebar 的窗口拖动/双击必须检查 `window.default_prevented()`；标签条
  自身的 `on_mouse_move` 只在条内触发，拖出后由根节点 `on_mouse_move` 转发
  `TabBarState::window_drag_update`。
- 拖出判定留 10px 余量（`TAB_DRAG_OUT_MARGIN`），避免条内重排轻微越界误判；
  原版是条外释放即新建窗口。
- 被拖走标签的窗口**不持久化几何**：原版 `removeTermWidgetPage` 在标签清空时
  置 `m_IfUseLastSize = false` 再 `close()`（bug 55552 修复），本仓对应
  `close_window_if_empty_impl(false)`；新窗口落在释放点（原版
  `calculateDragDropWindowPosition` 同样以光标位置定位）。
- 标签高度 40/32（原版 36/24）：关闭按钮/命中区按 DTK 尺寸，缩到 36 会裁切
  hover 圆与关闭按钮；记差异待 M8 逐像素收口时再评估。
- 已知差异（不阻塞 M4）：跨窗口拖入合并未实现（原版 `insertFromMimeData*`，
  组件 P2）；标签溢出无左右滚动箭头（原版 QTabBar 滚动钮）；“插入”占位符在
  光标处追加而非替换全选（Qt `insert` 行为；影响小）。
- `.relay/config.json`、`.relay/runs.jsonl` 是运行期簿记，不要提交；
  `.relay/plan.json`/`state.json`/`PLAN.md`/`journal`/`findings.md` 照常入库。

## 下一步精确动作（M4）
1. **先修分屏白屏（parity 2.6，T14 验收发现，T17 前置）**：菜单/`Ctrl+Shift+J`
   创建分屏后新窗格白屏，新 shell 已启动、无 panic。排查：`render_pane_node`
   的 flex/min_w/min_h 与 canvas 布局；分屏后 `resize_to_bounds` 是否拿到 0
   尺寸；`Terminal::render` 的 `measure_cell` 在 bounds 0 时是否污染网格。
   证据：`~/tmp/dt-t14/shots/59*`。
2. `relay.js task claim T17`：读原版 `src/views/termwidgetpage.cpp`
   （`focusNextChild`/四方向焦点/`closeSplit`/关闭工作区语义）、
   `focusframe.cpp`；补齐方向键焦点切换与多分屏关闭语义。
3. `relay.js task claim T18`：`mainwindow.cpp` `switchPage`、窗口模式
   normal/maximum/fullscreen/splitscreen（`-m`）、`wininfo-config.conf` 几何
   （M2 已兼容读写）。
4. 手工验收用 Xvfb（`xvfbctl`，注意别 `pkill kwin_x11` 影响真实桌面；
   会话用 `--display :181` 避开陈旧锁）。

## 风险与阻塞
- `terminal.rs`/`app.rs` 仍是热点；`adopt_tabs` 跨窗口迁移终端实体，改动
  标签/窗口生命周期时注意回调重绑与 `pane_id` 重算。
- `cargo clippy` 未安装；`cargo fmt` 也未安装（rustfmt 缺失），提交前只能手工
  保持一致格式；门禁为 build 零警告 + 单测。
- Wayland 透明/模糊未实机验证；X11 为验收基线。
- 测试现场 `~/tmp/dt-t16/`（config、shots）保留作证据，可清理；Xvfb 会话
  `:181` 本轮结束已停止。

## 上下文指针
- 本仓：`src/titles.rs`（占位符与目录规则）、`src/terminal.rs`
  `title_args`/`title_directory`/`is_remote`/`has_running_process`/
  `rename_tab_format`/`tab_title_format`、`src/app.rs`
  `new_with_tabs`/`adopt_tabs`/`reorder_tab`/`detach_tab`/`request_close_tab`/
  `close_other_tabs`/`open_rename_dialog`/`render_rename_dialog`/
  `render_popup_menu`/`refresh_titles`、`src/main.rs` `window_options_at`。
- 原版参考：`src/views/tabbar.cpp/h`（右键/中键/拖拽/宽度）、
  `tabrenamedlg.cpp`、`tabrenamewidget.cpp`（占位符菜单）、
  `termwidget.cpp/h`（`getTabTitle`/`onTitleArgsChange`）、
  `termwidgetpage.cpp`（`createWindowFromTermPage` 调用点）、
  `mainwindow.cpp`、`common/utils.cpp`（`showExitConfirmDialog`）、
  `3rdparty/terminalwidget/lib/{Session.cpp,ProcessInfo.cpp}`。
- 文档：`docs/parity.md` 2.1–2.5 已 ✅（3.2 备注 `%w` 已修）。
