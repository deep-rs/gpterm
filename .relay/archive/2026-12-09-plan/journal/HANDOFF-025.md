# HANDOFF-025（最终交接）
会话：sess_e0b4e55f…  日期：2026-12-05  基线：`main` @ ad45489（T33 收尾随本提交入库）

## 一句话状态
**项目完成**：M1–M8 全部里程碑 done，T1–T33 全部任务 done，无待办。
`docs/parity.md` 所有功能行 ✅（仅「已知重点差异」保留为记录）；
`scripts/check.sh` 全过（零警告 + 144 单测 + 版本/桌面门禁）。

## T33 完成内容
- 清理：删除 `~/tmp/dt-headless`、`~/tmp/dt-t10`…`dt-t23`、`dt-t32`、
  `~/tmp/dtk-ts`（其中 dt-t22v 的 gvfs/portal fuse 挂载先 kill 进程再卸载）；
  删除 `debian/deepin-terminal/`、`debian/.debhelper/` 生成树；
  保留交付物 `/home/ut003403@uos/work/deeprs/deepin-terminal_6.6.0_amd64.deb`
  （9.2MB / Installed-Size 约 35MB）。
- README：更新到完成态——M1–M7 已完成/M8 收尾、功能与数据兼容、
  中英 i18n、6.6.0 deb、CLI 全选项说明、源码目录（i18n/plugins/settings_ui/
  window/titles/single_instance/quake）、远程密码已知差异。
- 文档：PLAN 勾掉 T32/T33，焦点改为「全部完成」；parity 6.3 ✅ + T32 记录。
- 门禁：`cargo build --offline --locked`、`cargo test --offline --locked`
  （144 项）、`bash scripts/check.sh` 全过。本机未安装 clippy 组件，
  `cargo clippy` 不可用（门禁不要求）。

## 交付物与验证
- 源码：`main` 分支最新提交（T33 文档提交之后）。
- deb：`../deepin-terminal_6.6.0_amd64.deb`；安装冒烟证据见 parity 6.4。
- 功能矩阵与证据：`docs/parity.md`（六章 + 已知差异 + T31/T32 回归记录）。
- 快速门禁：`bash scripts/check.sh`。
- 运行：`cargo run --offline --locked`（需 sibling `../dtk-gpui`）。

## 依赖仓库
- **dtk-gpui（sibling）已提交 `9a80457`**：可编辑组合框
  `EditableComboBox/EditableComboBoxState`（远程管理高级页使用）与关于页
  zh-CN tips（版本/主页/描述/致谢/协议）。该仓库工作区已干净，迁到干净环境时
  需保证 dtk-gpui ≥ `9a80457`。
- 宿主 `~/.config/deepin/deepin-terminal/wininfo-config.conf` 仍有 T28 早期测试
  写入的 1538×900 / quake 185（无备份，见 HANDOFF-022）；不影响功能。

## 已知差异（均为记录项，非阻塞）
- 配置/CLI/多窗口/编码 sz-rz/主题/远程管理/自定义命令/快捷键的差异见
  `docs/parity.md`「已知重点差异」第 1–9 条；无新增未记录差异。
- 分屏线不可拖动、跨窗口拖入合并、标签溢出滚动箭头等为原版行为未实现项，
  已逐条记录（parity 2.3/2.6 等）。
- 英文界面 About 描述较长，在 DTK 固定 540×290 卡片内需滚动查看（原版同尺寸）。

## 后续（非本项目范围）
- 如需继续：先提交 dtk-gpui 的未提交改动；再按 parity 已知差异逐项决定是否
  补分屏拖拽/跨窗口合并等 P2 项。当前计划链已完成，无需再开接力会话。
