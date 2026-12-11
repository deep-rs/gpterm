# gpterm（Rust / dtk-gpui 终端）

用 Rust 在 [GPUI Kit](https://crates.io/crates/gpui-kit) + `dtk-gpui` 上 1:1 复刻
Deepin Terminal 的功能与交互，作为独立应用 `gpterm`发布，
不占用原版 `deepin-terminal` 的包名、桌面文件、图标或 D-Bus 名，并作为
`dtk-gpui` 的真实应用验证。

DConfig 应用 id：`org.velaos.term`。用户配置仍沿用原版
`~/.config/deepin/deepin-terminal/`，与原版双向兼容。

## 基线与版本

- 功能基线：`~/work/repo/deepin-terminal` tag **6.5.22**（commit `625d610e`）。
  不追平系统已装的 6.5.40，不新增 6.5.22 之外的功能。
- 应用版本：改名后的独立包从 **0.1.0** 起（旧同名包曾到 6.6.0），当前 **0.2.0**
  （新增 herdr 集成）。版本号在三处维护，改动时必须同步：
  - `Cargo.toml` 的 `[package] version`
  - `debian/changelog` 首行
  - `src/app.rs` 中“关于”对话框的版本字符串

## 当前状态

M1–M7 已完成，M8 打包/回归/收尾中（2026-12）：

- 终端核心、标签/分屏、设置/主题/快捷键、远程管理/自定义命令、DBus 单实例、
  雷神窗口、编码切换、sz/rz 上传下载、`dsg-terminal-exec://` 协议均已对齐 6.5.22；
- 原版用户配置（`config.conf`、`server-config.conf`、`command-config.conf`、
  `customTheme.colorscheme`、`wininfo-config.conf`）双向兼容，有 fixtures 往返测试；
- 中英文 UI/CLI（`LANG`/`LANGUAGE` 中文或英文，默认中文）；
- 可选 herdr 集成（0.2.0）：静态链接的 `crates/herdr-plugin`，设置开关启用后
  追加一个不可关闭的 herdr 标签，详见 [docs/herdr-integration.md](docs/herdr-integration.md)；
- 0.1.0 deb 已构建并冒烟（`../gpterm_0.1.0_amd64.deb`）。

功能对照、证据与已知差异见 [docs/parity.md](docs/parity.md)。

## herdr 集成（可选，默认关闭）

设置 → 集成 → Herdr 勾选后，窗口末尾会出现一个**不可关闭**的 herdr 标签
（运行 herdr TUI，连接 herdr 的常驻 server）；herdr 未安装时自动从上游
Release 下载并校验。配置存于 `~/.config/gpterm/integrations.json`，
不写入原版配置。行为、架构与限制见 [docs/herdr-integration.md](docs/herdr-integration.md)。

## 依赖

- Rust（edition 2024，需 rustc ≥ 1.85）
- sibling 仓库 `../dtk-gpui`（`Cargo.toml` 中以 path 依赖引用）
- 系统库（deb 构建）：见 `debian/control` 的 `Build-Depends`

## 构建与运行

```bash
# 开发构建（离线、锁版本）
cargo build --offline --locked

# 运行
cargo run --offline --locked

# 测试
cargo test --offline --locked

# 生成 deb（0.2.0）
dpkg-buildpackage -b -uc -us
```

> `target/`、`debian/gpterm/`、`debian/.debhelper/` 等构建产物已在
> `.gitignore` 中排除，不要入库。

## 安装

旧的 `deepin-terminal` 包（含本项目的早期同名片）会占用同名文件，先移除再装新包：

```bash
sudo apt remove deepin-terminal      # 如需保留原版终端，之后再 apt install deepin-terminal
# 本地产物在用户家目录，apt 的 _apt 用户无权访问，会报权限错误：必须用 dpkg
sudo dpkg -i ./gpterm_0.2.0_amd64.deb
sudo apt -f install                  # 仅在提示缺少依赖时执行
```

安装后用 `gpterm` 启动；桌面文件为
`gpterm.desktop`（启动器显示名 `gpterm`），应用 id 为 `org.velaos.term`。

## 命令行

与 6.5.22 对齐的选项（完整验收见 `docs/parity.md` 6.1）：

```text
-w, --work-directory <path>   设置工作目录
-m, --window-mode <state>     normal | maximum | fullscreen | splitscreen
-e, --execute <command...>    在终端中执行命令
-C, --run-script <script>     在终端中执行脚本字符串
-q, --quake-mode              雷神（quake）模式启动
    --keep-open               命令结束后保留终端
-h, --help / -v, --version
```

`-e` 与原版一致隐含 keep-open；`--help-all` 输出与 `--help` 相同（原版 Qt 特有选项
本移植无对应项）。非法 `-m`/缺值打印帮助并退出 0，未知选项写 stderr 退出 1。

## 用户数据兼容

已能读写原版路径下的用户数据且不破坏原版可读性：

| 文件 | 原版格式 |
| --- | --- |
| `~/.config/deepin/deepin-terminal/config.conf` | DSettings 段（`[basic.interface.theme]` + `value=`，另有斜杠段） |
| `~/.config/deepin/deepin-terminal/server-config.conf` | INI 分组（`user@host@port`） |
| `~/.config/deepin/deepin-terminal/command-config.conf` | INI/JSON 分组（自定义命令） |
| `~/.config/deepin/deepin-terminal/customTheme.colorscheme` | 原版配色方案文件 |
| `wininfo-config.conf` | 窗口几何信息 |

已知差异：远程密码只保存在内存（不写 `server-config.conf`，重启需重输），
连接时经 PTY 注入；其余差异见 `docs/parity.md`「已知重点差异」。

## 目录结构

```text
src/
  main.rs           入口、窗口选项
  app.rs            主窗口、标签页、分屏、菜单、对话框
  terminal.rs       终端视图（alacritty_terminal + portable-pty）
  config.rs         设置/窗口状态持久化
  settings_ui.rs    设置对话框全部行/分组定义
  plugins.rs        右侧插件面板（远程管理/自定义命令/编码）
  theme.rs          内置主题与配色方案
  shortcuts.rs      快捷键配置、校验与冲突检测
  i18n.rs           中英对照表与 locale 探测
  window.rs         窗口模式与几何持久化
  titles.rs         标签标题占位符展开
  single_instance.rs DBus 单实例/参数转发
  quake.rs          雷神窗口
  cli.rs            命令行解析
  icons.rs          图标资源
assets/             配色方案、图标、DConfig
debian/             deb 打包
docs/parity.md      与 6.5.22 的功能对照矩阵
.relay/             会话接力计划与交接文档
```

## 许可

GPL-3.0-or-later，见 [LICENSE](LICENSE)。
