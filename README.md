# deepin-terminal（Rust / dtk-gpui 复刻）

用 Rust 在 [GPUI Kit](https://crates.io/crates/gpui-kit) + `dtk-gpui` 上 1:1 复刻
Deepin Terminal 的功能与交互，最终替代 Qt/DTK 版 `deepin-terminal`，并作为
`dtk-gpui` 的真实应用验证。

## 基线与版本

- 功能基线：`~/work/repo/deepin-terminal` tag **6.5.22**（commit `625d610e`）。
  不追平系统已装的 6.5.40，不新增 6.5.22 之外的功能。
- 应用版本：从 **6.6.0** 起。版本号在三处维护，改动时必须同步：
  - `Cargo.toml` 的 `[package] version`
  - `debian/changelog` 首行
  - `src/app.rs` 中“关于”对话框的版本字符串

## 当前状态

工程基线阶段（里程碑 M1）。窗口、标签页、分屏、搜索栏、设置/远程/自定义命令对话框、
主题与快捷键已有雏形并在持续对齐；功能对照与差距见 [docs/parity.md](docs/parity.md)。
原版用户配置的读写兼容（`config.conf`、`server-config.conf` 等）尚未对齐，见 M2。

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

# 生成 deb（6.6.0）
dpkg-buildpackage -b -uc -us
```

> `target/`、`debian/deepin-terminal/`、`debian/.debhelper/` 等构建产物已在
> `.gitignore` 中排除，不要入库。

## 命令行

与 6.5.22 对齐的选项（完整验收见里程碑 M7）：

```text
-w, --work-directory <path>   设置工作目录
-m, --window-mode <state>     normal | maximum | fullscreen | splitscreen
-e, --execute <command...>    在终端中执行命令
-C, --run-script <script>     在终端中执行脚本字符串
-q, --quake-mode              雷神（quake）模式启动
    --keep-open               命令结束后保留终端
-h, --help / -v, --version
```

当前 `src/cli.rs` 仅实现 `-e`、`-w`、`-t`、`-h`、`-v`，其余选项在 M7 补齐。

## 用户数据兼容

必须能读写原版路径下的用户数据且不破坏原版可读性：

| 文件 | 原版格式 |
| --- | --- |
| `~/.config/deepin/deepin-terminal/config.conf` | DSettings 段（`[basic.interface.theme]` + `value=`，另有斜杠段） |
| `~/.config/deepin/deepin-terminal/server-config.conf` | INI 分组（`user@host@port`） |
| `~/.config/deepin/deepin-terminal/command-config.conf` | INI/JSON 分组（自定义命令） |
| `~/.config/deepin/deepin-terminal/customTheme.colorscheme` | 原版配色方案文件 |
| `wininfo-config.conf` | 窗口几何信息 |

## 目录结构

```text
src/
  main.rs       入口、窗口选项
  app.rs        主窗口、标签页、分屏、菜单、对话框
  terminal.rs   终端视图（alacritty_terminal + portable-pty）
  config.rs     设置/窗口状态持久化
  theme.rs      内置主题与配色方案
  keys.rs       快捷键解析与匹配
  cli.rs        命令行解析
  icons.rs      图标资源
assets/         配色方案、图标
debian/         deb 打包
docs/parity.md  与 6.5.22 的功能对照矩阵
.relay/         会话接力计划与交接文档
```

## 许可

GPL-3.0-or-later，见 [LICENSE](LICENSE)。
