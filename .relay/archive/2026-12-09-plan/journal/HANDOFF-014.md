# HANDOFF-014（会话 #30 → 下一会话）
会话：sess_b011a19a-04d7-43c6-ad85  日期：2026-12-04  基线：`main` @ 23e27a7（dtk-gpui @ b6ed093）

## 一句话状态
**M5/T20 已完成**：设置页快捷键行改为原版 KeySequenceEdit（点击录制），录制后按原版
`checkShortcutValid` 做单键/小键盘/内置/设置内/自定义命令冲突校验，冲突弹红色按键提示
（确定/Esc 关闭），Esc 取消、Backspace 清空写 `shortcut_null`，改键即时生效并持久化；
顺带补齐内置 Shift+Ins/Ctrl+Ins 与 `switch_label_win_N` 配置化。95 项应用单测（+12）/
dtk-gpui 356 项 / `scripts/check.sh` / Xvfb+kwin 实测通过。下一步 **M5/T21 主题系统**。

## 已完成（含证据）
- 本仓提交：`23e27a7 feat(shortcuts): 快捷键管理器查看/修改/冲突检测/恢复默认（T20）`；
  dtk-gpui 提交：`b6ed093 feat(keysequenceedit): 录制提示文案可定制`
  （`KeySequenceEditState.hint` + `with_hint()/hint()`，应用显示「输入新快捷键」）。
  改动文件：`src/shortcuts.rs`（新增）、`src/keys.rs`、`src/terminal.rs`、`src/app.rs`、
  `src/main.rs`、`src/settings_ui.rs`、`docs/parity.md`；
  `../dtk-gpui/widgets/src/edits.rs`。
- `src/shortcuts.rs`（纯逻辑，可脱离 GPUI 测试）：
  - `SHORTCUT_NULL`/`is_disabled`（空串或 `shortcut_null`）；
  - `config_name("shortcuts.terminal.copy") → "terminal/copy"`（DSettings 键 → 配置段键）；
  - `check_shortcut(name, key, settings_shortcuts, custom_shortcuts)`，顺序与原版
    `ShortcutManager::checkShortcutValid` 一致：单键（无 `+`，仅 `^F[0-9]{1,2}$` 放行）→
    `Num*` 小键盘 → 内置 `F1/Ctrl+C/Ctrl+D/Shift+Ins/Ctrl+Ins/Alt+M`（精确比较）→
    设置内其它项（按名字跳过自身，Shift 符号归一：`Ctrl+Shift+!`≡`Ctrl+Shift+1`、
    `Ctrl+Shift+?`≡`Ctrl+Shift+/`，修饰符顺序/大小写不敏感）→ 自定义命令快捷键；
  - `conflict_message_parts`/`message_display_key`：原版 zh_CN 文案
    （`快捷键%1已被占用，` / `%1为无效快捷键，` + `请重新设置`），按键红色显示，
    提示里 `Ctrl+Shift+!..(` → 数字、`Return` → `Enter`（原版 `m_mapReplaceText`）。
  - 单测 9 项 `shortcut_manager_*`（默认值全通过、单键/F 键、Num、内置、设置冲突、
    Shift 符号等价、自定义冲突、文案、键名映射）。
- `src/keys.rs`：`matches_shortcut` 重写——
  - `shortcut_null`/空值永不匹配；
  - Qt 键名别名（`Ins/Insert`→`insert`、`Del`→`delete`、`PgUp/PgDown`、
    `Return/Enter`→`enter`、`Esc`→`escape`、`+`）；
  - GPUI 符号名（`slash`/`backslash`/`period`/`comma`/`minus`/`equal`/`semicolon`/
    `quote`/`grave`/`bracketleft`/`bracketright`/`add`）；
  - Shift 符号归一（`Ctrl+Shift+!` 匹配按键 `1`+Shift，`Ctrl+Shift+?` 匹配 `slash`+Shift）；
  - `Meta`/`Super`/`Win` 都映射 GPUI `platform`（修正旧实现把 meta 当 alt）。
  - 单测 3 项 `shortcut_manager_matching_*`。
- `src/terminal.rs`：
  - `TerminalAction::SwitchTab` 删除，新增 `SwitchTabLabel(usize)`；
  - 内置 `Shift+Ins` 粘贴 / `Ctrl+Ins` 复制（原版窗口级 QShortcut，不可改键）；
  - 写死的 `Ctrl+Shift+1..9` 改为按 `tab/switch_label_win_N` 配置匹配；
  - `app.rs` 处理 `SwitchTabLabel`：`9` 且标签数 >9 → 最后一个（原版
    `slotShortcutSwitchActivated`）。
