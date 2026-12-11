# HANDOFF-013（会话 #29 → 下一会话）
会话：sess_97c9ef82-8e73-4706-8694  日期：2026-12-04  基线：`main` @ 822a91c（dtk-gpui @ a3cb49e）

## 一句话状态
**M5/T19 已完成**：设置对话框按原版 DSettingsDialog 全量重做（无确定/取消、修改即时生效、
190px 分组导航、滚动内容区、全部 30 个设置项、恢复默认 = 全量 reset），`Settings` 补齐缺失
字段与默认值，dtk-gpui ComboBox 弹层补滚动。83 项应用单测 / 356 项 dtk-gpui 测试 /
`scripts/check.sh` / Xvfb+kwin 逐项实测通过。下一步 **M5/T20 快捷键管理器**，
之后 T21 主题系统。

## 已完成（含证据）
- 本仓提交：`822a91c feat(settings): 对齐 DSettingsDialog 全部设置项与布局（T19）`；
  dtk-gpui 提交：`a3cb49e feat(combobox): 弹层支持滚动、键盘跟随与滚动条指示`。
  改动文件：`src/settings_ui.rs`（新增）、`assets/default-config.json`（新增，测试夹具）、
  `src/app.rs`、`src/config.rs`、`src/main.rs`、`src/terminal.rs`、`docs/parity.md`、
  `../dtk-gpui/widgets/src/combobox.rs`。
- **原版语义勘误（重要）**：DSettingsDialog **没有确定/取消按钮**，控件改动立即写入
  DSettings（= config.conf），只有底部“恢复默认”按钮（`settings->reset()` 全量重置）。
  HANDOFF-012 里“确定写回、取消丢弃”的猜测是错的，T19 按原版实测/源码纠正。
- `src/settings_ui.rs`：静态描述表 = 190px 导航（基础设置 / 高级设置两个一级分组，
  下含二级分组）+ 内容区行几何（分组标题 16px Medium + 1px 分隔线、子分组 14px Medium
  缩进 10、行高 48、label 占 2/5、控件占 3/5）；`Layout` 同时产出每组滚动偏移。
  测试 `settings_ui_covers_every_default_config_option` 双向校验
  `assets/default-config.json`（多一个/少一个键都失败）、`settings_ui_defaults_match_default_config`。
- `src/config.rs`：`Settings` 新增 `special_characters`、`set_cursor_position`、
  `opacity_on_ctrl_shift_updown`、`window_auto_hide_raytheon`、`quake_animation_duration`、
  `enable_ctrl_flow`、`enable_debuginfod`、`debuginfod_urls`；`pub mod defaults` 固化
  原版默认值（透明度 100、模糊关、`%w`/`%U%h`、光标方块、闪烁/选中复制开、历史 5000、
  scroll_on_key/output、ctrl 缩放、启动 normal、雷神隐藏关/动画 9、`$SHELL`、
  ctrl flow 关、debuginfod 开 + `https://debuginfod.deepin.com`、快捷键表）；
  `reset_to_defaults()` 保留旧 store 与未知键、`font_from_config=false`（默认字体重新解析）。
  新增测试：`config_compat_settings_roundtrip_all_options`、
  `config_compat_reads_legacy_horizontal_split_and_mirrors_it`、`config_compat_reset_to_defaults`。
- `src/app.rs` 设置对话框重写：
  - 即时生效：勾选/ComboBox/SegmentedControl 在点击回调里改 `self.settings` 并
    `apply_settings_live`（save + 克隆给所有终端 `set_settings` + 刷新标题 + notify）；
    透明度/雷神动画滑杆用 `cx.observe(SliderState)`（见坑 2）。
  - 文本类（字号/标签格式/远程格式/历史/特殊字符/debuginfod URL）`InputEvent::PressEnter`
    或 `Blur` 提交；关闭对话框（标题栏 X、右键菜单关闭）先 `flush_settings_inputs()`。
  - 底部“恢复默认”：`reset_to_defaults` → 默认字体回退解析 → `resolve` 主题 →
    所有终端 `set_settings`/`set_scheme` → save → 同步控件 → 滚动回顶部。
  - 显隐：`hasComposite()` 时显示透明度/模糊，否则隐藏；debuginfod URL 行跟随
    `enable_debuginfod`，隐藏时后续行重排。
  - 标签标题格式行带“插入”按钮（`PopupKind::InsertSettings`），普通 7 项 / 远程 5 项，
    文案取自原版 zh_CN；Shell 下拉读 `/etc/shells`，`$SHELL` 不在列表时仍作为当前项保留。
  - 快捷键页目前只读列出 `shortcuts.*` 当前绑定（pill 显示把点换成 `/`），编辑归 T20。
  - 窗口启动模式下拉直接写 `window_normal|window_maximum|fullscreen|split_screen`
    （值映射在 `src/window.rs`）。
