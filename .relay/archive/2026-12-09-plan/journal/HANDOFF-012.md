# HANDOFF-012（会话 #18 → 下一会话）
会话：sess_2888901f-3eed-4285-a059  日期：2026-12-04  基线：`main` @ 1ca8eb4 之后（dtk-gpui @ 6add2de，本轮未改 dtk-gpui）

## 一句话状态
**M4/T18 已完成，M4 关闭**：`-m/--window-mode` 四模式（normal/maximum/fullscreen/
splitscreen）、`advanced.window.use_on_starting` 设置项、半屏尺寸/方角、几何落盘过滤
全部对齐原版 6.5.22，76 项单测 / `check.sh` / Xvfb 逐项实测通过。M4 三条任务
（T16/T17/T18）全部 done，`docs/parity.md` 1.2/1.3/2.8/6.1 已更新。下一轮进 **M5**：
T19 DSettingsDialog 等价设置界面 → T20 快捷键管理器 → T21 主题系统。

## 已完成（含证据）
- 本仓提交：`feat(window): 对齐窗口模式与几何持久化（-m / wininfo）`（T18，手动验收，
  `relay.js task done T18`）。改动文件：`src/window.rs`（新增）、`src/cli.rs`、
  `src/main.rs`、`src/app.rs`、`src/config.rs`、`docs/parity.md`、`.relay/PLAN.md`。
- **新增 `src/window.rs`**（纯计算，可脱离 GPUI 单测）：
  - `WindowMode { Normal, Maximum, Fullscreen, SplitScreen }`；
    `from_cli`（`normal|maximum|fullscreen|splitscreen`）、`from_setting`
    （`window_normal|window_maximum|fullscreen|split_screen`，未知值→Normal）、
    `resolve(cli, setting)`（CLI 优先，原版 `getConfigWindowState`）；
    `persists_geometry()` 对应原版 `m_IfUseLastSize`（仅 Normal 启动落盘）；
    `is_split_screen()`。
  - `half_screen_size(avail_w, avail_h, composite)`：有合成器 `(w/2, h-1)`、
    无合成器 `(w/2-2, h-3)`，按 C++ 整数除法向下取整。
  - `is_half_screen_size(w, h, half)`：等于半屏或高度 +1 时不落盘
    （`saveWindowSize` 的 bug#36482 过滤）。
- **CLI**（`src/cli.rs`）：`-m/--window-mode <模式>`、`--window-mode=<模式>`；
  缺值存空串；main 里非法值打印 help 并 **退出 0**（原版 `parser.showHelp()`）；
  `OPTION_TOKENS` 已含 `-m`，`-e` 命令在 `-m` 前终止；help 增加该行。
- **设置项**（`src/config.rs`）：`Settings.window_use_on_starting`，键
  `advanced.window/use_on_starting`（点号段/斜杠段均可读），默认 `window_normal`，
  `Settings::save` 原样写回；新增 `Settings::load_from` 供测试。
- **窗口构建**（`src/main.rs`）：
  - normal：`wininfo` 尺寸（clamp 610..8192 / 300..8192）+ 屏幕可用区居中
    （原版 `singleFlagMove`/`moveToCenter`）；
  - maximum/fullscreen：1000×600 居中建窗（`setDefaultLocation`），
    **窗口化建窗**，最大化/全屏在 `MainWindow` 构造时补发（见坑 1）；
  - splitscreen：半屏尺寸（受最小 610×300 钳制），位置交给窗管（原版只 resize 不 move）；
  - `window_options*` 全部增加 `mode`/`cx` 参数，新窗口（菜单“新建窗口”/标签拖出）
    按 `use_on_starting` 解析（与 `-m` 无关，符合原版 `createNormalWindow`）。
- **窗口行为**（`src/app.rs`）：
  - `MainWindow.mode/fullscreen` 字段；构造时 maximum → `window.zoom_window()`、
    fullscreen → `window.defer(toggle_fullscreen)`；标题栏 `.fullscreen()` +
    `.on_quit_full()`（dtk-gpui `with_quit_full`：全屏时在 max 与 close 之间插
    “退出全屏”，原版 `DTitlebarDWindowQuitFullscreenButton`）。
  - `toggle_fullscreen` 统一 F11 / 右键菜单 / 退出全屏按钮；全屏时记
    `restore_bounds`，不写撑满尺寸；全屏中 `toggle_maximize` 直接 return，防止
    覆盖还原尺寸。
  - `render`：splitscreen 启动 `window_radius = 0`（`setWindowRadius(0)`）。
  - 几何落盘 `save_window_state(window, cx)`：非 normal 启动不写；半屏/半屏+1 不写；
    最大化/全屏写最大化前 `restore_bounds`（无还原尺寸则不写）。
  - `close_window_if_empty_impl` 同步以上过滤；新增
    `window.on_window_should_close`，**窗管关闭（`WM_DELETE_WINDOW`/Alt+F4/任务栏）
    也会落盘**（原先只有自家关闭按钮走 `on_close`）。
