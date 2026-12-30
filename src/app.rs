//! O programa: abas, telas e atalhos.

use crate::config::{now, Session, Settings, Store};
use crate::conn::{Hosts, ToConn};
use crate::i18n::{self, t, tf};
use crate::tab::{Request, State, Tab};
use crate::ui::{self, editor::Editor, settings::SettingsPage};
use crate::update::{self, Step, Updater};
use crate::{icons, secret, theme, win};
use egui::{vec2, Color32, Key, KeyboardShortcut, Margin, Modifiers, Stroke, ViewportCommand};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum View {
    Home,
    Settings,
    Editor(Box<Editor>),
    Tab(u64),
}

pub enum Dialog {
    CloseTab(u64),
    CloseApp,
    DeleteSession(u64),
    Paste(u64, String),
    /// Caixa de comandos com várias linhas (Ctrl+F8 no KiTTY original).
    Commands { tab: u64, text: String },
    KeyGen(Box<ui::dialogs::KeyGen>),
}

pub enum Action {
    Connect(Session, Option<String>),
    OpenSaved(u64),
    Edit(u64),
    New,
    Duplicate(u64),
    Goto(View),
    CloseTab(u64),
    Favorite(u64),
    Reconnect(u64),
    CloseOthers(u64),
    /// Fecha e abre a versão recém-instalada.
    Reopen,
}

pub struct App {
    pub settings: Settings,
    pub sessions: Vec<Session>,
    pub store: Store,
    pub hosts: Hosts,
    pub tabs: Vec<Tab>,
    pub view: View,
    pub dialog: Option<Dialog>,
    pub search: String,
    pub collapsed: std::collections::HashSet<String>,
    pub selected: Option<u64>,
    pub quick: Session,
    pub quick_target: String,
    pub page: SettingsPage,
    pub toast: Option<(String, bool, Instant)>,
    pub locked: bool,
    pub on_top: bool,
    pub rolled: Option<egui::Vec2>,
    pub fullscreen: bool,
    menu_at: Option<egui::Pos2>,
    pub actions: Vec<Action>,
    pub update: Updater,
    /// Já decidiu se reabre sozinho depois de instalar.
    update_seen: bool,
    rt: tokio::runtime::Runtime,
    clipboard: Option<arboard::Clipboard>,
    saved_settings: Settings,
    /// Senhas citadas no arquivo de sessões, e todas as que já passaram por ele.
    on_disk: HashSet<String>,
    vault: HashSet<String>,
    next_tab: u64,
    closing: bool,
    applied: (f32, String),
}

impl App {
    pub fn new(cc: &eframe::CreationContext, store: Store, launch: crate::cli::Launch) -> Self {
        let settings = store.load_settings();
        i18n::set(settings.lang);
        theme::install_fonts(&cc.egui_ctx, &settings.term_font);
        theme::apply(&cc.egui_ctx, settings.theme);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        if let Some(w) = cc.winit_window() {
            win::attach(w, &cc.egui_ctx);
            win::set_opacity(settings.opacity);
        }
        let hosts = Hosts { map: Arc::new(Mutex::new(store.load_hosts())), store: store.clone() };
        let sessions = store.load_sessions();
        let on_disk = passwords(&sessions);
        secret::start(!on_disk.is_empty());
        let mut app = Self {
            sessions,
            vault: on_disk.clone(),
            on_disk,
            hosts,
            store,
            tabs: Vec::new(),
            view: View::Home,
            dialog: None,
            search: String::new(),
            collapsed: Default::default(),
            selected: None,
            quick: Session::default(),
            quick_target: String::new(),
            page: SettingsPage::Appearance,
            toast: None,
            locked: false,
            on_top: false,
            rolled: None,
            fullscreen: false,
            menu_at: None,
            actions: Vec::new(),
            update: Updater::new(&cc.egui_ctx),
            update_seen: false,
            rt: tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build().expect("tokio"),
            clipboard: arboard::Clipboard::new().ok(),
            saved_settings: settings.clone(),
            next_tab: 1,
            closing: false,
            applied: (settings.ui_scale, settings.term_font.clone()),
            settings,
        };
        app.update.check();
        cc.egui_ctx.set_zoom_factor(app.settings.ui_scale);
        for name in launch.load {
            match app.sessions.iter().find(|s| s.name.eq_ignore_ascii_case(&name)) {
                Some(s) => app.actions.push(Action::OpenSaved(s.id)),
                None => app.toast(tf("Sessão não encontrada: {}", "Session not found: {}", name), true),
            }
        }
        if let Some((s, pw)) = launch.direct {
            app.actions.push(Action::Connect(s, pw));
        }
        app
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toast = Some((text.into(), error, Instant::now()));
    }

    pub fn copy(&mut self, text: String) {
        let ok = self.clipboard.as_mut().is_some_and(|c| c.set_text(text).is_ok());
        if !ok {
            self.toast(t("Não foi possível copiar", "Could not copy"), true);
        }
    }
    pub fn clipboard_text(&mut self) -> Option<String> {
        self.clipboard.as_mut().and_then(|c| c.get_text().ok()).filter(|s| !s.is_empty())
    }

