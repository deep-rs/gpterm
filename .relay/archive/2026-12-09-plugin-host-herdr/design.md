# 技术设计：gpterm .so 插件宿主 + herdr 集成插件

> 阶段：design（门1 通过后）。设计定稿、任务账本建好并通过 lint 后，
> 由负责人 `/relay approve plan` 过门2；过门2 前禁止无人值守实施。
> 修订 2026-12-09：插件源码入本仓库；herdr 检测/下载纳入 v1；C ABI 结论。

## 已确认决策

| # | 决策 | 结论 |
|---|------|------|
| D1 | herdr 标签内容 | 终端承载 herdr TUI（`herdr` 客户端，连接常驻 server） |
| D2 | herdr 二进制 | 插件探测已有安装；缺失时由插件自动下载（本期 v1，原「可选」升级） |
| D3 | 标签位置 | 追加在 CLI 标签之后，不抢焦点 |
| D4 | 多窗口 | v1 只在主普通窗口创建；雷神窗不放 |
| D5 | 禁用语义 | 不 `dlclose`；停止插件、关闭其标签，重启后不加载 |
| D6 | 更新策略 | 手动确认，运行中的 .so 不热替换（下载新版本，重启生效） |
| D7 | 插件目录 | `~/.local/share/gpterm/plugins/`，状态在 `~/.config/gpterm/plugins.json` |
| D8 | herdr TUI 退出 | 退避自动重启；连续失败后停在「已停止」，可手动重启 |
| D9 | 插件仓库 | 本仓库 workspace 成员（`crates/herdr-plugin`），以独立 tag 发布资产 |
| D10 | 动态边界 | 必须 C ABI（Rust 无稳定 ABI）；用安全封装层把 FFI 挡在业务代码之外 |
| D11 | 下载源 | `github.com/the-sublime/gpterm`（仓库 remote 实证） |

## 为什么不能用 Rust ABI（D10 的依据）

Rust 没有稳定 ABI：`extern "Rust"` 的符号修饰、类型布局、泛型单态化、vtable
都随 rustc 版本与编译参数变化。插件从 Release 下载，CI 的 rustc 与用户机器上
gpterm 的 rustc 必然可能不同：轻则符号缺失，重则布局错位导致静默 UB。
即使编译器相同，宿主与插件各自静态链接一份 std/alloc，跨边界传 `String`/`Vec`
会出现「A 分配、B 释放」→ UB。

因此二进制边界固定为 C ABI；**开发者体验**通过共享 crate 解决：

- `crates/plugin-abi` 暴露安全的 `Host` 句柄（封装全部 `unsafe`）；
- `declare_plugin!` 宏生成 `extern "C"` 导出、ABI 头与 panic 边界；
- 插件业务代码只写普通 Rust：`fn start(host: &Host) -> Result<()>`。

`abi_stable` 不采用：本质仍是 FFI 包装，且不在离线依赖缓存中。

## 架构总览

```
┌──────────────────────────── gpterm 进程 ────────────────────────────┐
│  gpterm core (gpui/dtk-gpui)                                        │
│    MainWindow / TabState { plugin: Option<PluginTab> }              │
│    SettingsDialog ── 「插件」动态分组                                  │
│                                                                     │
│  src/extension/  (PluginHost, gpui Global 同 QuakeState)            │
│    registry.rs  内置白名单（assets/plugins.json → the-sublime/gpterm） │
│    updater.rs   清单解析 + curl/wget 镜像竞速 + sha256 + 原子安装       │
│    loader.rs    dlopen/dlsym + ABI 校验 + 生命周期                     │
│    host_api.rs  GptermHostV1 服务实现（标签/设置/主线程派发）             │
│    state.rs     plugins.json 读写                                     │
│         │ C ABI vtable（安全封装：Host 句柄 + declare_plugin!）          │
│         ▼                                                           │
│  libgpterm_herdr.so（用户目录，GitHub 下载）                            │
│    crates/herdr-plugin（本仓库 workspace 成员，不链接 gpui）：           │
│    探测/下载 herdr、建不可关闭标签、退出重启、标题状态                     │
└─────────────────────────────────────────────────────────────────────┘
                          │ PTY 运行 herdr TUI
                          ▼
              herdr server（常驻）── workspace/tab/pane/agent
```

## 数据与接口

### ABI v1（`crates/plugin-abi`）

- 只传 `#[repr(C)]` POD、整数句柄（标签句柄 = 终端 pane id，稳定且不因标签重排失效）、
  `(*const u8, usize)` UTF-8。
