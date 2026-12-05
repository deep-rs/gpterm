# HANDOFF-021（会话 #36 → 下一会话）
会话：sess_e0b4e55f…  日期：2026-12-05  基线：`main` @ 5294aea（dtk-gpui @ 2b92816；T27 改动随本提交入库）

## 一句话状态
**M7/T27 已完成**：雷神窗单例/几何/置顶/显隐/失焦隐藏/高度持久化与 `-q` 切换全部接入；
补齐“最后一个窗口关闭才退出进程”的原版生命周期语义。136 项单测 / `scripts/check.sh`
全过。下一步 **M7/T28 编码切换与 sz/rz 上传下载**。

## 已完成（含证据）
- `src/quake.rs`（新增）：
  - `QuakeState { handle, hidden }` 应用级单例；`init` 在 GPUI 启动时注册。
  - 几何复刻 `QuakeWindow::initWindowAttribute`：宽度取“位于 (0,0) 的屏幕”，高度
    取主屏；`quake_window_height` 缺省主屏 1/3，钳制 `[(300-50)/2+60=185, 主屏*2/3]`
    并四舍五入；位置 (0,0)。
  - 窗口选项：方角（`MainWindow` 渲染半径 0）、无系统标题栏（仅 tabbar 条）、
    `is_movable=false`、最小尺寸固定屏宽×185。
  - X11：`place_at_origin` 纠正 KWin 居中；`_NET_WM_STATE_ABOVE` 置顶；
    `apply_height_limit` 改写 `WM_NORMAL_HINTS`，固定宽度并限制最小/最大高度，
    窗管拖拽越界会钳制（GPUI `WindowOptions` 无最大尺寸，只能映射后改 hint）。
  - 高度保存 `WindowState::save_quake_height`。
- `src/main.rs`：
  - `-q` 走 `open_quake_window`：已有窗按“隐藏→显示 / 未激活→激活 / 已激活→隐藏”
    切换；已销毁句柄则重建。首建后 `defer` 归位、置顶、尺寸提示、激活。
  - 普通窗口与雷神窗共用 `base_window_options`（T27 抽出的表面/标题栏/图标选项）。
  - DBus 转发循环保持 `appControl=false` 语义，每条参数在已有进程开窗。
- `src/app.rs`：
  - `MainWindow` 增 `quake_mode` / `quake_was_active`；雷神模式禁用最大化/全屏、
    标签拖出，标题栏只画 tabbar 条（`Titlebar` 高度 0 等价）。
  - `spawn_quake_auto_hide`：250ms 轮询窗口激活态；`auto_hide_raytheon_window`
    开启且从激活变失焦时保存高度并最小化（近似原版 `hideQuakeWindow`）。
  - `save_window_state` 在雷神模式改写 `quake_window_height`，不动普通窗口几何。
  - 关闭语义：窗管 `on_window_should_close` 在“当前是最后一个窗口（含隐藏雷神窗）”
    时 `defer(cx.quit())`；自绘关闭按钮仍 `remove_window`。对齐原版
    `WindowsManager::onMainwindowClosed`（`m_normalWindowList` 与 `m_quakeWindow`
    都为空才 quit）。修复：此前 Alt+F4 关最后一个雷神窗后进程残留 `alive=1 windows=0`。
- `src/config.rs`：`WindowState::load_quake_height[_from]` 大小写不敏感读取；
  `save_quake_height[_to]` 移除旧键后写规范键，保留 `[General]` 其它键与其它段。
- `src/terminal.rs`：右键菜单支持 `max_height`（复用 dtk-gpui `TitlebarMenu`
  的视口内滚动）——雷神窗最小 185px 时菜单可滚动到“设置”，不再被底边裁掉。
- 依赖：`Cargo.toml` 增直接依赖 `raw-window-handle = "0.6"`、`x11rb = "0.13"`
  （均已在 Cargo.lock/离线缓存中，未联网新增）。
- 文档：`docs/parity.md` 1.6 置 ✅（全量证据）；已知差异 2 删除“`-q` 未接入 UI”
  临时项，新增第 8 条雷神已知差异。`PLAN.md` 焦点切到 T28，T27 任务 done。

