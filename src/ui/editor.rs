//! Criar e editar uma sessão.

use super::widgets::*;
use crate::app::{Action, App, View};
use crate::config::{Charset, Protocol, ProxyKind, ScriptStep, Session, Tunnel, TunnelKind};
use crate::i18n::t;
use crate::{icons, secret, theme, win};
use egui::{vec2, Color32, Margin, RichText, Sense, Stroke, StrokeKind, Ui};

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Connection,
    Auth,
    Automation,
    Tunnels,
    Terminal,
    Proxy,
    Notes,
}

pub struct Editor {
    pub session: Session,
    original: Session,
    section: Section,
    /// `None` mantém a senha guardada.
    password: Option<String>,
    proxy_password: Option<String>,
    focus: bool,
    leaving: bool,
}

impl Editor {
    pub fn new(session: Session) -> Self {
        Self {
            password: session.password.is_empty().then(String::new),
            proxy_password: session.proxy_password.is_empty().then(String::new),
            original: session.clone(),
            session,
            section: Section::Connection,
            focus: true,
            leaving: false,
        }
    }
    fn changed(&self) -> bool {
        self.session != self.original || self.password.as_ref().is_some_and(|p| !p.is_empty()) || self.proxy_password.as_ref().is_some_and(|p| !p.is_empty())
    }
}

/// Devolve `false` quando a tela deve fechar.
pub fn show(app: &mut App, ui: &mut Ui, e: &mut Editor) -> bool {
    let mut keep = true;
    let c = theme::c();
    let proto = e.session.protocol;
    egui::Panel::left("edit-nav").frame(egui::Frame::new().inner_margin(Margin { left: 20, right: 12, top: 24, bottom: 12 })).show_separator_line(false).resizable(false).exact_size(210.0).show(ui, |ui| {
        ui.label(strong(if e.session.id == 0 { t("Nova sessão", "New session") } else { t("Editar sessão", "Edit session") }, 18.0));
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        let mut items = vec![(Section::Connection, icons::PLUGS_CONNECTED, t("Conexão", "Connection"))];
        if proto == Protocol::Ssh {
            items.push((Section::Auth, icons::KEY, t("Autenticação", "Authentication")));
        }
        items.push((Section::Automation, icons::ROBOT, t("Automação", "Automation")));
        if proto == Protocol::Ssh {
            items.push((Section::Tunnels, icons::TREE_STRUCTURE, t("Túneis", "Tunnels")));
        }
        items.push((Section::Terminal, icons::TERMINAL_WINDOW, "Terminal"));
        if proto != Protocol::Serial {
            items.push((Section::Proxy, icons::GLOBE, "Proxy"));
        }
        items.push((Section::Notes, icons::NOTE, t("Anotações", "Notes")));
        if !items.iter().any(|i| i.0 == e.section) {
            e.section = Section::Connection;
        }
        for (s, icon, label) in items {
            if nav_item(ui, icon, label, e.section == s) {
                e.section = s;
            }
        }
    });
    egui::Panel::bottom("edit-actions").frame(egui::Frame::new().inner_margin(Margin::symmetric(24, 14))).show(ui, |ui| {
        ui.horizontal(|ui| {
            if e.leaving {
                ui.label(t("Descartar as alterações?", "Discard changes?"));
                if danger(ui, t("Descartar", "Discard")).clicked() {
                    keep = false;
                }
                if button(ui, "", t("Continuar editando", "Keep editing")).clicked() {
                    e.leaving = false;
                }
                return;
            }
            let ready = !e.session.host.trim().is_empty();
            ui.add_enabled_ui(ready, |ui| {
                let go = primary(ui, &format!("  {}  ", t("Salvar e conectar", "Save and connect"))).clicked();
                let only = button(ui, "", t("Salvar", "Save")).clicked();
                if let Some(id) = (go || only).then(|| save(app, e)).flatten() {
                    keep = false;
                    if go {
                        app.actions.push(Action::OpenSaved(id));
                    } else {
                        app.toast(t("Sessão salva", "Session saved"), false);
                    }
                }
            });
            if button(ui, "", t("Cancelar", "Cancel")).clicked() {
                if e.changed() {
                    e.leaving = true;
                } else {
                    keep = false;
                }
            }
            if !ready {
                ui.label(muted(t("Informe o endereço para salvar.", "Enter the address to save.")));
            }
        });
    });
    egui::CentralPanel::no_frame().show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(e.section as u8).auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin { left: 20, right: 28, top: 24, bottom: 24 }).show(ui, |ui| {
                let w = ui.available_width().min(600.0);
                ui.set_width(w);
                ui.spacing_mut().item_spacing = vec2(10.0, 14.0);
                match e.section {
                    Section::Connection => connection(app, ui, e, w),
                    Section::Auth => auth(ui, e, w),
                    Section::Automation => automation(ui, &mut e.session, w),
                    Section::Tunnels => tunnels(ui, &mut e.session),
                    Section::Terminal => terminal(ui, &mut e.session, w),
                    Section::Proxy => proxy(ui, e, w),
                    Section::Notes => {
                        heading(ui, t("Anotações", "Notes"));
                        ui.label(muted(t("Aparecem ao passar o mouse sobre a sessão e entram na busca.", "Shown when hovering the session, and searchable.")));
                        ui.add(egui::TextEdit::multiline(&mut e.session.notes).desired_width(w).desired_rows(12).margin(Margin::same(10)));
                    }
                }
            });
        });
    });
    let _ = c;
    keep
}

