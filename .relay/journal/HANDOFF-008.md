# HANDOFF-008（会话 #14 → 下一会话）
会话：sess_c6623b32-ae5b-4b47-92ca  日期：2026-12-03  基线：`main` @ 7c5eece（dtk-gpui @ a885b32）

## 一句话状态
**M3/T14 已完成并提交**：终端右键菜单按原版 6.5.22 `TermWidget::addMenuActions` 全项对齐，
动作派发移出终端实体借用，修复“关闭工作区”double-lease panic；50 项单测与
`scripts/check.sh` 全过，Xvfb 实测各区域菜单与动作。M3 只剩 **T15**（字体选择器/
字号/行高）。另发现分屏后窗格白屏（无 panic，既有布局问题，已记入 parity 2.6 留 M4）。

## 已完成（含证据）
- `7c5eece feat(terminal): 对齐终端右键菜单全项`（`relay.js task done T14`，手工验收）：
  - `context_menu_entries`（纯数据）按原版顺序/条件生成：链接/邮箱热区 → 复制 →
    粘贴 → 打开 → 在文件管理器中打开 → 横/纵分屏 → 关闭工作区 → 关闭其他工作区 →
    新建标签页 → 全屏/退出全屏 → 查找 → 搜索子菜单 → 编码 → 自定义命令 → 远程管理 →
    上传/下载（远端）→ 设置。分隔线逐段对齐（“查找”后为原版无条件分隔线）。
  - 显隐/使能：复制=有选区；粘贴=剪贴板非空；打开=非远端且选区是已存在文件；
    分屏项按 `getTermLayer` 层级与父分割器方向；关闭其他=页面多终端；全屏文案随状态；
    达到 `MAX_TERMINAL_COUNT`(190) 时新建标签页/分屏置灰（原版 `isCountEnable`）。
  - 链接：`LINK_PATTERN` 对应原版 FullUrl/Email 正则；点中行内热区才出现
    “打开链接/复制链接”或“发送邮件到.../复制邮箱地址”；无协议补 `http://`、
    邮箱补 `mailto:`；`xdg-open` 参数已用假 launcher 验证。
  - 文件动作：`open_file_from_selection` 对应 `getFormatFileName`+`getFilePath`
    （trim、成对引号剥离、相对 cwd、`exists`）；`open_in_file_manager` 无选择
    `dde-file-manager -n cwd`，命中文件 `--show-item cwd/selection`（与原版一致，
    不做引号剥离）。
  - 搜索子菜单 URL：Bing `https://cn.bing.com/search?q=`、Baidu `s?wd=`、
    Github/Stack Overflow `search?q=`，查询串按 QUrl 语义百分号编码。
  - 右键语义：`setFocus`（on_focus → FocusPane 同步当前工作区）+ 收起搜索栏
    （新 `TerminalAction::ContextMenuRequested`，对应 `showPlugin(NONE)`，
    只隐藏不清查询）；菜单按**窗口坐标**锚定，收起搜索栏导致窗格原点变化后仍贴合鼠标。
  - **关键修复**：菜单项点击原先在 `Entity::update` 回调里同步调用 action handler，
    窗口侧 `close_active_pane` 会 `read` 同一个 Terminal → panic
    `cannot read ... while it is already being updated`（entity_map.rs:184）。
    现在 `on_item` 先 `dismiss_context_menu`（保留 context_link），再用
    `window.defer` 在下一帧、实体借用之外：`context_menu_action` 只做本地动作，
    需要窗口侧的动作以 `Option<TerminalAction>` 返回，由克隆的 `action_handler`
    直接派发（不经终端实体）。
  - 单测新增/更新 9 项：默认/有选区/远端菜单顺序与分隔线、link-only 分隔线、
    `getTermLayer` 规则、数量上限置灰、全屏文案、链接热区（URL/www/邮箱）、
    文件路径解析（引号/绝对/相对/不存在）、查询串编码与四引擎 URL。