- 每个结构带 `abi_version` 与 `struct_size`；新字段只允许追加到尾部。
- 入口符号：`gpterm_plugin_entry_v1() -> *const GptermPluginV1`。
- 字符串与数组由调用方在调用期间保持不变；宿主复制后才持有；插件绝不释放宿主内存。

```rust
pub const GPTERM_PLUGIN_ABI_V1: u32 = 1;

#[repr(C)]
pub struct GptermHostV1 {
    pub abi_version: u32,
    pub struct_size: u32,
    pub host: *mut c_void,
    // 日志
    pub log: Option<extern "C" fn(*mut c_void, i32, *const u8, usize)>,
    // 标签服务
    pub tab_create_terminal: Option<extern "C" fn(*mut c_void, *const GptermTerminalSpec) -> u64>,
    pub tab_set_title: Option<extern "C" fn(*mut c_void, u64, *const u8, usize)>,
    pub tab_activate: Option<extern "C" fn(*mut c_void, u64)>,
    pub tab_restart: Option<extern "C" fn(*mut c_void, u64)>,
    pub tab_close: Option<extern "C" fn(*mut c_void, u64)>,
    // 插件私有设置（宿主持久化，自动加 "<id>." 前缀）
    pub settings_get: Option<extern "C" fn(*mut c_void, *const u8, usize, *mut u8, usize) -> i64>,
    pub settings_set: Option<extern "C" fn(*mut c_void, *const u8, usize, *const u8, usize)>,
    // 工作线程回主线程
    pub post_to_main: Option<extern "C" fn(*mut c_void, extern "C" fn(*mut c_void), *mut c_void)>,
    // 打开浏览器（安装指引）
    pub open_url: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
}

#[repr(C)]
pub struct GptermTerminalSpec {
    pub struct_size: u32,
    pub flags: u32,              // UNCLOSABLE=1 | RESTART_ON_EXIT=2
    pub title: *const u8,   pub title_len: usize,
    pub cwd: *const u8,     pub cwd_len: usize,       // 可为空
    pub argv: *const *const u8, pub argv_lens: *const usize, pub argc: usize,
    pub env: *const *const u8,  pub env_lens: *const usize,  pub env_count: usize,
}

#[repr(C)]
pub struct GptermEventV1 {
    pub kind: u32,   // TAB_EXITED=1 | SETTINGS_CHANGED=2
    pub tab: u64,
    pub code: i32,
    pub payload: *const u8,
    pub payload_len: usize,
}

#[repr(C)]
pub struct GptermPluginV1 {
    pub abi_version: u32,
    pub struct_size: u32,
    pub id: *const u8,      pub id_len: usize,
    pub name: *const u8,    pub name_len: usize,
    pub version: *const u8, pub version_len: usize,
    pub start: Option<extern "C" fn(*const GptermHostV1) -> i32>,
    pub stop: Option<extern "C" fn()>,
    pub on_event: Option<extern "C" fn(*const GptermEventV1)>,
}
```

插件侧写法（FFI 全部由宏与封装生成）：

```rust
gpterm_plugin_abi::declare_plugin! {
    id: "herdr-integration",
    name: "Herdr 集成",
    version: env!("CARGO_PKG_VERSION"),
    fn start(host: &Host) -> Result<()> {
        // 普通 Rust；host.tab_create_terminal(spec)? 等安全方法
        herdr::start(host)
    }
    fn stop() { herdr::stop(); }
    fn on_event(event: &Event) { herdr::on_event(event); }
}
```

### 目录与文件

```
~/.local/share/gpterm/plugins/
  .lock                                   # flock，防并发安装
  herdr-integration/0.2.0/plugin.json      # 发布清单副本
  herdr-integration/0.2.0/libgpterm_herdr.so
~/.config/gpterm/plugins.json              # 开关/已装版本/last_error/插件设置
```

`plugins.json`：

```json
{"schema":1,"plugins":{"herdr-integration":{
  "enabled":true,"installed_version":"0.2.0",
  "so_path":"/home/u/.local/share/gpterm/plugins/herdr-integration/0.2.0/libgpterm_herdr.so",
  "sha256":"…","last_error":null,
  "settings":{"restart_on_exit":"true","show_agent_status":"true"}}}}
```

不写原版 `config.conf`，不改 `~/.config/deepin/deepin-terminal/`。

### 内置注册表（`assets/plugins.json`，include_str!）

