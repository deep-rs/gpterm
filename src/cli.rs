// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Minimal CLI compatible with the options most users of deepin-terminal rely
//! on: `deepin-terminal [-e command args...] [--workdir DIR] [-t TITLE]`.

#[derive(Clone, Debug, Default)]
pub struct Cli {
    pub command: Option<Vec<String>>,
    pub workdir: Option<String>,
    pub title: Option<String>,
    pub help: bool,
    pub version: bool,
}

pub fn parse() -> Cli {
    let mut cli = Cli::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-e" | "--execute" => {
                let mut command = Vec::new();
                for next in args.by_ref() {
                    command.push(next);
                }
                if !command.is_empty() {
                    cli.command = Some(command);
                }
            }
            "-w" | "--workdir" => {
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
                } else if let Some(value) = other.strip_prefix("--title=") {
                    cli.title = Some(value.to_string());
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
           -e, --execute <命令...>   在终端中执行命令\n\
           -w, --workdir <目录>      设置终端工作目录\n\
           -t, --title <标题>        设置终端标题\n\
           -v, --version             显示版本号\n\
           -h, --help                显示帮助"
    );
}