## Xvfb 实测（隔离 `:178`，openbox，`XDG_CONFIG_HOME=~/tmp/dt-t14/config`）
- 截图 `~/tmp/dt-t14/shots/`（02 无选区菜单、11/13/14 链接菜单、15 邮箱菜单、
  19/21 选区菜单、20/57 搜索子菜单、27 全屏、29/30 设置、59 分屏、62 新建标签页、
  63 查找；09 编码提示；54 的截图实际抓到了真实桌面，作废）。
- 动作验证（假 `xdg-open`/`dde-file-manager` 记录 argv，`~/tmp/dt-t14/bin/`）：
  - `在文件管理器中打开`（无选区）→ `dde-file-manager -n /home/.../work`
  - 选中 `foo.txt` → `dde-file-manager --show-item /home/.../work/foo.txt`
  - `打开` → `xdg-open /home/.../work/foo.txt`
  - `复制链接` → 剪贴板 `https://example.com/x`；`复制邮箱地址` → `user@example.com`
  - `搜索→Bing`（选区 `rust lan`）→ `xdg-open https://cn.bing.com/search?q=rust%20lan`
  - `查找` → 搜索栏；`设置` → 设置对话框；`编码` → “尚未实现”提示；`自定义命令`/
    `远程管理` → 对应对话框；`全屏` → 全窗口且菜单文案变“退出全屏”；
    `新建标签页` → 新 shell（子进程数 1→2）；`关闭工作区`（唯一标签）→ 窗口关闭、
    进程退出、**无 panic**。
- 单测/门禁：`cargo test --offline --locked` 50 项全过；`bash scripts/check.sh` 通过。

## 关键决策与事实（务必沿用）
- **永远不要在 Terminal 实体的 update 回调里同步调用会操作该终端的窗口动作**
  （NewTab/ClosePane/FocusPane/设置对话框等会 read/update 同一实体）。用
  `window.defer` + 克隆 `action_handler` 在借用外派发；本地动作（复制/粘贴/链接/
  打开/搜索）才在实体 update 内做。键盘路径 `handle_key` 目前未触发该 panic
  （按 Ctrl+Shift+J/T 实测无 panic），但加新动作时同样要小心。
- `context_link` 不能被“收菜单”清掉：`dismiss_context_menu` 只清菜单/子菜单；
  `close_context_menu`（点击外部/Esc）才清 link。延迟动作里 `context_menu_action`
  再 `take()`。
- 菜单定位：`context_menu` 存**窗口坐标**（`event.position`），渲染时减
  `self.bounds.origin`；右键会先收起搜索栏，布局变化后仍能落位。菜单高度按
  `menu_height_for`/`menu_width_for_items` 估算并钳制到窗口范围（下方不够时上翻）。
- 菜单 scrim 覆盖整窗格并向上延伸到窗口顶部；菜单展开时窗口/窗格才放开
  `overflow_hidden`（`any_context_menu_open`），否则菜单会被裁在终端区内。
- 原版菜单没有“全选/清除”（旧实现的占位项已删除）；平铺项顺序以
  `termwidget.cpp:544-640` 为准。
- 远端上传/下载入口由 `LaunchOptions.remote`（远程管理发起会话）驱动，功能本身 M7。

## 运维教训（Xvfb 测试）
- 本轮 `:151` 会话在测试中途被外部杀掉（`X connection to :151 broken`），换 `:178`
  继续。启动前确认 `xvfbctl status`，被抢显示号时换号；截图前务必确认会话仍 running，
  否则 `scrot` 会落到真实桌面（本轮 54 号截图即误抓真实桌面，勿作证据）。
- 假 launcher 技术很好用：`~/tmp/dt-t14/bin/{xdg-open,dde-file-manager}` 把 `$@`
  追加到 `~/tmp/dt-t14/argv.log`，用 `PATH=~/tmp/dt-t14/bin:$PATH` 启动应用即可核对
  外部动作参数，不真正拉起文件管理器/浏览器。