/// `None` se uma senha digitada não pôde ser guardada; o editor continua aberto.
fn save(app: &mut App, e: &mut Editor) -> Option<u64> {
    let mut s = e.session.clone();
    s.host = s.host.trim().to_string();
    s.folder = s.folder.trim().trim_matches('/').to_string();
    s.script.retain(|x| !x.expect.is_empty() || !x.send.is_empty());
    if let Some(p) = &e.password {
        s.password = secret::seal(p);
    }
    if let Some(p) = &e.proxy_password {
        s.proxy_password = secret::seal(p);
    }
    let lost = |typed: &Option<String>, sealed: &str| sealed.is_empty() && typed.as_ref().is_some_and(|p| !p.is_empty());
    if lost(&e.password, &s.password) || lost(&e.proxy_password, &s.proxy_password) {
        // A outra senha pode ter entrado no cofre agora: não a deixe sobrando.
        let new = [(&e.password, s.password), (&e.proxy_password, s.proxy_password)];
        secret::forget(new.into_iter().filter(|(typed, _)| typed.is_some()).map(|(_, p)| p).collect());
        app.toast(secret::failed(), true);
        return None;
    }
    if s.id == 0 {
        s.id = app.new_id();
    }
    let id = s.id;
    match app.sessions.iter_mut().find(|x| x.id == id) {
        Some(x) => *x = s,
        None => app.sessions.push(s),
    }
    app.selected = Some(id);
    app.save_sessions();
    Some(id)
}

