# 技术设计：gpterm 内建 herdr 集成（静态链接 + 配置开关）

> 阶段：design（门1 通过后）。设计定稿、任务账本建好并通过 lint 后，
> 由负责人 `/relay approve plan` 过门2；过门2 前禁止无人值守实施。
> 修订 2026-12-09（A 方案定稿）：静态链接、无 ABI、无动态加载、无插件下载器。

## 已确认决策

| # | 决策 | 结论 |
|---|------|------|
| D1 | herdr 标签内容 | 终端承载 herdr TUI（`herdr` 客户端，连接常驻 server） |
| D2 | herdr 二进制 | 探测已有安装；缺失时自动下载（镜像竞速、sha256、原子安装） |
| D3 | 标签位置 | 追加在 CLI 标签之后，不抢焦点 |
| D4 | 多窗口 | v1 只在主普通窗口创建；雷神窗不放 |
| D5 | 分发方式 | **静态链接**：`crates/herdr-plugin` 普通库成员，随 gpterm 一起发布，无 .so/无 ABI/无独立下载 |
| D6 | 启停语义 | 配置开关决定启动时是否初始化；运行中切换即时生效（建/关标签），无需重启 |
| D7 | 状态目录 | `~/.config/gpterm/integrations.json`（不写原版配置） |
| D8 | herdr TUI 退出 | 退避自动重启；连续失败后停在「已停止」，可手动重启 |
| D9 | 解耦方式 | 插件 crate 不链接 gpui；gpterm 实现插件 crate 定义的宿主 trait（静态分发，无 vtable 跨库问题） |
| D10 | herdr 下载源 | herdr 上游 GitHub Releases（`herdrdev/herdr`），资产名形如 `herdr-linux-x86_64`；镜像前缀沿用 `https://ghfast.top/`、`https://gh-proxy.com/` |

## 为什么是静态链接（历史结论，防止重开）

需求先后经历「.so 独立拉取」→「.so 入本仓库」→「一起发布、配置开启」。在最后一种形态下，
动态加载已无任何收益：Rust 没有稳定 ABI（跨版本必 UB、跨 .so 传 `String`/`Vec` 分配器错配），
C ABI 又只是把同样的边界换成手写契约。静态链接让边界退化为普通 Rust 函数调用：
零 ABI、零 unsafe、零下载器、零发布资产。若将来确实需要独立更新，再回到 C ABI 方案
（见归档的 `plugin-host-herdr` 变更包）。

## 架构总览

```
┌──────────────────────────── gpterm 进程 ────────────────────────────┐
│  gpterm core (gpui/dtk-gpui)                                        │
│    MainWindow / TabState { plugin: Option<PluginTab> }              │
│    SettingsDialog ── 「集成」动态分组                                  │
│    app::HerdrHost ── 实现 herdr_plugin::Host（建标签/标题/重启/关闭）    │
│                                                                     │
│  crates/herdr-plugin（静态链接的普通库，不链接 gpui）                  │
│    discovery.rs  herdr 探测与版本解析                                  │
│    download.rs   上游资产选择、镜像竞速、sha256、原子安装                 │
│    runtime.rs    启动编排、退避重启、标题状态                            │
│    host.rs       宿主 trait 定义                                      │
└─────────────────────────────────────────────────────────────────────┘
                          │ PTY 运行 herdr TUI
                          ▼
              herdr server（常驻）── workspace/tab/pane/agent
```

## 数据与接口

### 宿主 trait（`crates/herdr-plugin/src/host.rs`）

