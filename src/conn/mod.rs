//! Conexões. Cada aba tem uma tarefa própria, fora da interface: a tela pode
//! estar minimizada ou ocupada que os dados continuam sendo processados.

pub mod plain;
pub mod proxy;
pub mod serial;
pub mod sftp;
pub mod ssh;
mod x11;

use crate::config::{Protocol, Session};
use crate::i18n::{t, tf};
use crate::term::{Emulator, Size, TermEvent};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

pub enum ToConn {
    Data(Vec<u8>),
    Text(String),
    Resize(Size),
    /// Abre o painel de arquivos; o sinal cancela a transferência em curso.
    OpenSftp(Arc<std::sync::atomic::AtomicBool>),
    Sftp(sftp::Cmd),
}

pub enum HostAnswer {
    Save,
    Once,
    Refuse,
}

pub struct Answer {
    pub values: Vec<String>,
    pub save: bool,
}

pub struct HostQuestion {
    pub host: String,
    pub algorithm: String,
    pub fingerprint: String,
    pub changed: bool,
    pub reply: oneshot::Sender<HostAnswer>,
}

pub struct Prompt {
    pub title: String,
    pub text: String,
    /// (rótulo, mostrar o que é digitado)
    pub fields: Vec<(String, bool)>,
    pub can_save: bool,
    pub reply: oneshot::Sender<Option<Answer>>,
}

pub enum FromConn {
    Log(String),
    Connected,
    HostKey(HostQuestion),
    Prompt(Prompt),
    /// Senha que funcionou: fica na memória da aba; `true` = também gravar.
    Password(String, bool),
    /// Usuário digitado na hora de entrar.
    User(String),
    Term(TermEvent),
    Sftp(sftp::Event),
    Closed(Fail),
}

/// Motivo do fim da conexão.
#[derive(Debug, Clone)]
pub struct Fail {
    pub message: String,
    /// `false` quando a sessão terminou normalmente (ex.: `exit`).
    pub error: bool,
}

impl Fail {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), error: true }
    }
    pub fn ended() -> Self {
        Self { message: t("Sessão encerrada", "Session ended").into(), error: false }
    }
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail::new(io_message(&e))
    }
}

pub fn io_message(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        ConnectionRefused => t("O servidor recusou a conexão nessa porta. Confira a porta e se o serviço está ligado.", "The server refused the connection on this port. Check the port and that the service is running.").into(),
        TimedOut => t("O servidor não respondeu a tempo. Confira o endereço, a rede ou a VPN.", "The server did not answer in time. Check the address, network or VPN.").into(),
        ConnectionReset | ConnectionAborted | BrokenPipe | UnexpectedEof => t("A conexão foi interrompida pelo outro lado.", "The connection was cut by the other side.").into(),
        HostUnreachable | NetworkUnreachable => t("Não há rota até o servidor. Confira a rede ou a VPN.", "There is no route to the server. Check the network or VPN.").into(),
        PermissionDenied => tf("Acesso negado: {}", "Access denied: {}", e),
        _ => tf("Erro de comunicação: {}", "Communication error: {}", e),
    }
}

/// Servidores conhecidos, compartilhados entre as abas.
#[derive(Clone)]
pub struct Hosts {
    pub map: Arc<Mutex<BTreeMap<String, String>>>,
    pub store: crate::config::Store,
}

impl Hosts {
    pub fn get(&self, id: &str) -> Option<String> {
        self.map.lock().unwrap().get(id).cloned()
    }
    pub fn put(&self, id: &str, key: &str) {
        let mut map = self.map.lock().unwrap();
        map.insert(id.into(), key.into());
        let _ = self.store.save_hosts(&map);
    }
}

/// Lado da conexão que fala com o terminal e com a interface.
#[derive(Clone)]
pub struct Link {
    pub emu: Arc<Mutex<Emulator>>,
    pub ui: std::sync::mpsc::Sender<FromConn>,
    pub out: mpsc::UnboundedSender<ToConn>,
    pub ctx: egui::Context,
}

