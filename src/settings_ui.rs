// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! DSettingsDialog 的分组/选项描述与几何模型。
//!
//! 对照：
//! - `src/assets/other/default-config.json`：分组、键、类型、默认值、显隐；
//! - `src/settings/settings_translation.cpp` 与 `zh_CN` 翻译文件：中文文案；
//! - dtkwidget `private/settings/content.cpp`：内容区布局（顶级分组标题 +
//!   子分组标题 + 每项一行：标签 2/5、控件 3/5）、底部“恢复默认”；
//! - dtkwidget `private/settings/navigation.cpp`：190px 侧栏列出
//!   顶级/二级分组，选中后滚动到对应标题。
//!
//! 本模块只放“与 GPUI 无关”的静态描述与高度计算，便于单测覆盖
//! default-config.json 的全部选项；渲染在 `app.rs`。

/// 原版 `Navigation` 固定宽 190（navigation.cpp `setFixedWidth(190)`）。
pub const NAV_WIDTH: f32 = 190.0;
/// 对话框卡片宽/高：原版 `setMinimumWidth(680)` + 常用尺寸取整。
pub const DIALOG_WIDTH: f32 = 760.0;
pub const DIALOG_HEIGHT: f32 = 560.0;
/// 标题栏：原版 DSettingsDialog 顶部 DTitlebar 为 40px。
pub const HEADER_HEIGHT: f32 = 40.0;
/// 内容区左右边距（rightFrame 10 + contentFrame 右 10）。
pub const CONTENT_MARGIN: f32 = 10.0;
/// 顶级分组标题（ContentTitle T4 Medium）行高。
pub const TITLE_L1_HEIGHT: f32 = 32.0;
/// 子分组标题（T5 Medium）行高。
pub const TITLE_L2_HEIGHT: f32 = 24.0;
/// 标题与下一区块之间的间距（content.cpp `contentLayout->setSpacing(10)`）。
pub const BLOCK_GAP: f32 = 10.0;
/// 一行设置项的高度（控件 36 + 上下各 1）。
pub const ROW_HEIGHT: f32 = 38.0;

/// 顶级分组标题字号：dtkwidget `DFontSizeManager::T4`，应用字体 16px 时为 22。
pub const TITLE_L1_FONT_SIZE: f32 = 22.0;
/// 子分组标题字号：`T5`，应用字体 16px 时为 18。
pub const TITLE_L2_FONT_SIZE: f32 = 18.0;
/// 侧栏一级条目字号（navigationdelegate.cpp 绑定 `T4`）。
pub const NAV_L1_FONT_SIZE: f32 = 22.0;
/// 侧栏二级条目字号（沿用系统字体 `T6`）。
pub const NAV_L2_FONT_SIZE: f32 = 16.0;
/// 分组之间的留白（content.cpp 每组末尾 20px spacer + 10px 布局间距）。
pub const GROUP_GAP: f32 = 30.0;
/// 底部“恢复默认”区块高度（30px 上边距 + 按钮）。
pub const RESET_HEIGHT: f32 = 64.0;
/// 底部按钮宽度上限（content.cpp `setMaximumWidth(300)`）。
pub const RESET_MAX_WIDTH: f32 = 300.0;

/// 设置项控件类型（与原版 `type`/自定义 widget 一一对应）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// `slider`：`Dtk::Widget::DSlider`，20..100。
    OpacitySlider,
    /// `checkbox`：文字就是行标题。
    Checkbox,
    /// `fontcombobox`：等宽字体下拉。
    FontCombo,
    /// `spinbutton`：数值输入（NewDspinBox）。
    Spin { min: i32, max: i32, step: i32 },
    /// `tabformatedit` / `remotetabformatedit`：标题格式 + 插入菜单。
    TabTitle { remote: bool },
    /// `shortcut`：KeySequenceEdit（T20 接线编辑/冲突检测）。
    Shortcut,
    /// `buttongroup`：光标形状四选一。
    CursorShape,
    /// `lineedit`：普通文本输入。
    LineEdit,
    /// `combobox`：`advanced.window.use_on_starting`。
    WindowModeCombo,
    /// `shellconfigcombox`：/etc/shells 下拉。
    ShellCombo,
    /// `valslider`：雷神窗口动画速度（档位 2..=9，每档 50ms）。
    QuakeSlider,
}