```rust
pub type TabId = u64; // = 终端 pane id，稳定且不因标签重排失效

#[derive(Clone, Debug, Default)]
pub struct TerminalSpec {
    pub title: String,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub unclosable: bool,
    pub restart_on_exit: bool,
}

pub trait Host {
    fn create_tab(&self, spec: TerminalSpec) -> Option<TabId>;
    fn set_tab_title(&self, tab: TabId, title: &str);
    fn restart_tab(&self, tab: TabId);
    fn close_tab(&self, tab: TabId);
    /// 工作线程回主线程（gpterm 侧用 gpui 的前台执行器实现）。
    fn post(&self, f: Box<dyn FnOnce() + Send>);
    fn log(&self, level: log::Level, msg: &str);
}

pub struct Integration; // start/stop/on_tab_exited
impl Integration {
    pub fn start(host: &dyn Host) -> Self;
    pub fn stop(self, host: &dyn Host);
    pub fn on_tab_exited(&mut self, host: &dyn Host, tab: TabId, code: Option<i32>);
}
```

所有调用都在主线程；下载在工作线程，完成后 `post` 回主线程。

### 配置（`~/.config/gpterm/integrations.json`，原子写）

```json
{"schema":1,"herdr":{
  "enabled":false,
  "restart_on_exit":"true",
  "show_agent_status":"true"}}
```

默认全部关闭（`enabled:false`）。读取失败/损坏 → 用默认值并在日志记录，不回写。
不触碰 `~/.config/deepin/deepin-terminal/`。

### herdr 探测与下载

- 探测顺序：`PATH`（`which herdr`）→ `~/.local/bin/herdr` → `/usr/bin/herdr`；
  `herdr --version` 解析 `herdr X.Y.Z`（后台线程，超时 3s）。
- 下载：`https://api.github.com/repos/herdrdev/herdr/releases/latest` 取资产
  （`herdr-linux-<arch>`），URL 必须属于 GitHub/镜像白名单；
  候选顺序：直连 + 镜像前缀（`ghfast.top`、`gh-proxy.com`），先完成者胜；
  校验 GitHub API 返回的 `digest`（若有）或资产重定向后的 sha256；
  下载到 `~/.local/share/gpterm/downloads/` 临时文件 → 校验 → `rename` 到
  `~/.local/bin/herdr`（失败则保留临时文件并报错，不覆盖可用二进制）。
- 失败兜底：标签内显示安装指引（`herdr.dev` 文档 + 手动命令），并提供「重试」入口。

## 模块拆解（文件级）

| 归属任务 | 文件 | 内容 |
|---|---|---|
| T3 | `Cargo.toml`（workspace）、`crates/herdr-plugin/{Cargo.toml,src/lib.rs,src/host.rs,src/runtime.rs}` | 库成员骨架、宿主 trait、启动/停止/退出编排、标题与退避策略 + 单测 |
| T4 | `crates/herdr-plugin/src/{discovery.rs,download.rs}` | 探测顺序、版本解析、上游资产选择、镜像竞速、sha256、原子安装 + 单测 |
| T5 | `src/app.rs`（TabState/关闭路径） | `PluginTab` 归属 + 全部守卫 |
| T6 | `../dtk-gpui/widgets/src/tabbar.rs` | `TabItem::closable`（sibling 仓库，独立提交） |
| T7 | `src/app.rs`（handle_child_exit） | 退避重启/停止态/Enter 重启 |
| T8 | `src/app.rs`、`src/integration.rs`、`src/config.rs` | `integrations.json` 读写、`HerdrHost` trait 实现、启动接线、开关即时生效 |
| T9 | `src/settings_ui.rs` | 动态「集成」分组布局 |
| T10 | `src/app.rs`（设置渲染）、`src/i18n.rs` | 集成分组 UI、开关、状态、版本、下载进度 |
| T11 | `src/app.rs`、`crates/herdr-plugin/` | herdr 标签运行时编排：启动 TUI、状态轮询标题、重启 |
| T12 | — | 端到端验收（证据进 HANDOFF） |
| T13 | `src/integration.rs`、`crates/herdr-plugin/` | 加固：ETag 节流、镜像列表复核、错误 UI、日志 |
| T14 | `README.md`、`docs/herdr-integration.md`、`Cargo.toml`、`debian/changelog`、`src/app.rs`（关于） | 文档 + 版本三处同步 |

