//! Uma aba: a sessão, o emulador e a conexão em andamento.

use crate::config::{now, Session, Settings};
use crate::conn::{self, sftp, Answer, Fail, FromConn, HostAnswer, HostQuestion, Hosts, Link, Params, Prompt, ToConn};
use crate::i18n::{t, tf};
use crate::term::{options, Emulator, Size, TermEvent};
use crate::ui::terminal::ViewState;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

pub enum State {
    Connecting,
    Online(Instant),
    Ended(Fail),
}

pub struct PromptUi {
    pub ask: Prompt,
    pub values: Vec<String>,
    pub save: bool,
    pub focus: bool,
}

#[derive(Default)]
pub struct Files {
    pub open: bool,
    pub ready: bool,
    pub path: String,
    pub path_edit: String,
    pub entries: Vec<sftp::Entry>,
    pub selected: Option<String>,
    pub progress: Option<(String, u64, u64, bool)>,
    pub queue: usize,
    pub message: Option<(String, bool)>,
    pub cancel: Arc<AtomicBool>,
    pub new_folder: Option<String>,
    pub rename: Option<(String, String)>,
    pub delete: Option<(String, bool)>,
}

pub struct Tab {
    pub id: u64,
    pub session: Session,
    pub emu: Arc<Mutex<Emulator>>,
    pub view: ViewState,
    pub state: State,
    pub title: Option<String>,
    pub logs: Vec<(u64, String)>,
    pub show_log: bool,
    pub prompt: Option<PromptUi>,
    pub host_question: Option<HostQuestion>,
    pub files: Files,
    pub reconnect_at: Option<Instant>,
    pub bell_at: Option<Instant>,
    pub unseen: bool,
    pub size: Size,
    pub password: Option<String>,
    was_online: bool,
    out: Option<UnboundedSender<ToConn>>,
    rx: Option<mpsc::Receiver<FromConn>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

/// Coisas que a aba pede ao programa.
pub enum Request {
    SavePassword(String),
    Copy(String),
    Beep,
}

impl Tab {
    pub fn new(id: u64, session: Session, password: Option<String>, settings: &Settings) -> Self {
        let size = Size { cols: 80, rows: 24 };
        let emu = Emulator::new(options(settings), size, session.charset);
        Self {
            id,
            emu: Arc::new(Mutex::new(emu)),
            session,
            view: ViewState { want_focus: true, ..Default::default() },
            state: State::Connecting,
            title: None,
            logs: Vec::new(),
            show_log: false,
            prompt: None,
            host_question: None,
            files: Files::default(),
            reconnect_at: None,
            bell_at: None,
            unseen: false,
            size,
            password,
            was_online: false,
            out: None,
            rx: None,
            task: None,
        }
    }

    pub fn connect(&mut self, rt: &tokio::runtime::Handle, ctx: &egui::Context, settings: &Settings, hosts: &Hosts) {
        self.stop();
        self.state = State::Connecting;
        self.reconnect_at = None;
        self.was_online = false;
        let open = self.files.open;
        self.files = Files { open, ..Default::default() };
        let s = &self.session;
        {
            let mut emu = self.emu.lock().unwrap();
            // Em Telnet não há login no protocolo: responde às perguntas da tela.
            let mut script = s.script.clone();
            if script.is_empty() && s.protocol == crate::config::Protocol::Telnet && !s.user.is_empty() {
                let step = |e: &str, v: &str| crate::config::ScriptStep { expect: e.into(), send: v.into() };
                script.push(step("ogin:", &s.user));
                if let Some(pw) = &self.password {
                    script.push(step("assword:", pw));
                }
            }
            for step in &mut script {
                step.send = conn::unescape(&step.send);
            }
            emu.set_script(script);
        }
        if !s.log_file.trim().is_empty() && !self.emu.lock().unwrap().logging() {
            let path = expand_log_name(s.log_file.trim(), s);
            if let Err(e) = self.emu.lock().unwrap().start_log(&path) {
                self.logs.push((now(), tf("Registro em arquivo falhou: {}", "Logging to file failed: {}", e)));
            }
        }
        let (ui_tx, ui_rx) = mpsc::channel();
        let (out, rx) = tokio::sync::mpsc::unbounded_channel();
        let link = Link { emu: self.emu.clone(), ui: ui_tx, out: out.clone(), ctx: ctx.clone() };
        let params = Params {
            session: self.session.clone(),
            password: self.password.clone(),
            proxy_password: crate::secret::open(&self.session.proxy_password),
            keepalive: Duration::from_secs(settings.keepalive_secs as u64),
            line_delay: Duration::from_millis(settings.command_delay_ms as u64),
            size: self.size,
            hosts: hosts.clone(),
        };
        self.out = Some(out);
        self.rx = Some(ui_rx);
        self.task = Some(conn::start(rt, params, link, rx));
    }

