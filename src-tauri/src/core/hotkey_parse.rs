//! Parse human-readable hotkey strings like `Ctrl+Space` into
//! `(Modifiers, Code)` for registration with the global-shortcut plugin.

use tauri_plugin_global_shortcut::{Code, Modifiers};

/// Parse a hotkey string such as `Ctrl+Space`, `Ctrl+A`, or `Alt+Space`.
///
/// Parts are joined by `+` (case-insensitive). The last token is the key;
/// earlier tokens are modifiers (`Ctrl`/`Control`, `Alt`, `Shift`, `Super`/`Win`/`Meta`).
pub fn parse_hotkey(s: &str) -> Result<(Modifiers, Code), String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("热键不能为空".into());
    }

    let parts: Vec<&str> = s
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();

    if parts.is_empty() {
        return Err("热键不能为空".into());
    }

    let (key_token, mod_tokens) = parts.split_last().unwrap();
    let mut mods = Modifiers::empty();
    for token in mod_tokens {
        mods |= parse_modifier(token)?;
    }

    let code = parse_code(key_token)?;
    Ok((mods, code))
}

fn parse_modifier(token: &str) -> Result<Modifiers, String> {
    match token.to_ascii_lowercase().as_str() {
        "ctrl" | "control" | "controlleft" | "controlright" => Ok(Modifiers::CONTROL),
        "alt" | "option" | "altleft" | "altright" => Ok(Modifiers::ALT),
        "shift" | "shiftleft" | "shiftright" => Ok(Modifiers::SHIFT),
        "super" | "meta" | "win" | "windows" | "cmd" | "command" => Ok(Modifiers::SUPER),
        other => Err(format!("未知修饰键: {other}")),
    }
}

fn parse_code(token: &str) -> Result<Code, String> {
    let t = token.trim();
    let lower = t.to_ascii_lowercase();

    // Single letter A–Z
    if t.len() == 1 {
        let c = t.chars().next().unwrap();
        if c.is_ascii_alphabetic() {
            return letter_code(c.to_ascii_uppercase());
        }
        if c.is_ascii_digit() {
            return digit_code(c);
        }
        return match c {
            '-' => Ok(Code::Minus),
            '=' => Ok(Code::Equal),
            ',' => Ok(Code::Comma),
            '.' => Ok(Code::Period),
            '/' => Ok(Code::Slash),
            ';' => Ok(Code::Semicolon),
            '\'' => Ok(Code::Quote),
            '[' => Ok(Code::BracketLeft),
            ']' => Ok(Code::BracketRight),
            '\\' => Ok(Code::Backslash),
            '`' => Ok(Code::Backquote),
            _ => Err(format!("未知按键: {t}")),
        };
    }

    match lower.as_str() {
        "space" => Ok(Code::Space),
        "tab" => Ok(Code::Tab),
        "enter" | "return" => Ok(Code::Enter),
        "escape" | "esc" => Ok(Code::Escape),
        "backspace" => Ok(Code::Backspace),
        "delete" | "del" => Ok(Code::Delete),
        "insert" | "ins" => Ok(Code::Insert),
        "home" => Ok(Code::Home),
        "end" => Ok(Code::End),
        "pageup" | "pgup" => Ok(Code::PageUp),
        "pagedown" | "pgdn" => Ok(Code::PageDown),
        "up" | "arrowup" => Ok(Code::ArrowUp),
        "down" | "arrowdown" => Ok(Code::ArrowDown),
        "left" | "arrowleft" => Ok(Code::ArrowLeft),
        "right" | "arrowright" => Ok(Code::ArrowRight),
        "minus" | "-" => Ok(Code::Minus),
        "equal" | "equals" | "=" => Ok(Code::Equal),
        "f1" => Ok(Code::F1),
        "f2" => Ok(Code::F2),
        "f3" => Ok(Code::F3),
        "f4" => Ok(Code::F4),
        "f5" => Ok(Code::F5),
        "f6" => Ok(Code::F6),
        "f7" => Ok(Code::F7),
        "f8" => Ok(Code::F8),
        "f9" => Ok(Code::F9),
        "f10" => Ok(Code::F10),
        "f11" => Ok(Code::F11),
        "f12" => Ok(Code::F12),
        // Digit words
        "0" | "digit0" => Ok(Code::Digit0),
        "1" | "digit1" => Ok(Code::Digit1),
        "2" | "digit2" => Ok(Code::Digit2),
        "3" | "digit3" => Ok(Code::Digit3),
        "4" | "digit4" => Ok(Code::Digit4),
        "5" | "digit5" => Ok(Code::Digit5),
        "6" | "digit6" => Ok(Code::Digit6),
        "7" | "digit7" => Ok(Code::Digit7),
        "8" | "digit8" => Ok(Code::Digit8),
        "9" | "digit9" => Ok(Code::Digit9),
        _ => {
            // KeyA..KeyZ spelled out
            if lower.starts_with("key") && lower.len() == 4 {
                let c = lower.chars().nth(3).unwrap();
                if c.is_ascii_alphabetic() {
                    return letter_code(c.to_ascii_uppercase());
                }
            }
            Err(format!("未知按键: {t}"))
        }
    }
}

