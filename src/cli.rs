// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Minimal CLI compatible with the options most users of deepin-terminal rely
//! on: `deepin-terminal [-e command args...] [(-C|--run-script) SCRIPT]
//! [--keep-open] [--workdir DIR] [-t TITLE]`.

#[derive(Clone, Debug, Default)]
pub struct Cli {
    pub command: Option<Vec<String>>,
    pub workdir: Option<String>,
    pub title: Option<String>,
    /// 原版 `-C/--run-script`：在 shell 里执行的脚本串。
    pub script: Option<String>,
    /// 原版 `--keep-open`；`-e` 也会隐含置位（原版 Bug#42864）。
    pub keep_open: bool,
    /// 原版 `-m/--window-mode`：`normal|maximum|fullscreen|splitscreen`。
    /// 原版在 `appControl` 时校验，非法值打印 help 后退出。
    pub window_mode: Option<String>,
    pub help: bool,
    pub version: bool,
}

/// 原版 `parseExecutePara` 的终止符一致：`-e` 的参数遇到下一个选项即停止。
const OPTION_TOKENS: &[&str] = &[
    "-e",
    "--execute",
    "-h",
    "--help",
    "-v",
    "--version",
    "-w",
    "--workdir",
    "--work-directory",
    "-t",
    "--title",
    "-q",
    "--quake-mode",
    "-m",
    "--window-mode",
    "--keep-open",
    "-C",
    "--run-script",
];

/// 原版 `parseNestedQString`：`-e` 的第一个参数可能是一整条命令行。
/// - 含引号：引号内整体作为一个参数，引号前后按空白拆分；
/// - 不含引号但本身是存在的文件：整体保留（桌面“以终端运行脚本”路径）；
/// - 其余按空白拆分。
fn parse_nested_command(command: &str) -> Vec<String> {
    let quote = if command.contains('"') {
        Some('"')
    } else if command.contains('\'') {
        Some('\'')
    } else {
        None
    };
    if let Some(quote) = quote {
        let left = command.find(quote).expect("quote exists");
        let right = command.rfind(quote).expect("quote exists");
        let mut parts: Vec<String> = command[..left]
            .split_whitespace()
            .map(str::to_string)
            .collect();
        // 只有一个引号时原版 `mid(left+1, -1)` 取到字符串末尾。
        let (quoted, rest) = if right > left {
            (&command[left + 1..right], &command[right + 1..])
        } else {
            (&command[left + 1..], "")
        };
        parts.push(quoted.to_string());
        parts.extend(rest.split_whitespace().map(str::to_string));
        return parts;
    }
    if std::path::Path::new(command).is_file() {
        return vec![command.to_string()];
    }
    command.split_whitespace().map(str::to_string).collect()
}

/// 把 `-e` 收集到的原始参数转成原版 `Execute` 列表：只有第一个参数做
/// 二次拆分，其余原样保留。
fn execute_arguments(raw: Vec<String>) -> Vec<String> {
    let mut args = raw.into_iter();
    let Some(first) = args.next() else {
        return Vec::new();
    };
    let mut parsed = parse_nested_command(&first);
    parsed.extend(args);
    parsed
}

pub fn parse_from<I>(args: I) -> Cli
where
    I: IntoIterator<Item = String>,
{
    let mut cli = Cli::default();
    // 原版 `parseExecutePara` 先找 `-e`，找不到才用 `--execute`；重复出现时
    // 也以第一个为准。
    let mut execute_short: Option<Vec<String>> = None;
    let mut execute_long: Option<Vec<String>> = None;
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-e" | "--execute" => {
                let mut raw = Vec::new();
                while let Some(next) = args.peek() {
                    if OPTION_TOKENS.contains(&next.as_str()) {
                        break;
                    }
                    raw.push(args.next().expect("peeked argument"));
                }
                if !raw.is_empty() {
                    if arg == "-e" {
                        execute_short.get_or_insert(raw);
                    } else {
                        execute_long.get_or_insert(raw);
                    }
                }
                // 原版 Execute 分支同时把 KeepOpen 置 true，命令结束后终端不自动关。
                cli.keep_open = true;
            }
            "-C" | "--run-script" => {
                cli.script = args.next();
            }
            "--keep-open" => {
                cli.keep_open = true;
            }
            "-w" | "--workdir" | "--work-directory" => {
                cli.workdir = args.next();
            }
            "-t" | "--title" => {
                cli.title = args.next();
            }
            "-m" | "--window-mode" => {
                // 缺失值时留空串，交给 main 走“非法值打印 help”路径（原版
                // QCommandLineParser 缺值同样解析失败）。
                cli.window_mode = Some(args.next().unwrap_or_default());
            }
            "-h" | "--help" => cli.help = true,
            "-v" | "--version" => cli.version = true,
            other => {
                if let Some(value) = other.strip_prefix("--workdir=") {
                    cli.workdir = Some(value.to_string());
                } else if let Some(value) = other.strip_prefix("--work-directory=") {
                    cli.workdir = Some(value.to_string());
                } else if let Some(value) = other.strip_prefix("--title=") {
                    cli.title = Some(value.to_string());
                } else if let Some(value) = other.strip_prefix("--run-script=") {
                    cli.script = Some(value.to_string());
                } else if let Some(value) = other.strip_prefix("--window-mode=") {
                    cli.window_mode = Some(value.to_string());
                }
            }
        }
    }
    if let Some(raw) = execute_short.or(execute_long) {
        let parsed = execute_arguments(raw);
        if !parsed.is_empty() {
            cli.command = Some(parsed);
        }
    }
    cli
}

