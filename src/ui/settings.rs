//! Configurações: idioma, tema, terminal, conexão, comandos, atalhos e dados.

use super::editor::{combo, palette_combo};
use super::widgets::*;
use crate::app::{Action, App};
use crate::config::{BellKind, CursorKind, QuickCommand, Session, Settings, Theme};
use crate::i18n::{t, tf, Lang};
use crate::update::{self, Step};
use crate::{icons, import, theme, win};
use egui::{vec2, Margin, RichText, Ui};

#[derive(Clone, Copy, PartialEq)]
pub enum SettingsPage {
    Appearance,
    Terminal,
    Connection,
    Commands,
    Shortcuts,
    Data,
    Update,
    About,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    egui::Panel::left("set-nav").frame(egui::Frame::new().inner_margin(Margin { left: 20, right: 12, top: 24, bottom: 12 })).show_separator_line(false).resizable(false).exact_size(210.0).show(ui, |ui| {
        ui.label(strong(t("Configurações", "Settings"), 18.0));
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for (p, icon, label) in [
            (SettingsPage::Appearance, icons::PALETTE, t("Aparência e idioma", "Appearance")),
            (SettingsPage::Terminal, icons::TERMINAL_WINDOW, "Terminal"),
            (SettingsPage::Connection, icons::PLUGS_CONNECTED, t("Conexão", "Connection")),
            (SettingsPage::Commands, icons::LIGHTNING, t("Comandos rápidos", "Quick commands")),
            (SettingsPage::Shortcuts, icons::KEYBOARD, t("Atalhos", "Shortcuts")),
            (SettingsPage::Data, icons::DATABASE, t("Dados e chaves", "Data & keys")),
            (SettingsPage::Update, icons::ARROW_CLOCKWISE, t("Atualização", "Update")),
            (SettingsPage::About, icons::INFO, t("Sobre", "About")),
        ] {
            if nav_item(ui, icon, label, app.page == p) {
                app.page = p;
            }
        }
    });
    egui::CentralPanel::no_frame().show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(app.page as u8).auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin { left: 20, right: 28, top: 24, bottom: 24 }).show(ui, |ui| {
                let w = ui.available_width().min(680.0);
                ui.set_width(w);
                match app.page {
                    SettingsPage::Appearance => appearance(&mut app.settings, ui),
                    SettingsPage::Terminal => terminal(&mut app.settings, ui),
                    SettingsPage::Connection => connection(&mut app.settings, ui),
                    SettingsPage::Commands => commands(app, ui, w),
                    SettingsPage::Shortcuts => shortcuts(ui),
                    SettingsPage::Data => data(app, ui),
                    SettingsPage::Update => updates(app, ui),
                    SettingsPage::About => about(ui),
                }
            });
        });
    });
}

fn appearance(s: &mut Settings, ui: &mut Ui) {
    heading(ui, t("Aparência e idioma", "Appearance & language"));
    // Os nomes dos idiomas ficam sempre no próprio idioma, para achar o caminho de volta.
    row(ui, t("Idioma", "Language"), "Idioma / Language", |ui| {
        segmented(ui, &mut s.lang, &[(Lang::Pt, "Português (Brasil)"), (Lang::En, "English")]);
    });
    row(ui, t("Tema", "Theme"), t("O terminal acompanha, se as cores dele estiverem no automático.", "The terminal follows, if its colours are on automatic."), |ui| {
        segmented(ui, &mut s.theme, &[(Theme::Dark, t("Escuro", "Dark")), (Theme::Light, t("Claro", "Light"))]);
    });
    row(ui, t("Tamanho da interface", "Interface size"), "", |ui| {
        let mut p = (s.ui_scale * 100.0).round() as i32;
        ui.add_sized([44.0, 22.0], egui::Label::new(format!("{p}%")));
        if slider(ui, &mut p, 80..=160, 5.0, "%").changed() {
            s.ui_scale = p as f32 / 100.0;
        }
    });
    row(ui, t("Transparência da janela", "Window transparency"), "", |ui| {
        let mut p = ((1.0 - s.opacity) * 100.0).round() as i32;
        ui.add_sized([44.0, 22.0], egui::Label::new(format!("{p}%")));
        if slider(ui, &mut p, 0..=60, 1.0, "%").changed() {
            s.opacity = 1.0 - p as f32 / 100.0;
        }
    });
}

