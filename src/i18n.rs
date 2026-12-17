// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Minimal Chinese/English UI catalogue.
//!
//! The Qt sources use English as the translation source and ship `zh_CN`
//! translations. This port keeps the Chinese text at the call sites
//! (matching the `zh_CN` baseline) and looks up the English source when the
//! desktop locale is English. The table is generated from the `zh_CN`
//! translation files plus UI strings that come from DTK standard dialogs /
//! our in-window replacements.

use std::borrow::Cow;
use std::sync::OnceLock;

/// Translate one static Chinese UI string (see [`tr`]).
#[macro_export]
macro_rules! t {
    ($text:literal) => {
        $crate::i18n::tr($text)
    };
}

/// `(zh_CN, English)` pairs, sorted by the Chinese key for binary search.
static EN_PAIRS: &[(&str, &str)] = &[
    ("%1为无效快捷键，", "The shortcut %1 is invalid, "),
    ("<qt>输出已被按下 Ctrl+S <a href=\"http://en.wikipedia.org/wiki/Flow_control\">暂停</a>。按 <b>Ctrl+Q</b> 以恢复。</qt>", "<qt>Output has been <a href=\"http://en.wikipedia.org/wiki/Flow_control\">suspended</a> by pressing Ctrl+S.  Press <b>Ctrl+Q</b> to resume.</qt>"),
    ("Shell 配置", "Shell"),
    ("Shell配置", "Shell profile"),
    ("debuginfod URLs", "debuginfod URLs"),
    ("debuginfod 设置将在重启后生效", "The debuginfod settings will be effective after restart"),
    ("session bus 不可用: {}", "session bus unavailable: {}"),
    ("shell设定的窗口标题：%w", "title set by shell: %w"),
    ("“{}”之后的异常值。", "Unexpected value after '{}'."),
    ("“{}”之后缺少值。", "Missing value after '{}'."),
    ("上一个", "<"),
    ("上一个标签页", "Previous tab"),
    ("上传", "Upload"),
    ("上传文件", "Upload file"),
    ("下一个", ">"),
    ("下一个标签页", "Next tab"),
    ("下载中…", "Downloading…"),
    ("下载文件", "Download file"),
    ("丢失焦点后隐藏雷神窗口", "Hide Quake window after losing focus"),
    ("为无效快捷键，请重新设置", " is invalid, please set another one."),
    ("主题", "Theme"),
    ("主题风格：", "Style:"),
    ("会话编号：%#", "session number: %#"),
    ("保 存", "Save"),
    ("保存", "Save"),
    ("允许通过 Ctrl + 鼠标左键点击设置光标位置", "Allow Ctrl + left mouse click to set cursor position"),
    ("允许通过 Ctrl+Shift+Up/Down 调整透明度", "Allow Ctrl+Shift+Up/Down to adjust opacity"),
    ("允许通过 Ctrl+滚轮缩放文本大小", "Allow Ctrl+scrollwheel to zoom text size"),
    ("光标", "Cursor"),
    ("光标焦点切换至“+”图标", "Switch focus to \"+\" icon"),
    ("光标闪烁", "Cursor blink"),
    ("光标风格", "Cursor style"),
    ("全屏", "Fullscreen"),
    ("全屏            F11", "Fullscreen            F11"),
    ("全选", "Select all"),
    ("关 闭", "Close"),
    ("关于", "About"),
    ("关于 gpterm", "About gpterm"),
    ("关闭", "Close"),
    ("关闭其他工作区", "Close other workspaces"),
    ("关闭其他标签页", "Close other tabs"),
    ("关闭其他窗口", "Close other windows"),
    ("关闭工作区", "Close workspace"),
    ("关闭标签页", "Close tab"),
    ("关闭标签页      Alt+W", "Close tab      Alt+W"),
    ("关闭此终端？", "Close this terminal?"),
    ("关闭窗口", "Close window"),
    ("关闭这个窗口？", "Close this window?"),
    ("其他", "Others"),
    ("分屏", "Split screen"),
    ("分组", "Groups"),
    ("分组：", "Group:"),
    ("切换到标签 1", "Go to tab 1"),
    ("切换到标签 2", "Go to tab 2"),
    ("切换到标签 3", "Go to tab 3"),
    ("切换到标签 4", "Go to tab 4"),
    ("切换到标签 5", "Go to tab 5"),
    ("切换到标签 6", "Go to tab 6"),
    ("切换到标签 7", "Go to tab 7"),
    ("切换到标签 8", "Go to tab 8"),
    ("切换到标签 9", "Go to tab 9"),
    ("删 除", "Delete"),
    ("删除命令", "Delete Command"),
    ("删除服务器", "Delete server"),
    ("删除自定义命令", "Delete Custom Command"),
    ("删除键：", "Delete key:"),
    ("前景色：", "Fore color:"),
    ("区分大小写", "Match case"),
    ("卸载后将无法再使用该应用。", "You will not be able to use Terminal any longer."),
    ("历史记录大小", "History size"),
    ("发送邮件到...", "Send email to..."),
    ("取 消", "Cancel"),
    ("取消", "Cancel"),
    ("取消分组的服务器将返回到服务器列表！", "Ungrouped servers will go back to server list!"),
    ("取消服务器组", "Cancel Server Group"),
    ("名称不能超过30个字符", "The name should be no more than 30 characters"),
    ("名称长度不得超过32个字符", "The name should be no more than 32 characters"),
    ("名称：", "Name:"),
    ("启动时使用", "Use on starting"),
    ("启动时恢复上次的标签页与分屏", "Restore tabs and splits on startup"),
    ("启用 Herdr 集成", "Enable Herdr integration"),
    ("命令：", "Command:"),
    ("在双击选择中包含特殊字符", "Include special character(s) in double click selections"),
    ("在命令行选项上显示帮助。", "Displays help on commandline options."),
    ("在您使用右键菜单进行上传和下载文件之前， 请先确保服务器已经安装了 rz和sz 命令。", "Make sure that rz and sz commands have been installed in the server before right clicking to upload and download files."),
    ("在文件管理器中打开", "Open in file manager"),
    ("在终端中允许脚本字符串", "Run script string in the terminal"),
    ("在终端中运行⼀个程序", "Execute a command in the terminal"),
    ("在终端中运行一个程序", "Execute a command in the terminal"),
    ("地址：", "Address:"),
    ("基础设置", "Basic"),
    ("复制", "Copy"),
    ("复制            Ctrl+Shift+C", "Copy            Ctrl+Shift+C"),
    ("复制邮箱地址", "Copy email address"),
    ("复制链接", "Copy link"),
    ("大小：%1 x %2", "Size: %1 x %2"),
    ("大小：XXX x XXX", "Size: XXX x XXX"),
    ("字体", "Font"),
    ("字体大小", "Font size"),
    ("字号", "Font size"),
    ("密码：", "Password:"),
    ("工作区", "Workspace"),
    ("已停止", "Stopped"),
    ("已经按下Ctrl+S，输出被挂起。可以按下Ctrl+Q继续。", "Output has been suspended by pressing Ctrl+S. Pressing Ctrl+Q to resume."),
    ("已被占用，请重新设置", " was already in use, please set another one."),
    ("帮助", "Help"),
    ("当前目录（短）：%d", "current directory (short): %d"),
    ("当前目录（长）：%D", "current directory (long): %D"),
    ("当前颜色：", "Current color:"),
    ("必填", "Required"),
    ("快捷键", "Shortcuts"),
    ("快捷键%1已被占用，", "The shortcut %1 was already in use, "),
    ("快捷键：", "Shortcuts:"),
    ("快速", "Fast"),
    ("恢复默认", "Restore Defaults"),
    ("您确定要删除 %1 吗？", "Are you sure you want to delete %1?"),
    ("您确定要删除 {} 吗？", "Are you sure you want to delete {}?"),
    ("您确定要卸载它吗？", "Are you sure you want to uninstall it?"),
    ("您确定要卸载终端吗？", "Are you sure you want to uninstall this application?"),
    ("慢速", "Slow"),
    ("打不开“%1”，无法正常使用", "Could not open \"%1\", unable to run it"),
    ("打开", "Open"),
    ("打开链接", "Open link"),
    ("找不到 “%1”，已启动“%2”代替。请检查Shell配置。", "Could not find \"%1\", starting \"%2\" instead. Please check your shell profile."),
    ("找不到“%1”，无法正常使用", "Could not find \"%1\", unable to run it"),
    ("按任意键退出", "Press any keys to exit"),
    ("按键时滚动", "Scroll on keystroke"),
    ("提供调试信息资源的 HTTP 文件服务器", "HTTP file server providing debug info resources"),
    ("提供调试信息资源的HTTP文件服务器", "The HTTP file server used for transmitting debugging information resources"),
    ("提示", "Information"),
    ("提示符PS1：", "Prompt PS1:"),
    ("提示符PS2：", "Prompt PS2:"),
    ("插入", "Insert"),
    ("搜索", "Search"),
    ("搜索栏", "SearchBar"),
    ("搜索：{}", "Search: {}"),
    ("放大", "Zoom in"),
    ("新命令", "New command"),
    ("新建垂直分屏    Ctrl+Shift+J", "New vertical split    Ctrl+Shift+J"),
    ("新建标签页", "New tab"),
    ("新建标签页      Ctrl+Shift+T", "New tab      Ctrl+Shift+T"),
    ("新建水平分屏    Ctrl+Shift+H", "New horizontal split    Ctrl+Shift+H"),
    ("新建窗口", "New window"),
    ("无分组", "No Group"),
    ("无法创建远程连接脚本：{}", "Unable to create remote connection script: {}"),
    ("无法加载配色方案：%1", "Cannot load color scheme: %1"),
    ("无法打开新窗口", "Unable to open a new window"),
    ("无法打开窗口: {}", "Failed to open window: {}"),
    ("无法打开雷神窗口: {}", "Failed to open quake window: {}"),
    ("无障碍配色方案", "Accessible Color Scheme"),
    ("显示包括 Qt 特有选项的帮助。", "Displays help, including generic Qt options."),
    ("显示快捷键", "Display shortcuts"),
    ("显示版本信息。", "Displays version information."),
    ("更多", "..."),
    ("最大化", "Maximum"),
    ("服务器", "Servers"),
    ("服务器名：", "Server name:"),
    ("未启用", "Disabled"),
    ("未命名配色方案", "Un-named Color Scheme"),
    ("未找到 herdr", "herdr not found"),
    ("未添加服务器", "No servers yet"),
    ("未添加自定义命令", "No commands yet"),
    ("未知选项“{}”。", "Unknown option '{}'."),
    ("未知选项：{}。", "Unknown options: {}."),
    ("本地主机：%h", "local host: %h"),
    ("查找", "Find"),
    ("查找            Ctrl+Alt+F", "Find            Ctrl+Alt+F"),
    ("查找：", "Find:"),
    ("标签标题", "Tab titles"),
    ("标签标题格式", "Tab title format"),
    ("标签页", "Tabs"),
    ("横向分屏", "Horizontal split"),
    ("正则表达式", "Regular expression"),
    ("正常窗口", "Normal window"),
    ("没有可用的键盘转换器。缺少将按键转换为发送到终端字符所需的信息。", "No keyboard translator available.  The information needed to convert key presses into characters to send to the terminal is missing."),
    ("浅色", "Light"),
    ("深度科技", "Deepin Technology"),
    ("gpterm", "gpterm"),
    ("gpterm 是基于 GPUI Kit 与 dtk-gpui 的终端模拟器，由 deep-rs 维护。", "gpterm is a terminal emulator built on GPUI Kit and dtk-gpui, maintained by deep-rs."),
    ("项目主页", "Project Homepage"),
    ("深色", "Dark"),
    ("添 加", "Add"),
    ("添加", "Add"),
    ("添加分组", "Add Group"),
    ("添加命令", "Add Command"),
    ("添加服务器", "Add Server"),
    ("滚动", "Scroll"),
    ("状态", "Status"),
    ("用户名@：%U", "username@: %U"),
    ("用户名：", "Username:"),
    ("用户名：%u", "username: %u"),
    ("用法：{} [选项]", "Usage: {} [options]"),
    ("界面", "Interface"),
    ("确 定", "OK"),
    ("确 认", "OK"),
    ("确定", "OK"),
    ("禁用 Ctrl+S 和 Ctrl+Q 控制", "Disable Ctrl+S and Ctrl+Q control"),
    ("禁用Ctrl+S和Ctrl+Q控制", "Disable flow control using Ctrl+S, Ctrl+Q"),
    ("程序名：%n", "program name: %n"),
    ("窗口", "Window"),
    ("窗口内一些终端仍然有进程在运行，关闭窗口会杀死所有进程。", "There are still processes running in this window. Closing the window will kill all of them."),
    ("端口：", "Port:"),
    ("粘贴", "Paste"),
    ("粘贴            Ctrl+Shift+V", "Paste            Ctrl+Shift+V"),
    ("纵向分屏", "Vertical split"),
    ("组", "Group"),
    ("组名称（必填）", "Group Name(Required)"),
    ("终端", "Terminal"),
    ("终端仍然有程序在运行", "Programs are still running in terminal"),
    ("终端启动时在独立标签中打开 herdr", "Open herdr in a dedicated tab when the terminal starts"),
    ("终端是一款集工作区、多窗口、远程管理、雷神模式等功能的高级终端模拟器。", "Terminal is an advanced terminal emulator with workspace, multiple windows, remote management, quake mode and other features."),
    ("编码", "Encoding"),
    ("编码：", "Encoding:"),
    ("编辑分组", "Edit Group"),
    ("编辑命令", "Edit Command"),
    ("编辑服务器", "Edit Server"),
    ("缩小", "Zoom out"),
    ("背景模糊", "Blur background"),
    ("背景色：", "Back color:"),
    ("自定义主题", "Custom Theme"),
    ("自定义命令", "Custom commands"),
    ("设置", "Settings"),
    ("设置            菜单 → 设置", "Settings            Menu → Settings"),
    ("设置终端以雷神模式启动", "Run in quake mode"),
    ("设置终端开启的模式", "Set the window mode on starting"),
    ("设置终端开启的模式 (normal, maximum, fullscreen,", "Set the window mode on starting (normal, maximum, fullscreen,"),
    ("设置终端显示命令或脚本执行后的结果", "Keep terminal open when command finishes"),
    ("设置终端的启动目录", "Set the work directory"),
    ("证书：", "Certificate:"),
    ("该名称已存在，", "The name already exists,"),
    ("该名称已存在，请重新输入", "The name already exists, please re-enter."),
    ("该服务器名已存在，", "The server name already exists,"),
    ("该服务器名已存在，请重新输入", "The server name already exists, please re-enter."),
    ("该终端中仍然有%1个进程在运行，关闭终端将杀死进程。", "There are still %1 processes running in this terminal. Closing the terminal will kill all of them."),
    ("该终端中仍然有1个进程在运行，关闭终端将杀死进程。", "There is still a process running in this terminal. Closing the terminal will kill it."),
    ("该终端中仍然有{}个进程在运行，关闭终端将杀死进程。", "There are still {} processes running in this terminal. Closing it will kill them."),
    ("请输入IP地址", "Please enter an IP address"),
    ("请输入下载文件的路径", "Type path to download file"),
    ("请输入分组名称", "Please enter a group name"),
    ("请输入名称", "Please enter a name"),
    ("请输入命令", "Please enter a command"),
    ("请输入服务器名称", "Please enter a server name"),
    ("请输入用户名", "Please enter a username"),
    ("请输入端口", "Please enter a port"),
    ("请重新设置", "please set another one."),
    ("请重新输入", "please input another one. "),
    ("跟随系统", "Follow system"),
    ("路径：", "Path:"),
    ("跳转到上一个命令", "Jump to previous command"),
    ("跳转到下一个命令", "Jump to next command"),
    ("输入新快捷键", "Enter new shortcut"),
    ("输出时滚动", "Scroll on output"),
    ("运行中", "Running"),
    ("远程主机：%h", "remote host: %h"),
    ("远程标签标题格式", "Remote tab title format"),
    ("远程管理", "Remote management"),
    ("退出", "Quit"),
    ("退出全屏", "Exit fullscreen"),
    ("退格键：", "Backspace key:"),
    ("选中文字时自动复制到剪切板", "Copy on select"),
    ("选择", "Select"),
    ("选择上面的工作区", "Select upper workspace"),
    ("选择下载文件的保存目录", "Select a directory to save the file"),
    ("选择下面的工作区", "Select lower workspace"),
    ("选择右边的工作区", "Select right workspace"),
    ("选择左边的工作区", "Select left workspace"),
    ("选择标签页", "Select tab"),
    ("选择私钥文件", "Select the private key file"),
    ("选择要上传的文件", "Select file to upload"),
    ("选择颜色", "Select Color"),
    ("选项：", "Options:"),
    ("透明度", "Opacity"),
    ("配色方案错误", "Color Scheme Error"),
    ("重命名标题", "Rename title"),
    ("重命名标题      F2", "Rename title      F2"),
    ("集成", "Integrations"),
    ("雷神窗口动画速度", "Quake window animation speed"),
    ("高亮所有匹配项", "Highlight all matches"),
    ("高级设置", "Advanced"),
    ("高级选项", "Advanced options"),
    ("默认大小", "Default size"),

];

