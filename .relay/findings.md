# 发现与证据（append-only）

<!-- 磁盘工作记忆：每 2 次探索/检索、每解决一个错误，就追加一条，不要攒到会话末尾。
     一条一行，带证据：文件:行号 / 命令输出摘要 / 结论。本文件只追加不删改。
     写 HANDOFF 时从这里摘录关键项进「关键决策与死路」。
     命令：relay.js note "内容" -->

- 2026-12-03 14:44 [M1·#1] 基线确认：参考源码 ~/work/repo/deepin-terminal 的 git describe 为 6.5.22；系统 /usr/bin/deepin-terminal 为 6.5.40。本项目按用户决定以 6.5.22 做 1:1，应用版本从 6.6.0 起，不追平 6.5.40。
- 2026-12-03 14:44 [M1·#1] 现状事实：src 共 4030 行（app.rs 1546、terminal.rs 1473、config.rs 372、keys.rs 230、theme.rs 214、icons.rs 61、main.rs 76、cli.rs 58）；cargo test --offline --release 仅 1 个 keys 单测通过，构建有 20 条 warning；release 二进制约 33.7MB。
- 2026-12-03 14:44 [M1·#1] 兼容性发现：原版 config.conf 使用 DSettings 段格式（如 [basic.interface.theme] value=Light），当前 ConfigStore 只特殊处理斜杠段（快捷键可读），点号段会读不到；原版 server-config.conf 是 INI 分组（user@host@port），当前实现写 TOML 同名文件；原版自定义主题为 customTheme.colorscheme 且 expand_theme 存路径，当前读 custom-theme.conf 且只认字符串 Custom Theme。已落成 M2 的 T6-T9。
- 2026-12-03 14:44 [M1·#1] 工程现状：项目目录当前不是 git 仓库、无 README/AGENTS/CI；target 约 8.1GB；dtk-gpui 通过 ../dtk-gpui path 依赖且自身是 git 仓库（workspace 0.1.2）。
- 2026-12-03 14:54 [M1·#2] 2026-12-03 [M1·T1] git 基线已建立：main 分支首个提交 f9b7629「chore: 初始化仓库并提交源码基线」，git ls-files 共 79 个文件（src 8 个 + assets 56 个 + debian 6 个源文件 + Cargo.toml/lock + LICENSE + .relay 5 个），入库总量 1.4M；.gitignore 排除 target/、debian/deepin-terminal/、debian/.debhelper/、debhelper 中间文件、*.deb 及 .relay 运行时状态（work/heartbeat/chain.lock）。verify 已通过置 done。
