// SPDX-FileCopyrightText: 2026 UnionTech Software Technology Co., Ltd.
// SPDX-License-Identifier: GPL-3.0-or-later

//! 快捷键管理（对齐原版 `src/settings/shortcutmanager.cpp`）。
//!
//! 设置对话框的快捷键行由 KeySequenceEdit 录制，写入 `shortcuts.*` 之前必须
//! 经过这里的校验：单键只允许 F1–F12、小键盘键禁用、内置键占用、与其它设置项
//! 或自定义命令冲突都会拒绝并给出原版文案。

/// 原版 `SHORTCUT_VALUE`（settings.h）：清空快捷键时配置里保存的值。
///
/// 注意它不是真实按键，匹配层必须把它当作“未绑定”。
pub const SHORTCUT_NULL: &str = "shortcut_null";

/// 原版 `ShortcutManager::initShortcuts()` 的内置占用。
///
/// `Shift+Ins`/`Ctrl+Ins` 对应 `MainWindow::QKEYSEQUENCE_PASTE_BUILTIN`/
/// `QKEYSEQUENCE_COPY_BUILTIN`；`Alt+M` 为右键菜单预留。
pub const BUILTIN_SHORTCUTS: [&str; 6] = [
    "F1",
    "Ctrl+C",
    "Ctrl+D",
    "Shift+Ins",
    "Ctrl+Ins",
    "Alt+M",
];

/// 原版 `SHORTCUT_CONVERSION_UP/DOWN`（define.h）：Shift 组合下 QKeySequence
/// 显示符号（`Ctrl+Shift+!`），比较时换算成基准字符（`Ctrl+Shift+1`）。
const CONVERSION_UP: &str = "~!@#$%^&*()_+{}:\"|<>?";
const CONVERSION_DOWN: &str = "`1234567890-=[];'\\,./";

/// 原版 `Service::showShortcutConflictMsgbox` 的显示替换：提示框里把 Shift
/// 符号换成数字、`Return` 换成 `Enter`（与界面上的键标签一致）。
const MESSAGE_REPLACEMENTS: [(&str, &str); 10] = [
    ("Ctrl+Shift+!", "Ctrl+Shift+1"),
    ("Ctrl+Shift+@", "Ctrl+Shift+2"),
    ("Ctrl+Shift+#", "Ctrl+Shift+3"),
    ("Ctrl+Shift+$", "Ctrl+Shift+4"),
    ("Ctrl+Shift+%", "Ctrl+Shift+5"),
    ("Ctrl+Shift+^", "Ctrl+Shift+6"),
    ("Ctrl+Shift+&", "Ctrl+Shift+7"),
    ("Ctrl+Shift+*", "Ctrl+Shift+8"),
    ("Ctrl+Shift+(", "Ctrl+Shift+9"),
    ("Return", "Enter"),
];

/// 原版 `Utils::converDownToUp`：带 Shift 的组合把基准字符换成上档符号，
/// 用于自定义命令列表的第二行（`Ctrl+Shift+1` → `Ctrl+Shift+!`）。
///
/// 原版对整串做 `QString::replace`（不限于末字符），这里保持一致。
pub fn display_shortcut(spec: &str) -> String {
    if !spec.contains("Shift") && !spec.contains("shift") {
        return spec.to_string();
    }
    let mut out = spec.to_string();
    for (down, up) in CONVERSION_DOWN.chars().zip(CONVERSION_UP.chars()) {
        out = out.replace(down, &up.to_string());
    }
    out
}

/// 设置表里的 DSettings 键（`shortcuts.terminal.copy`）→ 配置段键
/// （`terminal/copy`，`Settings::shortcuts` 的存储格式）。
pub fn config_name(dsettings_key: &str) -> String {
    dsettings_key
        .strip_prefix("shortcuts.")
        .unwrap_or(dsettings_key)
        .replace('.', "/")
}

/// 原版 `SHORTCUT_VALUE` / 空串都表示“未绑定”。
pub fn is_disabled(spec: &str) -> bool {
    let spec = spec.trim();
    spec.is_empty() || spec == SHORTCUT_NULL
}

/// 单键（无 `+`）只允许 F1–F12；原版正则 `^F[0-9]{1,2}$` 实际放行 F0–F99，
/// 这里保持一致（真实按键不会超过 F12）。
fn is_function_key(key: &str) -> bool {
    let key = key.trim();
    let Some(rest) = key
        .strip_prefix('F')
        .or_else(|| key.strip_prefix('f'))
    else {
        return false;
    };
    !rest.is_empty() && rest.len() <= 2 && rest.chars().all(|c| c.is_ascii_digit())
}

