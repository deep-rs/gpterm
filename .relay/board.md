# 看板：deepin-terminal

- 状态：active · 阶段：execute
- 当前里程碑：M1
- 任务进度：2/33 done（6%）
- 门禁：proposal approved · plan approved
- 心跳：33s 前 · 渲染：2026-12-03 14:57:02

## 任务

| ID | 任务 | 状态 | 里程碑 | 认领 | 尝试 | 审计 |
|----|------|------|--------|------|------|------|
| T1 | 初始化 git 仓库、.gitignore 与源码基线提交 | done | M1 | - | 1 | none |
| T2 | 补齐 README、AGENTS 与功能对照矩阵 docs/parity.md | done | M1 | - | 1 | none |
| T3 | 统一版本号到 6.6.0（Cargo/debian/About） | todo | M1 | - | 0 | none |
| T4 | 补齐 src/*.rs 的 SPDX 许可头与 2026 版权年份 | todo | M1 | - | 0 | none |
| T5 | 清理编译警告并建立 scripts/check.sh 本地门禁 | todo | M1 | - | 0 | none |
| T6 | 建立原版配置 fixtures 与兼容性测试骨架 | todo | M2 | - | 0 | none |
| T7 | 配置解析兼容 DSettings 点号段/斜杠段并保留未知键 | todo | M2 | - | 0 | none |
| T8 | server-config.conf INI 分组与自定义命令配置双向兼容 | todo | M2 | - | 0 | none |
| T9 | customTheme.colorscheme/expand_theme 与 wininfo 窗口状态兼容 | todo | M2 | - | 0 | none |
| T10 | 实现进程退出、自动关闭与 keep-open 语义 | todo | M3 | - | 0 | none |
| T11 | 重写搜索：全历史匹配、上一个/下一个回滚定位与高亮 | todo | M3 | - | 0 | none |
| T12 | 光标形状/闪烁/初始位置、历史行数动态调整与鼠标滚轮上报 | todo | M3 | - | 0 | none |
| T13 | 不透明度与背景模糊真实生效（联动 dtk-gpui 窗口能力） | todo | M3 | - | 0 | none |
| T14 | 终端右键菜单全项对齐（打开/文件管理器/编码/上传下载入口等） | todo | M3 | - | 0 | none |
| T15 | 字体选择器与字体/字号/行高按原版规则生效 | todo | M3 | - | 0 | none |
| T16 | TabBar 对齐：拖拽排序、拖出成新窗口、右键菜单与内联重命名 | todo | M4 | - | 0 | none |
| T17 | 分屏/工作区四方向焦点与关闭语义对齐 | todo | M4 | - | 0 | none |
| T18 | 窗口模式与几何持久化对齐（normal/max/fullscreen/splitscreen） | todo | M4 | - | 0 | none |
| T19 | DSettingsDialog 等价设置界面：补齐全部设置项与布局 | todo | M5 | - | 0 | none |
| T20 | 快捷键管理器：查看/修改/冲突检测/恢复默认 | todo | M5 | - | 0 | none |
| T21 | 主题系统对齐：跟随系统/浅深/10 内置/自定义主题编辑与预览 | todo | M5 | - | 0 | none |
| T22 | 右侧插件面板框架与搜索（对齐 CommonPanel/PageSearchBar） | todo | M6 | - | 0 | none |
| T23 | 远程管理 1:1：分组/搜索/增删改/认证字段/连接命令 | todo | M6 | - | 0 | none |
| T24 | 自定义命令 1:1：分组/搜索/增删改/执行目标 | todo | M6 | - | 0 | none |
| T25 | DBus 单实例、参数转发与 dsg-terminal-exec:// 协议 | todo | M7 | - | 0 | none |
| T26 | CLI 全选项对齐（-w/--work-directory、-m、-C、-q、--keep-open） | todo | M7 | - | 0 | none |
| T27 | 雷神窗口（Quake mode）对齐 | todo | M7 | - | 0 | none |
| T28 | 编码切换与 sz/rz 上传下载流程 | todo | M7 | - | 0 | none |
| T29 | 桌面集成：.desktop MimeType、DBus service、图标/配色安装 | todo | M7 | - | 0 | none |
| T30 | 构建 6.6.0 deb 并完成安装冒烟 | todo | M8 | - | 0 | none |
| T31 | 全量 parity 回归与关键界面截图对照 | todo | M8 | - | 0 | none |
| T32 | 中英 i18n 接入，去除硬编码文案 | todo | M8 | - | 0 | none |
| T33 | 收尾：清理警告、更新文档与最终交接 | todo | M8 | - | 0 | none |

## 最近轮次

（尚无执行记录）

## 审计结论

（尚无审计轮）

## 会话

- #1 `sess_4dd6e03f-9510-40eb-a77b-06eaef883842` done 交接 .relay/journal/HANDOFF-001.md
- #2 `sess_de11347c-886c-45d2-9322-dde05838064f` active 交接 -
- #3 `sess_64c93842-cd43-48ae-99f0-22db380fea1c` active 交接 -
