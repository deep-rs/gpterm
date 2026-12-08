# 功能对照矩阵（vs Deepin Terminal 6.5.22）

本文件逐项对照原版 Qt/DTK 实现与本仓 Rust/dtk-gpui 实现，是里程碑 M1–M8 的验收清单。
应用对外身份已统一为 `gpterm`（DConfig id `org.velaos.term`），见文末
「应用身份改名记录」；用户配置路径仍与原版兼容。

- **功能基线**：`~/work/repo/deepin-terminal` tag **6.5.22**（commit `625d610e`）。
  系统 `/usr/bin/deepin-terminal`（6.5.40）不作为基线。
- **状态图例**：
  - ✅ 已实现且按原版逐项验证通过（有单测或截图证据）
  - 🟡 已有实现/雏形，未逐项对齐或未验证
  - ⬜ 未开始
- 本矩阵在 M1 建立骨架（按原版源码模块盘点），随后每个里程碑完成时更新状态并补证据
  （测试名、截图路径、手工验收记录）。

## 一、窗口与进程生命周期

| # | 功能 | 原版文件 | 本仓落点 | 状态 | 备注 |
| --- | --- | --- | --- | --- | --- |
| 1.1 | 主窗口创建、标题栏、菜单 | `src/main/mainwindow.cpp`、`src/views/titlebar.cpp` | `src/app.rs`、`src/main.rs` | ✅ | T31：主窗口 1000×600 居中、圆角/阴影/主题背景；标题栏=应用图标（红底终端）+ 标签条 + 新建按钮 + 右侧汉堡菜单 + 最小化/最大化/关闭，全屏时换“退出全屏”；标题栏菜单按原版顺序 新建窗口/自定义命令/远程管理/设置/主题（子菜单）/帮助/关于/退出，单击与悬停子菜单均实测；T31 回归截图 `01-start/05-titlebar-menu/06-settings/08-theme-submenu`（Xvfb+kwin） |
| 1.2 | 窗口模式 normal/maximum/fullscreen/splitscreen | `mainwindow.cpp`、`utils.cpp` `parseCommandLine` | `src/main.rs`、`src/cli.rs`、`src/window.rs`、`src/app.rs` | ✅ | T18：`-m/--window-mode`（值 `normal|maximum|fullscreen|splitscreen`，非法值打印 help 后退出 0，与原版 `showHelp` 一致）；设置项 `advanced.window.use_on_starting`（`window_normal|window_maximum|fullscreen|split_screen`）作默认值、`-m` 覆盖；normal 读 `wininfo-config.conf` 尺寸并居中（`singleFlagMove`），maximum/fullscreen 以 1000×600 居中建窗后最大化/全屏（GPUI 映射前的 `_NET_WM_STATE` 会被窗管丢弃，故在窗口构造时补发），splitscreen 半屏尺寸（有合成器 `w/2 × h-1`，无合成器 `w/2-2 × h-3`）且 `setWindowRadius(0)` 方角；非 normal 启动的窗口关闭不写几何。全屏标题栏补“退出全屏”按钮（原版 `DTitlebarDWindowQuitFullscreenButton`）。Xvfb+kwin 实测四模式、非法值与退出码、设置项优先级、新窗口继承设置；单测 `window::window_mode_tests`、`cli_parse_window_mode_aliases` |
| 1.3 | 窗口几何持久化（`wininfo-config.conf`） | `windowsmanager.cpp` | `src/config.rs` `WindowState`、`src/app.rs` | ✅ | 读写原版 `[General] window_width/window_height`，保留未知键（quake 等）；原版不持久化坐标。T18 补齐 `saveWindowSize` 过滤：非 normal 启动不写、半屏尺寸（`halfScreenSize()` 或高度 +1）不写、最大化/全屏写最大化前还原尺寸；窗管关闭（`WM_DELETE_WINDOW`/Alt+F4）与自绘关闭按钮都落盘。Xvfb 实测 1200x700 恢复、拖动到 1300x800 保存、半屏/半屏+1 不保存、960x1078 保存、maximum/fullscreen/splitscreen 启动关闭后尺寸不变、最大化/全屏关闭写还原尺寸 |
| 1.4 | 多窗口管理、新窗口偏移 | `windowsmanager.cpp` | `src/app.rs` `open_new_window` | ✅ | T25/T27/T31：标题栏“新建窗口”与 DBus 转发均在原进程开新窗口并激活；每个窗口独立标签/分屏/几何；多窗口共享同一 DBus 服务名与配置；最后一个窗口关闭才退出（含隐藏雷神窗，T27）。新窗口位置用固定 48px 偏移（原版交给窗管 placement），见已知差异第 3 条。T31 实测多窗口/多标签/分屏同时存在，app.log 0 字节 |
| 1.5 | DBus 单实例、参数转发、服务接口 | `src/main/dbusmanager.cpp`、`service.cpp`、`terminalapplication.cpp` | `src/single_instance.rs`、`src/main.rs` | ✅ | T25：zbus 5.19（Cargo.lock 已有依赖）在 session bus 注册 `com.deepin.terminal.reborn`（对象 `/window`，接口同名，方法 `entry(as)`）；`DoNotQueue` 注册，`NameTaken`/非 PrimaryOwner 均按“已有实例”处理（同原版 `initDBus` 返回 false）；后台线程接收参数→在原进程新开窗口并激活，并回 method return。首实例照常开窗；后续进程转发原始启动参数后退出（NoBlock 语义，实测 5 个并发实例全部到达）。隔离 session bus + Xvfb 实测：服务名归属、`gdbus` 直调 `entry` 返回 `()` 并开窗、次实例约 0.3s 退出、转发窗口显示 `echo` 输出、`-w /tmp` 生效（pwd 标记=/tmp）、bus 不可用退出 0 且不开窗、`--help`/`-v`/非法 `-m` 不转发。单测覆盖百分号解码与参数规范化 |
| 1.6 | 雷神（quake）窗口 | `mainwindow.cpp` `QuakeWindow`、`windowsmanager.cpp` `runQuakeWindow/quakeWindowShowOrHide`、`termwidgetpage.cpp` `slotQuake*` | `src/quake.rs`、`src/main.rs`、`src/app.rs`、`src/config.rs` | ✅ | T27：`QuakeState` 进程内单例——首次 `-q` 创建，再次 `-q`（含 Alt+F2 经系统快捷键再启动并 DBus 转发）按原版切换：可见且激活→隐藏、可见未激活→激活、隐藏→显示；`advanced.window.auto_hide_raytheon_window` 开启时失去焦点自动隐藏。几何对齐 `QuakeWindow::initWindowAttribute`：宽度取位于 (0,0) 的屏幕宽度、位置 (0,0)、高默认主屏 1/3，读写 `wininfo-config.conf [General] quake_window_height`（保留其它键），钳制到 `[(300-50)/2+60=185, 主屏*2/3]`；窗口映射后经 X11 改写 `WM_NORMAL_HINTS`，固定宽度并限制最小/最大高度，拖拽越界由窗管钳制；`_NET_WM_STATE_ABOVE` 置顶（Qt `WindowStaysOnTopHint`）、方角、无系统标题栏、禁止移动、禁止最大化/全屏、禁止标签拖出。高度在隐藏/关闭时保存。补齐原版 `WindowsManager::onMainwindowClosed`：普通窗与雷神窗都释放后才退出进程（窗管 Alt+F4 与自绘关闭按钮一致，隐藏的雷神窗也算存在）。Xvfb+kwin 实测：1600×300 @ (0,0)+ABOVE；高度 400 隐藏后重启恢复；转发 `-q` 使 Iconic↔Normal 且保持原点/尺寸；自动隐藏开/关；配置 1000→600、100→185、非法→300；拖拽 800→600、100→185、宽 1000→1600；标签新建与右键菜单可用；单窗/双窗/雷神+普通/隐藏雷神四种关闭序列正确。单测 `quake_height_defaults_and_clamps`、`quake_min_height_matches_original_formula`、`quake_height_roundtrip_and_preserves_normal_geometry` |
| 1.7 | `dsg-terminal-exec://` 协议 | `terminalapplication.cpp` | `src/single_instance.rs`、`src/cli.rs` | ✅ | T25：协议参数百分号解码（`QUrl::fromPercentEncoding` 语义，非法 `%` 原样保留、UTF-8 多字节），追加 `-e <decoded>` 用于首启与转发；未显式 `-w`/`--work-directory` 时补 `-w 当前目录`（原版精确 token 判断，`--work-directory=/x` 仍补）。同步补齐 `-e` 首参 `parseNestedQString`（引号内整体、存在的文件不拆、其余按空白拆分）。隔离 bus 实测 `dsg-terminal-exec://sh%20-c%20%22echo%20url-ok%3E%24HOME%2Furl-marker%22` 成功执行并落盘 |

