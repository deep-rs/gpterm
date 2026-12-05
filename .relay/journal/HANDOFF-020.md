# HANDOFF-020（会话 #36 → 下一会话）
会话：sess_e0b4e55f…  日期：2026-12-05  基线：`main` @ 67cff98（dtk-gpui @ 2b92816；本会话改动待提交）

## 一句话状态
**M7/T26 已完成**：`src/cli.rs` 按 Qt5 `QCommandLineParser` 全量重写，选项集合与 6.5.22
一致，紧凑短选项/等号值/重复 last-wins/值吞下一 token/`--` 全部对齐；帮助输出与 Qt
zh_CN 逐字节相同，错误文案/退出码/优先级按 `parser.process` 复刻。133 项单测 /
`scripts/check.sh` 全过。下一步 **M7/T27 雷神窗口（Quake mode）**。

## 已完成（含证据）
- `src/cli.rs`（重写）：
  - 选项仅 6.5.22 的 `-w/--work-directory`、`-m/--window-mode`、`-e/--execute`、
    `-C/--run-script`、`-q/--quake-mode`、`--keep-open`、`-h/--help`、`--help-all`、
    `-v/--version`；删除 6.5.22 不存在的 `-t/--title` 与 `--workdir` 别名。
  - 长选项 `--name` / `--name=value`；短选项紧凑解析（`-hv`、`-mnormal`、`-w/tmp`、
    `-w=/x`、`-qe echo`）；值选项无条件吞掉下一个 token（`-w -q` 的 workdir 是
    `-q`）；重复值 last-wins；`--` 后全部位置参数；未知/缺值/flag 带值分别给出
    Qt 同款中文错误（`未知选项“x”。`、`未知选项：f, o, o。`、`“-w”之后缺少值。`、
    `“--keep-open”之后的异常值。`）。
  - `extract_execute` 复刻 `parseExecutePara`：优先精确 `-e`、否则 `--execute`，
    收集到下一个已知 token 为止，仅首参 `parseNestedQString` 拆分；`-e` 隐含
    keep-open；`-e` 后面的未知选项属于命令参数，不报错。
  - 原版缺陷：`-efoo`/`-e=foo`/`--execute=foo`/`-qe` 因只找精确 token 会误收集全部
    参数（甚至执行程序自身）。本移植按 Qt 解析值安全处理，已记 parity 已知差异 2。
  - `-q` 已解析进 `Cli.quake_mode`（UI 在 T27）。
- `src/main.rs`：
  - usage 行用 argv[0]（`print_help(&program)`）；`-v` 输出 `deepin-terminal 6.6.0`。
  - 顺序复刻原版：非法 `-m`/`-m` 缺值先打印 help 退出 0（`showHelp` 在
    `parser.process` 之前）→ 解析错误 stderr + 退出 1 → version → help/help-all。
  - DBus 转发循环以 appControl=false 语义建窗：不再跳过 help/version/非法 `-m`，
    解析报错也按已解析属性开窗。
- `src/app.rs`：首标签不再使用 CLI 标题（`title: None`，原版无 `-t`）。
- 文档：`docs/parity.md` 6.1 置 ✅（全量证据）；已知差异 2 更新为 `-q` 临时行为
  + `-efoo` 安全修正。
- 单测 15 项 `cli_parse_*`；总计 133 项；`cargo build/test --offline --locked`、
  `scripts/check.sh` 全过；零警告。

## 证据
- Qt 参考探针（`~/tmp/dt-t26/`，Qt 5.15.8 + 原版 zh_CN.ts 编译的 qm）：
  `probe`（重复值/紧凑/未知/缺值/isSet 语义）、`help`（原版选项定义 + 翻译）。
  Rust `-h` 与 Qt 参考 diff（归一 argv[0] 行）**完全一致**；`-v`/`--foo`/`-w`/
  `-m`/`-m bogus`/`-hv` 的 stdout/stderr/退出码逐项比对通过。