fn connection(app: &App, ui: &mut Ui, e: &mut Editor, w: f32) {
    let s = &mut e.session;
    heading(ui, t("Conexão", "Connection"));
    let mut p = s.protocol;
    if segmented(ui, &mut p, &Protocol::ALL.map(|p| (p, p.label()))) {
        s.port = p.default_port();
        s.protocol = p;
    }
    let half = (w - 10.0) / 2.0;
    if p == Protocol::Serial {
        ui.horizontal_top(|ui| {
            super::home::serial_port(ui, &mut s.host, w - 160.0);
            super::home::baud(ui, &mut s.baud, 150.0);
        });
        ui.horizontal(|ui| {
            combo(ui, "bits", t("Bits de dados", "Data bits"), &mut s.data_bits, &[(8, "8"), (7, "7"), (6, "6"), (5, "5")], 90.0);
            combo(ui, "stop", t("Bits de parada", "Stop bits"), &mut s.stop_bits, &[(1, "1"), (2, "2")], 90.0);
            combo(ui, "par", t("Paridade", "Parity"), &mut s.parity, &[('N', t("Nenhuma", "None")), ('E', t("Par", "Even")), ('O', t("Ímpar", "Odd"))], 110.0);
            combo(ui, "flow", t("Controle de fluxo", "Flow control"), &mut s.flow, &[('N', t("Nenhum", "None")), ('X', "XON/XOFF"), ('R', "RTS/CTS")], 120.0);
        });
    } else {
        ui.horizontal_top(|ui| {
            let r = field(ui, t("Endereço", "Address"), w - 94.0, "192.168.0.10", &mut s.host);
            if e.focus {
                r.request_focus();
                e.focus = false;
            }
            if r.lost_focus() && (s.host.contains('@') || s.host.contains("://")) {
                let text = s.host.clone();
                s.parse_target(&text);
            }
            port_field(ui, t("Porta", "Port"), &mut s.port);
        });
        if p != Protocol::Raw {
            field(ui, t("Usuário (opcional)", "User (optional)"), half, t("perguntar ao conectar", "ask when connecting"), &mut s.user);
        }
    }
    ui.horizontal_top(|ui| {
        field(ui, t("Nome da sessão", "Session name"), half, &s.address(), &mut s.name);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(muted(t("Pasta", "Folder")));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add(edit(&mut s.folder).desired_width(half - 40.0).hint_text(muted(t("Clientes/Matriz", "Clients/Main office"))));
                let b = icon_button(ui, icons::CARET_DOWN, t("Pastas existentes", "Existing folders"), 34.0, true);
                egui::Popup::menu(&b).show(|ui| {
                    let mut all: Vec<_> = app.sessions.iter().map(|x| x.folder.clone()).filter(|f| !f.is_empty()).collect();
                    all.sort();
                    all.dedup();
                    if all.is_empty() {
                        ui.label(muted(t("Digite um nome para criar", "Type a name to create one")));
                    }
                    for f in all {
                        if ui.button(&f).clicked() {
                            s.folder = f;
                        }
                    }
                });
            });
        });
    });
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(muted(t("Cor de identificação", "Colour tag")));
        ui.horizontal(|ui| {
            for (i, col) in theme::TAGS.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, s.color as usize == i, format!("{} {i}", t("Cor", "Colour"))));
                if *col == Color32::TRANSPARENT {
                    ui.painter().circle_stroke(r.center(), 8.0, Stroke::new(1.5, theme::c().muted));
                } else {
                    ui.painter().circle_filled(r.center(), 9.0, *col);
                }
                if s.color as usize == i {
                    ui.painter().rect_stroke(r, 13.0, Stroke::new(2.0, theme::c().text), StrokeKind::Inside);
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    s.color = i as u8;
                }
            }
        });
    });
}

fn saved_password(ui: &mut Ui, label: &str, value: &mut Option<String>, w: f32) {
    if !secret::available() {
        ui.label(muted(t("Para guardar senhas, instale um cofre de senhas do sistema, como o GNOME Keyring ou o KWallet.", "To save passwords, install a system password vault, such as GNOME Keyring or KWallet.")));
        return;
    }
    match value {
        None => {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.label(muted(label));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::SHIELD_CHECK).size(17.0).color(theme::c().ok));
                    ui.label(t("Senha guardada", "Password saved"));
                    if button(ui, "", t("Trocar ou remover", "Change or remove")).clicked() {
                        *value = Some(String::new());
                    }
                });
            });
        }
        Some(p) => {
            password_field(ui, label, w, t("perguntar ao conectar", "ask when connecting"), p);
        }
    }
}

