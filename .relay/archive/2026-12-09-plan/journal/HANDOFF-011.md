# HANDOFF-011（会话 #17 → 下一会话）
会话：sess_27d01043-a4f4-4185-bd36  日期：2026-12-04  基线：`main` @ 49fc484（dtk-gpui @ 6add2de）

## 一句话状态
**M4/T17 已完成**：分屏后整页白屏根因修复、横/纵分屏语义与层级限制、四方向
几何焦点导航、新分屏继承 cwd 并聚焦、关闭工作区/关闭其他工作区/最后窗格关
标签的确认与收缩语义全部对齐（本仓 `49fc484`），67 项应用单测 / `check.sh` /
Xvfb 逐项实测通过。M4 只剩 **T18 窗口模式与几何持久化**（normal/maximum/
fullscreen/splitscreen + `-m` + `wininfo-config.conf`），之后更新 parity 1.2/2.8
即可关闭 M4。

## 已完成（含证据）
- `49fc484 feat(split): 修复分屏白屏并对齐四方向焦点与关闭语义`
  （`relay.js task done T17`，手动验收）：
  - **白屏根因**：`render_pane_node` 非叶分支是 `div().flex_1()`，漏了
    `.flex()`；GPUI `display` 默认 `Block`，两个子窗格被块级流排成
    「全宽 × 零高、同原点」，整页只剩容器底色。补 `.flex()` 后恢复。
    诊断手法（可复用）：canvas prepaint 里打印 `resize_to_bounds` 的 bounds，
    再给容器 `.on_children_prepainted` 打印子元素 bounds（临时 eprintln）。
  - **方向语义**：横向分屏=上下（flex_col），纵向分屏=左右（flex_row），与
    原版 `split(Qt::Horizontal)`→`QSplitter(Qt::Vertical)` 的反向命名一致。
  - **层级限制**（`getTermLayer` + 父 splitter 方向）：第 1 层两向可分；第 2
    层只能分与父分割器垂直的方向（`parent_vertical == Some(!vertical)`）；
    第 3 层起禁止；达到 `MAXWIDGETCOUNT`（190，本仓按窗口内终端数近似）时
    快捷键静默忽略。菜单显隐在 T14 已按同一规则实现，本任务补齐快捷键路径。
  - **新分屏**：继承当前终端 `workingDirectory()`；`split_active` 里
    `setCurrentTerminal(newTerm)` 语义 → `active = 1`，并
    `cx.focus_view` 新终端；`refresh_titles` 让标签标题跟随活动窗格。
  - **四方向焦点**：`navigation_target` 复刻原版
    `focusNavigation/GetComparePoint/GetRect`——当前窗格左/右/上/下缘外 1px
    取探测点，按树序找第一个矩形包含该点的**其他**窗格；`QRect::contains(QPoint)`
    含边界（`<=`），无命中不移动（不环绕）。替换原来的 prev/next 拍平逻辑。
    Alt+↑↓←→ 分别映射 Upper/Lower/Left/Right。
  - **关闭语义**（`closeSplit/closeOtherTerminal`）：页内多分屏只关当前，
    `hasRunningProcess` 时弹原版文案确认（count=1）；最后一个终端等价关标签
    （走标签页运行进程确认）；“关闭其他工作区”按其他分屏运行进程数只提示
    一次，确认后 kill 其余并 `keep_only_active`，最后回到当前分屏；
    `SplitNode::remove_pane` 重写为递归收缩：容器剩 1 个孩子时提升
    （`replaceWidget`），并 `select_first()` 让兄弟子树第一个终端接管焦点
    （`findChild` + `setFocus`）；shell `exit` 自动退出走同一路径。
  - **GPUI double-lease 坑（本任务踩到并全量修复）**：`Terminal` 的 key/focus
    回调是在 Terminal 自身 `update` 里同步派发 `TerminalAction` 的；窗口侧
    处理分屏/关闭/焦点会 `read`/`update` 同一个实体。`Terminal::new` 末尾的
    `focus_handle.focus()` 会在构造中触发 `FocusPane`，若窗口同步处理即启动
    必崩。新增 `bind_terminal_handlers`：动作统一 `window.defer` 到本次更新
    之后执行；`create_terminal` 与 `adopt_tabs` 共用，避免两处漂移。
  - **拖出标签的新窗口**：`adopt_tabs` 接管的终端不会重新构造（不会自己
    focus），补 `new_with_tabs` 末尾 `focus_active_terminal`（对应原版
    `createWindowFromTermPage` 后 `show()` 的焦点语义）；顺带验证拖出窗口内
    键盘输入与分屏正常。
  - **其他焦点收尾**：Tab 切换（Ctrl+Tab / Ctrl+Shift+Tab / Ctrl+Shift+N）后
    焦点交还当前工作区；新建分屏/关闭分屏/自动退出后同样；重命名对话框
    取消/确定后焦点归还终端（原先停在已卸载的 Input 上，后续快捷键全丢）。
  - **分屏线**：1px gap，颜色改 `cx.dtk_palette().highlight()`（原版
    `setSplitStyle` 把 QSplitterHandle 的 Window 角色设为 Highlight）。
