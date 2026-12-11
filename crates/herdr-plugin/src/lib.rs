// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! gpterm 与 herdr 之间的桥接逻辑。
//!
//! 本 crate 静态链接进 gpterm，不依赖 gpui/dtk-gpui：这里只有可单测的探测、
//! 下载、标题与重启策略；窗口/标签操作由 gpterm 应用层完成。

pub mod discovery;
pub mod download;
pub mod host;
pub mod runtime;

pub use host::{Level, TabId, TerminalSpec};
pub use runtime::{
    AgentSummary, RestartDecision, RestartPolicy, State, format_title, summarize_agents,
};