/// Preenche um campo com o arquivo escolhido, se o editor ainda for o mesmo.
fn chosen(kind: win::Pick, title: &'static str, id: u64, set: fn(&mut Session, String)) {
    win::pick(kind, title, move |a, p| {
        if let View::Editor(e) = &mut a.view {
            if e.session.id == id {
                set(&mut e.session, p[0].to_string_lossy().into_owned());
            }
        }
    });
}

fn auth(ui: &mut Ui, e: &mut Editor, w: f32) {
    heading(ui, t("Autenticação", "Authentication"));
    saved_password(ui, t("Senha (opcional)", "Password (optional)"), &mut e.password, (w - 10.0) / 2.0);
    if cfg!(windows) {
        ui.label(muted(t("Cifrada pelo Windows: só a sua conta, neste computador, consegue abrir.", "Encrypted by Windows: only your account, on this computer, can open it.")));
    } else if secret::available() {
        ui.label(muted(t("Guardada no cofre de senhas do sistema, neste computador.", "Stored in the system password vault, on this computer.")));
    }
    let s = &mut e.session;
    ui.horizontal_top(|ui| {
        field(ui, t("Chave privada (OpenSSH ou .ppk)", "Private key (OpenSSH or .ppk)"), w - 120.0, if cfg!(windows) { "C:\\Users\\…\\id_ed25519" } else { "/home/…/.ssh/id_ed25519" }, &mut s.key_file);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(muted(" "));
            if button(ui, "", t("Procurar…", "Browse…")).clicked() {
                chosen(win::Pick::File, t("Escolher chave privada", "Choose private key"), s.id, |s, p| s.key_file = p);
            }
        });
    });
    check(ui, &mut s.use_agent, if cfg!(windows) { t("Usar o Pageant ou o agente do Windows", "Use Pageant or the Windows agent") } else { t("Usar o agente SSH do sistema", "Use the system SSH agent") }, t("Tenta as chaves já carregadas no agente.", "Tries keys already loaded in the agent."));
    check(
        ui,
        &mut s.legacy_algorithms,
        t("Aceitar algoritmos antigos", "Accept old algorithms"),
        t("Só para equipamentos antigos (roteadores, switches). Menos seguro.", "Only for old equipment (routers, switches). Less secure."),
    );
    check(ui, &mut s.compression, t("Comprimir dados", "Compress data"), t("Ajuda em conexões lentas.", "Helps on slow connections."));
}

fn automation(ui: &mut Ui, s: &mut Session, w: f32) {
    heading(ui, t("Automação", "Automation"));
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(muted(t("Comandos ao conectar, um por linha", "Commands on connect, one per line")));
        ui.add(egui::TextEdit::multiline(&mut s.auto_command).font(egui::TextStyle::Monospace).desired_width(w).desired_rows(4).margin(Margin::same(10)));
    });
    ui.label(strong(t("Roteiro de login", "Login script"), 15.0));
    ui.label(muted(t("Quando o texto aparecer na tela, a resposta é digitada. Segue a ordem da lista.", "When the text appears on screen, the reply is typed. Follows the list order.")));
    let mut remove = None;
    for (i, st) in s.script.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                let f = (w - 70.0) / 2.0;
                ui.add(edit(&mut st.expect).desired_width(f).hint_text(muted(t("quando aparecer", "when this appears"))));
                ui.add(edit(&mut st.send).desired_width(f).hint_text(muted(t("digitar", "type this"))));
                if icon_button(ui, icons::TRASH, t("Remover", "Remove"), 32.0, false).clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        s.script.remove(i);
    }
    if button(ui, icons::PLUS, t("Adicionar passo", "Add step")).clicked() {
        s.script.push(ScriptStep::default());
    }
    if !s.script.is_empty() {
        notice(ui, icons::WARNING, theme::c().accent_text, t("O roteiro é gravado sem cifra. Para senhas de SSH, use Autenticação.", "The script is stored unencrypted. For SSH passwords, use Authentication."));
    }
    if s.protocol == Protocol::Ssh {
        field(ui, t("Executar só este comando, em vez do terminal", "Run only this command, instead of a shell"), w, "htop", &mut s.remote_command);
    }
    ui.horizontal_top(|ui| {
        field(ui, t("Anti-ociosidade: enviar", "Anti-idle: send"), w * 0.5, "\\n", &mut s.anti_idle);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(muted(t("a cada (segundos, 0 = nunca)", "every (seconds, 0 = never)")));
            ui.add_sized([90.0, 34.0], egui::DragValue::new(&mut s.anti_idle_secs).range(0..=86400));
        });
    });
}

