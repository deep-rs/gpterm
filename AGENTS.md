# AGENTS.md — gpterm 工作区约定

本文件面向在本仓库工作的 AI/人类贡献者，是 `.zcode/AGENTS.md` 等全局规范在本项目的补充。
全局规范（License 年份、调试产物放 `~/tmp/`、commit trailer）继续生效。

## 项目定位

- `gpterm` 是用 Rust 在 GPUI Kit + `dtk-gpui` 上实现的终端模拟器，对外是独立应用。
- DConfig 应用 id 为 `org.velaos.term`；包名、`/usr/bin` 文件名、desktop/图标名与
  D-Bus 名统一为 `gpterm`。
- 不新增维护者既定范围之外的功能；交互、文案、默认值与配置键保持一致。

## 构建与检查

```bash
cargo build --offline --locked      # 离线构建，禁止擅自放宽 --locked
cargo test  --offline --locked
cargo clippy --offline --all-targets # 若可用
scripts/check.sh                     # M1 之后建立的本地门禁
```

- 依赖离线可用：不要新增需要联网拉取的 crate；升级依赖前先确认 vendor/镜像可用。
- `dtk-gpui` 是 sibling 仓库（本地 `../dtk-gpui`），`Cargo.toml` 以 git 依赖指向
  `deep-rs/dtk-gpui` 的 `main`。缺少控件/能力时**在 dtk-gpui 里补**，
  不要在应用内临时绕过；不要 fork `gpui-kit`。

## 版本号

- 唯一来源：`Cargo.toml` 的 `[package] version`。
- “关于”对话框用 `env!("CARGO_PKG_VERSION")` 读取，不要硬编码。
- 发布时同步 `debian/changelog` 首行与 `Cargo.lock`，并保证
  `cargo build --offline --locked` 通过。

## 配置与数据兼容

- 读写既有用户数据时不得丢失或改变可解析性：
  - `config.conf`：DSettings 段格式（`[basic.interface.theme]` + `value=`），同时兼容斜杠段；
  - `server-config.conf`：INI 分组（`user@host@port`），不是 TOML；
  - `command-config.conf`、`customTheme.colorscheme`、`wininfo-config.conf` 同理。
- 配置目录保持既有路径（见 `src/config.rs`），不要改名。
- 已知历史坑：当前 `ConfigStore` 只识别斜杠段；`server-config.conf` 曾被写成 TOML；
  自定义主题曾读 `custom-theme.conf`。修这些时补往返测试（fixtures 放 `tests/fixtures/`）。

## 代码约定

- 新增/修改带 SPDX 头的文件：版权结束年份为 2026（已有文件写 `<起始年> - 2026`）。
- Rust 风格跟随现有代码：`crate::` 导入、模块内 `pub(crate)`、UI 文案用中文、注释解释“为什么”。
- 不引入全局可变状态；设置读写走 `config.rs`，主题走 `theme.rs`。
- 改动 `app.rs`/`terminal.rs` 时注意它们是跨里程碑热点文件，按里程碑串行修改，避免并行冲突。

## 入库范围

- 入库：`src/`、`assets/`、`debian/` 源文件、`docs/`、`scripts/`。
- 不入库：`target/`、`debian/gpterm/`、`debian/.debhelper/`、debhelper 中间文件、
  `*.deb`、`.relay/`（会话接力文档只在本地保留）。
- 提交信息按全局规范写连续 trailer 块，`Log:` 必填；提交前用
  `git log -1 --format=%B | git interpret-trailers --parse` 自检。

## 会话接力

- 计划真相源：`.relay/PLAN.md`；任务账本：`.relay/plan.json`；交接：`.relay/journal/HANDOFF-*.md`。
- 开工前读最新 HANDOFF 的「下一步精确动作」，不要重新调查已定事项。
- 关键发现用 `relay.js note "…"`（或 relay_note 工具）落盘，不要攒到会话末尾。
