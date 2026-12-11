# HANDOFF-004（会话 #6 → 下一会话）
会话：sess_b958a2b8-8258-44ba-81ed  日期：2026-12-03  基线：`main` @ 2d1422f

## 一句话状态
**M3/T10（进程退出、自动关闭、keep-open）已完成**：`2d1422f` 提交，25 项单测与
`scripts/check.sh` 全过，Xvfb 实测 4 个场景通过。下一任务 **T11（搜索重写）** 待领取；
M3 还有 T12–T15。

## 已完成（含证据）
- T10 `2d1422f`（`relay.js task verify T10` 通过）：
  - `terminal.rs` 新增 `ExitPolicy` / `ExitFeedback` / `ExitDisposition` / `LaunchOptions`；
    默认自动关闭；`--keep-open` 与 `-e/--execute` 置 keep_open（原版 Bug#42864）；
    `-C/--run-script` 在非 keep-open 时补 `exit\n`。
  - 进程退出只处理一次（`exit_notified`；`process`/EOF/`Notice::Exit` 都可能先看到退出）。
    自动关闭走 `ExitHandler` → `MainWindow::handle_child_exit`：按原版 `closeSplit`
    多分屏只移除该分屏 → 最后一个终端关标签 → 最后一个标签关窗口。
  - keep-open 退出按原版 `Session::done`：0 退出打印 `Press any keys to exit`
    （原版翻译未完成，保留英文），非 0 退出把会话标题改为
    `Session '<title>' exited with status N.`；`waiting_close` 下任意键 → ClosePane。
  - `-C` 脚本在 `Terminal::new` 末尾直接写入 PTY（原版 `sendText` 时机）。
  - `close_window_if_empty`（原版 `closeTab` 末尾 `close()`）：最后标签关闭后持久化
    wininfo 几何并 `window.remove_window()`；用 `cx.defer` 是因为事件回调执行时
    窗口正被借用，直接 `cx.update_window` 会报 "window not found"。
  - `close_tab`/`close_active_pane` 空标签时现在会关窗；`close_tab` 修正了
    `active_tab` 在删除非当前标签时的偏移。
  - `cli.rs`：`-e/--execute`、`-C/--run-script`、`--keep-open`、`--work-directory`
    （保留 `--workdir` 别名）；抽出 `parse_from` 便于测试。
  - 单测：`terminal::exit_policy_tests` 5 项（策略/收尾/脚本 payload/feedback）、
    `cli::cli_parse_tests` 4 项；`cargo test` 25 项全过。
- Xvfb 实测（`DISPLAY=:99`，`XDG_CONFIG_HOME=~/tmp/dt-t10/config`，截图在
  `~/tmp/dt-t10/shots/`）：
  1. `-e sh -c "echo hello-T10"`：输出后提示按键并驻留，Escape 关窗退出
     （`A-e-keepopen.png`）。
  2. `-C "echo script-ok; sleep 6"`：窗口驻留到脚本结束再自动关闭
     （`B-script.png`），进程退出。
  3. 默认启动输入 `exit`：窗口立即关闭、进程退出（无空窗口残留）。
  4. `--keep-open` 输入 `exit`：窗口驻留并显示提示（`C-keepopen-after-exit.png`），
     按键后关闭；非 0 退出实测窗口驻留（`D-exit3.png`）。

## 关键决策与事实（务必沿用）
- **keep-open 只属于窗口首标签**：原版只有 CLI 的 `TermProperties` 带 `KeepOpen`，
  新建标签/分屏用默认属性（自动关闭）。`LaunchOptions::default()` 即自动关闭。
- 自动关闭判定用 PTY EOF + `child.try_wait()` 兜底；`kill()` 会置 `exit_notified`
  防止主动关闭再触发退出策略（对应原版 `_wantedClose`）。
- `-e` 隐含 keep-open 是原版行为（Bug#42864），不要"修掉"。
- 关窗必须走 `cx.defer` + `window.remove_window()`，不要改成 `cx.quit()`：
  多窗口时只应关本窗口，且 GPUI 在最后一个窗口移除后自动退出（Linux 默认）。