fn terminal(s: &mut Settings, ui: &mut Ui) {
    heading(ui, "Terminal");
    let p = theme::palette(&s.palette);
    egui::Frame::new().fill(p.bg).stroke(egui::Stroke::new(1.0, theme::c().line)).corner_radius(9.0).inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        let part = |ui: &mut Ui, parts: &[(&str, egui::Color32)]| {
            ui.horizontal(|ui| {
                for (x, col) in parts {
                    ui.label(RichText::new(*x).font(egui::FontId::monospace(s.term_size)).color(*col));
                }
            });
        };
        part(ui, &[("israel@servidor", p.ansi[2]), (":", p.fg), ("~/projetos", p.ansi[4]), ("$ ls --color", p.fg)]);
        part(ui, &[("backup  ", p.ansi[4]), ("deploy.sh  ", p.ansi[2]), ("notas.txt  ", p.fg), ("erro.log  ", p.ansi[1]), ("logs.zip", p.ansi[3])]);
        part(ui, &[("0O 1lI {}[]() | & ação", p.fg)]);
    });
    ui.add_space(8.0);
    row(ui, t("Fonte", "Font"), "", |ui| {
        let list = {
            let id = egui::Id::unique("font-list");
            ui.data_mut(|d| d.get_temp_mut_or_insert_with(id, theme::terminal_fonts).clone())
        };
        egui::ComboBox::from_id_salt("font").width(200.0).selected_text(s.term_font.clone()).show_ui(ui, |ui| {
            for f in list {
                ui.selectable_value(&mut s.term_font, f.to_string(), f);
            }
        });
    });
    row(ui, t("Tamanho da fonte", "Font size"), t("Ctrl + roda do mouse também muda.", "Ctrl + mouse wheel also changes it."), |ui| {
        ui.add_sized([44.0, 22.0], egui::Label::new(format!("{:.1}", s.term_size).replace('.', t(",", "."))));
        slider(ui, &mut s.term_size, 8.0..=40.0, 0.5, "");
    });
    row(ui, t("Altura da linha", "Line height"), "", |ui| {
        ui.add_sized([44.0, 22.0], egui::Label::new(format!("{:.2}", s.term_line_height).replace('.', t(",", "."))));
        slider(ui, &mut s.term_line_height, 1.0..=1.8, 0.05, "");
    });
    row(ui, t("Cores", "Colours"), "", |ui| {
        palette_combo(ui, "palette", &mut s.palette, t("Automático (segue o tema)", "Automatic (follows theme)"), 230.0);
    });
    row(ui, t("Cursor", "Cursor"), "", |ui| {
        segmented(ui, &mut s.cursor, &[(CursorKind::Block, t("Bloco", "Block")), (CursorKind::Bar, t("Barra", "Bar")), (CursorKind::Underline, t("Sublinhado", "Underline"))]);
    });
    row(ui, t("Cursor piscando", "Blinking cursor"), "", |ui| {
        toggle(ui, &mut s.cursor_blink, t("Cursor piscando", "Blinking cursor"));
    });
    row(ui, t("Linhas de histórico", "Scrollback lines"), t("Por aba. Mais linhas usam mais memória.", "Per tab. More lines use more memory."), |ui| {
        ui.add_sized([110.0, 32.0], egui::DragValue::new(&mut s.scrollback).range(0..=200_000).speed(100));
    });
    row(ui, t("Campainha", "Bell"), "", |ui| {
        segmented(ui, &mut s.bell, &[(BellKind::Visual, "Visual"), (BellKind::Sound, t("Som", "Sound")), (BellKind::Off, t("Desligada", "Off"))]);
    });
    row(ui, t("Copiar ao selecionar", "Copy on select"), t("Selecionou com o mouse, já copiou.", "Select with the mouse and it is copied."), |ui| {
        toggle(ui, &mut s.copy_on_select, t("Copiar ao selecionar", "Copy on select"));
    });
    row(ui, t("Botão direito cola", "Right-click pastes"), t("Ctrl + botão direito abre o menu.", "Ctrl + right-click opens the menu."), |ui| {
        toggle(ui, &mut s.right_click_paste, t("Botão direito cola", "Right-click pastes"));
    });
    row(ui, t("Ctrl+V cola", "Ctrl+V pastes"), t("Desligado, Ctrl+V vai para o servidor. Ctrl+Shift+V sempre cola.", "When off, Ctrl+V goes to the server. Ctrl+Shift+V always pastes."), |ui| {
        toggle(ui, &mut s.windows_clipboard_keys, t("Ctrl+V cola", "Ctrl+V pastes"));
    });
    row(ui, t("Confirmar ao colar várias linhas", "Confirm multi-line paste"), t("Evita executar comandos sem querer.", "Avoids running commands by accident."), |ui| {
        toggle(ui, &mut s.confirm_multiline_paste, t("Confirmar ao colar várias linhas", "Confirm multi-line paste"));
    });
}

