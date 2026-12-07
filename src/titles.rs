// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 标签标题格式展开（原版 `TermWidget::getTabTitle` 及其参数维护）。
//!
//! 原版占位符（`src/views/termwidget.h:20-36`）：
//! - `%n` 程序名（前台进程名）、`%d` 当前目录（短）、`%D` 当前目录（长）；
//! - `%#` 会话编号（每个终端创建时全局自增）、`%u` 用户名、`%U` 用户名@；
//! - `%h` 主机名（本地/远程）、`%w` shell 设置的窗口标题。
//!
//! 默认 `basic.tab_title.tab_title_format = "%w"`，远程默认 `"%U%h"`。
//! 展开后 `trim()` 为空时用 `Terminal`（原版 `DEFAULT_TAB_TITLE`）。

/// 空标题兜底（`src/common/define.h` 的 `DEFAULT_TAB_TITLE`）。
pub const DEFAULT_TAB_TITLE: &str = "Terminal";

/// 一次展开需要的标题参数。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TitleArgs {
    /// 前台进程名（`%n`）。
    pub program: String,
    /// 当前目录，短（`%d`，目录名）。
    pub dir_short: String,
    /// 当前目录，长（`%D`，家目录显示为 `~`）。
    pub dir_long: String,
    /// 会话编号（`%#`）。
    pub session: u32,
    /// 用户名（`%u`）。
    pub user: String,
    /// 主机名（`%h`）。
    pub host: String,
    /// shell 通过 OSC 设置的标题（`%w`）。
    pub shell_title: String,
}

/// 按原版逐项替换占位符；结果 trim 为空时返回 `Terminal`。
pub fn expand(format: &str, args: &TitleArgs) -> String {
    let user_at = format!("{}@", args.user);
    let session = args.session.to_string();
    let mut out = format.to_string();
    // 占位符互不重叠，顺序不影响结果（原版按 QMap 键序替换）。
    for (key, value) in [
        ("%n", args.program.as_str()),
        ("%d", args.dir_short.as_str()),
        ("%D", args.dir_long.as_str()),
        ("%#", session.as_str()),
        ("%u", args.user.as_str()),
        ("%U", user_at.as_str()),
        ("%h", args.host.as_str()),
        ("%w", args.shell_title.as_str()),
    ] {
        out = out.replace(key, value);
    }
    if out.trim().is_empty() {
        DEFAULT_TAB_TITLE.to_string()
    } else {
        out
    }
}

/// `%d`：目录短名。原版 `onTitleArgsChange` 的规则——家目录取家目录本身的
/// 最后一段、根目录固定 `/`、其余取最后一段。
pub fn short_dir(dir: &str, home: &str) -> String {
    if dir == "~" {
        return last_component(home);
    }
    let home = home.trim_end_matches('/');
    if !home.is_empty() && dir.starts_with(home) {
        return last_component(dir);
    }
    if dir == "/" {
        return "/".to_string();
    }
    last_component(dir)
}

/// `%D`：目录长名。原版把家目录前缀替换为 `~`（`dir.replace(homePath, "~")`）。
pub fn long_dir(dir: &str, home: &str) -> String {
    if dir == "~" {
        return "~".to_string();
    }
    let home = home.trim_end_matches('/');
    if !home.is_empty() {
        if let Some(rest) = dir.strip_prefix(home) {
            return format!("~{rest}");
        }
    }
    dir.to_string()
}

fn last_component(dir: &str) -> String {
    dir.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(dir)
        .to_string()
}

/// `%w` 的标签显示值。
///
/// 常见 shell 会把窗口标题设为 `user@host: ~/work/project`（Debian 默认
/// `\e]0;\u@\h: \w\a`）。标签只需要目录名，因此把这种“主机前缀 + 路径”
/// 缩短为路径最后一段；不是路径形式的标题（程序名、文件名等）原样保留。
/// 只取 `%w` 的显示值，`title` 本身仍保留完整 shell 标题供窗口标题/退出
/// 提示等场景使用。
pub fn short_shell_title(title: &str) -> String {
    let trimmed = title.trim();
    let path = trimmed
        .split_once(": ")
        .map(|(_, rest)| rest)
        .filter(|rest| is_path_like(rest))
        .unwrap_or(trimmed);
    if !is_path_like(path) {
        return trimmed.to_string();
    }
    if path == "/" || path == "~" {
        return path.to_string();
    }
    let short = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    if short.is_empty() {
        path.to_string()
    } else {
        short.to_string()
    }
}