## 二、标签页 / 工作区 / 分屏

| # | 功能 | 原版文件 | 本仓落点 | 状态 | 备注 |
| --- | --- | --- | --- | --- | --- |
| 2.1 | 标签页新建/切换/关闭 | `src/views/tabbar.cpp` | `src/app.rs` `TabState` | ✅ | T16：新建/切换/关闭/中键关闭；关闭时按原版 `Utils::showExitConfirmDialog` 对运行中进程弹确认（文案同原版）。 |
| 2.2 | 标签拖拽排序 | `tabbar.cpp` | `src/app.rs` `reorder_tab` + dtk-gpui `TabBar` `DragEnd::Reorder` | ✅ | T16 Xvfb 实测（拖动 BBB 到 AAA 前，`tabMoved` 同规则）；拖动期间 `window.prevent_default()` 防标题栏拖窗。 |
| 2.3 | 标签拖出成新窗口 / 跨窗口合并 | `tabbar.cpp`、`windowsmanager.cpp` | `src/app.rs` `detach_tab`、`adopt_tab_at` + dtk-gpui `DragEnd::Detach` | ✅ | T16/T35：拖出边界 10px 判定，窗口原点=释放点（`window_options_at`），原窗口无标签时关闭且不持久化被拖走窗口几何；会话随终端实体迁移。T35 补跨窗口合并（原版 `insertFromMimeData`）：释放点落在另一个普通终端窗口上时，把整个页面（含分屏树）插入目标标签条，插入下标按 `tabInsertIndexFromMouse`（含目标滚动偏移）；目标窗口激活并聚焦新标签，源窗口无标签时关闭（不写几何），雷神窗口不接收拖入。Xvfb 实测两窗口拖入、插入下标、拖出最后一个标签源窗口关闭。 |
| 2.4 | 标签右键菜单 | `tabbar.cpp` | `src/app.rs` `render_popup_menu` | ✅ | T16：关闭标签页/关闭其他标签页/重命名标题，文案与禁用条件同原版（单标签时“关闭其他”禁用）。 |
| 2.5 | 标签内联重命名（`tabrenamewidget.cpp`） | `src/views/tabrenamewidget.cpp` | `src/app.rs` `render_rename_dialog` + `src/titles.rs` | ✅ | T16：普通/远程标题格式两行 + 插入占位符菜单（7/5 项，文案同原版 zh_CN），确定后写每终端自定义格式并即时刷新；`%w` 改为 shell 标题语义（修 T10 遗留）。 |
| 2.6 | 分屏（左右/上下）、四方向焦点切换 | `src/views/termwidgetpage.cpp`、`focusframe.cpp` | `src/app.rs` `SplitNode` | ✅ | T17：修复分屏后整页白屏（分屏容器 `div().flex_1()` 漏 `.flex()`，display Block 导致子窗格全宽零高）；横/纵向语义与菜单一致（横向=上下、纵向=左右）；第 2 层只允许分与父分割器垂直的方向、第 3 层起禁止，终端总数按 `MAXWIDGETCOUNT` 置灰/忽略；新分屏继承当前 cwd、成为当前工作区并获得焦点；`termwidgetpage.cpp` `focusNavigation/GetComparePoint` 的四方向几何探测（边缘外 1px、首命中、含边界、不环绕）；Tab 切换后焦点交还当前工作区；标签标题跟随活动窗格；分屏线 1px 取 DTK Highlight。Xvfb 实测（左右/上下、2×2、四方向与边界 no-op、新窗格键入、cwd 继承、标题跟随）。T34 补分屏线拖动：内部节点保存 `ratio`（默认 0.5），1px handle 按下后由窗口根节点继续接收 move/up，按容器像素跨度换算并夹取两侧最小 40px；嵌套分屏按各自容器宽度换算，左右/上下均已 Xvfb 实测。 |
| 2.7 | 关闭工作区语义（多分屏时确认/仅关当前） | `termwidgetpage.cpp` | `src/app.rs` `close_active_pane/close_tab` | ✅ | T17：`TermWidgetPage::closeSplit` 语义——页内多分屏只关当前（有前台进程先按原版文案确认，count=1）；最后一个终端等价关标签页（走标签页运行进程确认）；“关闭其他工作区”按其他分屏运行进程数只提示一次，确认后全部关闭并回到当前分屏；关闭后焦点交给兄弟子树第一个终端（`replaceWidget` + `findChild` 规则），自动退出（shell `exit`）同样收缩分屏并转移焦点。Xvfb 实测取消/确认、最后窗格关标签并退出、`sleep` 进程被杀、菜单入口。 |
| 2.8 | 最大/恢复分屏（`-m splitscreen`） | `termwidgetpage.cpp` | `src/window.rs`、`src/main.rs`、`src/app.rs` | ✅ | T18：`-m splitscreen` 以半屏尺寸（有合成器 `w/2 × h-1`，无合成器 `w/2-2 × h-3`，受最小尺寸 610×300 钳制）启动、窗口方角；设置项 `use_on_starting=split_screen` 等效；半屏启动关闭不写 `wininfo-config.conf`；窗口位置由窗管放置（原版只 `resize` 不 `move`）。Xvfb 实测 kwin 960×1079、openbox 958×1051（窗管按框架高度钳制）、方角与普通窗圆角对比 |
| 2.9 | 标签溢出滚动按钮（QTabBar `usesScrollButtons`） | `dtabbar.cpp` | dtk-gpui `TabBar` | ✅ | T36：标签内容宽超过标签条时两端出现 16px 滚动按钮（占据视口内缩），左右箭头按一页滚动，选中标签始终自动滚入视口；点击/右键/中键/拖动命中和外部拖入下标都按 `scroll_offset - inset` 换算；无溢出时偏移自动归零。Xvfb 实测 8 标签（右侧裁剪→左箭头出现）、左右滚动、滚动后点击标签选中、滚到最右露出末尾“+”按钮。 |
| 2.10 | 标签条位置与默认标题 | `mainwindow.cpp` `initTitleBar`（`setCustomWidget`） | `src/app.rs` 标题栏 + dtk-gpui `Titlebar::center_fill`、`src/titles.rs` `short_shell_title` | ✅ | 标签条铺满图标与窗口按钮之间并从左侧图标后开始排列（原版 `titlebar()->setCustomWidget(m_titleBar)`；旧实现放在 600px 居中槽，窗口变宽后标签条漂到中间）。默认 `%w` 的 shell 标题 `user@host: ~/work/repo` 在标签上只显示路径最后一段 `repo`（`/`、`~` 保留）；非路径标题（程序名/文件名）原样显示，完整 shell 标题仍用于退出提示。单测 `shell_title_shows_last_path_component`；Xvfb 实测登录 shell 设置 OSC 标题后标签显示 `deepin-terminal` 且靠左。 |

## 三、终端核心（TermWidget）