fn connection(s: &mut Settings, ui: &mut Ui) {
    heading(ui, t("Conexão", "Connection"));
    row(ui, t("Reconectar sozinho", "Reconnect automatically"), t("Quando a conexão cair sem você pedir.", "When the connection drops on its own."), |ui| {
        toggle(ui, &mut s.auto_reconnect, t("Reconectar sozinho", "Reconnect automatically"));
    });
    if s.auto_reconnect {
        row(ui, t("Esperar antes de reconectar", "Wait before reconnecting"), "", |ui| {
            ui.add_sized([90.0, 32.0], egui::DragValue::new(&mut s.reconnect_secs).range(1..=600).suffix(" s"));
        });
    }
    row(ui, t("Manter a conexão viva (SSH)", "Keep connection alive (SSH)"), t("Intervalo entre sinais ao servidor. 0 desliga.", "Interval between signals to the server. 0 turns it off."), |ui| {
        ui.add_sized([90.0, 32.0], egui::DragValue::new(&mut s.keepalive_secs).range(0..=3600).suffix(" s"));
    });
    row(ui, t("Intervalo entre comandos automáticos", "Delay between automatic commands"), t("Aumente se um equipamento lento perder linhas.", "Increase if slow equipment drops lines."), |ui| {
        ui.add_sized([90.0, 32.0], egui::DragValue::new(&mut s.command_delay_ms).range(0..=10_000).suffix(" ms"));
    });
    row(ui, t("Confirmar ao fechar", "Confirm on close"), t("Pergunta antes de encerrar uma sessão conectada.", "Asks before ending a connected session."), |ui| {
        toggle(ui, &mut s.confirm_close, t("Confirmar ao fechar", "Confirm on close"));
    });
    row(ui, t("Pasta de downloads", "Downloads folder"), &download_dir(s).display().to_string(), |ui| {
        if button(ui, "", t("Trocar…", "Change…")).clicked() {
            win::pick(win::Pick::Folder, t("Pasta de downloads", "Downloads folder"), |a, p| {
                a.settings.download_dir = p[0].to_string_lossy().into_owned();
            });
        }
    });
}

pub fn download_dir(s: &Settings) -> std::path::PathBuf {
    if s.download_dir.is_empty() { win::downloads_dir() } else { s.download_dir.clone().into() }
}

