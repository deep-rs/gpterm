# HANDOFF-007（会话 #12 → 下一会话）
会话：sess_2df47119-49fb-4fa9-a0db  日期：2026-12-03  基线：`main` @ 5aa358e（dtk-gpui @ a885b32）

## 一句话状态
**M3/T13 已完成**：dtk-gpui 新增窗口特效模块（合成器/模糊探测 + 顶窗 ARGB/模糊区），
本仓不透明度与背景模糊真实生效；39 项单测与 `scripts/check.sh` 全过；Xvfb+kwin 实测
40/60/100%、模糊实时开关、杀掉合成器退化不透明、设置项显隐。M3 还剩 **T14**（右键菜单
全项）与 **T15**（字体选择器/字号/行高）。

## 已完成（含证据）
- T13 两个提交（`relay.js task done T13`，手工验收）：
  - dtk-gpui `a885b32`：`widgets/src/window_effects.rs`
    - “窗口特效”= 合成器存在 + 窗管支持背景模糊：X11 查 `_NET_WM_CM_Sn` 选择所有者、
      `_KDE_NET_WM_BLUR_BEHIND_REGION`/`_NET_WM_DEEPIN_BLUR_REGION_MASK` atom；Wayland 视为开启。
    - `effective_opacity()`：特效关闭强制 100（原版 `setTermOpacity`）；`window_is_transparent()`：
      仅特效开启且 opacity<100。
    - `sync_window_effects(window, opacity, blur)`：每帧同步
      `WindowBackgroundAppearance`（Blurred/Transparent/Opaque），X11 按 viewport×scale 写整窗
      模糊区（设备像素），关闭时删除 KDE/deepin 三类属性；首帧补 `window.refresh()`（gpui X11
      渲染器惰性创建，alpha 模式要第二帧才真正生效）。
    - `ensure_watcher()`：500ms 轮询，Control Center 切窗口特效/窗管变化后 `cx.refresh()`，
      不透明度与设置项显隐实时跟随。
  - 本仓 `5aa358e`：
    - `theme::terminal_background` alpha 改由 `effective_opacity(settings.opacity)` 驱动；
      canvas 不再重复铺背景（半透明会叠两层），背景由终端根 div 的 `.bg(background)` 承担。
    - `main.rs`：主窗改走 `App::open_window`（不经 `gpui_kit::open_window` 的 Root/WindowBorder，
      后者 20px 内边距 + 整面半透明阴影会透过终端 alpha 变成黑底）；`window_background` 按
      合成器/模糊/opacity 选 Blurred/Transparent/Opaque；根容器按 `live_window_radius()` 圆角裁切，
      仅 `!transparent` 时铺窗口底色；根上补 Tab/Shift-Tab 焦点移动（替代 Root 的 keybinding）。
    - `app.rs`：render 里 `ensure_watcher` + `sync_window_effects`；设置对话框按
      `has_composite()` 显隐“不透明度/背景模糊”（原版 `showHideOpacityAndBlurOptions`）；
      `open_new_window` 也改走 `cx.open_window`（新窗口与主窗一致）；modal 叠层左右键
      `stop_propagation` + `dialog_field` 显式聚焦，**修复点击 Input 不聚焦**（原 M5 遗留）。
    - 单测：`theme::tests::terminal_background_alpha_tracks_opacity`（20/60/100/越界钳制）；
      dtk-gpui 3 项（opacity 门控、透明度判定、模糊区四元组）。
- Xvfb+kwin 实测（隔离 `:123`，`XDG_CONFIG_HOME=~/tmp/dt-t13/run2/config`，kwinrc
  `[Plugins] blurEnabled=true`，llvmpipe；截图 `~/tmp/dt-t13/run2/shots/`）：
  1. opacity=60 + blur=true：终端透出桌面，窗内棋盘格被模糊、窗外清晰（01/14），窗口
     depth=32 ARGB，`_KDE_NET_WM_BLUR_BEHIND_REGION = 0,0,1000,600`。
  2. opacity=40 + blur=true 同上；设置里取消“背景模糊”点确定 → 属性立即删除、仍半透明
     （棋盘格变锐利，17），config 写回 `blurred_background=false`。
  3. opacity=100（blur=true）→ 终端完全不透明、模糊区清除（13）。
  4. 滑杆 60→61 点确定 → config `opacity=61` 且立即重绘（实时生效路径）。
  5. 杀掉合成器（kill kwin PID）→ 500ms 内终端强制不透明、圆角消失、设置对话框隐藏
     “不透明度/背景模糊”两行（18/19），与原版 hasComposite 显隐一致。
  6. 点击设置对话框“字体”输入框直接键入 ABC 生效（20-field）；滑杆/复选框/确定取消正常。
  7. “新建窗口”与主窗同样半透明、无 Root 边距/阴影（22）。

## 关键决策与事实（务必沿用）
- 原版语义：`TermWidget` 构造/`onWindowEffectEnabled`/opacity 设置变化都经
  `setTermOpacity()`，内部再判 `isWindowEffectEnabled()`（= `DWindowManagerHelper::hasBlurWindow()`）
  并强制 1.0；`MainWindow::initWindow` 永远 `WA_TranslucentBackground`，
  `setEnableBlurWindow(Settings::backgroundBlur())` 实时切换整窗模糊；设置项显隐
  `showHideOpacityAndBlurOptions(hasComposite())`。
- X11 模糊协议：整窗一个矩形 `(0,0,w,h)`，CARD32 本机字节序，写
  `_KDE_NET_WM_BLUR_BEHIND_REGION`；deepin-kwin/KWin 都识别。gpui 的
  `WindowBackgroundAppearance::Blurred` 在 X11 只等价透明，模糊靠该属性。
