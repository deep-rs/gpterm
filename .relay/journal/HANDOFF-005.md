# HANDOFF-005（会话 #7 → 下一会话）
会话：sess_0338676f-56f6-42dd-bb41  日期：2026-12-03  基线：`main` @ 166a5d3

## 一句话状态
**M3/T11（搜索重写）已完成**：`166a5d3` 提交，7 项 search 单测、32 项全量单测与
`scripts/check.sh` 全过，Xvfb 实测全历史回滚、双向回绕、大小写通过。下一任务
**T12**（光标形状/闪烁/初始位置、历史行数动态调整、鼠标滚轮上报）待领取；M3 还有
T12–T15。

## 已完成（含证据）
- T11 `166a5d3`（`relay.js task verify T11` 通过）：
  - `terminal.rs` 新增 `SearchMatch`、`line_search_cells`、`find_cell_matches`、
    `search_term_matches`、`pick_search_match`。搜索遍历
    `grid.topmost_line..bottommost_line`（含 scrollback）；行文本跳过宽字符占位
    （`WIDE_CHAR_SPACER`/`LEADING_WIDE_CHAR_SPACER`）并裁掉行尾空白，对齐原版
    `PlainTextDecoder`。
  - `find_next` 按原版方向：next 从上次命中 `end` 之后、prev 从上次命中 `start`
    之前找，端点回绕；命中后设为 Simple 选区（高亮、可复制），并把命中行滚到
    视口顶部（`-line` 钳制到 history 范围）。
  - 大小写：原版 `HistorySearch` 固定 `Qt::CaseSensitive`；本仓保留“区分大小写”
    复选框，但默认勾选（`Terminal::new` 与 `MainWindow::new` 都是 true）。
  - 修复两个搜索路径阻塞 bug：
    1. `app.rs` 搜索框 `InputEvent` 订阅里 `weak.update(MainWindow)` 自更新 →
       GPUI panic “cannot update ... while it is already being updated”；
       改用订阅回调自带的 `&mut MainWindow`。
    2. `build_rows` 把网格绝对行当视口行并跳过负行 → 滚到 history 时整屏空白；
       改用 `point_to_viewport(offset, cell.point)` 映射（滚动回看渲染一并修好）。
  - 单测：`terminal::search_tests` 7 项（子串不重叠、大小写、宽字符列映射、行尾
    裁剪、next/prev 回绕、紧邻 end+1、真实 `Term` 的 scrollback 命中）。
- Xvfb 实测（隔离会话 `:123`，`XDG_CONFIG_HOME=~/tmp/dt-t11/config2`，截图
  `~/tmp/dt-t11/shots/`）：
  1. 200 行输出后搜索 `row 42`：next 滚到 row 42 置顶并高亮（`20-next.png`）。
  2. 搜索 `row 2`：next 从旧锚点到 row 200（底部钳制，`22-row2-next.png`），
     再 next 回绕到 row 2（历史顶部，`23-row2-wrap.png`），prev 回绕到 row 200
     （`24-row2-prev-wrap.png`）。
  3. `ROW 2`（勾选区分大小写）无命中且清空旧选择（`25-*.png`）；取消勾选后
     next 命中 row 2（`26-*.png`）。

## 关键决策与事实（务必沿用）
- 命中滚动语义是“命中行置顶”（原版 `ScreenWindow::scrollTo`），不是居中；超出
  可视范围时钳制到 history 顶/底。
- 搜索起点用“当前命中”而不是光标；查询改为非空时保留旧命中作为锚点（原版
  `handleUpdateSearchKeyword` 对非空输入不做事，旧 selection 保留）。
- 原版输入时**不自动查找**（`m_currentTerm->search` 被注释）；本仓仍保留输入即
  高亮可见命中的既有行为（`search_ranges` 只扫视口，不影响全历史定位）。若 M8
  回归要求严格 1:1，可移除该高亮或在输入时清空。
- 原版没有大小写开关（固定敏感）；复选框是本仓既有 UI，默认值必须保持勾选。
- `renderable_content().display_iter` / `Grid` 索引给的是**绝对行**（history 为
  负数）；任何按行渲染/遍历都要经 `point_to_viewport` / `viewport_to_point`。