    pub fn stop(&mut self) {
        if let Some(t) = self.task.take() {
            t.abort();
        }
        self.out = None;
        self.rx = None;
        self.prompt = None;
        self.host_question = None;
    }

    pub fn disconnect(&mut self) {
        self.stop();
        self.reconnect_at = None;
        self.finish(Fail { message: t("Desconectado", "Disconnected").into(), error: false });
    }

    fn finish(&mut self, f: Fail) {
        self.emu.lock().unwrap().notice(&f.message);
        self.logs.push((now(), f.message.clone()));
        self.state = State::Ended(f);
        self.files.progress = None;
        self.files.ready = false;
        self.files.queue = 0;
    }

    pub fn online(&self) -> bool {
        matches!(self.state, State::Online(_))
    }

    pub fn sender(&self) -> Option<UnboundedSender<ToConn>> {
        self.out.clone().filter(|_| self.online())
    }

    /// Nova tentativa automática: continua tentando enquanto a rede não volta.
    pub fn reconnect(&mut self, rt: &tokio::runtime::Handle, ctx: &egui::Context, settings: &Settings, hosts: &Hosts) {
        self.connect(rt, ctx, settings, hosts);
        self.was_online = true;
    }

    pub fn needs_attention(&self) -> bool {
        self.prompt.is_some() || self.host_question.is_some()
    }

    pub fn label(&self) -> String {
        self.session.title()
    }

    pub fn send(&self, m: ToConn) {
        if let Some(o) = &self.out {
            if self.online() || matches!(m, ToConn::Resize(_)) {
                let _ = o.send(m);
            }
        }
    }
    pub fn type_text(&self, s: impl Into<String>) {
        self.send(ToConn::Text(s.into()));
    }

    /// Recebe as novidades da conexão.
    pub fn poll(&mut self, settings: &Settings, active: bool) -> Vec<Request> {
        let mut req = Vec::new();
        let mut events = Vec::new();
        if let Some(rx) = &self.rx {
            events.extend(rx.try_iter().take(2000));
        }
        for e in events {
            match e {
                FromConn::Log(s) => {
                    self.logs.push((now(), s));
                    if self.logs.len() > 500 {
                        self.logs.remove(0);
                    }
                }
                FromConn::Connected => {
                    self.state = State::Online(Instant::now());
                    self.was_online = true;
                    // O tamanho pode ter mudado durante o login.
                    self.send(ToConn::Resize(self.size));
                    if self.files.open {
                        self.open_files();
                    }
                }
                FromConn::HostKey(q) => self.host_question = Some(q),
                FromConn::Prompt(ask) => {
                    let n = ask.fields.len();
                    self.prompt = Some(PromptUi { ask, values: vec![String::new(); n], save: false, focus: true });
                }
                FromConn::Password(p, save) => {
                    self.password = Some(p.clone());
                    if save {
                        req.push(Request::SavePassword(p));
                    }
                }
                FromConn::User(u) => self.session.user = u,
                FromConn::Term(TermEvent::Title(t)) => {
                    self.title = t.map(|t| t.chars().filter(|c| !c.is_control()).take(120).collect());
                }
                FromConn::Term(TermEvent::Bell) => {
                    use crate::config::BellKind;
                    let recent = self.bell_at.is_some_and(|b| b.elapsed() < Duration::from_millis(300));
                    match settings.bell {
                        BellKind::Off => {}
                        BellKind::Visual => self.bell_at = Some(Instant::now()),
                        BellKind::Sound if !recent => {
                            self.bell_at = Some(Instant::now());
                            req.push(Request::Beep);
                        }
                        BellKind::Sound => {}
                    }
                    if !active {
                        self.unseen = true;
                    }
                }
                FromConn::Term(TermEvent::Copy(s)) => req.push(Request::Copy(s)),
                FromConn::Term(TermEvent::ColorRequest(i, f)) => {
                    let p = self.palette(settings);
                    let c = match i {
                        0..=255 => p.indexed(i as u8),
                        257 => p.bg,
                        258 => p.cursor,
                        _ => p.fg,
                    };
                    let s = f(alacritty_terminal::vte::ansi::Rgb { r: c.r(), g: c.g(), b: c.b() });
                    self.send(ToConn::Data(s.into_bytes()));
                }
                FromConn::Term(TermEvent::Reply(_)) => {}
                FromConn::Sftp(e) => self.sftp_event(e),
                FromConn::Closed(f) => {
                    self.prompt = None;
                    self.host_question = None;
                    self.out = None;
                    if f.error && self.was_online && settings.auto_reconnect {
                        self.reconnect_at = Some(Instant::now() + Duration::from_secs(settings.reconnect_secs.max(1) as u64));
                    }
                    self.finish(f);
                    if !active {
                        self.unseen = true;
                    }
                }
            }
        }
        if active {
            self.unseen = false;
        }
        req
    }

