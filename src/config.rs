//! Preferências, sessões salvas e chaves de servidores conhecidos.
//!
//! Tudo fica em arquivos JSON. Se existir uma pasta `dados` ao lado do
//! executável, o programa roda em modo portátil; senão usa %APPDATA%\KiTTY-Rust.

use crate::i18n::Lang;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Protocol {
    #[default]
    Ssh,
    Telnet,
    Raw,
    Serial,
}

impl Protocol {
    pub const ALL: [Protocol; 4] = [Protocol::Ssh, Protocol::Telnet, Protocol::Raw, Protocol::Serial];
    pub fn label(self) -> &'static str {
        match self {
            Protocol::Ssh => "SSH",
            Protocol::Telnet => "Telnet",
            Protocol::Raw => "Raw",
            Protocol::Serial => "Serial",
        }
    }
    pub fn default_port(self) -> u16 {
        match self {
            Protocol::Ssh => 22,
            Protocol::Telnet => 23,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Charset {
    #[default]
    Utf8,
    Windows1252,
    Cp850,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ProxyKind {
    #[default]
    None,
    Socks5,
    Http,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TunnelKind {
    Local,
    Remote,
    Dynamic,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Tunnel {
    pub kind: TunnelKind,
    pub listen_port: u16,
    #[serde(default)]
    pub target_host: String,
    #[serde(default)]
    pub target_port: u16,
    /// Aceita conexões de outras máquinas (escuta em 0.0.0.0).
    #[serde(default)]
    pub public: bool,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ScriptStep {
    pub expect: String,
    pub send: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub id: u64,
    pub name: String,
    pub folder: String,
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// Windows: senha cifrada (DPAPI), em base64. Linux: identificador no cofre.
    /// Nunca em texto puro.
    pub password: String,
    pub key_file: String,
    pub use_agent: bool,
    pub legacy_algorithms: bool,
    pub compression: bool,
    /// Programas gráficos do servidor abrem nesta tela (só no Linux).
    pub x11_forwarding: bool,
    pub remote_command: String,
    pub term: String,
    pub charset: Charset,
    pub color: u8,
    pub palette: String,
    pub notes: String,
    pub auto_command: String,
    pub script: Vec<ScriptStep>,
    pub anti_idle: String,
    pub anti_idle_secs: u32,
    pub tunnels: Vec<Tunnel>,
    pub proxy: ProxyKind,
    pub proxy_host: String,
    pub proxy_port: u16,
    pub proxy_user: String,
    pub proxy_password: String,
    pub log_file: String,
    pub local_echo: bool,
    pub baud: u32,
    pub data_bits: u8,
    pub stop_bits: u8,
    pub parity: char,
    pub flow: char,
    pub last_used: u64,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            folder: String::new(),
            protocol: Protocol::Ssh,
            host: String::new(),
            port: 22,
            user: String::new(),
            password: String::new(),
            key_file: String::new(),
            use_agent: true,
            legacy_algorithms: false,
            compression: false,
            x11_forwarding: false,
            remote_command: String::new(),
            term: "xterm-256color".into(),
            charset: Charset::Utf8,
            color: 0,
            palette: String::new(),
            notes: String::new(),
            auto_command: String::new(),
            script: Vec::new(),
            anti_idle: String::new(),
            anti_idle_secs: 0,
            tunnels: Vec::new(),
            proxy: ProxyKind::None,
            proxy_host: String::new(),
            proxy_port: 1080,
            proxy_user: String::new(),
            proxy_password: String::new(),
            log_file: String::new(),
            local_echo: false,
            baud: 9600,
            data_bits: 8,
            stop_bits: 1,
            parity: 'N',
            flow: 'N',
            last_used: 0,
        }
    }
}

impl Session {
    pub fn title(&self) -> String {
        if !self.name.trim().is_empty() {
            self.name.trim().to_string()
        } else {
            self.address()
        }
    }

    pub fn address(&self) -> String {
        if self.protocol == Protocol::Serial {
            return format!("{} · {}", self.host, self.baud);
        }
        let mut s = String::new();
        if !self.user.is_empty() {
            s.push_str(&self.user);
            s.push('@');
        }
        s.push_str(&self.host);
        if self.port != self.protocol.default_port() {
            s.push_str(&format!(":{}", self.port));
        }
        s
    }

    /// Entende `usuario@host:porta`, `ssh://...`, `telnet://...` e `[ipv6]:porta`.
    pub fn parse_target(&mut self, text: &str) {
        let mut s = text.trim();
        if let Some(rest) = s.strip_prefix("ssh://") {
            self.protocol = Protocol::Ssh;
            self.port = 22;
            s = rest;
        } else if let Some(rest) = s.strip_prefix("telnet://") {
            self.protocol = Protocol::Telnet;
            self.port = 23;
            s = rest;
        }
        let s = s.trim_end_matches('/');
        let s = match s.rsplit_once('@') {
            Some((user, rest)) => {
                self.user = user.split(':').next().unwrap_or("").to_string();
                rest
            }
            None => s,
        };
        if let Some(rest) = s.strip_prefix('[') {
            if let Some((host, tail)) = rest.split_once(']') {
                self.host = host.to_string();
                if let Some(p) = tail.strip_prefix(':').and_then(|p| p.parse().ok()) {
                    self.port = p;
                }
                return;
            }
        }
        if s.matches(':').count() == 1 {
            if let Some((host, port)) = s.split_once(':') {
                if let Ok(p) = port.parse() {
                    self.host = host.to_string();
                    self.port = p;
                    return;
                }
            }
        }
        self.host = s.to_string();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum CursorKind {
    #[default]
    Block,
    Bar,
    Underline,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum BellKind {
    #[default]
    Visual,
    Sound,
    Off,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct QuickCommand {
    pub name: String,
    pub text: String,
    /// Tecla de atalho Ctrl+Shift+F1..F12 (0 = nenhuma).
    #[serde(default)]
    pub fkey: u8,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lang: Lang,
    pub theme: Theme,
    pub ui_scale: f32,
    pub opacity: f32,
    pub sidebar: bool,
    pub term_font: String,
    pub term_size: f32,
    pub term_line_height: f32,
    pub palette: String,
    pub cursor: CursorKind,
    pub cursor_blink: bool,
    pub scrollback: usize,
    pub bell: BellKind,
    pub copy_on_select: bool,
    pub right_click_paste: bool,
    pub windows_clipboard_keys: bool,
    pub confirm_multiline_paste: bool,
    pub confirm_close: bool,
    pub auto_reconnect: bool,
    pub reconnect_secs: u32,
    pub keepalive_secs: u32,
    pub command_delay_ms: u32,
    pub quick_commands: Vec<QuickCommand>,
    pub download_dir: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: Lang::Pt,
            theme: Theme::Dark,
            ui_scale: 1.0,
            opacity: 1.0,
            sidebar: true,
            term_font: crate::theme::BUNDLED_FONT.into(),
            term_size: 14.5,
            term_line_height: 1.25,
            palette: String::new(),
            cursor: CursorKind::Block,
            cursor_blink: true,
            scrollback: 10_000,
            bell: BellKind::Visual,
            copy_on_select: true,
            right_click_paste: true,
            windows_clipboard_keys: true,
            confirm_multiline_paste: true,
            confirm_close: true,
            auto_reconnect: true,
            reconnect_secs: 5,
            keepalive_secs: 30,
            command_delay_ms: 50,
            quick_commands: Vec::new(),
            download_dir: String::new(),
        }
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Clone)]
pub struct Store {
    pub dir: PathBuf,
    pub portable: bool,
}

impl Store {
    pub fn open() -> Self {
        if let Some(dir) = std::env::var_os("KITTY_DATA") {
            return Self { dir: dir.into(), portable: true };
        }
        let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("dados")));
        if let Some(dir) = beside.filter(|d| d.is_dir()) {
            return Self { dir, portable: true };
        }
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        Self { dir: base.join("KiTTY-Rust"), portable: false }
    }

    /// Lê um arquivo; se estiver corrompido, guarda uma cópia antes de seguir
    /// com os valores padrão, para nunca apagar as sessões de ninguém.
    fn load<T: Default + for<'a> Deserialize<'a>>(&self, file: &str) -> T {
        let path = self.dir.join(file);
        let Ok(text) = std::fs::read_to_string(&path) else { return T::default() };
        match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => {
                let _ = std::fs::copy(&path, self.dir.join(format!("{file}.corrompido-{}", now())));
                T::default()
            }
        }
    }

    fn save<T: Serialize>(&self, file: &str, value: &T) -> Result<(), String> {
        let run = || -> std::io::Result<()> {
            std::fs::create_dir_all(&self.dir)?;
            let tmp = self.dir.join(format!("{file}.tmp"));
            std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
            std::fs::rename(&tmp, self.dir.join(file))
        };
        run().map_err(|e| e.to_string())
    }

    pub fn load_settings(&self) -> Settings {
        self.load("configuracoes.json")
    }
    pub fn save_settings(&self, s: &Settings) -> Result<(), String> {
        self.save("configuracoes.json", s)
    }
    pub fn load_sessions(&self) -> Vec<Session> {
        self.load("sessoes.json")
    }
    pub fn save_sessions(&self, s: &[Session]) -> Result<(), String> {
        self.save("sessoes.json", &s)
    }
    pub fn load_hosts(&self) -> BTreeMap<String, String> {
        self.load("servidores-conhecidos.json")
    }
    pub fn save_hosts(&self, h: &BTreeMap<String, String>) -> Result<(), String> {
        self.save("servidores-conhecidos.json", h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> (Protocol, String, String, u16) {
        let mut s = Session::default();
        s.parse_target(text);
        (s.protocol, s.user, s.host, s.port)
    }

    #[test]
    fn targets() {
        assert_eq!(parse("root@10.0.0.1:2222"), (Protocol::Ssh, "root".into(), "10.0.0.1".into(), 2222));
        assert_eq!(parse("servidor"), (Protocol::Ssh, "".into(), "servidor".into(), 22));
        assert_eq!(parse("telnet://sw1/"), (Protocol::Telnet, "".into(), "sw1".into(), 23));
        assert_eq!(parse("ssh://ana@[fe80::1]:22022"), (Protocol::Ssh, "ana".into(), "fe80::1".into(), 22022));
        assert_eq!(parse("2001:db8::5").2, "2001:db8::5");
    }

    #[test]
    fn corrupt_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("kitty-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sessoes.json"), "{lixo").unwrap();
        let store = Store { dir: dir.clone(), portable: true };
        assert!(store.load_sessions().is_empty());
        let kept = std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("corrompido"));
        assert!(kept);
        let _ = std::fs::remove_dir_all(dir);
    }
}
