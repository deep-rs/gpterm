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
/// 原版 `LISTMINHEIGHT`（`common/utils.h`）：雷神窗显示编码/查找等面板前的最小高度。
pub const LIST_MIN_HEIGHT: f64 = 222.0;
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
/// `PageSearchBar` 总尺寸（含 6px 阴影边距）。
pub const FIND_BAR_WIDTH: f64 = 382.0;
pub const FIND_BAR_HEIGHT: f64 = 62.0;
/// 分组页搜索框固定宽度（原版 `GROUPSEARCHWIDTH 172`）。
pub const GROUP_SEARCH_WIDTH: f64 = 172.0;
/// 6.5.22 的浮动查找栏没有大小写开关：QTermWidget 搜索固定大小写敏感。
pub const FIND_CASE_SENSITIVE: bool = true;

/// `ServerConfigOptDlg` 服务器名长度上限（`MAX_NAME_LEN`）。
pub const MAX_SERVER_NAME_LEN: usize = 32;
/// 自定义命令名长度上限（原版共用 `MAX_NAME_LEN`）。
pub const MAX_COMMAND_NAME_LEN: usize = 32;
/// `GroupConfigOptDlg` 分组名长度上限。
pub const MAX_GROUP_NAME_LEN: usize = 30;
/// 服务器对话框宽度（原版 `resize(459, ...)`）。
pub const SERVER_DIALOG_WIDTH: f64 = 459.0;
/// 服务器对话框收起高级选项时的高度（原版 392）。
pub const SERVER_DIALOG_HEIGHT: f64 = 392.0;
/// 展开高级选项、添加模式高度（原版 630）。
pub const SERVER_DIALOG_HEIGHT_ADVANCED_ADD: f64 = 630.0;
/// 展开高级选项、编辑模式高度（原版 670）。
pub const SERVER_DIALOG_HEIGHT_ADVANCED_EDIT: f64 = 670.0;
/// 分组对话框宽度（DAbstractDialog 默认宽度 380，条目宽 360）。
pub const GROUP_DIALOG_WIDTH: f64 = 380.0;
/// 分组对话框服务器列表最大高度（原版 `setMaximumHeight(240)`）。
pub const GROUP_DIALOG_LIST_HEIGHT: f64 = 240.0;
/// 自定义命令对话框宽度（原版 `m_iFixedWidth = 459`）。
pub const COMMAND_DIALOG_WIDTH: f64 = 459.0;
/// 添加命令对话框高度（原版 `m_iFixedHeightAddSize = 262`，非紧凑）。
pub const COMMAND_DIALOG_HEIGHT_ADD: f64 = 262.0;
/// 编辑命令对话框高度（多出 34px 的“删除命令”链接，原版 296）。
pub const COMMAND_DIALOG_HEIGHT_EDIT: f64 = 296.0;

/// `ServerConfigOptDlg::getTextCodec` 的固定编码列表（`Utils::encodeList`，
/// 按国家/语言排列；保留全部，Qt 下按可用 codec 过滤的步骤不影响取值）。
pub const ENCODINGS: &[&str] = &[
    "UTF-8",
    "GB18030",
    "GB2312",
    "GBK",
    "BIG5",
    "BIG5-HKSCS",
    "EUC-JP",
    "SHIFT_JIS",
    "EUC-KR",
    "IBM864",
    "ISO-8859-6",
    "ARABIC",
    "WINDOWS-1256",
    "ISO-8859-13",
    "ISO-8859-4",
    "WINDOWS-1257",
    "ISO-8859-14",
    "IBM-852",
    "ISO-8859-2",
    "x-mac-CE",
    "WINDOWS-1250",
    "IBM855",
    "ISO-8859-5",
    "KOI8-R",
    "MAC-CYRILLIC",
    "WINDOWS-1251",
    "CP866",
    "KOI8-U",
    "x-MacUkraine",
    "ISO-8859-7",
    "x-mac-GREEK",
    "WINDOWS-1253",
    "IBM862",
    "ISO-8859-8-I",
    "WINDOWS-1255",
    "ISO-8859-8",
    "ISO-8859-10",
    "ISO-8859-3",
    "TIS-620",
    "IBM857",
    "ISO-8859-9",
    "x-mac-TURKISH",
    "WINDOWS-1254",
    "WINDOWS-1258",
    "IBM850",
    "ISO-8859-1",
    "ISO-8859-15",
    "x-ROMAN8",
    "WINDOWS-1252",
];