fn commands(app: &mut App, ui: &mut Ui, w: f32) {
    heading(ui, t("Comandos rápidos", "Quick commands"));
    ui.label(muted(t("Ficam no botão de raio da barra inferior. Várias linhas são enviadas uma a uma.", "Available from the lightning button in the bottom bar. Multiple lines are sent one by one.")));
    ui.add_space(8.0);
    let mut remove = None;
    for (i, q) in app.settings.quick_commands.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            egui::Frame::new().fill(theme::c().side).corner_radius(9.0).inner_margin(Margin::same(14)).show(ui, |ui| {
                ui.set_width(w - 28.0);
                ui.horizontal_top(|ui| {
                    field(ui, t("Nome", "Name"), w - 28.0 - 145.0 - 24.0 - 34.0 - 16.0, t("Atualizar pacotes", "Update packages"), &mut q.name);
                    let mut opts: Vec<(u8, String)> = vec![(0, t("Nenhum", "None").into())];
                    opts.extend((1..=12).map(|n| (n, format!("Ctrl+Shift+F{n}"))));
                    let opts: Vec<(u8, &str)> = opts.iter().map(|o| (o.0, o.1.as_str())).collect();
                    combo(ui, "fkey", t("Atalho", "Shortcut"), &mut q.fkey, &opts, 145.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 5.0;
                        ui.label(muted(" "));
                        if icon_button(ui, icons::TRASH, t("Remover", "Remove"), 34.0, false).clicked() {
                            remove = Some(i);
                        }
                    });
                });
                ui.add(egui::TextEdit::multiline(&mut q.text).font(egui::TextStyle::Monospace).desired_width(w - 28.0).desired_rows(2).margin(Margin::same(10)).hint_text(muted("sudo apt update && sudo apt upgrade")));
            });
        });
        ui.add_space(4.0);
    }
    if let Some(i) = remove {
        app.settings.quick_commands.remove(i);
    }
    if button(ui, icons::PLUS, t("Adicionar comando", "Add command")).clicked() {
        app.settings.quick_commands.push(QuickCommand::default());
    }
}

fn shortcuts(ui: &mut Ui) {
    heading(ui, t("Atalhos", "Shortcuts"));
    ui.label(muted(t("Os principais atalhos com F do KiTTY original foram mantidos.", "The main KiTTY function-key shortcuts were kept.")));
    ui.add_space(8.0);
    for (label, key) in [
        (t("Nova conexão", "New connection"), "Ctrl+Shift+T"),
        (t("Nova sessão salva", "New saved session"), "Ctrl+Shift+N"),
        (t("Fechar aba", "Close tab"), "Ctrl+Shift+W"),
        (t("Reiniciar sessão", "Restart session"), "Ctrl+Shift+R"),
        (t("Próxima aba / anterior", "Next tab / previous"), "Ctrl+Tab  /  Ctrl+Shift+Tab"),
        (t("Copiar / colar", "Copy / paste"), "Ctrl+Shift+C  /  Ctrl+Shift+V"),
        (t("Aumentar / diminuir fonte", "Increase / decrease font"), "Ctrl+=  /  Ctrl+-"),
        (t("Rolar o histórico", "Scroll history"), "Shift+Page Up  /  Page Down"),
        (t("Abrir link", "Open link"), t("Ctrl + clique", "Ctrl + click")),
        (t("Executar roteiro local", "Run local script"), "Ctrl+F2"),
        (t("Arquivos do servidor", "Server files"), "Ctrl+F3"),
        (t("Registrar em arquivo", "Log to file"), "Shift+F5"),
        (t("Enviar para a bandeja", "Send to tray"), "Ctrl+F6"),
        (t("Sempre visível", "Always on top"), "Ctrl+F7"),
        (t("Escrever comando", "Write a command"), "Ctrl+F8"),
        (t("Proteger o teclado", "Protect keyboard"), "Ctrl+F9"),
        (t("Enrolar a janela", "Roll up window"), "Ctrl+F12"),
        (t("Tela cheia", "Full screen"), "Alt+Enter"),
    ] {
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            ui.label(label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(key).monospace().color(theme::c().muted));
            });
        });
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top() - 4.0, egui::Stroke::new(1.0, theme::c().line));
    }
}

