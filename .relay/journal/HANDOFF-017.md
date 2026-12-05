# HANDOFF-017（会话 #36 → 下一会话）
会话：sess_e0b4e55f-4bad-4ea2-afb5-27f51645010b  日期：2026-12-05  基线：`main` @ 3fe1854（dtk-gpui @ 2b92816；本会话改动未提交）

## 一句话状态
**M6/T23 已完成（手工 Xvfb 边界验收）**：远程管理 1:1——服务器/分组对话框（459 宽、
392/630/670 高、校验顺序与中文文案、重名 DDialog、证书选择、高级项）、分组页与组内搜索、
条目悬停编辑/删除、删除确认、分组新增/编辑/取消分组、键盘导航（Right 聚焦铅笔、Enter
编辑、返回键 Enter/Space/Left）、ssh 连接命令拼装与密码注入全部接入。117 项单测 /
`scripts/check.sh` 全过。下一步 **M6/T24 自定义命令 1:1（分组/搜索/增删改/执行目标）**。

## 已完成（含证据）
- 数据层（上一会话已落盘，本会话复核）：
  - `src/config.rs`：`ServerEntry.password`（只内存，读旧明文、写回丢弃）、
    backspace/delete 默认 `ascii-del`/`escape-sequence`、`find/find_index/add/update/
    remove/group_server_count/set_group_membership/upsert_group/prune_group/rebuild_groups`；
    `server-config.conf` 仍为原版 INI 分组，密码不落盘。
  - `src/plugins.rs`：`validate_server`（空名→原始长度>32→空地址→端口空/非法 0..65535→
    空用户→重名；文案取 zh_CN）、`validate_group_name`（trim 后空/超过 30）、
    `group_dialog_servers`（编辑=组成员，新增=未分组）、`delete_dialog_text`。
  - `src/terminal.rs`：`remote_tab_args`、`remote_password(+ready/main_pid)`、
    `backspace_seq/delete_seq`、`resolve_erase_sequence`、`apply_erase_modes`、
    `set_remote_server`、`is_in_remote_server`（/proc/<fg>/comm == expect）、
    `input_remote_password` + `poll_remote_prompt`（1s、20×50ms；仅在密码非空时处理
    yes/no 与 password/passphrase 提示，密码为空全部交给用户）、`remote_encoding`
    （T28 接管解码器前只保存）。
  - `src/icons.rs`：`panel_action_icon`（dt_edit / dt_arrow_right / 内置 Lucide
    trash-2，明暗描边）；`assets/other/ssh_login.sh` 原样拷入。
- UI（本会话）：
  - `render_server_dialog`：头图/标题/关闭；行序 名称、地址+端口（端口 48 宽标签
    “端口：”）、用户名、密码（眼睛切换 EchoMode）、证书（`cx.prompt_for_paths` 写回
    InputState）、高级选项（EditableComboBox 分组占位“无分组” + 编码/退格/删除
    ComboBox）、编辑+高级时的红色“删除服务器”链接、取消/保存（保存为 suggest 默认态）；
    高度按 392/630/670 取小并夹到视口-16，表单 `overflow_y_scroll`。
  - `render_group_dialog`：380 宽，组名必填（空/超过 30 告警），服务器勾选行（整行点击
    或复选框切换，复选框点击 stop_propagation 防双触发），取消/添加|保存。
  - `render_dialog`：`DialogKind::{ServerConfig, GroupConfig, DeleteItem}`；
    删除确认文案按 `delete_dialog_text`（服务器/分组两套）。
  - 列表交互：悬停/聚焦行显示铅笔+垃圾桶；分组箭头→编辑分组、服务器铅笔→编辑；
    点主体=连接/进分组页；键盘 Up/Down/Home/End/Enter/Space/Right/Left 按原版
    `ListView`+`ItemWidget` 语义（Right 服务器只把焦点移到铅笔键，再 Enter 才编辑）；
    返回键 Enter/Space/Left 激活；返回主列表时焦点还给原分组条目、返回无搜索的分组页
    时选组内第一项（`setFocusBack`/`setFocusInPanel`）。
  - Esc：服务器/分组/删除确认/重命名对话框关闭（捕获层，重名告警先关告警）。
  - `connect_server`：前台有进程→新标签继承 cwd；Ctrl+U；100ms 后发
    `expect -f /tmp/terminal-<rand> '<user>' <addr> <port> '<key>' ''`；再 100ms
    前台是 expect 则设远程参数/退格删除序列/编码并刷新标题；面板收起、焦点回终端。
  - **本会话修复的两个 bug**：
    1) 重名告警的叠层用裸 `div()` 包两层 absolute 弹窗（0 高），整组弹窗偏移到窗口
       右下、内容被裁——改为全屏 absolute 容器后正常居中。
    2) 服务器名校验原先按 trim 后长度；原版是 `text().length() > 32`（未 trim），已对齐
       并加断言（前导/尾随空格计入 32）。
