# HANDOFF-019（会话 #37/#39 → 下一会话）
会话：sess_a3698415… / sess_af60eed2…  日期：2026-12-05  基线：`main` @ 62511ae（dtk-gpui @ 2b92816；本会话改动待提交）

## 一句话状态
**M7/T25 已完成（隔离 session bus + Xvfb 实测）**：zbus 单实例注册
`com.deepin.terminal.reborn`，第二实例转发启动参数后退出；首实例接收后新开并激活窗口；
`dsg-terminal-exec://` 百分号解码、`-e` 补齐、未指定工作目录时补 `-w cwd`；`-e` 首参
按原版 `parseNestedQString` 二次拆分。126 项单测 / `scripts/check.sh` 全过。
下一步 **M7/T26 CLI 全选项对齐**（`-q`、未知选项、`-t/--workdir` 等偏差核对）。

## 已完成（含证据）
- `src/single_instance.rs`（新）：
  - 常量与原版 `dbusmanager.h` 一致：服务/接口 `com.deepin.terminal.reborn`、路径 `/window`。
  - `start(entries)`：`Connection::session` → `request_name_with_flags(DoNotQueue)`；
    `zbus::Error::NameTaken` 与非 `PrimaryOwner/AlreadyOwner` 都映射 `AlreadyRunning`
    （原版 `initDBus()` 失败即按已有实例），连接/其它错误 `BusUnavailable`。
  - `serve`：`MatchRule`（MethodCall + path + interface）+ `MessageIterator::for_match_rule`；
    只处理 member=`entry`；body 反序列化 `(Vec<String>,)`；`send_blocking` 投递后回
    `Message::method_return`。线程名 `terminal-dbus`。
  - `forward`：`Message::method_call(PATH,"entry")` + destination/interface，发送即返回
    （对应原版 `QDBus::NoBlock`；5 个并发实例实测全部到达，无丢失）。
  - `normalize_launch_args`：扫 `dsg-terminal-exec://`（原版 `remove` 全部出现处）→ 百分号
    解码（`QUrl::fromPercentEncoding` 语义：非法 `%` 原样、UTF-8）→ 追加 `-e <decoded>`；
    仅当无精确 token `-w`/`--work-directory` 时追加 `-w <当前目录>`（`--work-directory=/x`
    仍补，与原版一致）。单测 6 项（解码/URL/已有工作目录/仅补 cwd）。
- `src/main.rs`：
  - 启动先 `normalize_launch_args(args.skip(1))`，help/version/非法 `-m` 在注册 DBus 前
    退出（不转发），与原版一致。
  - `single_instance::start` 三态：Primary 继续；AlreadyRunning 转发后 return；
    BusUnavailable 打印原因、尝试转发、return（退出码 0，不开窗）。
  - 首窗口仍走 `open_terminal_window(..., initial=true)`；DBus 入口用
    `async_channel::bounded(8)` + `cx.spawn` 循环，每条参数重新 `cli::parse_from`
    （跳过 help/version/非法 mode）后 `open_terminal_window(..., initial=false)`，
    固定 48px 偏移并 `activate_window`。
- `src/cli.rs`：
  - 新增 `parse_nested_command` / `execute_arguments`：原版 `parseNestedQString` 语义
    （引号内整体；无引号且本身是存在的文件则整体保留；其余按空白拆分；仅首参拆分）。
  - `-e` 优先于 `--execute`，重复出现取第一个（原版先 `indexOf("-e")` 再退回 long）；
    任一 execute 选项置 keep-open；命令在扫描结束后统一写入 `cli.command`。
  - 删除未使用的 `cli::parse()`。
- `Cargo.toml`：新增直接依赖 `zbus = "5.19.0"`（Cargo.lock 本已有该版本，离线更新）。
- 文档：`docs/parity.md` 1.5/1.7/3.1 改 ✅ 并补证据；6.1 补 T25 拆分/优先级；
  已知差异新增第 3 条“多窗口固定 48px 偏移会重叠”。