pub fn print_help() {
    println!(
        "用法: deepin-terminal [选项]\n\
         \n\
         选项:\n\
           -e, --execute <命令...>   在终端中执行命令（隐含 --keep-open）\n\
           -C, --run-script <脚本>   在 shell 中执行脚本\n\
               --keep-open           命令结束后保留终端，按任意键退出\n\
           -w, --work-directory <目录> 设置终端工作目录\n\
           -t, --title <标题>        设置终端标题\n\
           -m, --window-mode <模式>  设置终端开启的模式（normal, maximum, fullscreen, splitscreen）\n\
           -v, --version             显示版本号\n\
           -h, --help                显示帮助"
    );
}

#[cfg(test)]
mod cli_parse_tests {
    use super::parse_from;

    fn parse(args: &[&str]) -> super::Cli {
        parse_from(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn cli_parse_execute_implies_keep_open_and_stops_at_options() {
        let cli = parse(&["-e", "sh", "-c", "echo hi", "--keep-open"]);
        assert_eq!(
            cli.command,
            Some(vec!["sh".to_string(), "-c".to_string(), "echo hi".to_string()])
        );
        assert!(cli.keep_open, "-e 与原版一致隐含 keep-open");
    }

    #[test]
    fn cli_parse_keep_open_flag() {
        let cli = parse(&["--keep-open"]);
        assert!(cli.keep_open);
        assert_eq!(cli.command, None);
    }

    #[test]
    fn cli_parse_run_script() {
        assert_eq!(parse(&["-C", "echo hi"]).script.as_deref(), Some("echo hi"));
        assert_eq!(
            parse(&["--run-script=echo hi"]).script.as_deref(),
            Some("echo hi")
        );
        // `-C` 本身不置 keep-open（原版只有 -e/--keep-open 会置位）。
        assert!(!parse(&["-C", "echo hi"]).keep_open);
    }

    #[test]
    fn cli_parse_work_directory_aliases() {
        assert_eq!(parse(&["-w", "/tmp"]).workdir.as_deref(), Some("/tmp"));
        assert_eq!(
            parse(&["--work-directory", "/tmp"]).workdir.as_deref(),
            Some("/tmp")
        );
        assert_eq!(
            parse(&["--work-directory=/tmp"]).workdir.as_deref(),
            Some("/tmp")
        );
    }

    #[test]
    fn cli_parse_window_mode_aliases() {
        assert_eq!(
            parse(&["-m", "maximum"]).window_mode.as_deref(),
            Some("maximum")
        );
        assert_eq!(
            parse(&["--window-mode", "splitscreen"]).window_mode.as_deref(),
            Some("splitscreen")
        );
        assert_eq!(
            parse(&["--window-mode=fullscreen"]).window_mode.as_deref(),
            Some("fullscreen")
        );
        // 缺值时保留空串，由 main 按非法值打印 help。
        assert_eq!(parse(&["-m"]).window_mode.as_deref(), Some(""));
    }

    #[test]
    fn cli_parse_execute_stops_at_window_mode() {
        let cli = parse(&["-e", "echo", "hi", "-m", "normal"]);
        assert_eq!(cli.command, Some(vec!["echo".to_string(), "hi".to_string()]));
        assert_eq!(cli.window_mode.as_deref(), Some("normal"));
    }

    #[test]
    fn cli_parse_execute_splits_first_parameter_like_original() {
        // 原版 parseNestedQString：首个参数按空白拆成程序 + 参数。
        assert_eq!(
            parse(&["-e", "echo hi"]).command,
            Some(vec!["echo".to_string(), "hi".to_string()])
        );
        // 引号内整体保留。
        assert_eq!(
            parse(&["-e", "echo 'hello world'"]).command,
            Some(vec!["echo".to_string(), "hello world".to_string()])
        );
        // 后续参数不拆分。
        assert_eq!(
            parse(&["-e", "sh -c", "echo hi"]).command,
            Some(vec!["sh".to_string(), "-c".to_string(), "echo hi".to_string()])
        );
    }

    #[test]
    fn cli_parse_prefers_first_short_execute() {
        // 原版先 indexOf("-e")，再退回 "--execute"；重复时取第一个。
        assert_eq!(
            parse(&["-e", "echo", "first", "-e", "second"]).command,
            Some(vec!["echo".to_string(), "first".to_string()])
        );
        assert_eq!(
            parse(&["--execute", "echo", "long", "-e", "short"]).command,
            Some(vec!["short".to_string()])
        );
        assert_eq!(
            parse(&["--execute", "echo long"]).command,
            Some(vec!["echo".to_string(), "long".to_string()])
        );
    }
}
