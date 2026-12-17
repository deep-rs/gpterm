# gpterm（Rust / dtk-gpui 终端）

[English](README.md) | 简体中文

仓库：<https://github.com/deep-rs/gpterm>

gpterm 是用 Rust 编写的终端模拟器，构建在
[GPUI Kit](https://crates.io/crates/gpui-kit) 与 `dtk-gpui` 之上，
面向 Linux 桌面（DTK 主题、DConfig、D-Bus 集成）。

DConfig 应用 id：`org.velaos.term`。

## 功能

- 终端核心：PTY、滚动历史、搜索、鼠标上报、编码切换、sz/rz 上传下载；
- 标签与分屏：标签拖拽排序、拖出成新窗口、跨窗口合并、溢出滚动；
- 设置、主题与快捷键：DTK 风格设置对话框、内置/动态/自定义配色、
  快捷键录制、校验与冲突检测；
- 远程管理、自定义命令与右侧插件面板；
- D-Bus 单实例与参数转发、`dsg-terminal-exec://` 协议；
- 雷神（quake）窗口、窗口模式与几何持久化；
- 会话恢复：退出时记住标签、分屏布局与每个窗格的当前目录，下次启动自动恢复
  （`advanced.window/restore_session=false` 可关闭）；
- 中英文 UI/CLI（默认中文）；
- 可选 herdr 集成：静态链接的 `crates/herdr-plugin`，设置开关启用后追加一个
  不可关闭的 herdr 标签，详见 [docs/herdr-integration.md](docs/herdr-integration.md)。

## 依赖

- Rust（稳定工具链）
- `dtk-gpui`：`Cargo.toml` 中声明的 git 依赖（`deep-rs/dtk-gpui`）
- 系统库（deb 构建）：见 `debian/control` 的 `Build-Depends`

## 构建与运行

```bash
# 开发构建（离线、锁版本）
cargo build --offline --locked

# 运行
cargo run --offline --locked

# 测试
cargo test --offline --locked

# 生成 deb
dpkg-buildpackage -b -uc -us
```

> `target/`、`debian/gpterm/`、`debian/.debhelper/` 等构建产物已在
> `.gitignore` 中排除，不要入库。

## 安装

```bash
# 本地产物在用户家目录，apt 的 _apt 用户无权访问，会报权限错误：必须用 dpkg
sudo dpkg -i ./gpterm_*_amd64.deb
sudo apt -f install                  # 仅在提示缺少依赖时执行
```

安装后用 `gpterm` 启动；桌面文件为
`gpterm.desktop`（启动器显示名 `gpterm`），应用 id 为 `org.velaos.term`。

## 命令行

```text
-w, --work-directory <path>   设置工作目录
-m, --window-mode <state>     normal | maximum | fullscreen | splitscreen
-e, --execute <command...>    在终端中执行命令
-C, --run-script <script>     在终端中执行脚本字符串
-q, --quake-mode              雷神（quake）模式启动
    --keep-open               命令结束后保留终端
-h, --help / -v, --version
```

`-e` 隐含 keep-open；`--help-all` 输出与 `--help` 相同。
非法 `-m`/缺值打印帮助并退出 0，未知选项写 stderr 退出 1。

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
  keys.rs           快捷键匹配与键名归一
  fonts.rs          字体规则与度量
  i18n.rs           中英对照表与 locale 探测
  window.rs         窗口模式与几何持久化
  session.rs        会话现场恢复（标签/分屏/窗格目录）
  titles.rs         标签标题占位符展开
  integration.rs    herdr 集成配置与状态
  single_instance.rs DBus 单实例/参数转发
  quake.rs          雷神窗口
  cli.rs            命令行解析
  icons.rs          图标资源
crates/herdr-plugin/  herdr 集成库（静态链接）
assets/             配色方案、图标、DConfig、默认配置
debian/             deb 打包
docs/herdr-integration.md  herdr 集成的行为与架构
```

## 许可

GPL-3.0-or-later，见 [LICENSE](LICENSE)。
