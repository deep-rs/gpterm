# 变更提案：gpterm .so 插件宿主 + herdr 集成插件

> 阶段：clarify（门1 审核材料）。答完「澄清问题与答复」后由负责人
> `/relay approve proposal` 过门1；未过门1 不进入设计/实施。
> 修订 2026-12-09：负责人确认插件源码放本仓库（编译为动态库）、herdr 检测下载纳入本期；
> 跨 .so 边界确定为 C ABI（Rust 无稳定 ABI），以安全封装层隐藏 FFI。

## 目标

在 gpterm 中建立一套可独立分发的 .so 插件宿主：C ABI v1、内置白名单注册表、
从 GitHub Releases 下载并用 SHA-256 校验、设置页开关、插件标签不可关闭；
herdr 集成插件作为本仓库的 workspace 成员（cdylib）独立发布，启用后终端启动即挂载，
由插件检测/下载 herdr，并在一个独立标签中运行 herdr TUI。

## 背景与现状

- gpterm 目前**没有**任何动态插件机制。`src/plugins.rs` 是原版 6.5.22 右侧面板
  （远程管理/自定义命令/编码）的纯逻辑，与动态加载无关。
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
  不是 .so；且没有公开的 UI 嵌入接口（socket API 只有 `client.window_title.*`，
  终端 attach 走内部私有二进制协议）。
- 仓库 remote：`github.com/the-sublime/gpterm`（插件 Release 与下载源同仓库）。
- 本机依赖环境：`libloading 0.8.9`、`sha2` 已在 `Cargo.lock`（GPU 栈传递依赖），
  registry 缓存齐全；系统有 `curl`/`wget`；离线 `--locked` 构建可加这两个直接依赖。

## 范围（In scope）

1. 新增 workspace 成员 `crates/plugin-abi`：`#[repr(C)]` ABI v1 定义、常量、
   版本/结构尺寸校验函数，以及**安全封装层**（`Host` 句柄、`declare_plugin!` 宏），
   插件业务代码不手写 `unsafe`/`extern "C"`（纯 Rust、无第三方依赖、带单测）。
2. 新增测试 fixture cdylib `crates/plugin-fixture` 与宿主 loader
   （`dlopen`/`dlsym`/ABI 校验/失败不崩溃），集成测试真实 dlopen。
3. 宿主插件管理器 `src/extension/`：内置白名单注册表、发布清单解析、
   curl/wget 下载（镜像竞速）、SHA-256 校验、原子安装、状态文件、生命周期状态机。
4. 设置对话框新增动态「插件」分组：启用开关、版本/状态/错误、安装/更新/移除。
5. 不可关闭的插件标签：`TabState` 增加插件归属；拦截全部关闭/拖出/退出路径；
   dtk-gpui `TabItem` 增加 per-tab `closable`。
6. 本仓库新增 workspace 成员 `crates/herdr-plugin`（cdylib，不链接 gpui）：
   探测/下载 herdr、创建不可关闭标签、运行 herdr TUI、退出退避重启、标题状态；
   以独立 tag（`herdr-plugin-v*`）发布清单与双架构 `.so` 资产。
7. 文档、版本号三处同步、打包检查。

## 不做（Out of scope）

- 原生 herdr dashboard / pane 内容镜像（依赖内部私有协议，版本一变即碎）。
- 运行时 `dlclose`/插件热替换（禁用只停止并关标签，映射保留到进程退出）。
- Rust ABI 动态边界（`extern "Rust"`/`dylib` crate type）：无稳定 ABI，跨版本必 UB；
  也不引入 `abi_stable`（仍是 FFI 包装，且不在离线缓存）。
- 清单签名（minisign/ed25519，留待 v2）；自动静默更新。
- Windows/macOS 支持（gpterm 当前平台范围为 Linux/X11）。
- 接管或修改 herdr 自身的插件系统。
- 修改原版 `config.conf` 或 `~/.config/deepin/deepin-terminal/` 下的任何原版配置。

## 澄清问题与答复

1. **目标用户与使用场景？**
   在 gpterm 里运行 AI coding agent 的用户（herdr 工作区管理器的使用者）。
   场景：每天都在 gpterm 中工作，终端一开就有 herdr 可用；
   herdr 集成的更新不依赖 gpterm 发版。

