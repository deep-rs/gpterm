# 项目计划：deepin-terminal

<!-- 本文件是接力的「计划层」真相源：里程碑完成就勾选，决策与死路只追加不删改。
     全部完成或终止时：在文件顶部另起一行写入「退出标记」——HTML 注释内写 RELAY:EXIT
     （格式见仓库 README / /relay complete 的指引），无人值守链式会话据此停止。 -->

## 目标与范围

用 Rust 在 GPUI Kit + dtk-gpui 上 1:1 复刻 deepin-terminal 6.5.22（Qt/DTK 版）的功能与交互，
应用版本从 6.6.0 起；最终交付可替代原版的二进制与 deb 包，并作为 dtk-gpui 的真实应用验证。

- 功能范围：以 `~/work/repo/deepin-terminal`（tag 6.5.22）为唯一基线做完整功能对齐；
  不追平系统已装的 6.5.40，不新增 6.5.22 之外的功能。
- 兼容范围：读取/写回原版 `config.conf`、`server-config.conf`、`customTheme.colorscheme`、
  `wininfo-config.conf` 等用户数据时不得丢失或破坏原版可读性。
- 组件边界：缺失的控件/能力优先在 `../dtk-gpui` 补齐，不在本应用内临时绕过；不 fork gpui-kit。
- 工程范围：项目纳入 git；先补 README、AGENTS、功能对照矩阵、门禁脚本与测试基线，再进入功能开发。
- 平台：以 Linux/X11 为主；Wayland 专属行为不作为 6.5.22 功能对齐的阻塞项。

## 里程碑

- [x] M1 工程基线与 6.6.0 版本 —— 验收：git 有基线提交；cargo build/test --offline --locked 通过；README/AGENTS/docs/parity.md 存在；Cargo、debian/changelog、About 三处版本均为 6.6.0；构建产物未入库。
- [x] M2 原版配置与数据兼容 —— 验收：用原版 fixtures 做读取/写回往返测试通过；config.conf（DSettings 点号段与斜杠段）、server-config.conf（INI 分组）、customTheme.colorscheme、wininfo-config.conf 均无数据丢失，写回后原版仍可解析。
- [x] M3 终端核心行为对齐 —— 验收：TermWidget 行为清单逐项通过（进程退出/自动关闭、搜索回滚定位、光标形状与闪烁、历史行数、鼠标滚轮上报、透明度/模糊、右键菜单全项、字体选择），关键行为有单测或手工证据。
- [x] M4 窗口、标签与分屏对齐 —— 验收：TabBar/TermWidgetPage 行为清单通过（拖拽排序、拖出成新窗口、右键菜单、内联重命名、四方向焦点、关闭工作区语义、窗口模式与几何持久化），关键界面截图与原版无未记录差异。
- [ ] M5 设置、主题与快捷键对齐 —— 验收：DSettingsDialog 等价界面覆盖原版全部设置项且可持久化；快捷键管理器支持查看/修改/冲突检测/恢复默认；主题菜单含跟随系统/浅/深/10 内置/自定义主题编辑与预览；字体选择器可用。
- [ ] M6 远程管理与自定义命令对齐 —— 验收：右侧面板的分组、搜索、增删改、密码/私钥/编码等字段、连接与执行行为与原版一致；server-config 与自定义命令配置双向兼容。
- [ ] M7 系统集成与扩展功能对齐 —— 验收：DBus 单实例与参数转发、CLI 全选项（-w/--work-directory、-m、-C、-q、--keep-open）、雷神窗口、编码切换、sz/rz 上传下载、dsg-terminal-exec:// 协议均通过手工验收。
- [ ] M8 打包、回归与收尾 —— 验收：6.6.0 deb 构建并在测试机安装冒烟通过；docs/parity.md 全部条目通过；中英 i18n 接入；scripts/check.sh 通过；README/交接文档齐全。
## 当前焦点
- 当前里程碑：M5
- 下一步精确动作：T20 已完成（快捷键查看/录制修改/冲突检测/清空/恢复默认，`shortcut_null` 与内置 Ins 复制粘贴、`switch_label_win_N` 配置化一并落地）。下一步 **M5/T21 主题系统对齐**——按原版 `Settings::createThemeMenu`/`themepreviewarea`/`customthemesettingdialog` 实现主题菜单：跟随系统（Light/Dark 取 DTK 色型）、浅/深、10 套内置、自定义主题编辑与预览；配置写 `basic.interface.theme`/`expand_theme`（自定义存 customTheme.colorscheme 绝对路径）。`docs/parity.md` 4.1/4.5 已更新。
- M4 遗留差异（不阻塞 M5）：分屏线不可拖动调比例（M8）；标签高度 40/32（原版 36/24）；跨窗口拖入合并不支持；标签溢出无滚动箭头；重命名“插入”在光标处追加；几何只在关闭时落盘（原版另有 resize 300ms 防抖写入，最终结果等价）；新窗口模式跟随 `use_on_starting`（与 `-m` 无关，符合原版 `createNormalWindow` 语义）。

