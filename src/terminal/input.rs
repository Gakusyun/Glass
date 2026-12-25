use gpui_kit::{Keystroke, Modifiers};

/// Translates a key press into the bytes a terminal sends to the running shell.
///
/// Returns `None` for keys the terminal does not forward, such as Windows-key
/// shortcuts. `prefer_character_input` is set by the platform when a layout
/// produced text directly (for example AltGr); `application_cursor` is the
/// terminal's DECCKM mode, which switches arrow keys from CSI to SS3.
pub fn encode_key(
    keystroke: &Keystroke,
    prefer_character_input: bool,
    application_cursor: bool,
) -> Option<Vec<u8>> {
    let modifiers = keystroke.modifiers;
    if modifiers.platform {
        return None;
    }

    let key = keystroke.key.as_str();
    let text = keystroke.key_char.as_deref();

    // AltGr and similar layouts type a character directly; trust that character.
    if prefer_character_input && let Some(text) = text {
        return Some(text.as_bytes().to_vec());
    }

    let modifier = modifier_parameter(modifiers);
    match key {
        "enter" => Some(prefixed(b"\r".to_vec(), modifiers.alt)),
        "backspace" => {
            let byte = if modifiers.control { 0x08 } else { 0x7f };
            Some(prefixed(vec![byte], modifiers.alt))
        }
        "tab" => {
            if modifiers.shift && !modifiers.control && !modifiers.alt {
                Some(b"\x1b[Z".to_vec())
            } else {
                Some(b"\t".to_vec())
            }
        }
        "escape" => Some(b"\x1b".to_vec()),
        "up" => Some(cursor_key('A', modifier, application_cursor)),
        "down" => Some(cursor_key('B', modifier, application_cursor)),
        "right" => Some(cursor_key('C', modifier, application_cursor)),
        "left" => Some(cursor_key('D', modifier, application_cursor)),
        "home" => Some(cursor_key('H', modifier, application_cursor)),
        "end" => Some(cursor_key('F', modifier, application_cursor)),
        "insert" => Some(tilde_key(2, modifier)),
        "delete" => Some(tilde_key(3, modifier)),
        "pageup" => Some(tilde_key(5, modifier)),
        "pagedown" => Some(tilde_key(6, modifier)),
        "f1" => Some(function_key('P', modifier)),
        "f2" => Some(function_key('Q', modifier)),
        "f3" => Some(function_key('R', modifier)),
        "f4" => Some(function_key('S', modifier)),
        "f5" => Some(tilde_key(15, modifier)),
        "f6" => Some(tilde_key(17, modifier)),
        "f7" => Some(tilde_key(18, modifier)),
        "f8" => Some(tilde_key(19, modifier)),
        "f9" => Some(tilde_key(20, modifier)),
        "f10" => Some(tilde_key(21, modifier)),
        "f11" => Some(tilde_key(23, modifier)),
        "f12" => Some(tilde_key(24, modifier)),
        _ => encode_text(key, text, modifiers),
    }
}

/// Encodes pasted text as terminal input: line endings become carriage returns
/// and, when the shell enabled bracketed paste mode, the text is wrapped so the
/// shell does not treat it as typed input.
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    let normalized = text.replace("\r\n", "\n").replace('\n', "\r");
    let mut bytes = Vec::with_capacity(normalized.len() + 12);
    if bracketed {
        bytes.extend_from_slice(b"\x1b[200~");
    }
    bytes.extend_from_slice(normalized.as_bytes());
    if bracketed {
        bytes.extend_from_slice(b"\x1b[201~");
    }
    bytes
}

fn encode_text(key: &str, text: Option<&str>, modifiers: Modifiers) -> Option<Vec<u8>> {
    if modifiers.control {
        let ch = match text {
            Some(text) => single_char(text)?,
            None if key == "space" => ' ',
            None => single_char(key)?,
        };
        return Some(prefixed(vec![control_byte(ch)?], modifiers.alt));
    }
    if let Some(text) = text {
        return Some(prefixed(text.as_bytes().to_vec(), modifiers.alt));
    }
    if let Some(key) = single_char(key)
        && !key.is_control()
    {
        return Some(prefixed(key.to_string().into_bytes(), modifiers.alt));
    }
    None
}

fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

/// The xterm control character for a Ctrl-modified key, such as Ctrl+A → 0x01.
fn control_byte(ch: char) -> Option<u8> {
    match ch {
        'a'..='z' => Some((ch as u8) & 0x1f),
        'A'..='Z' => Some((ch as u8) & 0x1f),
        '@' | '2' | ' ' => Some(0x00),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '7' => Some(0x1f),
        '?' | '/' | '8' => Some(0x7f),
        _ => None,
    }
}

/// xterm's modifier parameter: 1 + Shift + 2·Alt + 4·Ctrl; 0 when unmodified.
fn modifier_parameter(modifiers: Modifiers) -> u8 {
    if !modifiers.modified() {
        return 0;
    }
    1 + u8::from(modifiers.shift) + 2 * u8::from(modifiers.alt) + 4 * u8::from(modifiers.control)
}

fn cursor_key(final_byte: char, modifier: u8, application_cursor: bool) -> Vec<u8> {
    if modifier == 0 {
        if application_cursor {
            format!("\x1bO{final_byte}").into_bytes()
        } else {
            format!("\x1b[{final_byte}").into_bytes()
        }
    } else {
        format!("\x1b[1;{modifier}{final_byte}").into_bytes()
    }
}

fn tilde_key(number: u8, modifier: u8) -> Vec<u8> {
    if modifier == 0 {
        format!("\x1b[{number}~").into_bytes()
    } else {
        format!("\x1b[{number};{modifier}~").into_bytes()
    }
}