    pub fn palette(&self, s: &Settings) -> &'static crate::theme::Palette {
        crate::theme::palette(if self.session.palette.is_empty() { &s.palette } else { &self.session.palette })
    }

    pub fn answer_prompt(&mut self, ok: bool) {
        if let Some(p) = self.prompt.take() {
            let _ = p.ask.reply.send(ok.then_some(Answer { values: p.values, save: p.save }));
            self.view.want_focus = true;
        }
    }
    pub fn answer_host(&mut self, a: HostAnswer) {
        if let Some(q) = self.host_question.take() {
            let _ = q.reply.send(a);
            self.view.want_focus = true;
        }
    }

    // ------------------------------------------------------------ arquivos

    pub fn open_files(&mut self) {
        self.files.open = true;
        if !self.files.ready {
            self.send(ToConn::OpenSftp(self.files.cancel.clone()));
        }
    }
    pub fn sftp(&mut self, c: sftp::Cmd) {
        if matches!(c, sftp::Cmd::Upload { .. } | sftp::Cmd::Download { .. }) {
            if self.files.queue == 0 {
                self.files.cancel.store(false, Ordering::Relaxed);
            }
            self.files.queue += 1;
            self.files.message = None;
        }
        self.send(ToConn::Sftp(c));
    }
    pub fn upload(&mut self, paths: Vec<PathBuf>) {
        for local in paths {
            let dir = self.files.path.clone();
            self.sftp(sftp::Cmd::Upload { local, dir });
        }
    }
    fn sftp_event(&mut self, e: sftp::Event) {
        let f = &mut self.files;
        match e {
            sftp::Event::Listing { path, entries } => {
                f.ready = true;
                if path != f.path {
                    f.selected = None;
                }
                f.path_edit = path.clone();
                f.path = path;
                f.entries = entries;
            }
            sftp::Event::Progress { name, done, total, upload } => f.progress = Some((name, done, total, upload)),
            sftp::Event::Done(m) => {
                f.progress = None;
                f.queue = f.queue.saturating_sub(1);
                f.message = Some((m, false));
            }
            sftp::Event::Error(m) => {
                f.progress = None;
                f.queue = f.queue.saturating_sub(1);
                f.path_edit = f.path.clone();
                f.message = Some((m, true));
            }
            sftp::Event::Unavailable(m) => {
                f.ready = false;
                f.message = Some((m, true));
            }
        }
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `{host}`, `{nome}` e `{data}` no caminho do registro.
fn expand_log_name(p: &str, s: &Session) -> String {
    let safe = |x: &str| crate::conn::sftp::safe_name(&x.replace('/', "_"));
    p.replace("{host}", &safe(&s.host)).replace("{nome}", &safe(&s.title())).replace("{name}", &safe(&s.title())).replace("{data}", &date(now())).replace("{date}", &date(now()))
}

/// AAAA-MM-DD (UTC), sem depender de biblioteca de datas.
pub fn date(secs: u64) -> String {
    let (y, m, d) = civil((secs / 86400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::date(0), "1970-01-01");
        assert_eq!(super::date(1_709_164_800), "2024-02-29");
        assert_eq!(super::date(1_798_000_000), "2026-12-23");
    }
}
