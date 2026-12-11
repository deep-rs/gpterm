# 变更提案：gpterm 内建 herdr 集成（静态链接 + 配置开关）

> 阶段：clarify（门1 审核材料）。答完「澄清问题与答复」后由负责人
> `/relay approve proposal` 过门1；未过门1 不进入设计/实施。
> 修订 2026-12-09（最终方案）：负责人决定 **A 方案——静态链接**。插件不再作为 .so
> 独立下载/发布，而是本仓库 workspace 的普通库成员，随主应用一起发布，仅由配置开关
> 决定启动时是否启用。此前的「.so 插件宿主」变更包已作废归档。

## 目标

在 gpterm 中内建 herdr 集成：启用后终端启动即自动检测（必要时下载）herdr，
并在一个**不可关闭**的独立标签中运行 herdr TUI；集成代码是 `crates/herdr-plugin`
普通 Rust 库，静态链接进 gpterm，无 ABI、无动态加载、无插件下载器。

## 背景与现状

- gpterm 目前没有 herdr 集成。`src/plugins.rs` 是原版 6.5.22 右侧面板
  （远程管理/自定义命令/编码）的纯逻辑，与本功能无关。
- 标签模型：`TabState { title, root: SplitNode<Entity<Terminal>> }`（`src/app.rs:573`）。
  关闭路径分散在：标签栏关闭钮（`app.rs:7588`）、右键菜单（`6145`）、
  `request_close_tab`（`1688`）、`close_tab`（`1549`）、`close_other_tabs`（`1732`）、
  拖出成新窗口 `detach_tab`（`1590`）、子进程退出 `handle_child_exit`（`1846`）、
  确认对话框回调（`6329`）。
- dtk-gpui 的 `TabBar` 只有全局 `closable`，没有 per-tab 关闭标志
  （`dtk-gpui/widgets/src/tabbar.rs:401`）。
- 终端已支持任意 argv 启动（`LaunchOptions.command`，`src/terminal.rs:107`、`1055`），
  即 `gpterm -e herdr` 今天就能跑，这是本方案的最小可行性 spike。
- herdr 0.9.5 的架构是常驻 server + TUI client（socket `~/.config/herdr/herdr.sock`）。
  它自己的插件体系是「`herdr-plugin.toml` 清单 + argv 可执行命令 + 终端 pane」，
  不是 .so；且没有公开的 UI 嵌入接口。
- 仓库 remote：`github.com/the-sublime/gpterm`。
- 本机依赖环境：`sha2` 已在 `Cargo.lock`（传递依赖）；系统有 `curl`/`wget`；
  离线 `--locked` 构建可行。

## 范围（In scope）

1. 新增 workspace 成员 `crates/herdr-plugin`：普通 Rust 库（rlib），**不链接 gpui**；
   提供 herdr 探测、下载源选择、标题格式化、重启退避策略，以及一个由 gpterm 实现的
   宿主 trait（建标签/设标题/重启/关闭），业务逻辑可单测。
2. herdr 检测与自动下载：PATH → `~/.local/bin/herdr` → `/usr/bin/herdr`；
   缺失时从 herdr 上游 GitHub Releases 下载（镜像竞速、SHA-256、原子安装），
   失败时在标签内显示安装指引兜底。
3. 配置：`~/.config/gpterm/integrations.json` 保存启用状态（不写原版 `config.conf`）；
   设置页动态「集成」分组提供开关、状态、版本与下载进度。
4. 不可关闭的 herdr 标签：`TabState` 增加插件归属；拦截全部关闭/拖出/退出路径；
   dtk-gpui `TabItem` 增加 per-tab `closable`。
5. 子进程退出处理：退避重启、停止态、按 Enter/菜单重启。
6. 文档、版本号三处同步、打包检查。

## 不做（Out of scope）

- 任何动态加载机制：`.so`、`dlopen`/`dlclose`、C ABI 或 Rust ABI、插件清单、
  插件下载/更新/发布资产（A 方案下全部不需要）。