fn letter_code(c: char) -> Result<Code, String> {
    Ok(match c {
        'A' => Code::KeyA,
        'B' => Code::KeyB,
        'C' => Code::KeyC,
        'D' => Code::KeyD,
        'E' => Code::KeyE,
        'F' => Code::KeyF,
        'G' => Code::KeyG,
        'H' => Code::KeyH,
        'I' => Code::KeyI,
        'J' => Code::KeyJ,
        'K' => Code::KeyK,
        'L' => Code::KeyL,
        'M' => Code::KeyM,
        'N' => Code::KeyN,
        'O' => Code::KeyO,
        'P' => Code::KeyP,
        'Q' => Code::KeyQ,
        'R' => Code::KeyR,
        'S' => Code::KeyS,
        'T' => Code::KeyT,
        'U' => Code::KeyU,
        'V' => Code::KeyV,
        'W' => Code::KeyW,
        'X' => Code::KeyX,
        'Y' => Code::KeyY,
        'Z' => Code::KeyZ,
        _ => return Err(format!("未知按键: {c}")),
    })
}

fn digit_code(c: char) -> Result<Code, String> {
    Ok(match c {
        '0' => Code::Digit0,
        '1' => Code::Digit1,
        '2' => Code::Digit2,
        '3' => Code::Digit3,
        '4' => Code::Digit4,
        '5' => Code::Digit5,
        '6' => Code::Digit6,
        '7' => Code::Digit7,
        '8' => Code::Digit8,
        '9' => Code::Digit9,
        _ => return Err(format!("未知按键: {c}")),
    })
}

/// Build a full combo string from modifier + key (e.g. `Ctrl` + `G` → `Ctrl+G`).
pub fn combo_string(modifier: &str, key: &str) -> String {
    format!("{}+{}", modifier.trim(), key.trim())
}

/// Ctrl / Alt / Win, ignoring Shift (Ctrl+Shift+C is still a system combo).
fn primary_mods(mods: Modifiers) -> (bool, bool, bool) {
    (mods.ctrl(), mods.alt(), mods.contains(Modifiers::SUPER))
}

/// Direct-binding combos that must not be registered globally.
///
/// Default modifier is Ctrl: binding `C` would otherwise steal Copy, `V` Paste,
/// `A` Select-all, `Z` Undo — which users experience as "keys stopped working".
pub fn is_reserved_direct_combo(mods: Modifiers, code: Code) -> bool {
    let (ctrl, alt, win) = primary_mods(mods);
    if ctrl && !alt && !win {
        return matches!(
            code,
            Code::KeyA
                | Code::KeyC
                | Code::KeyV
                | Code::KeyX
                | Code::KeyZ
                | Code::KeyY
                | Code::KeyS
                | Code::KeyF
                | Code::KeyW
                | Code::KeyT
                | Code::KeyN
                | Code::KeyO
                | Code::KeyP
                | Code::KeyR
                | Code::KeyL
                | Code::KeyD
                | Code::KeyH
        );
    }
    if win && !ctrl && !alt {
        return matches!(
            code,
            Code::KeyA
                | Code::KeyC
                | Code::KeyD
                | Code::KeyE
                | Code::KeyF
                | Code::KeyG
                | Code::KeyH
                | Code::KeyI
                | Code::KeyK
                | Code::KeyL
                | Code::KeyM
                | Code::KeyN
                | Code::KeyP
                | Code::KeyR
                | Code::KeyS
                | Code::KeyU
                | Code::KeyV
                | Code::KeyW
                | Code::KeyX
                | Code::Space
                | Code::Tab
                | Code::Digit1
                | Code::Digit2
                | Code::Digit3
                | Code::Digit4
                | Code::Digit5
                | Code::Digit6
                | Code::Digit7
                | Code::Digit8
                | Code::Digit9
        );
    }
    if alt && !ctrl && !win {
        return matches!(code, Code::F4 | Code::Tab | Code::Escape | Code::Enter);
    }
    false
}

