// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 命令行解析，对齐原版 `Utils::parseCommandLine` / `parseExecutePara`
//!（Qt 5 `QCommandLineParser`，`ParseAsCompactedShortOptions`）。
//!
//! 原版流程有两层：
//! 1. `QCommandLineParser` 解析普通选项：长选项 `--name`/`--name=value`、
//!    短选项可紧凑（`-mnormal`、`-qe echo`）、值选项会无条件吞掉下一个
//!    token（即使它以 `-` 开头）、`--` 之后全部视为位置参数；
//! 2. `parseExecutePara` 在普通解析之前按**精确 token** `-e`/`--execute`
//!    截取执行命令：从该 token 到下一个已知选项（含 `-h/--help` 等）之间的
//!    所有参数都是命令，且只有第一个参数按 `parseNestedQString` 再拆分。
//!
//! 命令只在 `-e`/`--execute` 的精确 token 上截取；`-efoo`、`-e=foo`、
//! `--execute=foo` 这些 Qt 紧凑/等号写法在原版会因 `indexOf` 找不到精确
//! token 而误收集全部参数（会试图把程序自身当 shell 程序执行），这里按
//! 显然意图解析为命令，不复制该缺陷。

#[derive(Clone, Debug, Default)]
pub struct Cli {
    pub command: Option<Vec<String>>,
    pub workdir: Option<String>,
    /// `workdir` 是否由用户显式给出：`normalize_launch_args` 会自动补当前
    /// 目录，会话恢复不能把自动补的目录当成“用户指定了目标”。由 main 在
    /// 规范化参数之前判定并写入，不属于命令行选项。
    pub workdir_explicit: bool,
    /// 原版 `-C/--run-script`：在 shell 里执行的脚本串。
    pub script: Option<String>,
    /// 原版 `--keep-open`；`-e` 也会隐含置位（原版 Bug#42864）。
    pub keep_open: bool,
    /// 原版 `-q/--quake-mode`。雷神窗口本身在 T27 接入。
    pub quake_mode: bool,
    /// 原版 `-m/--window-mode`：`normal|maximum|fullscreen|splitscreen`。
    /// 原版在 `appControl` 时校验，非法值打印 help 后退出。
    pub window_mode: Option<String>,
    pub help: bool,
    pub help_all: bool,
    pub version: bool,
    /// Qt 解析失败文案（已本地化）；main 负责打印 `gpterm: …` 并退出 1。
    pub error: Option<String>,
}

