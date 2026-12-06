# HANDOFF-026（M9 已知差异收口 · 最终）
会话：sess_e0b4e55f…  日期：2026-12-06  基线：`main` @ f1ae043（M9 改动随本提交入库）

## 一句话状态
**M9/T34–T36 全部完成，项目再次收口**：分屏线可拖动调比例、标签可跨窗口
合并、标签溢出有左右滚动箭头。`scripts/check.sh`、app 146 单测、
dtk-gpui 357 单测全过；无未完成任务。

## 已完成（含证据）
- **T34 分屏线拖动**（`src/app.rs`）
  - `SplitNode` 新增 `ratio`（默认 0.5），1px handle 取 DTK Highlight；
    handle 必须 `.occlude()`，否则 mousedown 穿透到左右终端触发文本选区；
  - 窗口根节点 `on_mouse_move/up` 持续换算，`split_ratio_from_drag` 按容器
    像素跨度夹取两侧最小 40px；嵌套分屏按各自节点跨度；
  - 单测 `split_ratio_updates_by_path_and_clamps`、
    `split_drag_maps_pixels_and_keeps_min_pane`；Xvfb 实测左右/上下与嵌套
    分屏拖动，终端随新尺寸重排。
  - 坑：比例 wrapper 必须 `.flex()`，否则 Terminal canvas 高度 0（整页空白）。
- **T35 跨窗口拖标签合并**（`src/app.rs` + dtk-gpui `TabBarState`）
  - 拖出释放点（窗口坐标）命中另一个普通 `MainWindow` 时，不再新建窗口，
    改为 `adopt_tab_at`：保留终端实体/分屏树，重绑 action/exit/menu 回调，
    按目标标签条鼠标位置插入（`external_insert_index`，含滚动偏移）并激活；
  - 源窗口无标签时 `close_window_if_empty_keep_size` 关闭且不写几何；
    雷神窗口不接收拖入；
  - Xvfb 实测：两窗口拖入（插入下标 0）、源窗口保留；拖出最后一个标签
    源窗口关闭、目标窗口 2 标签。
- **T36 标签溢出滚动箭头**（dtk-gpui `widgets/src/tabbar.rs`，commit `3db0d7f`）
  - `TabBarState` 新增 `scroll_offset` / `scroll_inset`；内容超出时两端各
    16px 滚动按钮占据视口，绘制/点击/右键/中键/拖动/外部拖入下标统一按
    `content_x = local + scroll_offset - scroll_inset` 换算；
  - 选中标签自动滚入视口；左/右箭头按一页滚动；无溢出自动归零；
  - 单测 `overflow_scroll_reserves_button_inset`（常规/恰好/极窄三种边界）；
    Xvfb 实测 8 标签出箭头、左右滚动、滚动后点击标签选中正确、滚到最右
    露出末尾“+”按钮。

## 验证
- `cargo build --offline --locked`：零警告。
- `cargo test --offline --locked`：**146 项全过**。
- `cd ../dtk-gpui && cargo test --offline --locked -p widgets`：
  **357 项全过**（含 T36 新增单测）。
- `bash scripts/check.sh`：全部通过。
- `cargo clippy` 本机仍未安装组件，无法运行（门禁不要求）。

## 文档
- `docs/parity.md`：2.3 更新跨窗口合并、2.6 更新分屏拖动、新增 2.9 标签
  溢出滚动；新增「M9 已知差异收口记录」。
- `.relay/PLAN.md`：M9 关闭、焦点改为「项目完成」。
- `.relay/findings.md`：记录 occlude/flex wrapper/跨窗口/滚动换算四个坑。

## 环境与清理
- Xvfb :201、隔离 HOME/XDG 在 `~/tmp/dt-t34/`；验收后已 kill app、
  `xvfbctl stop`，并删除 `~/tmp/dt-t34`。
- dtk-gpui 工作区在本提交后为干净状态（`3db0d7f`）。
- 宿主 `~/.config/deepin/deepin-terminal/wininfo-config.conf` 仍有 T28 早期
  测试写入的 1538×900 / quake 185（无备份，见 HANDOFF-022）。

## 剩余已知差异（未纳入 M9）
- 标签高度 40/32（原版 36/24）；重命名“插入”在光标处追加；多窗口固定
  48px 偏移；远程端口文本域/密码 memory-only/平台文件框/窗口内叠层；
  主题取色板与系统跟随监听；雷神隐藏/动画/多桌面；桌面 89MB 手册未随包。
- 以上为记录项，不影响本轮三个边界的验收。
