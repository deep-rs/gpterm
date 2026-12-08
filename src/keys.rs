// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keyboard to terminal escape-sequence encoding (xterm/ANSI compatible).

#[derive(Clone, Copy, Debug, Default)]
pub struct Modifiers {
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

fn modifier_param(m: Modifiers) -> u8 {
    // xterm modifyOtherKeys convention: 1 + shift(1) + alt(2) + ctrl(4).
    1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control)
}

/// 修饰键本身（按下 Shift/Ctrl/Alt 等不产生字符）。原版 keyPressEvent 会
/// 跳过它们，避免把按键名写进终端，也避免触发“按键滚动”。
pub fn is_modifier_key(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "shift" | "control" | "ctrl" | "alt" | "option" | "meta" | "super" | "platform" | "cmd"
            | "command" | "fn"
    )
}

/// Encode a single key press into the byte sequence understood by the shell.
///
/// `app_cursor` 对应 DECCKM（应用光标键模式）：less/vim 等程序会开启该模式，
/// 此时未加修饰的方向键/Home/End 用 SS3（`ESC O A`）而不是 CSI（`ESC [ A`），
/// 与原版 `Vt102Emulation` 的 `CursorKeysState` 一致。
pub fn encode_with_mode(key: &str, mods: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    // A single printable character (notably a literal space) must not be
    // trimmed away; only named keys such as " Return " need whitespace
    // normalization.
    let key = if key.chars().count() == 1 { key } else { key.trim() };
    if key.is_empty() {
        return None;
    }
    let lower = key.to_ascii_lowercase();
    let mut alt_prefix = mods.alt && !mods.control && !mods.meta;
    let encoded = match lower.as_str() {
        "return" | "enter" | "\r" => {
            if mods.shift {
                b"\x1b[13;2u".to_vec()
            } else {
                b"\r".to_vec()
            }
        }
        "backspace" => vec![0x7f],
        "tab" => {
            if mods.shift {
                b"\x1b[Z".to_vec()
            } else {
                b"\t".to_vec()
            }
        }
        "escape" | "esc" => vec![0x1b],
        "up" | "down" | "left" | "right" | "home" | "end" | "pageup" | "pagedown" => {
            let code = match lower.as_str() {
                "up" => "A",
                "down" => "B",
                "right" => "C",
                "left" => "D",
                "home" => "H",
                "end" => "F",
                "pageup" => "~5~",
                _ => "~6~",
            };
            let m = modifier_param(mods);
            if code.starts_with('~') {
                let n = &code[1..code.len() - 1];
                if m == 1 {
                    format!("\x1b[{n}~").into_bytes()
                } else {
                    format!("\x1b[{n};{m}~").into_bytes()
                }
            } else if m == 1 {
                if app_cursor {
                    format!("\x1bO{code}").into_bytes()
                } else {
                    format!("\x1b[{code}").into_bytes()
                }
            } else {
                format!("\x1b[1;{m}{code}").into_bytes()
            }
        }
        "insert" => {
            let m = modifier_param(mods);
            if m == 1 {
                b"\x1b[2~".to_vec()
            } else {
                format!("\x1b[2;{m}~").into_bytes()
            }
        }
        "delete" | "\u{7f}" => {
            let m = modifier_param(mods);
            if m == 1 {
                b"\x1b[3~".to_vec()
            } else {
                format!("\x1b[3;{m}~").into_bytes()
            }
        }
        _ if lower.starts_with('f') && lower[1..].parse::<u8>().is_ok() => {
            let n: u8 = lower[1..].parse().unwrap();
            if (1..=12).contains(&n) {
                let m = modifier_param(mods);
                if n <= 4 {
                    // F1–F4 是 SS3 P/Q/R/S；带修饰键才用 CSI 1;<m>。
                    let final_byte = ["P", "Q", "R", "S"][(n - 1) as usize];
                    if m == 1 {
                        format!("\x1bO{final_byte}").into_bytes()
                    } else {
                        format!("\x1b[1;{m}{final_byte}").into_bytes()
                    }
                } else {
                    // xterm 的 F5–F12 参数不是连续编号（F5=15、F6=17…F10=21、
                    // F11=23、F12=24），且无修饰键时必须是 `CSI <n> ~`：
                    // 旧实现写 `CSI <n>;1 ~`，ncurses 匹配不到 terminfo，nvtop
                    // 等程序就收不到 F 键。
                    let code = match n {
                        5 => 15,
                        6 => 17,
                        7 => 18,
                        8 => 19,
                        9 => 20,
                        10 => 21,
                        11 => 23,
                        _ => 24,
                    };
                    if m == 1 {
                        format!("\x1b[{code}~").into_bytes()
                    } else {
                        format!("\x1b[{code};{m}~").into_bytes()
                    }
                }
            } else {
                alt_prefix = false;
                key.as_bytes().to_vec()
            }
        }
        _ if key.chars().count() == 1 => {
            let ch = key.chars().next().unwrap();
            if mods.control {
                let byte = ch.to_ascii_lowercase() as u8;
                if byte.is_ascii_alphabetic() {
                    vec![byte & 0x1f]
                } else if byte == b'[' {
                    vec![0x1b]
                } else if byte == b'\\' {
                    vec![0x1c]
                } else if byte == b']' {
                    vec![0x1d]
                } else if byte == b'^' {
                    vec![0x1e]
                } else if byte == b'_' {
                    vec![0x1f]
                } else if byte == b'@' || byte == b' ' {
                    vec![0x00]
                } else {
                    key.as_bytes().to_vec()
                }
            } else {
                key.as_bytes().to_vec()
            }
        }
        _ => {
            alt_prefix = false;
            key.as_bytes().to_vec()
        }
    };
    if alt_prefix && !encoded.first().map_or(false, |b| *b == 0x1b) {
        let mut result = vec![0x1b];
        result.extend_from_slice(&encoded);
        Some(result)
    } else {
        Some(encoded)
    }
}