/// Summon combos that would break the OS (copy/paste, lock screen, close window).
///
/// `Alt+Space` / `Ctrl+Space` are allowed — they are the intended launcher keys
/// (window menu / IME conflicts are documented, not keyboard-freeze bugs).
pub fn is_reserved_summon_combo(mods: Modifiers, code: Code) -> bool {
    let (ctrl, alt, win) = primary_mods(mods);
    if ctrl && !alt && !win {
        return matches!(
            code,
            Code::KeyA | Code::KeyC | Code::KeyV | Code::KeyX | Code::KeyZ | Code::KeyY
        );
    }
    if win && !ctrl && !alt {
        return matches!(code, Code::KeyL | Code::KeyD);
    }
    if alt && !ctrl && !win {
        return matches!(code, Code::F4 | Code::Tab);
    }
    false
}

/// Parse `combo` and test it as a direct-binding reservation.
pub fn combo_is_reserved_direct(combo: &str) -> bool {
    parse_hotkey(combo)
        .map(|(m, c)| is_reserved_direct_combo(m, c))
        .unwrap_or(false)
}

/// Parse `combo` and test it as a summon reservation.
pub fn combo_is_reserved_summon(combo: &str) -> bool {
    parse_hotkey(combo)
        .map(|(m, c)| is_reserved_summon_combo(m, c))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ctrl_space() {
        let (m, c) = parse_hotkey("Ctrl+Space").unwrap();
        assert!(m.ctrl());
        assert_eq!(c, Code::Space);
    }

    #[test]
    fn parse_rejects_empty() {
        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("   ").is_err());
    }

    #[test]
    fn parse_ctrl_a() {
        let (m, c) = parse_hotkey("Ctrl+A").unwrap();
        assert!(m.ctrl());
        assert_eq!(c, Code::KeyA);
    }

    #[test]
    fn parse_alt_space() {
        let (m, c) = parse_hotkey("Alt+Space").unwrap();
        assert!(m.alt());
        assert!(!m.ctrl());
        assert_eq!(c, Code::Space);
    }

    #[test]
    fn parse_case_insensitive() {
        let (m, c) = parse_hotkey("ctrl+space").unwrap();
        assert!(m.ctrl());
        assert_eq!(c, Code::Space);
    }

    #[test]
    fn parse_digit_and_symbol_keys() {
        assert_eq!(parse_hotkey("Ctrl+1").unwrap().1, Code::Digit1);
        assert_eq!(parse_hotkey("Ctrl+-").unwrap().1, Code::Minus);
        assert_eq!(parse_hotkey("Ctrl+=").unwrap().1, Code::Equal);
    }

    #[test]
    fn reserved_direct_steals_copy_paste_undo() {
        assert!(combo_is_reserved_direct("Ctrl+C"));
        assert!(combo_is_reserved_direct("Ctrl+V"));
        assert!(combo_is_reserved_direct("Ctrl+X"));
        assert!(combo_is_reserved_direct("Ctrl+A"));
        assert!(combo_is_reserved_direct("Ctrl+Z"));
        assert!(combo_is_reserved_direct("ctrl+shift+c"));
    }

    #[test]
    fn reserved_direct_allows_uncommon_ctrl_letters() {
        assert!(!combo_is_reserved_direct("Ctrl+G"));
        assert!(!combo_is_reserved_direct("Ctrl+B"));
        assert!(!combo_is_reserved_direct("Ctrl+K"));
        assert!(!combo_is_reserved_direct("Ctrl+M"));
        assert!(!combo_is_reserved_direct("Ctrl+1"));
    }

    #[test]
    fn reserved_direct_allows_ctrl_alt_combos() {
        // Two modifiers are a reasonable launcher combo and are not OS defaults.
        assert!(!combo_is_reserved_direct("Ctrl+Alt+C"));
        assert!(!combo_is_reserved_direct("Ctrl+Alt+V"));
    }

    #[test]
    fn reserved_direct_blocks_win_lock_and_alt_f4() {
        assert!(combo_is_reserved_direct("Win+L"));
        assert!(combo_is_reserved_direct("Super+L"));
        assert!(combo_is_reserved_direct("Win+D"));
        assert!(combo_is_reserved_direct("Alt+F4"));
    }

    #[test]
    fn reserved_summon_allows_launcher_defaults() {
        assert!(!combo_is_reserved_summon("Alt+Space"));
        assert!(!combo_is_reserved_summon("Ctrl+Space"));
        assert!(combo_is_reserved_summon("Ctrl+C"));
        assert!(combo_is_reserved_summon("Win+L"));
        assert!(combo_is_reserved_summon("Alt+F4"));
    }
}
