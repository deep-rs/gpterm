# HANDOFF-009（会话 #15 → 下一会话）
会话：sess_16594526-e13b-47e2-936d-2f13209fd02c  日期：2026-12-04  基线：`main` @ d99c01c（dtk-gpui @ 600a2b8）

## 一句话状态
**M3 已完成并关闭**：T15 字体选择器/字号/行高按原版 6.5.22 规则落地（dtk-gpui `600a2b8`
+ 本仓 `d99c01c`），57 项单测与 `check.sh` 全过，Xvfb 实测字体切换/字号 5–50/行高/
缩放语义/重启持久化。当前里程碑已切到 **M4**，先修分屏白屏（parity 2.6），再做
T16 TabBar、T17 分屏焦点、T18 窗口模式与几何。

## 已完成（含证据）
- `d99c01c feat(terminal): 字体选择器与字体/字号/行高按原版规则生效`
  （`relay.js task done T15`，手工验收）：
  - 新增 `src/fonts.rs`（7 个单测）：
    - 默认 `Noto Sans Mono` / 字号 11，范围 5..50（原版 `default-config.json`）；
    - `QFont::setPointSize` 按 96 DPI 折算 `qRound(point*96/72)`（11pt→15px）；
    - 行高 = ascent+descent（对应 `QFontMetrics::height()`，`_lineSpacing`=0），
      列宽 = REPCHAR 平均 advance 四舍五入（`TerminalDisplay::fontChange`）；
    - REPCHAR 逐字符保持原版拼写（`abcdefgjijklmnopqrstuvwxyz`，缺 h、多 j）；
    - 等宽字体列表 = 原版已知白名单 + REPCHAR advance 实测（FontFilter 规则），
      当前字体必在列表中；默认字体不可用时按已知顺序回退系统 fixed 字体。
  - `terminal.rs`：新增 `font_point_size`（当前显示字号）与 `zoom_font`；
    渲染时按 `fonts::measure_cell` 重算 cell_width/line_height；`set_settings`
    仅在 `font_size` 变化时重置缩放，改字体族保留缩放（原版 `setTermFont`
    vs `setTermFontSize` 语义）；Ctrl+滚轮/Ctrl+=/- 只改显示字号（越界忽略、
    不写设置），Ctrl+0 回设置字号；`font_size` 旧近似字段删除。
  - `app.rs`：设置对话框“字体”改为 `dtk_gpui::widgets::ComboBox`（等宽下拉），
    字号应用时 clamp 5..50；启动时仅当配置未显式写 `font` 才做默认字体可用性
    回退（`Settings::font_from_config`）；新增 `sync_settings_dialog`，打开设置
    时从已保存配置重置全部临时控件（取消编辑不残留）。
  - `config.rs`：`font`/`font_size` 默认值与范围对齐原版，键名不变。
- `600a2b8 fix(combobox): 弹层改为 deferred 绘制…`（dtk-gpui）：ComboBox 弹层
  原先按树序绘制会被后续行遮挡，改 `deferred(popup)` 延后绘制；本仓设置对话框
  字体下拉展开时完整覆盖主题/Shell/标签等行且可点选。

## Xvfb 实测（隔离 `:181`，openbox，`XDG_CONFIG_HOME=~/tmp/dt-t15/config*`）
- 截图 `~/tmp/dt-t15/shots/`：
  - 03 设置对话框（字体下拉显示 Noto Sans Mono）；04 弹层展开覆盖下方行；
    05 选中 DejaVu Sans Mono；06 应用后终端字体变化 + config 写入；
  - 07/08 字号 16 应用；11 输入 100 保存为 50；25 字号 5；26 字号 50 无重叠；
  - 19（Noto 11pt）行带 pitch=20；21（DejaVu 11pt）pitch=17；22（DejaVu 13pt
    Ctrl+=×2）pitch≈20 且 config 仍 11；24 改字体族后保留缩放字号（Noto 13pt
    pitch≈23，config font 更新、font_size 仍 11）；
  - 27 重启后 Noto 11 持久化；28/29 Ctrl+滚轮放大、config 不变；
    30 Ctrl+0 与 27 **像素级一致**（`compare -metric AE` = 0）。
- 关键陷阱与验证过程：首版行高直接 `ascent+descent` 得到 `line=12`（GPUI
  `descent()` 返回负数：asc=16.035px、desc=-4.395px），`seq 1 5` 输出行距小于
  字高、行间重叠；改为 `ascent + descent.abs()` 后行高 20（Noto）/17（DejaVu）。
- 单测/门禁：`cargo test --offline --locked` 57 项全过；`bash scripts/check.sh`
  通过；dtk-gpui `cargo test -p widgets --offline` 352 项通过。

## 关键决策与事实（务必沿用）
- **GPUI 的 `descent()` 是带符号值（本机为负）**，任何行高/基线计算都要 `abs()`；
  行高直接决定网格行距，错了会出现输出行互相覆盖（且第一眼像“字体变小”）。