- 单测 67 项（+6）：`navigation_uses_edge_probe_point`、
  `navigation_picks_geometric_neighbour_in_2x2`、`split_rule_matches_original_layers`、
  `split_makes_new_pane_current`、`remove_pane_collapses_and_selects_first_sibling`、
  `remove_active_pane_focuses_sibling_first_leaf`。`SplitNode` 已泛型化
  （`SplitNode<T>`，生产 `T = Entity<Terminal>`）让树算法可脱离 GPUI 单测。

## Xvfb 实测（隔离 `:181`，openbox，`XDG_CONFIG_HOME=~/tmp/dt-t17/config`）
截图 `~/tmp/dt-t17/shots/`（01–41）：
- 01/04：修复前后（修复前分屏整页空白；修复后左右两窗格各带提示符）；
- 05–10：Ctrl+Shift+J 新建右侧分屏即聚焦（键入落右窗格）、Alt+←/→ 双向往返；
- 11/12：第 2 层 Ctrl+Shift+J 被拒、Ctrl+Shift+H 生成 2×2（右列上下分）；
- 13–16：2×2/L 形中 Alt+↑ 右上、Alt+← 左列、边界方向 no-op（不环绕）；
- 17：`cd /tmp` 后分屏，新窗格提示符为 `/tmp$`（cwd 继承）；
- 18：无进程时 Alt+Q 直接关当前分屏，兄弟扩展并聚焦；
- 19–21：有 `sleep` 进程时 Alt+Q 弹「关闭此终端？…1个进程…」；取消保留、
  关闭后进程被杀且兄弟占满；
- 22/23：Ctrl+Shift+Q 对其他分屏运行进程数弹一次确认；取消/确认；
- 24–28：Tab 右键菜单（单标签“关闭其他”禁用）→ 重命名 `R%#` → 标题 R5/R6
  → Alt+← 后标题回落到左窗格标题（标题跟随活动窗格）；
- 29/30：只剩一个窗格时 Alt+Q 等价关标签；有 `sleep` 时先确认，确认后窗口退出、
  进程被杀；
- 31–33：终端右键菜单层级显隐（第 1 层横+纵；第 2 层仅横向+关闭其他工作区；
  第 3 层无分屏项）；
- 34：菜单“关闭工作区”收缩分屏；
- 35：右窗格 `exit` 自动收缩，左窗格全宽并保持焦点；
- 36–38：多标签 Ctrl+Tab / Ctrl+Shift+Tab 往返后键入落到对应标签当前窗格；
- 39–41：标签拖出成新窗口后，新窗口可直接键入并 Ctrl+Shift+J 分屏（修复前
  新窗口无键盘焦点）。
- 门禁：`cargo test --offline --locked` 67 项全过；`bash scripts/check.sh`
  全部通过（构建零警告 + 版本三处一致）。