    fn write_sessions(&mut self) -> Result<(), String> {
        let used = passwords(&self.sessions);
        self.vault.extend(used.iter().cloned());
        self.store.save_sessions(&self.sessions)?;
        self.on_disk = used;
        self.sweep_passwords();
        Ok(())
    }

    /// Tira do cofre as senhas que nem o arquivo, nem as abas, nem o editor usam.
    fn sweep_passwords(&mut self) {
        let mut used = passwords(&self.sessions);
        used.extend(passwords(self.tabs.iter().map(|t| &t.session)));
        if let View::Editor(e) = &self.view {
            used.extend(passwords([&e.session]));
        }
        let gone: Vec<String> = self.vault.iter().filter(|p| !used.contains(*p) && !self.on_disk.contains(*p)).cloned().collect();
        self.vault.retain(|p| !gone.contains(p));
        secret::forget(gone);
    }

    pub fn save_sessions(&mut self) {
        if let Err(e) = self.write_sessions() {
            self.toast(tf("Não foi possível salvar as sessões: {}", "Could not save sessions: {}", e), true);
        }
    }

    pub fn new_id(&self) -> u64 {
        self.sessions.iter().map(|s| s.id).max().unwrap_or(0).max(now()) + 1
    }

    pub fn tab(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    pub fn active_id(&self) -> Option<u64> {
        if let View::Tab(id) = self.view { Some(id) } else { None }
    }

    pub fn goto_tab(&mut self, id: u64) {
        if let Some(t) = self.tab(id) {
            t.view.want_focus = true;
            t.unseen = false;
            self.view = View::Tab(id);
        }
    }

    fn open(&mut self, ctx: &egui::Context, session: Session, password: Option<String>) {
        let id = self.next_tab;
        self.next_tab += 1;
        let mut tab = Tab::new(id, session, password, &self.settings);
        tab.connect(self.rt.handle(), ctx, &self.settings, &self.hosts);
        self.tabs.push(tab);
        self.goto_tab(id);
    }

    pub fn reconnect(&mut self, ctx: &egui::Context, id: u64) {
        let rt = self.rt.handle().clone();
        let (settings, hosts) = (self.settings.clone(), self.hosts.clone());
        let sid = self.tab(id).map(|t| t.session.id);
        // A aba tem uma cópia da sessão; esta opção pode ter mudado no editor.
        let x11 = self.sessions.iter().find(|s| Some(s.id) == sid).map(|s| s.x11_forwarding);
        if let Some(t) = self.tab(id) {
            t.session.x11_forwarding = x11.unwrap_or(t.session.x11_forwarding);
            t.connect(&rt, ctx, &settings, &hosts);
            t.view.want_focus = true;
        }
    }

    pub fn close_tab(&mut self, id: u64) {
        let at = self.tabs.iter().position(|t| t.id == id);
        self.tabs.retain(|t| t.id != id);
        if self.active_id() == Some(id) {
            let next = at.and_then(|i| self.tabs.get(i.min(self.tabs.len().saturating_sub(1)))).map(|t| t.id);
            self.view = View::Home;
            if let Some(n) = next {
                self.goto_tab(n);
            }
        }
    }

    pub fn ask_close_tab(&mut self, id: u64) {
        let online = self.tab(id).is_some_and(|t| t.online());
        if online && self.settings.confirm_close {
            self.dialog = Some(Dialog::CloseTab(id));
        } else {
            self.close_tab(id);
        }
    }

    /// Guarda a aba na lista de sessões, com o usuário e a senha usados.
    pub fn save_favorite(&mut self, id: u64) {
        let Some(tab) = self.tab(id) else { return };
        let (mut s, password) = (tab.session.clone(), tab.password.clone().filter(|p| !p.is_empty()));
        let sealed = password.as_deref().map(secret::seal).unwrap_or_default();
        let same = |x: &Session| if s.id != 0 { x.id == s.id } else { x.protocol == s.protocol && x.host.eq_ignore_ascii_case(&s.host) && x.port == s.port && x.user == s.user };
        let known = self.sessions.iter().position(same);
        let sid = match known {
            Some(i) => {
                if !sealed.is_empty() {
                    self.sessions[i].password = sealed.clone();
                }
                self.sessions[i].id
            }
            None => {
                s.id = self.new_id();
                s.password = sealed.clone();
                s.last_used = now();
                let sid = s.id;
                self.sessions.push(s);
                sid
            }
        };
        if let Some(t) = self.tab(id) {
            t.session.id = sid;
            t.session.password = sealed.clone();
        }
        self.selected = Some(sid);
        self.settings.sidebar = true;
        self.search.clear();
        if let Err(e) = self.write_sessions() {
            self.toast(tf("Não foi possível salvar o favorito: {}", "Could not save the favourite: {}", e), true);
        } else if !sealed.is_empty() {
            self.toast(t("Favorito salvo, com a senha", "Favourite saved, with the password"), false);
        } else if password.is_some() {
            self.toast(tf("Favorito salvo. {}", "Favourite saved. {}", secret::failed()), true);
        } else {
            self.toast(t("Favorito salvo. Este acesso não usou senha", "Favourite saved. This sign-in used no password"), false);
        }
    }

    pub fn paste_into(&mut self, id: u64, text: String) {
        let multi = text.trim_end_matches(['\r', '\n']).contains('\n') || text.trim_end().contains('\r');
        if multi && self.settings.confirm_multiline_paste {
            self.dialog = Some(Dialog::Paste(id, text));
        } else {
            self.do_paste(id, &text);
        }
    }
    pub fn do_paste(&mut self, id: u64, text: &str) {
        if let Some(t) = self.tab(id) {
            let s = ui::terminal::paste_text(text, &t.emu.lock().unwrap());
            t.type_text(s);
            t.view.want_focus = true;
        }
    }

    /// Envia linhas com intervalo entre elas (roteiros e comandos rápidos).
    pub fn send_lines(&mut self, id: u64, text: &str) {
        let delay = Duration::from_millis(self.settings.command_delay_ms as u64);
        let rt = self.rt.handle().clone();
        if let Some(tx) = self.tab(id).and_then(|t| t.sender()) {
            let lines: Vec<String> = text.trim_end_matches(['\r', '\n']).lines().map(|l| format!("{l}\r")).collect();
            rt.spawn(async move {
                for l in lines {
                    if tx.send(ToConn::Text(l)).is_err() {
                        break;
                    }
                    tokio::time::sleep(delay).await;
                }
            });
        }
    }

    pub fn send_script(&mut self, id: u64) {
        win::pick(win::Pick::File, t("Roteiro para executar no servidor", "Script to run on the server"), move |a, p| match std::fs::metadata(&p[0]).map(|m| m.len()) {
            Ok(n) if n > 1 << 20 => a.toast(t("Arquivo grande demais para digitar. Use o painel de arquivos.", "File too large to type. Use the files panel."), true),
            _ => match std::fs::read(&p[0]) {
                Ok(b) => a.send_lines(id, &String::from_utf8_lossy(&b)),
                Err(e) => a.toast(e.to_string(), true),
            },
        });
    }

    pub fn toggle_log(&mut self, id: u64) {
        let Some(t0) = self.tab(id) else { return };
        let emu = t0.emu.clone();
        let name = format!("{}-{}.log", crate::conn::sftp::safe_name(&t0.label().replace('/', "_")), crate::tab::date(now()));
        if emu.lock().unwrap().logging() {
            emu.lock().unwrap().stop_log();
            self.toast(t("Registro encerrado", "Logging stopped"), false);
        } else {
            win::pick(win::Pick::Save(name), t("Registrar a sessão em arquivo", "Log session to file"), move |a, p| {
                let r = emu.lock().unwrap().start_log(&p[0].to_string_lossy());
                match r {
                    Ok(()) => a.toast(t("Registrando em arquivo", "Logging to file"), false),
                    Err(e) => a.toast(e.to_string(), true),
                }
            });
        }
    }

    pub fn to_tray(&mut self) {
        if !win::to_tray() {
            self.toast(t("A bandeja do sistema não está disponível", "The system tray is not available"), true);
        }
    }
    pub fn toggle_on_top(&mut self, ctx: &egui::Context) {
        self.on_top = !self.on_top;
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
    }
    pub fn toggle_roll(&mut self, ctx: &egui::Context) {
        if let Some(size) = self.rolled.take() {
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        } else if !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            let size = ctx.viewport_rect().size();
            self.rolled = Some(size);
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(200.0, ui::titlebar::HEIGHT)));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(size.x, ui::titlebar::HEIGHT)));
        }
    }
    pub fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
    }

    fn cycle(&mut self, step: isize) {
        if self.tabs.is_empty() {
            return;
        }
        let n = self.tabs.len() as isize;
        let at = self.active_id().and_then(|id| self.tabs.iter().position(|t| t.id == id));
        let next = match at {
            Some(i) => (i as isize + step).rem_euclid(n),
            None => if step > 0 { 0 } else { n - 1 },
        };
        self.goto_tab(self.tabs[next as usize].id);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let ctrl = Modifiers::CTRL;
        let cs = Modifiers::CTRL | Modifiers::SHIFT;
        // Exato: sem isto, Ctrl+Shift+F3 também contaria como Ctrl+F3.
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.modifiers.shift == m.shift && i.modifiers.alt == m.alt && i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if self.dialog.is_some() {
            return;
        }
        if hit(cs, Key::Tab) {
            self.cycle(-1);
        }
        if hit(ctrl, Key::Tab) {
            self.cycle(1);
        }
        if hit(cs, Key::T) {
            self.actions.push(Action::Goto(View::Home));
        }
        if hit(cs, Key::N) {
            self.actions.push(Action::New);
        }
        if hit(cs, Key::B) {
            self.settings.sidebar = !self.settings.sidebar;
        }
        if hit(ctrl, Key::Comma) {
            self.actions.push(Action::Goto(View::Settings));
        }
        if hit(Modifiers::ALT, Key::Enter) {
            self.toggle_fullscreen(ctx);
        }
        if hit(ctrl, Key::F6) {
            self.to_tray();
        }
        if hit(ctrl, Key::F7) {
            self.toggle_on_top(ctx);
        }
        if hit(ctrl, Key::F9) {
            self.locked = !self.locked;
        }
        if hit(ctrl, Key::F12) {
            self.toggle_roll(ctx);
        }
        let mut size = 0.0;
        if hit(ctrl, Key::Plus) || hit(ctrl, Key::Equals) || hit(cs, Key::Plus) {
            size = 1.0;
        }
        if hit(ctrl, Key::Minus) {
            size = -1.0;
        }
        if hit(ctrl, Key::Num0) {
            self.settings.term_size = Settings::default().term_size;
        }
        if self.active_id().is_some() {
            size += ctx.input(|i| i.events.iter().map(|e| match e {
                egui::Event::MouseWheel { delta, modifiers, .. } if modifiers.ctrl => delta.y.signum(),
                _ => 0.0,
            }).sum::<f32>());
        }
        if size != 0.0 {
            self.settings.term_size = (self.settings.term_size + size.clamp(-2.0, 2.0)).clamp(8.0, 40.0);
        }
        let Some(id) = self.active_id() else { return };
        if hit(cs, Key::W) {
            self.ask_close_tab(id);
        }
        if hit(cs, Key::R) {
            self.reconnect(ctx, id);
        }
        if hit(ctrl, Key::F2) {
            self.send_script(id);
        }
        if hit(ctrl, Key::F3) {
            self.toggle_files(id);
        }
        if hit(ctrl, Key::F8) {
            self.dialog = Some(Dialog::Commands { tab: id, text: String::new() });
        }
        if hit(Modifiers::SHIFT, Key::F5) {
            self.toggle_log(id);
        }
        const F: [Key; 12] = [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12];
        for (i, k) in F.iter().enumerate() {
            if hit(cs, *k) {
                if let Some(q) = self.settings.quick_commands.iter().find(|q| q.fkey as usize == i + 1).cloned() {
                    self.send_lines(id, &q.text);
                }
            }
        }
    }

    pub fn toggle_files(&mut self, id: u64) {
        if let Some(t) = self.tab(id) {
            if t.files.open {
                t.files.open = false;
                t.view.want_focus = true;
            } else if t.online() && t.session.protocol == crate::config::Protocol::Ssh {
                t.open_files();
            }
        }
    }

    fn run_actions(&mut self, ctx: &egui::Context) {
        for a in std::mem::take(&mut self.actions) {
            match a {
                Action::Connect(s, pw) => self.open(ctx, s, pw),
                Action::OpenSaved(id) => {
                    if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
                        s.last_used = now();
                        let (s, pw) = (s.clone(), secret::open(&s.password));
                        self.save_sessions();
                        self.open(ctx, s, pw);
                    }
                }
                Action::New => self.view = View::Editor(Box::new(Editor::new(Session::default()))),
                Action::Edit(id) => {
                    if let Some(s) = self.sessions.iter().find(|s| s.id == id) {
                        self.view = View::Editor(Box::new(Editor::new(s.clone())));
                    }
                }
                Action::Duplicate(id) => {
                    if let Some(s) = self.sessions.iter().find(|s| s.id == id) {
                        let mut s = s.clone();
                        s.id = 0;
                        s.last_used = 0;
                        s.name = tf("{} (cópia)", "{} (copy)", s.title());
                        self.view = View::Editor(Box::new(Editor::new(s)));
                    }
                }
                Action::Goto(v) => self.view = v,
                Action::CloseTab(id) => self.ask_close_tab(id),
                Action::Favorite(id) => self.save_favorite(id),
                Action::Reconnect(id) => self.reconnect(ctx, id),
                Action::CloseOthers(id) => {
                    // As conectadas ficam: fechar várias de uma vez seria fácil de errar.
                    self.tabs.retain(|t| t.id == id || t.online());
                    self.goto_tab(id);
                }
                Action::Reopen => {
                    if update::reopen() {
                        self.closing = true;
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    } else {
                        self.toast(t("Feche e abra o KiTTY para usar a versão nova", "Close and open KiTTY to use the new version"), true);
                    }
                }
            }
        }
    }

    /// Aplica e grava as preferências que mudaram.
    fn sync_settings(&mut self, ctx: &egui::Context) {
        if self.settings == self.saved_settings || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let (new, old) = (self.settings.clone(), self.saved_settings.clone());
        i18n::set(new.lang);
        if new.theme != old.theme {
            theme::apply(ctx, new.theme);
        }
        if new.term_font != self.applied.1 {
            theme::install_fonts(ctx, &new.term_font);
            self.applied.1 = new.term_font.clone();
        }
        if new.ui_scale != self.applied.0 {
            ctx.set_zoom_factor(new.ui_scale);
            self.applied.0 = new.ui_scale;
        }
        if new.opacity != old.opacity {
            win::set_opacity(new.opacity);
        }
        for t in &self.tabs {
            t.emu.lock().unwrap().term.set_options(crate::term::options(&new));
        }
        if let Err(e) = self.store.save_settings(&new) {
            self.toast(tf("Não foi possível salvar as configurações: {}", "Could not save settings: {}", e), true);
        }
        self.saved_settings = new;
    }

    fn tab_view(&mut self, ui: &mut egui::Ui, id: u64) {
        let settings = self.settings.clone();
        let (locked, modal) = (self.locked, self.dialog.is_some());
        let Some(at) = self.tabs.iter().position(|t| t.id == id) else {
            self.view = View::Home;
            return;
        };
        let bar = egui::Frame::new().fill(theme::c().side).inner_margin(Margin::symmetric(12, 5));
        egui::Panel::bottom("status").frame(bar).show_separator_line(false).exact_size(38.0).show(ui, |ui| self.status_bar(ui, id));
        if self.tabs[at].files.open {
            let frame = egui::Frame::new().fill(theme::c().page).inner_margin(Margin::same(12));
            egui::Panel::right("files").frame(frame).default_size(350.0).size_range(280.0..=700.0).show(ui, |ui| ui::files::show(self, ui, id));
        }
        let Some(tab) = self.tabs.get_mut(at) else { return };
        let ended = match &tab.state {
            State::Ended(f) => Some(f.clone()),
            _ => None,
        };
        if let Some(f) = ended {
            let frame = egui::Frame::new().fill(theme::c().page).inner_margin(Margin::symmetric(16, 10));
            let mut again = false;
            let mut close = false;
            egui::Panel::top("ended").frame(frame).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (icon, color) = if f.error { (icons::WARNING, theme::c().danger) } else { (icons::PLUGS, theme::c().muted) };
                    ui.label(egui::RichText::new(icon).size(18.0).color(color));
                    let w = ui.available_width() - 260.0;
                    let mut text = f.message.clone();
                    if let Some(at) = tab.reconnect_at {
                        let s = at.saturating_duration_since(Instant::now()).as_secs() + 1;
                        text = format!("{text} {}", tf("Reconectando em {} s…", "Reconnecting in {} s…", s));
                    }
                    ui.scope(|ui| {
                        ui.set_max_width(w.max(120.0));
                        ui.add(egui::Label::new(text).wrap());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        again = ui::widgets::primary(ui, t("Reconectar", "Reconnect")).clicked();
                        if tab.reconnect_at.is_some() {
                            if ui::widgets::button(ui, "", t("Cancelar", "Cancel")).clicked() {
                                tab.reconnect_at = None;
                            }
                        } else {
                            close = ui::widgets::button(ui, "", t("Fechar aba", "Close tab")).clicked();
                        }
                    });
                });
            });
            if again {
                let ctx = ui.ctx().clone();
                self.reconnect(&ctx, id);
                return;
            }
            if close {
                self.close_tab(id);
                return;
            }
        }
        let Some(tab) = self.tabs.get_mut(at) else { return };
        // Fechou um menu ou desenrolou a janela: o teclado volta ao terminal.
        if !blocked_focus(ui.ctx(), modal) && !tab.needs_attention() && !tab.show_log {
            tab.view.want_focus = true;
        }
        let pal = tab.palette(&settings);
        let online = tab.online();
        let blocked = locked || modal || tab.needs_attention();
        let emu = tab.emu.clone();
        let out = egui::CentralPanel::no_frame().show(ui, |ui| {
            let mut emu = emu.lock().unwrap();
            let wid = egui::Id::unique(("terminal", id));
            let rect = ui.max_rect();
            let out = ui::terminal::show(ui, wid, &mut emu, &mut tab.view, &settings, pal, blocked, online);
            // Campainha visual: um contorno âmbar que some.
            if let Some(k) = tab.bell_at.map(|b| 1.0 - b.elapsed().as_secs_f32() / 0.35).filter(|k| *k > 0.0) {
                ui.painter().rect_stroke(rect, 0.0, Stroke::new(3.0, theme::c().accent.gamma_multiply(k)), egui::StrokeKind::Inside);
                ui.ctx().request_repaint();
            }
            if matches!(tab.state, State::Connecting) && !tab.needs_attention() {
                let last = tab.logs.last().map(|l| l.1.clone()).unwrap_or_default();
                ui.painter().text(rect.center() + vec2(0.0, 26.0), egui::Align2::CENTER_CENTER, last, egui::FontId::proportional(14.0), pal.fg.gamma_multiply(0.75));
                ui.put(egui::Rect::from_center_size(rect.center() - vec2(0.0, 12.0), vec2(26.0, 26.0)), egui::Spinner::new().size(26.0).color(theme::c().accent_text));
            }
            out
        }).inner;
        if let Some(z) = out.resize {
            tab.size = z;
            tab.send(ToConn::Resize(z));
        }
        for d in out.data {
            tab.send(ToConn::Data(d));
        }
        for s in out.text {
            tab.type_text(s);
        }
        if out.menu.is_some() {
            self.menu_at = out.menu;
        }
        if let Some(s) = out.copy {
            self.copy(s);
        }
        if let Some(url) = out.open {
            if open::that_detached(&url).is_err() {
                self.toast(t("Não foi possível abrir o navegador", "Could not open the browser"), true);
            }
        }
        if let Some(p) = out.paste {
            self.paste_into(id, p);
        } else if out.request_paste {
            if let Some(p) = self.clipboard_text() {
                self.paste_into(id, p);
            }
        }
        // Arquivos soltos na janela vão para o painel de arquivos.
        let dropped: Vec<_> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_file() || p.is_dir()).collect());
        if !dropped.is_empty() {
            let ready = self.tab(id).is_some_and(|t| t.files.ready);
            if ready {
                if let Some(t) = self.tab(id) {
                    t.files.open = true;
                    t.upload(dropped);
                }
            } else {
                self.toast(t("Abra o painel de arquivos antes de soltar arquivos aqui", "Open the files panel before dropping files here"), true);
            }
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui, id: u64) {
        use ui::widgets::{icon_button, muted};
        let c = theme::c();
        let (locked, quick) = (self.locked, self.settings.quick_commands.clone());
        let Some(tab) = self.tab(id) else { return };
        let (color, text) = match &tab.state {
            State::Connecting => (c.accent, t("Conectando", "Connecting").to_string()),
            State::Online(since) => {
                let s = since.elapsed().as_secs();
                ui.ctx().request_repaint_after(Duration::from_secs(1));
                (c.ok, format!("{} {:02}:{:02}:{:02}", t("Conectado há", "Connected for"), s / 3600, s / 60 % 60, s % 60))
            }
            State::Ended(_) => (c.muted, t("Desconectado", "Disconnected").to_string()),
        };
        let (addr, size, ssh, online) = (tab.session.address(), tab.size, tab.session.protocol == crate::config::Protocol::Ssh, tab.online());
        let (files, log, recording, proto) = (tab.files.open, tab.show_log, tab.emu.lock().unwrap().logging(), tab.session.protocol.label());
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, color);
            ui.label(egui::RichText::new(text).size(12.5).color(c.text));
            let wide = ui.available_width() > 520.0;
            if wide {
                ui.label(muted(format!("{proto}  {addr}")));
                ui.label(muted(format!("{}×{}", size.cols, size.rows)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let more = icon_button(ui, icons::DOTS_THREE, t("Mais opções", "More options"), 28.0, false);
                egui::Popup::menu(&more).show(|ui| self.tab_menu(ui, id));
                if let Some(at) = self.menu_at {
                    let mut open = true;
                    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("term-menu-layer"));
                    egui::Popup::new(egui::Id::unique("term-menu"), ui.ctx().clone(), egui::PopupAnchor::Position(at), layer)
                        .kind(egui::PopupKind::Menu)
                        .open_bool(&mut open)
                        .layout(egui::Layout::top_down_justified(egui::Align::LEFT))
                        .show(|ui| {
                            egui::containers::menu::menu_style(ui.style_mut());
                            self.tab_menu(ui, id)
                        });
                    if !open {
                        self.menu_at = None;
                    }
                }
                if icon_button(ui, if locked { icons::LOCK_SIMPLE } else { icons::LOCK_OPEN }, t("Proteger contra teclas acidentais (Ctrl+F9)", "Protect against accidental keys (Ctrl+F9)"), 28.0, locked).clicked() {
                    self.locked = !self.locked;
                }
                if icon_button(ui, icons::CLOCK_COUNTER_CLOCKWISE, t("Eventos da conexão", "Connection events"), 28.0, log).clicked() {
                    if let Some(t) = self.tab(id) {
                        t.show_log = !t.show_log;
                    }
                }
                ui.add_enabled_ui(online, |ui| {
                    if icon_button(ui, icons::RECORD, t("Registrar em arquivo (Shift+F5)", "Log to file (Shift+F5)"), 28.0, recording).clicked() {
                        self.toggle_log(id);
                    }
                    let r = icon_button(ui, icons::LIGHTNING, t("Comandos rápidos", "Quick commands"), 28.0, false);
                    egui::Popup::menu(&r).show(|ui| {
                        ui.set_min_width(220.0);
                        for q in &quick {
                            let key = if q.fkey > 0 { format!("Ctrl+Shift+F{}", q.fkey) } else { String::new() };
                            if ui.add(egui::Button::new(&q.name).shortcut_text(key)).clicked() {
                                self.send_lines(id, &q.text);
                            }
                        }
                        if !quick.is_empty() {
                            ui.separator();
                        }
                        if ui.add(egui::Button::new(t("Escrever comando…", "Write a command…")).shortcut_text("Ctrl+F8")).clicked() {
                            self.dialog = Some(Dialog::Commands { tab: id, text: String::new() });
                        }
                        if ui.button(t("Editar comandos rápidos…", "Edit quick commands…")).clicked() {
                            self.page = SettingsPage::Commands;
                            self.view = View::Settings;
                        }
                    });
                    if ssh && icon_button(ui, icons::FOLDER_OPEN, t("Arquivos do servidor (Ctrl+F3)", "Server files (Ctrl+F3)"), 28.0, files).clicked() {
                        self.toggle_files(id);
                    }
                });
            });
        });
    }

    fn tab_menu(&mut self, ui: &mut egui::Ui, id: u64) {
        ui.set_min_width(270.0);
        let ctx = ui.ctx().clone();
        let online = self.tab(id).is_some_and(|t| t.online());
        let item = |ui: &mut egui::Ui, text: &str, key: &str| ui.add(egui::Button::new(text).shortcut_text(key)).clicked();
        if item(ui, t("Copiar", "Copy"), "Ctrl+Shift+C") {
            let s = self.tab(id).and_then(|t| t.emu.lock().unwrap().term.selection_to_string());
            if let Some(s) = s.filter(|s| !s.is_empty()) {
                self.copy(s);
            }
        }
        if item(ui, t("Colar", "Paste"), "Ctrl+Shift+V") {
            if let Some(p) = self.clipboard_text() {
                self.paste_into(id, p);
            }
        }
        if item(ui, t("Copiar tudo", "Copy all"), "") {
            let s = self.tab(id).map(|t| t.emu.lock().unwrap().all_text()).unwrap_or_default();
            self.copy(s);
            self.toast(t("Todo o conteúdo foi copiado", "All content copied"), false);
        }
        if item(ui, t("Limpar histórico", "Clear scrollback"), "") {
            if let Some(t) = self.tab(id) {
                t.emu.lock().unwrap().term.grid_mut().clear_history();
            }
        }
        if item(ui, t("Restaurar terminal", "Reset terminal"), "") {
            if let Some(t) = self.tab(id) {
                t.emu.lock().unwrap().feed(b"\x1bc");
            }
        }
        ui.separator();
        if online && item(ui, t("Executar roteiro local…", "Run local script…"), "Ctrl+F2") {
            self.send_script(id);
        }
        if item(ui, t("Reiniciar sessão", "Restart session"), "Ctrl+Shift+R") {
            self.reconnect(&ctx, id);
        }
        if item(ui, t("Duplicar aba", "Duplicate tab"), "") {
            if let Some((s, p)) = self.tab(id).map(|t| (t.session.clone(), t.password.clone())) {
                self.actions.push(Action::Connect(s, p));
            }
        }
        if online && item(ui, t("Desconectar", "Disconnect"), "") {
            if let Some(t) = self.tab(id) {
                t.disconnect();
            }
        }
        ui.separator();
        if item(ui, if self.on_top { t("Não manter visível", "Do not keep on top") } else { t("Sempre visível", "Always on top") }, "Ctrl+F7") {
            self.toggle_on_top(&ctx);
        }
        if item(ui, if self.rolled.is_some() { t("Desenrolar janela", "Unroll window") } else { t("Enrolar janela", "Roll up window") }, "Ctrl+F12") {
            self.toggle_roll(&ctx);
        }
        if item(ui, t("Enviar para a bandeja", "Send to tray"), "Ctrl+F6") {
            self.to_tray();
        }
        if item(ui, t("Tela cheia", "Full screen"), "Alt+Enter") {
            self.toggle_fullscreen(&ctx);
        }
    }

    fn toast_view(&mut self, ctx: &egui::Context) {
        let Some((text, error, at)) = self.toast.clone() else { return };
        let life = if error { 7.0 } else { 3.0 };
        if at.elapsed().as_secs_f32() > life {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let c = theme::c();
        egui::Area::new(egui::Id::unique("toast")).order(egui::Order::Tooltip).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -56.0)).interactable(false).show(ctx, |ui| {
            egui::Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line)).corner_radius(9.0).inner_margin(Margin::symmetric(16, 11)).shadow(ctx.global_style().visuals.popup_shadow).show(ui, |ui| {
                ui.set_max_width(560.0);
                ui.horizontal(|ui| {
                    let (i, col) = if error { (icons::WARNING, c.danger) } else { (icons::CHECK, c.ok) };
                    ui.label(egui::RichText::new(i).size(16.0).color(col));
                    ui.add(egui::Label::new(egui::RichText::new(text).color(c.text)).wrap());
                });
            });
        });
    }
}

