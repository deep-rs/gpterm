// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 会话现场持久化（`session.json`）：退出前记住普通窗口的标签、分屏结构和
//! 每个窗格的当前目录，下次启动直接恢复，省得用户从零开始。
//!
//! 这里只放数据模型与纯计算（解析、结构校验、目录可用性）；终端的创建与
//! 当前目录的读取在 `app.rs`，便于脱离 GPUI 单测。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::config::config_dir;

/// 一个普通窗口的现场。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// 选中的标签下标（恢复时越界按最后一个处理）。
    #[serde(default)]
    pub active_tab: usize,
    #[serde(default)]
    pub tabs: Vec<TabSession>,
}

impl Session {
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    fn path() -> PathBuf {
        config_dir().join("session.json")
    }

    /// 读取上次退出的现场；文件不存在或内容损坏都按“没有现场”处理，
    /// 下次启动走默认单标签。
    pub fn load() -> Option<Self> {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut session: Self = serde_json::from_str(&text).ok()?;
        session.sanitize();
        (!session.is_empty()).then_some(session)
    }

    /// 写回现场；失败只记日志（会话恢复是尽力而为，不能影响退出）。
    pub fn save(&self) {
        if let Err(error) = self.save_to(&Self::path()) {
            log::warn!("session: 保存会话失败: {error}");
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // 先写临时文件再改名：启动时读到的永远是完整内容（进程可能被强杀）。
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }

    /// 丢弃无法恢复的内容并夹取越界值。
    pub fn sanitize(&mut self) {
        self.tabs = std::mem::take(&mut self.tabs)
            .into_iter()
            .filter_map(|mut tab| {
                tab.layout = tab.layout.sanitize()?;
                Some(tab)
            })
            .collect();
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len().saturating_sub(1);
        }
    }
}

/// 一个标签的现场。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabSession {
    #[serde(default)]
    pub layout: Layout,
}

/// 标签内的分屏树：`Pane` 是叶窗格，`Split` 对应一个分屏容器。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Layout {
    /// 叶窗格：恢复时在该目录开一个 shell。
    Pane {
        #[serde(default)]
        cwd: String,
    },
    /// 分屏容器：`vertical` 为左右排布，`ratio` 是第一个孩子的占比。
    Split {
        #[serde(default = "default_vertical")]
        vertical: bool,
        #[serde(default = "default_ratio")]
        ratio: f32,
        #[serde(default)]
        active: usize,
        #[serde(default)]
        children: Vec<Layout>,
    },
}

fn default_vertical() -> bool {
    true
}

fn default_ratio() -> f32 {
    0.5
}

impl Default for Layout {
    fn default() -> Self {
        Self::Pane { cwd: String::new() }
    }
}

impl Layout {
    /// 结构校验：空容器丢弃、单孩子容器折叠，比例与选中下标夹到合法区间。
    pub fn sanitize(self) -> Option<Self> {
        match self {
            Self::Pane { cwd } => Some(Self::Pane { cwd }),
            Self::Split {
                vertical,
                ratio,
                active,
                children,
            } => {
                let mut children: Vec<Self> =
                    children.into_iter().filter_map(Self::sanitize).collect();
                match children.len() {
                    0 => None,
                    // 单孩子容器等价于孩子本身，恢复时不应产生无意义的分屏。
                    1 => children.pop(),
                    count => Some(Self::Split {
                        vertical,
                        ratio: clamp_ratio(ratio),
                        active: active.min(count - 1),
                        children,
                    }),
                }
            }
        }
    }
}

/// 分屏比例限制：与拖动分屏线时的下限一致（两侧都留得下最小窗格）。
pub fn clamp_ratio(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(0.05, 0.95)
    } else {
        0.5
    }
}

/// 恢复用的目录：不存在或进不去时退回 `fallback`，避免 shell 起在不可用
/// 的目录里直接失败。
///
/// `chdir` 只看进入权限（x），但 `read_dir` 能成功才说明目录确实可用；
/// 例如在 sudo 会话里 `cd /root` 后退出，再以普通用户启动时它存在却进不去。
pub fn usable_cwd(cwd: &str, fallback: &str) -> String {
    if !cwd.is_empty() && std::fs::read_dir(cwd).is_ok() {
        cwd.to_string()
    } else {
        fallback.to_string()
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gpterm-session-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn session_round_trips_through_json() {
        let dir = scratch("roundtrip");
        let path = dir.join("session.json");
        let session = Session {
            active_tab: 1,
            tabs: vec![
                TabSession {
                    layout: Layout::Pane { cwd: "/".into() },
                },
                TabSession {
                    layout: Layout::Split {
                        vertical: false,
                        ratio: 0.3,
                        active: 1,
                        children: vec![
                            Layout::Pane { cwd: "/tmp".into() },
                            Layout::Pane { cwd: "/usr".into() },
                        ],
                    },
                },
            ],
        };
        session.save_to(&path).unwrap();
        assert_eq!(Session::load_from(&path), Some(session));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn load_rejects_missing_corrupt_and_empty_files() {
        let dir = scratch("corrupt");
        assert_eq!(Session::load_from(&dir.join("missing.json")), None);
        let path = dir.join("broken.json");
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(Session::load_from(&path), None);
        // 空标签列表视为没有现场（下次启动走默认单标签）。
        std::fs::write(&path, r#"{"tabs":[]}"#).unwrap();
        assert_eq!(Session::load_from(&path), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sanitize_folds_empty_and_single_child_splits() {
        let layout = Layout::Split {
            vertical: true,
            ratio: 0.0,
            active: 9,
            children: vec![
                Layout::Split {
                    vertical: false,
                    ratio: 0.5,
                    active: 0,
                    children: Vec::new(),
                },
                Layout::Split {
                    vertical: true,
                    ratio: f32::NAN,
                    active: 0,
                    children: vec![Layout::Pane { cwd: "/".into() }],
                },
            ],
        };
        assert_eq!(layout.sanitize(), Some(Layout::Pane { cwd: "/".into() }));
        let layout = Layout::Split {
            vertical: true,
            ratio: 0.99,
            active: 5,
            children: vec![
                Layout::Pane { cwd: "/".into() },
                Layout::Pane { cwd: "/tmp".into() },
            ],
        };
        let Some(Layout::Split { ratio, active, .. }) = layout.sanitize() else {
            panic!("split with two children should stay a split");
        };
        assert_eq!((ratio, active), (0.95, 1));
    }

    #[test]
    fn active_tab_clamped_after_sanitize() {
        let mut session: Session = serde_json::from_str(
            r#"{"active_tab":7,"tabs":[{"layout":{"kind":"pane","cwd":"/"}}]}"#,
        )
        .unwrap();
        session.sanitize();
        assert_eq!(session.active_tab, 0);
        assert_eq!(session.tabs.len(), 1);
    }

    #[test]
    fn usable_cwd_falls_back_for_missing_directories() {
        assert_eq!(usable_cwd("/", "/tmp"), "/");
        assert_eq!(usable_cwd("", "/tmp"), "/tmp");
        assert_eq!(usable_cwd("/definitely/not/here", "/tmp"), "/tmp");
        // 存在但不是目录（或进不去）时同样退回。
        assert_eq!(usable_cwd("/etc/hostname", "/tmp"), "/tmp");
    }
}