- `xvfbctl click --window` 坐标是客户区（含应用自绘标题栏、不含 WM 装饰）；用截图量取时
  记住窗口客户区原点（本轮 `(300,158)`）。拖选文本容易少选最后一列，选中后先用“复制”
  核对剪贴板再判断“打开”是否正确出现。
- 分屏（菜单或 Ctrl+Shift+J）后窗格白屏、无 panic、新 shell 已启动：既有布局问题，
  不是 T14 引入；已在 `docs/parity.md` 2.6 记录，留给 M4。

## 下一步精确动作（M3 / T15：字体选择器与字号/行高）
1. `node ~/.zcode/cli/plugins/cache/dev-zero-relay/session-relay/0.9.1/scripts/relay.js task claim T15`
2. 读原版（基线 `~/work/repo/deepin-terminal` tag 6.5.22）：
   - `src/settings/settings.cpp`：`font`/`font_size` 默认值与 DSettings 键名；
   - `src/views/termwidget.cpp` `setTermFont`/`getTerminalFont`、`TerminalDisplay`
     字号→像素/行高换算与 `fontWidth/fontHeight`；
   - `src/views/settingsdialog.cpp` 或 `settings/*` 里字体选择控件（QFontComboBox）。
3. 本仓现状：`src/app.rs` `render_settings_dialog` 只有字体文本框与字号框；
   `terminal.rs` `font_px`/`line_height` 为近似折算（`size*1.36+1`、`*1.38`），
   Ctrl+滚轮缩放直接改 `settings.font_size`。需要：字体选择器（列出系统等宽/全部字体）、
   字号与行高原版规则、修改后对已开终端/新终端实时生效并写回 `config.conf`
   （`basic.interface.font`/`font_size`，注意现有键名）。
4. 手工验收：Xvfb 切换字体/字号，截图确认渲染变化；重启应用确认持久化；
   `bash scripts/check.sh`；更新 `docs/parity.md` 3.10/4.1；`relay.js note` 落发现。
5. 收尾：提交（trailer 连续、`Log:` 必填），写 HANDOFF-009，
   `ZCODE_SESSION_ID=<当前> RELAY_NO_SPAWN=1 node .../relay.js handoff .relay/journal/HANDOFF-009.md`。

## 风险与阻塞
- `terminal.rs`/`app.rs` 仍是 M3–M5 热点；提交前保持零警告。
- `cargo clippy` 仍未安装，门禁只校验 build 零警告 + 单测。
- 分屏白屏是 M4 阻塞（parity 2.6），不要误判为 T14 回归。
- 从右键菜单打开“自定义命令”对话框时，底部按钮行首帧偶发不响应（再次点击/交互后
  恢复），未定位；属 M6 对话框与 modal 命中测试范围，T14 动作本身已派发成功。
- Wayland 透明/模糊未实机验证；X11 为验收基线。
- 测试现场 `~/tmp/dt-t14/`（config/work/shots/bin/argv.log）保留作证据，可清理。
- `.relay/config.json`、`.relay/runs.jsonl`、`.relay/heartbeat`、`.relay/chain.lock`
  是运行期簿记，不要混进功能提交；`.relay/` 计划与 journal 照常入库。

## 上下文指针
- 本仓：`src/terminal.rs` `menu_action` / `MenuEntry` / `MenuParams` /
  `context_menu_entries` / `context_menu_action`（返回待派发动作）/
  `dismiss_context_menu` / `paint_context_menu`（`window.defer` 派发）/
  `link_hotspot_at` / `open_file_from_selection` / `open_in_file_manager` /
  `search_engine_url` / `url_encode_query`；`src/app.rs` `MenuContext`、
  `sync_menu_context`、`MAX_TERMINAL_COUNT`、`TerminalAction::ContextMenuRequested`。
- 原版参考：`src/views/termwidget.cpp:366,544-640,702-735,778-810,1105`、
  `3rdparty/terminalwidget/lib/TerminalDisplay.cpp:2235`、`Filter.cpp:484-590`。
- 文档：`docs/parity.md` 3.9 已 ✅（3.10 T15，2.6 分屏白屏备注）。