/// 原版 `parseExecutePara` 的终止符列表（顺序无关，均为精确 token）。
const OPTION_TOKENS: &[&str] = &[
    "-e",
    "--execute",
    "-h",
    "--help",
    "-v",
    "--version",
    "-w",
    "--work-directory",
    "-q",
    "--quake-mode",
    "-m",
    "--window-mode",
    "--keep-open",
    "-C",
    "--run-script",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueOption {
    WorkDirectory,
    WindowMode,
    Execute,
    Script,
}

impl ValueOption {
    fn from_short(short: char) -> Option<Self> {
        match short {
            'w' => Some(Self::WorkDirectory),
            'm' => Some(Self::WindowMode),
            'e' => Some(Self::Execute),
            'C' => Some(Self::Script),
            _ => None,
        }
    }

    fn from_long(long: &str) -> Option<Self> {
        match long {
            "work-directory" => Some(Self::WorkDirectory),
            "window-mode" => Some(Self::WindowMode),
            "execute" => Some(Self::Execute),
            "run-script" => Some(Self::Script),
            _ => None,
        }
    }
}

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

fn remove_first(args: &mut Vec<String>, target: &str) {
    if let Some(index) = args.iter().position(|arg| arg == target) {
        args.remove(index);
    }
}

/// 原版 `parseExecutePara`：先找精确 `-e`，找不到再找 `--execute`；收集到
/// 下一个已知选项 token 为止，并从参数表里删掉该选项与收集到的参数。
fn extract_execute(args: Vec<String>) -> (Option<Vec<String>>, Vec<String>) {
    let index = args
        .iter()
        .position(|arg| arg == "-e")
        .or_else(|| args.iter().position(|arg| arg == "--execute"));
    let Some(index) = index else {
        return (None, args);
    };
    let chosen = args[index].clone();
    let start = index + 1;
    let mut end = start;
    while end < args.len() && !OPTION_TOKENS.contains(&args[end].as_str()) {
        end += 1;
    }
    let params = args[start..end].to_vec();
    let mut cleaned = Vec::with_capacity(args.len() - (end - start));
    cleaned.extend_from_slice(&args[..index]);
    cleaned.extend_from_slice(&args[end..]);
    // 原版无论选中哪个，都会 removeOne("-e") 与 removeOne("--execute")；
    // 被选中的 token 已随分割丢弃，这里只需删掉另一个短/长形式。
    if chosen == "-e" {
        remove_first(&mut cleaned, "--execute");
    } else {
        remove_first(&mut cleaned, "-e");
    }
    (Some(params), cleaned)
}

fn unknown_option(name: &str) -> String {
    crate::i18n::tr_args("未知选项“{}”。", &[std::borrow::Cow::Borrowed(name)])
}

fn unknown_compact_options(chars: &[char]) -> String {
    if chars.len() == 1 {
        return unknown_option(&chars[0].to_string());
    }
    let list = chars
        .iter()
        .map(char::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    crate::i18n::tr_args("未知选项：{}。", &[std::borrow::Cow::Borrowed(&list)])
}

fn missing_value(option: &str) -> String {
    crate::i18n::tr_args("“{}”之后缺少值。", &[std::borrow::Cow::Borrowed(option)])
}

fn unexpected_value(option: &str) -> String {
    crate::i18n::tr_args("“{}”之后的异常值。", &[std::borrow::Cow::Borrowed(option)])
}

fn assign_value(cli: &mut Cli, compact_execute: &mut Vec<String>, option: ValueOption, value: String) {
    match option {
        ValueOption::WorkDirectory => cli.workdir = Some(value),
        ValueOption::WindowMode => cli.window_mode = Some(value),
        ValueOption::Script => cli.script = Some(value),
        ValueOption::Execute => {
            // `-efoo` / `--execute=foo` 没有精确 token，原版会走有缺陷的
            // 全参数收集；这里按 Qt 解析出的值作为命令（见模块注释）。
            cli.keep_open = true;
            compact_execute.push(value);
        }
    }
}

/// 解析 `gpterm` 的启动参数（不含 argv[0]）。
pub fn parse_from<I>(args: I) -> Cli
where
    I: IntoIterator<Item = String>,
{
    let args: Vec<String> = args.into_iter().collect();
    let (exact_execute, cleaned) = extract_execute(args);
    let mut cli = Cli::default();
    if exact_execute.is_some() {
        cli.keep_open = true;
    }
    let mut compact_execute: Vec<String> = Vec::new();
    let mut index = 0;
    let mut options_done = false;
    while index < cleaned.len() {
        let arg = &cleaned[index];
        if options_done || arg == "-" || !arg.starts_with('-') {
            index += 1;
            continue;
        }
        if arg == "--" {
            options_done = true;
            index += 1;
            continue;
        }
        if let Some(long) = arg.strip_prefix("--") {
            let (name, inline) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (long, None),
            };
            let option = ValueOption::from_long(name);
            match (option, inline) {
                (Some(option), Some(value)) => {
                    assign_value(&mut cli, &mut compact_execute, option, value);
                }
                (Some(option), None) => {
                    index += 1;
                    if index >= cleaned.len() {
                        // Qt 在缺值时仍把该选项标记为已设置；已有值时保留旧值。
                        if option == ValueOption::WindowMode && cli.window_mode.is_none() {
                            cli.window_mode = Some(String::new());
                        }
                        cli.error = Some(missing_value(&format!("--{name}")));
                        break;
                    }
                    let value = cleaned[index].clone();
                    assign_value(&mut cli, &mut compact_execute, option, value);
                }
                (None, inline) => {
                    let is_flag = matches!(name, "help" | "help-all" | "version" | "keep-open" | "quake-mode");
                    if !is_flag {
                        cli.error = Some(unknown_option(name));
                        break;
                    }
                    if inline.is_some() {
                        cli.error = Some(unexpected_value(&format!("--{name}")));
                        break;
                    }
                    match name {
                        "help" => cli.help = true,
                        "help-all" => cli.help_all = true,
                        "version" => cli.version = true,
                        "keep-open" => cli.keep_open = true,
                        "quake-mode" => cli.quake_mode = true,
                        _ => unreachable!(),
                    }
                }
            }
            index += 1;
            continue;
        }
        // 单横线紧凑短选项：-hv、-qe echo、-mnormal、-w/tmp、-w=-x。
        let body: Vec<char> = arg[1..].chars().collect();
        let mut position = 0;
        let mut unknowns = Vec::new();
        while position < body.len() {
            let short = body[position];
            match short {
                'h' => {
                    cli.help = true;
                    position += 1;
                }
                'v' => {
                    cli.version = true;
                    position += 1;
                }
                'q' => {
                    cli.quake_mode = true;
                    position += 1;
                }
                _ => {
                    if let Some(option) = ValueOption::from_short(short) {
                        let rest: String = body[position + 1..].iter().collect();
                        let value = if rest.is_empty() {
                            index += 1;
                            if index >= cleaned.len() {
                                if option == ValueOption::WindowMode
                                    && cli.window_mode.is_none()
                                {
                                    cli.window_mode = Some(String::new());
                                }
                                cli.error = Some(missing_value(&format!("-{short}")));
                                break;
                            }
                            cleaned[index].clone()
                        } else {
                            rest.strip_prefix('=').unwrap_or(&rest).to_string()
                        };
                        assign_value(&mut cli, &mut compact_execute, option, value);
                        position = body.len();
                    } else {
                        unknowns.push(short);
                        position += 1;
                    }
                }
            }
        }
        if cli.error.is_some() {
            break;
        }
        if !unknowns.is_empty() {
            cli.error = Some(unknown_compact_options(&unknowns));
            break;
        }
        index += 1;
    }
    if cli.error.is_none() {
        if let Some(raw) = exact_execute {
            let parsed = execute_arguments(raw);
            if !parsed.is_empty() {
                cli.command = Some(parsed);
            }
        } else if let Some(value) = compact_execute.last() {
            let parsed = execute_arguments(vec![value.clone()]);
            if !parsed.is_empty() {
                cli.command = Some(parsed);
            }
        }
    }
    cli
}

/// 原版 `QCommandLineParser::showHelp` 的等价输出（zh_CN，80 列换行）。
pub fn print_help(program: &str) {
    println!(
        "{}",
        crate::i18n::tr_args(
            "用法：{} [选项]",
            &[std::borrow::Cow::Borrowed(program)],
        )
    );
    println!(
        "{}",
        crate::t!("终端是一款集工作区、多窗口、远程管理、雷神模式等功能的高级终端模拟器。")
    );
    println!();
    println!("{}", crate::t!("选项："));
    println!("  -h, --help                      {}", crate::t!("在命令行选项上显示帮助。"));
    println!("  --help-all                      {}", crate::t!("显示包括 Qt 特有选项的帮助。"));
    println!("  -v, --version                   {}", crate::t!("显示版本信息。"));
    println!("  -w, --work-directory <path>     {}", crate::t!("设置终端的启动目录"));
    println!("  -e, --execute <command>         {}", crate::t!("在终端中运行一个程序"));
    println!("  -q, --quake-mode                {}", crate::t!("设置终端以雷神模式启动"));
    println!(
        "  -m, --window-mode <state-mode>  {}",
        crate::t!("设置终端开启的模式 (normal, maximum, fullscreen,")
    );
    println!("                                  splitscreen)");
    println!("  --keep-open                     {}", crate::t!("设置终端显示命令或脚本执行后的结果"));
    println!("  -C, --run-script <script>       {}", crate::t!("在终端中允许脚本字符串"));
}

/// 原版 `QCommandLineParser::showVersion`：应用名 + 版本号。
pub fn print_version() {
    println!("gpterm {}", env!("CARGO_PKG_VERSION"));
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
        assert!(cli.error.is_none());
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
    fn cli_parse_work_directory_forms() {
        assert_eq!(parse(&["-w", "/tmp"]).workdir.as_deref(), Some("/tmp"));
        assert_eq!(
            parse(&["--work-directory", "/tmp"]).workdir.as_deref(),
            Some("/tmp")
        );
        assert_eq!(
            parse(&["--work-directory=/tmp"]).workdir.as_deref(),
            Some("/tmp")
        );
        assert_eq!(parse(&["-w/tmp"]).workdir.as_deref(), Some("/tmp"));
        assert_eq!(parse(&["-w=/tmp"]).workdir.as_deref(), Some("/tmp"));
        assert_eq!(parse(&["-w="]).workdir.as_deref(), Some(""));
        // 值选项无条件吞掉下一个 token，即使它看起来像选项。
        let cli = parse(&["-w", "-q"]);
        assert_eq!(cli.workdir.as_deref(), Some("-q"));
        assert!(!cli.quake_mode);
        // 重复出现时 value() 取最后一个（值列表仍保留全部）。
        assert_eq!(
            parse(&["--work-directory=/tmp", "-w", "/var"])
                .workdir
                .as_deref(),
            Some("/var")
        );
        assert_eq!(
            parse(&["-w", "/tmp", "-w", "/var"]).workdir.as_deref(),
            Some("/var")
        );
    }

    #[test]
    fn cli_parse_work_directory_missing_value_is_error() {
        assert_eq!(
            parse(&["-w"]).error.as_deref(),
            Some("“-w”之后缺少值。")
        );
        assert_eq!(
            parse(&["--work-directory"]).error.as_deref(),
            Some("“--work-directory”之后缺少值。")
        );
        assert_eq!(
            parse(&["-qw"]).error.as_deref(),
            Some("“-w”之后缺少值。")
        );
        // 已有值时保留旧值，仅报解析错误（Qt value() 语义）。
        let cli = parse(&["-w", "/tmp", "-w"]);
        assert_eq!(cli.workdir.as_deref(), Some("/tmp"));
        assert!(cli.error.is_some());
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
        assert_eq!(parse(&["-mnormal"]).window_mode.as_deref(), Some("normal"));
        // 缺值时 Qt 仍标记 isSet(m) 且 value=""；main 先按非法模式打印 help。
        let cli = parse(&["-m"]);
        assert_eq!(cli.window_mode.as_deref(), Some(""));
        assert_eq!(cli.error.as_deref(), Some("“-m”之后缺少值。"));
        // 已有合法值时保留旧值。
        let cli = parse(&["-m", "normal", "-m"]);
        assert_eq!(cli.window_mode.as_deref(), Some("normal"));
        assert!(cli.error.is_some());
    }

    #[test]
    fn cli_parse_compact_short_options() {
        let cli = parse(&["-hv"]);
        assert!(cli.help && cli.version);
        let cli = parse(&["-hq"]);
        assert!(cli.help && cli.quake_mode);
        let cli = parse(&["-qe", "echo"]);
        assert!(cli.quake_mode);
        assert_eq!(cli.command, Some(vec!["echo".to_string()]));
        assert!(cli.keep_open);
        // 值选项后的剩余字符属于值，不再当短选项。
        let cli = parse(&["-wq", "/tmp"]);
        assert_eq!(cli.workdir.as_deref(), Some("q"));
        assert!(!cli.quake_mode);
        assert_eq!(parse(&["-qw", "/tmp"]).workdir.as_deref(), Some("/tmp"));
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

    #[test]
    fn cli_parse_execute_unknown_options_become_command_arguments() {
        let cli = parse(&["-e", "echo", "--foo", "-t", "x"]);
        assert_eq!(
            cli.command,
            Some(vec![
                "echo".to_string(),
                "--foo".to_string(),
                "-t".to_string(),
                "x".to_string()
            ])
        );
        assert!(cli.error.is_none());
    }

    #[test]
    fn cli_parse_unknown_and_unexpected_options_match_qt_errors() {
        assert_eq!(
            parse(&["--foo"]).error.as_deref(),
            Some("未知选项“foo”。")
        );
        assert_eq!(parse(&["-t", "x"]).error.as_deref(), Some("未知选项“t”。"));
        assert_eq!(
            parse(&["-qfoo"]).error.as_deref(),
            Some("未知选项：f, o, o。")
        );
        assert_eq!(
            parse(&["--keep-open=x"]).error.as_deref(),
            Some("“--keep-open”之后的异常值。")
        );
        assert_eq!(
            parse(&["--task-status"]).error.as_deref(),
            Some("未知选项“task-status”。")
        );
    }

    #[test]
    fn cli_parse_help_version_and_end_of_options() {
        assert!(parse(&["-h"]).help);
        assert!(parse(&["--help"]).help);
        assert!(parse(&["--help-all"]).help_all);
        assert!(parse(&["-v"]).version);
        assert!(parse(&["--version"]).version);
        let cli = parse(&["--", "-h"]);
        assert!(!cli.help);
        // 位置参数不报错，选项在位置参数之后仍生效。
        let cli = parse(&["pos", "-w", "/tmp"]);
        assert!(cli.error.is_none());
        assert_eq!(cli.workdir.as_deref(), Some("/tmp"));
    }

    #[test]
    fn cli_parse_execute_with_equals_or_compact_value_is_sane() {
        // 原版这些写法会误收集全部参数（模块注释）；这里按 Qt 解析值执行。
        for (args, expected) in [
            (vec!["-efoo"], vec!["foo"]),
            (vec!["-e=foo"], vec!["foo"]),
            (vec!["--execute=echo hi"], vec!["echo", "hi"]),
        ] {
            let cli = parse(&args);
            assert_eq!(cli.command, Some(expected.iter().map(|s| s.to_string()).collect::<Vec<_>>()), "{args:?}");
            assert!(cli.keep_open);
            assert!(cli.error.is_none());
        }
    }

    #[test]
    fn cli_parse_execute_followed_by_option_leaves_option_active() {
        let cli = parse(&["-e", "-q"]);
        assert_eq!(cli.command, None);
        assert!(cli.quake_mode);
        assert!(cli.keep_open);
        let cli = parse(&["-e", "echo", "-w", "/tmp"]);
        assert_eq!(cli.command, Some(vec!["echo".to_string()]));
        assert_eq!(cli.workdir.as_deref(), Some("/tmp"));
    }
}