- **dtk-gpui ComboBox 弹层滚动**（T15 遗留“字体列表 >10 项不可达”）：
  `ComboBoxModel.popup_offset` + `set_popup_offset/scroll_popup/show_index`；
  render 时 `skip(offset).take(10)`，选中/键盘/无障碍仍用绝对索引；弹层滚轮按
  Pixels/Lines 两路滚动并 `stop_propagation`（避免滚到背后设置页），右侧画比例滚动条手柄。
  新增测试 `combobox_popup_scroll_keeps_highlight_visible`、
  `combobox_popup_has_no_scroll_when_items_fit`；dtk-gpui 356 项通过。
- 门禁：`cargo test --offline --locked` 83 项通过；`bash scripts/check.sh` 全部通过
  （版本三处一致、零警告、产物未入库）；dtk-gpui `widgets` 356 项通过。

## Xvfb 实测（隔离 `:181`，1920x1080，kwin 合成器，`XDG_CONFIG_HOME=~/tmp/dt-t19/config5`）
截图 `~/tmp/dt-t19/shots/`（01–36）：
- 设置对话框：标题栏“设置”+ 关闭按钮、无确定/取消；190px 导航两级分组、选中高亮；
  点击“基础设置/高级设置/窗口/滚动…”滚动定位正确；分组标题 + 分隔线、行容器圆角；
- 全部控件渲染：主题下拉、字体下拉、字号/历史 Spin（带 min–max 提示）、透明度滑杆 + %、
  光标四分段、标签标题两行 + 插入菜单、Shell 下拉（`/etc/shells`）、窗口启动模式、
  雷神动画滑杆（快速/慢速 + 8 刻度）、debuginfod 勾选 + URL 行、快捷键只读列表；
- 即时写盘：勾选框/下拉/分段/透明度（57%）改完即写入 config5；字体字号文本框在
  关闭对话框时 flush（`font_size=20`）；字体弹层滚轮可到最后（Unifont/WenQuanYi），
  选中 Source Han Mono 写入 `font=Source Han Mono`；重启后同一 config5 字体/字号保持；
- debuginfod 取消勾选 → URL 行消失、后续行上移；恢复勾选 → 行回来；
- “恢复默认”：主题回 Dark、透明度 100、字体回默认、所有控件同步、配置重写；
- 无合成器会话（openbox）：透明度/模糊两行隐藏（T13 路径复验）；
- kwin 下透明度/模糊行可见；`xprop -root _NET_WM_CM_S0` 查不到是正常的（它是选择不是属性）。

## 关键决策与事实（务必沿用）
- **设置即时生效**：不要再加确定/取消；任何新控件都必须在变更回调里
  `self.settings.<field> = …` + `apply_settings_live(cx)`；文本控件记得同时进
  `flush_settings_inputs`，否则关闭按钮会丢最后一次编辑。
- **坑 1（GPUI/DTK Slider）**：dtk-gpui `Slider` 只更新 `SliderState`，**不派发
  SliderEvent**；必须 `cx.observe(&slider_state, …)` 才能落盘（T19 首版透明度只动不写）。
- **坑 2（InputEvent）**：`InputEvent` 没有 `Submit`；用 `PressEnter { .. } | Blur`。
  注意 or-pattern 在 `let` 绑定里要加括号，T19 直接用 match 规避。
- **坑 3（快捷键键名）**：原版默认配置拼写是 `horionzal_split`（少 i）；
  6.5.40 用户配置可能写 `horizontal_split`。`Settings::from_store` 双读、
  `save` 镜像写回；`terminal.rs` 匹配用 `tab/horionzal_split`。T20 改快捷键时必须保留。
- **坑 4（恢复默认）**：原版 `settings->reset()` 是全部选项回默认（含主题 Dark、
  字体默认），不是只重置当前页。`reset_to_defaults` 保留未知键与旧 store。
- ComboBox 弹层滚动在 dtk-gpui 里实现；应用侧不要自己截滚轮。
- 设置对话框尺寸/边距：`DIALOG_WIDTH/HEIGHT`、`NAV_WIDTH=190`，
  ScrollArea 尺寸 = (宽-190-2×边距) × (高-头部-2×边距)；导航点击直接设
  `ScrollAreaState` 偏移（偏移来自 `settings_ui::layout`，新加行必须同步高度模型，
  否则导航定位会偏）。
- `.relay/config.json`、`.relay/runs.jsonl` 是运行期簿记，不提交；
  `.relay/plan.json`/`state.json`/`PLAN.md`/`journal`/`findings.md` 照常入库。