| # | 功能 | 原版文件 | 本仓落点 | 状态 | 备注 |
| --- | --- | --- | --- | --- | --- |
| 3.1 | PTY 创建、shell 启动、`-e` 执行 | `src/views/termwidget.cpp` | `src/terminal.rs`（portable-pty）、`src/cli.rs` | ✅ | T25：PTY/shell 与 `-e` 早已接入；本里程碑补齐原版 `parseNestedQString`——首个参数含引号时引号内整体、本身是存在的文件时不拆分、其余按空白拆分；`-e` 优先于 `--execute` 且重复取首个。转发窗口实测 `-e echo hello-forwarded` 输出正确 |
| 3.2 | 进程退出行为/自动关闭/`--keep-open` | `termwidget.cpp`、`mainwindow.cpp` | `src/terminal.rs`（`ExitPolicy`）、`src/app.rs`（`handle_child_exit`） | ✅ | T10：默认自动关闭；`-e` 隐含 keep-open；`-C` 非 keep-open 自动补 `exit`；keep-open 打印提示、任意键退出；Xvfb 实测 + 5 项单测。`%w` 已在 T16 改为 shell 标题语义 |
| 3.3 | 终端仿真（滚动回看、选区、URL） | `termwidget.cpp`（Qt 内置） | `src/terminal.rs`（alacritty_terminal） | ✅ | T11/T12/T14/T31：`alacritty_terminal 0.26` 提供 VT 解析与 scrollback（默认 5000，运行时可调）；滚动回看/滚轮 3 行/程序鼠标上报（T12 实测 `less`、64/65、SGR）、选区与复制粘贴/Shift+Ins/Ctrl+Ins（T14/T7）、URL/邮箱热区与右键打开/复制链接（T14 单测+Xvfb）、搜索全历史定位（T11）。T31 回归用 `seq 1 120` + URL 输出验证 120 行回看与滚轮上翻；未逐条对拍 QTermWidget 的全部转义序列差异，以 alacritty 行为为准（未列入阻塞项） |
| 3.4 | 搜索回滚定位、大小写 | `pagesearchbar.cpp` | `src/terminal.rs` `set_search/find_next` | ✅ | T11：全历史（含 scrollback）子串匹配；next/prev 按原版方向并在端点回绕；命中行滚到视口顶部并选中高亮；原版固定区分大小写（默认勾选，保留复选框作为开关）。7 项搜索单测 + Xvfb 实测（row 42 回滚、双向回绕、大小写） |
| 3.5 | 光标形状与闪烁 | `termwidget.cpp`、`TerminalDisplay.cpp` | `src/terminal.rs` | ✅ | T12：四形状（方块/下划线/I 型/粗下划线）+ DECSCUSR 覆盖；闪烁半周期 500ms、按键/焦点重置相位、失焦实心（方块转描边）；初始可见。修 RGB→HSLA 误用（光标/文字颜色此前被当 HSL 解释）。Xvfb 四形状 + 闪烁开关 + 失焦实测 |
| 3.6 | 历史行数上限 | `termwidget.cpp` | `src/terminal.rs` | ✅ | T12：启动读 `advanced.scroll.history_size`，设置变更实时 `Term::set_options`（缩小时立即丢弃最旧行）；Xvfb 实测 5000→100 后回滚顶部从 row 1 变为 row 180。负值（原版=无限文件历史）暂按 0 处理，留 M5 |
| 3.7 | 鼠标滚轮上报/ctrl+滚轮缩放 | `termwidget.cpp`、`TerminalDisplay.cpp` | `src/terminal.rs`、`src/keys.rs` | ✅ | T12/T15：一格 3 行（gpui `Lines(3)` 对齐 QScrollBar wheelScrollLines=3）、方向修正；程序鼠标模式上报 64/65（legacy+SGR）；备用屏幕发 Up/Down（支持 DECCKM SS3）；Ctrl+滚轮仅焦点终端缩放、其余忽略；`scroll_on_key` 回到最新输出。T15 按原版 `QTermWidget::setZoom` 修正：缩放只改本终端显示 pointSize（5..50，越界忽略），不写回 `font_size`；Ctrl+0 回到设置字号。Xvfb 实测 3 行/格、less 滚动、64/65 上报、ctrl 滚轮缩放后配置不变、Ctrl+0 像素级还原 |
| 3.8 | 透明度/背景模糊 | `mainwindow.cpp`、`termwidget.cpp`、`service.cpp` | `src/terminal.rs`、`src/main.rs`、`src/app.rs`、`dtk-gpui::widgets::window_effects` | ✅ | T13：窗口特效（合成器 + 窗管模糊协议）开启时按 `basic.interface.opacity` 设置终端背景 alpha，关闭时强制 100%；`blurred_background` 实时写 `_KDE_NET_WM_BLUR_BEHIND_REGION`（整窗），切换不重启生效；设置项按 `hasComposite()` 显隐；启动/新窗口 32 位 ARGB；Xvfb+kwin 实测 40/60/100%、模糊开关、杀掉合成器实时退化为不透明 |
| 3.9 | 右键菜单全项（复制/粘贴/全选/查找/编码/上传下载等） | `termwidget.cpp` | `src/terminal.rs` `context_menu_entries/context_menu_action`、`src/app.rs` `MenuContext` | ✅ | T14：按原版 `addMenuActions` 顺序与条件生成：链接热区（打开/复制链接、邮箱文案）→ 复制（有选区）→ 粘贴（剪贴板非空）→ 打开（选区是本地已存在文件）→ 在文件管理器中打开 → 横/纵分屏（按 `getTermLayer` 层级与父分割器方向）→ 关闭工作区 → 关闭其他工作区（多分屏）→ 新建标签页 → 全屏/退出全屏 → 查找 → 搜索子菜单（Bing/Baidu/Github/Stack Overflow，有选区）→ 编码 → 自定义命令 → 远程管理 → 上传/下载（远端会话）→ 设置；分隔线与原版一致；达到终端数上限时新建类项置灰；右键先聚焦并收起搜索栏（`showPlugin(NONE)`）；链接/邮箱文案与 `mailto:`/`http://` 补全、文件管理器 `-n`/`--show-item`、`xdg-open` 均按原版。动作派发延迟到终端实体借用之外，修复“关闭工作区”触发的 double-lease panic。Xvfb 实测各区域菜单、复制链接/邮箱、打开/文件管理器参数、搜索/查找/设置/全屏/新建标签页/关闭工作区；9 项单测。T27 起雷神模式隐藏全屏项。T31 回归发现并修复：分屏时菜单会被后绘制的兄弟窗格盖住，改为 `deferred()` 绘制后上下分屏/下窗格/雷神窗（185~300px 高，滚动到“设置”）均完整可见 |
| 3.10 | 字体选择器、字体/字号/行高 | `settings.cpp`、`utils.cpp`、`TerminalDisplay.cpp` | `src/fonts.rs`、`src/app.rs`、`src/terminal.rs` | ✅ | T15：设置对话框“字体”改为等宽字体下拉（`dtk_gpui::widgets::ComboBox`，列表=已知白名单 + REPCHAR advance 实测，含当前字体）；默认 `Noto Sans Mono`、字号 11（5..50），默认字体不可用时按原版换成系统 fixed 字体（仅未显式配置时）；`QFont::setPointSize` 按 96 DPI 折算像素，行高=ascent+descent、列宽=REPCHAR 平均 advance 四舍五入（对齐 `TerminalDisplay::fontChange`）；改字体保留缩放字号、改字号重置缩放，已开终端/分屏实时生效并写回 `basic.interface.font/font_size`；dtk-gpui ComboBox 弹层改 `deferred` 绘制，展开不被后续行遮挡。7 项单测 + Xvfb 实测（字体切换、字号 5/11/16/50、行高 20→17、Ctrl+滚轮不落盘、Ctrl+0 还原、重启持久化） |
| 3.11 | 编码切换（encodepanel） | `src/encodeplugin/*` | `src/plugins.rs` `ENCODINGS`、`src/app.rs` `render_encoding_panel`/`apply_encoding`、`src/terminal.rs` `encoding_for_name`/`select_encoding`/`decode_output`/`encode_input` | ✅ | T28：右侧 260px 编码面板按 `EncodePanel` 复刻——列表内边距 10、条目 220×60（紧凑模式 50）圆角行、悬停 ObviousBackground、当前编码右侧 ✓、选中 2px 高亮；键盘 Up/Down/Home/End/Enter 切换，面板打开时焦点进列表，切换标签/分屏同步勾选；雷神窗高度不足 222 时先扩窗（`LISTMINHEIGHT`）。列表按原版顺序（UTF-8→GB18030→GB2312→GBK→BIG5→BIG5-HKSCS→EUC-JP→SHIFT_JIS→EUC-KR→阿拉伯/波罗的海/中欧/西里尔/希腊/希伯来/北欧/泰/土耳其/西欧各系），仅保留 encoding_rs 支持的项（原版用 `QTextCodec::availableCodecs()` 过滤，语义一致）。切换编码同时重置增量解码器并影响输入编码（原版 `setTextCodec` 双向生效）：GBK 输出 `\xc4\xe3\xba\xc3` 显示“你好”，GBK 粘贴写入 `c4 e3 ba c3`，UTF-8 粘贴写入 UTF-8 字节；远端会话的编码取自 `server-config.conf` 的 `Encode`，切换只改当前会话。单测 GBK/UTF-8 增量解码、GBK 编码、别名解析与支持集过滤；Xvfb 实测面板布局/勾选/切换、GBK 与 UTF-8 显示和粘贴字节 |
| 3.12 | sz/rz 上传下载 | `termwidget.cpp` `remoteUploadFile`/`remoteDownloadFile`/`executeDownloadFile` | `src/app.rs` `open_upload_dialog`/`open_download_dialog`、`src/terminal.rs` `remote_upload`/`begin_download_prompt`/`schedule_download_finish` | ✅ | T28：仅远端会话显示“上传文件/下载文件”。上传：系统文件选择框（多选，标题“选择要上传的文件”）→ 取路径拼 `sz <文件...> `（每项后跟空格）→ 先写 Ctrl+@（`\x00`）切 zssh 本地侧，100ms 后写入命令 + 换行；下载：目录选择框（“选择下载文件的保存目录”）→ 向远端 shell 写 `read -e -a files -p "请输入下载文件的路径: "` 并置等待标志 → 用户回车被窗口层拦截，不发回车，改为写 `\nsz "${files[@]}"` + `\r\r\n`，1s 后写 `\x00`，再 100ms 写 `cd <目录>` + `\r\nrz -be`（原版 `executeDownloadFile` 时序）；Ctrl+C/Ctrl+D 取消等待且按键继续下发。命令字符串、sz 路径拼接、cd/rz 时序均有单测。Xvfb+隔离 DBus 用 mock xdg-desktop-portal 端到端实测：OpenFile 参数（accept_label/multiple/directory/modal）正确，多选两文件后终端执行 `sz <文件1> <文件2> `，目录选择后出现 read 提示、回车后执行 `sz "${files[@]}"` 并进入 ZMODEM（`**B…`）；真实 DDE/GTK 门户对话框在 Xvfb 下不渲染，见已知差异第 4 条 |
| 3.13 | 输入法提交与响铃 | `qtermwidget.cpp` `inputMethodEvent`、`TerminalDisplay.cpp` `bell` | `src/terminal.rs` `EntityInputHandler`、`ring_bell` | ✅ | 输入法：绘制帧用 `window.handle_input` 注册 `ElementInputHandler`；`replace_text_in_range` 把 XIM/输入法提交文本按当前终端编码写进 PTY（旧实现未注册 handler，拼音候选回车确认的文本被丢弃），预编辑文本不写 PTY，候选窗按光标单元格定位（`bounds_for_range`）。Xvfb + fcitx5 XIM 实测：`Ctrl+Shift+U` → `4f60` → 回车提交出“你”，普通 ASCII 与回车正常。响铃：BEL 走窗口级 `play_system_bell`（原版默认 `SystemBeepBell`），500ms 内只响一次；不再把 `🔔` 拼进标签标题（旧实现连续退格响铃会把标题污染成一串铃铛）。 |

