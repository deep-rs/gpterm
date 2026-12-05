// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 右侧插件面板与页面查找栏的纯逻辑（无 GPUI 依赖，便于单测）。
//!
//! 对照原版 6.5.22：
//! - `views/rightpanel.cpp`：面板宽 260、滑入/滑出 250ms OutQuad。
//! - `views/commonpanel.cpp`：搜索框 + 列表 + 底部按钮的通用布局。
//! - `remotemanage/*`、`customcommand/*`：条目模型与搜索匹配。
//! - `views/listview.cpp` 的 `comparator`：按 `ItemFuncType` 降序排序
//!   （GroupLabel=3 → Group=2 → ItemLabel=1 → Item=0），同类型按
//!   `QString::compare` 升序。
//! - `views/pagesearchbar.cpp`：382×62 浮动查找栏（含 6px 阴影边距）。

use crate::config::{CommandConfig, ServerConfig};
use crate::shortcuts;

/// 原版 `RightPanel::setFixedWidth(260)`。
pub const PANEL_WIDTH: f64 = 260.0;
/// `RightPanel::showAnim/hideAnim`：250ms `QEasingCurve::OutQuad`。
pub const PANEL_ANIM_MS: u64 = 250;
/// `RemoteManagementTopPanel`/`CustomCommandTopPanel`：页内切换 300ms。
pub const PAGE_ANIM_MS: u64 = 300;
/// `Utils` 的 `SPACEWIDTH`/`SPACEHEIGHT`。
pub const SPACE: f64 = 10.0;
/// `COMMONHEIGHT`（普通模式按钮/搜索框高度）。
pub const COMMON_HEIGHT: f64 = 36.0;
/// `ListView::ItemWidget` 的固定宽度（6.5.22；6.5.40 才改为自适应）。
pub const ITEM_WIDTH: f64 = 220.0;
/// 普通模式条目高度（`s_ItemHeight`）。
pub const ITEM_HEIGHT: f64 = 60.0;
/// 紧凑模式条目高度（`s_ItemHeightCompact`）。
pub const ITEM_HEIGHT_COMPACT: f64 = 52.0;
/// “分组/服务器”标签行高度。
pub const LABEL_HEIGHT: f64 = 40.0;
/// `ITEMWIDTH`（`Utils::getElidedText` 的像素上限）。
pub const TEXT_MAX_WIDTH: f64 = 140.0;
/// PageSearchBar 总尺寸（含 6px 阴影边距）。
pub const FIND_BAR_WIDTH: f64 = 382.0;
pub const FIND_BAR_HEIGHT: f64 = 62.0;
/// 6.5.22 的浮动查找栏没有大小写开关：QTermWidget 搜索固定大小写敏感。
pub const FIND_CASE_SENSITIVE: bool = true;

/// 右侧插件类型（原版 `PLUGIN_TYPE_REMOTEMANAGEMENT` / `PLUGIN_TYPE_CUSTOMCOMMAND`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginKind {
    Remote,
    Commands,
}

impl PluginKind {
    /// 管理页标题栏/空态用的文案。
    pub fn empty_text(self) -> &'static str {
        match self {
            PluginKind::Remote => "未添加服务器",
            PluginKind::Commands => "未添加自定义命令",
        }
    }
}

/// `CommonPanel` 的当前页：主列表页或搜索结果页。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelPage {
    Manage,
    Search { filter: String },
}

/// 列表条目类型。数值与原版 `ItemFuncType` 一致，用于降序排序。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemKind {
    Item = 0,
    ItemLabel = 1,
    Group = 2,
    GroupLabel = 3,
}

/// 一个列表条目（`ItemWidget`）：第一行 + 第二行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelItem {
    pub kind: ItemKind,
    pub title: String,
    pub subtitle: String,
}

impl PanelItem {
    fn label(kind: ItemKind, title: &str) -> Self {
        Self {
            kind,
            title: title.to_string(),
            subtitle: String::new(),
        }
    }

    fn server(name: &str, user: &str, address: &str) -> Self {
        Self {
            kind: ItemKind::Item,
            title: name.to_string(),
            subtitle: format!("{user}@{address}"),
        }
    }

    fn group(name: &str, count: usize) -> Self {
        Self {
            kind: ItemKind::Group,
            // 原版没有 tr()：中文界面也显示英文单数 "1 server"。
            subtitle: format!("{count} server"),
            title: name.to_string(),
        }
    }

    fn command(name: &str, shortcut: &str) -> Self {
        Self {
            kind: ItemKind::Item,
            title: name.to_string(),
            // 原版 `Utils::converDownToUp`：Shift 组合显示上档符号。
            subtitle: shortcuts::display_shortcut(shortcut),
        }
    }
}

