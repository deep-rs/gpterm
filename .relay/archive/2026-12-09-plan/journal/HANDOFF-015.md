# HANDOFF-015（会话 #34 → 下一会话）
会话：sess_4c2b5564-ff6d-44f6-8994-f24651b34405  日期：2026-12-05  基线：`main` @ d13eceb（dtk-gpui @ 2b92816）

## 一句话状态
**M5/T21 已完成（M5 全部任务收口）**：主题系统对齐原版——标题栏「主题」子菜单含
浅色/深色/跟随系统、Theme1–Theme10（Elementary…One light）、9 套社区动态配色与
自定义主题；悬停预览/离开还原、勾选态、写回 `config.conf` 与 DTK DConfig
`themeType`；自定义主题对话框对齐 `CustomThemeSettingDialog`（439×113 预览、浅/深
单选、前景/背景/PS1/PS2 四色 + 6×8 调色板），保存到 `customTheme.colorscheme`
并即时切换，重启保持。102 项应用单测 / dtk-gpui 全过 / `scripts/check.sh` /
Xvfb+kwin 截图 00–42 实测通过。下一步 **M6/T22 右侧插件面板框架与搜索**。

## 已完成（含证据）
- 本仓提交：`d13eceb feat(theme): 主题系统对齐——跟随系统/浅深/10 内置/自定义编辑与预览（T21）`；
  dtk-gpui 提交：`2b92816 feat(titlebarmenu): 叶子项悬停回调与子菜单纵向翻转/滚动`。
  改动文件：`src/theme.rs`（重写）、`src/app.rs`、`src/main.rs`、`src/icons.rs`、
  `docs/parity.md`；`../dtk-gpui/widgets/src/window.rs`。
- `src/theme.rs`：
  - `BUILTIN_THEMES`（Theme1..Theme10）/`BUILTIN_THEME_LABELS`（Elementary…One
    light）/`DYNAMIC_THEMES`（9 套）/`SOURCES`（21 套 .colorscheme 内嵌）；
  - `ColorScheme`（light_ui/background/foreground/colors[16]/cursor）+
    `parse_scheme`/`resolve`/`resolve_with`/`selection`；
  - `ThemeChoice`（Light/Dark/Auto/Builtin/Dynamic/Custom），`action()` 以 1000
    为基；`menu_items()` 按原版 `addThemeMenuItems` 顺序生成；`selection_for_choice`
    得勾选态；
  - `AppThemeType`（0 跟随/1 浅/2 深）读写 DTK DConfig
    `org.deepin.terminal/org.deepin.dtk.preference/themeType`（**应用 id 是
    org.deepin.terminal**，不是 deepin-terminal）；
  - `detect_system_light`/`parse_global_theme`（`org.deepin.dde.appearance/Global_Theme`）；
    `StartupTheme`/`startup_theme()`；
  - `custom_theme_path()`/`save_custom_scheme`/`ensure_custom_theme_file`（首次运行
    创建）；`CustomThemeDraft`（只改前景/背景/Color2Intense/Color4Intense 与
    TitleStyle，其余键原样保留）+ `CustomColor`；
  - 7 项单测（菜单顺序与勾选、action 往返、设置对映射、DConfig/系统色型解析、
    自定义默认值往返、草稿只改四色、全部菜单项可解析）。
- `src/app.rs`：
  - `CustomThemeEditor`/`preview_theme`/`committed_scheme`/`commit_theme`：悬停仅
    套用（不写配置），离开/关闭还原（follow-system 时按系统色型解析）；
  - 主题菜单：`TitlebarMenu` 子菜单 + `on_hover_leaf`（进入预览/离开还原）、
    `anchor_y`/`max_height`（翻转/滚动）、`menu_seq`（每次打开唯一 id，重置滚动与
    残留悬停）；
  - 自定义主题对话框：459×378、439×113 预览（headbar 图 + 背景 + PS1/前景/PS2
    示例文案）、浅/深 RadioButton、四色块、209px 取消/确定 + 3px 分隔；取色弹层
    （6×8 色板 + 当前颜色）；取消/Esc 还原、确定写盘并切主题；
  - Esc/Enter 走 `root.capture_key_down`（终端在冒泡阶段吞 Escape）；Tab 仍冒泡；
  - `reset_settings` 写 DConfig Dark、清跟随/预览/编辑态；`sync_settings_dialog`
    重读系统色型；
  - 菜单打开时刷新 `system_light`，关闭（含 scrim 点击）还原预览。
- `src/main.rs`：启动先 `ensure_custom_theme_file`，再 `startup_theme` 解析初始配色
  （跟随系统时看系统色型）。
- `src/icons.rs`：`headbar(light)` 用 `rasterize_svg_cached` 439 逻辑像素。
- dtk-gpui `TitlebarMenu`：`on_hover_leaf`（进入/离开叶子项）、`anchor_y`（子菜单
  纵向翻转，下方不足时上移且顶边 ≥0）、`max_height`（`ScrollableElement` 滚动兜底）、
  子菜单面板透传。
- `docs/parity.md` 4.3/4.4 → ✅（含证据），已知差异第 5 条。

