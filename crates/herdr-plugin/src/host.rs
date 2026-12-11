// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 宿主无关的基础类型：标签句柄、日志级别、终端启动描述。

/// 标签句柄：等于承载 herdr TUI 的终端 pane id（窗口内唯一且稳定，
/// 不随标签重排失效）。
pub type TabId = u64;

/// 日志级别（不引入 log crate，保持本 crate 零依赖之外的 sha2 最小依赖）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

/// 创建终端标签的请求。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalSpec {
    pub title: String,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    /// 标签不可关闭：不显示关闭钮，所有关闭/拖出路径拒绝。
    pub unclosable: bool,
    /// 子进程退出后由集成决定是否重启。
    pub restart_on_exit: bool,
}
