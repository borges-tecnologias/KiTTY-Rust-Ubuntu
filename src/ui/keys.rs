//! Tradução do teclado e do mouse para o que o servidor espera receber.

use alacritty_terminal::term::TermMode;
use egui::{Key, Modifiers};

fn modifier_code(m: &Modifiers) -> u8 {
    1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.ctrl as u8
}

pub fn encode_key(key: Key, m: &Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    let code = modifier_code(m);
    let arrow = |ch: char| -> Vec<u8> {
        if code > 1 {
            format!("\x1b[1;{code}{ch}").into_bytes()
        } else if mode.contains(TermMode::APP_CURSOR) {
            format!("\x1bO{ch}").into_bytes()
        } else {
            format!("\x1b[{ch}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if code > 1 { format!("\x1b[{n};{code}~") } else { format!("\x1b[{n}~") }.into_bytes()
    };
    let f14 = |ch: char| -> Vec<u8> {
        if code > 1 { format!("\x1b[1;{code}{ch}") } else { format!("\x1bO{ch}") }.into_bytes()
    };
    let esc = |b: Vec<u8>| if m.alt { [vec![0x1b], b].concat() } else { b };
    Some(match key {
        Key::Enter => esc(vec![b'\r']),
        Key::Tab if m.shift => b"\x1b[Z".to_vec(),
        Key::Tab => vec![b'\t'],
        Key::Escape => esc(vec![0x1b]),
        Key::Backspace => esc(vec![if m.ctrl { 0x08 } else { 0x7f }]),
        Key::ArrowUp => arrow('A'),
        Key::ArrowDown => arrow('B'),
        Key::ArrowRight => arrow('C'),
        Key::ArrowLeft => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => f14('P'),
        Key::F2 => f14('Q'),
        Key::F3 => f14('R'),
        Key::F4 => f14('S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        _ if m.ctrl => {
            let b = match key {
                Key::Space => 0,
                Key::OpenBracket => 0x1b,
                Key::Backslash => 0x1c,
                Key::CloseBracket => 0x1d,
                Key::Minus | Key::Slash => 0x1f,
                k => {
                    let name = k.name();
                    let ch = name.bytes().next()?;
                    if name.len() != 1 || !ch.is_ascii_uppercase() {
                        return None;
                    }
                    ch - b'A' + 1
                }
            };
            esc(vec![b])
        }
        _ => return None,
    })
}

/// Texto digitado. Alt+letra vira ESC+letra; AltGr (que gera `/`, `?`, `@`…
/// em teclados brasileiros) passa direto.
pub fn encode_text(text: &str, m: &Modifiers) -> String {
    if m.alt && !m.ctrl && text.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '_') {
        format!("\x1b{text}")
    } else {
        text.to_string()
    }
}

/// `button`: 0 esquerdo, 1 meio, 2 direito, 3 solto, 64/65 roda; +32 movimento.
pub fn encode_mouse(button: u8, col: usize, line: usize, press: bool, m: &Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    let b = button + 4 * m.shift as u8 + 8 * m.alt as u8 + 16 * m.ctrl as u8;
    if mode.contains(TermMode::SGR_MOUSE) {
        return Some(format!("\x1b[<{b};{};{}{}", col + 1, line + 1, if press { 'M' } else { 'm' }).into_bytes());
    }
    if col > 222 || line > 222 {
        return None;
    }
    let b = if press { b } else { b | 3 };
    Some(vec![0x1b, b'[', b'M', 32 + b, 33 + col as u8, 33 + line as u8])
}

/// Prepara texto colado: quebras viram Enter e controles perigosos saem.
pub fn encode_paste(text: &str, mode: TermMode) -> String {
    let clean: String = text
        .replace("\r\n", "\r")
        .replace('\n', "\r")
        .chars()
        .filter(|&ch| ch == '\r' || ch == '\t' || !ch.is_control())
        .collect();
    if mode.contains(TermMode::BRACKETED_PASTE) {
        format!("\x1b[200~{clean}\x1b[201~")
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        let none = Modifiers::NONE;
        let ctrl = Modifiers::CTRL;
        assert_eq!(encode_key(Key::ArrowUp, &none, TermMode::NONE).unwrap(), b"\x1b[A");
        assert_eq!(encode_key(Key::ArrowUp, &none, TermMode::APP_CURSOR).unwrap(), b"\x1bOA");
        assert_eq!(encode_key(Key::ArrowLeft, &ctrl, TermMode::APP_CURSOR).unwrap(), b"\x1b[1;5D");
        assert_eq!(encode_key(Key::C, &ctrl, TermMode::NONE).unwrap(), [3]);
        assert_eq!(encode_key(Key::Z, &ctrl, TermMode::NONE).unwrap(), [26]);
        assert_eq!(encode_key(Key::A, &none, TermMode::NONE), None);
        assert_eq!(encode_key(Key::F12, &none, TermMode::NONE).unwrap(), b"\x1b[24~");
    }

    #[test]
    fn altgr_is_not_meta() {
        assert_eq!(encode_text("b", &Modifiers::ALT), "\x1bb");
        assert_eq!(encode_text("/", &Modifiers::ALT), "/");
        assert_eq!(encode_text("ã", &Modifiers::NONE), "ã");
    }

    #[test]
    fn paste_cannot_break_out() {
        assert_eq!(encode_paste("a\r\nb\n\x1b[201~rm", TermMode::BRACKETED_PASTE), "\x1b[200~a\rb\r[201~rm\x1b[201~");
    }
}
