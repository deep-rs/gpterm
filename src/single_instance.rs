// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 单实例与参数转发（对齐 `src/main/main.cpp` + `DBusManager` 的语义）。
//!
//! 在 session bus 注册 `org.velaos.term`（对象 `/window`，方法 `entry(as)`）：
//! 第一个实例持有名字并开窗；后续实例把命令行参数发给已有实例后退出。
//! 注册失败一律按“已有实例”处理，与 `initDBus()` 返回 false 的分支一致。
//!
//! 使用 gpterm 自己的服务名：沿用其他终端的名字会互相“认为对方已运行”，
//! 把参数转发给别的进程。

use std::io;
use std::thread;

use zbus::blocking::connection::Connection;
use zbus::blocking::MessageIterator;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::message::Type as MessageType;
use zbus::{MatchRule, Message};

/// 单实例服务名：与原版 `dbusmanager.h` 的 `TERMINALSERVER` /
/// `TERMINALINTERFACE` 同构，但改用本应用自己的 id，避免与原版终端冲突。
pub const SERVICE: &str = "org.velaos.term";
pub const PATH: &str = "/window";
pub const INTERFACE: &str = "org.velaos.term";

/// 本进程能否成为主实例。
pub enum Role {
    /// 已持有服务名；后台线程持续接收 `entry`。
    Primary,
    /// 服务名已被其它实例持有。
    AlreadyRunning,
    /// 连不上 session bus（原版同样无法注册，按已有实例处理）。
    BusUnavailable(String),
}

/// 规范化启动参数（原版 `main()` 的 dsg-terminal-exec 与 `-w` 补全）：
/// - `dsg-terminal-exec://<percent-encoded>` → 追加 `-e <decoded>`（原 URL
///   参数本身保留，解析器会忽略未知位置参数）；
/// - 没有 `-w`/`--work-directory` 时追加 `-w <当前目录>`。
pub fn normalize_launch_args(mut args: Vec<String>) -> Vec<String> {
    let mut exec_command = None;
    for arg in &args {
        if arg.starts_with("dsg-terminal-exec://") {
            // 原版 `execCMD.remove(...)` 会移除串内所有出现处。
            exec_command = Some(percent_decode(
                &arg.replace("dsg-terminal-exec://", ""),
            ));
            break;
        }
    }
    if let Some(command) = exec_command {
        args.push("-e".to_string());
        args.push(command);
    }
    // 原版只认 `-w` 与 `--work-directory` 两个精确 token。
    if !has_explicit_workdir(&args) {
        if let Ok(cwd) = std::env::current_dir() {
            args.push("-w".to_string());
            args.push(cwd.to_string_lossy().into_owned());
        }
    }
    args
}

/// 用户是否显式指定了工作目录。`normalize_launch_args` 会自动补当前目录，
/// 因此“要不要用 `workdir`”不能只看解析结果是否为空；会话恢复也用它判断
/// 这次启动是否被 `-w` 指定了目标。
pub fn has_explicit_workdir(args: &[String]) -> bool {
    args.iter()
        .any(|arg| matches!(arg.as_str(), "-w" | "--work-directory"))
}