## 阶段拆解（当前里程碑内，可选）

<!-- 由 relay.js task/phase 命令生成，真相源 .relay/plan.json；发现记 findings：relay.js note "…" -->

- [x] T19 DSettingsDialog 等价设置界面：补齐全部设置项与布局
- [x] T20 快捷键管理器：查看/修改/冲突检测/恢复默认
- [ ] T21 主题系统对齐：跟随系统/浅深/10 内置/自定义主题编辑与预览

## 决策与死路（追加式）
- 2026-12-03 初始化计划。
- 2026-12-03 用户确认目标：功能完整 1:1（以 6.5.22 为基线）；应用版本从 6.6.0 起，不追平系统 6.5.40，不新增功能。
- 2026-12-03 用户确认：要做原版配置/数据适配；缺失控件在 dtk-gpui 里补；项目纳入 git，先补工程基线再开发。
- 2026-12-03 M1 完成：git 基线提交（f9b7629）、文档与 6.6.0 版本（4ac136c）、SPDX 头+零警告+check.sh（第三个提交）；门禁 `scripts/check.sh` 要求零警告、版本三处一致、构建产物不入库；SPDX 头统一为新文件 2026、hold 为 UnionTech Software Technology Co., Ltd.；`.relay/board.*` 为 relay.js 生成物不入库。
- 2026-12-03 M2 完成：T6–T9 全部 done，16 个单测全过、`check.sh` 通过。配置兼容事实：`config.conf` 扁平段与 DSettings 点号段双读双写；`server-config.conf`/`command-config.conf` 原版 INI 分组；`customTheme.colorscheme` 读写 `[ColorN]/[ColorNIntense]`+`TitleStyle` 并保留未知键；`wininfo-config.conf` 用 `[General] window_width/window_height` 并保留 quake 等未知键。主题语义按原版：`theme` 仅 Light/Dark（其它值归一 Dark 并清空 expand），`expand_theme` 存内置主题名或 customTheme 绝对路径。
- 2026-12-03 M3/T10 完成：新增 `terminal::ExitPolicy`（默认自动关闭；`--keep-open` 与 `-e` 保留终端；`-C` 非 keep-open 自动补 `exit`）与 `LaunchOptions`（仅窗口首标签继承 CLI 属性，新标签/分屏默认自动关闭）。退出收尾按原版 `closeSplit`：多分屏只移除该分屏，最后一个终端关标签，最后一个标签关窗口（`close_window_if_empty` + `defer` 关窗）。keep-open 退出按 `Session::done`：0 退出打印 "Press any keys to exit"、非 0 改会话标题，任意键关闭。Xvfb 实测 4 场景（-e/-C/默认 exit/--keep-open+exit），25 项单测与 `check.sh` 通过。已知差异：本仓 `expand_title` 的 `%w` 仍是 cwd（原版 `%w` 是 shell 标题），非 0 退出的标题反馈不可见，留 M4/T16 修。
- 2026-12-03 M3/T11 完成：搜索改为全历史匹配（`grid.topmost_line..bottommost_line`，含 scrollback），行文本跳过宽字符占位并裁行尾空白；next/prev 按原版方向（上次命中 end/start）并在端点回绕；命中行滚到视口顶部（`-line` 钳制）并设为选区高亮；原版固定大小写敏感，复选框默认勾选。附带修复两个搜索路径阻塞 bug：搜索框 InputEvent 订阅里 `weak.update(MainWindow)` 自更新 panic（改用回调 `&mut self`）；`build_rows` 用绝对行当视口行并跳过负行，滚到历史时整屏空白（改用 `point_to_viewport` 映射）。7 项 search 单测、32 项全量单测、`check.sh` 通过；Xvfb 实测 row 42 回滚、双向回绕、大小写开关。
- 2026-12-03 M3/T12 完成（`286bd8f`）：光标四形状 0..3 + DECSCUSR 覆盖（`TermConfig.default_cursor_style` + `Term::cursor_style()`）；闪烁 500ms 半周期、按键/焦点重置相位、失焦停闪且方块转描边；历史行数运行时经 `Term::set_options` 缩容；滚轮 3 行/格（gpui `Lines(3)`、方向修正）、程序鼠标模式上报 64/65（legacy+SGR）、备用屏幕模拟 Up/Down 并补 DECCKM SS3、Ctrl+滚轮仅焦点终端缩放、`scroll_on_key`。设置对话框临时状态改为从已保存配置初始化、光标形状改四选一。顺带修正 `Rgb::hsla`/`hsla_from` 把 RGB 当 HSL 的配色 bug。38 项单测 + `check.sh` 通过；Xvfb 实测四形状/闪烁/失焦/历史 5000→100/滚轮 3 行/less/64+65/ctrl 缩放。已知差异：负 history（原版=无限文件历史）按 0 处理；设置对话框 Input 点击不聚焦（穿透到终端，Tab 可用）留 M5。
- 2026-12-03 M3/T13 完成（dtk-gpui `a885b32` + 本仓 `5aa358e`）：dtk-gpui 新增 `widgets::window_effects`（X11 合成器=`_NET_WM_CM_Sn` 选择所有者、窗口特效=KDE/deepin 模糊 atom；Wayland 视为开启）；`effective_opacity` 特效关闭强制 100%，`sync_window_effects` 每帧同步 surface Blurred/Transparent/Opaque 并按设备像素写整窗 `_KDE_NET_WM_BLUR_BEHIND_REGION`，`ensure_watcher` 500ms 探测。应用侧主/新窗口都走 `App::open_window`（去掉 Root/WindowBorder 的 20px 边距与阴影），根容器按系统圆角裁切、透明时不铺底色；终端背景用 effective_opacity，canvas 不再叠加；设置项按 `hasComposite()` 显隐；modal 截断冒泡 + `dialog_field` 显式聚焦，修复点击 Input 不聚焦。39 项单测 + `check.sh`；Xvfb+kwin（llvmpipe、blurEnabled）实测 40/60% 真实透视与模糊、100% 不透明且清模糊区、取消模糊实时删属性、滑杆实时保存、杀掉合成器 500ms 内退化不透明并隐藏设置项。已知：X11 无合成器时按原版强制不透明；Wayland 行为未实机验证（不阻塞）。
- 2026-12-03 M3/T14 完成（`7c5eece`）：右键菜单按原版 `TermWidget::addMenuActions` 逐项对齐（链接/邮箱热区→复制→粘贴→打开→在文件管理器中打开→横/纵分屏→关闭工作区/其他→新建标签页→全屏/退出全屏→查找→搜索子菜单→编码→自定义命令→远程管理→上传/下载→设置），分隔线、显隐与使能条件与原版一致；右键先 `setFocus` 并收起搜索栏（`showPlugin(NONE)`）；链接文案/`mailto:`/`http://` 补全、`dde-file-manager -n|--show-item`、`xdg-open`、搜索 URL 编码均对齐。关键修复：菜单动作不能在终端实体自己的 update 回调里同步派发（窗口侧会 read/update 同一 Terminal），改为先同步收菜单、下一帧在借用外调用 action handler——“关闭工作区”原会触发 `cannot read Terminal while it is already being updated` panic。50 项单测 + `check.sh`；Xvfb 实测无选区/有选区/链接/邮箱菜单、复制链接与邮箱、打开/文件管理器参数、搜索子菜单 URL、全屏与退出全屏、查找、设置、新建标签页、关闭工作区。已知：远端上传/下载仅入口（M7）；雷神模式隐藏全屏项未接入（M7）；分屏后窗格白屏为既有布局问题（M4，parity 2.6）。
- 2026-12-04 M3/T15 完成（dtk-gpui `600a2b8` + 本仓 `d99c01c`，M3 关闭）：新增 `src/fonts.rs` 固化原版字体规则——默认 `Noto Sans Mono`/字号 11（5..50）、`QFont::setPointSize` 按 96 DPI `qRound(point*96/72)`、行高=ascent+descent、列宽=REPCHAR 平均 advance 四舍五入；**坑：GPUI `descent()` 返回负数**，必须 `abs()`（首版行高 12 导致输出行重叠）。设置对话框字体改等宽下拉（白名单+REPCHAR 实测，dtk-gpui ComboBox 弹层改 `deferred` 绘制修遮挡）；默认字体不可用时仅未显式配置才回退系统 fixed 字体。Ctrl+滚轮/缩放只改终端显示 pointSize（越界忽略、不落盘），Ctrl+0 回设置字号；改字体保留缩放、改字号重置缩放；打开设置对话框重置临时控件。57 单测 + `check.sh`；Xvfb 实测字体切换（行高 20→17）、字号 5/11/16/50、Ctrl+滚轮后配置不变、Ctrl+0 像素级还原、重启持久化、弹层遮挡修复。已知：ComboBox 弹层无滚动（>10 项不可达，M5 随 DSettings 完整化处理）。
- 2026-12-04 M4/T16 完成（dtk-gpui `6add2de` + 本仓 `8b94455`，手工 Xvfb 验收）：TabBar 全量对齐——(1) 拖拽排序走组件 `DragEnd::Reorder`，标签条 `mouse_down` 内 `window.prevent_default()` 让标题栏拖窗让位（否则拖标签先移动窗口），根节点 `on_mouse_move` 转发 `window_drag_update`；标签宽 clamp 110..450（原版 `minimumTabSizeHint/maximumTabSizeHint`）。(2) 拖出成新窗口：出条 10px 判 `DragEnd::Detach`，`MainWindow::new_with_tabs` 接管 Terminal 实体并重绑 action/exit/menu 回调，窗口原点=释放点，原窗口无标签则关闭且**不写被拖走窗口的几何**（`close_window_if_empty_impl(save_geometry=false)`）。(3) 右键菜单三项（关闭标签页/关闭其他标签页/重命名标题），单标签时禁用“关闭其他”；中键关闭；关闭有前台进程的标签先弹原版确认文案。(4) 重命名对话框：普通/远程两行格式 + 插入占位符菜单（7/5 项，zh_CN 原文），写每终端自定义格式；`src/titles.rs` 实现 `%n/%d/%D/%#/%u/%U/%h/%w` 展开与空标题兜底 `Terminal`，`%w` 从 cwd 改为 shell 标题（修 T10 遗留）。(5) **根因修复：自 M3 起标签条从未显示**——中间槽 wrapper 只有 `h(px)` 没有宽度，`TabBar` 的 `w_full()` 解析为 0；补 `.w_full()` 后恢复。(6) 标签条高度 40/32（原版 36/24），为容纳 32px 关闭按钮与原版 DTK 内边距，记差异。单测 61 项（+4 titles）、dtk-gpui 354 项（+2 tabbar）、`check.sh` 全过；Xvfb 实测右键菜单/重命名（含插入 `%#: %n - %d`）/多标签各自格式/排序/最窄最宽标签/拖出并保留会话/拖出最后一个标签关原窗/关闭其他/运行进程确认与确认关闭。已知差异：跨窗口拖入合并未实现（原版 `insertFromMimeData`）；标签溢出无左右滚动箭头；插入菜单在光标处追加而非替换全选。
- 2026-12-04 M4/T17 完成（本仓 `49fc484`，手工 Xvfb 验收）：分屏与工作区语义对齐——(1) **白屏根因**：`render_pane_node` 非叶分支 `div().flex_1()` 漏 `.flex()`，display 默认 Block，两个子窗格排成全宽×零高、同原点，整页只剩容器底色；补 `.flex()`。(2) 方向语义与菜单一致（横向=上下 / 纵向=左右）；第 1 层两向可分、第 2 层只能分与父分割器垂直的方向、第 3 层起禁止（`getTermLayer` + splitter 方向），总数按 `MAXWIDGETCOUNT`（每窗口近似）忽略；分屏线 1px 取 `DPalette::Highlight`。(3) 新分屏继承当前 `workingDirectory()`、`setCurrentTerminal` 语义成为活动窗格并聚焦；Tab 切换/新建分屏后焦点交还当前工作区，标签标题跟随活动窗格。(4) 四方向焦点按原版 `focusNavigation`：当前窗格边缘外 1px 探测点、树序首命中、`QRect::contains(QPoint)` 含边界、无命中不动（不环绕）。(5) 关闭语义按 `closeSplit`：多分屏只关当前（`hasRunningProcess` 时 count=1 原版文案确认）；最后终端等价关标签；关闭其他工作区只提示一次其他分屏运行进程数；收缩时 `replaceWidget` 提升兄弟子树并让 `findChild` 首个终端接管焦点；shell 自动退出走同一收缩路径。(6) **GPUI 坑**：Terminal 的 key/focus 回调在自身 update 内同步派发 TerminalAction，窗口侧读取同一实体触发 double-lease panic（`Terminal::new` 末尾 focus 即启动崩溃）；`bind_terminal_handlers` 统一 `window.defer` 派发，`adopt_tabs` 复用。(7) 拖出标签的新窗口补键盘焦点（原版 `show()` 语义）；重命名对话框关闭后归还焦点。67 项单测（+6：几何导航/layer 规则/树收缩）、`check.sh` 全过；Xvfb 实测左右/上下/2×2、四方向与边界 no-op、新窗格键入、cwd 继承、标题跟随、Alt+Q 关闭（取消/确认/进程被杀/最后窗格关标签退出）、Ctrl+Shift+Q、菜单层级显隐、shell exit 自动收缩、拖出窗口内分屏。已知差异：分屏线不能拖动调比例（QSplitter handle 拖拽，M8 收口）。
- 2026-12-04 M4/T18 完成（M4 关闭，手工 Xvfb 验收）：窗口模式与几何持久化——(1) `src/window.rs` 固化 `WindowMode`（`normal|maximum|fullscreen|splitscreen` ↔ 设置值 `window_normal|window_maximum|fullscreen|split_screen`）与 `half_screen_size`（有合成器 `w/2 × h-1`、无合成器 `w/2-2 × h-3`）、半屏保存过滤；`-m/--window-mode[=]` 解析 + 非法值打印 help 退出 0（原版 `showHelp`）；设置项 `advanced.window.use_on_starting`（`Settings` 新增字段，读写保留）。`-m` 覆盖设置项；normal 读 wininfo 尺寸并居中，maximum/fullscreen 1000×600 居中后最大化/全屏，splitscreen 半屏 + 方角（`setWindowRadius(0)`）。(2) **GPUI 坑**：`Window::new` 在 MapWindow 前发 `_NET_WM_STATE` 客户端消息，kwin 丢弃 → `WindowBounds::Maximized/Fullscreen` 实际不生效；改为窗口化建窗、在 `MainWindow::new_with_tabs`（已映射）补 `zoom_window`；全屏同步切会 SIGSEGV，必须 `window.defer`。(3) 几何落盘：`m_IfUseLastSize` 语义（非 normal 启动不写）、半屏/半屏+1 不写、最大化/全屏写还原尺寸；补 `window.on_window_should_close` 覆盖窗管关闭（原先只有自绘关闭按钮落盘）。(4) 全屏标题栏接 dtk-gpui `with_quit_full`/`on_quit_full`（退出全屏按钮）。74→76 项单测（+5 window、+2 cli、+2 config 往返）、`check.sh` 全过；Xvfb+kwin 实测四模式、非法值、设置项优先级、新窗口继承、半屏边界 960×1079/960×1080 不写而 960×1078 写、maximum/fullscreen/splitscreen 关闭不写、最大化/全屏关闭写还原尺寸、退出全屏按钮与 F11。已知差异：窗口位置由窗管放置；resize 300ms 防抖保存未做（关闭时统一落盘，最终结果一致）。
- 2026-12-04 M5/T19 完成（dtk-gpui `a3cb49e` + 本仓 `822a91c`，手工 Xvfb 验收）：DSettingsDialog 全量对齐——原版语义勘误：**无确定/取消，修改即时生效**（非 HANDOFF-012 猜的“确定写回/取消丢弃”），只有底部“恢复默认”（`settings->reset()` 全量重置，含主题回 Dark、字体回退）。`src/settings_ui.rs` 用静态描述表固化 190px 导航（基础/高级两级分组）+ 内容区全部行几何（分组标题 16 MEDIUM + 分隔线、子分组 14 MEDIUM 缩进、行 label 2/5 + 控件 3/5），`settings_ui_covers_every_default_config_option` 与 `assets/default-config.json` 双向校验；`Settings` 新增 special_characters/set_cursor_position/opacity_on_ctrl_shift_updown/window_auto_hide_raytheon/quake_animation_duration/enable_ctrl_flow/enable_debuginfod/debuginfod_urls，默认值逐项对齐（`Settings::defaults` 常量 + `reset_to_defaults` 保留未知键），新增 3 项 config 往返/默认测试。交互：勾选/下拉/分段控件/滑杆即时写盘并经 `apply_settings_live` 推给所有终端；文本框 Enter/失焦/关闭对话框（标题栏 X、菜单关闭）flush 提交。**坑**：dtk-gpui Slider 不派发事件，透明度/雷神动画必须 `cx.observe(SliderState)`；`InputEvent` 无 Submit，提交用 `PressEnter{..}|Blur`；ComboBox 长列表（字体 >10 项）原先不可达，给 dtk-gpui 补弹层滚动（popup_offset、滚轮、绝对索引、滚动条手柄，356 项测试）。其它：标签标题格式“插入”占位符菜单；Shell 下拉读 `/etc/shells`（`$SHELL` 不在列表时仍保留）；窗口启动模式写 `window_normal|window_maximum|fullscreen|split_screen`；debuginfod URL 行随开关显隐并重排；快捷键页只读（编辑归 T20）。Xvfb+kwin 实测分组导航/全部控件即时落盘（含 opacity=57、font_size=20 关闭 flush、字体 Source Han Mono 弹层滚动选中）、debuginfod 显隐、恢复默认、重启持久化；无合成器会话隐藏透明度/模糊行（T13 路径复验）。已知差异：快捷键页只列当前绑定不可改（T20）；“插入”在光标处追加；设置对话框不支持 ESC 关闭（原版 DSettingsDialog 也不响应 ESC，符合）。
- 2026-12-04 M5/T20 完成（dtk-gpui 未改仓库接口，仅 KeySequenceEdit 提示可定制；本仓待提交，手工 Xvfb 验收）：快捷键管理器——新增 `src/shortcuts.rs`（`config_name`、`is_disabled`/`shortcut_null`、`check_shortcut`、`conflict_message_parts`；单键仅 F1–F12、`Num*` 拒绝、内置 F1/Ctrl+C/Ctrl+D/Shift+Ins/Ctrl+Ins/Alt+M、设置内 `converUpToDown` 归一与自定义命令冲突）；`keys::matches_shortcut` 重写为 Qt/GPUI 键名与 Shift 符号归一，`shortcut_null` 永不匹配；设置页 33 行改用 dtk-gpui `KeySequenceEdit`（点击录制、DKeyLabel 胶囊、`输入新快捷键` 提示），事件经 `cx.defer` 回窗口（组件 update 内同步派发，直接读会 double-lease），按原版 `editingFinished` 处理 Esc 取消/Backspace 清空/校验后写回，冲突弹红色按键提示层（确定或 Esc 关闭），改动即时 `apply_settings_live` 推给所有终端；`reset_to_defaults` + `sync_settings_dialog` 恢复默认与重开同步。顺带补齐内置 Ins 复制粘贴；`switch_label_win_N` 从写死 Ctrl+Shift+数字改为读配置（9 且标签数 >9 选最后一个）。95 项单测（+12 `shortcut_manager_*`）/ dtk-gpui 356 项 / `check.sh`；Xvfb+kwin 实测冲突/无效单键/内置/自定义命令、F5 允许、Backspace/Esc、改键即时生效与旧键失效、重启保持、恢复默认。已知差异：GPUI/X11 键名把数字小键盘 `kp_` 前缀去掉，录制层无法生成 `Num*`（拒绝只在配置校验层生效）。

## 接力索引
- 会话账本：`.relay/state.json`
- 交接文档：`.relay/journal/HANDOFF-*.md`（以最新为准）
- 约定：`.relay/` 建议纳入版本库（团队接力）；个人项目可自行 gitignore。