fn function_key(final_byte: char, modifier: u8) -> Vec<u8> {
    if modifier == 0 {
        format!("\x1bO{final_byte}").into_bytes()
    } else {
        format!("\x1b[1;{modifier}{final_byte}").into_bytes()
    }
}

fn prefixed(mut bytes: Vec<u8>, alt: bool) -> Vec<u8> {
    if alt {
        bytes.insert(0, 0x1b);
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.to_string(),
            key_char: key_char.map(str::to_string),
        }
    }

    fn encode(keystroke: &Keystroke) -> Option<Vec<u8>> {
        encode_key(keystroke, false, false)
    }

    #[test]
    fn types_printable_characters() {
        assert_eq!(encode(&press("a", Some("a"), Modifiers::none())), Some(b"a".to_vec()));
        assert_eq!(
            encode(&press("a", Some("A"), Modifiers::shift())),
            Some(b"A".to_vec())
        );
        assert_eq!(
            encode(&press("1", Some("!"), Modifiers::none())),
            Some(b"!".to_vec())
        );
        assert_eq!(
            encode(&press("space", Some(" "), Modifiers::none())),
            Some(b" ".to_vec())
        );
        assert_eq!(
            encode(&press("a", Some("中"), Modifiers::none())),
            Some("中".as_bytes().to_vec())
        );
    }

    #[test]
    fn sends_control_characters_for_ctrl_combinations() {
        let ctrl = Modifiers::control();
        assert_eq!(encode(&press("a", None, ctrl)), Some(vec![0x01]));
        assert_eq!(
            encode(&press("c", None, Modifiers { shift: true, ..ctrl })),
            Some(vec![0x03])
        );
        assert_eq!(encode(&press("[", None, ctrl)), Some(vec![0x1b]));
        assert_eq!(encode(&press("space", None, ctrl)), Some(vec![0x00]));
        assert_eq!(encode(&press("?", None, ctrl)), Some(vec![0x7f]));
    }

    #[test]
    fn prefixes_alt_with_escape() {
        let alt = Modifiers::alt();
        assert_eq!(encode(&press("a", Some("a"), alt)), Some(b"\x1ba".to_vec()));
        assert_eq!(encode(&press("enter", None, alt)), Some(b"\x1b\r".to_vec()));
        assert_eq!(
            encode(&press("a", None, Modifiers { control: true, ..alt })),
            Some(vec![0x1b, 0x01])
        );
    }

    #[test]
    fn encodes_editing_and_whitespace_keys() {
        assert_eq!(encode(&press("enter", None, Modifiers::none())), Some(b"\r".to_vec()));
        assert_eq!(encode(&press("backspace", None, Modifiers::none())), Some(vec![0x7f]));
        assert_eq!(
            encode(&press("backspace", None, Modifiers::control())),
            Some(vec![0x08])
        );
        assert_eq!(encode(&press("tab", None, Modifiers::none())), Some(b"\t".to_vec()));
        assert_eq!(
            encode(&press("tab", None, Modifiers::shift())),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(encode(&press("escape", None, Modifiers::none())), Some(b"\x1b".to_vec()));
    }

    #[test]
    fn encodes_arrows_in_normal_and_application_cursor_modes() {
        let up = press("up", None, Modifiers::none());
        assert_eq!(encode(&up), Some(b"\x1b[A".to_vec()));
        assert_eq!(encode_key(&up, false, true), Some(b"\x1bOA".to_vec()));
        assert_eq!(
            encode(&press("up", None, Modifiers::control())),
            Some(b"\x1b[1;5A".to_vec())
        );
        assert_eq!(
            encode(&press("right", None, Modifiers::shift())),
            Some(b"\x1b[1;2C".to_vec())
        );
        assert_eq!(encode(&press("home", None, Modifiers::none())), Some(b"\x1b[H".to_vec()));
        assert_eq!(
            encode_key(&press("end", None, Modifiers::none()), false, true),
            Some(b"\x1bOF".to_vec())
        );
    }

    #[test]
    fn encodes_navigation_and_function_keys() {
        assert_eq!(encode(&press("delete", None, Modifiers::none())), Some(b"\x1b[3~".to_vec()));
        assert_eq!(
            encode(&press("delete", None, Modifiers::control())),
            Some(b"\x1b[3;5~".to_vec())
        );
        assert_eq!(encode(&press("pageup", None, Modifiers::none())), Some(b"\x1b[5~".to_vec()));
        assert_eq!(encode(&press("f1", None, Modifiers::none())), Some(b"\x1bOP".to_vec()));
        assert_eq!(
            encode(&press("f1", None, Modifiers::control())),
            Some(b"\x1b[1;5P".to_vec())
        );
        assert_eq!(encode(&press("f5", None, Modifiers::none())), Some(b"\x1b[15~".to_vec()));
        assert_eq!(encode(&press("f12", None, Modifiers::none())), Some(b"\x1b[24~".to_vec()));
    }

    #[test]
    fn encodes_pasted_text_with_and_without_bracketed_paste() {
        assert_eq!(encode_paste("a\r\nb\nc\rd", false), b"a\rb\rc\rd".to_vec());
        assert_eq!(
            encode_paste("echo hi\r\n", true),
            b"\x1b[200~echo hi\r\x1b[201~".to_vec()
        );
    }

    #[test]
    fn trusts_altgr_character_input_and_ignores_windows_key() {
        let altgr = Modifiers {
            control: true,
            alt: true,
            ..Default::default()
        };
        assert_eq!(
            encode_key(&press("q", Some("@"), altgr), true, false),
            Some(b"@".to_vec())
        );
        assert_eq!(
            encode(&press("a", Some("a"), Modifiers::windows())),
            None
        );
        assert_eq!(encode(&press("menu", None, Modifiers::none())), None);
    }
}