## 关键决策与事实（务必沿用）
- **GPUI 的控制台动作必须离开实体借用**：任何从 Terminal 内部（key/focus/
  mouse 回调）派发的 `TerminalAction` 都走 `window.defer`；新增入口一律复用
  `bind_terminal_handlers`，不要重新写同步版本（否则启动/按键即 double-lease
  panic）。
- **`div().flex_1()` 不会让元素变成 flex 容器**：需要 `.flex()`；子元素
  `flex_1` 只在 flex 容器内生效。`overflow_hidden` 的居中槽还要显式给宽
  （T16 的 TabBar 教训同理）。
- **横向/纵向分屏的命名是反的**（原版如此）：横向=上下、纵向=左右；菜单文案
  zh_CN「横向分屏/纵向分屏」沿用。
- 四方向焦点用**窗口坐标几何探测**，不是树序 prev/next；`Terminal::bounds`
  由 canvas prepaint 每帧写入，`window_bounds()` 只对当前可见标签有效。
- 关闭分屏后的焦点是**兄弟子树第一个终端**（不是“上一个/下一个”），自动
  退出同样如此；`select_first()` 会重写该子树的 active 路径。
- 拖出标签的新窗口需要显式 `focus_active_terminal`；`adopt_tabs` 不重建实体。
- 已知差异（不阻塞 M4）：分屏线不能拖动调比例（QSplitter handle 拖拽未实现，
  M8 收口）；标签高度 40/32（原版 36/24）；跨窗口拖入合并未实现；标签溢出
  无左右滚动箭头；重命名“插入”在光标处追加而非替换全选。
- `.relay/config.json`、`.relay/runs.jsonl` 是运行期簿记，不要提交；
  `.relay/plan.json`/`state.json`/`PLAN.md`/`journal`/`findings.md` 照常入库。

## 下一步精确动作（M4/T18：窗口模式与几何持久化）
1. `relay.js task claim T18`。先读原版 `src/common/utils.cpp`
   （`optWindowState`：`-m/--window-mode`，合法值 `normal|maximum|fullscreen|
   splitscreen`，非法时 `parser.showHelp(); qApp->quit()`）与
   `src/main/mainwindow.cpp`：
   - `MainWindow::getConfigWindowState()`：默认取设置
     `advanced.window.use_on_starting`（值 `window_normal|window_maximum|
     fullscreen|split_screen`），`-m` 覆盖（maximum→window_maximum、
     splitscreen→split_screen、normal→window_normal、fullscreen→fullscreen）。
   - `NormalWindow::initWindowAttribute()`：maximum→`setDefaultLocation()`+
     maximize；fullscreen→`setDefaultLocation()`+`switchFullscreen(true)`；
     split_screen→`setWindowRadius(0)`+`resize(halfScreenSize())`（无合成器
     w/2-2 × h-3，有合成器 w/2 × h-1）；normal→读
     `wininfo-config.conf` 的 width/height（无值用默认），`m_IfUseLastSize=true`。
   - `saveWindowSize()`：`m_IfUseLastSize=false`（maximum/fullscreen/split 启动）
     时**不写**几何；尺寸等于 `halfScreenSize()`（或高度 +1）也不写；只有
     normal 且非最大/全屏/最小化才写 `window_width/window_height`。
   - 现有本仓落点：`src/cli.rs`（`-m` 目前只是 `OPTION_TOKENS` 终止符，未存值、
     未校验）、`src/main.rs` `window_options*`（读 `WindowState` 宽度高度、
     clamp 610..8192 / 300..8192）、`src/app.rs` `maximized`/`restore_bounds`/
     `toggle_maximize`/`save_window_state`（关闭时写 restore_bounds）、
     `src/config.rs` `WindowState`（M2 已兼容 `[General] window_width/height`
     并保留未知键）、`advanced/switch_fullscreen`（F11）已接
     `window.toggle_fullscreen()`。
