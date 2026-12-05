# HANDOFF-016（会话 #35 → 下一会话）
会话：sess_7f03668b-79b0-4a4b-80c2  日期：2026-12-05  基线：`main` @ 4bb1d30（dtk-gpui @ 2b92816；本会话改动未提交）

## 一句话状态
**M6/T22 已完成（手工 Xvfb 验收）**：右侧插件面板框架与页面查找栏对齐 6.5.22——
260px 面板覆盖终端区右侧、250ms OutQuad 滑入/滑出；远程管理与自定义命令的管理页/
搜索结果页（300ms 左右转场）、搜索匹配与排序、空态、底部按钮布局；`PageSearchBar`
382×62 浮动在终端区右上角，Enter/Shift+Enter 查找、无匹配告警底色、Esc/左键/右键/
打开插件收起、与插件互斥。109 项应用单测 / `scripts/check.sh` 全过；Xvfb 截图实测。
下一步 **M6/T23 远程管理 1:1（分组/增删改/连接命令）**。

## 已完成（含证据）
- 改动文件（未提交）：`src/plugins.rs`（新增）、`src/app.rs`、`src/terminal.rs`、
  `src/icons.rs`、`src/shortcuts.rs`、`src/main.rs`、`src/config.rs`、`docs/parity.md`、
  `assets/other/{command,server_group}.svg`（新增，来自原版 `src/assets/other/`）。
- `src/plugins.rs`（纯逻辑，无 GPUI 依赖）：
  - 度量：`PANEL_WIDTH=260`、`PANEL_ANIM_MS=250`、`PAGE_ANIM_MS=300`、`SPACE=10`、
    `COMMON_HEIGHT=36`、`ITEM_WIDTH=220`、`ITEM_HEIGHT=60`、
    `ITEM_HEIGHT_COMPACT=52`、`LABEL_HEIGHT=40`、`TEXT_MAX_WIDTH=140`、
    `FIND_BAR_WIDTH=382`、`FIND_BAR_HEIGHT=62`、`FIND_CASE_SENSITIVE=true`；
  - `PluginKind`（Remote/Commands，`empty_text()`）、`PanelPage`（Manage/Search{filter}）、
    `ItemKind`（Item=0/ItemLabel=1/Group=2/GroupLabel=3）；
  - `remote_manage_items`（分组标签→组（空组也算，副标题英文 “N server”）→服务器标签→
    未分组服务器）、`remote_search_items`（组名或 name/user/address 忽略大小写；组内搜索
    只查该组服务器）、`command_items`/`command_search_items`（名称/命令/快捷键，
    `shortcuts::display_shortcut` 做 Shift 上档符号）；
  - `sort_items` 按原版 ListView comparator：类型降序、同类型标题升序；
    `search_label`（“搜索：X”）、`search_label_color`（dark `0xC0C6D4`66 / light
    `0x555555`66）、`ease_out_quad`；
  - 6 项单测：管理页顺序/标签、搜索匹配（组名/用户名/地址/组内）、命令匹配、排序、缓动。