- `src/app.rs`：
  - `Inputs.shortcuts: BTreeMap<String, Entity<KeySequenceEditState>>`，按
    `settings_ui::shortcut_keys()`（新增，遍历 GROUPS 中 RowKind::Shortcut）创建 33 个控件，
    `with_hint("输入新快捷键")`，配置为 `shortcut_null` 时保持提示态；
  - 订阅 `KeySequenceEvent::Edited` 后 `cx.defer` 再调 `apply_shortcut_edit`（见坑 1）；
  - `apply_shortcut_edit`：Esc 还原；Backspace `clear()` + 写 `shortcut_null` +
    `apply_settings_live`；其余走 `check_shortcut`，通过则写 `settings.shortcuts` +
    `apply_settings_live`，失败先还原再设 `shortcut_conflict`；
  - `restore_shortcut_input`：`set_sequence` / `clear`；
  - 冲突提示：新增 `ShortcutConflict { before, key, after }` 字段与
    `render_shortcut_conflict`（warning 图标 + 红色按键 + 确定；`render()` 里
    `render_dialog` 之后叠一层，Esc 关闭——根节点 key handler 里处理，
    设置对话框本身仍不响应 Esc，符合原版）；
  - `sync_settings_dialog` 打开/恢复默认时同步全部快捷键控件；
  - `open_settings_dialog` 清空冲突态。
- `docs/parity.md` 4.1/4.5 更新为 ✅（含已知差异）。

## Xvfb 实测（隔离 `:182`，1920x1080，kwin，`XDG_CONFIG_HOME=~/tmp/dt-t20/config`）
截图 `~/tmp/dt-t20/shots/`（00–39；新文件偶尔 Read 不到，用旧路径覆盖后再看）：
- 设置页快捷键行渲染为 KeySequenceEdit：复制/粘贴等胶囊显示，未绑定显示「输入新快捷键」；
- 冲突：改「复制」为 `Ctrl+Shift+V` → 弹「快捷键Ctrl+Shift+V已被占用，请重新设置」，
  红色按键，确定后控件还原 `Ctrl+Shift+C`；改「粘贴」为自定义命令的 `Ctrl+Shift+Y`
  （预置 `command-config.conf`）→ 同样弹占用；`Ctrl+Ins`（内置）→ 占用；
- 无效单键：`A` → 「A为无效快捷键，请重新设置」并还原；`F5` → 通过并写
  `value=F5`；`Backspace` → 清空、控件显示提示、配置 `value=shortcut_null`；
  `Esc` → 取消还原（粘贴仍 Ctrl+Shift+V）；
- 改键即时生效：`新建标签页` 改 `Ctrl+Alt+N` 关闭设置后按键新建标签页；旧
  `Ctrl+Shift+T` 不再新建（终端收到 Ctrl+T，无新标签）；`切换到标签 1` 改
  `Ctrl+Alt+1` 后从标签 2 切回标签 1；旧 `Ctrl+Shift+1` 无效；
- 重启持久化：`new_tab=Ctrl+Alt+N` 重启后按键仍生效，设置页显示 Ctrl Alt N；
- 恢复默认：底部按钮 → 配置回 `Ctrl+Shift+T`/`Ctrl+Shift+1`，控件回默认、滚动回顶部；
  之后 `Ctrl+Shift+T` 新建标签（shell 数增长），`Ctrl+Alt+N` 不再生效；
- 内置 Ins：鼠标选中文本 → `Ctrl+Ins` 后 `xclip -o` 得到选中文本；`Shift+Ins`
  与 `Ctrl+Shift+V` 均能粘贴到提示符；
- 冲突提示 Esc 关闭、设置页保留。

## 关键决策与事实（务必沿用）
- **坑 1（GPUI 实体事件）**：dtk-gpui `KeySequenceEdit` 在自身 `on_key_down`（组件
  update 内）同步 `cx.emit`，订阅回调若 `state.read/update` 同一实体会 double-lease。
  统一 `cx.defer` → `WeakEntity::update` → `apply_shortcut_edit`。
- **坑 2（小键盘不可录）**：GPUI/X11 的 keysym 名把 `kp_` 前缀去掉（`kp_1`→`"1"`），
  录制层无法区分数字小键盘与主键盘数字；`Num*` 拒绝只在 `check_shortcut`（配置值）层生效。
  parity 记已知差异，不要试图在应用层硬造 `Num`。
- **校验顺序/文案必须保持原版**：单键 → Num → 内置 → 设置内 → 自定义；设置内比较用
  `converUpToDown` 语义（Shift 符号换基准字符，只处理结尾字符），自身按配置名跳过；
  `shortcut_null`/空值不参与冲突也不参与匹配。
- **改键即时生效**：写入 `settings.shortcuts` 后必须 `apply_settings_live`（save + 克隆
  设置给所有终端）；未来新增快捷键项也走这条路径。
- **`switch_label_win_N` 是配置项**（不是写死 Ctrl+Shift+数字）；第 9 个快捷键在标签数
  >9 时选最后一个标签。原版索引从 1 开始。
- **快捷键提示文案**：dtk-gpui 默认英文 `Enter a new shortcut`；应用侧用
  `with_hint("输入新快捷键")`，后续其它应用同样可换。
- `.relay/config.json`、`.relay/runs.jsonl` 是运行期簿记，不提交；
  `.relay/plan.json`/`state.json`/`PLAN.md`/`journal`/`findings.md` 照常入库。