/// English source for a Chinese key, if the catalogue has one.
fn lookup(zh: &str) -> Option<&'static str> {
    match EN_PAIRS.binary_search_by(|(key, _)| key.cmp(&zh)) {
        Ok(index) => Some(EN_PAIRS[index].1),
        Err(_) => None,
    }
}

/// Pure lookup used by unit tests.
#[cfg(test)]
pub fn translate(zh: &str, english: bool) -> &str {
    if english {
        lookup(zh).unwrap_or(zh)
    } else {
        zh
    }
}

fn env_is_english() -> bool {
    // Unit tests assert the zh_CN baseline; production follows the locale.
    if cfg!(test) {
        return false;
    }
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(value) = std::env::var("LANGUAGE") {
        candidates.extend(value.split(':').map(str::to_string));
    }
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(key) {
            if !value.is_empty() {
                candidates.push(value);
            }
        }
    }
    for candidate in candidates {
        let locale = candidate.to_ascii_lowercase();
        if locale.starts_with("zh") {
            return false;
        }
        if locale.starts_with("en") {
            return true;
        }
    }
    false
}

/// Whether the UI should render English.
pub fn is_english() -> bool {
    static ENGLISH: OnceLock<bool> = OnceLock::new();
    *ENGLISH.get_or_init(env_is_english)
}