## 四、设置、主题、快捷键

| # | 功能 | 原版文件 | 本仓落点 | 状态 | 备注 |
| --- | --- | --- | --- | --- | --- |
| 4.1 | 设置对话框全部设置项 | `src/settings/settings.cpp` | `src/app.rs` `render_settings_dialog`、`src/settings_ui.rs` | ✅ | T19：按原版 DSettingsDialog 复刻——无确定/取消，**修改即时生效并写盘**；文本框 Enter/失焦/关闭对话框时提交；190px 导航（一级/二级分组，选中高亮，点击滚动定位）+ 可滚动内容区（分组标题 + 分隔线、DBackgroundGroup 行容器）；覆盖 `default-config.json` 全部 30 项：主题/字体/字号/透明度/模糊（按 `hasComposite()` 显隐）/光标形状/闪烁/选中复制/设置光标位置/标签标题格式（含插入菜单）/滚动开关/ctrl 缩放/历史/特殊字符/Shell（读 `/etc/shells`）/窗口启动模式/雷神隐藏/动画速度/ctrl flow/debuginfod 开关与 URL（URL 行跟随开关显隐）/快捷键列表（T20 起可录制编辑，见 4.5）；底部“恢复默认”= 原版 `settings->reset()` 全量重置。单测 `settings_ui_covers_every_default_config_option` 双向覆盖 default-config；Xvfb+kwin 实测各控件即时落盘、显隐重排、恢复默认、关闭提交与重启持久化 |
| 4.2 | 设置持久化到 `config.conf`（DSettings 段） | `settings.cpp`、`common/settingio.cpp` | `src/config.rs` | ✅ | 扁平段与点号段双读双写，未知键保留（config_compat 测试）；`font`/`font_size` 按原版键名写回 |
| 4.3 | 主题菜单：跟随系统/浅/深/10 内置/自定义 | `settings.cpp`、`views/customthemesettingdialog.cpp`、`themepreviewarea.cpp` | `src/theme.rs`、`src/app.rs` | ✅ | T21：标题栏“主题”改为原版 `addThemeMenuItems` 的真子菜单——浅色/深色/跟随系统 → 分隔线 → Theme1..Theme10（Elementary…One light）→ 社区版动态配色（`QTermWidget::availableColorSchemes()` 排序过滤后 9 套：BlackOnRandomLight…Ubuntu）→ 自定义主题；勾选态按原版 `checkThemeItem`（`expand_theme` 优先，内置 9/10 与自定义浅色 TitleStyle 为浅色，其余深色；跟随系统由 DTK DConfig 判定）。悬停预览（`themeActionHoveredSlot`）：进入菜单项临时套用配色（不写配置），离开子菜单/关闭菜单还原（`setThemeCheckItemSlot`/`menuHideSetThemeSlot`）；点击提交写 `config.conf` 的 `theme`/`expand_theme` 与 DTK DConfig `org.deepin.terminal/org.deepin.dtk.preference/themeType`（跟随 0/浅 1/深 2），改键即时推给所有终端。子菜单在窗口下方空间不足时上移并滚动（QMenu 翻转/滚动语义）。自定义主题对话框（`CustomThemeSettingDialog`）：439×113 预览区（标题栏图片 + 背景 + PS1/前景/PS2 示例文案）、主题风格浅/深单选、前景/背景/PS1/PS2 四色、取消/确定（Esc 先关取色弹层再取消，Enter=确定），确定写 `customTheme.colorscheme` 并切到自定义主题；首次运行自动创建默认文件。单测 `menu_items_follow_original_order_and_checks`/`menu_action_ids_roundtrip`/`selection_for_choice_maps_settings_pairs`/`app_theme_type_and_global_theme_parsing`/`custom_theme_defaults_roundtrip`/`custom_draft_edits_only_the_four_dialog_colors`/`every_menu_theme_resolves`；Xvfb+kwin 实测浅/深/跟随系统/内置/动态/自定义逐项提交、勾选、悬停预览与离开还原、自定义编辑保存、重启保持、Esc 两级关闭。已知差异见「已知重点差异」第 5 条 |
| 4.4 | 自定义主题文件 `customTheme.colorscheme` | `customthemesettingdialog.cpp`、`utils.cpp` `expand_theme` | `src/theme.rs` | ✅ | 读写原版路径与格式（ColorN/ColorNIntense、CustomTheme/TitleStyle），亮色修正；T21 起编辑对话框直接读写该文件（只改前景/背景/Color2Intense/Color4Intense 与 TitleStyle，其余键原样保留），`expand_theme` 存绝对路径；重启后原版 QSettings 仍可解析 |
| 4.5 | 快捷键查看/修改/冲突检测/恢复默认 | `src/settings/shortcutmanager.cpp` | `src/shortcuts.rs`、`src/keys.rs`、`src/app.rs` | ✅ | T20：设置页快捷键行改为原版 KeySequenceEdit（点击录制，DKeyLabel 胶囊显示，未绑定显示「输入新快捷键」）；录制完成按原版 `createShortcutEditOptionHandle` 处理——`Esc` 取消还原、`Backspace` 清空并写 `shortcut_null`、其余先 `checkShortcutValid` 再 `setValue`。校验顺序与文案对齐：单键仅 F1–F12（`^F[0-9]{1,2}$`）、小键盘 `Num*` 拒绝、内置占用（F1/Ctrl+C/Ctrl+D/Shift+Ins/Ctrl+Ins/Alt+M）、与设置内其它 `shortcuts.*`（`converUpToDown` 归一：`Ctrl+Shift+!`≡`Ctrl+Shift+1`、`Ctrl+Shift+?`≡`Ctrl+Shift+/`，按名字跳过自身）及 `command-config.conf` 自定义命令快捷键比较；冲突弹“快捷键<红色按键>已被占用，请重新设置”/“<按键>为无效快捷键，请重新设置”（图文案取原版 zh_CN，按键 Shift 符号在提示里换数字、Return→Enter），确定/Esc 关闭。改键即时写盘并推给所有终端；`shortcut_null`/空值不参与匹配。顺带补齐内置 Ins 复制粘贴与 `switch_label_win_N` 走配置（第 9 个在标签数 >9 时选最后一个），`matches_shortcut` 支持 Qt 键名（Ins/Del/PgUp…）、GPUI 符号名（slash/minus…）与 Meta/Super。单测 12 项 `shortcut_manager_*`；Xvfb+kwin 实测冲突/无效单键/内置/自定义命令冲突弹窗与还原、F5 单键通过、Backspace 清空、Esc 取消、改键即时生效（新建标签页 Ctrl+Alt+N、切换标签 1 Ctrl+Alt+1）、旧键失效、重启保持、恢复默认回默认键。已知差异：GPUI/X11 把数字小键盘报成主键盘数字（`kp_` 前缀被去掉），录制层无法生成 `Num*`，小键盘拒绝只在配置校验层生效 |
| 4.6 | 设置项默认值与原版一致 | `settings.cpp`、`default-config.json` | `src/config.rs` `Settings::default`、`defaults` | ✅ | T19：逐项对齐原版 `default-config.json`——透明度 100/模糊关、标签标题 `%w`/`%U%h`、光标形状 0（方块）与闪烁、选中即复制、不设置光标位置、历史 5000、`scroll_on_key/output`、Ctrl 滚轮缩放、`opacity_on_ctrl_shift_updown`、启动模式 normal、雷神隐藏关/动画 9、Shell `$SHELL`、ctrl flow 关、debuginfod 开（默认 URL）、快捷键表（含原版拼写 `horionzal_split`）；`settings_ui_defaults_match_default_config` 与 `config_compat_settings_roundtrip_all_options` 校验；字体默认（T15）不变 |