/// Qt/QKeySequence 的键名 → GPUI `Keystroke::key` 的规范名。
///
/// 配置里存的是 Qt 形态（`Alt+Ins`/`Ctrl+Del`），GPUI 报的是 `insert`/
/// `delete`，不转换的话改键后新绑定不会生效。
fn qt_key_alias(key: &str) -> &str {
    match key {
        "ins" | "insert" => "insert",
        "del" | "delete" => "delete",
        "pgup" | "pageup" => "pageup",
        "pgdown" | "pagedown" => "pagedown",
        "esc" | "escape" => "escape",
        "return" | "enter" => "enter",
        "plus" | "add" => "+",
        other => other,
    }
}

/// GPUI 把符号键报成名字（`slash`/`minus`），统一成字符再比较。
fn gpui_key_alias(key: &str) -> &str {
    match key {
        "slash" => "/",
        "backslash" => "\\",
        "period" => ".",
        "comma" => ",",
        "minus" => "-",
        "equal" => "=",
        "semicolon" => ";",
        "quote" => "'",
        "grave" => "`",
        "bracketleft" => "[",
        "bracketright" => "]",
        "add" | "plus" => "+",
        other => other,
    }
}

fn key_matches(want: &str, actual: &str, shift: bool) -> bool {
    let want = want.to_ascii_lowercase();
    let actual = actual.to_ascii_lowercase();
    // Shift 组合下配置存的是符号（`Ctrl+Shift+!`），实际按键是基准字符。
    let want = if shift {
        crate::shortcuts::shift_symbol_base(&want)
            .map(|base| base.to_string())
            .unwrap_or(want)
    } else {
        want
    };
    qt_key_alias(&want) == gpui_key_alias(&actual)
}