/// Translate one static UI string.
pub fn tr(zh: &'static str) -> &'static str {
    if is_english() {
        lookup(zh).unwrap_or(zh)
    } else {
        zh
    }
}

/// [`tr_args`] with an explicit language (tests need both branches).
fn tr_args_lang(zh: &'static str, args: &[Cow<'_, str>], english: bool) -> String {
    let mut out = if english {
        lookup(zh).unwrap_or(zh)
    } else {
        zh
    }
    .to_string();
    for arg in args {
        if let Some(index) = out.find("{}") {
            out.replace_range(index..index + 2, arg);
        }
    }
    out
}

/// Translate a template and replace each `{}` with the next argument.
pub fn tr_args(zh: &'static str, args: &[Cow<'_, str>]) -> String {
    tr_args_lang(zh, args, is_english())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_is_the_default_and_english_comes_from_the_table() {
        assert_eq!(translate("设置", false), "设置");
        assert_eq!(translate("设置", true), "Settings");
        assert_eq!(translate("关闭", true), "Close");
        assert_eq!(translate("未添加服务器", true), "No servers yet");
    }

    #[test]
    fn unknown_and_template_strings_fall_back_to_chinese() {
        assert_eq!(translate("不在表里的文案", true), "不在表里的文案");
        // Unit tests pin the zh_CN baseline; the English branch is checked
        // explicitly through `tr_args_lang`.
        assert_eq!(
            tr_args("您确定要删除 {} 吗？", &[Cow::Borrowed("x")]),
            "您确定要删除 x 吗？"
        );
        assert_eq!(
            tr_args_lang("您确定要删除 {} 吗？", &[Cow::Borrowed("x")], true),
            "Are you sure you want to delete x?"
        );
        assert_eq!(
            tr_args_lang("搜索：{}", &[Cow::Borrowed("git")], true),
            "Search: git"
        );
    }
}