/// Junta sessões importadas, pulando as que já existem.
fn merge(app: &mut App, found: Vec<Session>) {
    let total = found.len();
    let mut added = 0;
    for mut s in found {
        let same = |x: &Session| x.name == s.name && x.host == s.host && x.port == s.port && x.user == s.user && x.folder == s.folder;
        if !app.sessions.iter().any(same) {
            s.id = app.new_id();
            app.sessions.push(s);
            added += 1;
        }
    }
    if added > 0 {
        app.save_sessions();
    }
    if total == 0 {
        app.toast(t("Nenhuma sessão do KiTTY ou PuTTY foi encontrada aqui", "No KiTTY or PuTTY sessions were found here"), true);
    } else if added == 0 {
        app.toast(t("Todas as sessões já estavam aqui", "All sessions were already here"), false);
    } else if added == 1 {
        app.toast(t("1 sessão importada", "1 session imported"), false);
    } else {
        app.toast(tf("{} sessões importadas", "{} sessions imported", added), false);
    }
}

pub fn import_buttons(app: &mut App, ui: &mut Ui) {
    if button(ui, icons::DOWNLOAD_SIMPLE, t("Importar deste computador", "Import from this computer")).clicked() {
        merge(app, import::from_registry());
    }
    if button(ui, icons::FOLDER_OPEN, t("Importar pasta portátil…", "Import portable folder…")).clicked() {
        win::pick(win::Pick::Folder, t("Pasta do KiTTY portátil", "Portable KiTTY folder"), |a, p| merge(a, import::from_dir(&p[0])));
    }
}

fn data(app: &mut App, ui: &mut Ui) {
    heading(ui, t("Dados e chaves", "Data & keys"));
    ui.label(strong(t("Importar do KiTTY e do PuTTY", "Import from KiTTY and PuTTY"), 15.0));
    ui.label(muted(t("Lê as sessões antigas sem alterá-las. As senhas não vêm junto.", "Reads the old sessions without changing them. Passwords are not included.")));
    ui.horizontal(|ui| import_buttons(app, ui));
    ui.add_space(18.0);
    ui.label(strong(t("Chaves de acesso", "Access keys"), 15.0));
    ui.label(muted(t("Crie um par de chaves para entrar sem senha.", "Create a key pair to sign in without a password.")));
    if button(ui, icons::KEY, t("Gerar chave…", "Generate key…")).clicked() {
        app.dialog = Some(crate::app::Dialog::KeyGen(Default::default()));
    }
    ui.add_space(18.0);
    ui.label(strong(t("Onde ficam seus dados", "Where your data lives"), 15.0));
    let hint = if app.store.portable {
        t("Modo portátil: tudo fica nesta pasta. Senhas guardadas só abrem neste computador.", "Portable mode: everything stays in this folder. Saved passwords only open on this computer.")
    } else {
        t("Para levar em um pen drive, crie uma pasta chamada “dados” ao lado do kitty.exe.", "To carry it on a USB stick, create a folder named “dados” next to kitty.exe.")
    };
    ui.add(egui::Label::new(muted(hint)).wrap());
    ui.label(RichText::new(app.store.dir.display().to_string()).monospace());
    if button(ui, icons::FOLDER_OPEN, t("Abrir pasta", "Open folder")).clicked() {
        let _ = std::fs::create_dir_all(&app.store.dir);
        let _ = open::that_detached(&app.store.dir);
    }
    ui.add_space(18.0);
    let hosts: Vec<String> = app.hosts.map.lock().unwrap().keys().cloned().collect();
    ui.label(strong(t("Servidores conhecidos", "Known servers"), 15.0));
    if hosts.is_empty() {
        ui.label(muted(t("Nenhum ainda.", "None yet.")));
    }
    for h in hosts {
        ui.horizontal(|ui| {
            ui.label(&h);
            if icon_button(ui, icons::TRASH, t("Esquecer este servidor", "Forget this server"), 28.0, false).clicked() {
                let mut m = app.hosts.map.lock().unwrap();
                m.remove(&h);
                let _ = app.store.save_hosts(&m);
            }
        });
    }
}