/// 一个设置项。
#[derive(Clone, Copy, Debug)]
pub struct Row {
    /// DSettings 键（`<group>.<subgroup>.<option>`）。
    pub key: &'static str,
    pub label: &'static str,
    pub kind: RowKind,
}

/// 子分组（界面/标签标题/终端/标签页/其他/光标/滚动/窗口/Shell/Debuginfod）。
#[derive(Clone, Copy, Debug)]
pub struct Subgroup {
    pub key: &'static str,
    pub label: &'static str,
    pub rows: &'static [Row],
}

/// 顶级分组（基础设置/快捷键/高级设置）。
#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub key: &'static str,
    pub label: &'static str,
    pub subgroups: &'static [Subgroup],
}

const fn row(key: &'static str, label: &'static str, kind: RowKind) -> Row {
    Row { key, label, kind }
}

/// 快捷键行（默认值在 `config::defaults::SHORTCUTS`）。
const fn shortcut(key: &'static str, label: &'static str) -> Row {
    row(key, label, RowKind::Shortcut)
}

/// 原版 default-config.json 的完整分组/选项表（顺序一致）。
pub const GROUPS: &[Group] = &[
    Group {
        key: "basic",
        label: "基础设置",
        subgroups: &[
            Subgroup {
                key: "basic.interface",
                label: "界面",
                rows: &[
                    row("basic.interface.opacity", "透明度", RowKind::OpacitySlider),
                    row(
                        "basic.interface.blurred_background",
                        "背景模糊",
                        RowKind::Checkbox,
                    ),
                    row("basic.interface.font", "字体", RowKind::FontCombo),
                    row(
                        "basic.interface.font_size",
                        "字体大小",
                        RowKind::Spin {
                            min: 5,
                            max: 50,
                            step: 1,
                        },
                    ),
                ],
            },
            Subgroup {
                key: "basic.tab_title",
                label: "标签标题",
                rows: &[
                    row(
                        "basic.tab_title.tab_title_format",
                        "标签标题格式",
                        RowKind::TabTitle { remote: false },
                    ),
                    row(
                        "basic.tab_title.remote_tab_title_format",
                        "远程标签标题格式",
                        RowKind::TabTitle { remote: true },
                    ),
                ],
            },
        ],
    },
    Group {
        key: "shortcuts",
        label: "快捷键",
        subgroups: &[
            Subgroup {
                key: "shortcuts.terminal",
                label: "终端",
                rows: &[
                    shortcut("shortcuts.terminal.copy", "复制"),
                    shortcut("shortcuts.terminal.paste", "粘贴"),
                    shortcut("shortcuts.terminal.find", "查找"),
                    shortcut("shortcuts.terminal.zoom_in", "放大"),
                    shortcut("shortcuts.terminal.zoom_out", "缩小"),
                    shortcut("shortcuts.terminal.default_size", "默认大小"),
                    shortcut("shortcuts.terminal.select_all", "全选"),
                ],
            },
            Subgroup {
                key: "shortcuts.tab",
                label: "标签页",
                rows: &[
                    shortcut("shortcuts.tab.new_tab", "新建标签页"),
                    shortcut("shortcuts.tab.close_tab", "关闭标签页"),
                    shortcut("shortcuts.tab.close_other_tabs", "关闭其他标签页"),
                    shortcut("shortcuts.tab.previous_tab", "上一个标签页"),
                    shortcut("shortcuts.tab.next_tab", "下一个标签页"),
                    shortcut("shortcuts.tab.vertical_split", "纵向分屏"),
                    shortcut("shortcuts.tab.horionzal_split", "横向分屏"),
                    shortcut("shortcuts.tab.select_upper_workspace", "选择上面的工作区"),
                    shortcut("shortcuts.tab.select_lower_workspace", "选择下面的工作区"),
                    shortcut("shortcuts.tab.select_left_workspace", "选择左边的工作区"),
                    shortcut("shortcuts.tab.select_right_workspace", "选择右边的工作区"),
                    shortcut("shortcuts.tab.close_workspace", "关闭工作区"),
                    shortcut("shortcuts.tab.close_other_workspaces", "关闭其他工作区"),
                    shortcut("shortcuts.tab.switch_label_win_1", "切换到标签 1"),
                    shortcut("shortcuts.tab.switch_label_win_2", "切换到标签 2"),
                    shortcut("shortcuts.tab.switch_label_win_3", "切换到标签 3"),
                    shortcut("shortcuts.tab.switch_label_win_4", "切换到标签 4"),
                    shortcut("shortcuts.tab.switch_label_win_5", "切换到标签 5"),
                    shortcut("shortcuts.tab.switch_label_win_6", "切换到标签 6"),
                    shortcut("shortcuts.tab.switch_label_win_7", "切换到标签 7"),
                    shortcut("shortcuts.tab.switch_label_win_8", "切换到标签 8"),
                    shortcut("shortcuts.tab.switch_label_win_9", "切换到标签 9"),
                ],
            },
            Subgroup {
                key: "shortcuts.advanced",
                label: "其他",
                rows: &[
                    shortcut("shortcuts.advanced.switch_fullscreen", "全屏"),
                    shortcut("shortcuts.advanced.rename_title", "重命名标题"),
                    shortcut("shortcuts.advanced.custom_command", "自定义命令"),
                    shortcut("shortcuts.advanced.remote_management", "远程管理"),
                ],
            },
        ],
    },
    Group {
        key: "advanced",
        label: "高级设置",
        subgroups: &[
            Subgroup {
                key: "advanced.cursor",
                label: "光标",
                rows: &[
                    row(
                        "advanced.cursor.cursor_shape",
                        "光标风格",
                        RowKind::CursorShape,
                    ),
                    row(
                        "advanced.cursor.include_special_characters_in_double_click_selections",
                        "在双击选择中包含特殊字符",
                        RowKind::LineEdit,
                    ),
                    row(
                        "advanced.cursor.cursor_blink",
                        "光标闪烁",
                        RowKind::Checkbox,
                    ),
                    row(
                        "advanced.cursor.auto_copy_selection",
                        "选中文字时自动复制到剪切板",
                        RowKind::Checkbox,
                    ),
                    row(
                        "advanced.cursor.set_cursor_position",
                        "允许通过 Ctrl + 鼠标左键点击设置光标位置",
                        RowKind::Checkbox,
                    ),
                ],
            },
            Subgroup {
                key: "advanced.scroll",
                label: "滚动",
                rows: &[
                    row(
                        "advanced.scroll.history_size",
                        "历史记录大小",
                        RowKind::Spin {
                            min: 1000,
                            max: 10000,
                            step: 100,
                        },
                    ),
                    row(
                        "advanced.scroll.scroll_on_key",
                        "按键时滚动",
                        RowKind::Checkbox,
                    ),
                    row(
                        "advanced.scroll.scroll_on_output",
                        "输出时滚动",
                        RowKind::Checkbox,
                    ),
                    row(
                        "advanced.scroll.zoom_on_ctrl_scrollwheel",
                        "允许通过 Ctrl+滚轮缩放文本大小",
                        RowKind::Checkbox,
                    ),
                    row(
                        "advanced.scroll.opacity_on_ctrl_shift_updown",
                        "允许通过 Ctrl+Shift+Up/Down 调整透明度",
                        RowKind::Checkbox,
                    ),
                ],
            },
            Subgroup {
                key: "advanced.window",
                label: "窗口",
                rows: &[
                    row(
                        "advanced.window.use_on_starting",
                        "启动时使用",
                        RowKind::WindowModeCombo,
                    ),
                    row(
                        "advanced.window.auto_hide_raytheon_window",
                        "丢失焦点后隐藏雷神窗口",
                        RowKind::Checkbox,
                    ),
                    row(
                        "advanced.window.quake_window_animation_duration",
                        "雷神窗口动画速度",
                        RowKind::QuakeSlider,
                    ),
                    // gpterm 扩展（原版没有）：退出时保留现场，启动时恢复。
                    row(
                        "advanced.window.restore_session",
                        "启动时恢复上次的标签页与分屏",
                        RowKind::Checkbox,
                    ),
                ],
            },
            Subgroup {
                key: "advanced.shell",
                label: "Shell",
                rows: &[
                    row(
                        "advanced.shell.default_shell",
                        "Shell 配置",
                        RowKind::ShellCombo,
                    ),
                    row(
                        "advanced.shell.enable_ctrl_flow",
                        "禁用 Ctrl+S 和 Ctrl+Q 控制",
                        RowKind::Checkbox,
                    ),
                ],
            },
            Subgroup {
                key: "advanced.debuginfod",
                label: "Debuginfod",
                rows: &[
                    row(
                        "advanced.debuginfod.enable_debuginfod",
                        "提供调试信息资源的 HTTP 文件服务器",
                        RowKind::Checkbox,
                    ),
                    row(
                        "advanced.debuginfod.debuginfod_urls",
                        "debuginfod URLs",
                        RowKind::LineEdit,
                    ),
                ],
            },
        ],
    },
];

