# HANDOFF-022（会话 #36 → 下一会话）
会话：sess_e0b4e55f…（压缩后续会话）  日期：2026-12-05  基线：`main` @ b9f0427（T28 改动随本提交入库）

## 一句话状态
**M7/T28 已完成**：编码面板（列表/勾选/切换）与按当前编码的解码+输入转码全部接入；
sz/rz 上传下载按原版时序实现并用 mock xdg-desktop-portal 端到端验证到命令层。
142 项单测 / `scripts/check.sh` 全过。下一步 **M7/T29 桌面集成**。

## 已完成（含证据）
- `src/terminal.rs`：
  - 编码：`remote_encoding`/`local_encoding` + `encoding_rs::Decoder` 增量解码；
    `encoding_for_name` 处理 `MAC-CYRILLIC`/`x-MacUkraine` 别名；`encoding_rs`
    不支持的原版标签不显示（原版同样按系统 `QTextCodec` 过滤）。
  - `select_encoding` 同时重置解码器并影响 `write_text` 的输入编码（原版
    `setTextCodec` 双向语义）；`set_remote_server`/`set_remote_encoding` 让远程
    会话采用 `server-config.conf` 的 `Encode`。
  - 上传：`remote_upload` 先写 `\x00`（zssh Ctrl+@），100ms 后写
    `sz <文件...> `（每项后空格）+ `\n`。
  - 下载：`begin_download_prompt` 写
    `read -e -a files -p "请输入下载文件的路径: "\n` 并置 `enter_sz_command`；
    Enter 在按键层拦截：写 `\nsz "${files[@]}"` + `\r` + `\r\n`，1s 后写
    `\x00`，再 100ms 写 `cd <目录>` + `\r\nrz -be`；Ctrl+C/D 取消等待但按键继续下发。
- `src/app.rs`：
  - 右键“编码”打开 260px 滑入面板；220×60 行、悬停/选中/✓、列表内边距 10；
    键盘 Up/Down/Home/End/Enter，面板打开进列表焦点，切换标签/分屏同步勾选；
    雷神窗低于 `LISTMINHEIGHT=222` 时先扩窗。
  - “上传文件/下载文件”接 `cx.prompt_for_paths`（多选文件 / 单目录），
    prompt 分别为“选择要上传的文件”“选择下载文件的保存目录”；结果回填到
    当前活动终端。
- `src/plugins.rs`：新增 `PluginKind::Encoding`、原版 66 项编码名列表、
  `LIST_MIN_HEIGHT=222`，面板通用空态/删除等分支补齐。
- 依赖：`Cargo.toml` 增直接依赖 `encoding_rs = "0.8"`（已在离线缓存，未联网新增）；
  `Cargo.lock` 同步。
- 文档：`docs/parity.md` 3.11/3.12 置 ✅，3.9 删除“雷神隐藏全屏未接入”旧注，
  5.3 的“编码实际生效留 T28”改为指向 3.11；已知差异第 4 条重写为 T28 差异
  （encoding_rs 过滤、系统门户对话框、假 zssh 无法验证 cd/rz、键盘选择不滚动跟随、
  文件名不转义直接空格拼接）。`PLAN.md` 焦点切到 T29，T28 任务 done。

## 证据
- 隔离 Xvfb :197 + kwin + 独立 session bus（HOME/XDG_* 在 `~/tmp/dt-t28/run`）。
- GBK 输出：向 PTY 写 `\xc4\xe3\xba\xc3`，终端显示“你好”；GBK 粘贴写入字节
  `c4 e3 ba c3`；UTF-8 粘贴写入 `e4 bd a0 e5 a5 bd`；面板 ✓ 跟随当前编码，
  远程会话装 `Encode=GBK` 后勾选 GBK。
- 真实 xdg-desktop-portal：DDE 后端收到 `OpenFile`（title/accept_label/multiple/
  directory/modal 全部正确）并创建 Qt 窗口，但 Xvfb 下 DDE 文件选择器只画空白、
  GTK 后端不弹窗（环境限制，真实桌面由系统提供）。
- 改用 `~/tmp/dt-t28/mock-portal.py`（最小 `org.freedesktop.portal.Desktop`
  FileChooser 实现）端到端验证：
  - 上传：多选两文件 → App 调 OpenFile（multiple=true/directory=false）→
    终端执行 `sz /path/a.txt /path/b.txt `；PTY 原始日志可见前置 `00`（Ctrl+@）。
  - 下载：目录选择 → OpenFile（directory=true/multiple=false）→ 终端出现 read
    提示；输入远端路径回车 → 执行 `sz "${files[@]}"` 并进入 ZMODEM（`**B…`）。
- 单测：GBK 增量解码（含跨块半字符）、GBK 编码、UTF-8 透传/非法替换、
  别名与支持集过滤、sz 命令拼接、cd/rz 时序字符串、雷神菜单隐藏全屏。
  总计 142 项；`cargo build/test --offline --locked`、`scripts/check.sh` 全过。

## 环境与清理
- 测试进程（Xvfb :197、kwin、mock portal、隔离 dbus、测试 App）在提交后停止；
  `~/tmp/dt-t28/` 可整体删除。
- **宿主配置污染**：早期 T28 运行未隔离 `XDG_CONFIG_HOME`，写到了
  `~/.config/deepin/deepin-terminal/wininfo-config.conf`
  （`window_width=1538`、`window_height=900`、`quake_window_height=185`，
  mtime 16:24）。无原始备份可还原，保留现状；下次在本机跑原版/移植版时
  窗口尺寸会沿用这些值。
- 注意：`expect`（Tcl）不是字节透明的，会把 GBK 字节按 UTF-8 文本二次转码；
  因此远程会话里的中文路径在测试显示为乱码，不能用来判断 App 的编码实现。
  本地终端粘贴字节测试才是编码正确性的依据。

## 下一步精确动作（T29）
1. 对照 `~/work/repo/deepin-terminal` tag 6.5.22 的 `debian/` 与 `misc/`：
   - `debian/deepin-terminal.desktop` 的 `Exec`、`MimeType`、`DBusActivatable`、
     `StartupWMClass`、`X-Deepin-Vendor` 等字段；
   - DBus service 文件（`com.deepin.terminal` / `org.deepin.terminal` 名称与路径）
     是否随包安装、`dsg-terminal-exec://` 协议注册（MimeType + desktop 处理）；
   - 图标（16/24/32/48/64/128/256/scalable）与配色（`colors/*.colors`）安装路径；
   - `debian/rules`/`install`/`postinst`/`prerm` 与 6.5.22 行为一致。
2. 补 T29 验收命令 `grep -q "MimeType" debian/deepin-terminal.desktop` 之外的
   `dpkg-buildpackage` 冒烟留给 T30；T29 只做桌面集成文件与安装落点。
3. 完成后 `relay.js task done T29`，M7 关闭，进入 M8：T30 deb 构建冒烟、
   T31 parity 回归、T32 i18n、T33 收尾。