/// 原版 `ServerConfigManager::fillManagePanel`：分组标签 + 分组 + 服务器标签 +
/// 未分组服务器（已分组的服务器只出现在分组页/搜索结果里）。
pub fn remote_manage_items(cfg: &ServerConfig) -> Vec<PanelItem> {
    let mut items = vec![PanelItem::label(ItemKind::GroupLabel, "分组")];
    for (group, count) in group_counts(cfg) {
        items.push(PanelItem::group(&group, count));
    }
    items.push(PanelItem::label(ItemKind::ItemLabel, "服务器"));
    for server in cfg.servers.iter().filter(|server| server.group.is_empty()) {
        items.push(PanelItem::server(&server.name, &server.user, &server.address));
    }
    sort_items(&mut items);
    items
}

/// 原版 `ServerConfigManager::fillSearchPanel`：
/// - 全局搜索：组名、服务器名/用户名/地址任一包含过滤词（忽略大小写）；
/// - 组内搜索（`group = Some`）：只在该分组内匹配服务器。
///
/// 结果按 Group（2）→ Item（0）排列，同类型按标题升序。
pub fn remote_search_items(
    cfg: &ServerConfig,
    filter: &str,
    group: Option<&str>,
) -> Vec<PanelItem> {
    let mut items = Vec::new();
    if let Some(group) = group {
        for server in cfg
            .servers
            .iter()
            .filter(|server| server.group == group)
            .filter(|server| server_matches(server, filter))
        {
            items.push(PanelItem::server(&server.name, &server.user, &server.address));
        }
        sort_items(&mut items);
        return items;
    }
    for (group, count) in group_counts(cfg)
        .into_iter()
        .filter(|(name, _)| contains_ignore_case(name, filter))
    {
        items.push(PanelItem::group(&group, count));
    }
    for server in cfg
        .servers
        .iter()
        .filter(|server| server_matches(server, filter))
    {
        items.push(PanelItem::server(&server.name, &server.user, &server.address));
    }
    sort_items(&mut items);
    items
}

/// 原版 `ShortcutManager::fillCommandListData`（无过滤词）：全部命令，按名称升序。
pub fn command_items(cfg: &CommandConfig) -> Vec<PanelItem> {
    let mut items: Vec<PanelItem> = cfg
        .commands
        .iter()
        .map(|command| PanelItem::command(&command.name, &command.shortcut))
        .collect();
    sort_items(&mut items);
    items
}

/// 原版过滤规则：名称、命令文本、快捷键（`QKeySequence::toString()`）任一包含
/// 过滤词（忽略大小写）。
pub fn command_search_items(cfg: &CommandConfig, filter: &str) -> Vec<PanelItem> {
    let mut items: Vec<PanelItem> = cfg
        .commands
        .iter()
        .filter(|command| {
            contains_ignore_case(&command.name, filter)
                || contains_ignore_case(&command.command, filter)
                || contains_ignore_case(&command.shortcut, filter)
        })
        .map(|command| PanelItem::command(&command.name, &command.shortcut))
        .collect();
    sort_items(&mut items);
    items
}

/// 按原版 `ListView` 的 comparator 排序：类型降序、同类型标题升序。
/// 构造顺序不保证显示顺序（原版 `getWidgetIndex` 每次插入都重排）。
pub fn sort_items(items: &mut [PanelItem]) {
    items.sort_by(|a, b| {
        b.kind
            .cmp(&a.kind)
            .then_with(|| a.title.cmp(&b.title))
    });
}

/// 原版搜索结果页标题：`QString("%1：%2").arg(tr("Search"), showText)`。
pub fn search_label(filter: &str) -> String {
    format!("搜索：{filter}")
}

/// 原版搜索结果标签颜色（带 40% alpha 的硬编码 RGB，随明暗切换）。
pub fn search_label_color(dark: bool) -> gpui_kit::Hsla {
    let rgba = if dark {
        gpui_kit::rgba(0xC0C6D4_66)
    } else {
        gpui_kit::rgba(0x555555_66)
    };
    rgba.into()
}