fn is_path_like(value: &str) -> bool {
    value == "~" || value.starts_with("~/") || value.starts_with('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> TitleArgs {
        TitleArgs {
            program: "bash".into(),
            dir_short: "project".into(),
            dir_long: "~/work/project".into(),
            session: 7,
            user: "ut".into(),
            host: "host".into(),
            shell_title: "ut@host: ~/work/project".into(),
        }
    }

    #[test]
    fn shell_title_shows_last_path_component() {
        // bash 默认 OSC 标题（user@host: 路径）只保留最后一段。
        assert_eq!(
            short_shell_title("ut@host: ~/work/project"),
            "project"
        );
        assert_eq!(short_shell_title("ut@host: /usr/share"), "share");
        assert_eq!(short_shell_title("ut@host: ~/work/"), "work");
        // 根目录与家目录本身不折叠成空串。
        assert_eq!(short_shell_title("ut@host: /"), "/");
        assert_eq!(short_shell_title("ut@host: ~"), "~");
        // 直接以路径作为标题（无 user@host 前缀）同样缩短。
        assert_eq!(short_shell_title("/home/ut/work"), "work");
        assert_eq!(short_shell_title("~/work"), "work");
        // 非路径标题（程序/文件名等）保持原样。
        assert_eq!(short_shell_title("vim README.md"), "vim README.md");
        assert_eq!(short_shell_title("bash"), "bash");
        assert_eq!(short_shell_title(""), "");
    }

    #[test]
    fn expands_default_format() {
        // 默认 tab_title_format 是 %w（shell 标题）。
        assert_eq!(expand("%w", &args()), "ut@host: ~/work/project");
    }

    #[test]
    fn expands_all_placeholders() {
        assert_eq!(expand("%n", &args()), "bash");
        assert_eq!(expand("%d", &args()), "project");
        assert_eq!(expand("%D", &args()), "~/work/project");
        assert_eq!(expand("%#", &args()), "7");
        assert_eq!(expand("%u", &args()), "ut");
        assert_eq!(expand("%U", &args()), "ut@");
        assert_eq!(expand("%h", &args()), "host");
        // 远程默认 %U%h。
        assert_eq!(expand("%U%h", &args()), "ut@host");
        // 组合与未识别文本原样保留。
        assert_eq!(
            expand("%n: %d (%#)", &args()),
            "bash: project (7)"
        );
        assert_eq!(expand("x", &args()), "x");
    }

    #[test]
    fn empty_result_falls_back_to_terminal() {
        let mut a = args();
        a.shell_title.clear();
        assert_eq!(expand("%w", &a), DEFAULT_TAB_TITLE);
        // 空格式也走兜底（原版 trimmed().isEmpty()）。
        assert_eq!(expand("", &a), DEFAULT_TAB_TITLE);
        assert_eq!(expand("   ", &a), DEFAULT_TAB_TITLE);
    }

    #[test]
    fn short_and_long_dir_rules() {
        let home = "/home/ut";
        assert_eq!(short_dir("/home/ut/work/project", home), "project");
        assert_eq!(long_dir("/home/ut/work/project", home), "~/work/project");
        // 家目录本身：短名是家目录最后一段（原版 pathList 取最后一项）。
        assert_eq!(short_dir("/home/ut", home), "ut");
        assert_eq!(long_dir("/home/ut", home), "~");
        // 根目录短名固定 "/"。
        assert_eq!(short_dir("/", home), "/");
        assert_eq!(long_dir("/", home), "/");
        // 家目录之外保持绝对路径。
        assert_eq!(short_dir("/usr/share", home), "share");
        assert_eq!(long_dir("/usr/share", home), "/usr/share");
        // "~" 输入（原版兼容分支）。
        assert_eq!(short_dir("~", home), "ut");
        assert_eq!(long_dir("~", home), "~");
        // 末尾斜杠不影响短名。
        assert_eq!(short_dir("/home/ut/work/", home), "work");
        assert_eq!(long_dir("/home/ut/work/", home), "~/work/");
    }
}