## 五、远程管理、自定义命令与页面查找

| # | 功能 | 原版文件 | 本仓落点 | 状态 | 备注 |
| --- | --- | --- | --- | --- | --- |
| 5.1 | 远程管理面板框架与搜索 | `src/views/rightpanel.cpp`、`views/commonpanel.cpp`、`remotemanage/*` | `src/app.rs` `render_plugin_panel`、`src/plugins.rs` | ✅ | T22：260px 面板覆盖在终端区右侧（不挤压终端），250ms OutQuad 滑入/滑出；管理页=顶 10 + 搜索框 36（左右 10）+ 列表 + 按钮行 36（边距 10、两个按钮等分）+ 底 10；列表项宽 220（6.5.22 固定值）、高 60/紧凑 52、图标 44，文本两行 T7/T8、宽 138 末端省略，悬停 ObviousBackground；按原版 ListView comparator 排序（GroupLabel→Group→ItemLabel→Item，同类型标题升序），组副标题固定英文 “N server”。搜索框仅 Enter 进入结果页（300ms 左右滑页，旧页反向移出），匹配组名或服务器名/用户名/地址（忽略大小写）；结果页=返回键（聚焦时 Highlight 描边）+“搜索：过滤词”（40% alpha、中间省略）+ 结果列表，返回时清空搜索框并把焦点交回搜索框。空态按原版 88×88 图 + 文案（远程页恒有分组/服务器标签，实际不可达）。T23：列表交互补齐——悬停/聚焦行显示铅笔（服务器→编辑对话框）与垃圾桶（确认删除），分组行箭头→编辑分组（`ItemWidget::onFuncButtonClicked`）；点条目主体=连接（服务器）/进入分组页（分组）；键盘 Up/Down/Home/End 选择、Enter/Space 激活、Right 按原版 `rightKeyPress`（分组=进分组页，服务器=焦点移到铅笔键，再 Enter 才编辑）、Left 退出铅笔焦点；返回键 Enter/Space/Left 激活（`IconButton` 语义）；返回主列表时把焦点还给原分组条目、返回分组页时给搜索框或组内第一项（`setFocusBack`/`setFocusInPanel`）。删除确认 DDialog：服务器=“删除服务器/您确定要删除 X 吗？”，分组=“取消服务器组/取消分组的服务器将返回到服务器列表！”（成员退回未分组）；分组页在最后一个成员被删除/移走后自动退回上一页。单测 `manage_items_match_original_order_and_labels`/`group_page_and_dialog_lists_filter_by_group`/`group_page_lists_only_members_sorted_by_name`/`group_search_only_returns_servers_in_that_group`/`delete_dialog_texts_match_original`；Xvfb+kwin 实测悬停/键盘/右键、分组进入与返回焦点、删除服务器/分组、快速开关无 panic |
| 5.2 | 服务器字段（地址/用户/端口/密码/私钥/编码/分组） | `serverconfigoptdlg.cpp`、`groupconfigoptdlg.cpp` | `src/config.rs`、`src/app.rs` `render_server_dialog`/`render_group_dialog`、`src/plugins.rs` | ✅ | T23：服务器对话框按 `ServerConfigOptDlg` 复刻——宽 459（边距 28/30、行距 10、标签最小高 36）；行序 名称/地址+端口/用户名/密码/证书/高级选项（分组 EditableComboBox 占位“无分组”、编码、退格、删除、编码 10 项与退格/删除候选均按原版；删除服务器红链仅编辑+高级时出现）。校验顺序与 zh_CN 文案对齐：名称空→名称长度>32（按未 trim 文本，原版 BUG31286 写法）→地址空→端口空/非法（0–65535）→用户名空→重名（仅新增或改名；DDialog“该服务器名已存在，请重新输入”+确定）；告警气泡挂在对应字段下方。端口默认 22、密码带显示/隐藏眼睛、证书用系统文件选择框写回。分组对话框（`GroupConfigOptDlg`）：380 宽、组名必填（空/超过 30 字符告警，按 trimmed），添加时列未分组服务器、编辑时列组成员且全勾选，整行点击/复选框均可切换；保存=勾选者改到新组名、未勾选旧成员退回未分组。保存按钮为默认动作（蓝色建议态）。单测 `server_validation_matches_original_order_and_limits`/`group_validation_limits`/`server_config_roundtrip_preserves_all_fields`/`server_config_crud_keeps_groups_in_sync`/`group_membership_moves_checked_and_ungroups_unchecked`；Xvfb 实测空名/超长名/IP 空/端口 70000/重名告警、编辑预填与保存、高级项展开与滚动、证书选择、Esc 关闭不保存 |
| 5.3 | 连接与执行（ssh 参数拼装、密码注入） | `remotemanagementplugn.cpp`、`terminalwidget.cpp` `isInRemoteServer`/`inputRemotePassword`、`assets/other/ssh_login.sh` | `src/app.rs` `connect_server`、`src/terminal.rs` `is_in_remote_server`/`input_remote_password`、`assets/other/ssh_login.sh` | ✅ | T23：按原版流程——前台有进程时先在工作目录新开标签；Ctrl+U 后 100ms 发送 `expect -f <临时脚本> '<user>' <address> <port> '<key>' ''`（无证书时 key 传 `NoPrivateKeyPath`，脚本内 `AUTHENTICATION=no`；临时脚本落在 /tmp、脚本首行 `file delete $argv0` 自删）；再 100ms 若前台进程 comm 为 `expect` 则标记远端并设置标签参数（user/host）、退格/删除序列、编码（实际生效见 3.11）。密码不进脚本 argv（恒空）：脚本启动后 1s 内轮询终端输出，匹配 `password:`/`enter passphrase for key` 时写入密码一次、`yes/no` 自动 yes；密码为空时与原版一致全部交给用户手输；远程进程提前退出则停止轮询。Xvfb 实测点击服务器：面板收起、焦点回终端、命令行与 zssh 警告/密码提示正确、临时脚本创建后自删、连接失败后回到本地 shell；本机无可用口令，成功登录与密码注入的端到端未实测（逻辑按原版时序单测覆盖） |
| 5.4 | `server-config.conf` INI 分组兼容 | `serverconfigmanager.cpp` | `src/config.rs` | ✅ | 原版分组 `user@host@port@name` 与全部键，旧三段分组兼容，含往返测试 |
| 5.5 | 自定义命令面板框架与搜索 | `src/customcommand/*` | `src/app.rs` `render_plugin_panel`、`src/plugins.rs` | ✅ | T22：与远程管理共用右侧面板框架；条目=名称 + `Utils::converDownToUp` 后的快捷键（Shift 组合显示上档符号），按名称升序；命令数 >=2 显示搜索框，0 条显示空态（command.svg + “未添加自定义命令”），“添加命令”按钮占满整行；搜索匹配名称/命令文本/快捷键（忽略大小写）。T24：条目点击/Enter/Space 执行（命令末尾补 `\n` 写入当前终端、收起面板、焦点回终端；原版 `doCustomCommand`）；悬停/聚焦显示铅笔+垃圾桶，铅笔打开编辑对话框、垃圾桶走删除确认；Right 把焦点移到铅笔，再 Enter 编辑（`ItemWidget::rightKeyPress`）；搜索页结果同样可执行/编辑/删除。添加/编辑对话框按 `CustomCommandOptDlg`：459 宽、262/296 高（非紧凑），行序 名称/命令/快捷键（DLineEdit 285 宽、标签区 116、边距 28/30、行距 10），编辑态 54px 红色“删除命令”链接；添加时命令框预填当前终端选区（trimmed）；名称 trim 后空/长度>32（UTF-16 码元）→ 命令 trim 后空 → 新增或改名重名（DDialog“该名称已存在，请重新输入”+确定）；命令保留用户原文，名称写回 trim 后的值。快捷键用 `KeySequenceEdit` 录制：Backspace 清空、Esc 还原并关闭对话框（BUG27554）、其余按 `checkShortcutValid`（单键 F1–F12、Num*、内置、设置项、自定义命令按名字跳过自身）校验，冲突弹“快捷键<红>已被占用，请重新设置”并还原。保存写 `command-config.conf`（命令名分组 + Command/Shortcut，未绑定也写空 Shortcut），编辑改名按旧名替换；删除链接的确认框为“您确定要删除 X 吗？”+取消/确认，列表垃圾桶的确认框为“删除自定义命令”+“您确定要删除 X 吗？”+取消/删除。自定义命令快捷键按原版 WindowShortcut 语义在窗口捕获层全局匹配（终端/面板/搜索框均可触发，模态对话框/菜单期间不触发），执行后同样收起面板；多条命令按名称排序。单测 `command_validation_matches_original_order_and_limits`/`delete_dialog_texts_match_original`/`command_config_crud_roundtrip`；Xvfb+kwin 实测空名/33 字符/32 字符边界、空命令、重名告警、单键/内置/设置项/自定义命令冲突、添加预填选区、编辑改名与保存、Backspace 清空/重录、Esc 关闭、删除链接与垃圾桶两套确认、列表/搜索页/快捷键执行、命令数 0/1/2 时空态与搜索框显隐、快速开关无 panic（app.log 0 字节） |
| 5.6 | `command-config.conf` 兼容 | `customcommandplugin.cpp` | `src/config.rs` | ✅ | 原版分组（命令名）与 Command/Shortcut 键，含往返测试；T24 补 QSettings/SettingIO 值转义（引号/反斜杠/换行/`=`/`;`/`,`/`#` 加引号与 `\xHH`），原版写出的转义值可直接读取，本仓写回原版也可解析；未绑定快捷键按原版写空 `Shortcut = `；单测 `command_config_roundtrips_qsettings_escaping` |
| 5.7 | 终端页浮动查找栏 PageSearchBar | `views/pagesearchbar.cpp`、`termwidgetpage.cpp` | `src/app.rs` `render_search_bar`、`src/terminal.rs` `find_next` | ✅ | T22：382×62（含 6px 阴影边距、7px 内边距、10px 间距）浮在终端区右上角，body 透明 + 浮动阴影；搜索框 264×36（带搜索图标与清空钮）+ 向上/向下 36×36 非 flat 方形按钮；输入不自动查找，Enter 下一个 / Shift+Enter 上一个（按钮同语义），空串不动作；无匹配时输入框切 DAlertControl 告警底色（dark #432726），继续输入清告警并清选区；Esc、终端左键/右键、打开右侧插件、新建/关闭标签都收起；与右侧插件互斥，焦点在面板/查找栏时窗口捕获层仍响应查找/自定义命令/远程管理快捷键（原版 QShortcut 语义） |