- 原生 herdr dashboard / pane 内容镜像（依赖内部私有协议，版本一变即碎）。
- 接管或修改 herdr 自身的插件系统。
- Windows/macOS 支持（gpterm 当前平台范围为 Linux/X11）。
- 修改原版 `config.conf` 或 `~/.config/deepin/deepin-terminal/` 下的任何原版配置。

## 澄清问题与答复

1. **目标用户与使用场景？**
   在 gpterm 里运行 AI coding agent 的用户（herdr 工作区管理器的使用者）。
   场景：每天都在 gpterm 中工作，希望终端一开就有 herdr 可用；
   集成随 gpterm 一起安装，不需要单独的插件市场/下载步骤。

2. **必须达成的验收条件是什么（尽量给可执行命令）？**
   - `cargo build --offline --locked`、`cargo test --offline --locked` 全绿；
   - `scripts/check.sh` 通过；
   - `cargo test --offline --locked -p gpterm-herdr-plugin`：herdr 探测顺序、
     下载 URL 选择、标题格式化、退避策略等纯逻辑单测；
   - 手工 E2E（记录在 HANDOFF，需真实桌面）：
     设置中开启 → herdr 标签出现（herdr 已装则直接运行；未装则下载后运行）→
     逐一验证关闭钮/右键/Ctrl+W/关闭其他标签页/拖出/进程退出均不能关掉它 →
     关闭开关 → 标签消失；重启后状态保持。
   - 集成关闭时，行为与此前基线完全一致（既有测试不回退）。

3. **硬约束：技术栈/兼容性/性能/安全/权限？**
   - Rust 2024 + GPUI Kit + dtk-gpui；插件 crate 不得链接 gpui/dtk-gpui，
     通过宿主 trait 与 gpterm 解耦；
   - 不新增需要联网拉取的 crate：`sha2` 已在 lockfile，HTTP 走系统
     `curl`/`wget` 子进程；
   - 安全：herdr 下载源限定 herdr 上游 GitHub 域、仅 HTTPS、SHA-256 校验、
     属主/权限检查、默认关闭；代码在主进程内以用户权限运行（UI 明示）；
   - 兼容：不写原版配置文件；状态放 `~/.config/gpterm/integrations.json`；
   - 性能：herdr 下载异步，不阻塞 UI；集成失败不阻塞 gpterm 启动。

4. **与现有功能或其他计划有何冲突、依赖与迁移要求？**
   - 需修改 sibling 仓库 dtk-gpui（`TabItem::closable`），按项目约定在 dtk-gpui 内补齐；
   - 启用集成后「最后一个普通标签关闭」不再自动关窗（herdr 标签常驻），
     这是启用时的显式行为差异，需写入文档；关闭集成时无差异；
   - 旧接力计划（M1–M9）已归档；作废的 .so 插件宿主变更包归档到
     `.relay/archive/2026-12-09-plugin-host-herdr/`；用户数据无迁移；
   - 依赖 herdr 二进制（外部，集成负责探测/下载）。

5. **失败与回滚策略是什么？哪些明确不做（Out of scope）？**
   - 失败一律不阻塞 gpterm：herdr 下载失败只影响集成标签（显示安装指引），
     启动照常；集成内部错误记录在日志与设置页状态文本；
   - 回滚：关闭开关即关闭标签，重启后不启用；删除 integrations.json 即回到默认关闭；
     无数据库/配置迁移，回滚零成本；
   - 明确不做见上节「不做」。

## 验收概览

- 自动：`cargo build --offline --locked`；`cargo test --offline --locked`；
  `scripts/check.sh`；`cargo test -p gpterm-herdr-plugin`。
- 手工（需桌面）：设置开关全流程、不可关闭标签全路径、herdr TUI 交互
  （alternate screen、鼠标、truecolor、修饰键、窗口缩放）、关闭与重启行为。

## 风险与未决

- **herdr TUI 在 gpterm 终端中的兼容性**（M0 spike 首先验证；若 keys/mouse 有缺口，
  按约定补 dtk-gpui/gpui-kit）。
- herdr 上游发布资产的命名/平台矩阵以实现时探测为准。
- 镜像列表的可用性随时间变化，需在加固阶段复核。