fn passwords<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> HashSet<String> {
    sessions.into_iter().flat_map(|s| [&s.password, &s.proxy_password]).filter(|p| !p.is_empty()).cloned().collect()
}

fn blocked_focus(ctx: &egui::Context, modal: bool) -> bool {
    modal || ctx.memory(|m| m.focused().is_some()) || egui::Popup::is_any_open(ctx)
}

pub const MIN_SIZE: egui::Vec2 = vec2(760.0, 480.0);

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        for (then, paths) in win::picked() {
            then(self, paths);
        }
        let active = self.active_id();
        let mut req = Vec::new();
        for t in &mut self.tabs {
            for r in t.poll(&self.settings, Some(t.id) == active) {
                req.push((t.session.id, r));
            }
        }
        for (sid, r) in req {
            match r {
                Request::Beep => win::beep(),
                Request::Copy(s) => {
                    self.copy(s);
                    self.toast(t("O servidor copiou um texto para a área de transferência", "The server copied text to the clipboard"), false);
                }
                Request::SavePassword(p) => {
                    let sealed = secret::seal(&p);
                    if sealed.is_empty() {
                        self.toast(secret::failed(), true);
                    } else if let Some(s) = self.sessions.iter_mut().find(|s| s.id == sid && sid != 0) {
                        s.password = sealed;
                        self.save_sessions();
                    }
                }
            }
        }
        let due: Vec<u64> = self.tabs.iter().filter(|t| t.reconnect_at.is_some_and(|r| r <= Instant::now())).map(|t| t.id).collect();
        for id in due {
            let rt = self.rt.handle().clone();
            let (settings, hosts) = (self.settings.clone(), self.hosts.clone());
            if let Some(t) = self.tab(id) {
                t.reconnect(&rt, ctx, &settings, &hosts);
            }
        }
        if self.tabs.iter().any(|t| t.reconnect_at.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && self.settings.confirm_close && self.tabs.iter().any(|t| t.online()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::CloseApp);
        }
        if !self.update_seen && self.update.status().step == Step::Installed {
            self.update_seen = true;
            // Reabrir derruba conexões e perde o que está sendo editado: aí a pessoa escolhe.
            let idle = self.dialog.is_none() && !matches!(self.view, View::Editor(_)) && self.tabs.iter().all(|t| matches!(t.state, State::Ended(_)));
            if idle {
                self.actions.push(Action::Reopen);
            } else {
                self.toast(t("Versão nova instalada. Reabra o KiTTY quando puder", "New version installed. Reopen KiTTY when you can"), false);
            }
        }
        self.run_actions(ctx);
    }

    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.shortcuts(&ctx);
        let c = theme::c();
        ui::titlebar::resize_edges(self, &ctx);
        if !self.fullscreen {
            egui::Panel::top("title").frame(egui::Frame::new().fill(c.base)).show_separator_line(false).exact_size(ui::titlebar::HEIGHT).show(root, |ui| ui::titlebar::show(self, ui));
        }
        if self.rolled.is_none() {
            if self.settings.sidebar && !self.fullscreen {
                let frame = egui::Frame::new().fill(c.side).inner_margin(Margin::same(10));
                egui::Panel::left("sessions").frame(frame).show_separator_line(false).default_size(250.0).size_range(200.0..=420.0).show(root, |ui| ui::sidebar::show(self, ui));
            }
            let page = egui::Frame::new().fill(c.page);
            match &self.view {
                View::Tab(id) => {
                    let id = *id;
                    self.tab_view(root, id);
                }
                View::Home => {
                    egui::CentralPanel::no_frame().frame(page).show(root, |ui| ui::home::show(self, ui));
                }
                View::Settings => {
                    egui::CentralPanel::no_frame().frame(page).show(root, |ui| ui::settings::show(self, ui));
                }
                View::Editor(_) => {
                    let View::Editor(mut e) = std::mem::replace(&mut self.view, View::Home) else { return };
                    let keep = egui::CentralPanel::no_frame().frame(page).show(root, |ui| ui::editor::show(self, ui, &mut e)).inner;
                    if keep && matches!(self.view, View::Home) {
                        self.view = View::Editor(e);
                    }
                }
            }
            if ui::dialogs::show(self, &ctx) {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        self.toast_view(&ctx);
        if !self.fullscreen && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("edge"))).rect_stroke(ctx.viewport_rect(), 0.0, Stroke::new(1.0, c.line), egui::StrokeKind::Inside);
        }
        if !self.actions.is_empty() {
            ctx.request_repaint();
        }
        self.sync_settings(&ctx);
        if self.settings != self.saved_settings {
            ctx.request_repaint();
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        let _ = self.store.save_settings(&self.settings);
        self.tabs.clear();
        self.sweep_passwords();
        win::cleanup();
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        Color32::to_normalized_gamma_f32(theme::c().base)
    }
}