/// Return true when a configured shortcut string (for example
/// `Ctrl+Shift+C`) describes the keystroke currently being processed.
///
/// `shortcut_null`（原版清空快捷键后的占位值）永远不匹配：清空后按键要
/// 继续传给终端，而不是触发旧动作。
pub fn matches_shortcut(
    spec: &str,
    key: &str,
    control: bool,
    shift: bool,
    alt: bool,
    meta: bool,
) -> bool {
    let spec = spec.trim();
    if crate::shortcuts::is_disabled(spec) {
        return false;
    }
    let parts: Vec<String> = spec
        .split('+')
        .map(|part| part.trim().to_ascii_lowercase())
        .collect();
    let mut want_ctrl = false;
    let mut want_shift = false;
    let mut want_alt = false;
    let mut want_meta = false;
    let mut want_key = String::new();
    for part in &parts {
        match part.as_str() {
            "ctrl" | "control" => want_ctrl = true,
            "shift" => want_shift = true,
            "alt" => want_alt = true,
            // QKeySequence 的 Meta 就是 Super 键；GPUI 报 platform。
            "meta" | "super" | "win" => want_meta = true,
            "" => {}
            other => {
                want_key = other.to_string();
                break;
            }
        }
    }
    !want_key.is_empty()
        && control == want_ctrl
        && shift == want_shift
        && alt == want_alt
        && meta == want_meta
        && key_matches(&want_key, key, shift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_and_arrows() {
        assert_eq!(
            encode_with_mode("c", Modifiers { control: true, ..Default::default() }, false),
            Some(vec![3])
        );
        assert_eq!(
            encode_with_mode("Up", Modifiers::default(), false),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_with_mode("Up", Modifiers { control: true, ..Default::default() }, false),
            Some(b"\x1b[1;5A".to_vec())
        );
    }

    #[test]
    fn function_keys_use_xterm_sequences() {
        let plain = Modifiers::default();
        // F1–F4：SS3；无修饰键不能带 `;1`。
        assert_eq!(encode_with_mode("F1", plain, false), Some(b"\x1bOP".to_vec()));
        assert_eq!(encode_with_mode("F4", plain, false), Some(b"\x1bOS".to_vec()));
        // F5–F12：xterm 的参数表是 15,17,18,19,20,21,23,24。
        assert_eq!(encode_with_mode("F5", plain, false), Some(b"\x1b[15~".to_vec()));
        assert_eq!(encode_with_mode("F6", plain, false), Some(b"\x1b[17~".to_vec()));
        assert_eq!(encode_with_mode("F10", plain, false), Some(b"\x1b[21~".to_vec()));
        assert_eq!(encode_with_mode("F11", plain, false), Some(b"\x1b[23~".to_vec()));
        assert_eq!(encode_with_mode("F12", plain, false), Some(b"\x1b[24~".to_vec()));
        // 带修饰键：`CSI <code> ; <m> ~`，F1–F4 为 `CSI 1 ; <m> P`。
        let shift = Modifiers { shift: true, ..Default::default() };
        assert_eq!(
            encode_with_mode("F5", shift, false),
            Some(b"\x1b[15;2~".to_vec())
        );
        assert_eq!(
            encode_with_mode("F1", shift, false),
            Some(b"\x1b[1;2P".to_vec())
        );
    }

    #[test]
    fn application_cursor_keys_use_ss3() {
        // DECCKM 开启时 less/vim 期望 SS3；带修饰键仍用 CSI。
        assert_eq!(
            encode_with_mode("Up", Modifiers::default(), true),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            encode_with_mode("Down", Modifiers::default(), true),
            Some(b"\x1bOB".to_vec())
        );
        assert_eq!(
            encode_with_mode("Home", Modifiers::default(), true),
            Some(b"\x1bOH".to_vec())
        );
        assert_eq!(
            encode_with_mode("Up", Modifiers { control: true, ..Default::default() }, true),
            Some(b"\x1b[1;5A".to_vec())
        );
        // 普通模式不受影响。
        assert_eq!(
            encode_with_mode("Up", Modifiers::default(), false),
            Some(b"\x1b[A".to_vec())
        );
    }

    #[test]
    fn shortcut_manager_matching_covers_qt_key_names() {
        // 原版默认值用 Qt 键名（Alt+Ins / Alt+Del），GPUI 报 insert/delete。
        assert!(matches_shortcut("Alt+Ins", "insert", false, false, true, false));
        assert!(matches_shortcut("Alt+Del", "delete", false, false, true, false));
        assert!(matches_shortcut("Ctrl+Tab", "tab", true, false, false, false));
        // 符号键：配置写 Ctrl+= / Ctrl+-，GPUI 可能报 equal/minus。
        assert!(matches_shortcut("Ctrl+=", "equal", true, false, false, false));
        assert!(matches_shortcut("Ctrl+-", "minus", true, false, false, false));
        assert!(matches_shortcut("Ctrl+Shift+Z", "z", true, true, false, false));
    }

    #[test]
    fn shortcut_manager_matching_normalizes_shift_symbols() {
        // 配置存的是符号（Ctrl+Shift+!），实际按键是数字 + Shift。
        assert!(matches_shortcut("Ctrl+Shift+!", "1", true, true, false, false));
        assert!(matches_shortcut("Ctrl+Shift+1", "1", true, true, false, false));
        // 默认“显示快捷键” Ctrl+Shift+?，GPUI 报 slash。
        assert!(matches_shortcut("Ctrl+Shift+?", "slash", true, true, false, false));
        assert!(!matches_shortcut("Ctrl+Shift+?", "slash", true, false, false, false));
    }

    #[test]
    fn shortcut_manager_matching_ignores_disabled_and_checks_modifiers() {
        assert!(!matches_shortcut("shortcut_null", "c", true, false, false, false));
        assert!(!matches_shortcut("", "c", true, false, false, false));
        // 多一个修饰键不算匹配。
        assert!(matches_shortcut("Ctrl+T", "t", true, false, false, false));
        assert!(!matches_shortcut("Ctrl+T", "t", true, true, false, false));
        // Meta/Super 键对应 GPUI 的 platform 修饰键。
        assert!(matches_shortcut("Meta+T", "t", false, false, false, true));
    }
}