/// gpterm 在原版 default-config.json 之外追加的设置键。覆盖测试只放行这些
/// 键，其余仍与原版严格一一对应；新增扩展项时在这里登记。
#[cfg(test)]
pub const EXTENSION_KEYS: &[&str] = &["advanced.window.restore_session"];

/// 原版 `advanced.window.use_on_starting` 的 combobox items（settings.cpp）：
/// keys 与中文 values 一一对应。
pub const WINDOW_MODE_ITEMS: &[(&str, &str)] = &[
    ("window_normal", "正常窗口"),
    ("split_screen", "分屏"),
    ("window_maximum", "最大化"),
    ("fullscreen", "全屏"),
];

/// 光标形状 buttongroup（default-config.json `items`，无语义翻译）。
pub const CURSOR_SHAPE_GLYPHS: [&str; 4] = ["▐", "_", "|", "▂"];

/// 可见性条件：原版按 `hasComposite()` 隐藏透明度/背景模糊；debuginfod URLs
/// 跟随 enable_debuginfod（service.cpp showHide* 函数）。
#[derive(Clone, Copy, Debug)]
pub struct Visibility {
    pub composite: bool,
    pub debuginfod_urls: bool,
}

impl Visibility {
    fn row_visible(&self, row: &Row) -> bool {
        match row.kind {
            RowKind::OpacitySlider => self.composite,
            RowKind::Checkbox if row.key == "basic.interface.blurred_background" => {
                self.composite
            }
            RowKind::LineEdit if row.key == "advanced.debuginfod.debuginfod_urls" => {
                self.debuginfod_urls
            }
            _ => true,
        }
    }
}

