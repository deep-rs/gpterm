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
                let prefix = match n {
                    1..=4 => "\x1bO".to_string(),
                    _ => format!("\x1b[{};", n + 11),
                };
                if n <= 4 {
                    let final_byte = ["P", "Q", "R", "S"][(n - 1) as usize];
                    if mods.control || mods.alt || mods.shift {
                        format!("\x1b[1;{}{}", modifier_param(mods), final_byte).into_bytes()
                    } else {
                        format!("{prefix}{final_byte}").into_bytes()
                    }
                } else {
                    format!("{prefix}{}~", modifier_param(mods)).into_bytes()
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

/// Return true when a configured shortcut string (for example
/// `Ctrl+Shift+C`) describes the keystroke currently being processed.
pub fn matches_shortcut(
    spec: &str,
    key: &str,
    control: bool,
    shift: bool,
    alt: bool,
    meta: bool,
) -> bool {
    let spec = spec.trim();
    if spec.is_empty() {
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
            "alt" | "meta" => want_alt = true,
            "super" | "win" => want_meta = true,
            "" => {}
            other => {
                want_key = other.to_string();
                break;
            }
        }
    }
    let normalized = key.to_ascii_lowercase();
    let key_matches = match want_key.as_str() {
        "?" => normalized == "?" || normalized == "slash" && shift,
        "space" => normalized == " " || normalized == "space",
        "plus" | "add" => normalized == "+" || normalized == "add",
        other => normalized == other,
    };
    control == want_ctrl
        && shift == want_shift
        && alt == want_alt
        && meta == want_meta
        && key_matches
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
}