## 证据
- 隔离 Xvfb :196 + kwin_x11 + 独立 session bus（HOME/XDG_RUNTIME_DIR 均在
  `~/tmp/dt-t27/run`）实测：
  - 首启 `-q`：1600×300 @ (0,0)，`_NET_WM_STATE` 含 ABOVE/STAYS_ON_TOP；
    `WM_NORMAL_HINTS` min 1600×185 / max 1600×600。
  - 高度 400 后关闭重开恢复 400；配置 1000→600、100→185、`abc`→300。
  - 运行中 `wmctrl` 拖到 800→600、100→185、宽 1000→1600（窗管按 hint 钳制）。
  - 转发 `-q`：WM_STATE Iconic ↔ Normal，位置/尺寸保持 (0,0)/1600×400。
  - 自动隐藏开：普通窗获得焦点后雷神变 Iconic，`-q` 恢复 Normal 并激活；
    自动隐藏关：雷神保持 Normal/激活。
  - 关闭序列：单窗 Alt+F4 退出；两普通窗关一个存活、关最后退出；普通+雷神
    关普通存活、关雷神退出；隐藏雷神+普通关普通存活，`-q` 恢复后关雷神退出。
  - 雷神内 Ctrl+Shift+T 新建标签正常；185px 高时右键菜单可滚动到“设置”。
- 单测：`quake_min_height_matches_original_formula`、
  `quake_height_defaults_and_clamps`、`quake_height_roundtrip_and_preserves_normal_geometry`；
  总计 136 项；`cargo build/test --offline --locked`、`scripts/check.sh` 全过。
- 截图/日志：`~/tmp/dt-t27/`（quake-visible.png、quake-menu-scroll(ed).png、
  quake-settings-min.png 等），提交后清理。

## 下一步精确动作（M7/T28）
1. 读原版：
   - `src/encodeplugin/encodelistmodel.cpp`：固定编码列表（UTF-8、GB18030、GB2312、
     GBK、BIG5、BIG5-HKSCS、EUC-JP、SHIFT_JIS、EUC-KR、阿拉伯/波罗的海/中欧/
     西里尔/希腊/希伯来/北欧/泰/土耳其/越南/西欧等），按 `QTextCodec::availableCodecs()`
     大小写不敏感匹配实际名称，未找到的跳过。
   - `src/encodeplugin/encodelistview.cpp` / `encodepanel.cpp` / `encodepanelplugin.cpp`：
     右侧面板（RightPanel 滑入）、单选列表当前编码打勾、`TermWidgetPage` 当前终端
     切换时刷新；本地读 `term->encode()`，远程读 `RemoteEncode()`；
     雷神窗高度 < `LISTMINHEIGHT`(222) 时先扩到 222 再显示。
   - `src/main/mainwindow.cpp` `remoteUploadFile()/remoteDownloadFile()`：仅远端会话
     可用；上传弹文件选择框拼 `sz <files>`，下载向终端发送命令（具体命令与提示以
     源码为准），执行后隐藏插件面板。
   - `src/views/termwidget.cpp` `onDropInUrls`：远端会话拖入文件走 `sz`。
2. 本仓落点建议：编码列表/当前编码状态放 `terminal.rs`（每个 pane 保存
   `local_encode`/`remote_encode`），面板 UI 放 `app.rs`（右侧滑入或窗口内叠层，
   与现有插件面板一致）；切换编码要重解码屏幕已有文本需评估 alacritty Term
   是否支持；上传/下载复用 `remote_manage` 的连接状态与已保存的 SSH 参数。
3. 验收：本地/远端终端编码勾选与切换、切换终端后面板同步、无远端会话时上传/
   下载入口禁用、文件选择与 `sz` 命令、拖入文件路径、雷神窗下面板可用；
   Xvfb + 假远端（`ssh` 包装脚本）可测命令与提示，不连接真实主机。
4. 之后 T29 桌面集成：`debian/*.desktop` 增 `MimeType=x-scheme-handler/dsg-terminal-exec`、
   DBus service 文件/安装、图标与配色；再进入 M8（T30 deb 冒烟、T31 parity 回归、
   T32 i18n、T33 收尾）。

## 已知差异 / 注意
- 雷神差异见 parity 第 8 条：`minimize` 近似 `hide`（任务栏仍可见）、无高度动画、
  250ms 轮询失焦、无多虚拟桌面记忆/切换、未复刻按鼠标位置临时禁拖、
  小高度时窗口内叠层对话框会被裁切（菜单已视口内滚动）。
- 多窗口固定 48px 偏移仍会重叠（parity 第 3 条，T25 观察）。
- 参考仓库保持 `6.5.22`（625d610e），系统 6.5.40 不是基线。
- 测试必须隔离 session bus（真实 bus 被系统 6.5.40 终端占用）；提交前跑
  `cargo test --offline --locked`、`scripts/check.sh`，并自检 trailer；
  不提交 `target/`、debian 构建树、`.relay/work/`、心跳/锁文件。
- 测试环境（Xvfb :196、kwin、隔离 dbus、测试应用）与 `~/tmp/dt-t27/` 在本提交后清理。