/// 解析一个键序列（`Ctrl+Shift+T`）为可比较的成分。
///
/// 修饰符按 Ctrl/Shift/Alt/Meta 解析；`Meta`/`Super` 都指 Super 键。
/// Shift 组合的最后字符若是符号则换算成基准字符（与 `Utils::converUpToDown`
/// 只处理结尾字符的行为一致）。
fn parse_chord(spec: &str) -> Option<KeyChord> {
    let spec = spec.trim();
    if is_disabled(spec) {
        return None;
    }
    let mut parts: Vec<&str> = spec
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    // `Ctrl++`（加号键）：split 把末尾的 '+' 当成空段，这里补回键本身。
    if spec.ends_with("++") {
        parts.push("+");
    }
    let mut chord = KeyChord {
        control: false,
        shift: false,
        alt: false,
        meta: false,
        key: String::new(),
    };
    let mut index = 0;
    for part in &parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => chord.control = true,
            "shift" => chord.shift = true,
            "alt" => chord.alt = true,
            "meta" | "super" | "win" => chord.meta = true,
            _ => break,
        }
        index += 1;
    }
    let key = parts.get(index..)?.join("+");
    if key.is_empty() {
        return None;
    }
    chord.key = canonical_key_name(&key, chord.shift);
    Some(chord)
}

/// 冲突比较用的键名：小写 + Shift 符号换算 + Qt/GPUI 键名别名。
fn canonical_key_name(key: &str, shift: bool) -> String {
    let mut key = key.trim().to_ascii_lowercase();
    if shift {
        if let Some(base) = shift_symbol_base(&key) {
            key = base.to_string();
        }
    }
    match key.as_str() {
        "insert" | "ins" => "ins",
        "delete" | "del" => "del",
        "pageup" | "pgup" => "pageup",
        "pagedown" | "pgdown" => "pagedown",
        "escape" | "esc" => "esc",
        "return" | "enter" => "enter",
        "plus" | "add" => "+",
        other => other,
    }
    .to_string()
}

/// 单字符键的 Shift 符号 → 基准字符（`!`→`1`，`?`→`/`）。
pub fn shift_symbol_base(key: &str) -> Option<char> {
    let mut chars = key.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let index = CONVERSION_UP.chars().position(|up| up == ch)?;
    CONVERSION_DOWN.chars().nth(index)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct KeyChord {
    control: bool,
    shift: bool,
    alt: bool,
    meta: bool,
    key: String,
}

/// 快捷键被拒绝的原因（对应原版 `checkShortcutValid` 的各个返回分支）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutProblem {
    /// 单键且不是 F1–F12。
    SingleKey,
    /// 小键盘键（`Num*`）。
    Numpad,
    /// 原版内置占用。
    Builtin,
    /// 与设置里其它快捷键重复。
    SettingsConflict,
    /// 与自定义命令快捷键重复。
    CustomConflict,
}

impl ShortcutProblem {
    /// 原版两种文案：无效 / 已被占用（后者用“快捷键%1已被占用”）。
    fn is_in_use(self) -> bool {
        !matches!(self, Self::SingleKey | Self::Numpad)
    }
}

/// 校验快捷键能否用于设置项 `name`。
///
/// `settings_shortcuts` 是所有 `shortcuts.*` 的（键, 值）对（含自身，按名字
/// 跳过）；`custom_shortcuts` 是 `command-config.conf` 里的（命令名, 快捷键）
/// 对（原版 `isShortcutConflictInCustom` 按名字跳过正在编辑的命令）。
pub fn check_shortcut<'a, I>(
    name: &str,
    key: &str,
    settings_shortcuts: I,
    custom_shortcuts: &[(&str, &str)],
) -> Result<(), ShortcutProblem>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    // 单键（原版 Key.count("+") == 0）。
    if !key.contains('+') && !is_function_key(key) {
        return Err(ShortcutProblem::SingleKey);
    }
    // 小键盘单键/组合都不允许（原版 `^Num+.*` 的 contains 判断）。
    if key.contains("Num") {
        return Err(ShortcutProblem::Numpad);
    }
    // 内置快捷键按原样精确比较（不做大小写/别名归一）。
    if BUILTIN_SHORTCUTS.contains(&key.trim()) {
        return Err(ShortcutProblem::Builtin);
    }
    let Some(chord) = parse_chord(key) else {
        return Err(ShortcutProblem::SingleKey);
    };
    for (other_name, other_value) in settings_shortcuts {
        if other_name == name {
            continue;
        }
        if parse_chord(other_value).as_ref() == Some(&chord) {
            return Err(ShortcutProblem::SettingsConflict);
        }
    }
    for (other_name, other_value) in custom_shortcuts {
        if *other_name == name {
            continue;
        }
        if parse_chord(other_value).as_ref() == Some(&chord) {
            return Err(ShortcutProblem::CustomConflict);
        }
    }
    Ok(())
}