- 原版缩放语义：`QTermWidget::setZoom` 只改显示 font 的 pointSize；
  `setVTFont` 对 5..50 之外**静默忽略**（不是夹到边界）；Ctrl+0 =
  `page->setFontSize(Settings::fontSize())`。缩放不落盘，重开设置显示持久化字号。
- 原版设置对话框字体列表来自 deepin Appearance DBus（`monospacefont`），
  DBus 不可用时才用 9 个硬编码字体。本仓无 zbus 依赖，用“已知白名单 +
  REPCHAR advance 实测”近似；本机结果 10 项：DejaVu Sans Mono、Liberation Mono、
  Nimbus Mono PS、Noto Mono、Noto Sans Mono、Noto Sans Mono CJK HK/JP/KR/SC/TC。
- ComboBox 弹层 `deferred` 是本轮新增的组件行为：后续页面/表单行不会再盖住
  下拉；但 ComboBox **弹层无滚动**（最多渲染 10 项），字体多于 10 个时后几项
  不可达——M5 做完整 DSettings 时补弹层滚动或改成可滚动列表。
- 设置对话框仍是 OK/Cancel 语义（其他设置项未改）；字体/字号在点“确定”后
  实时作用到所有已开终端/分屏并写回 `config.conf`。原版是 valueChanged 即时生效，
  M5 对齐 DSettingsDialog 时再改。
- `.relay/config.json`、`.relay/runs.jsonl` 是运行期簿记（未 gitignore），
  不要提交；`.relay/plan.json`/`state.json`/`PLAN.md`/`journal` 照常入库。

## 下一步精确动作（M4）
1. `node ~/.zcode/cli/plugins/cache/dev-zero-relay/session-relay/0.9.1/scripts/relay.js task claim T16`（或先修分屏白屏再 claim T17）。
2. **先修分屏白屏（parity 2.6，T14 验收发现）**：菜单/`Ctrl+Shift+J` 创建分屏后
   新窗格白屏，新 shell 已启动、无 panic。排查方向：`render_pane_node` 的
   flex/min_w/min_h 与 `canvas` 布局；分屏后 `resize_to_bounds` 是否拿到 0 尺寸；
   `Terminal::render` 里新增的度量计算是否在窗格未布局时把 cell/line 设为异常值
   （本轮 `measure_cell` 每次 render 重算，注意 bounds 为 0 时不要污染网格）。
   证据：`~/tmp/dt-t14/shots/59*`、`~/.cache/xvfb-ui-debug/`。
3. T16：读原版 `src/views/tabbar.cpp`（拖拽排序、拖出成新窗口、右键菜单、
   内联重命名、`%w` 标题语义——T10 遗留 `%w` 仍是 cwd，原版是 shell 标题）。
4. T17/T18：`termwidgetpage.cpp` 四方向焦点/关闭工作区、`mainwindow.cpp`
   `switchPage`/窗口模式与几何（`wininfo-config.conf` 已经在 M2 兼容）。
5. 每步手工验收用 Xvfb（`xvfbctl` 技能，注意别 `pkill kwin_x11` 影响真实桌面）。

## 风险与阻塞
- `terminal.rs`/`app.rs` 仍是热点；本轮 `render` 每帧调用 `measure_cell`
  （约 66 次 advance + 2 次 metrics，字体不变时结果稳定），若后续发现掉帧再缓存
  `(font_family, point_size)` → metrics。
- `cargo clippy` 仍未安装；门禁只校验 build 零警告 + 单测。
- Wayland 透明/模糊仍未实机验证；X11 为验收基线。
- 测试现场 `~/tmp/dt-t15/`（config、config2–5、shots）保留作证据，可清理；
  Xvfb 会话 `:181` 本轮结束已停止。

## 上下文指针
- 本仓：`src/fonts.rs`（全部字体规则 + 单测）、`src/terminal.rs`
  `terminal_font`/`zoom_font`/`measure_cell` 调用点/`set_settings`/wheel 手势、
  `src/app.rs` `Inputs.font`（ComboBoxState）/`sync_settings_dialog`/
  `open_settings_dialog`/`apply_settings`、`src/config.rs` `font_from_config`。
- 原版参考：`src/settings/settings.cpp:105-190,374-390,756-812,1016-1032`、
  `src/views/termwidget.cpp:150-160,255-265,1168-1185,1227-1240`、
  `3rdparty/terminalwidget/lib/TerminalDisplay.cpp:85-87,266-314,332-377`、
  `3rdparty/terminalwidget/lib/qtermwidget.cpp:787-803`、`src/assets/other/default-config.json`。
- 文档：`docs/parity.md` 3.7/3.10 已 ✅（3.10 T15，4.1/4.2/4.6 同步更新）。