- 测试：76 项（+9：window 5、cli 2、config 2——`config_compat_window_use_on_starting_roundtrip`、
  `..._default`）；`bash scripts/check.sh` 全过。

## Xvfb 实测（隔离 `:181`，1920x1080，`XDG_CONFIG_HOME=~/tmp/dt-t18/config`）
截图 `~/tmp/dt-t18/shots/`：
- `01-normal.png`：wininfo 1200x700 → 客户端 (360,190) 1200x700，四角圆角；
- 拖动到 1300x800 后 `wmctrl -c` 关闭 → `wininfo` 写 1300x800（窗管关闭路径落盘）；
- `02-maximum.png`：`-m maximum` → `_NET_WM_STATE_MAXIMIZED_*`、1920x1080；
  双击标题栏左区（避开居中 600px 标签条）还原为 1000x600@(460,240)，再双击重新最大化；
  关闭后 wininfo 仍为上一个普通尺寸（非 normal 启动不写）；
- `03-fullscreen.png` / `12-fullscreen-quitbtn.png`：`-m fullscreen` → 全屏 +
  标题栏出现“退出全屏”按钮；点击退出回 1000x600@(460,240)；关闭不写；
- `04-splitscreen-kwin.png` + `corner-split.png`：kwin 下 960x1079、方角
  （对照 `corner-normal.png` 普通窗圆角）；关闭不写；
- `06-splitscreen-nocomp.png`：openbox（无合成器）半屏宽 958（`1920/2-2`），
  高度被 openbox 框架钳到 1051；关闭不写；
- `07/08/09`：maximum 启动还原/再最大化、normal 启动最大化后关闭仍写 1100x650；
- `10c-titlebar-menu.png` / `11-two-windows-max.png`：设置 `use_on_starting=window_maximum`
  后无 `-m` 启动即最大化；标题栏菜单“新建窗口”得到的第二个窗口同样最大化；
- `05-normal-override.png`：设置 maximum + `-m normal` → 普通窗口（960x1078 居中，
  无 MAXIMIZED atom），证明 CLI 覆盖设置项；
- 半屏过滤：normal 启动后 `xdotool windowsize` 到 960x1079、960x1080 关闭均不写
  （文件保持 1000x600/1100x650）；960x1078 关闭写 960x1078；
- 非法值 `-m foo`：打印中文 help、退出码 0、无窗口；`--window-mode=maximum` 生效。

## 关键决策与事实（务必沿用）
- **GPUI 坑 1（最大/全屏启动）**：gpui-pre 0.3.14 的 `Window::new` 先按
  `WindowBounds::Maximized/Fullscreen` 发 `_NET_WM_STATE` 客户端消息，最后才
  `MapWindow`；映射前 kwin 丢弃消息，窗口按窗口化出现。因此：
  `window_options` 一律用 `WindowBounds::Windowed`（还原尺寸 1000×600 居中），
  在 `MainWindow::new_with_tabs`（窗口已映射）调 `window.zoom_window()`。
- **GPUI 坑 2（全屏构造期 SIGSEGV）**：在构造过程里同步
  `window.toggle_fullscreen()` 会段错误（root 尚未替换），必须
  `window.defer(cx, |window, _| window.toggle_fullscreen())`。
- **窗管关闭的事件**：自绘标题栏 `on_close` 只覆盖窗口按钮；`WM_DELETE_WINDOW`
  需要 `window.on_window_should_close(cx, …)`，两个入口都要落盘。
- 关闭时统一落盘即可等价原版“resize 300ms 防抖 + closeEvent”（最终文件一致）；
  如果以后要在崩溃场景也保存，再加 resize 防抖。
- 全屏标题栏按钮走 dtk-gpui `Titlebar::fullscreen(bool)` + `on_quit_full`；
  不要自造按钮。
