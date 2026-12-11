# HANDOFF-003（会话 #4 → 下一会话）
会话：sess_933df8aa-0a35-482a-a98d-9352c3d8253f  日期：2026-12-03  基线：`main` @ 8a5942a

## 一句话状态
**M2（原版配置与数据兼容）已完成**：T6–T9 全部 done，`cargo test --offline --locked` 16 项全过、
`scripts/check.sh` 通过；T9 提交 `8a5942a`。下一里程碑 **M3（终端核心行为对齐）尚未开工**，T10 待领取。

## 已完成（含证据）
- T6 fixtures + `config_compat` 骨架：`tests/fixtures/` 下 7 个原版样本，`relay.js verify T6` 通过
  （上一会话完成，本会话补验）。
- T7 `93eb8cf`：`config.conf` 扁平段与 DSettings 点号段双读双写、保留未知键。
- T8 `975d345`：`server-config.conf`/`command-config.conf` 原版 INI 分组、0x01 斜杠转义。
- T9 `8a5942a`：
  - `theme::resolve` 按原版语义重写：`expand_theme` 为空 → `theme` 仅 Light/Dark（其它值归一 Dark）；
    非空且为内置名 → 用内置主题；非空且为路径 → 按 `.colorscheme` 文件加载，失败退回深色。
  - `theme::selection(id)`：菜单项 → 原版键位（`theme` 只存 Light/Dark，内置主题名写 `expand_theme`）。
  - `custom_scheme_from` 只从 `[CustomTheme] TitleStyle` 读标题栏风格；`save_custom_scheme`
    写回 `[Background]/[Foreground]/[ColorN]/[ColorNIntense]`（逗号+空格，QSettings QStringList 风格），
    未知段/键保留。
  - `WindowState` 改读/写 `wininfo-config.conf`（`[General] window_width/window_height`，`key=value`），
    读-改-写保留 `quake_window_height` 等未知键；原版不持久化窗口坐标（x/y 仅内存）。
  - `Settings::load` 原版归一：`theme` 非 Light/Dark → `Dark` 且 `expand_theme=""`；
    `MainWindow` 菜单勾选优先 `expand_theme`，`set_theme`/`apply_settings` 按原版键位持久化。
  - 新增 `theme_compat` 5 项测试（解析、selection 映射、wininfo 往返、customTheme 读写往返）。
- M2 里程碑已在 `plan.json`/`PLAN.md` 置 done；`relay.js milestone M3` 已切当前里程碑。

## 关键决策与事实（务必沿用）
- **`basic.interface.theme` 只写 Light/Dark**；`Theme1..Theme10`、`Linux/Solarized/...` 等一律写
  `basic.interface.expand_theme`（原版 `Settings::setColorScheme` + `extendColorScheme`）。
- **自定义主题在 `expand_theme` 里存绝对路径**：`<config>/deepin/deepin-terminal/customTheme.colorscheme`；
  原版 `checkExtendThemeItem`/`menuHideSetThemeSlot` 都是拿完整路径比较，不是字符串 `customTheme`。
- 启动默认：原版 DSettings 默认 `theme=Linux`，但 `Settings` 构造会归一为 Dark，因此本仓 `load`
  默认按 Dark 处理（不再把 Linux 当有效 theme）。
- `customTheme.colorscheme` 解析：`[ColorN]` → ANSI N（0..7），`[ColorNIntense]` → ANSI N+8；
  `[CustomTheme] TitleStyle=Light|Dark` 决定 DTK 浅/深。写入时补齐 16 色并保留未知键。
- `wininfo-config.conf` 是普通 QSettings INI（`=` 无空格），不是 `config.conf` 的 SettingIO 风格；
  `WindowState::save_to` 必须读-改-写，不能整文件覆盖丢 quake 键。
- `window-state.json` 不再读写；磁盘上旧文件保留不迁移（原版没有该文件）。
- `theme::custom_theme_path`、`theme::save_custom_scheme` 用 `#[allow(dead_code)]` 预留给 M5 主题编辑对话框，
  不要因消除 dead_code 而删除。
- 门禁仍要求**零警告**；`config.rs` 的 INI helper 已 `pub(crate)`，`write_ini_sections_with` 返回
  `std::io::Result<()>`，server/command 写回处用 `let _ =` 忽略错误。

## 下一步精确动作（M3 / T10）
1. `node ~/.zcode/cli/plugins/cache/dev-zero-relay/session-relay/0.9.1/scripts/relay.js task claim T10`
2. 先读原版行为（唯一基线 `~/work/repo/deepin-terminal` tag 6.5.22）：
   - `src/views/termwidget.cpp:127-134`：`setAutoClose(!m_properties[KeepOpen].toBool())`，默认自动关闭；
   - `src/views/termwidget.cpp:190-200`：`-C` 脚本且 `!KeepOpen` 时自动追加 `exit\n`；
   - `src/common/utils.cpp:404-435`：`--keep-open` 与 `-e/--execute` 都置 KeepOpen=true，`-C` 不自动置；
   - `3rdparty/terminalwidget/lib/Session.cpp:730-740`：`_autoClose || _wantedClose` 时 shell 进程结束 →
     session done → 终端关闭；
   - `src/views/termwidgetpage.cpp:424-433` `runningTerminalCount`、`src/main/mainwindow.cpp`
     `hasRunningProcesses`：关闭前进程检查（M4 关闭语义会复用）。
3. 在 `terminal.rs`/`app.rs` 实现 `exit_policy` 单测先行：子进程退出 → 若 `!keep_open`
   且是页面最后一个终端，则关闭标签/窗口；`keep_open` 或仍有运行中分屏则保留。复用已预留的
   `is_exited`/`exit_code`（勿再删）。
4. verify：`relay.js task verify T10`（`cargo test --offline --locked exit_policy` 命中 `test result: ok. N passed`）。
5. 之后 T11 搜索回滚（依赖 T10），再 T12（手工）→ T13/T14/T15。

## 风险与阻塞
- `terminal.rs`/`app.rs` 是 M3–M5 热点文件，跨里程碑串行修改；提交前跑 `bash scripts/check.sh`。
- `config.rs` 已稳定，M3 尽量别动；改动主题/配置时保持原版可解析性。
- 不要用系统 6.5.40 的行为当基线；只认 tag 6.5.22。
- 会话账本 #3（sess_64c93842）仍是幽灵会话，无实际进程；不要并行开第二个会话改同一批文件。
- `.relay/runs.jsonl`、`.relay/state.json` 为运行期簿记，未入库；不要把它们塞进功能提交。

## 上下文指针
- 主题：`src/theme.rs`（`scheme_by_id`、`custom_scheme_from`、`save_custom_scheme`、`resolve`、`selection`）
- 配置/窗口状态：`src/config.rs`（`Settings::load` 归一、`WindowState::load_from/save_to`、INI helpers 484-640）
- 主题设置持久化：`src/app.rs:296-305`（启动勾选）、`488-510`（set_theme）、`535-555`（apply_settings）
- 测试：`src/config.rs` 的 `config_compat_tests` / `server_config_tests` / `theme_compat_tests`；
  fixtures 说明 `tests/fixtures/README.md`
- 文档：`docs/parity.md`（1.3/4.2/4.4 已标 ✅；4.3 主题菜单自定义编辑仍 🟡，属 M5）
- 原版参考：见「下一步精确动作」；另有 `src/settings/settings.cpp:120-160,190-240,572-625`（主题与默认归一）