/// 侧栏/滚动定位条目（顶级与二级分组）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavEntry {
    pub key: &'static str,
    pub label: &'static str,
    /// 1 = 顶级分组，2 = 子分组。
    pub level: u8,
    /// 内容区 y 偏移（滚动目标）。
    pub offset: f32,
}

/// 子分组布局。
#[derive(Clone, Debug)]
pub struct SubgroupLayout {
    pub subgroup: &'static Subgroup,
    pub height: f32,
    pub rows: Vec<&'static Row>,
}

/// 顶级分组布局。
#[derive(Clone, Debug)]
pub struct GroupLayout {
    pub group: &'static Group,
    pub height: f32,
    pub subgroups: Vec<SubgroupLayout>,
}

/// 内容区整体布局。
#[derive(Clone, Debug)]
pub struct Layout {
    pub groups: Vec<GroupLayout>,
    pub nav: Vec<NavEntry>,
    pub total_height: f32,
}

/// 按内容构建布局；`visible` 控制隐藏项是否占位。
pub fn layout(visible: Visibility) -> Layout {
    let mut groups = Vec::new();
    let mut nav = Vec::new();
    let mut y = 0.0f32;
    for group in GROUPS {
        let group_offset = y;
        nav.push(NavEntry {
            key: group.key,
            label: group.label,
            level: 1,
            offset: group_offset,
        });
        y += TITLE_L1_HEIGHT + BLOCK_GAP;
        let mut subgroups = Vec::new();
        for subgroup in group.subgroups {
            nav.push(NavEntry {
                key: subgroup.key,
                label: subgroup.label,
                level: 2,
                offset: y,
            });
            y += TITLE_L2_HEIGHT + BLOCK_GAP;
            let rows: Vec<&'static Row> = subgroup
                .rows
                .iter()
                .filter(|row| visible.row_visible(row))
                .collect();
            y += rows.len() as f32 * ROW_HEIGHT;
            subgroups.push(SubgroupLayout {
                subgroup,
                height: TITLE_L2_HEIGHT + BLOCK_GAP + rows.len() as f32 * ROW_HEIGHT,
                rows,
            });
        }
        let height = y - group_offset + GROUP_GAP;
        y += GROUP_GAP;
        groups.push(GroupLayout {
            group,
            height,
            subgroups,
        });
    }
    y += RESET_HEIGHT;
    Layout {
        groups,
        nav,
        total_height: y,
    }
}