- 搜索命中行文本会裁掉行尾空白，因此以空格结尾的关键词不会命中行尾空白；与原版
  `PlainTextDecoder` 默认行为一致。

## 下一步精确动作（M3 / T12）
1. `node ~/.zcode/cli/plugins/cache/dev-zero-relay/session-relay/0.9.1/scripts/relay.js task claim T12`
2. 读原版（唯一基线 `~/work/repo/deepin-terminal` tag 6.5.22）：
   - `src/views/termwidget.cpp:60,161,244,1185-1190,1251,1381-1405`：
     `setHistorySize`、`setCursorShape`、`wheelEvent`；
   - `3rdparty/terminalwidget/lib/TerminalDisplay.cpp` 光标绘制/闪烁（`_cursorShape`、
     `CursorShape`）、滚轮滚动步长与端点行为；
   - `Session`/`Emulation` 的 `setHistory` 动态调整与 `settings.cpp` 历史行数默认。
3. 本仓现状：
   - 光标：`terminal.rs:1486` 以 `settings.cursor_shape != 3` + renderable cursor
     shape 绘制；形状来源是 `self.settings.cursor_shape`（配置 0/1/2），闪烁由
     `start_blink` + `cursor_visible` 控制；需核对三种形状映射、闪烁初始相位、
     焦点/输出/按键时重置与“初始位置”（光标初始在 (0,0) 的可见性）。
   - 历史行数：`history_size` 只在 `Terminal::new` 设置（`term_config.scrolling_history`），
     设置面板改 `advanced.scroll.history_size` 只写配置；需做运行中动态调整
     （查 alacritty `Term` 的 history 上限 API，必要时 resize + `set_scrolling_history`）。
   - 滚轮：已有 `terminal.rs:1708` 的 `on_scroll` 与 `Scroll::Delta`；需对齐原版
     滚轮步长/方向、`advanced.scroll.scroll_on_key|scroll_on_output` 配置、
     滚到底部跟踪输出、以及 ctrl+滚轮缩放（T15 字体也可能涉及，先记录边界）。
4. T12 是手工验收：`relay.js task verify T12` 若无 shell 验收则 `task done T12`；
   Xvfb 截图放 `~/tmp/dt-t12/shots/`。

## 风险与阻塞
- `terminal.rs`/`app.rs` 仍是 M3–M5 热点文件；每次改完跑 `bash scripts/check.sh`，
  保持零警告。
- `cargo clippy` 当前 toolchain 未安装（`cargo-clippy is not installed`），门禁只
  校验 build 零警告 + 单测。
- 搜索高亮 `search_ranges` 每帧只扫视口并重建行文本；不要为了“全历史高亮”在
  每帧遍历整个 scrollback。
- 会话账本 #3/#5 仍是幽灵 active 会话；不要并行开第二个会话改同一批文件。
- `.relay/runs.jsonl`、`.relay/state.json`、`.relay/heartbeat`、`.relay/chain.lock` 是
  运行期簿记，不要混进功能提交。
- 测试现场 `~/tmp/dt-t11/`（config2、xvfb-state、shots、commit-msg）可清理；隔离
  Xvfb 会话已 stop。

## 上下文指针
- 搜索：`src/terminal.rs` `SearchMatch` / `line_search_cells` / `find_cell_matches` /
  `search_term_matches` / `pick_search_match` / `find_next` /
  `scroll_search_hit_to_top` / `search_ranges`；`src/app.rs` `render_search_bar`
  与 search_input 订阅。
- 渲染：`build_rows`（绝对行→视口行）、render 里先画搜索高亮再画选区。
- 文档：`docs/parity.md` 3.4 已 ✅；`.relay/findings.md` 两条 T11 记录。
- 原版参考：`src/views/pagesearchbar.cpp`、`termwidgetpage.cpp:677-690,719-727`、
  `qtermwidget.cpp:141-215`、`HistorySearch.cpp`、`ScreenWindow.cpp:230-245`、
  `TerminalCharacterDecoder.cpp`（PlainTextDecoder）。