/// `QEasingCurve::OutQuad`：`1 - (1-t)^2`。
pub fn ease_out_quad(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// 分组名 → 组内服务器数量。`ServerConfig.groups` 里可能留着空分组。
fn group_counts(cfg: &ServerConfig) -> std::collections::BTreeMap<String, usize> {
    let mut groups: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for group in &cfg.groups {
        groups.entry(group.clone()).or_insert(0);
    }
    for server in &cfg.servers {
        if !server.group.is_empty() {
            *groups.entry(server.group.clone()).or_insert(0) += 1;
        }
    }
    groups
}

fn server_matches(server: &crate::config::ServerEntry, filter: &str) -> bool {
    contains_ignore_case(&server.name, filter)
        || contains_ignore_case(&server.user, filter)
        || contains_ignore_case(&server.address, filter)
}

/// `QString::contains(..., Qt::CaseInsensitive)` 的近似：两边先小写。
fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CommandEntry, ServerEntry};

    fn server(name: &str, user: &str, address: &str, group: &str) -> ServerEntry {
        ServerEntry {
            name: name.to_string(),
            user: user.to_string(),
            address: address.to_string(),
            group: group.to_string(),
            ..ServerEntry::default()
        }
    }

    fn servers() -> ServerConfig {
        ServerConfig {
            servers: vec![
                server("web server", "admin", "10.0.0.5", "web group"),
                server("db server", "admin", "10.0.0.6", "web group"),
                server("nas server", "root", "192.168.1.123", ""),
            ],
            groups: vec!["web group".to_string(), "empty group".to_string()],
        }
    }

    #[test]
    fn manage_items_match_original_order_and_labels() {
        let items = remote_manage_items(&servers());
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "分组",
                "empty group",
                "web group",
                "服务器",
                "nas server"
            ]
        );
        assert_eq!(items[0].kind, ItemKind::GroupLabel);
        assert_eq!(items[1].kind, ItemKind::Group);
        assert_eq!(items[1].subtitle, "0 server");
        assert_eq!(items[2].subtitle, "2 server");
        assert_eq!(items[3].kind, ItemKind::ItemLabel);
        // 已分组服务器不出现在管理页（原版只在分组页显示）。
        assert!(!titles.contains(&"web server"));
        assert!(!titles.contains(&"db server"));
    }

    #[test]
    fn search_matches_group_server_fields_case_insensitively() {
        let cfg = servers();
        let items = remote_search_items(&cfg, "SERVER", None);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        // 组名不含 "server"，只有三个服务器命中；同类型按标题升序。
        assert_eq!(titles, ["db server", "nas server", "web server"]);

        // 组名本身也参与匹配（Group 类型排在 Item 前）。
        let items = remote_search_items(&cfg, "GROUP", None);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["empty group", "web group"]);

        // 用户名/地址也参与匹配。
        let items = remote_search_items(&cfg, "192.168.1", None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "nas server");
        assert_eq!(items[0].subtitle, "root@192.168.1.123");
    }

    #[test]
    fn group_search_only_returns_servers_in_that_group() {
        let cfg = servers();
        let items = remote_search_items(&cfg, "server", Some("web group"));
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["db server", "web server"]);
        // 组内搜索不再返回分组条目。
        assert!(items.iter().all(|item| item.kind == ItemKind::Item));
    }

    #[test]
    fn command_search_matches_name_command_and_shortcut() {
        let cfg = CommandConfig {
            commands: vec![
                CommandEntry {
                    name: "list files".to_string(),
                    command: "ls -la".to_string(),
                    shortcut: "Ctrl+Shift+L".to_string(),
                },
                CommandEntry {
                    name: "ping host".to_string(),
                    command: "ping -c 4 127.0.0.1".to_string(),
                    shortcut: String::new(),
                },
            ],
        };
        assert_eq!(command_items(&cfg).len(), 2);
        let by_name = command_search_items(&cfg, "PING");
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].title, "ping host");
        let by_command = command_search_items(&cfg, "ls -");
        assert_eq!(by_command[0].title, "list files");
        let by_shortcut = command_search_items(&cfg, "shift+l");
        assert_eq!(by_shortcut[0].subtitle, "Ctrl+Shift+L");
    }

    #[test]
    fn sort_matches_listview_comparator() {
        let mut items = vec![
            PanelItem::label(ItemKind::ItemLabel, "服务器"),
            PanelItem::server("b", "u", "h"),
            PanelItem::group("g", 1),
            PanelItem::label(ItemKind::GroupLabel, "分组"),
            PanelItem::server("a", "u", "h"),
        ];
        sort_items(&mut items);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["分组", "g", "服务器", "a", "b"]);
    }

    #[test]
    fn easing_matches_out_quad() {
        assert_eq!(ease_out_quad(0.0), 0.0);
        assert_eq!(ease_out_quad(1.0), 1.0);
        assert!((ease_out_quad(0.5) - 0.75).abs() < 1e-6);
        assert_eq!(ease_out_quad(-1.0), 0.0);
        assert_eq!(ease_out_quad(2.0), 1.0);
    }
}