fn updates(app: &mut App, ui: &mut Ui) {
    heading(ui, t("Atualização", "Update"));
    let s = app.update.status();
    ui.label(strong(format!("KiTTY {}", update::VERSION), 16.0));
    match &s.latest {
        Some(r) => ui.add(egui::Label::new(r.compare()).wrap()),
        None => ui.label(muted(t("Compara a versão instalada com a última publicada no GitHub.", "Compares the installed version with the latest one published on GitHub."))),
    };
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        update_button(app, ui, true);
        if !s.busy() && s.step != Step::Installed && button(ui, icons::ARROW_CLOCKWISE, t("Verificar atualizações", "Check for updates")).clicked() {
            app.update.check();
        }
    });
    if let Some(e) = &s.error {
        ui.add_space(8.0);
        notice(ui, icons::WARNING, theme::c().danger, e);
    }
    ui.add_space(8.0);
    ui.add(egui::Label::new(muted(t(
        "O KiTTY consulta o GitHub ao abrir. Para instalar, o sistema pede a senha de administrador, e depois o programa reabre sozinho, a não ser que haja conexões abertas.",
        "KiTTY checks GitHub when it opens. To install, the system asks for the administrator password, and then the program reopens by itself, unless there are open connections.",
    ))).wrap());
}

/// Botão que acompanha a atualização: atualizar, andamento e reabrir.
pub fn update_button(app: &mut App, ui: &mut Ui, main: bool) {
    let s = app.update.status();
    let show = |ui: &mut Ui, icon: &str, text: &str| if main { primary(ui, text) } else { button(ui, icon, text) }.clicked();
    let busy = match s.step {
        Step::Checking => t("Verificando…", "Checking…"),
        Step::Downloading => t("Baixando…", "Downloading…"),
        Step::Installing => t("Instalando…", "Installing…"),
        Step::Installed => {
            if show(ui, icons::ARROW_CLOCKWISE, t("Reabrir agora", "Reopen now")) {
                app.actions.push(Action::Reopen);
            }
            return;
        }
        Step::Idle => {
            let Some(r) = s.latest.filter(|r| r.newer()) else { return };
            if r.installer.is_none() {
                ui.hyperlink_to(t("Ver a versão nova no GitHub", "See the new version on GitHub"), update::PAGE);
            } else if show(ui, icons::DOWNLOAD_SIMPLE, t("Atualizar", "Update")) {
                app.update.install(&app.store.dir);
            }
            return;
        }
    };
    ui.spinner();
    ui.label(busy);
}

fn about(ui: &mut Ui) {
    heading(ui, t("Sobre", "About"));
    ui.label(strong(concat!("KiTTY ", env!("CARGO_PKG_VERSION"), " · Rust"), 16.0));
    ui.add(egui::Label::new(t(
        "Reescrita em Rust, em português, inspirada no KiTTY 0.76 de Cyril Dupont, que por sua vez nasceu do PuTTY de Simon Tatham. Não é uma versão oficial de nenhum dos dois.",
        "A Rust rewrite inspired by KiTTY 0.76 by Cyril Dupont, itself born from Simon Tatham's PuTTY. It is not an official release of either.",
    )).wrap());
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.hyperlink_to("KiTTY", "https://www.9bis.com/kitty/");
        ui.hyperlink_to("PuTTY", "https://www.chiark.greenend.org.uk/~sgtatham/putty/");
    });
    ui.add_space(10.0);
    ui.add(egui::Label::new(muted(t(
        "Licença MIT. Usa russh, alacritty_terminal e egui; fontes IBM Plex Sans e JetBrains Mono; ícones Phosphor.",
        "MIT licence. Uses russh, alacritty_terminal and egui; IBM Plex Sans and JetBrains Mono fonts; Phosphor icons.",
    ))).wrap());
}
