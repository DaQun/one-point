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
}
