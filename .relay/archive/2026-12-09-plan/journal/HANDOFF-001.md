# HANDOFF-001（会话 #1 → 会话 #2）
会话：sess_4dd6e03f-9510-40eb-a77b-06eaef883842  日期：2026-12-03  基线：项目尚未 git init，工作区为当前源码树

## 一句话状态
实施计划已建立并经用户确认；本次会话只做规划，**没有修改任何源码、没有领取任务、没有开工**。

## 已完成（含证据）
- `.relay/PLAN.md`：目标/范围、8 个里程碑（M1–M8）、当前焦点、用户决策。
- `.relay/plan.json`：33 个任务，`relay.js task lint` 报 **0 错误 / 167 警告**（警告为跨里程碑交付路径重叠与手工验收提示，非阻塞）。
- `.relay/findings.md`：4 条关键发现（6.5.22 基线、代码现状、配置兼容风险、工程现状）。
- 记忆：`deepin-terminal-port-scope`、`deepin-terminal-reference-6-5-22`。
- 未执行：git init、版本号修改、任何 src/ 改动。

## 关键决策与死路
- 功能完整 1:1，基线锁定 Qt/DTK **6.5.22**（`~/work/repo/deepin-terminal`，git describe 6.5.22）；不追平系统 6.5.40，不新增功能。
- 应用版本从 **6.6.0** 起；Cargo.toml、debian/changelog、About 三处统一。
- 原版用户数据必须适配：config.conf（DSettings 点号段 `[basic.interface.theme] value=` 与斜杠段）、server-config.conf（INI 分组 `user@host@port`）、customTheme.colorscheme（原版路径，expand_theme 存路径）、wininfo-config.conf。
- 缺失控件/能力在 `../dtk-gpui` 补齐，不在应用内临时绕过；不 fork gpui-kit。
- 先纳入 git、补 README/AGENTS/docs/parity.md/scripts/check.sh 与测试基线，再进入功能开发。
- 已知风险：当前 ConfigStore 只识别斜杠段，点号段读不到；当前 server-config.conf 写 TOML，与原版 INI 不兼容；custom theme 文件名/识别方式不一致。

## 下一步精确动作
1. 使用 `~/.zcode/cli/plugins/cache/dev-zero-relay/session-relay/0.9.1/scripts/relay.js`（或 `find ~/.zcode/cli/plugins/cache -path "*session-relay*/scripts/relay.js" | sort -V | tail -1` 重新定位）。
2. `node "$SR" task claim T1`。
3. 在项目根执行 `git init`，写 `.gitignore`（至少排除 `target/`、`debian/deepin-terminal/`、`debian/.debhelper/`、`debian/files`、`debian/*.substvars`、`debian/debhelper-build-stamp`、`.relay/work/`、`*.deb`），把源码/`assets/`/`debian/` 源文件/`.relay/` 纳入首次提交。
4. 首次提交按全局规范写 trailer（`Log:` 必填），提交前用 `git interpret-trailers --parse` 自检。

## 风险与阻塞
- 用户明确要求本次**暂不开工**；下一次会话需等用户说“开始/继续”后再领取 T1。
- `task lint` 有 167 条警告，主要是 `src/app.rs`、`src/terminal.rs`、`src/config.rs` 跨里程碑复用导致；执行时按里程碑串行，避免并行 lane 改同一文件。
- `dtk-gpui` 是 sibling path 依赖（`../dtk-gpui`，workspace 0.1.2），跨仓任务（T13/T15/T16/T19/T22）需同时改两个仓库。
- 参考源码是 6.5.22；系统 `/usr/bin/deepin-terminal` 是 6.5.40，不要拿系统版行为当基线。

## 上下文指针
- `.relay/PLAN.md`、`.relay/plan.json`、`.relay/findings.md`
- 参考源码：`/home/ut003403@uos/work/repo/deepin-terminal`（tag 6.5.22）
- 兼容性关键文件：`src/config.rs`、`src/theme.rs`、`src/app.rs:1231`（About 版本硬编码）、`src/terminal.rs`
- 原版关键模块：`src/settings/settings.cpp`、`src/views/termwidget.cpp`、`src/views/tabbar.cpp`、`src/remotemanage/`、`src/customcommand/`、`src/main/dbusmanager.cpp`