/// QUrl::fromPercentEncoding 的等价实现（非法 `%` 原样保留，UTF-8 解码）。
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
            {
                out.push(high * 16 + low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// 尝试注册服务名；成功时在后台线程接收 `entry` 并投递到 `entries`。
pub fn start(entries: async_channel::Sender<Vec<String>>) -> Role {
    let connection = match Connection::session() {
        Ok(connection) => connection,
        Err(error) => return Role::BusUnavailable(error.to_string()),
    };
    // 原版 registerService 不排队、不替换已有实例。
    let reply = match connection
        .request_name_with_flags(SERVICE, RequestNameFlags::DoNotQueue.into())
    {
        Ok(reply) => reply,
        // DoNotQueue 时已有实例持有名字会直接返回 NameTaken，等价于原版
        // registerService 失败。
        Err(zbus::Error::NameTaken) => return Role::AlreadyRunning,
        Err(error) => return Role::BusUnavailable(error.to_string()),
    };
    if !matches!(reply, RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) {
        return Role::AlreadyRunning;
    }
    let rule = match MatchRule::builder()
        .msg_type(MessageType::MethodCall)
        .path(PATH)
        .and_then(|builder| builder.interface(INTERFACE))
    {
        Ok(builder) => builder.build(),
        Err(error) => return Role::BusUnavailable(error.to_string()),
    };
    thread::Builder::new()
        .name("terminal-dbus".to_string())
        .spawn(move || serve(&connection, rule, entries))
        .ok();
    Role::Primary
}

fn serve(
    connection: &Connection,
    rule: MatchRule<'static>,
    entries: async_channel::Sender<Vec<String>>,
) {
    let Ok(messages) = MessageIterator::for_match_rule(rule, connection, Some(16)) else {
        return;
    };
    for message in messages {
        let Ok(message) = message else {
            break;
        };
        if message.header().member().map(|member| member.as_str()) != Some("entry") {
            continue;
        }
        let args = message
            .body()
            .deserialize::<(Vec<String>,)>()
            .map(|(args,)| args)
            .unwrap_or_default();
        let _ = entries.send_blocking(args);
        let header = message.header();
        if let Ok(reply) = Message::method_return(&header).and_then(|builder| builder.build(&())) {
            let _ = connection.send(&reply);
        }
    }
}

/// 把参数转发给已运行实例（原版 `DBusManager::callTerminalEntry`）。
pub fn forward(args: &[String]) -> io::Result<()> {
    let connection = Connection::session()
        .map_err(|error| io::Error::new(io::ErrorKind::Other, error.to_string()))?;
    let message = Message::method_call(PATH, "entry")
        .and_then(|builder| builder.destination(SERVICE))
        .and_then(|builder| builder.interface(INTERFACE))
        .and_then(|builder| builder.build(&(args.to_vec(),)))
        .map_err(|error| io::Error::new(io::ErrorKind::Other, error.to_string()))?;
    connection
        .send(&message)
        .map_err(|error| io::Error::new(io::ErrorKind::Other, error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decoding_matches_qurl() {
        assert_eq!(percent_decode("echo%20hi"), "echo hi");
        assert_eq!(percent_decode("a%2Fb%3Fc"), "a/b?c");
        // 非法百分号原样保留。
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        // UTF-8 多字节。
        assert_eq!(percent_decode("%E4%B8%AD%E6%96%87"), "中文");
    }

    #[test]
    fn launch_args_append_exec_and_workdir() {
        let args = normalize_launch_args(vec![
            "dsg-terminal-exec://echo%20hi".to_string(),
        ]);
        assert_eq!(args[0], "dsg-terminal-exec://echo%20hi");
        assert!(args.iter().any(|arg| arg == "-e"));
        let exec = args.iter().position(|arg| arg == "-e").unwrap();
        assert_eq!(args[exec + 1], "echo hi");
        assert!(args.iter().any(|arg| arg == "-w"));
    }

    #[test]
    fn launch_args_keep_existing_workdir() {
        for args in [
            vec!["-w".to_string(), "/tmp".to_string()],
            vec!["--work-directory".to_string(), "/tmp".to_string()],
        ] {
            let normalized = normalize_launch_args(args.clone());
            assert_eq!(normalized, args, "已有工作目录时参数不应被改动");
        }
        // 原版用精确 token 判断：`--work-directory=...` 仍会补一个 `-w cwd`。
        let normalized = normalize_launch_args(vec!["--work-directory=/tmp".to_string()]);
        assert!(normalized.iter().any(|arg| arg == "-w"));
        let cwd = std::env::current_dir().unwrap();
        let cwd = cwd.to_string_lossy();
        assert_eq!(normalized.last().map(String::as_str), Some(cwd.as_ref()));
    }

    #[test]
    fn launch_args_without_url_only_add_workdir() {
        let args = normalize_launch_args(vec!["-t".to_string(), "x".to_string()]);
        assert!(!args.iter().any(|arg| arg == "-e"));
        assert!(args.iter().any(|arg| arg == "-w"));
    }

    #[test]
    fn explicit_workdir_detection_matches_original_tokens() {
        let args = |list: &[&str]| list.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        assert!(has_explicit_workdir(&args(&["-w", "/tmp"])));
        assert!(has_explicit_workdir(&args(&["--work-directory", "/tmp"])));
        assert!(!has_explicit_workdir(&args(&[])));
        // 原版只看精确 token：紧凑/等号写法不算，仍会补当前目录。
        assert!(!has_explicit_workdir(&args(&["-w/tmp"])));
        assert!(!has_explicit_workdir(&args(&["--work-directory=/tmp"])));
    }
}