impl Link {
    pub fn event(&self, e: FromConn) {
        let _ = self.ui.send(e);
        self.ctx.request_repaint();
    }
    pub fn log(&self, text: impl Into<String>) {
        self.event(FromConn::Log(text.into()));
    }
    /// Aviso que também aparece no terminal, sem encerrar a conexão.
    pub fn warn(&self, text: &str) {
        self.emu.lock().unwrap().notice(text);
        self.log(text);
    }
    pub fn feed(&self, data: &[u8]) {
        let (events, sends) = {
            let mut emu = self.emu.lock().unwrap();
            let sends = emu.feed(data);
            (emu.take_events(), sends)
        };
        for e in events {
            match e {
                TermEvent::Reply(s) => {
                    let _ = self.out.send(ToConn::Data(s.into_bytes()));
                }
                e => self.event(FromConn::Term(e)),
            }
        }
        for s in sends {
            let _ = self.out.send(ToConn::Text(format!("{s}\r")));
        }
        self.ctx.request_repaint();
    }
    pub async fn ask(&self, title: String, text: String, fields: Vec<(String, bool)>, can_save: bool) -> Option<Answer> {
        let (reply, rx) = oneshot::channel();
        self.event(FromConn::Prompt(Prompt { title, text, fields, can_save, reply }));
        rx.await.ok().flatten()
    }
}

#[derive(Clone)]
pub struct Params {
    pub session: Session,
    pub password: Option<String>,
    pub proxy_password: Option<String>,
    pub keepalive: Duration,
    pub line_delay: Duration,
    pub size: Size,
    pub hosts: Hosts,
}

/// Inicia a conexão. Abortar a tarefa devolvida fecha tudo.
pub fn start(rt: &tokio::runtime::Handle, p: Params, link: Link, rx: mpsc::UnboundedReceiver<ToConn>) -> tokio::task::JoinHandle<()> {
    rt.spawn(async move {
        let l = link.clone();
        let end = match p.session.protocol {
            Protocol::Ssh => ssh::run(p, link, rx).await,
            Protocol::Telnet | Protocol::Raw => plain::run(p, link, rx).await,
            Protocol::Serial => serial::run(p, link, rx).await,
        };
        l.event(FromConn::Closed(end.err().unwrap_or_else(Fail::ended)));
    })
}

/// Comando automático e anti-ociosidade, depois de conectado.
pub fn automation(tasks: &mut tokio::task::JoinSet<()>, p: &Params, link: &Link) {
    let s = &p.session;
    if !s.auto_command.trim().is_empty() {
        let (link, text, delay) = (link.clone(), s.auto_command.clone(), p.line_delay);
        tasks.spawn(async move {
            // Espera o roteiro de login terminar antes de mandar comandos.
            for _ in 0..240 {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if link.emu.lock().unwrap().script_done() {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(700)).await;
            send_lines(&link, &text, delay).await;
        });
    }
    if s.anti_idle_secs > 0 && !s.anti_idle.is_empty() {
        let (link, text, secs) = (link.clone(), unescape(&s.anti_idle), s.anti_idle_secs);
        tasks.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(secs as u64)).await;
                let _ = link.out.send(ToConn::Text(text.clone()));
            }
        });
    }
}

pub async fn send_lines(link: &Link, text: &str, delay: Duration) {
    for line in text.trim_end_matches(['\r', '\n']).lines() {
        let _ = link.out.send(ToConn::Text(format!("{line}\r")));
        tokio::time::sleep(delay).await;
    }
}

/// `\n`, `\r`, `\t`, `\e` e `\\`.
pub fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') | Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('e') => out.push('\x1b'),
            Some(c) => out.push(c),
            None => out.push('\\'),
        }
    }
    out
}
