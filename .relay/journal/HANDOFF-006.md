# HANDOFF-006（会话 #10 → 下一会话）
会话：sess_dc0c843a-9773-4f74-95a8  日期：2026-12-03  基线：`main` @ 286bd8f

## 一句话状态
**M3/T12 已完成**：`286bd8f` 提交，38 项单测与 `scripts/check.sh` 全过；Xvfb 实测
四光标形状、闪烁/失焦、历史 5000→100 实时缩容、滚轮 3 行/格、less 滚动、64/65
上报、Ctrl+滚轮缩放。下一任务 **T13**（不透明度与背景模糊真实生效，联动
dtk-gpui 窗口能力）；M3 还剩 T13–T15。

## 已完成（含证据）
- T12 `286bd8f`（`relay.js task done T12`，手工验收）：
  - **光标形状**：`Terminal::new` 把设置写入 `TermConfig.default_cursor_style`
    （`cursor_style_from_settings`），运行期 `Term::cursor_style()` 同时提供
    DECSCUSR 覆盖；0=Block 1=Underline 2=Beam 3=粗下划线（alacritty 无此形状，
    映射 Underline、绘制按设置值加粗 min(4px,行高)）。绘制顺序改为先光标后文字
    （原版 `drawTextFragment`），块光标焦点实心/失焦描边、下划线 1px、I 型 1px
    竖线。隐藏相位只跳过光标，字符照常显示。
  - **闪烁**：半周期 500ms（原版 `cursorFlashTime()/2`，默认 1000ms）；相位由
    `blink_anchor: Instant` 计算，后台任务按相位边界精确唤醒重绘；按键/焦点变化
    `reset_blink()`；`focus_handle.is_focused(window) && window.is_window_active()`
    决定是否闪烁，失焦不闪且方块转描边；关闭闪烁恒定可见。焦点订阅
    （`cx.on_focus`/`on_blur`）存入 `focus_subscriptions`。
  - **历史行数**：`sync_term_config` 检测 history/光标样式变化，`set_settings`
    调 `Term::set_options`（内部 `grid.update_history`，缩小立即丢最旧行）。
    启动仍按 `settings.history_size`。
  - **滚轮**：`wheel_scroll_lines` 把 `ScrollDelta::Lines` 直接当行数（gpui X11
    一格 = Lines(3)，与原版 3 行/格一致）、Pixels 按行高累加；方向修正（旧实现
    `-dy/3` 反向且只滚 1 行）。程序鼠标模式 → `wheel_report` 发 64/65 号按钮
    （legacy `\x1b[M`+cb+32，SGR `\x1b[<64;x;yM`）；备用屏幕 → `send_scroll_keys`
    模拟 Up/Down；Ctrl+滚轮仅焦点终端且恰好 Ctrl 时缩放 ±1，其余 Ctrl+滚轮不滚动；
    `scroll_on_key` 在按键写入后回到底部。
  - **DECCKM**：`keys::encode_with_mode(key, mods, app_cursor)`，应用光标模式未加
    修饰的方向键/Home/End 用 SS3（`\x1bOA`），else CSI。`handle_key` 与
    `send_scroll_keys` 都传 `TermMode::APP_CURSOR`。否则 less/vim 收不到箭头。
  - **设置对话框**：临时状态改为从已保存配置初始化（原来写死 0/true，打开即点确定
    会重置用户设置）；光标形状循环 4 项并显示原版符号（▐ _ | ▂）。
  - **配色 bug 修复**：`theme::Rgb::hsla` 与 `terminal::hsla_from` 原先把 RGB 分量
    直接传给 `gpui_kit::hsla(h,s,l,a)`，导致整套配色被当 HSL 解释（Dark 前景
    `0,205,0` 被算成黑色光标）。改为 `Rgba { r,g,b,a }.into()`；终端文字/背景/
    选区颜色随之纠正。
  - 单测：`cursor_scroll_tests` 5 项（闪烁相位、形状映射、滚轮 3 行/格与像素累加、
    `sync_term_config_values`）+ `keys::tests::application_cursor_keys_use_ss3`。