## Xvfb 实测（隔离 `:182`，1920x1080，kwin，`XDG_CONFIG_HOME=~/tmp/dt-t21/config`）
截图 `~/tmp/dt-t21/shots/`（00–42）：
- 主题子菜单：顺序/分隔线/勾选；悬停 Theme2 立即预览、移出还原；子菜单在窗口下方
  不足时上移；自定义主题项打开对话框；
- 提交：浅色 → `theme=Light` + `themeType=1`；Theme4（Bim）→ `expand_theme=Theme4`
  + `theme=Dark` + `themeType=2`；Ubuntu → `expand_theme=Ubuntu` + `themeType=2`；
- 跟随系统：`theme=Light` + `themeType=0`（系统 `Global_Theme=custom.light`）；
  浅色/深色/跟随系统互相切换，终端背景/前景/ANSI 与预览一致；
- 自定义：改前景/背景/PS1/PS2 → 确定写 `customTheme.colorscheme`
  （Foreground=255,0,0 等）+ `expand_theme=<绝对路径>` + `theme=Dark` +
  `themeType=2`，重启后仍是自定义主题；
- 自定义对话框：RadioButton 切换、四色块选中态、取色弹层、Esc 先关弹层再取消、
  Enter=确定；
- 测试环境已停（Xvfb/kwin 按 PID 清理），DConfig themeType 已还原用户原值 0。

## 关键决策与事实（务必沿用）
- **DConfig 应用 id 是 `org.deepin.terminal`**：`themeType` 写在
  `/org/deepin/terminal/org.deepin.dtk.preference/themeType`；写错 id
  （deepin-terminal）原版/DTK 读不到。
- **配置语义**：`basic.interface.theme` 只存 Light/Dark；`expand_theme` 存内置名/
  动态名/`customTheme.colorscheme` 绝对路径；跟随系统时 theme 仍写 Light/Dark
  （按系统色型），`themeType=0` 才表示跟随；切换浅/深清空 expand（原版
  `setColorScheme` 已实现）。
- **悬停预览必须区分“已提交配色”与“预览配色”**：还原时用 `committed_scheme()`
  （跟随系统按系统色型解析），不能用原始 `settings.theme`（会还原成错误色型）。
- **Esc 必须在 capture 阶段处理**：终端焦点节点在冒泡阶段消费 Escape（Esc 是
  vi/readline 键），`on_key_down` 收不到；Tab 焦点导航保持冒泡。
- **菜单每次打开用唯一 id**（`main-menu-{seq}`）：TitlebarMenu 的滚动/悬停状态按
  元素 id 缓存，复用 id 会带出上次的悬停高亮和滚动位置。
- **子菜单翻转/滚动在 dtk-gpui 内做**：`anchor_y`（窗口顶边）+ `max_height`；
  应用侧只传窗口高度与项数，不要自行计算偏移。
- 自定义主题文件：`~/.config/deepin-terminal/customTheme.colorscheme`（QSettings
  IniFormat：`[Color0]`…`[Color15]`/`[Color0Intense]`…/`[CustomTheme]`
  `TitleStyle`），未识别键必须原样保留。
- 动态配色 9 套按“社区版始终显示”处理（原版专业版隐藏）；取色用 6×8 标准色板，
  不支持任意 RGB/HSV（系统 DColorDialog 未移植）。
- 跟随系统只在打开菜单/切换时读取系统色型，未监听 `Global_Theme` 变化实时跟随
  （原版由 DTK 信号驱动，记已知差异）。
- `.relay/config.json`、`.relay/runs.jsonl` 不提交；`plan.json`/`state.json`/
  `PLAN.md`/`journal`/`findings.md` 照常入库。

## 下一步精确动作（M6/T22：右侧插件面板框架与搜索）
1. `relay.js task claim T22`。原版读（基线 `~/work/repo/deepin-terminal` tag 6.5.22；
   工作树可能被切到别的分支，统一用 `git show 6.5.22:path`）：
   - `src/views/commonpanel.cpp/.h`：通用插件面板基类（宽度、显示/收起、
     `setShowPlugin`、与终端区域的布局关系）；
   - `src/views/pagesearchbar.cpp/.h`：搜索栏（占位文案、清空按钮、焦点、Enter/
     Shift+Enter 上/下查找、Esc 收起）；
   - `src/remotemanage/remotemanagementpanel.cpp`、`remotemanagementsearchpanel.*`、
     `remotemanagementtoppanel.*`、`serverconfiggrouppanel.*` 与
     `src/customcommand/customcommandpanel.cpp`、`customcommandsearchrstpanel.*`、
     `customcommandtoppanel.*`：两个插件的公共面板结构与搜索行为；
   - `src/main/mainwindow.cpp`：`showPlugin`/`showAllPlugin`/`hideAllPlugin`、右侧
     面板与设置对话框的互斥、快捷键绑定（以 6.5.22 实际代码为准，不要猜键位）。
2. T22 范围只做框架与搜索（分组/增删改/连接留给 T23/T24）：右侧滑出面板、
   顶部搜索栏（按名称/分组过滤、结果高亮）、空结果提示、Esc 收起、与终端焦点/
   尺寸联动；搜索匹配规则与原版 `searchRstPanel` 一致。
3. 完成后更新 `docs/parity.md`（远程管理/自定义命令先记“框架”状态或拆条）、
   写 HANDOFF-016、`relay.js task done T22`。