- 标题栏居中 600px 标签条会吞掉该区域的点击（T16 设计），Xvfb 手工点击标题栏
  测试（双击最大化/还原）要选左右两侧空白区。
- 验证窗口几何必须用 **kwin**（合成器 → CSD、坐标按请求）；openbox 无合成器时
  GPUI 回退服务端装饰，客户端尺寸/位置会被窗管框架修正。
- `.relay/config.json`、`.relay/runs.jsonl` 是运行期簿记，不要提交；
  `.relay/plan.json`/`state.json`/`PLAN.md`/`journal`/`findings.md` 照常入库。

## 下一步精确动作（M5/T19：DSettingsDialog 等价设置界面）
1. `relay.js task claim T19`。先盘点原版：
   - `~/work/repo/deepin-terminal/src/assets/other/default-config.json`（全部分组/键/
     `type`/`default`/`items`）；
   - `src/settings/settings.cpp`（`settings_translation.cpp` 的文案、
     combobox `setData("items")`、visible 条件如 `hasComposite()`）、
     `src/settings/settingsdialog.cpp`（布局/分组标题/搜索？）；
   - 现有本仓落点：`src/app.rs` `open_settings_dialog`/`render_settings_dialog`/`Inputs`
     （已有字体、字号、shell、tab 标题、历史、透明度、光标、模糊、ctrl 缩放等子集；
     打开时从已保存配置重置临时控件）；`src/config.rs Settings` 读写。
2. 实现要点（预估）：新增缺失字段到 `Settings`（`boxdrawing`、`copy_on_select`、
   `scroll_on_key/output` 已有、`cursor_*`、`window.*`、`shortcut` 已单独处理等），
   分组渲染（基础/滚动/快捷键/高级/窗口），控件类型（checkbox/combobox/valslider/
   font/shortcut），默认值与 `default-config.json` 一致；确定写回、取消丢弃；
   `use_on_starting` 可选加下拉（值映射见 `src/window.rs`）。
3. Xvfb 实测：逐项改值→确定→重启保持；取消不写；与 `config.conf` 原版段格式兼容
   （M2 测试继续过）；`advanced.window.use_on_starting` 改后重启窗口模式生效。
4. 完成后 `relay.js task done T19`，更新 `docs/parity.md` 4.1/4.6，写 HANDOFF-013；
   之后 T20 快捷键管理器、T21 主题系统。

## 风险与阻塞
- `app.rs`/`terminal.rs` 仍是热点；`bind_terminal_handlers` 是动作派发唯一入口。
- `cargo clippy`/`cargo fmt` 未安装；提交前手工保持一致格式，门禁为 build 零警告
  + `scripts/check.sh`。
- Wayland 窗口模式/全屏未实机验证；X11（kwin/openbox）为验收基线。
- 测试现场 `~/tmp/dt-t18/`（config、shots 01–13 + corner-*）保留作证据；
  Xvfb `:181` 与测试 kwin 本轮已停止（真实桌面 kwin `DISPLAY=:0` 未动）。

## 上下文指针
- 本仓：`src/window.rs`（WindowMode/half_screen_size/is_half_screen_size）、
  `src/main.rs` `window_options*`/`window_bounds_for`/`centered_origin`、
  `src/app.rs` `mode/fullscreen/save_window_state/toggle_fullscreen/toggle_maximize/
  close_window_if_empty_impl/on_window_should_close/new_with_tabs`、
  `src/config.rs` `Settings.window_use_on_starting`/`Settings::load_from`、
  `src/cli.rs` `window_mode`。
- 原版参考：`src/common/utils.cpp` `parseCommandLine`/`optWindowState`、
  `src/main/mainwindow.cpp` `getConfigWindowState`/`NormalWindow::initWindowAttribute`/
  `NormalWindow::saveWindowSize`/`switchFullscreen`/`halfScreenSize`/
  `setDefaultLocation`/`singleFlagMove`、`src/main/windowsmanager.cpp`
  `createNormalWindow`（SingleFlag）、`src/main/mainwindow.h` `WINDOW_DEFAULT_*`/
  `WINDOW_MIN_*`。
- 文档：`docs/parity.md` 1.2/1.3/2.8/6.1 已 ✅（M4 全部关闭），
  下一批目标 4.1/4.3/4.5/4.6（M5）。