/// 侧栏当前高亮项：按内容滚动偏移落在哪个分组标题之前判断。
/// `view_height` 用于原版“滚到底时高亮最后一个标题”的行为
/// （content.cpp：视口覆盖末尾标题时直接选它）。
pub fn nav_index_for_offset(nav: &[NavEntry], offset: f32, view_height: f32) -> usize {
    let mut current = 0;
    for (index, entry) in nav.iter().enumerate() {
        if entry.offset <= offset + 1.0 {
            current = index;
        } else {
            break;
        }
    }
    if let Some(last) = nav.last() {
        if offset + view_height >= last.offset + 1.0 {
            current = nav.len() - 1;
        }
    }
    current
}

/// 快捷键页所有行的 DSettings 键（T20 创建/同步 KeySequenceEdit 用）。
pub fn shortcut_keys() -> Vec<&'static str> {
    let mut keys = Vec::new();
    for group in GROUPS {
        for subgroup in group.subgroups {
            for row in subgroup.rows {
                if row.kind == RowKind::Shortcut {
                    keys.push(row.key);
                }
            }
        }
    }
    keys
}

/// 所有会写进 `config.conf` 的 DSettings 键（`hide` 的主题项也列在这里，
/// 供覆盖测试确认原版 JSON 的每个 option 都有落点）。
#[cfg(test)]
pub fn all_option_keys() -> Vec<&'static str> {
    let mut keys = vec![
        "basic.interface.theme",
        "basic.interface.expand_theme",
        "shortcuts.advanced.display_shortcuts",
    ];
    for group in GROUPS {
        for subgroup in group.subgroups {
            for row in subgroup.rows {
                keys.push(row.key);
            }
        }
    }
    keys
}

// ---------------------------------------------------------------------------
// 「集成」动态分组（gpterm 扩展，不属于原版 DSettings）
// ---------------------------------------------------------------------------

/// 「集成」分组标题（侧栏与内容区共用）。
pub const INTEGRATION_GROUP_LABEL: &str = "集成";
/// 集成子分组标题。
pub const INTEGRATION_SUBGROUP_LABEL: &str = "Herdr";

/// 侧栏导航 = 原版分组 + 追加在内容末尾的「集成」大项。
///
/// 集成组渲染在原版分组之后、「恢复默认」之前，所以它的偏移是
/// [`Layout::total_height`] 去掉底部按钮区。
pub fn nav_entries(layout: &Layout) -> Vec<NavEntry> {
    let mut nav = layout.nav.clone();
    nav.push(NavEntry {
        key: "integration",
        label: INTEGRATION_GROUP_LABEL,
        level: 1,
        offset: layout.total_height - RESET_HEIGHT,
    });
    nav
}

/// 集成页一行的类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegrationRowKind {
    /// 开关（复选框）。
    Toggle,
    /// 只读状态。
    Status,
}

