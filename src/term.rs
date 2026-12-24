//! Emulador de terminal: envolve o `alacritty_terminal` com a parte que cada
//! aba precisa (codificação, registro em arquivo, automação de login).

use crate::config::{Charset, ScriptStep};
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::{Config, Osc52, Term};
use alacritty_terminal::vte::ansi::Processor;
use std::io::Write;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

/// Avisos do emulador que a interface precisa tratar.
pub enum TermEvent {
    Title(Option<String>),
    Bell,
    Copy(String),
    /// Resposta a ser enviada ao servidor (ex.: posição do cursor).
    Reply(String),
    ColorRequest(usize, Arc<dyn Fn(alacritty_terminal::vte::ansi::Rgb) -> String + Sync + Send>),
}

/// Fila de avisos, esvaziada logo após cada bloco de dados.
#[derive(Clone, Default)]
pub struct Proxy(Arc<Mutex<Vec<TermEvent>>>);

impl EventListener for Proxy {
    fn send_event(&self, event: Event) {
        let event = match event {
            Event::Title(s) => TermEvent::Title(Some(s)),
            Event::ResetTitle => TermEvent::Title(None),
            Event::Bell => TermEvent::Bell,
            Event::ClipboardStore(_, s) => TermEvent::Copy(s),
            Event::PtyWrite(s) => TermEvent::Reply(s),
            Event::ColorRequest(i, f) => TermEvent::ColorRequest(i, f),
            _ => return,
        };
        self.0.lock().unwrap().push(event);
    }
}

const CP850_HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";

pub fn encode(charset: Charset, text: &str) -> Vec<u8> {
    match charset {
        Charset::Utf8 => text.as_bytes().to_vec(),
        Charset::Windows1252 => text
            .chars()
            .map(|c| {
                let s = c.to_string();
                let (b, _, bad) = encoding_rs::WINDOWS_1252.encode(&s);
                if bad { b'?' } else { b[0] }
            })
            .collect(),
        Charset::Cp850 => text
            .chars()
            .map(|c| {
                if c.is_ascii() {
                    c as u8
                } else {
                    CP850_HIGH.chars().position(|x| x == c).map(|i| 128 + i as u8).unwrap_or(b'?')
                }
            })
            .collect(),
    }
}

fn decode<'a>(charset: Charset, data: &'a [u8]) -> std::borrow::Cow<'a, [u8]> {
    if charset == Charset::Utf8 || data.is_ascii() {
        return data.into();
    }
    let mut out = String::with_capacity(data.len() * 2);
    for &b in data {
        if b < 128 {
            out.push(b as char);
        } else if charset == Charset::Cp850 {
            out.push(CP850_HIGH.chars().nth(b as usize - 128).unwrap_or('?'));
        } else {
            out.push_str(&encoding_rs::WINDOWS_1252.decode_without_bom_handling(&[b]).0);
        }
    }
    out.into_bytes().into()
}

pub struct Emulator {
    pub term: Term<Proxy>,
    events: Proxy,
    parser: Processor,
    charset: Charset,
    log: Option<std::fs::File>,
    script: std::collections::VecDeque<ScriptStep>,
    recent: String,
}

pub fn options(settings: &crate::config::Settings) -> Config {
    use crate::config::CursorKind;
    use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};
    Config {
        scrolling_history: settings.scrollback,
        default_cursor_style: CursorStyle {
            shape: match settings.cursor {
                CursorKind::Block => CursorShape::Block,
                CursorKind::Bar => CursorShape::Beam,
                CursorKind::Underline => CursorShape::Underline,
            },
            blinking: settings.cursor_blink,
        },
        // O servidor pode copiar para a área de transferência, nunca lê-la.
        osc52: Osc52::OnlyCopy,
        ..Config::default()
    }
}

impl Emulator {
    pub fn new(config: Config, size: Size, charset: Charset) -> Self {
        let events = Proxy::default();
        Self {
            term: Term::new(config, &size, events.clone()),
            events,
            parser: Processor::new(),
            charset,
            log: None,
            script: Default::default(),
            recent: String::new(),
        }
    }