```json
[{"id":"herdr-integration","name":"Herdr 集成",
  "description":"在独立标签中运行 herdr 工作区管理器",
  "repo":"the-sublime/gpterm"}]
```

### 发布清单（本仓库 Release 资产 `plugin-manifest.json`）

标签命名 `herdr-plugin-v<version>`；清单由 CI 从实际产物生成：

```json
{"schema":1,"id":"herdr-integration","version":"0.2.0","abi":1,"min_gpterm":"0.1.0",
 "artifacts":{"x86_64-unknown-linux-gnu":{
   "url":"https://github.com/the-sublime/gpterm/releases/download/herdr-plugin-v0.2.0/libgpterm_herdr.so",
   "sha256":"…","size":123456},
  "aarch64-unknown-linux-gnu":{"...":"..."}}}
```

发现新版本：GitHub Releases API 列出 releases，过滤 `herdr-plugin-v` 前缀取最新
（带 ETag 与 6h 节流，避免匿名 API 60/h 限额）；清单与 `.so` 下载均可镜像竞速。

## 模块拆解（文件级）

| 归属任务 | 文件 | 内容 |
|---|---|---|
| T3 | `Cargo.toml`（workspace）、`crates/plugin-abi/{Cargo.toml,src/lib.rs}` | ABI 常量/结构/校验函数 + 安全 `Host` 句柄 + `declare_plugin!` 宏 + 单测 |
| T4 | `crates/plugin-fixture/{Cargo.toml,src/lib.rs}`、`src/extension/loader.rs` | fixture cdylib；`dlopen(RTLD_NOW|RTLD_LOCAL)`、`dlsym`、ABI 校验、错误不崩溃 |
| T5 | `scripts/check.sh`、`tests/plugin_loader.rs` | fixture 构建 + 集成测试（用 `target/*/libgpterm_plugin_fixture.so`） |
| T6 | `src/extension/registry.rs`、`assets/plugins.json` | 白名单 |
| T7 | `src/extension/updater.rs`（清单部分） | 解析、目标三元组、URL 白名单、版本比较 |
| T8 | `src/extension/updater.rs`（下载部分） | `HttpFetcher`：curl/wget 子进程、镜像竞速、超时/重试；shim 可测 |
| T9 | `src/extension/updater.rs`（安装部分）、`src/extension/state.rs` | 临时目录→sha256→fsync→rename；plugins.json 原子读写 |
| T10 | `src/app.rs`（TabState/关闭路径） | `PluginTab` 归属 + 全部守卫 |
| T11 | `../dtk-gpui/widgets/src/tabbar.rs` | `TabItem::closable`（sibling 仓库，独立提交） |
| T12 | `src/app.rs`（handle_child_exit） | 退避重启/停止态/Enter 重启 |
| T13 | `src/extension/mod.rs`、`src/extension/host_api.rs` | PluginHost 状态机 + host_api 接线 |
| T14 | `src/settings_ui.rs` | 动态插件分组布局 |
| T15 | `src/app.rs`（设置渲染）、`src/i18n.rs` | 插件分组 UI、开关、状态、进度 |
| T16 | `Cargo.toml`（workspace）、`crates/herdr-plugin/{Cargo.toml,src/*}` | cdylib 骨架、只依赖 plugin-abi、本地 `target/debug` 加载路径 |
| T17 | `crates/herdr-plugin/` | MVP：探测 herdr、建不可关闭标签、运行 TUI、退出重启、标题 |
| T18 | `crates/herdr-plugin/` | herdr 检测/自动下载（镜像竞速、sha256、原子安装、指引兜底） |
| T19 | `crates/herdr-plugin/` | 状态轮询更新标题（agent 数/blocked 摘要） |
| T20 | `.github/workflows/`（本仓库） | `herdr-plugin-v*` tag → 双架构构建 → 清单 → Release 资产 |
| T21 | 本仓库 + 插件 | 端到端验收 |
| T22 | `src/extension/*` | 加固：ETag 节流、镜像列表、错误 UI、日志 |
| T23 | `README.md`、`docs/plugin-host.md`、`Cargo.toml`、`debian/changelog`、`src/app.rs`（关于） | 文档 + 版本三处同步 |

## 状态机与错误处理

```
Disabled ──勾选──▶ Downloading ──成功──▶ Loading(dlopen+校验+start) ──▶ Enabled
                       │失败                    │失败
                       ▼                        ▼
                   Failed(err) ◀────────────────┘   （enabled 保持，下次启动重试）
Enabled ──取消勾选──▶ Stopping(stop+关插件标签) ──▶ DisabledPendingExit（映射保留）
Enabled ──发现新版本─▶ UpdateAvailable ──用户确认──▶ 下载 ──▶ InstalledPendingRestart
```