## 六、系统集成 / 打包 / 其他

| # | 功能 | 原版文件 | 本仓落点 | 状态 | 备注 |
| --- | --- | --- | --- | --- | --- |
| 6.1 | CLI 全选项（-w/-m/-e/-C/-q/--keep-open） | `src/common/utils.cpp` `parseCommandLine` | `src/cli.rs` | ✅ | T26：按 Qt5 `QCommandLineParser`（`ParseAsCompactedShortOptions`）逐项对齐——选项集合仅 `-w/--work-directory`、`-m/--window-mode`、`-e/--execute`、`-C/--run-script`、`-q/--quake-mode`、`--keep-open`、`-h/--help`、`--help-all`、`-v/--version`；支持 `--name=value`、紧凑短选项（`-mnormal`/`-w/tmp`/`-qe echo`）、重复值 last-wins、值选项无条件吞下一个 token、`--` 终止选项；`-e` 仍按原版 `parseExecutePara` 用精确 token 截取命令并在下一个已知选项处停止，仅首参 `parseNestedQString` 拆分。帮助/版本/错误文案与 Qt zh_CN 输出逐字节一致（除 argv[0]）：`--help`/`--help-all` 退出 0，`-v` 输出 `deepin-terminal 6.6.0`，未知选项/缺值/异常值写 stderr 并退出 1，非法 `-m`/`-m` 缺值打印 help 退出 0（原版 `showHelp` 在 `parser.process` 前）。移除 6.5.22 没有的 `-t/--title` 与 `--workdir` 别名。`-q` 已解析，雷神窗口本身 T27 接入。单测 15 项；Xvfb+隔离 bus 实测 `-e`/`-C`/`--keep-open`/`-w`/URL 转发、非法/未知参数不转发、服务入口不校验 help/m 均建窗 |
| 6.2 | 桌面文件、图标、配色安装 | `src/deepin-terminal.desktop`、`CMakeLists.txt` | `debian/deepin-terminal.desktop`、`debian/rules`、`assets/config/*` | ✅ | T29：桌面文件 1:1 复制 6.5.22——`Exec=deepin-terminal %u`、`TryExec`、`Icon=deepin-terminal`、`Categories=DDE;Utility;System;TerminalEmulator;`、`X-Deepin-Vendor=deepin`、`MimeType=x-scheme-handler/dsg-terminal-exec`、`Actions=new-window;quake-mode;` 及两组 Desktop Action（quake 用 `--quake-mode`），并保留原版全部翻译块。安装落点按原版 CMake：binary→`/usr/bin`、desktop→`/usr/share/applications`、仅 scalable 图标→`/usr/share/icons/hicolor/scalable/apps`、DConfig→`/usr/share/dsg/config/org.deepin.terminal`、debugconfig/logconfig→对应 deepin 目录；配色/内置图标已 `include_str!`/`include_bytes!` 进二进制，删除了无运行时消费者的 `/usr/share/deepin-terminal/{color-schemes,icons}` 安装。`debian/control` 对齐 `Section: utils`、`Architecture: any`、`Depends: expect, zssh`（zssh 拉 lrzsz）。6.5.22 无随包 `.service` 文件，DBus 仍是运行时注册 `com.deepin.terminal.reborn`（T25 对齐），不新增 D-Bus 激活文件。`scripts/check.sh` 新增 desktop/图标/依赖门禁。验证：`update-desktop-database` 后 `xdg-mime query default x-scheme-handler/dsg-terminal-exec` 返回 `deepin-terminal.desktop`；`gio open dsg-terminal-exec://…` 拉起 App 并执行命令（窗口显示 `T29-URL` + Press any keys）；对运行中实例 `gdbus … entry ['-q']` 打开 1600×300 雷神窗。已知差异：6.5.22 的 89MB `deepin-manual` 手册资源未随包（T33 视体积/许可再定） |
| 6.3 | i18n（中英翻译） | `translations/` | `src/i18n.rs` + 全部 UI 调用点 | ✅ | T32：以 6.5.22 `translations/deepin-terminal_zh_CN.ts` 为准生成 270 条 zh→en 对照表（含手工 UI 文案），调用点保留中文并在英文 locale 下查表（缺失回退中文，不 panic）。locale 探测 `LANGUAGE → LC_ALL → LC_MESSAGES → LANG`（`zh*`→中文、`en*`→英文、其余默认中文；单测固定中文）。接线范围：标题栏菜单/主题菜单、标签与终端右键菜单、设置对话框全部分组/行/下拉项/快捷键提示、服务器/分组/命令对话框与校验/删除确认、重命名/自定义主题/关于/帮助、上传/下载提示、关闭终端确认、搜索占位符、窗口模式下拉、CLI `--help`/解析错误（对齐 Qt 英文文案）、窗口创建错误。dtk-gpui 关于对话框 tips 按 DTK `dtkwidget_zh_CN.qm` 改为 版本/主页/描述/致谢/协议，启动时 `set_locale(en|zh-CN)` 与终端 UI 同语言。Xvfb 实测 `LANG=en_US`：标题栏 New window/…/Quit、右键菜单、Settings（Basic/Interface/…）、快捷键帮助、About（Version/Homepage/Description）、关闭确认均为英文；`LANG=zh_CN` 对应界面保持中文；`--help` 与未知选项输出中英两套。144 项单测、`check.sh` 通过 |
| 6.4 | deb 打包 6.6.0 | `debian/` | `debian/` | ✅ | T30：`dpkg-buildpackage -b -uc -us` 产出 `deepin-terminal_6.6.0_amd64.deb`（9.2MB，Installed-Size 35MB，release 构建 + strip）；`dpkg-deb -c` 仅含 `/usr/bin/deepin-terminal`、desktop、scalable icon、DConfig/debug/log 三个 JSON、changelog/copyright，无 `target/`/`.relay/`/测试脚本；`dpkg-deb -I` 的 Depends 含 `expect, zssh`。解包到临时根后 `--version` 输出 `deepin-terminal 6.6.0`、`--help` 正常、`ldd` 无缺失；用包内 desktop + `XDG_DATA_HOME` 走 `gio open dsg-terminal-exec://…` 拉起包内二进制并执行命令（窗口显示 `DEB-T30`）；DBus `entry ['-q']` 打开 1600×300 雷神窗。本机未安装发行版 `cargo/rustc` deb 包，构建时用 `-d` 跳过 Build-Depends 检查；有完整构建依赖的环境无需该参数 |
| 6.5 | 单测/门禁 `scripts/check.sh` | `tests/` | `scripts/check.sh`、`src/keys.rs` 单测 | ✅ | `bash scripts/check.sh` 通过（版本一致性/产物入库/零警告/单测） |

## 已知重点差异（按优先级）