    pub fn start_log(&mut self, path: &str) -> std::io::Result<()> {
        self.log = Some(std::fs::OpenOptions::new().create(true).append(true).open(path)?);
        Ok(())
    }
    pub fn stop_log(&mut self) {
        self.log = None;
    }
    pub fn logging(&self) -> bool {
        self.log.is_some()
    }

    pub fn take_events(&mut self) -> Vec<TermEvent> {
        std::mem::take(&mut self.events.0.lock().unwrap())
    }

    pub fn script_done(&self) -> bool {
        self.script.is_empty()
    }

    pub fn set_script(&mut self, steps: Vec<ScriptStep>) {
        self.script = steps.into();
        self.recent.clear();
    }

    /// Processa o que chegou do servidor. Devolve textos que o roteiro de
    /// login manda digitar.
    pub fn feed(&mut self, data: &[u8]) -> Vec<String> {
        let data = decode(self.charset, data);
        if let Some(f) = &mut self.log {
            if f.write_all(&data).is_err() {
                self.log = None;
            }
        }
        self.parser.advance(&mut self.term, &data);
        let mut out = Vec::new();
        if !self.script.is_empty() {
            self.recent.push_str(&String::from_utf8_lossy(&data));
            while let Some(step) = self.script.front() {
                let Some(at) = self.recent.find(&step.expect) else { break };
                self.recent.drain(..at + step.expect.len());
                out.push(self.script.pop_front().map(|s| s.send).unwrap_or_default());
            }
            if self.recent.len() > 4096 {
                let mut cut = self.recent.len() - 2048;
                while !self.recent.is_char_boundary(cut) {
                    cut += 1;
                }
                self.recent.drain(..cut);
            }
        }
        out
    }

    /// Mensagem do próprio programa dentro da tela do terminal.
    pub fn notice(&mut self, text: &str) {
        // Se caiu dentro de um programa de tela cheia (htop, vim), volta ao normal.
        let line = format!("\x1b[?1049l\x1b[?1000;1002;1003;1006;2004;1l\x1b[?25h\r\n\x1b[0m\x1b[2m── {text}\x1b[0m\r\n");
        self.parser.advance(&mut self.term, line.as_bytes());
    }

    /// Todo o conteúdo, incluindo o histórico.
    pub fn all_text(&self) -> String {
        use alacritty_terminal::index::{Column, Point};
        let start = Point::new(self.term.topmost_line(), Column(0));
        let end = Point::new(self.term.bottommost_line(), self.term.last_column());
        self.term.bounds_to_string(start, end).trim_end().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emu(charset: Charset) -> Emulator {
        Emulator::new(Config::default(), Size { cols: 80, rows: 24 }, charset)
    }

    #[test]
    fn charsets_round_trip() {
        assert_eq!(CP850_HIGH.chars().count(), 128);
        for cs in [Charset::Cp850, Charset::Windows1252, Charset::Utf8] {
            let text = "Ação não é só coração";
            let mut e = emu(cs);
            e.feed(&encode(cs, text));
            assert_eq!(e.all_text(), text);
        }
        assert_eq!(encode(Charset::Cp850, "ç"), [0x87]);
    }

    #[test]
    fn login_script_follows_order_across_chunks() {
        let mut e = emu(Charset::Utf8);
        e.set_script(vec![
            ScriptStep { expect: "ogin:".into(), send: "ana".into() },
            ScriptStep { expect: "assword:".into(), send: "x".into() },
        ]);
        assert!(e.feed(b"Password: nada\r\nLog").is_empty());
        assert_eq!(e.feed(b"in: "), ["ana"]);
        assert!(e.feed(b"\r\nPass").is_empty());
        assert_eq!(e.feed(b"word: "), ["x"]);
        assert!(e.feed(b"login: ").is_empty());
    }
}