fn tunnels(ui: &mut Ui, s: &mut Session) {
    heading(ui, t("Túneis", "Tunnels"));
    ui.label(muted(t("Leva conexões por dentro do SSH. Abrem junto com a sessão.", "Carry connections inside SSH. They open with the session.")));
    let mut remove = None;
    for (i, tn) in s.tunnels.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            egui::Frame::new().fill(theme::c().side).corner_radius(9.0).inner_margin(Margin::same(14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    segmented(ui, &mut tn.kind, &[(TunnelKind::Local, "Local"), (TunnelKind::Remote, t("Remoto", "Remote")), (TunnelKind::Dynamic, t("Dinâmico (SOCKS)", "Dynamic (SOCKS)"))]);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, icons::TRASH, t("Remover", "Remove"), 32.0, false).clicked() {
                            remove = Some(i);
                        }
                    });
                });
                ui.label(muted(match tn.kind {
                    TunnelKind::Local => t("Uma porta deste computador leva a um destino visto pelo servidor.", "A port on this computer leads to a target seen by the server."),
                    TunnelKind::Remote => t("Uma porta do servidor leva a um destino visto por este computador.", "A port on the server leads to a target seen by this computer."),
                    TunnelKind::Dynamic => t("Uma porta deste computador vira proxy SOCKS5 pelo servidor.", "A port on this computer becomes a SOCKS5 proxy through the server."),
                }));
                ui.horizontal_top(|ui| {
                    port_field(ui, t("Porta", "Port"), &mut tn.listen_port);
                    if tn.kind != TunnelKind::Dynamic {
                        let w = ui.available_width() - 115.0;
                        field(ui, t("Destino", "Target"), w, "127.0.0.1", &mut tn.target_host);
                        port_field(ui, t("Porta do destino", "Target port"), &mut tn.target_port);
                    }
                });
                check(ui, &mut tn.public, t("Aceitar de outros computadores", "Accept from other computers"), "");
            });
        });
    }
    if let Some(i) = remove {
        s.tunnels.remove(i);
    }
    if button(ui, icons::PLUS, t("Adicionar túnel", "Add tunnel")).clicked() {
        s.tunnels.push(Tunnel { kind: TunnelKind::Local, listen_port: 8080, target_host: "127.0.0.1".into(), target_port: 80, public: false });
    }
    if cfg!(target_os = "linux") {
        ui.add_space(8.0);
        ui.label(strong(t("Janelas gráficas (X11)", "Graphical windows (X11)"), 15.0));
        check(ui, &mut s.x11_forwarding, t("Abrir aqui os programas gráficos do servidor", "Open the server's graphical programs here"), t("Como no ssh -X. Vale na próxima conexão.", "Like ssh -X. Applies to the next connection."));
        if s.x11_forwarding {
            notice(ui, icons::WARNING, theme::c().accent_text, t("Use só em servidores confiáveis: quem controla o servidor pode ver a tela e o teclado de outros programas X11 abertos aqui.", "Only use with servers you trust: whoever controls the server can see the screen and keyboard of other X11 programs open here."));
        }
    }
}