- `src/app.rs`：
  - `PluginPanel{kind,page,enter_seq,close_seq,closing,prev_page,page_seq,selected}`；
    `show_plugin`/`hide_plugin`/`hide_plugin_deferred`、`open_panel_search`、
    `back_to_panel`、`focus_panel_back_deferred`；打开时清空面板搜索并回到 Manage；
    关闭动画 250ms 后移除；页内转场用 `prev_page` 保留 300ms。
  - `render_plugin_panel`：`with_animation` 让面板以 `right` 从 -260 滑入、向 -260 滑出；
    页内转场当前页自左/右进、旧页反向出（`panel-page-in/out`，id 带 `page_seq`）——
    **动画改的是布局属性，GPUI 每帧重新 request_layout，所以命中盒同步移动**。
  - `render_manage_page`：顶 10 + 搜索框（`line_edit_height_for`，左右 10）+ 列表 +
    按钮行 + 底 10；远程两个按钮 `.stretch()` 等分，命令单按钮占满；列表用
    `overflow_y_scroll` + 唯一 id（滚轮可滚，Xvfb 已验 20 条命令）。
  - `render_search_page`：返回键 36×36（`track_focus`，聚焦时 2px Highlight 描边）+
    “搜索：过滤词”（`text_ellipsis_middle`，max 140）+ 结果列表；返回主列表时清空
    面板搜索框并把焦点交回搜索框。
  - `render_panel_item`：标签行 40px 透明底；条目/分组 220×60（紧凑 52）、圆角 8、
    `p.item_background()` 底、hover `p.obvious_background()`；图标 44（light/dark
    dt_server/dt_server_group/dt_command），文本宽 138、第一行 15px/紧凑 16、第二行
    14px/紧凑 15，末端省略。
  - `render_search_bar`：382×62（紧凑 363×40），`right(0).top(0)` 浮在终端区右上；
    body 透明 + `floating_box_shadow`，`opacity(0.9)`；内容 7px 边距/10 间距：
    搜索框 `flex_1`（=264×36）+ 向上/向下 36×36 `flat(false).circle(false)`；
    `find_alert` 时输入框换 `alert_background()`（DAlertControl 告警色）。
  - 插入位置：都挂在终端区 `content`（relative）里、panes 之后；不再占标题栏下的
    独立行。
  - Esc：`root.capture_key_down` 中处理——对话框/菜单/弹窗打开时不处理；焦点在终端
    时只收起浮层、Esc 继续传给终端；否则收起后 focus 终端并消费。
  - 面板/查找栏互斥：`show_plugin` 清查找栏、`open_find_bar` 先 `hide_plugin`。
  - **坑（关键）**：gpui 的 div 只有 `.id()` 不会插入 hitbox（`should_insert_hitbox`
    只在有光标/hover/listener 等时成立），面板与查找栏本体必须 `.occlude()`，
    否则点击穿透到下方终端并触发 `leftMouseClick` → 面板刚打开就被收起。
  - 焦点在面板/查找栏时补窗口级快捷键（原版 QShortcut 语义）：`terminal/find`、
    `advanced/custom_command`、`advanced/remote_management`；后两者按原版
    `slotShortcut*` 同插件时折叠。**键名是 `terminal/find`（不是 advanced/find）**。
- `src/terminal.rs`：`TerminalAction::LeftClicked`（终端左键按下发出，窗口侧收起
  查找栏/右侧插件）；`find_next` 返回命中 `bool`（供告警态）。
- `src/icons.rs`：`panel_item_icon(name,dark,44)` 内嵌 3 套 44px 图标；
  `panel_empty_icon(commands)` 内嵌 88px 空态图。
- `src/config.rs`：`ServerConfig/CommandConfig::save/save_to` 与
  `write_ini_sections` 暂无人调用（旧占位对话框已删），标 `#[allow(dead_code)]`
  注明 T23/T24 接入；实现本身保留并已有往返测试。
- `src/shortcuts.rs`：新增 `display_shortcut`（原版 `Utils::converDownToUp`）+ 单测。
- `docs/parity.md`：第五节改为「远程管理、自定义命令与页面查找」，5.1/5.5 记为
  框架状态 🟡（动作待 T23/T24），新增 5.7 PageSearchBar ✅。

## 验证
- `cargo build --offline --locked`：零警告；`cargo test --offline --locked`：109 passed；
  `scripts/check.sh`：全部通过（clippy 组件未安装，未跑）。
- Xvfb（`xvfbctl`，显式 `--display :182`，1000×600，`XDG_CONFIG_HOME=~/tmp/dt-t22/refcfg`，
  截图 `~/tmp/dt-t22/`）实测：
  - 菜单「远程管理」→ 面板滑入；分组/服务器标签、组卡片（2 server）、未分组服务器、
    底部等分按钮；「自定义命令」→ 命令列表（快捷键上档显示）、单按钮占满；
  - 远程/命令搜索框输入 + Enter → 结果页（返回键蓝框、`搜索：…` 标签、结果匹配与
    排序、长文本末端省略）；返回键 → 主列表且搜索框清空；
  - 空命令配置 → command.svg + “未添加自定义命令”；20 条命令 → 列表滚轮滚动正常；
  - 查找栏：Ctrl+Alt+F 打开、无面板色只有阴影、搜索框获焦；Enter 选中命中；
    zzz 无匹配 → 浅色告警底 `#F7DBDA`，继续输入清除；Esc 收起并归还终端焦点；
    终端左键/右键/打开插件都收起；面板搜索聚焦时 Ctrl+Alt+F 切到查找栏、
    Alt+Del 切回远程面板、再按一次折叠；
  - 右键终端 → ContextMenuRequested 收起面板并弹菜单；菜单项「远程管理」重新打开
    且焦点留在终端；Esc（焦点在终端）收起面板但 Esc 继续进终端。