- 隔离 Xvfb :196 + 独立 session bus 实测：
  - 次实例 `-m bogus` 打印 help 退出 0、不开窗；`--foo` 退出 1、不开窗。
  - `-e echo hello-cli`、`dsg-terminal-exec://…url-ok2`、`-C 'echo … > marker'`
    （自动退出）、`--keep-open -C …`（保留窗口）全部正确。
  - `gdbus … entry ['-m','bogus']`、`['-h']`、`['--work-directory','/tmp']`
    均返回 `()` 并各开一窗（服务入口不校验 help/m，与原版一致）。
- 测试环境已停止；`~/tmp/dt-t26/` 仅剩探针/日志，提交后清理。

## 下一步精确动作（M7/T27 雷神窗口）
1. 读原版：`src/main/windowsmanager.cpp` `runQuakeWindow/quakeWindowShowOrHide`、
   `src/main/mainwindow.cpp` `QuakeWindow::initWindowAttribute/initTitleBar/
   saveWindowSize/getQuakeHeight/setWindowMinHeightForFont/updateMinHeight/
   onAppFocusChangeForQuake/topToBottomAnimation`、`service.cpp` 的 QuakeMode 分支。
   关键事实：
   - `runQuakeWindow` 单例：首次创建 QuakeWindow（properties）→ show → 上到下动画 →
     activate；再次调用（Alt+F2 由系统快捷键再启动 `deepin-terminal -q` 经 DBus 转发）
     执行 `quakeWindowShowOrHide`：隐藏则显示；不在当前桌面则切桌面；已激活则隐藏，
     否则激活。
   - 几何：窗口宽度固定为“位于 (0,0) 的屏幕”宽度；高度取
     `wininfo-config.conf [General] quake_window_height`，缺省 `screenHeight/3`；
     位置 (0,0)；最小高度 `(m_MinHeight - 50)/2 + 60`；最大高度 `screenHeight*2/3`；
     无系统标题栏（自绘 TitleBar 高度 0/紧凑），方角，置顶，禁止移动；
     关闭保存当前高度（动画中不保存）；`auto_hide_raytheon_window` 开启时失焦隐藏。
   - 设置项已存在：`window_auto_hide_raytheon`、`quake_animation_duration`（步长 3，
     见 settings_ui/config）；`WinInfoConfig` 已保留未知键，可直接加
     `quake_window_height` 读写。
2. GPUI 接入建议：`MainWindow` 增 `quake` 标志/独立构建参数与单例引用；首实例 `-q`
   不开普通窗口而建雷神窗；DBus 入口 `cli.quake_mode` → 若已有雷神窗则切换显隐，
   否则创建；动画可用 GPUI 定时器逐帧改 bounds（原版时长按屏幕高度/设置项计算），
   先保证显隐/几何/置顶/失焦隐藏正确，再补动画。
3. Xvfb+kwin 验收：`-q` 首启宽=屏宽、高=1/3 屏（或配置值）、(0,0)、置顶、方角、
   无普通窗；再次 `-q` 转发切换显隐；拖动窗口高度后关闭再开恢复
   `quake_window_height`；`auto_hide_raytheon_window` 开/关失焦行为；多屏选 (0,0)
   屏宽度；普通窗口存在时 `-q` 不干扰。
4. 之后 T28 编码与 sz/rz、T29 桌面集成（.desktop MimeType/DBus service）。

## 已知差异 / 注意
- T26 的 `-efoo` 等安全修正与 `-q` 未接入 UI 前的临时普通窗口行为见 parity 差异 2。
- 多窗口固定 48px 偏移会重叠（parity 差异 3）。
- 测试需隔离 session bus（真实 bus 被系统 6.5.40 终端占用）。
- 参考仓库保持 `6.5.22`（625d610e）；提交前 `cargo test/check.sh` 与 trailer 自检；
  不提交 `target/`、debian 构建树、`.relay/work/`、心跳/锁文件。