2. **必须达成的验收条件是什么（尽量给可执行命令）？**
   - `cargo build --offline --locked`、`cargo test --offline --locked` 全绿；
   - `scripts/check.sh` 通过���含 fixture cdylib 的 dlopen 集成测试）；
   - 下载器单测覆盖：合法清单、坏 SHA-256、非白名单 URL、未知目标三元组、
     镜像失败回退、断网错误（本地 shim 模拟 curl，不依赖外网）；
   - `cargo test --offline --locked -p gpterm-herdr-plugin` 通过（herdr 探测/下载逻辑）；
   - 手工 E2E（记录在 HANDOFF，需真实网络与桌面）：
     设置中勾选 → `.so` 落到用户目录且哈希一致 → herdr 标签出现 →
     逐一验证关闭钮/右键/Ctrl+W/关闭其他标签页/拖出/进程退出均不能关掉它 →
     取消勾选 → 标签消失 → 重启后不再加载。
   - 插件关闭时，行为与此前基线完全一致（既有测试不回退）。

3. **硬约束：技术栈/兼容性/性能/安全/权限？**
   - Rust 2024 + GPUI Kit + dtk-gpui；**跨 .so 边界只用 C ABI**（`#[repr(C)]`、
     整数句柄、`(ptr,len)` UTF-8），不跨边界分配/释放内存；Rust ABI 边界禁止；
   - 插件不链接 gpui/dtk-gpui；vtable 服务只在主线程调用；`dlclose` 禁止；
   - 不新增需要联网拉取的 crate：`libloading`/`sha2` 已在 lockfile，HTTP 走系统
     `curl`/`wget` 子进程；
   - 安全：只用内置白名单仓库、仅 HTTPS 且限定 GitHub 域、SHA-256 校验、
     属主/权限/路径检查、默认关闭、不静默更新；插件以用户权限运行，无沙箱
     （UI 必须明确告知）；
   - 兼容：不写原版配置文件；插件状态放 `~/.config/gpterm/plugins.json`，
     `.so` 放 `~/.local/share/gpterm/plugins/`；
   - 性能：插件下载异步，不阻塞 UI；启动时加载失败不阻塞 gpterm。

4. **与现有功能或其他计划有何冲突、依赖与迁移要求？**
   - 需修改 sibling 仓库 dtk-gpui（`TabItem::closable`），按项目约定在 dtk-gpui 内补齐；
   - 启用插件后「最后一个普通标签关闭」不再自动关窗（herdr 标签常驻），
     这是插件启用时的显式行为差异，需写入文档；插件关闭时无差异；
   - 旧接力计划（M1–M9）已全部完成并归档到 `.relay/archive/2026-12-09-plan`，
     无代码迁移；用户数据无迁移（新目录、新文件）；
   - 插件源码在本仓库，与主程序共享 Cargo.lock/工具链，但作为独立包编译，
     不进入 gpterm 的依赖图（运行时 dlopen）；依赖 herdr 二进制（外部，插件负责下载）。

5. **失败与回滚策略是什么？哪些明确不做（Out of scope）？**
   - 失败一律不阻塞 gpterm：下载/校验/加载失败只记录 `last_error` 并在设置页显示，
     下次启动重试；插件 panic 在插件内部 `catch_unwind`，宿主不崩；
   - 回滚：取消勾选即停止插件并关闭其标签，重启后不再加载；删除插件目录即彻底清除；
     gpterm 核心无数据库/配置迁移，回滚零成本；
   - 明确不做见上节「不做」。

## 验收概览

- 自动：`cargo build --offline --locked`；`cargo test --offline --locked`；
  `scripts/check.sh`（ABI 单测、loader fixture dlopen、清单/校验/状态机单测、
  herdr 插件探测/下载单测）。
- 手工（需桌面 + 网络）：设置开关全流程、不可关闭标签全路径、herdr TUI 交互
  （alternate screen、鼠标、truecolor、修饰键、窗口缩放）、禁用与重启行为。

## 风险与未决

- **herdr TUI 在 gpterm 终端中的兼容性**（M0 spike 首先验证；若 keys/mouse 有缺口，
  按约定补 dtk-gpui/gpui-kit）。
- aarch64 发布产物的 CI 交叉构建可用性。
- 镜像列表的可用性随时间变化，需在加固阶段复核。
- herdr 下载源的发布资产命名以 herdr 上游实际发布为准（插件实现时探测）。