## 下一步精确动作（M5/T21：主题系统对齐）
1. `relay.js task claim T21`。原版读：
   - `src/main/mainwindow.cpp` 主题菜单：`initThemeMenu`/`addThemeFromConfig`（约 2495–2520
     `QTermWidget::availableColorSchemes()`，过滤 Dark/Light/customTheme 与 Theme1..10，
     其余动态追加）、`switchThemeAction`、`themeActionTriggeredSlot`（约 2560–2760，
     浅色/深色/跟随系统/内置主题/自定义）、`themeActionHoveredSlot`（悬停预览）、
     `checkThemeItem`/`setThemeCheckItemSlot`（菜单勾选还原）。
   - `src/settings/settings.cpp`（约 590–620、1040–1050）：`extendColorScheme`/
     `setColorScheme`/`setExtendColorScheme`，`theme` 只存 Light/Dark，`expand_theme`
     存内置名/`customTheme` 路径；切换 Light/Dark 时清空 expand（本仓已实现）。
   - `src/views/customthemesettingdialog.cpp/.h`（自定义主题编辑：名称、16 色预览、
     标题样式、保存到 `customTheme.colorscheme`，Service::showCustomThemeSettingDialog
     非模态、单例）、`themepreviewarea.*`（预览区）。
   - 现有本仓 `src/theme.rs`（10 套内置 + 解析 + `selection()`）、`src/app.rs`
     `DialogKind::ThemeMenu`/`set_theme`/`THEMES`/`settings_theme`（当前是简单列表，
     T21 要对齐原版菜单：跟随系统、浅色、深色、10 内置、自定义设置入口、悬停预览）。
2. 需要新增/扩展：主题菜单项与勾选、跟随系统（`DtkTheme::color_type`/DTK 系统色型，
   切换时写 Light/Dark 且清 expand）、悬停预览（菜单项 hover 临时套用，离开还原）、
   自定义主题编辑对话框（色块选择/预览/名称，保存 `customTheme.colorscheme` 并切到
   该主题）、菜单“自定义主题”入口打开编辑器。
3. Xvfb 实测：跟随系统/浅/深、10 内置逐项、悬停预览与离开还原、自定义编辑保存后
   重启保持、原版 colorscheme 文件可被原版解析（沿用 M2 往返测试）。
4. 完成后 `relay.js task done T21`，更新 `docs/parity.md` 4.3/4.4，写 HANDOFF-015；
   M5 收尾检查（字体选择器在 T15 已完成），然后进入 M6。

## 风险与阻塞
- `app.rs` 仍是热点；主题菜单在 `render()`/`render_dialog` 与 `set_theme` 附近，
  T21 串行修改，避免并行冲突。
- 自定义主题对话框较大（16 色 + 标题样式 + 预览），可先在 `theme.rs` 补
  `ColorScheme`↔原版文件字段映射与默认值，再搭 UI；不要动 M2 的往返测试语义。
- 悬停预览需要“临时 scheme 不落盘”，建议在 MainWindow 存 `preview_theme: Option<...>`，
  渲染时优先于 `self.scheme`，菜单关闭/离开还原；不要直接改 `settings`。
- `cargo clippy`/`cargo fmt` 未安装；门禁仍是 build 零警告 + `scripts/check.sh`。
- Xvfb `:182`/kwin/应用进程本轮结束后已停止；证据截图保留在 `~/tmp/dt-t20/shots/`
  （新文件偶尔 Read 不到，可用已存在路径覆盖后再看）。真实桌面 `DISPLAY=:0` 未动；
  测试配置在 `~/tmp/dt-t20/config`（含自定义命令 fixture）。`Xvfb :191` 与系统
  `/usr/bin/deepin-terminal` 属于其它会话/真实桌面，未触碰。

## 上下文指针
- 本仓：`src/shortcuts.rs`（`check_shortcut`/`conflict_message_parts`/`config_name`）、
  `src/keys.rs` `matches_shortcut`、`src/terminal.rs` `handle_key`（内置 Ins/switch_label）、
  `src/app.rs` `apply_shortcut_edit`/`restore_shortcut_input`/`render_shortcut_conflict`/
  `sync_settings_dialog`/`switch_to_tab`、`src/settings_ui.rs` `shortcut_keys`、
  `src/config.rs` `Settings.shortcuts`/`defaults::SHORTCUTS`。
- dtk-gpui：`widgets/src/edits.rs` `KeySequenceEditState`（hint/set_sequence/start_recording/
  KeySequenceEvent）。
- 原版参考：`src/settings/shortcutmanager.cpp/.h`、`src/settings/settings.cpp`
  `createShortcutEditOptionHandle`/`isShortcutConflict`、`src/main/service.cpp`
  `showShortcutConflictMsgbox`、`src/main/mainwindow.cpp` 快捷键常量与 switch label、
  `src/common/define.h` `SHORTCUT_CONVERSION_UP/DOWN`。
- 文档：`docs/parity.md` 4.1/4.5 已 ✅；M5 剩余目标 4.3/4.4（T21）。