- 证据：
  - `cargo test --offline --locked`：117 passed；`scripts/check.sh` 全过（版本/产物/
    零警告/单测）。
  - 相关单测：`server_validation_matches_original_order_and_limits`、
    `group_validation_limits`、`group_page_and_dialog_lists_filter_by_group`、
    `group_page_lists_only_members_sorted_by_name`、
    `group_search_only_returns_servers_in_that_group`、`delete_dialog_texts_match_original`、
    `server_config_crud_keeps_groups_in_sync`、
    `group_membership_moves_checked_and_ungroups_unchecked`、
    `server_password_read_but_never_written`、`server_config_roundtrip_preserves_all_fields`。
  - Xvfb 截图（`~/tmp/dt-t23/shots/`）：分组删除确认/删除后成员回列表、添加分组空名/
    超长名告警、勾选建组落盘、重名弹窗、重名告警 Esc 关闭、Escape 关闭对话框、
    33 字符名/70000 端口告警、Right→铅笔焦点→Enter 编辑、Tab 在表单内移动、
    保存不写脏数据、5 轮面板+3 轮对话框快速开关无 panic（app.log 0 字节）。
    连接实测：面板收起、`expect -f /tmp/terminal-…` 命令、zssh 警告与密码提示、
    临时脚本自删、连接失败回本地 shell。

## 下一步精确动作（M6/T24 自定义命令 1:1）
1. 先读原版：`src/customcommand/customcommandplugin.cpp`、`customcommandoptdlg.cpp`、
   `customcommandtoppanel.cpp`、`customcommandsearchrstpanel.cpp`、`configwindow` 相关，
   确认：对话框尺寸/行（名称、命令、快捷键）、校验顺序与文案、快捷键冲突
   （`ShortcutManager::checkActionIsExist` 的重名/冲突提示）、保存写
   `command-config.conf`（命令名分组、Command/Shortcut 键）、条目点击执行
   （`executeCommand` 用当前终端 cwd、换行发送；是否新标签/直接发送）、分组页语义
   （自定义命令是否也有分组页）、搜索页执行目标。
2. 复用 T23 的面板/对话框叠层与 `EditableComboBox`；快捷键录制直接用
   `dtk_gpui::widgets::KeySequenceEdit`（T20 已接入）或原版 `DKeySequenceEdit` 等价物。
3. `src/plugins.rs` 补 `validate_command`/`delete_dialog_text` 命令分支与单测；
   `src/config.rs` 补 `CustomCommand` CRUD（读写 `command-config.conf` 原版 INI）。
4. Xvfb 边界：空名/超长名/重名/快捷键无效/冲突/执行命令（cwd、换行、无命令时提示）、
   搜索页执行、删除确认、Esc/关闭、快速开关。
5. 完成后：`docs/parity.md` 5.5 改 ✅ 并写证据；`docs/parity.md` 5.1/5.5 差异清理；
   `scripts/check.sh`；提交（trailer `Log:` 必填）；`relay.js task done T24`；
   写 HANDOFF-018；M6 收口（里程碑关闭）后进入 M7/T25。

## 已知差异（T23，已记入 docs/parity.md 第 6 条）
- 端口原版 `DSpinBox(0..65535)`（越界夹取）；本移植文本输入 + u16 校验，非法/越界弹
  “请输入端口”。
- 密码只存内存（原版 Secret Service）；连接时经 PTY 注入（原版 hex 作为 expect argv）。
- 证书选择用平台文件选择框（非 DTFileDialog）；对话框为窗口内叠层（原版独立窗口），
  高级表单在 600px 窗口按视口截断滚动。
- 告警气泡自绘近似 DAlertControl；删除按钮图标用内置 Lucide trash-2（系统 bloom 的
  edit-delete 是横线）。
- 成功登录+密码注入的端到端未实测（本机无可用口令；逻辑按原版时序单测/手工到密码提示）。

## 注意
- 参考仓库保持在 `6.5.22`（625d610e），不要切到系统 6.5.40 行为。
- 调试产物收在 `~/tmp/dt-t23/`，结束后清理；不要提交 `target/`、debian 构建树、
  `.relay/work/`、心跳/锁文件。