错误处理：
- `dlopen` 失败 → 记录 `dlerror` 文本，禁用本次加载，不建标签；
- ABI 不匹配 → 提示「升级 gpterm/插件」，不加载；
- 插件 `start` 返回非 0 → 关闭它在此期间创建的标签，记录错误；
- 插件 panic → `declare_plugin!` 生成的边界内 `catch_unwind`（`extern "C"` 边界
  unwind 会 abort），宿主不崩；
- 下载/校验失败 → 清理临时文件，错误上屏；
- herdr 缺失且下载失败 → 标签显示安装指引，不做无限重启；
- herdr server 协议不匹配 → herdr TUI 自行处理，插件标题显示 `herdr status` 摘要。

## 不可关闭标签

- `TabState { title, root, plugin: Option<PluginTab> }`；
- 拦截：标签栏关闭钮、右键「关闭标签页」（置灰）、`request_close_tab`、
  `close_tab`（防御）、`close_other_tabs`（跳过）、`detach_tab`（拒绝拖出）、
  `handle_child_exit`（不走 CloseTab/CloseWindow）；
- dtk-gpui：`TabItem::closable`（默认 true），`tab_close_visible` 按标签判断；
- 窗口关闭允许；标签随窗口消失，下次启动重建；
- 启用插件后关闭最后一个普通标签不会自动关窗（herdr 标签仍在），文档注明；
- 已退出终端上的按键：对 `RESTART_ON_EXIT` 标签改为重启而不是关标签。

## 测试矩阵

| 层 | 用例 | 命令 |
|---|---|---|
| ABI | 版本/struct_size/字符串长度边界、封装层 | `cargo test --offline --locked -p gpterm-plugin-abi` |
| loader | fixture dlopen、缺符号、ABI 不符、重复加载 | `cargo test --offline --locked --test plugin_loader` |
| 清单 | 合法/缺字段/未知目标/非白名单 URL/版本比较 | `cargo test --offline --locked extension::updater` |
| 下载 | curl shim 成功/失败/镜像回退/超时 | 同上 |
| 安装 | 坏哈希/半文件/原子性/状态往返 | 同上 |
| 状态机 | 启用/禁用/更新/加载失败 | `cargo test --offline --locked extension::` |
| 标签守卫 | 不可关闭标签各路径（纯逻辑） | `cargo test --offline --locked` |
| 插件逻辑 | herdr 探测/下载 URL 选择/标题格式化 | `cargo test --offline --locked -p gpterm-herdr-plugin` |
| E2E | 设置开关→下载→加载→标签；关闭全路径；禁用重启 | 手工，证据进 HANDOFF |

## 实施波次（依赖/并行）

1. **波次 1（串行前置）**：T1 spike → T2（如需修缺口）。
2. **波次 2（可并行）**：T3（ABI crate）与 T6（注册表）。
3. **波次 3（两条独立链）**：T4 → T5（fixture/loader/门禁）；
   T7 → T8 → T9（同文件 `updater.rs`，串行）。
4. **波次 4（app.rs 串行 + 并行旁支）**：T10 → T12（`app.rs`）；
   T11（dtk-gpui，独立）；T13（依赖 T9/T10/T12）→ T14 → T15（设置 UI）。
5. **波次 5（herdr 插件）**：T16 → T17 → T18；T19（依赖 T17）→ T20（发布工作流）。
6. **波次 6（收尾）**：T21 E2E → T22 加固 → T23 文档/版本。

文件域冲突：T7/T8/T9 都改 `updater.rs`，必须串行（depends 链）；
T10/T12/T15/T23 都改 `app.rs`，经 depends 链传递串行；T3/T4/T16 改 workspace
`Cargo.toml`，按波次串行；`crates/herdr-plugin/` 下 T17/T18/T19 由 depends 串行。

## 已知限制

- 主窗口关闭后 herdr 标签消失（本进程不再重建）；第二个实例转发的窗口不含 herdr 标签。
- 插件无沙箱，以用户权限运行（UI 明示）。
- 清单签名未做；真实性依赖 GitHub TLS + 白名单仓库。
- Rust ABI 不可用：业务代码无 FFI，但边界仍是 C ABI（见 D10）。
- herdr TUI 的兼容性依赖 M0 spike 结论。
- 更新需重启生效。