## 证据
- `cargo build --offline --locked`、`cargo test --offline --locked`：126 passed；
  `scripts/check.sh` 全过（版本/产物/零警告/单测）。
- 隔离环境：`Xvfb :196` + 独立 `dbus-daemon --session`（系统 6.5.40 终端占用真实
  session bus 的服务名，必须隔离），HOME 指向 `~/tmp/dt-t25/home`。
- 实测结果：
  - 首实例启动 0.4s 内持有 `com.deepin.terminal.reborn`，窗口 1000×600 出现。
  - 次实例（无参数）约 0.3s 退出 0，首实例新开第二个窗口（+50+48）。
  - `gdbus call … /window …entry "['-m','normal']"` 返回 `()`，窗口 +1（接口/方法签名正确）。
  - `-e echo hello-forwarded`：转发窗口显示 `hello-forwarded` 与
    “Press any keys to exit.”（截图 `shots/forwarded-echo.png`）。
  - `-w /tmp -e sh -c 'pwd > $HOME/pwd-marker'`：标记文件内容 `/tmp`。
  - URL `dsg-terminal-exec://sh%20-c%20%22echo%20url-ok%3E%24HOME%2Furl-marker%22`：
    标记文件内容 `url-ok`（解码+拆分+执行链路）。
  - 5 个并发 `-e true`：5 条全部到达（窗口创建串行，约 7s 内全部出现）。
  - bus 不可用（不存在的 socket）：退出 0、无新窗口、stderr 一条原因。
  - `--help`/`-v`/`-m bogus`：退出 0、不转发、窗口数不变。

## 下一步精确动作（M7/T26 CLI 全选项）
1. 重读原版 `src/common/utils.cpp` `parseCommandLine/parseExecutePara/parseNestedQString`
   与 `src/main/main.cpp`，列选项矩阵，逐项对齐 `src/cli.rs`：
   - `-q/--quake-mode` 目前只在终止符列表里、没有解析分支（T27 接雷神，但 T26 至少
     要把标志解析进 `Cli`，避免被当成位置参数）。
   - 6.5.22 **没有** `-t/--title`、`--workdir` 别名：评估删除或保留为兼容扩展；
     `OPTION_TOKENS` 也不应把 `--workdir` 当执行命令终止符。
   - 未知选项/缺值：原版 `QCommandLineParser::process` 会报错并退出（appControl），
     当前实现静默忽略；需要补错误路径与退出码/输出。
   - 短选项紧凑写法（`ParseAsCompactedShortOptions`）、`--work-directory=/x` 的
     last-wins、`-C` 与 `-e` 同时出现、`-m` 缺值等边界。
2. 补 `cli_parse_*` 单测（T26 验收命令：
   `cargo test --offline --locked cli_parse 2>&1 | grep -Eq "test result: ok\. [1-9][0-9]* passed"`）。
3. 之后 T27 雷神窗口；T28 编码与 sz/rz；T29 桌面集成（`.desktop` MimeType/DBus service）。

## 已知差异 / 注意
- 新建窗口与 DBus 转发窗口都用固定 48px 偏移：同一进程连续打开多个会落在同一位置；
  原版交给窗管 placement（有窗管时可能自动错开，纯 Xvfb 下完全重叠）。已记 parity 第 3 条。
- bus 不可用时本移植向 stderr 打印一行原因再退出 0；原版走 qCWarning 日志。
- 测试必须用隔离 session bus；真实 bus 上会把参数转发给系统 6.5.40 终端。
- 参考仓库保持 `6.5.22`（625d610e）；测试产物在 `~/tmp/dt-t25/`，本会话结束后清理。
- 提交前 `cargo test/check.sh` 与 trailer 自检（`Log:` 必填）；不要提交 `target/`、
  debian 构建树、`.relay/work/`、心跳/锁文件。