2. 实现要点（预估）：`Cli` 增加 `window_mode: Option<String>` 并校验合法值
   （非法时打印 help 并退出 0？原版 `showHelp` 后退出，需确认退出码）；启动时
   把模式传给 `MainWindow::new`，按 `initWindowAttribute` 分支设置
   `WindowBounds::Windowed/Maximized/Fullscreen` 与半屏尺寸（`gpui` 侧可用
   `window.get_bounds()`/`display` 可用区域；无合成器时按 `has_composite()` 取
   半屏偏移）；`split_screen` 启动不落盘几何（对应 `m_IfUseLastSize=false`；
   关闭时用现有 `close_window_if_empty_impl(save_geometry=false)` 类似逻辑，
   或新增 `save_on_close: bool` 字段）；normal 恢复 wininfo 尺寸并允许拖动后
   写回；maximum/fullscreen 关闭时也不写被撑满的尺寸（原版只写 normal 最后
   一次尺寸，且 `restore_bounds` 已保留窗口态尺寸，确保 maximize 后关闭仍写
   还原前尺寸）。
3. Xvfb 实测：`-m normal/maximum/fullscreen/splitscreen` 四模式启动截图；
   非法值 `-m foo` 打印 help 并退出；半屏尺寸带/不带合成器（kwin 起停）各一；
   normal 拖大→关闭→重启尺寸保持；maximum/全屏/半屏启动后关闭→
   `wininfo-config.conf` 尺寸不变（用 `~/tmp/dt-t18/config` 隔离）；原版
   语义里“半屏尺寸不记录，+1px 高度也不记录”的边界。
4. 完成后：`relay.js task done T18`，更新 `docs/parity.md` 1.2/2.8、PLAN.md
   （M4 勾选、决策记录）、写 HANDOFF-012；M4 关闭后下一轮进 M5（设置/主题/
   快捷键）。

## 风险与阻塞
- `app.rs`/`terminal.rs` 仍是热点；`bind_terminal_handlers` 是动作派发唯一
  入口，新增窗口级动作不要在 Terminal 回调里同步调用。
- `focus_active_terminal_deferred` 用 `window_handle` + `cx.defer`；窗口已
  销毁时 `update_window` 返回 Err，已忽略。
- `cargo clippy`/`cargo fmt` 未安装；提交前手工保持一致格式，门禁为
  build 零警告 + `scripts/check.sh`。
- Wayland 透明/模糊与窗口模式未实机验证；X11 为验收基线。
- 测试现场 `~/tmp/dt-t17/`（config、shots 01–41）保留作证据，可清理；Xvfb
  `:181` 本轮结束已停止（勿 pkill 真实桌面的 kwin/Xvfb 其它 display）。

## 上下文指针
- 本仓：`src/app.rs` `SplitNode`/`split_active`/`request_close_pane`/
  `close_pane`/`request_close_other_panes`/`close_other_panes`/
  `focus_pane_direction`/`navigation_target`/`split_allowed`/
  `focus_active_terminal(_deferred)`/`bind_terminal_handlers`/
  `render_pane_node`/`new_with_tabs`（拖出窗口聚焦）/`handle_child_exit`；
  `src/terminal.rs` `FocusDirection`/`TerminalAction::FocusPaneDirection`/
  `window_bounds()`/`tab/close_workspace` 快捷键；`src/cli.rs`、`src/main.rs`
  `window_options*`、`src/config.rs` `WindowState`。
- 原版参考：`src/views/termwidgetpage.cpp`（`split`/`createSubSplit`/
  `closeSplit`/`closeOtherTerminal`/`focusNavigation`/`GetComparePoint`/
  `GetRect`/`setSplitStyle`）、`src/views/termwidget.cpp`
  （`getTermLayer`/`addMenuActions`/`onHorizontalSplit/onVerticalSplit`）、
  `src/main/mainwindow.cpp`（`slotShortcut*`/`closeTab`/`closeOtherTab`/
  `getConfigWindowState`/`NormalWindow::initWindowAttribute`/`saveWindowSize`/
  `halfScreenSize`）、`src/common/utils.cpp`（`optWindowState`/
  `getExitDialogText`）、`src/views/tabbar.cpp`（`createWindowFromTermPage`）。
- 文档：`docs/parity.md` 2.1–2.7 已 ✅，2.8/1.2 待 T18。