## 状态机与错误处理

```
未启用 ──开关开──▶ 探测 herdr ──有──▶ 创建不可关闭标签（运行 TUI）
                     │无
                     ▼
                  后台下载 ──成功──▶ 创建标签
                     │失败
                     ▼
                  标签显示安装指引 + 重试（不无限重试）
已启用 ──开关关──▶ 停止集成、关闭 herdr 标签（无需重启）
TUI 退出 ──▶ 退避重启（1s/2s/5s，连续 5 次失败）──▶ 停止态（标题标记，可手动重启）
```

错误处理：
- herdr 下载失败 → 只影响集成标签，gpterm 正常使用；
- 标签创建失败（窗口已关）→ 记录日志，集成保持启用，下次窗口出现时重试；
- TUI 退出非 0 → 按退避重启；连续失败上限后停止；
- 配置损坏 → 默认关闭 + 日志，不覆盖用户文件。

## 不可关闭标签

- `TabState { title, root, plugin: Option<PluginTab> }`；
- 拦截：标签栏关闭钮、右键「关闭标签页」（置灰）、`request_close_tab`、
  `close_tab`（防御）、`close_other_tabs`（跳过）、`detach_tab`（拒绝拖出）、
  `handle_child_exit`（不走 CloseTab/CloseWindow）；
- dtk-gpui：`TabItem::closable`（默认 true），`tab_close_visible` 按标签判断；
- 窗口关闭允许；标签随窗口消失，下次启动重建；
- 启用集成后关闭最后一个普通标签不会自动关窗（herdr 标签仍在），文档注明；
- 已退出终端上的按键：对 `restart_on_exit` 标签改为重启而不是关标签。

## 测试矩阵

| 层 | 用例 | 命令 |
|---|---|---|
| 插件逻辑 | 探测顺序、版本解析、资产选择、镜像顺序、标题格式化、退避序列 | `cargo test --offline --locked -p gpterm-herdr-plugin` |
| 下载 | curl shim 成功/失败/镜像回退/超时/坏哈希 | 同上 |
| 标签守卫 | 不可关闭标签各路径（纯逻辑） | `cargo test --offline --locked` |
| 配置 | integrations.json 缺省/损坏/往返 | `cargo test --offline --locked` |
| 门禁 | 全量本地检查 | `scripts/check.sh` |
| E2E | 开关→标签；关闭全路径；关闭开关；重启保持 | 手工，证据进 HANDOFF |

## 实施波次（依赖/并行）

1. **波次 1（串行前置）**：T1 spike → T2（如需修缺口）。
2. **波次 2（并行）**：T3（插件库骨架与纯逻辑）、T5（标签守卫）、T6（dtk-gpui）。
3. **波次 3**：T4（herdr 探测/下载，依赖 T3）→ T7（退出处理，依赖 T5）→
   T8（启动接线，依赖 T3/T5/T7）。
4. **波次 4**：T9 → T10（设置 UI）、T11（运行时编排，依赖 T4/T7/T8）。
5. **波次 5**：T12 E2E → T13 加固 → T14 文档/版本。

文件域冲突：`app.rs` 的 T5/T7/T8/T10/T11/T14 由 depends 链传递串行；
`crates/herdr-plugin/` 的 T3/T4/T11/T13 串行；`Cargo.toml` 的 T3/T14 串行。

## 已知限制

- 主窗口关闭后 herdr 标签消失（本进程不再重建）；第二个实例转发的窗口不含 herdr 标签。
- 集成在进程内以用户权限运行（UI 明示），无沙箱。
- herdr TUI 的兼容性依赖 M0 spike 结论。
- 不支持独立于 gpterm 更新（A 方案的取舍；需要时再回到 C ABI 方案）。
- v1 不做 pane 镜像/原生 dashboard。