1. **配置兼容（M2 已解决，保留历史）**：原移植曾有 `ConfigStore` 只识别斜杠段、`server-config.conf` 写成 TOML、自定义主题读 `custom-theme.conf` 三处问题；M2 已改为 DSettings 点号段/斜杠段双读、`server-config.conf` 原版 INI 分组、`customTheme.colorscheme` + `expand_theme` 路径，并有原版 fixtures 往返测试（T22/T23/T24 的 `command-config.conf`/`server-config.conf` 兼容延续该结论）。
2. **CLI 边角差异（T26）**：原版 `parseExecutePara` 只认精确 token `-e`/`--execute`，因此 `-efoo`、`-e=foo`、`--execute=foo`、`-qe echo` 会误把全部参数当命令（甚至试图执行程序自身）；本移植按 Qt 解析出的值作为命令，不复制该缺陷。
3. **多窗口偏移（T25 观察）**：新建/DBus 转发窗口都用固定 48px 偏移，同一进程连续打开多个窗口会落在同一位置；原版把新窗口交给窗管 placement。有窗管时窗管可能自动错开，纯 Xvfb（无窗管）下完全重叠。
4. **编码切换与 sz/rz（T28 已知差异）**
   - 编码列表按 `encoding_rs` 支持集过滤（原版按 `QTextCodec::availableCodecs()` 过滤）；少数原版标签做了别名映射（如 `MAC-CYRILLIC`→`x-mac-cyrillic`、`x-MacUkraine`→`x-mac-ukrainian`），系统 codec 缺失的项两边都不显示。
   - 上传/下载文件对话框用系统 `xdg-desktop-portal`（`prompt_for_paths`），外观由桌面决定；Xvfb 无头环境下 DDE 门户只渲染出空白 Qt 窗口、GTK 门户不弹窗，T28 的端到端验证用 mock 门户完成（真实桌面由系统门户提供对话框）。
   - 下载收尾的 `cd`/`rz -be` 依赖真实 zssh 的 Ctrl+@ 本地/远端切换；自动化环境用 bash 替身无法验证切换后的本地执行，只验证到 `sz "${files[@]}"` 与 ZMODEM 启动，命令串与时序由单测覆盖。
   - 编码面板键盘选择只重绘选中行，不做滚动跟随（原版 `DListView` 可能自动滚到选中项）。
   - 上传命令按原版直接以空格拼接文件名（`sz a b `），不额外做 shell 转义。
5. **主题（T21 已知差异）**
   - 动态配色（`availableColorSchemes()` 里除基础/内置外的 9 套）原版按 `isCommunityEdition()` 仅社区版显示；本移植视为社区版始终显示（当前专业版系统上原版会隐藏这 9 项）。
   - 自定义主题取色用 6×8 标准色板弹层替代系统 `DColorDialog`（不支持任意 RGB/HSV 取色）。
   - “跟随系统”在打开主题菜单/切换时读取系统色型（`org.deepin.dde.appearance/Global_Theme`），未监听其变化实时跟随（原版由 DTK 信号驱动）。
   - 子菜单过高时用滚动容器兜底（QMenu 滚动箭头语义）；滚动后悬停高亮可能残留到上次悬停项（gpui 滚动不重发 hover-exit，属观感差异）。
6. **远程管理（T23 已知差异）**
   - 端口在原版是 `DSpinBox(0..65535)`（非法输入根本打不进去、越界自动夹取）；本移植是文本输入 + `u16` 校验，非法/越界统一弹“请输入端口”。
   - 密码在原版经 DBus Secret Service 持久化，本移植只存内存（不写 `server-config.conf`，重启后需重输）；连接时密码经 PTY 在提示符后注入，原版把 hex 编码后作为 expect 脚本 argv 传入。
   - 证书选择调用平台文件选择框（`prompt_for_paths`），不是 DTK `DTFileDialog`，外观随系统。
   - 服务器/分组/重名确认对话框都是窗口内叠层（原版是独立 QDialog 窗口）；高级表单在 600px 窗口下会按视口高度截断并滚动（原版 630/670 固定高）。
   - 告警气泡为自绘近似 `DAlertControl`（位置/配色对齐，淡出动画未做）；重名告警的 DDialog 用通用对话框卡片渲染。
   - 系统 bloom 主题的 `edit-delete` 图标是一条横线，不好用作删除键：列表删除按钮改用内置 Lucide `trash-2`（明暗两套描边）。
7. **自定义命令（T24 已知差异）**
   - 添加/编辑对话框是窗口内叠层（原版独立 QDialog 窗口）；重名告警、快捷键冲突提示同样用自绘 DDialog 卡片，告警气泡为近似 `DAlertControl`（无淡出动画）。
   - 原版添加成功后若“添加命令”按钮有焦点会把焦点还给按钮（鼠标点击默认取得焦点）；本移植统一把焦点还给列表条目。
   - 快捷键录制依赖 `KeySequenceEdit`：X11/GPUI 不产生 `Num*` 名称，小键盘拒绝只在配置/校验层生效（同 4.5）；命令快捷键匹配复用 `keys::matches_shortcut`，与设置快捷键同一套归一规则。
8. **雷神窗口（T27 已知差异）**
   - 隐藏用 `minimize_window()` 近似 Qt `hide()`：窗口仍留在任务栏/窗口列表（原版隐藏后不占任务栏），也没有原版自上而下/自下而上的高度动画（`quake_animation_duration` 设置项暂不驱动雷神动画）。
   - 失焦自动隐藏用 250ms 轮询窗口激活态，原版监听应用 `focusChanged` 信号即时触发；最多约 250ms 延迟。
   - 未实现多虚拟桌面记忆/切换：原版用 `m_desktopMap` 记录各桌面显隐，并通过 KDE DBus 切到雷神窗所在桌面。
   - 原版 `switchEnableResize` 按鼠标位置决定当次显示是否允许拉伸（不允许时 `setFixedHeight`）；本移植始终可拖高度，但用 `WM_NORMAL_HINTS` 固定宽度并限制 `[185, 主屏*2/3]`，未复刻按鼠标位置临时禁拖。
   - 雷神窗很矮时（最小 185px），设置/远程管理/自定义命令等窗口内叠层对话框沿用原版独立 QDialog 的固定尺寸，会被窗口裁切；原版是独立窗口不受雷神窗高度限制。右键菜单已改为在视口内滚动作为折中（原版 QMenu 是屏幕级弹窗）。
9. **桌面集成（T29 已知差异）**
   - 6.5.22 的 89MB `src/assets/deepin-terminal`（deepin-manual 帮助手册图片/视频）未随本包安装；手册入口/内容留 T33 按体积与许可再定。
   - `debian/deepin-terminal.desktop` 按原版逐字保留 DDE 私有组 `[NewWindow Shortcut Group]`/`[Quake Shortcut Group]`（组名无 `X-` 前缀）；现代 `desktop-file-validate` 会对此报 error，但 DDE 启动器依赖这些组，故不改名。
   - 不新增 D-Bus `.service` 激活文件：6.5.22 也没有，单实例服务 `com.deepin.terminal.reborn` 由进程启动时注册（T25）。

## T31 全量 parity 回归记录（2026-12-05）

环境：Xvfb :200（1600×900）+ kwin_x11 + 隔离 session bus；测试 HOME/XDG 在
`~/tmp/dt-t31`（会话结束清理）；二进制 `target/debug/deepin-terminal`（T31 修复后重编）。
逐项结果：

| 回归项 | 结果 |
| --- | --- |
| 启动与标题栏 | 1000×600 居中窗口；图标/标签/新建/汉堡菜单/最小化/最大化/关闭齐全；`app.log` 0 字节 |
| 回看与滚轮 | `seq 1 120` 后滚轮上翻，视口稳定显示 66–92 行；URL 行正常渲染 |
| 终端右键菜单 | 剪贴板空时“粘贴”按原版隐藏；上/下分屏窗格均可打开；T31 修复后菜单跨越分屏线完整显示（`deferred`，见 3.9） |
| 标题栏菜单/主题 | 新建窗口/自定义命令/远程管理/设置/主题/帮助/关于/退出；主题子菜单浅/深/跟随系统勾选、10 内置+9 动态+自定义 |
| 设置对话框 | 分组导航与全部行渲染；即时生效/恢复默认沿用 T19 证据；Esc 不关闭（原版 DSettingsDialog 行为） |
| 标签/分屏 | 加号与右键“新建标签页”均开新标签；横向分屏（上下）分屏线 1px Highlight；活动窗格焦点/编码面板正常 |
| 编码面板 | 分屏状态下从右键菜单打开，260px 覆盖层、UTF-8 ✓、列表完整 |
| 雷神窗 | DBus `entry ['-q']` 打开 1600×300 @ (0,0)；右键菜单在 300px 高度内可滚动到“设置”；无全屏项 |
| 稳定性 | 全流程无 panic/警告，`app.log` 0 字节 |