## 关键决策与事实（务必沿用）
- **`occlude` 必须有**：浮层本体（面板层、查找栏）不是交互元素，没有 hitbox；
  不 occlude 会被下层终端吞点击。
- **快捷键键名**：查找 `terminal/find`；自定义命令 `advanced/custom_command`；
  远程管理 `advanced/remote_management`。焦点在面板/查找栏时由 root capture 补匹配。
- **面板尺寸/动画**：260 固定宽，覆盖不挤压终端；250ms OutQuad；页切换 300ms；
  动画 id 必须带 seq（`panel-slide-in{enter_seq}`、`panel-page-in/out{page_seq}`）。
- **列表几何按 6.5.22**：项宽固定 220（不是 6.5.40 的 236/自适应），列表左右 padding
  10 → 卡片右侧总留 30px；tag 行 40；项 60/52；文本列 138 + 图标列 60。
- **搜索语义**：面板搜索框仅 Enter 触发（无实时过滤）；空串不动作；远程匹配组名
  或 name/user/address；组内搜索只返回该组服务器；命令匹配名称/命令/快捷键；
  组副标题固定英文 “N server”。
- **返回主列表要清空搜索框**（原版 refreshPanel → clearSearchInfo），焦点回搜索框。
- **PageSearchBar**：无大小写开关、无关闭按钮；输入只清告警/空串清选区；Enter 下
  一个、Shift+Enter 上一个；告警态是输入框底色；浮层与右侧插件互斥。
- **焦点语义**：标题栏菜单打开插件 → focus 面板搜索框；右键菜单打开 → 焦点留终端；
  右键路径先 showPlugin(NONE)，所以同一菜单项仍算“打开”。
- 旧占位对话框（`render_remote_dialog`/`render_commands_dialog`、`connect_server`、
  `run_command`、`add_server`、`add_command` 与 server/command Inputs）已删除；
  面板条目点击/添加入口留给 T23/T24。

## 已知差异 / 留给 T23/T24
- 面板条目点击不连接/不执行（原版点击即连接/执行并收起面板）；尚无悬停编辑/删除
  按钮；「添加服务器/添加分组/添加命令」只渲染不响应；分组页（ServerConfigGroupPanel）
  未实现；服务器/命令的增删改对话框与校验未实现。
- 列表项不支持 Tab/上下键/Enter 焦点导航（原版 ListView 有 currentIndex 与键盘导航）。
- 自定义命令 <2 条（搜索框隐藏）时打开面板焦点落终端；原版 setFocusInPanel 会聚焦
  列表/添加按钮。
- 组内搜索入口（点分组进入组内列表）属 T23；`remote_search_items` 已支持
  `group: Some` 参数。
- 面板卡片宽 220（6.5.22 固定），与 6.5.40 视觉参照的 236 不同——这是基线要求。

## 下一步精确动作（M6/T23：远程管理 1:1）
1. `relay.js task claim T23`。原版读（`git show 6.5.22:path`）：
   - `src/remotemanage/serverconfigoptdlg.*`、`groupconfigoptdlg.*`：添加/编辑服务器/
     分组对话框字段与校验（name/user/address/port/password/privateKey/encoding/group、
     ssh 参数）；`serverconfigmanager.cpp` 的连接命令拼装与密码注入；
   - `src/remotemanage/serverconfiggrouppanel.*`：分组页布局与返回；
   - `src/views/listview.cpp`/`itemwidget.cpp`：条目悬停编辑/删除按钮、键盘导航、
     选中态（本仓 `render_panel_item` 目前只有 hover 背景）。
2. 复用 `src/plugins.rs` 的条目/排序/搜索模型；配置写回直接用
   `ServerConfig::save_to`（已带往返测试），注意保持原版 INI 分组。
3. 接 `render_panel_item` 的点击（连接/执行）+ 悬停按钮 + Add 按钮；连接沿用
   `LaunchOptions{remote:true}` 的终端创建路径（`ssh` 命令文本入 shell）。
4. 更新 `docs/parity.md` 5.1/5.2/5.3、写 HANDOFF-017、`relay.js task done T23`。
