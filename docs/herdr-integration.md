# herdr 集成

gpterm 可以把 [herdr](https://herdr.dev)（面向 AI coding agent 的终端工作区管理器）
作为一个常驻标签内置进来。集成默认关闭，开启方式：**设置 → 集成 → Herdr → 启用 Herdr 集成**。

## 用户可见行为

- 开启后，窗口标签栏 **0 位**（应用图标右侧）出现一个固定的 **herdr 标签**，
  运行 `herdr` TUI（连接 herdr 的常驻 server）。新建/重排标签后它仍被钉回 0 位，
  但不会抢当前焦点。
- 标签图标是 herdr 官方图标：`assets/icons/common/herdr-app.svg`（上游
  Apache-2.0，文件内保留版权与来源元数据），由 gpterm 的 deb 安装到
  `/usr/share/icons/hicolor/scalable/apps/herdr-app.svg` 供 DTK 图标查找。
- 该标签**不可关闭**：标签栏关闭钮、右键「关闭标签页」、`Ctrl+W` 类快捷键、
  「关闭其他标签页」、拖出成新窗口都会被拒绝或保留。关闭窗口仍然可以（下次启动重建）。
- TUI 退出（detach/quit 或异常）后按退避自动重启：正常退出 200ms；
  异常退出 1s/2s/5s/5s/5s；连续 5 次失败后停在「herdr（已停止）」，可手动重启。
- 已退出的终端上按任意键 = 重启，而不是关闭标签。
- 标题显示 agent 摘要（每 5s 轮询 `herdr agent list`）：
  `herdr · N agents` / `herdr · N blocked`，停止态为 `herdr（已停止）`。
- herdr 未安装时自动从上游 GitHub Releases 下载 `herdr-linux-<arch>` 到
  `~/.local/bin/herdr`（SHA-256 校验、原子安装）；失败原因显示在设置页状态行。

## 配置

`~/.config/gpterm/integrations.json`（gpterm 自有文件；**不**写原版
`~/.config/deepin/deepin-terminal/config.conf`）：

```json
{
  "schema": 1,
  "herdr": {
    "enabled": false,
    "restart_on_exit": true,
    "show_agent_status": true
  }
}
```

- 缺文件或内容损坏 → 使用默认值（关闭），不覆盖用户文件；
- 写入是原子的（临时文件 + rename）；
- 设置页开关即时生效，无需重启。

## 架构

```
src/app.rs ── MainWindow
  TabState { title, root, plugin: Option<PluginTab> }   // plugin 标签不可关闭
  enable_herdr / disable_herdr / set_herdr_enabled
  handle_child_exit → RestartPolicy → 退避重启
  refresh_titles 跳过插件标签（标题归集成管理）
src/integration.rs
  IntegrationSettings  integrations.json 读写
  IntegrationStatus    未启用/运行中/下载中/未找到 herdr/已停止
crates/herdr-plugin/   （workspace 成员，静态链接，不依赖 gpui）
  discovery.rs  PATH → ~/.local/bin → /usr/bin、版本解析、平台资产名
  download.rs   资产选择、URL 白名单、镜像回退、SHA-256、原子安装
  runtime.rs    RestartPolicy、标题格式化、agent 摘要解析
```

静态链接：没有 `.so`、没有 ABI、没有动态加载器。集成是 gpterm 的普通依赖，
由配置开关决定是否在启动时初始化。

## herdr 探测与下载

- 探测顺序：`PATH` 各目录 → `~/.local/bin/herdr` → `/usr/bin/herdr`；
- 下载源：`https://api.github.com/repos/herdrdev/herdr/releases/latest`
  的 `herdr-linux-<arch>` 资产；
- 只允许 HTTPS 且主机属于 GitHub 白名单（`github.com`、
  `objects.githubusercontent.com`、`api.github.com`、`raw.githubusercontent.com`）；
- 候选顺序：直连 → `ghfast.top` → `gh-proxy.com`（第一个成功者胜，顺序回退）；
- 校验 GitHub API 的 `digest`（`sha256:<hex>`）；下载到临时文件 → 校验 →
  `rename` 到 `~/.local/bin/herdr`（0755），失败不覆盖已有二进制；
- 发布信息在 `~/.cache/gpterm/herdr-release.json` 缓存 6 小时
  （匿名 API 限额 60 次/小时）。

## 构建与测试

```bash
cargo build --offline --locked
cargo test --offline --locked
cargo test --offline --locked -p gpterm-herdr-plugin
scripts/check.sh
```

## 发布

herdr 集成随 gpterm 一起发布（同一个二进制），没有独立的插件发布物；
herdr 本身由上游 `herdrdev/herdr` 发布，gpterm 不打包它。

## 已知限制

- 只有首个普通窗口挂载 herdr 标签；通过单实例转发打开的新窗口、雷神窗没有。
- 主窗口关闭后 herdr 标签消失，直到下次启动。
- 集成代码与 gpterm 同权限运行（无沙箱）；默认关闭，开启时由用户显式确认。
- 关闭钮的隐藏依赖 dtk-gpui 的 `TabItem::closable`（sibling 仓库）；在其推送前，
  关闭钮仍显示但点击已被守卫拦截。
- herdr TUI 在 gpterm 终端中的兼容性（alternate screen、鼠标、truecolor、
  修饰键、缩放）已在 Xvfb 下验证通过；特殊键位仍以实际使用为准。