## 下一步精确动作（M5/T20：快捷键管理器）
1. `relay.js task claim T20`。原版读：
   - `src/settings/settings.cpp` `createShortcutEditOptionHandle()`（897–960 行）：
     自定义 `KeySequenceEdit`，`editingFinished` 后：`Backspace` → 清空并写
     `shortcut_null`；`Esc` → 取消还原；其余先 `checkShortcutValid`，无效弹
     “快捷键冲突”对话框并还原；有效才 `option->setValue(sequence)`。
   - `src/settings/shortcutmanager.cpp` `initShortcuts()`/`checkShortcutValid()`：
     内置占用 `F1 / Ctrl+C / Ctrl+D / Shift+Ins(粘贴) / Ctrl+Ins(复制) / Alt+M`
     （`MainWindow::QKEYSEQUENCE_PASTE_BUILTIN/COPY_BUILTIN`）；单键只允许 `F1..F12`；
     `Num*` 小键盘单键禁止；
     与 `settings->keys()` 中所有快捷键（`Utils::converUpToDown` 归一化，
     `Ctrl+Shift+!`≡`Ctrl+Shift+1`）及自定义命令快捷键比较；reason 文案
     “The shortcut %1 is invalid, ” / “The shortcut %1 was already in use, ”
     （zh_CN 见 `translations/deepin-terminal_zh_CN.ts` 1282/1289）。
   - `src/main/service.cpp` `showShortcutConflictMsgbox()`：警告图标 + 单个“确定”按钮，
     并把 `Ctrl+Shift+1..0`/`Return` 别名替换后再显示。
2. 本仓落点：`src/keys.rs` 快捷键匹配/默认表、`src/config.rs Settings.shortcuts`
   （已读写 `shortcuts.*`）、`src/app.rs` 设置页快捷键行（现为只读 pill）。
   计划：实现按键捕获控件（Focus + key_down 组装 `Ctrl+Shift+X` 字符串）、
   冲突校验（内置/单键/小键盘/设置内/自定义命令）、冲突提示弹窗、清除（Backspace→
   显示“无”并写 `shortcut_null`）、恢复默认（已有全量 reset 覆盖）。
   **注意**：配置值 `shortcut_null` 表示未绑定，`Settings::shortcut()` 读到时不要当作
   真实组合键；`keys.rs` 匹配层需把 `shortcut_null` 视为禁用。
3. Xvfb 实测：改键即时生效（新键触发/旧键失效）、与其它项冲突弹窗并还原、
   单键 F5 允许 / 字母单键拒绝、小键盘拒绝、Backspace 清空、Esc 取消、
   重启保持、与自定义命令快捷键冲突（M6 面板若未做，可先只校验 command-config 已加载项）。
4. 完成后 `relay.js task done T20`，更新 `docs/parity.md` 4.5，写 HANDOFF-014；
   之后 T21 主题系统（4.3/4.4：跟随系统/浅深/10 内置/自定义编辑预览）。

## 风险与阻塞
- `app.rs`/`terminal.rs` 仍是热点；设置对话框代码集中在 `render_settings_*` 与
  `apply_settings_live`，T20/T21 串行修改，避免并行冲突。
- `xcursor` 键位捕获在 GPUI 中可能拿不到“纯修饰键”事件；原版 KeySequenceEdit 允许
  Ctrl+…，实现时用 `KeyDownEvent.keystroke` 判断 modifiers，必要时在 dtk-gpui 补控件。
- `cargo clippy`/`cargo fmt` 未安装；门禁仍是 build 零警告 + `scripts/check.sh`。
- Xvfb `:181`、测试 kwin、应用进程本轮结束时已停止；证据截图保留在
  `~/tmp/dt-t19/shots/`。真实桌面 `DISPLAY=:0` 未动。

## 上下文指针
- 本仓：`src/settings_ui.rs`（`groups/rows/layout` 描述表与高度模型）、
  `src/app.rs` `render_settings_dialog/render_settings_sidebar/render_settings_group/
  render_settings_row/render_settings_control/render_settings_checkbox/render_settings_reset/
  apply_settings_live/commit_settings_text_field/flush_settings_inputs/reset_settings/
  sync_settings_dialog`、`SettingsTextField`、`PopupKind::InsertSettings`、
  `src/config.rs` `Settings::from_store/save/reset_to_defaults/shortcut`、`defaults`、
  `src/window.rs` `WindowMode::from_setting`。
- 原版参考：`src/settings/settings.cpp`（`createXXXOptionHandle`、`isShortcutConflict`）、
  `settings_translation.cpp`、`src/assets/other/default-config.json`、
  `src/settings/shortcutmanager.cpp/.h`、`src/main/service.cpp`
  `showShortcutConflictMsgbox`、`src/main/mainwindow.cpp` 快捷键常量。
- 文档：`docs/parity.md` 4.1/4.6 已 ✅；M5 剩余目标 4.5（T20）、4.3/4.4（T21）。
