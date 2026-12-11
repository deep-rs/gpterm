# HANDOFF-027（本会话 #43 → 下一会话）

会话：sess_28dd6d19-c89d-4e5e-991a-342ceb996579  日期：2026-12-09
基线：main 8e76e1c + 未提交工作区（本会话改动未 commit）

## 一句话状态

herdr 集成变更包（静态链接方案）15/15 任务全部完成并通过门禁；只剩 dtk-gpui 的
per-tab 关闭钮改动尚未推送，以及本仓库改动尚未提交。

## 已完成（含证据）

- 变更包 `.relay/spec/herdr-integration/`：proposal + design 定稿，门1/门2 已批，
  账本 15/15 done（`node relay.js task list --all`）。
- `crates/herdr-plugin`（workspace 成员，静态链接，不依赖 gpui）：
  - `discovery.rs`：PATH → ~/.local/bin → /usr/bin 探测、版本解析、平台资产名；
  - `download.rs`：资产选择、URL 白名单、镜像顺序回退（ghfast.top/gh-proxy.com）、
    SHA-256、原子安装、GitHub Release JSON 解析；
  - `runtime.rs`：`RestartPolicy` 退避（1s/2s/5s×3，超限停止；正常退出 200ms 重开）、
    标题格式化、`herdr agent list` 摘要解析。
  - 证据：`cargo test --offline --locked -p gpterm-herdr-plugin` → 20 passed。
- `src/integration.rs`：`integrations.json`（`~/.config/gpterm/`）原子读写与状态枚举。
- `src/app.rs`：
  - `TabState.plugin` + `PluginTab`；关闭钮/右键/Ctrl+W/关闭其他/拖出/子进程退出全部守卫
    （`close_others_keep`、`plugin_tab_kept_on_exit` 有单测）；
  - 设置页「集成/Herdr」分组：开关、状态、herdr 版本，开关即时建/关标签；
  - 退出退避重启（`RestartPolicy`）、按键重启（`TerminalAction::RestartPane`）；
  - 状态轮询（5s，`herdr agent list`）更新标签标题；`refresh_titles` 跳过插件标签；
  - herdr 缺失时后台下载（6h API 缓存、镜像回退、哈希校验、装好后自动建标签）。
- `src/terminal.rs`：`RestartPane` 动作、`LaunchOptions.restart_on_exit`。
- `src/settings_ui.rs`：集成行模型与分组高度（单测）。
- 版本 0.1.0 → **0.2.0**（Cargo.toml / Cargo.lock / debian/changelog / About 四处一致），
  README 与 `docs/herdr-integration.md` 已更新。
- 门禁证据：`cargo test --offline --locked` → 156 passed；`scripts/check.sh` → 全部通过。
- GUI E2E（Xvfb，隔离 herdr 会话）：`~/tmp/herdr-e2e-01..13.png`。覆盖启动挂载、
  关闭钮无效、关闭其他标签保留、设置开关关/开即时生效、重启保持。

## 关键决策与死路

- 需求形态三次收敛：.so 独立拉取 → .so 入本仓库 → **静态链接 + 配置开关**（定稿）。
- **死路（已归档）**：C ABI 动态插件宿主与 Rust ABI 动态库。Rust 无稳定 ABI，
  跨 rustc 版本必 UB；跨 .so 传 String/Vec 还会分配器错配。归档在
  `.relay/archive/2026-12-09-plugin-host-herdr/`。
- herdr 没有公开的 UI 嵌入接口（终端 attach 走内部私有协议）→ herdr 标签用终端
  承载 herdr TUI，而不是自绘 UI。
- 插件标签不可关闭但窗口可关；TUI 退出由宿主重启，按键语义是重启。
- 集成配置放 gpterm 自有文件，绝不写原版 `config.conf`。

## 下一步精确动作

1. **dtk-gpui**：提交并推送 `widgets/src/tabbar.rs` 的 per-tab `TabItem::closable`
   （工作区里还有其它未提交改动，注意只挑相关 hunk；`cargo test -p widgets tabbar`
   已 16 passed）。
2. **gpterm**：`cargo update -p dtk-gpui`（需网络拉新 commit）→ 在 `src/app.rs`
   `sync_tab_state` 恢复一行 `.closable(tab.is_closable())` → `scripts/check.sh`。
3. 提交本仓库改动（`.relay/` 计划与账本、`crates/`、`src/`、`docs/`、README、
   Cargo.toml/lock、debian/changelog）。提交信息按全局规范带 trailer。

## 风险与阻塞

- dtk-gpui 未推送：herdr 标签仍显示关闭钮（点击已被守卫拦截）。
- 全部改动未提交（负责人尚未要求 commit）。
- herdr TUI 的极端键位与真机（非 Xvfb）行为待实测。
- 镜像列表本环境无法联网复核，加固阶段需复测。

## 上下文指针

- `.relay/spec/herdr-integration/{proposal,design}.md`（设计与决策 D1–D10）
- `.relay/findings.md`（spike、E2E、dtk-gpui 阻塞记录）
- `docs/herdr-integration.md`（面向用户的集成文档）
- 截图：`~/tmp/herdr-e2e-*.png`；herdr 0.9.5，socket `~/.config/herdr/herdr.sock`