fn terminal(ui: &mut Ui, s: &mut Session, w: f32) {
    heading(ui, "Terminal");
    ui.horizontal_top(|ui| {
        combo(ui, "charset", t("Codificação dos caracteres", "Character encoding"), &mut s.charset, &[(Charset::Utf8, "UTF-8"), (Charset::Windows1252, "Windows-1252 / ISO-8859-1"), (Charset::Cp850, "CP850 (DOS)")], 220.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(muted(t("Cores desta sessão", "Colours for this session")));
            palette_combo(ui, "session-palette", &mut s.palette, t("Igual às configurações", "Same as settings"), 220.0);
        });
    });
    ui.label(muted(t("Se os acentos aparecem trocados, mude a codificação.", "If accents look wrong, change the encoding.")));
    field(ui, t("Tipo de terminal", "Terminal type"), 230.0, "xterm-256color", &mut s.term);
    ui.horizontal_top(|ui| {
        field(ui, t("Registrar tudo em arquivo", "Log everything to file"), w - 120.0, if cfg!(windows) { "C:\\Logs\\{nome}-{data}.log" } else { "/home/…/{nome}-{data}.log" }, &mut s.log_file);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(muted(" "));
            if button(ui, "", t("Procurar…", "Browse…")).clicked() {
                chosen(win::Pick::Save("sessao.log".into()), t("Arquivo de registro", "Log file"), s.id, |s, p| s.log_file = p);
            }
        });
    });
    ui.label(muted(t("Aceita {host}, {nome} e {data} no caminho.", "Accepts {host}, {name} and {date} in the path.")));
    check(ui, &mut s.local_echo, t("Eco local", "Local echo"), t("Mostra o que você digita quando o servidor não devolve.", "Shows what you type when the server does not echo it."));
}

fn proxy(ui: &mut Ui, e: &mut Editor, w: f32) {
    heading(ui, "Proxy");
    let s = &mut e.session;
    segmented(ui, &mut s.proxy, &[(ProxyKind::None, t("Sem proxy", "No proxy")), (ProxyKind::Socks5, "SOCKS5"), (ProxyKind::Http, "HTTP")]);
    if s.proxy == ProxyKind::None {
        return;
    }
    ui.horizontal_top(|ui| {
        field(ui, t("Endereço do proxy", "Proxy address"), w - 94.0, "proxy.local", &mut s.proxy_host);
        port_field(ui, t("Porta", "Port"), &mut s.proxy_port);
    });
    let half = (w - 10.0) / 2.0;
    field(ui, t("Usuário (opcional)", "User (optional)"), half, "", &mut s.proxy_user);
    saved_password(ui, t("Senha do proxy", "Proxy password"), &mut e.proxy_password, half);
}

pub fn combo<T: PartialEq + Copy>(ui: &mut Ui, id: &str, label: &str, value: &mut T, options: &[(T, &str)], width: f32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.spacing_mut().interact_size.y = 34.0;
        if !label.is_empty() {
            ui.label(muted(label));
        }
        let now = options.iter().find(|o| o.0 == *value).map(|o| o.1).unwrap_or("");
        egui::ComboBox::from_id_salt(id).width(width).selected_text(now).show_ui(ui, |ui| {
            for (v, l) in options {
                ui.selectable_value(value, *v, *l);
            }
        });
    });
}

pub fn palette_combo(ui: &mut Ui, id: &str, value: &mut String, default: &str, width: f32) {
    ui.spacing_mut().interact_size.y = 34.0;
    let shown = if value.is_empty() { default.to_string() } else { value.clone() };
    egui::ComboBox::from_id_salt(id).width(width).selected_text(shown).show_ui(ui, |ui| {
        ui.set_min_width(260.0);
        if ui.selectable_label(value.is_empty(), default).clicked() {
            value.clear();
        }
        for p in theme::palettes() {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(86.0, 20.0), Sense::hover());
                ui.painter().rect_filled(r, 4.0, p.bg);
                for i in 0..6 {
                    ui.painter().circle_filled(r.left_center() + vec2(11.0 + i as f32 * 13.0, 0.0), 4.0, p.ansi[i + 1]);
                }
                if ui.selectable_label(value == p.name, p.name).clicked() {
                    *value = p.name.to_string();
                }
            });
        }
    });
}