/// 退格键选项（`ServerConfigOptDlg::getBackSpaceKey` 顺序）。
pub const BACKSPACE_KEYS: &[&str] = &["ascii-del", "auto", "control-h", "escape-sequence", "tty"];
/// 删除键选项（`ServerConfigOptDlg::getDeleteKey` 顺序）。
pub const DELETE_KEYS: &[&str] = &["escape-sequence", "ascii-del", "auto", "control-h", "tty"];

/// 服务器对话框字段校验结果（原版 `slotAddSaveButtonClicked` 的提示顺序）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerFormError {
    /// 服务器名为空。
    EmptyName,
    /// 服务器名超过 32 字符。
    LongName,
    /// 服务器名与已有项重复（原版弹两行“该服务器名已存在，请重新输入”）。
    DuplicateName,
    EmptyAddress,
    EmptyPort,
    EmptyUser,
}

impl ServerFormError {
    /// 原版 `showAlertMessage` 文案（zh_CN）。
    pub fn message(&self) -> &'static str {
        match self {
            ServerFormError::EmptyName => crate::t!("请输入服务器名称"),
            ServerFormError::LongName => crate::t!("名称长度不得超过32个字符"),
            ServerFormError::DuplicateName => crate::t!("该服务器名已存在，请重新输入"),
            ServerFormError::EmptyAddress => crate::t!("请输入IP地址"),
            ServerFormError::EmptyPort => crate::t!("请输入端口"),
            ServerFormError::EmptyUser => crate::t!("请输入用户名"),
        }
    }

    /// 提示应挂在哪个输入框上。
    pub fn field(&self) -> ServerField {
        match self {
            ServerFormError::EmptyName | ServerFormError::LongName | ServerFormError::DuplicateName => {
                ServerField::Name
            }
            ServerFormError::EmptyAddress => ServerField::Address,
            ServerFormError::EmptyPort => ServerField::Port,
            ServerFormError::EmptyUser => ServerField::User,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerField {
    Name,
    Address,
    Port,
    User,
}

/// 原版用 `QString::length()` 比较长度上限，它按 UTF-16 码元计数；
/// 这里保持一致（非 BMP 字符按 2 计）。
fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// 校验服务器表单。`editing` 为编辑前的服务器名（新增为 `None`）；
/// 改名或新增时才查重（原版只在名字变化时比较）。
pub fn validate_server(
    cfg: &ServerConfig,
    editing: Option<&str>,
    name: &str,
    address: &str,
    port: &str,
    user: &str,
) -> Option<ServerFormError> {
    // 原版空值判断用 trimmed，长度判断却用未 trim 的 `text()`（BUG31286
    // 修复时的写法），这里保持一致：前后空格也算进 32 字符上限。
    let raw_len = utf16_len(name);
    let name = name.trim();
    if name.is_empty() {
        return Some(ServerFormError::EmptyName);
    }
    if raw_len > MAX_SERVER_NAME_LEN {
        return Some(ServerFormError::LongName);
    }
    if address.trim().is_empty() {
        return Some(ServerFormError::EmptyAddress);
    }
    if port.trim().is_empty() || port.trim().parse::<u16>().is_err() {
        return Some(ServerFormError::EmptyPort);
    }
    if user.trim().is_empty() {
        return Some(ServerFormError::EmptyUser);
    }
    let renamed = editing.is_none_or(|old| old.trim() != name);
    if renamed && cfg.find(name).is_some() {
        return Some(ServerFormError::DuplicateName);
    }
    None
}

/// 校验分组名（原版 GroupConfigOptDlg 的保存处理）。
pub fn validate_group_name(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Some(crate::t!("请输入分组名称"));
    }
    if utf16_len(name) > MAX_GROUP_NAME_LEN {
        return Some(crate::t!("名称不能超过30个字符"));
    }
    None
}

/// 某分组页的条目（`fillGroupPanel`：只列该组服务器，按名称升序）。
pub fn remote_group_items(cfg: &ServerConfig, group: &str) -> Vec<PanelItem> {
    let mut items: Vec<PanelItem> = cfg
        .servers
        .iter()
        .filter(|server| server.group == group)
        .map(|server| PanelItem::server(&server.name, &server.user, &server.address))
        .collect();
    sort_items(&mut items);
    items
}

/// 分组对话框里的服务器清单：编辑已有组时列该组成员（全部勾选），
/// 新建组时列未分组服务器（全部不勾选）。返回 (名称, 副标题)。
pub fn group_dialog_servers(cfg: &ServerConfig, group: &str) -> Vec<(String, String)> {
    let mut entries: Vec<(String, String)> = cfg
        .servers
        .iter()
        .filter(|server| server.group == group)
        .map(|server| {
            (
                server.name.clone(),
                format!("{}@{}", server.user, server.address),
            )
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

/// 列表条目删除确认文案（原版 `ListView::deleteItem`）。
pub fn delete_dialog_text(plugin: PluginKind, kind: ItemKind, name: &str) -> (&'static str, String) {
    match kind {
        ItemKind::Group => (
            crate::t!("取消服务器组"),
            crate::t!("取消分组的服务器将返回到服务器列表！").to_string(),
        ),
        _ => (
            match plugin {
                PluginKind::Remote => crate::t!("删除服务器"),
                PluginKind::Commands => crate::t!("删除自定义命令"),
                PluginKind::Encoding => "",
            },
            crate::i18n::tr_args(
                "您确定要删除 {} 吗？",
                &[std::borrow::Cow::Borrowed(name)],
            ),
        ),
    }
}

/// 自定义命令对话框字段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandField {
    Name,
    Command,
}

/// 自定义命令表单校验结果（原版 `CustomCommandOptDlg::slotAddSaveButtonClicked`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandFormError {
    EmptyName,
    LongName,
    EmptyCommand,
    DuplicateName,
}

impl CommandFormError {
    pub fn message(&self) -> &'static str {
        match self {
            CommandFormError::EmptyName => crate::t!("请输入名称"),
            CommandFormError::LongName => crate::t!("名称长度不得超过32个字符"),
            CommandFormError::EmptyCommand => crate::t!("请输入命令"),
            CommandFormError::DuplicateName => crate::t!("该名称已存在，请重新输入"),
        }
    }

    pub fn field(&self) -> CommandField {
        match self {
            CommandFormError::EmptyName
            | CommandFormError::LongName
            | CommandFormError::DuplicateName => CommandField::Name,
            CommandFormError::EmptyCommand => CommandField::Command,
        }
    }
}

/// 校验自定义命令。`editing` 为编辑前的名称（新增为 `None`）；
/// 原版只在新增或改名时才检查重名。
pub fn validate_command(
    cfg: &CommandConfig,
    editing: Option<&str>,
    name: &str,
    command: &str,
) -> Option<CommandFormError> {
    let name = name.trim();
    if name.is_empty() {
        return Some(CommandFormError::EmptyName);
    }
    if utf16_len(name) > MAX_COMMAND_NAME_LEN {
        return Some(CommandFormError::LongName);
    }
    if command.trim().is_empty() {
        return Some(CommandFormError::EmptyCommand);
    }
    let renamed = editing.is_none_or(|old| old.trim() != name);
    if renamed && cfg.find(name).is_some() {
        return Some(CommandFormError::DuplicateName);
    }
    None
}

/// 右侧插件类型（原版 `PLUGIN_TYPE_REMOTEMANAGEMENT` / `PLUGIN_TYPE_CUSTOMCOMMAND` /
/// `PLUGIN_TYPE_ENCODING`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginKind {
    Remote,
    Commands,
    Encoding,
}