- 无合成器/Xvfb 无窗管时必须退化为不透明（与 DTK/DXcb 回退一致），不要试图在无合成器时
  硬开 alpha。
- 主窗口不要再套 `gpui_kit::open_window`/Root：Root 的 WindowBorder 会加边距与阴影，
  透明终端下整面发黑；Tab 焦点用根 div 的 `on_key_down` 补（终端 `handle_key` 已
  `stop_propagation`，Tab 在终端里仍写入 PTY）。
- `window_effects` 的 applied 缓存按 X11 window id / Wayland surface key，窗口 resize 后
  模糊区随每帧同步更新；不要把 X 连接放到渲染线程之外缓存（thread_local）。

## 运维教训（Xvfb 测试）
- **禁止 `pkill -f "kwin_x11"` / 宽匹配杀进程**：会连真实桌面 `:0` 的 kwin 一起杀掉
  （DDE 会自动重启，但会瞬时黑屏/重绘）。测试合成器一律按 PID 精确 kill。
- 隔离测试：`Xvfb :123 -screen 0 1400x900x24 -ac -noreset +extension GLX +extension RANDR
  +render` + `dbus-run-session -- env DISPLAY=:123 XDG_CONFIG_HOME=<隔离> kwin_x11 --replace`；
  `x11probe`（本会话写在 `~/tmp/dt-t13/run2/x11probe.c`）可查 `_NET_WM_CM_S0` 所有者与
  blur atom 是否存在。Xvfb 用 `-screen ...x24` 也有 depth-32 视觉，窗口能 ARGB。
- llvmpipe 首帧很慢；窗口被其它窗口遮挡时 gpui 可能不出首帧（resize/输入后恢复），
  测试时确保应用窗口在最上层再截图。
- 截图命令务必带 `DISPLAY=:123`（漏写会抓到真实桌面）；`xvfbctl shot` 用全屏 scrot，
  所有调用加 `timeout`。

## 下一步精确动作（M3 / T14：终端右键菜单全项）
1. `node ~/.zcode/cli/plugins/cache/dev-zero-relay/session-relay/0.9.1/scripts/relay.js task claim T14`
2. 读原版（基线 `~/work/repo/deepin-terminal` tag 6.5.22）：
   - `src/views/termwidget.cpp:544-640`（`addMenuActions` 全项与顺序：Copy/Paste、
     选区时 Open、Open in file manager、Horizontal/Vertical split、Close workspace、
     Close other workspaces、New tab、Fullscreen/Exit fullscreen、Find、Search 子菜单
     Bing/Baidu/Github/Stack Overflow、Encoding、Custom commands、Remote management、
     远端会话时 Upload/Download、Settings）；`1105` `customContextMenuCall`（右键定位与
     链接菜单）；`366` `onUrlActivated`；`503/509` copy/paste；`754` upload/download；
     `1201` `selectEncode`。
   - 注意菜单项的可见性/使能条件（选区、屏幕区域、分屏数、远端会话、全屏状态）。
3. 本仓现状：`src/terminal.rs` 已有最简 `context_menu`/`paint_context_menu`（复制/粘贴/全选/
   查找/设置等子集），需按上表补齐、控制顺序与显隐；编码/上传下载入口按原版接
   encodeplugin/sz-rz（可先占位到 M7，但菜单项与使能要一致）。
4. 手工验收：Xvfb 右键各区域（有选区/无选区/远端会话/分屏）截图，菜单项齐全且动作生效；
   `bash scripts/check.sh`；更新 `docs/parity.md` 3.9；`relay.js note` 落发现。
5. 收尾同 T13：提交（本仓 `feat(...)`，trailer 连续、`Log:` 必填），写 HANDOFF-008，
   `ZCODE_SESSION_ID=<当前> RELAY_NO_SPAWN=1 node .../relay.js handoff .relay/journal/HANDOFF-008.md`。

## 风险与阻塞
- `terminal.rs`/`app.rs` 仍是 M3–M5 热点；提交前保持零警告。
- `cargo clippy` 仍未安装，门禁只校验 build 零警告 + 单测。
- 设置对话框鼠标点击已可聚焦（本轮修复）；不要再用“Tab 绕过”作为唯一验证手段。
- Wayland 下的透明/模糊只按 gpui `Blurred` 协议处理，未实机验证；X11 为验收基线。
- 测试现场 `~/tmp/dt-t13/`（旧轮 shots + 本轮 run2/config/kwin/shots/x11probe）保留作证据，可清理。
- `.relay/config.json`、`.relay/runs.jsonl`、`.relay/heartbeat`、`.relay/chain.lock` 是运行期
  簿记，不要混进功能提交。

## 上下文指针
- dtk-gpui：`widgets/src/window_effects.rs`（`has_composite` / `has_blur_window` /
  `effective_opacity` / `window_is_transparent` / `sync_window_effects` / `ensure_watcher` /
  `probe_effects` / `update_blur_region` / `clear_blur_region`）。
- 本仓：`main.rs` `window_options_with_offset`；`app.rs` `Render` 开头的
  `ensure_watcher`/`sync_window_effects`、`render_settings_dialog` 的 `effects_available`、
  `modal`/`dialog_field`、`open_new_window`；`terminal.rs` `Render` 的
  `effective_opacity` 与 `.bg(background)`；`theme.rs` `terminal_background`。
- 原版参考：`termwidget.cpp:85-93,429-439,1153-1166,1220-1225,544-640,1105`、
  `mainwindow.cpp:197,1820-1821`、`service.cpp:144,161-260,283-305`。
- 文档：`docs/parity.md` 3.8 已 ✅。