- Xvfb 实测（隔离会话 `:123`，`XDG_CONFIG_HOME=~/tmp/dt-t12/config`，截图
  `~/tmp/dt-t12/shots/`）：
  1. 启动：块光标在 (0,0) 后随 shell 提示符可见；Dark 主题配色修正（01/03）。
  2. 闪烁：相隔 0.55s 两帧一有一无（02-a/b）；关闪烁后 3 帧恒定可见（39-1..3）；
     窗口失焦后块光标变描边且两帧稳定（41-1/2、41-zoom）。
  3. 四形状：块（03/08 循环回 0）、下划线（06-underline-2/zoom，1px 底边）、
     I 型（08-ibeam2-2/zoom，1px 竖线）、粗下划线（07-ibeam-2 实为形状 3 的厚条）。
  4. 滚轮步长：`seq 1 300` 后一格滚轮顶部 278→275 = 3 行（09/10）。
  5. 历史缩容：回滚顶部为 row 1（11），设置 5000→100 点确定后回滚顶部变 row 180
     （23），证明最旧 179 行立即丢弃。
  6. 备用屏幕：`seq 1 200 | less` 一格滚轮顶部 1→4 = 3 行（30/31）。
  7. 鼠标上报：legacy 收到 `\x1b[M` o8`（64, x=79,y=24），SGR 收到 `\x1b[<65;79;24M`
     （33/35），坐标与指针位置一致。
  8. Ctrl+滚轮：字号 11→13，字符明显变大且不滚动（36/37）。

## 关键决策与事实（务必沿用）
- 原版滚轮语义：QScrollBar `singleStep=1` × `wheelScrollLines`（默认 3）→ **3 行/格**；
  gpui X11 后端一格正好 `ScrollDelta::Lines(3)`，`Lines` 可直接当行数用，勿再除 3。
- `_mouseMarks`（程序未开启鼠标上报）时才滚动本地历史；程序鼠标模式发送按钮
  4/5，Konsole `Vt102Emulation::sendMouseEvent` 对 cb>=4 加 0x3c ⇒ **64/65**，
  legacy 再 +32。备用屏幕（`_scrollBar->maximum()==0`）改发 Up/Down，每格 3 个。
- 光标闪烁：`_cursorBlinking` 初始 false（可见），计时器周期 `cursorFlashTime()/2`；
  focusOut 停表并置可见；按键重启计时器并强制可见；失焦块光标画描边。
- DECSCUSR 1..8 → 形状 + 闪烁，alacritty 通过 `Term.cursor_style()` 暴露；设置默认
  样式写入 `TermConfig.default_cursor_style`。设置变更时若应用已发 DECSCUSR，
  alacritty 仍用覆盖样式（原版设置会覆盖回去），属已知边缘差异。
- 历史行数：`Term::set_options` 是最简动态调整路径；不要重建 Term（会丢 scrollback）。
- 配色必须走 `Rgba -> Hsla`；`gpui_kit::hsla(r,g,b,a)` 是 H/S/L/A，**不是** RGBA。
- 设置对话框 Input 点击不聚焦（鼠标穿透到下层终端；按钮/复选框正常，Tab 可聚焦）
  是既有问题，未修，留 M5；本轮动态历史用 Tab 聚焦输入框完成。

## 下一步精确动作（M3 / T13：不透明度与背景模糊）
1. `node ~/.zcode/cli/plugins/cache/dev-zero-relay/session-relay/0.9.1/scripts/relay.js task claim T13`
2. 读原版（唯一基线 `~/work/repo/deepin-terminal` tag 6.5.22）：
   - `src/views/termwidget.cpp:85-93`（构造时 `isWindowEffectEnabled()` →
     `setTerminalOpacity(Settings::opacity())`）、`429-439`
     （`onWindowEffectEnabled`：开特效用设置值，否则 1.0）、`1153-1166`
     （`setTermOpacity` 再判特效并 `setTerminalOpacity`、hide/show 刷新）、
     `1220-1225`（opacity 设置实时生效）；
   - `src/main/service.cpp:283-305`：`DWindowManagerHelper::hasBlurWindow()`
     作为“窗口特效”判定，变化时发 `onWindowEffectEnabled`；
   - `src/main/mainwindow.cpp:197` 与 `1820-1821`：
     `setEnableBlurWindow(Settings::backgroundBlur())`（DTK 窗口模糊，实时切换）；
   - `qtermwidget.cpp` `setTerminalOpacity` → `TerminalDisplay::setBlendColor`
     （`_blendColor` alpha 参与背景绘制；透明时 `HAVE_TRANSPARENCY`）。
3. 本仓现状：`theme::terminal_background(&scheme, opacity)` 已把 alpha 设为
   `opacity/100` 并用于 canvas 背景填充；`Settings.opacity`(20..100)、
   `Settings.blurred_background` 已有读写，设置对话框有“不透明度”滑杆与“背景模糊”
   复选框（`apply_settings` 会保存并下发 `set_settings`）。
4. 待做：
   - 确认 GPUI/dtk-gpui 窗口是否支持透明背景（`WindowBackgroundAppearance` /
     `set_background_appearance(Transparent)`）；应用根容器/窗口背景当前是否不透
     明会挡住 terminal alpha。必要时在 dtk-gpui 补窗口透明/模糊能力（模糊在
     X11 需合成器/blur 请求，`_KDE_NET_WM_BLUR_BEHIND_REGION` 或 DTK
     `setEnableBlurWindow` 等价物）；Wayland 专属不阻塞。
   - 对齐“仅窗口特效开启时应用透明度，否则不透明”：可用
     `window.appearance()` / 环境合成器探测（如 `_NET_WM_CM_S0` 是否有人持有），
     拿不到时退化策略写进 findings。
   - 不透明度变化实时刷新（`set_settings` 已克隆 settings，检查背景是否重绘；
     现有 render 每帧取 `settings.opacity`，应已生效，待实测）。
5. T13 手工验收为主：`task verify T13` 或 `task done T13`；截图放 `~/tmp/dt-t13/`。
6. 收尾同 T12：`bash scripts/check.sh`、更新 `docs/parity.md` 3.8、写 findings。

## 风险与阻塞
- `terminal.rs`/`app.rs` 仍是 M3–M5 热点文件；提交前保持零警告。
- `cargo clippy` 仍未安装，门禁只校验 build 零警告 + 单测。
- 设置对话框鼠标点击 Input 不聚焦（M5 修）；不要用鼠标点输入框做自动化验证，用 Tab。
- Xvfb 下 `xvfbctl start` 无 `--display` 会传空显示号（脚本 bug）；请显式
  `--display :123`。截图用全屏 scrot（`xvfbctl shot` 不带 `--window`）避免 `import`
  挂起；所有 xvfbctl 调用加 `timeout 20`。
- 测试现场 `~/tmp/dt-t12/`（config、xvfb-state、shots、commit-msg）保留作证据，可清理；
  隔离 Xvfb 会话已 stop。
- `.relay/runs.jsonl`、`.relay/state.json`、`.relay/heartbeat`、`.relay/chain.lock` 是
  运行期簿记，不要混进功能提交。

## 上下文指针
- 光标/闪烁：`src/terminal.rs` `cursor_style_from_settings` / `cursor_shape_from_setting` /
  `sync_term_config` / `reset_blink` / `blink_visible` / `next_blink_delay` / `start_blink` /
  Render 里的 `focused`、`cursor_kind`、canvas 开头的光标绘制。
- 滚轮：`wheel_scroll_lines` / `wheel_report` / `send_scroll_keys` / `on_scroll`。
- 键：`src/keys.rs` `encode_with_mode` / `is_modifier_key`。
- 配色：`src/theme.rs` `Rgb::hsla`、`terminal_background`；`src/terminal.rs` `hsla_from`。
- 文档：`docs/parity.md` 3.5/3.6/3.7 已 ✅。
- 原版参考：`termwidget.cpp:85-93,429-439,1153-1166,1220-1225`、
  `mainwindow.cpp:197,1820-1821`、`service.cpp:283-305`、
  `TerminalDisplay.cpp:2764-2828`（wheelEvent）、`680-830`（drawCursor）、
  `1379-1447`（闪烁/焦点）、`Vt102Emulation.cpp:943-986`（鼠标编码）。