- `handle_child_exit` 的 `ExitDisposition::for_counts(pane_count, tab_count)` 只处理
  自动关闭终端；keep-open 的终端不会调用 exit handler。
- 已知差异：`app.rs::expand_title` 的 `%w` 当前是 cwd 目录名，原版 `%w` 是
  「shell 设置的窗口标题」（`termwidget.h` `SHELL_TITLE`，`%t` 才对应本仓 title）。
  因此 keep-open 非 0 退出的标题反馈在当前默认 `%w` 下不可见；属标签标题语义，
  **M4/T16 修**，不要在 T10 跟进。
- 测试现场：`~/tmp/dt-t10/`（config + shots + commit-msg），可清理。

## 下一步精确动作（M3 / T11）
1. `node ~/.zcode/cli/plugins/cache/dev-zero-relay/session-relay/0.9.1/scripts/relay.js task claim T11`
2. 先读原版搜索语义（唯一基线 `~/work/repo/deepin-terminal` tag 6.5.22）：
   - `src/views/pagesearchbar.cpp`：关键词变化、findNext/findPrev、mismatch 提示；
   - `src/views/termwidgetpage.cpp` `handleFindNext/handleFindPrev`；
   - `3rdparty/terminalwidget/lib/qtermwidget.cpp` `find()` 与
     `3rdparty/terminalwidget/lib/TerminalDisplay.cpp` 的匹配/高亮实现；
   - 重点：搜索范围是**全历史**（含 scrollback），不是当前 viewport；
     next 从当前位置向后、prev 向前，到端点回绕；大小写选项。
3. 本仓现状：`terminal.rs` 的 `find_next`/`search_ranges` 只扫当前 viewport
   （0..self.rows），需改为遍历 `term.grid().history_size()`/全网格，并把
   高亮范围映射回 viewport。先加 `search` 单测（用 `Term::new` + 直接喂视图/或
   纯函数匹配 helper），再改实现。
4. verify：`relay.js task verify T11`（`cargo test --offline --locked search` 命中
   `test result: ok. N passed`）。
5. 之后 T12（手工验收，光标/历史/滚轮）→ T13 → T14 → T15；T14 右键菜单与 T10
   的 `TerminalAction::ClosePane` 有交集，注意别重复 kill。

## 风险与阻塞
- `terminal.rs`/`app.rs` 仍是 M3–M5 热点文件；提交前跑 `bash scripts/check.sh`，
  保持零警告（`ExitPolicy::disposition` 有 `#[allow(dead_code)]`，只被单测用）。
- `mark_exited` 内调用 exit handler 时会移除/释放当前 Terminal 实体：GPUI 的
  entity lease 会延迟真正 drop，已实测无 panic；改这段时不要在 handler 返回后
  再访问可能已释放的外部实体。
- 不要用系统 6.5.40 行为当基线；只认 tag 6.5.22。
- 会话账本 #3/#5 仍是幽灵 active 会话（无实际进程）；不要并行开第二个会话改
  同一批文件。
- `.relay/runs.jsonl`、`.relay/state.json` 是运行期簿记，不要混进功能提交。

## 上下文指针
- 退出策略/回调：`src/terminal.rs` `ExitPolicy`、`ExitFeedback`、`LaunchOptions`、
  `mark_exited`（约 590-640）、`handle_key` 顶部 `waiting_close` 分支。
- 窗口收尾：`src/app.rs` `handle_child_exit`、`close_window_if_empty`、
  `close_tab`、`save_window_state`（自由函数）、`MainWindow::new` 的 `LaunchOptions`。
- CLI：`src/cli.rs` `parse_from` / `OPTION_TOKENS` / `cli_parse_tests`。
- 测试：`terminal::exit_policy_tests`；`docs/parity.md` 3.2 已标 ✅，6.1 备注
  已更新；`.relay/findings.md` 记录了原版语义核对与 Xvfb 实测。
- 原版参考：`src/views/termwidget.cpp:127-200`、`src/common/utils.cpp:404-543`、
  `3rdparty/terminalwidget/lib/Session.cpp:730-770`、`termwidgetpage.cpp:207-257`、
  `qtermwidget.cpp:324-328,544`。
