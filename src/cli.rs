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
    pub help: bool,
    pub version: bool,
}

/// 与原版 `parseExecutePara` 的终止符一致：`-e` 的参数遇到下一个选项即停止。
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

pub fn parse() -> Cli {
    parse_from(std::env::args().skip(1))
}

pub fn parse_from<I>(args: I) -> Cli
where
    I: IntoIterator<Item = String>,
{
    let mut cli = Cli::default();
    let mut args = args.into_iter().peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-e" | "--execute" => {
                let mut command = Vec::new();
                while let Some(next) = args.peek() {
                    if OPTION_TOKENS.contains(&next.as_str()) {
                        break;
                    }
                    command.push(args.next().expect("peeked argument"));
                }
                if !command.is_empty() {
                    cli.command = Some(command);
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
                }
            }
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
}
