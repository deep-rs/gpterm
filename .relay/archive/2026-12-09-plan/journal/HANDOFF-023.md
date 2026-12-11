# HANDOFF-023（会话 #36 → 下一会话）
会话：sess_e0b4e55f…  日期：2026-12-05  基线：`main` @ e1df65d（T29 改动随本提交入库）

## 一句话状态
**M7/T29 已完成，M7 关闭**。桌面文件/协议注册/图标/DConfig/运行时依赖按 6.5.22 对齐；
`gio open dsg-terminal-exec://…` 与 DBus `entry` 均实测可用。下一步 **M8/T30 deb 构建冒烟**。

## 已完成（含证据）
- `debian/deepin-terminal.desktop`：逐字复制 6.5.22（含全部翻译）——
  `Exec=deepin-terminal %u`、`TryExec`、`Icon`、
  `Categories=DDE;Utility;System;TerminalEmulator;`、`X-Deepin-Vendor=deepin`、
  `MimeType=x-scheme-handler/dsg-terminal-exec`、
  `Actions=new-window;quake-mode;` 及两组 Desktop Action（quake 用 `--quake-mode`）。
- `debian/rules`：按原版 CMake 安装项——
  binary → `/usr/bin`；desktop → `/usr/share/applications`；仅 scalable 图标 →
  `/usr/share/icons/hicolor/scalable/apps`；DConfig →
  `/usr/share/dsg/config/org.deepin.terminal/`；debugconfig/logconfig → 对应
  deepin 目录。删除此前无运行时消费者的
  `/usr/share/deepin-terminal/{color-schemes,icons}` 副本（配色/内置图标已编译进二进制）。
- `debian/control`：`Section: utils`、`Architecture: any`、
  `Depends: ${shlibs:Depends}, ${misc:Depends}, expect, zssh`（zssh 拉 lrzsz），
  Description 对齐原版。
- `assets/config/{dconfig,debugconfig,logconfig}/org.deepin.terminal.json`：
  从 6.5.22 复制。
- `scripts/check.sh`：新增桌面门禁（Exec/TryExec/Icon/MimeType/Actions、
  图标文件、rules 安装落点、control 的 expect/zssh）。
- `docs/parity.md` 6.2 置 ✅；已知差异新增第 9 条（89MB manual 未随包、
  DDE 私有 desktop 组不满足现代 desktop-file-validate、无 `.service` 激活文件）。

## 证据
- `update-desktop-database` 后 `xdg-mime query default x-scheme-handler/dsg-terminal-exec`
  → `deepin-terminal.desktop`。
- `gio open 'dsg-terminal-exec://sh%20-c%20…echo%20T29-URL…'` 拉起 App，
  窗口显示 `T29-URL` 与 `Press any keys to exit`（desktop `%u` → `-e` 全链路）。
- 对运行中实例 `gdbus call … entry "['-q']"` 打开 1600×300 @ (0,0) 雷神窗，
  DBus 服务名 `com.deepin.terminal.reborn` 正常注册。
- 清空 `debian/deepin-terminal/` 后执行 `make -f debian/rules override_dh_auto_install`
  得到预期 6 个文件（binary/desktop/icon/3 个 JSON）。
- `bash scripts/check.sh` 通过（142 单测、零警告）。

## 环境与清理
- T29 测试用 Xvfb :198、隔离 D-Bus（`~/tmp/dt-t29/bus.txt`）、测试 App
  （PID 1218253）、测试 HOME/XDG 均在 `~/tmp/dt-t29/`；提交后停止并删除。
- `debian/deepin-terminal/`、`debian/.debhelper/` 等生成物已清理，T30 重新构建。
- 宿主 `~/.config/deepin/deepin-terminal/wininfo-config.conf` 仍保留 T28 早期测试写入的
  1538×900 / quake 185（无备份，见 HANDOFF-022）。

## 下一步精确动作（T30）
1. 在仓库根执行 `dpkg-buildpackage -b -uc -us`（离线；如 dh 需要 clean，先
   `debian/rules clean`），确认 6.6.0 `.deb` 产出且 `cargo build --release --offline --locked` 成功。
2. `dpkg-deb -c` 检查清单：`/usr/bin/deepin-terminal`、desktop、scalable icon、
   DConfig/debug/log 三个 JSON；不得包含 `target/`、`.relay/`、测试脚本。
3. 临时根安装冒烟：`dpkg-deb -x` 到 `~/tmp/dt-t30/root`，用 `--root`/chroot 或
   `LD_LIBRARY_PATH` 启动，验证 `--version`、`--help`、普通窗口与 `-q` 雷神窗；
   至少确认 desktop/图标/JSON 落点与 `update-desktop-database` 可用。
4. 记录 deb 大小、`dpkg-deb -I` 的 Depends、`ldd` 缺失项；T30 完成后
   `relay.js task done T30`，再进 T31 parity 回归。