/// 集成页的一行（内容随运行状态变化，故不是 `&'static Row`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegrationRow {
    pub kind: IntegrationRowKind,
    pub label: String,
    pub detail: String,
    pub checked: bool,
}

/// 集成页行模型：启用开关 + 当前状态。
pub fn integration_rows(enabled: bool, status: &str) -> Vec<IntegrationRow> {
    vec![
        IntegrationRow {
            kind: IntegrationRowKind::Toggle,
            label: "启用 Herdr 集成".to_string(),
            detail: "终端启动时在独立标签中打开 herdr".to_string(),
            checked: enabled,
        },
        IntegrationRow {
            kind: IntegrationRowKind::Status,
            label: "状态".to_string(),
            detail: status.to_string(),
            checked: false,
        },
    ]
}

/// 集成分组高度：顶级标题 + 子分组标题 + 行 + 组间距（与 [`layout`] 同一口径）。
pub fn integration_group_height(rows: usize) -> f32 {
    TITLE_L1_HEIGHT
        + BLOCK_GAP
        + TITLE_L2_HEIGHT
        + BLOCK_GAP
        + rows as f32 * ROW_HEIGHT
        + GROUP_GAP
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_config() -> serde_json::Value {
        let text = include_str!("../assets/default-config.json");
        serde_json::from_str(text).expect("解析原版 default-config.json")
    }

    /// 递归收集 JSON 里所有 option 的完整键。
    fn json_keys(value: &serde_json::Value, prefix: &str, out: &mut Vec<String>) {
        let key = value
            .get("key")
            .and_then(|k| k.as_str())
            .unwrap_or_default();
        let path = if prefix.is_empty() {
            key.to_string()
        } else {
            format!("{prefix}.{key}")
        };
        if let Some(options) = value.get("options").and_then(|o| o.as_array()) {
            for option in options {
                let option_key = option
                    .get("key")
                    .and_then(|k| k.as_str())
                    .unwrap_or_default();
                out.push(format!("{path}.{option_key}"));
            }
        }
        if let Some(groups) = value.get("groups").and_then(|g| g.as_array()) {
            for group in groups {
                json_keys(group, &path, out);
            }
        }
    }

    #[test]
    fn settings_ui_covers_every_default_config_option() {
        let json = default_config();
        let mut keys = Vec::new();
        json_keys(&json, "", &mut keys);
        assert!(!keys.is_empty(), "default-config.json 应包含设置项");
        let ui = all_option_keys();
        let mut missing: Vec<&str> = keys
            .iter()
            .map(|k| k.as_str())
            .filter(|key| !ui.contains(key))
            .collect();
        missing.sort();
        assert!(missing.is_empty(), "界面缺少设置项: {missing:?}");
        // 反向：界面里不应出现 JSON 没有的键（gpterm 扩展键除外）。
        let mut extra: Vec<&str> = ui
            .iter()
            .copied()
            .filter(|key| !EXTENSION_KEYS.contains(key))
            .filter(|key| !keys.iter().any(|k| k == key))
            .collect();
        extra.sort();
        assert!(extra.is_empty(), "界面存在 JSON 之外的键: {extra:?}");
    }

    #[test]
    fn settings_ui_defaults_match_default_config() {
        let json = default_config();
        assert_eq!(json["groups"][0]["groups"][0]["options"][0]["default"], 100);
        assert_eq!(
            json["groups"][0]["groups"][0]["options"][1]["default"],
            "false"
        );
        assert_eq!(
            json["groups"][0]["groups"][0]["options"][2]["default"],
            "Noto Sans Mono"
        );
        assert_eq!(json["groups"][0]["groups"][0]["options"][3]["default"], 11);
        assert_eq!(
            json["groups"][0]["groups"][1]["options"][0]["default"],
            "%w"
        );
        assert_eq!(
            json["groups"][0]["groups"][1]["options"][1]["default"],
            "%U%h"
        );
        // 默认值常量与 JSON 一致。
        assert_eq!(crate::config::defaults::OPACITY, 100);
        assert_eq!(crate::fonts::DEFAULT_FONT_SIZE, 11);
        assert_eq!(crate::config::defaults::TAB_TITLE_FORMAT, "%w");
        assert_eq!(crate::config::defaults::SPECIAL_CHARACTERS, ":@-./_~");
        assert_eq!(crate::config::defaults::HISTORY_SIZE, 5000);
        assert_eq!(crate::config::defaults::QUAKE_ANIMATION_DURATION, 9);
        assert_eq!(
            crate::config::defaults::DEBUGINFOD_URLS,
            "https://debuginfod.deepin.com"
        );
    }

    #[test]
    fn settings_ui_layout_skips_hidden_rows() {
        let full = layout(Visibility {
            composite: true,
            debuginfod_urls: true,
        });
        let no_effects = layout(Visibility {
            composite: false,
            debuginfod_urls: false,
        });
        // 无合成器少两项（透明度/背景模糊）；关闭 debuginfod 少 URLs 一项。
        assert_eq!(
            full.total_height - no_effects.total_height,
            3.0 * ROW_HEIGHT
        );
        // 导航顺序：基础设置/界面/标签标题/快捷键/终端/标签页/其他/高级设置/…
        assert_eq!(full.nav[0].key, "basic");
        assert_eq!(full.nav[0].level, 1);
        assert_eq!(full.nav[1].key, "basic.interface");
        assert_eq!(full.nav[1].level, 2);
        assert_eq!(full.nav[2].key, "basic.tab_title");
        assert_eq!(full.nav[3].key, "shortcuts");
        assert_eq!(full.nav.last().unwrap().key, "advanced.debuginfod");
        // 偏移严格递增。
        assert!(full.nav.windows(2).all(|w| w[0].offset < w[1].offset));
    }

    #[test]
    fn settings_ui_nav_lookup_uses_offsets() {
        let layout = layout(Visibility {
            composite: true,
            debuginfod_urls: true,
        });
        let nav = layout.nav.as_slice();
        assert_eq!(nav_index_for_offset(nav, 0.0, 0.0), 0);
        let tab = nav
            .iter()
            .position(|entry| entry.key == "shortcuts.tab")
            .unwrap();
        assert_eq!(nav_index_for_offset(nav, nav[tab].offset + 1.0, 0.0), tab);
        assert_eq!(
            nav_index_for_offset(nav, f32::MAX, 0.0),
            nav.len() - 1
        );
    }

    #[test]
    fn settings_ui_nav_includes_integration_at_content_end() {
        let layout = layout(Visibility {
            composite: true,
            debuginfod_urls: true,
        });
        let nav = nav_entries(&layout);
        let last = nav.last().unwrap();
        assert_eq!(last.key, "integration");
        assert_eq!(last.label, INTEGRATION_GROUP_LABEL);
        assert_eq!(last.level, 1);
        // 集成组起点 = 所有原版分组之后、恢复默认按钮之前。
        assert_eq!(last.offset, layout.total_height - RESET_HEIGHT);

        // 内容比视口长得多：滚到底时视口覆盖集成标题，应高亮它。
        let view_height = 500.0;
        let content_height =
            layout.total_height + integration_group_height(2);
        let max_offset = content_height - view_height;
        assert!(max_offset < last.offset, "集成标题滚不到顶部");
        assert_eq!(
            nav_index_for_offset(&nav, max_offset, view_height),
            nav.len() - 1
        );
    }

    #[test]
    fn integration_rows_reflect_state() {
        let rows = integration_rows(false, "未启用");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, IntegrationRowKind::Toggle);
        assert!(!rows[0].checked);
        assert_eq!(rows[1].detail, "未启用");

        let rows = integration_rows(true, "运行中");
        assert!(rows[0].checked);
        assert_eq!(rows[1].detail, "运行中");
    }

    #[test]
    fn integration_group_height_matches_layout_math() {
        assert_eq!(
            integration_group_height(0),
            TITLE_L1_HEIGHT + BLOCK_GAP + TITLE_L2_HEIGHT + BLOCK_GAP + GROUP_GAP
        );
        assert_eq!(
            integration_group_height(2) - integration_group_height(1),
            ROW_HEIGHT
        );
    }
}