本次唯一发现的偏差：分屏后终端右键菜单被后绘制的兄弟窗格覆盖（原版 QMenu 是屏幕级弹窗）。
修复：`Terminal::render` 的菜单容器改用 `gpui_kit::deferred()`，在所有常规元素之后绘制；
单测/构建/`check.sh` 通过，分屏上下窗格与雷神窗菜单均复验。

## T32 中英 i18n 记录（2026-12-05）

- 对照表：`src/i18n.rs` `EN_PAIRS` 270 条，按中文键排序二分查找；`tr()` 返回静态串，
  `tr_args()` 顺序替换 `{}`（单测同时覆盖中英分支，测试环境固定中文）。
- 截图证据（Xvfb :200，隔离 HOME/DBus，临时目录 `~/tmp/dt-t32`）：
  - `en-menu.png`：New window / Custom commands / Remote management / Settings /
    Theme / Help / About / Quit；
  - `en-context.png`：Open in file manager / Horizontal split / Vertical split /
    Close workspace / New tab / Fullscreen / Find / Encoding / Custom commands /
    Remote management / Settings；
  - `en-settings2.png`：Basic/Interface/Tab titles/Shortcuts/Advanced/Cursor/Scroll/
    Window/Shell/Debuginfod 与行文案；
  - `en-help.png`：Shortcuts 帮助表（New tab/Copy/Paste/Find/Rename title/…）；
  - `en-about2.png`：About Deepin Terminal / Version / Homepage / Description；
  - `en-close.png`：Close this terminal? / Cancel / Close；
  - `zh-about7.png`：关于深度终端 / 版本 / 主页 / 描述。
- CLI：`LANG=en_US deepin-terminal --help` 输出 `Usage: … [options]` / `Options:`，
  `--bogus` 输出 `Unknown option 'bogus'.`；中文 locale 保持原 Qt zh_CN 文案。

## M9 已知差异收口记录（2026-12-06）

T34–T36 收口三项 P2 差异，均有单测与 Xvfb 手工证据：

| 任务 | 内容 | 证据 |
| --- | --- | --- |
| T34 | 分屏线拖动调比例 | `SplitNode.ratio` + 1px handle（`occlude` 防穿透），窗口根节点 move/up 驱动；`split_ratio_from_drag` 夹取最小 40px；左右/上下、嵌套分屏 Xvfb 实测；单测 `split_ratio_updates_by_path_and_clamps`/`split_drag_maps_pixels_and_keeps_min_pane` |
| T35 | 跨窗口拖标签合并 | `detach_tab` 释放点命中其他普通窗口时改走 `adopt_tab_at`；目标标签条按鼠标位置插入并激活，源窗口空则关闭；Xvfb 实测两窗口、插入下标、最后标签拖出关源窗 |
| T36 | 标签溢出滚动箭头 | dtk-gpui `TabBar` 新增 `scroll_offset/scroll_inset`、16px 左右箭头与点击滚动；命中/拖动/外部插入全部按滚动偏移换算；单测 `overflow_scroll_reserves_button_inset`、dtk-gpui 357 项通过；Xvfb 实测 8 标签滚动与“+”按钮露出 |

## 应用身份改名记录（2026-12-07，2026-12-08 统一为 gpterm）

先从 `deepin-terminal` 改为独立应用 `gpui-term`（带 `gterm` 别名），随后把名称统一为
`gpterm`：不再安装 `gterm` 别名，桌面文件/图标/包名也统一为 `gpterm`，避免一个应用三套名字。
app id 与用户配置目录的约定不变。

| 项 | 旧 | 新 |
| --- | --- | --- |
| Cargo 包 / 二进制 | `deepin-terminal` | `gpterm` |
| deb 包名 | `deepin-terminal` | `gpterm` |
| desktop / 图标 | `deepin-terminal.desktop` / `deepin-terminal.svg` | `gpterm.desktop` / `gpterm.svg` |
| DConfig 应用 id | `org.deepin.terminal` | `org.velaos.term` |
| 单实例 D-Bus 服务 | `com.deepin.terminal.reborn` | `org.velaos.term`（对象 `/window`、方法 `entry(as)` 不变） |
| 用户配置目录 | `~/.config/deepin/deepin-terminal` | **保持不变**（与原版双向兼容） |
| 应用版本 | `6.6.0`（旧同名包） | `0.1.0`（新包首个版本） |

同时修正打包：DConfig 元数据装到 dde-dconfig 真正扫描的
`/usr/share/dsg/configs/<appid>/`；移除 `deepin-debug-config` 元数据，因为其安装触发器会执行
系统里的 `deepin-terminal_debug.sh`，用未注册的原版 appid 调 `dde-dconfig` 而失败
（`not exist resouce:[org.deepin.terminal]`）。原版 6.5.22 的桌面文件翻译块不再逐字复制，
只保留中英文条目。

## 界面回归修复记录（2026-12-07）

安装为独立应用后做的一轮交互回归（Xvfb + openbox 实测）：

| 问题 | 根因 | 修复 | 证据 |
| --- | --- | --- | --- |
| 按住标题栏不能拖动窗口 | 应用层自己实现了 `start_window_move`，与 dtk-gpui `Titlebar` 内置拖动重复；第二次调用取消了窗管已开始的移动。另外标签条铺满中央区后，`TabBar` 对整行左键按下都 `prevent_default`，空白处也无法起拖 | 删除应用层的 `drag_pending` 拖动实现，交给 `Titlebar`；`TabBar` 只在真正命中标签时消费按下，空白区交给标题栏拖动（Qt 空白区 ignore 语义） | `xdotool` 拖动：图标区、标签条空白区窗口位置均发生变化；`widgets` 363 项单测通过 |
| 汉堡菜单除“主题”外无响应 | 旧安装包（6.6.0，T31 之前构建）的菜单点击分发问题 | 当前源码已修复；本轮在 Xvfb 下点击“新建窗口”会开新窗口、点击“退出”进程退出 | 新旧二进制对照：`/usr/bin/deepin-terminal`（旧）点第一项无反应，`target/debug/gpterm`（新）正常 |
| 启动器名称 | 沿用“GPUI 终端” | 启动器与窗口/关于统一显示 `gpterm`（包名与命令均为 `gpterm`） | `debian/gpterm.desktop` 的 `Name=gpterm` |
| 标题栏底色与窗口不一致 | dtk-gpui `Titlebar` 用 `DPalette::Base`（浅色 #FFFFFF）作背景，窗口/标签条用 `Window`（#F8F8F8） | 改用 `Window`（Qt QWidget 默认 Window role） | 截图取色：标题栏 (5,5)=#F8F8F8，与标签条 (700,15) 一致；改前为 #FFFFFF |
| 窗口只有上面两个圆角 | 根容器按实际几何判定“铺满显示区”而画方角，`Titlebar` 只看应用自己的 `maximized` 状态；窗管最大化/平铺后状态滞后，导致上圆下方 | `Titlebar` 的方角判定改为 `maximized || window.is_maximized() || screen_filled`，与根容器同源 | Xvfb 下用 `wmctrl` 外部最大化后复测 |
| 选中/反色高亮背景不显示 | `ShapedLine::paint` 只画字形与装饰，`TextRun` 的背景必须单独调用 `paint_background`；终端从未调用，反色（nvtop 选中行）和选区背景都被静默丢弃。选区此前还只是 `Color4` 的 35% 叠色 | 增加背景绘制 pass（背景 → 搜索命中 → 文字）；选区按视口逐行展开，选中单元改用 DTK `Highlight` 背景 + `HighlightedText` 前景（Qt 语义） | Xvfb 截屏：反色行出现 144×60 高亮块，纯绿色像素 225 → 2288；148 项单测通过。注：早前误把 3074 px `#024CCA` 当作选区证据，那其实是活动标签的底色 |
| 汉堡菜单项时灵时不灵 | `TitlebarMenu` 面板没有 `occlude()`：压在下方的全窗口关闭遮罩和菜单项同时收到左键按下，遮罩在按下时就关掉菜单，真实鼠标抬起时 click 已随菜单消失（合成点击的 down/up 同批处理，所以自动化测试常能通过） | dtk-gpui `TitlebarMenu` 根节点加 `.occlude()` | `GPUI_TERM_MENU_TRACE=1` 日志：修复前点菜单项先出现 `scrim down left` 再出现 `item action=6`；修复后点菜单项只有 `item`，点空白只有 `scrim`；Xvfb 像素对比设置/帮助/关于均有可见变化 |

## 维护方式

- 每完成一个里程碑，把对应行状态改为 ✅ 并在「备注」写证据（测试名/截图/commit）。
- 新增差异直接追加到「已知重点差异」，解决后注明里程碑与 commit，不删历史。
- 状态只能由验证过的人/会话升级，禁止未验证就标 ✅。
