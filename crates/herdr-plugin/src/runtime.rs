// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 标题与重启退避策略（纯逻辑，可单测）。
//!
//! 实际的标签操作由 gpterm 应用层完成（静态链接下只有它能拿到窗口上下文）；
//! 本模块只做「退出后该怎么反应」的决策，计时器也由宿主执行。

use std::time::Duration;

/// 连续失败上限：超过后停止自动重启，等用户手动重启。
pub const MAX_CONSECUTIVE_FAILURES: u32 = 5;
/// 失败后的重启退避（第 n 次失败取 `BACKOFF[n - 1]`）。
pub const BACKOFF: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(5),
    Duration::from_secs(5),
];
/// 正常退出（detach/quit）后的快速重启延迟：标签是常驻的，
/// TUI 退出不代表集成结束。
pub const CLEAN_RESTART_DELAY: Duration = Duration::from_millis(200);

/// 集成长生命周期状态（标题渲染用）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Restarting,
    Stopped,
}

/// 子进程退出后的决定；延迟由宿主执行。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartDecision {
    RestartAfter(Duration),
    Stop,
}

/// `herdr agent list` 的摘要（后续接入真实数据源）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AgentSummary {
    pub total: usize,
    pub blocked: usize,
}

/// `herdr agent list` 的摘要（agent 总数与 blocked 数）。
///
/// 输入是 CLI 的 JSON：`{"result":{"agents":[{"agent_status":"blocked",...}]}}`，
/// 状态取值见 socket API 的 AgentStatus：idle/working/blocked/done/unknown。
pub fn summarize_agents(json: &str) -> Option<AgentSummary> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let agents = value.get("result")?.get("agents")?.as_array()?;
    let blocked = agents
        .iter()
        .filter(|agent| agent.get("agent_status").and_then(|s| s.as_str()) == Some("blocked"))
        .count();
    Some(AgentSummary {
        total: agents.len(),
        blocked,
    })
}

/// 标签标题：`herdr [· N blocked | · N agents]`，停止态带后缀。
pub fn format_title(summary: AgentSummary, state: State, show_agent_status: bool) -> String {
    if state == State::Stopped {
        return "herdr（已停止）".to_string();
    }
    if !show_agent_status {
        return "herdr".to_string();
    }
    if summary.blocked > 0 {
        return format!("herdr · {} blocked", summary.blocked);
    }
    if summary.total > 0 {
        return format!("herdr · {} agents", summary.total);
    }
    "herdr".to_string()
}

/// 退出重启策略：记录连续失败次数，决定退避或停止。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RestartPolicy {
    failures: u32,
    stopped: bool,
}

impl RestartPolicy {
    /// 子进程退出：正常退出快速重开并清零失败；异常退出按退避递增，超限停止。
    pub fn on_exit(&mut self, code: Option<i32>, restart_on_exit: bool) -> RestartDecision {
        if self.stopped || !restart_on_exit {
            self.stopped = true;
            return RestartDecision::Stop;
        }
        if code == Some(0) {
            // 正常 detach/quit：会话还在，快速重开。
            self.failures = 0;
            return RestartDecision::RestartAfter(CLEAN_RESTART_DELAY);
        }
        self.failures += 1;
        if self.failures > MAX_CONSECUTIVE_FAILURES {
            self.stopped = true;
            return RestartDecision::Stop;
        }
        RestartDecision::RestartAfter(BACKOFF[(self.failures - 1) as usize])
    }

    /// 手动/成功重启后清零。
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub fn stopped(&self) -> bool {
        self.stopped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_exit_restarts_quickly_and_resets_failures() {
        let mut policy = RestartPolicy::default();
        assert_eq!(
            policy.on_exit(Some(1), true),
            RestartDecision::RestartAfter(BACKOFF[0])
        );
        assert_eq!(policy.failures(), 1);
        assert_eq!(
            policy.on_exit(Some(0), true),
            RestartDecision::RestartAfter(CLEAN_RESTART_DELAY)
        );
        assert_eq!(policy.failures(), 0);
    }

    #[test]
    fn failures_back_off_then_give_up() {
        let mut policy = RestartPolicy::default();
        let mut delays = Vec::new();
        for _ in 0..MAX_CONSECUTIVE_FAILURES {
            match policy.on_exit(Some(2), true) {
                RestartDecision::RestartAfter(delay) => delays.push(delay),
                RestartDecision::Stop => panic!("不应提前停止"),
            }
        }
        assert_eq!(delays, BACKOFF);
        assert_eq!(policy.on_exit(Some(2), true), RestartDecision::Stop);
        assert!(policy.stopped());
        // 停止后手动重启清零。
        policy.reset();
        assert_eq!(policy.failures(), 0);
        assert!(!policy.stopped());
    }

    #[test]
    fn restart_disabled_stops_on_exit() {
        let mut policy = RestartPolicy::default();
        assert_eq!(policy.on_exit(Some(0), false), RestartDecision::Stop);
        assert!(policy.stopped());
    }

    #[test]
    fn summarize_agents_counts_blocked() {
        let json = r#"{"id":"cli:agent:list","result":{"type":"agent_list","agents":[
            {"agent_status":"working","pane_id":"w1:p1"},
            {"agent_status":"blocked","pane_id":"w1:p2"},
            {"agent_status":"idle","pane_id":"w1:p3"}
        ]}}"#;
        assert_eq!(
            summarize_agents(json),
            Some(AgentSummary {
                total: 3,
                blocked: 1
            })
        );
        assert_eq!(
            summarize_agents(r#"{"result":{"agents":[]}}"#),
            Some(AgentSummary::default())
        );
        // 非 JSON / 缺字段 → None（调用方保持原标题）。
        assert_eq!(summarize_agents("not json"), None);
        assert_eq!(summarize_agents(r#"{"result":{}}"#), None);
    }

    #[test]
    fn titles_summarize_agents_and_state() {
        let none = AgentSummary::default();
        let two = AgentSummary {
            total: 2,
            blocked: 0,
        };
        let blocked = AgentSummary {
            total: 3,
            blocked: 1,
        };
        assert_eq!(format_title(none, State::Running, true), "herdr");
        assert_eq!(format_title(two, State::Running, true), "herdr · 2 agents");
        assert_eq!(format_title(blocked, State::Running, true), "herdr · 1 blocked");
        assert_eq!(format_title(blocked, State::Running, false), "herdr");
        assert_eq!(format_title(blocked, State::Stopped, true), "herdr（已停止）");
        assert_eq!(format_title(blocked, State::Restarting, true), "herdr · 1 blocked");
    }
}