/// 冲突提示文案的三段：前缀 + 高亮的按键 + 后缀。
///
/// 原版是 `The shortcut %1 is invalid, ` / `The shortcut %1 was already in
/// use, ` 后面拼 `please set another one.`（zh_CN：`%1为无效快捷键，` /
/// `快捷键%1已被占用，` + `请重新设置`），按键部分用红色显示。
pub fn conflict_message_parts(problem: ShortcutProblem, key: &str) -> (&'static str, String, &'static str) {
    let key = message_display_key(key);
    let prefix = if !problem.is_in_use() && crate::i18n::is_english() {
        "The shortcut "
    } else {
        ""
    };
    if problem.is_in_use() {
        (
            if crate::i18n::is_english() {
                "The shortcut "
            } else {
                "快捷键"
            },
            key,
            crate::t!("已被占用，请重新设置"),
        )
    } else {
        (prefix, key, crate::t!("为无效快捷键，请重新设置"))
    }
}

/// 提示框里的按键显示：Shift 符号换数字、`Return` 换 `Enter`
/// （原版 `Service::showShortcutConflictMsgbox` 的 `m_mapReplaceText`）。
pub fn message_display_key(key: &str) -> String {
    let mut text = key.to_string();
    for (from, to) in MESSAGE_REPLACEMENTS {
        text = text.replace(from, to);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::defaults;

    /// 校验一个快捷键在“其它设置项为空”的情况下是否通过。
    fn check_alone(key: &str) -> Result<(), ShortcutProblem> {
        check_shortcut("terminal/copy", key, Vec::new(), &[])
    }

    fn check_against(
        key: &str,
        settings: &[(&str, &str)],
        custom: &[(&str, &str)],
    ) -> Result<(), ShortcutProblem> {
        check_shortcut("terminal/copy", key, settings.iter().copied(), custom)
    }

    #[test]
    fn shortcut_manager_accepts_default_shortcuts() {
        for (name, value) in defaults::SHORTCUTS {
            let others = defaults::SHORTCUTS
                .iter()
                .filter(|(other, _)| other != name);
            assert_eq!(
                check_shortcut(name, value, others.copied(), &[]),
                Ok(()),
                "默认快捷键 {name} = {value} 不应被拒绝"
            );
        }
        for n in 1..=9 {
            assert_eq!(
                check_alone(&format!("Ctrl+Shift+{n}")),
                Ok(()),
                "标签切换快捷键 Ctrl+Shift+{n} 应通过"
            );
        }
    }

    #[test]
    fn shortcut_manager_rejects_single_keys_except_function_keys() {
        assert_eq!(check_alone("A"), Err(ShortcutProblem::SingleKey));
        assert_eq!(check_alone("1"), Err(ShortcutProblem::SingleKey));
        assert_eq!(check_alone("Esc"), Err(ShortcutProblem::SingleKey));
        assert_eq!(check_alone("Backspace"), Err(ShortcutProblem::SingleKey));
        for key in ["F1", "F5", "F12", "F99"] {
            // F1 随后还会被内置占用拦截，这里只确认单键规则放行。
            assert_ne!(
                check_alone(key),
                Err(ShortcutProblem::SingleKey),
                "{key} 是单键 F 键，应放行单键规则"
            );
        }
        assert_eq!(check_alone("F123"), Err(ShortcutProblem::SingleKey));
    }

    #[test]
    fn shortcut_manager_rejects_numpad_keys() {
        assert_eq!(check_alone("Ctrl+Num1"), Err(ShortcutProblem::Numpad));
        assert_eq!(check_alone("Num+2"), Err(ShortcutProblem::Numpad));
    }

    #[test]
    fn shortcut_manager_rejects_builtin_shortcuts() {
        for key in ["F1", "Ctrl+C", "Ctrl+D", "Shift+Ins", "Ctrl+Ins", "Alt+M"] {
            assert_eq!(
                check_alone(key),
                Err(ShortcutProblem::Builtin),
                "{key} 是内置快捷键"
            );
        }
    }

    #[test]
    fn shortcut_manager_detects_settings_conflict() {
        let settings = [("tab/new_tab", "Ctrl+Shift+T")];
        assert_eq!(
            check_against("Ctrl+Shift+T", &settings, &[]),
            Err(ShortcutProblem::SettingsConflict)
        );
        // 自己那一项不算冲突（原版 Name != tmpKey）。
        assert_eq!(
            check_shortcut("tab/new_tab", "Ctrl+Shift+T", settings.iter().copied(), &[]),
            Ok(())
        );
        // 大小写、修饰符顺序不影响比较。
        assert_eq!(
            check_against("shift+ctrl+t", &settings, &[]),
            Err(ShortcutProblem::SettingsConflict)
        );
        // shortcut_null / 空值不参与冲突。
        let disabled = [("tab/new_tab", SHORTCUT_NULL), ("tab/close_tab", "")];
        assert_eq!(check_against("Ctrl+Shift+T", &disabled, &[]), Ok(()));
    }

    #[test]
    fn shortcut_manager_shift_symbol_equals_base_key() {
        let settings = [("advanced/display_shortcuts", "Ctrl+Shift+1")];
        assert_eq!(
            check_against("Ctrl+Shift+!", &settings, &[]),
            Err(ShortcutProblem::SettingsConflict)
        );
        // 默认的 Ctrl+Shift+? 与 Ctrl+Shift+/ 视为同一键。
        let settings = [("advanced/display_shortcuts", "Ctrl+Shift+?")];
        assert_eq!(
            check_against("Ctrl+Shift+/", &settings, &[]),
            Err(ShortcutProblem::SettingsConflict)
        );
    }

    #[test]
    fn shortcut_manager_detects_custom_command_conflict() {
        assert_eq!(
            check_against("Ctrl+Alt+F", &[], &[("cmd", "Ctrl+Alt+F")]),
            Err(ShortcutProblem::CustomConflict)
        );
        // 自定义命令未绑定快捷键不参与冲突。
        assert_eq!(
            check_against("Ctrl+Alt+F", &[], &[("a", ""), ("b", SHORTCUT_NULL)]),
            Ok(())
        );
        // 正在编辑的命令自身不算冲突（原版 Name != currAction->text()）。
        assert_eq!(
            check_shortcut("cmd", "Ctrl+Alt+F", Vec::new(), &[("cmd", "Ctrl+Alt+F")]),
            Ok(())
        );
    }

    #[test]
    fn shortcut_manager_conflict_message_matches_original_text() {
        let (before, key, after) =
            conflict_message_parts(ShortcutProblem::SettingsConflict, "Ctrl+Shift+!");
        assert_eq!(before, "快捷键");
        // 原版提示框把 Shift+! 换成 Shift+1。
        assert_eq!(key, "Ctrl+Shift+1");
        assert_eq!(after, "已被占用，请重新设置");

        let (before, key, after) = conflict_message_parts(ShortcutProblem::SingleKey, "A");
        assert_eq!((before, key.as_str(), after), ("", "A", "为无效快捷键，请重新设置"));

        assert_eq!(message_display_key("Return"), "Enter");
    }

    #[test]
    fn shortcut_manager_maps_dsettings_keys_to_config_names() {
        assert_eq!(config_name("shortcuts.terminal.copy"), "terminal/copy");
        assert_eq!(
            config_name("shortcuts.tab.horionzal_split"),
            "tab/horionzal_split"
        );
        assert_eq!(config_name("terminal/copy"), "terminal/copy");
        assert!(is_disabled(SHORTCUT_NULL));
        assert!(is_disabled("  "));
        assert!(!is_disabled("Ctrl+Shift+T"));
    }

    #[test]
    fn display_shortcut_matches_conver_down_to_up() {
        // 无 Shift 原样返回（即使含数字）。
        assert_eq!(display_shortcut("Ctrl+1"), "Ctrl+1");
        // 带 Shift 时上档符号替换。
        assert_eq!(display_shortcut("Ctrl+Shift+1"), "Ctrl+Shift+!");
        assert_eq!(display_shortcut("Ctrl+Shift+/"), "Ctrl+Shift+?");
        assert_eq!(display_shortcut("Ctrl+Shift+L"), "Ctrl+Shift+L");
        assert_eq!(display_shortcut(""), "");
    }
}