impl PluginKind {
    /// 管理页标题栏/空态用的文案。
    pub fn empty_text(self) -> &'static str {
        match self {
            PluginKind::Remote => crate::t!("未添加服务器"),
            PluginKind::Commands => crate::t!("未添加自定义命令"),
            PluginKind::Encoding => "",
        }
    }
}

/// `CommonPanel` 的当前页：主列表页、分组页或搜索结果页。
///
/// 原版 `RemoteManagementTopPanel` 用 `m_currentPanelType` + `m_prevPanelStack`
/// 表达同样的三页导航；`Search.group` 对应组内搜索（原版
/// `refreshDataByGroupAndFilter`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelPage {
    Manage,
    Group { name: String },
    Search {
        filter: String,
        group: Option<String>,
    },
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
    let mut items = vec![PanelItem::label(ItemKind::GroupLabel, crate::t!("分组"))];
    for (group, count) in group_counts(cfg) {
        items.push(PanelItem::group(&group, count));
    }
    items.push(PanelItem::label(ItemKind::ItemLabel, crate::t!("服务器")));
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
    crate::i18n::tr_args("搜索：{}", &[std::borrow::Cow::Borrowed(filter)])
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

/// 分组名 → 组内服务器数量。原版没有“空分组”概念：分组只由服务器的
/// `GroupName` 派生，最后一个服务器移走/删除后分组即消失。
fn group_counts(cfg: &ServerConfig) -> std::collections::BTreeMap<String, usize> {
    let mut groups: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for server in &cfg.servers {
        if !server.group.is_empty() {
            *groups.entry(server.group.clone()).or_insert(0) += 1;
        }
    }
    groups.retain(|_, count| *count > 0);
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
            // 原版没有空分组；这里故意留一个，确认列表不会凭空出现分组项。
            groups: vec!["web group".to_string(), "empty group".to_string()],
        }
    }

    #[test]
    fn manage_items_match_original_order_and_labels() {
        let items = remote_manage_items(&servers());
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["分组", "web group", "服务器", "nas server"]);
        assert_eq!(items[0].kind, ItemKind::GroupLabel);
        assert_eq!(items[1].kind, ItemKind::Group);
        assert_eq!(items[1].subtitle, "2 server");
        assert_eq!(items[2].kind, ItemKind::ItemLabel);
        // 已分组服务器不出现在管理页（原版只在分组页显示）。
        assert!(!titles.contains(&"web server"));
        assert!(!titles.contains(&"db server"));
        // 空分组不显示（原版分组只由服务器的 GroupName 派生）。
        assert!(!titles.contains(&"empty group"));
    }

    #[test]
    fn group_page_lists_only_members_sorted_by_name() {
        let items = remote_group_items(&servers(), "web group");
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["db server", "web server"]);
        assert!(items.iter().all(|item| item.kind == ItemKind::Item));

        // 不存在的分组 → 空列表（原版会退回主页面）。
        assert!(remote_group_items(&servers(), "empty group").is_empty());
    }

    #[test]
    fn search_matches_group_server_fields_case_insensitively() {
        let cfg = servers();
        let items = remote_search_items(&cfg, "SERVER", None);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        // 组名不含 "server"，只有三个服务器命中；同类型按标题升序。
        assert_eq!(titles, ["db server", "nas server", "web server"]);

        // 组名本身也参与匹配（Group 类型排在 Item 前）；空分组不存在。
        let items = remote_search_items(&cfg, "GROUP", None);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["web group"]);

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
            PanelItem::label(ItemKind::ItemLabel, crate::t!("服务器")),
            PanelItem::server("b", "u", "h"),
            PanelItem::group("g", 1),
            PanelItem::label(ItemKind::GroupLabel, crate::t!("分组")),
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

    #[test]
    fn server_validation_matches_original_order_and_limits() {
        let cfg = servers();
        let base = ("name", "host", "22", "root");
        assert_eq!(
            validate_server(&cfg, None, "", base.1, base.2, base.3),
            Some(ServerFormError::EmptyName)
        );
        assert_eq!(
            validate_server(&cfg, None, &"x".repeat(33), base.1, base.2, base.3),
            Some(ServerFormError::LongName)
        );
        // 长度按未 trim 的原始文本计（原版 text().length() > 32）。
        assert_eq!(
            validate_server(&cfg, None, &format!(" {} ", "x".repeat(31)), base.1, base.2, base.3),
            Some(ServerFormError::LongName)
        );
        assert_eq!(
            validate_server(&cfg, None, &format!(" {} ", "x".repeat(30)), base.1, base.2, base.3),
            None
        );
        // 名字为空先于地址为空；地址先于端口；端口先于用户名。
        assert_eq!(
            validate_server(&cfg, None, "name", " ", "", ""),
            Some(ServerFormError::EmptyAddress)
        );
        assert_eq!(
            validate_server(&cfg, None, "name", "host", "abc", ""),
            Some(ServerFormError::EmptyPort)
        );
        assert_eq!(
            validate_server(&cfg, None, "name", "host", "22", ""),
            Some(ServerFormError::EmptyUser)
        );
        assert_eq!(
            validate_server(&cfg, None, "name", "host", "65536", "root"),
            Some(ServerFormError::EmptyPort),
            "端口超出 u16 视为非法"
        );
        assert_eq!(validate_server(&cfg, None, "name", "host", "22", "root"), None);
        // 新建/改名查重；保持原名不查重。
        assert_eq!(
            validate_server(&cfg, None, "web server", "host", "22", "root"),
            Some(ServerFormError::DuplicateName)
        );
        assert_eq!(
            validate_server(&cfg, Some("web server"), "web server", "host", "22", "root"),
            None
        );
        assert_eq!(
            validate_server(&cfg, Some("web server"), "db server", "host", "22", "root"),
            Some(ServerFormError::DuplicateName)
        );
        assert_eq!(ServerFormError::DuplicateName.field(), ServerField::Name);
    }

    #[test]
    fn group_validation_limits() {
        assert_eq!(validate_group_name(""), Some("请输入分组名称"));
        assert_eq!(validate_group_name("  "), Some("请输入分组名称"));
        assert_eq!(
            validate_group_name(&"组".repeat(31)),
            Some("名称不能超过30个字符")
        );
        assert_eq!(validate_group_name(&"组".repeat(30)), None);
    }

    #[test]
    fn group_page_and_dialog_lists_filter_by_group() {
        let cfg = servers();
        let items = remote_group_items(&cfg, "web group");
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["db server", "web server"]);
        assert!(remote_group_items(&cfg, "empty group").is_empty());

        // 编辑已有组：只列成员，勾选状态由 UI 初始化。
        let members = group_dialog_servers(&cfg, "web group");
        assert_eq!(
            members,
            [
                ("db server".to_string(), "admin@10.0.0.6".to_string()),
                ("web server".to_string(), "admin@10.0.0.5".to_string()),
            ]
        );
        // 新建组：列未分组服务器。
        let ungrouped = group_dialog_servers(&cfg, "");
        assert_eq!(
            ungrouped,
            [("nas server".to_string(), "root@192.168.1.123".to_string())]
        );
    }

    #[test]
    fn delete_dialog_texts_match_original() {
        assert_eq!(
            delete_dialog_text(PluginKind::Remote, ItemKind::Item, "生产机"),
            ("删除服务器", "您确定要删除 生产机 吗？".to_string())
        );
        assert_eq!(
            delete_dialog_text(PluginKind::Remote, ItemKind::Group, "生产环境"),
            ("取消服务器组", "取消分组的服务器将返回到服务器列表！".to_string())
        );
        assert_eq!(
            delete_dialog_text(PluginKind::Commands, ItemKind::Item, "查磁盘"),
            ("删除自定义命令", "您确定要删除 查磁盘 吗？".to_string())
        );
    }

    #[test]
    fn command_validation_matches_original_order_and_limits() {
        let mut cfg = CommandConfig::default();
        cfg.add(crate::config::CommandEntry {
            name: "查磁盘".to_string(),
            command: "df -h".to_string(),
            shortcut: "Ctrl+Shift+D".to_string(),
        });
        assert_eq!(
            validate_command(&cfg, None, "  ", "df -h"),
            Some(CommandFormError::EmptyName)
        );
        // 名称先 trim 再算长度（与服务器名的未 trim 规则不同）。
        assert_eq!(
            validate_command(&cfg, None, &format!(" {} ", "x".repeat(32)), "df -h"),
            None
        );
        assert_eq!(
            validate_command(&cfg, None, &"x".repeat(33), "df -h"),
            Some(CommandFormError::LongName)
        );
        // QString::length 按 UTF-16 码元计数：16 个非 BMP 字符 = 32 单元，
        // 17 个 = 34 单元（超限）。
        assert_eq!(
            validate_command(&cfg, None, &"😀".repeat(16), "df -h"),
            None
        );
        assert_eq!(
            validate_command(&cfg, None, &"😀".repeat(17), "df -h"),
            Some(CommandFormError::LongName)
        );
        assert_eq!(
            validate_command(&cfg, None, "新命令", "  "),
            Some(CommandFormError::EmptyCommand)
        );
        assert_eq!(
            validate_command(&cfg, None, "查磁盘", "ls"),
            Some(CommandFormError::DuplicateName)
        );
        // 编辑自身名称不算重名；改名撞已有名称才算。
        assert_eq!(validate_command(&cfg, Some("查磁盘"), "查磁盘", "ls"), None);
        assert_eq!(
            validate_command(&cfg, Some("查磁盘"), "查磁盘2", "ls"),
            None
        );
        cfg.add(crate::config::CommandEntry {
            name: "查磁盘2".to_string(),
            command: "du -sh .".to_string(),
            shortcut: String::new(),
        });
        assert_eq!(
            validate_command(&cfg, Some("查磁盘"), "查磁盘2", "ls"),
            Some(CommandFormError::DuplicateName)
        );
        assert_eq!(CommandFormError::EmptyCommand.field(), CommandField::Command);
        assert_eq!(CommandFormError::DuplicateName.field(), CommandField::Name);
    }
}
