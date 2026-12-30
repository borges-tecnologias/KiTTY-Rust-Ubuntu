//! Tela inicial: conexão rápida e sessões recentes.

use super::widgets::*;
use crate::app::{Action, App};
use crate::config::{now, Protocol};
use crate::i18n::{t, tf};
use crate::{icons, logo, theme};
use egui::{pos2, vec2, Align2, Color32, FontId, Margin, Sense, Stroke, Ui, WidgetInfo, Role};

pub fn show(app: &mut App, ui: &mut Ui) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let w = (ui.available_width() - 48.0).min(660.0);
        let side = ((ui.available_width() - w) / 2.0).floor() as i8 as f32;
        let side = side.max((ui.available_width() - w) / 2.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                ui.add_space(48.0);
                content(app, ui, w);
                ui.add_space(32.0);
            });
        });
    });
}

/// Faixa de versão nova.
fn update_band(app: &mut App, ui: &mut Ui, w: f32) {
    let s = app.update.status();
    let Some(r) = s.latest.filter(|r| r.newer()) else { return };
    let c = theme::c();
    egui::Frame::new().fill(c.side).stroke(Stroke::new(1.0, c.line)).corner_radius(10.0).inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_width(w - 30.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(w - 30.0 - 200.0);
                ui.label(strong(t("Há uma versão nova do KiTTY", "There is a new version of KiTTY"), 15.0));
                ui.add(egui::Label::new(muted(r.compare())).wrap());
            });
            super::settings::update_button(app, ui, false);
        });
        if let Some(e) = &s.error {
            ui.add(egui::Label::new(egui::RichText::new(e).color(c.danger)).wrap());
        }
    });
    ui.add_space(16.0);
}

fn content(app: &mut App, ui: &mut Ui, w: f32) {
    let c = theme::c();
    update_band(app, ui, w);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        logo::paint(ui.painter(), r, c.accent, c.on_accent);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(strong(t("Conectar a um servidor", "Connect to a server"), 24.0));
            ui.label(muted(t("Digite o endereço ou abra uma sessão salva.", "Type an address or open a saved session.")));
        });
    });
    ui.add_space(14.0);

    let q = &mut app.quick;
    let before = q.protocol;
    let mut p = q.protocol;
    segmented(ui, &mut p, &Protocol::ALL.map(|p| (p, p.label())));
    if p != before {
        q.protocol = p;
        q.port = p.default_port();
        app.quick_target.clear();
    }
    ui.add_space(4.0);
    let mut go = false;
    let mut save = false;
    let gap = 10.0;
    if p == Protocol::Serial {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            serial_port(ui, &mut app.quick_target, w - 150.0 - 98.0 - 2.0 * gap);
            baud(ui, &mut app.quick.baud, 150.0);
            go = connect_button(ui);
        });
    } else {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let hint = if p == Protocol::Ssh { t("usuario@servidor", "user@server") } else { t("servidor ou IP", "server or IP") };
            let r = field(ui, t("Endereço", "Address"), w - 64.0 - 98.0 - 2.0 * gap, hint, &mut app.quick_target);
            go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            port_field(ui, t("Porta", "Port"), &mut app.quick.port);
            go |= connect_button(ui);
        });
    }
    ui.horizontal(|ui| {
        let link = ui.link(format!("{}  {}", icons::FLOPPY_DISK, t("Configurar e salvar como sessão", "Set up and save as a session")));
        save = link.clicked();
    });
    if go || save {
        let mut s = app.quick.clone();
        s.parse_target(&app.quick_target);
        if s.protocol == Protocol::Serial {
            s.host = app.quick_target.trim().to_string();
        }
        if save {
            app.view = crate::app::View::Editor(Box::new(super::editor::Editor::new(s)));
        } else if s.host.is_empty() {
            app.toast(t("Informe o endereço do servidor", "Enter the server address"), true);
        } else {
            app.actions.push(Action::Connect(s, None));
        }
    }

    ui.add_space(26.0);
    let mut recent: Vec<_> = app.sessions.iter().filter(|s| s.last_used > 0).cloned().collect();
    recent.sort_by_key(|s| std::cmp::Reverse(s.last_used));
    recent.truncate(6);
    if app.sessions.is_empty() {
        egui::Frame::new().fill(c.side).stroke(Stroke::new(1.0, c.line)).corner_radius(10.0).inner_margin(Margin::same(18)).show(ui, |ui| {
            ui.set_width(w - 38.0);
            ui.label(strong(t("Já usa KiTTY ou PuTTY?", "Already using KiTTY or PuTTY?"), 16.0));
            ui.label(muted(t("Traga suas sessões para cá. As originais continuam onde estão.", "Bring your sessions here. The originals stay where they are.")));
            ui.add_space(6.0);
            ui.horizontal(|ui| super::settings::import_buttons(app, ui));
        });
    } else if !recent.is_empty() {
        ui.label(strong(t("Recentes", "Recent"), 16.0));
        ui.add_space(2.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for s in recent {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 50.0), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, s.title()));
            if resp.hovered() || resp.has_focus() {
                ui.painter().rect_filled(r, 8.0, c.raised);
            }
            let tag = theme::TAGS[s.color as usize % 8];
            let icon = if s.protocol == Protocol::Serial { icons::USB } else { icons::HARD_DRIVES };
            ui.painter().text(pos2(r.left() + 24.0, r.center().y), Align2::CENTER_CENTER, icon, FontId::proportional(20.0), if tag == Color32::TRANSPARENT { c.muted } else { tag });
            ui.painter().text(pos2(r.left() + 48.0, r.top() + 17.0), Align2::LEFT_CENTER, s.title(), FontId::proportional(14.5), c.text);
            ui.painter().text(pos2(r.left() + 48.0, r.top() + 35.0), Align2::LEFT_CENTER, format!("{}  {}", s.protocol.label(), s.address()), FontId::proportional(12.5), c.muted);
            ui.painter().text(pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, ago(s.last_used), FontId::proportional(12.5), c.muted);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.actions.push(Action::OpenSaved(s.id));
            }
        }
    }
}

fn connect_button(ui: &mut Ui) -> bool {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(muted(" "));
        ui.set_width(98.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| primary(ui, t("Conectar", "Connect")).clicked()).inner
    })
    .inner
}

pub fn serial_port(ui: &mut Ui, port: &mut String, width: f32) {
    let ports = {
        let id = egui::Id::unique("serial-ports");
        let t = ui.input(|i| i.time);
        let cached = ui.data(|d| d.get_temp::<(f64, Vec<String>)>(id)).filter(|c| t - c.0 < 3.0);
        match cached {
            Some(c) => c.1,
            None => {
                let v = crate::conn::serial::ports();
                ui.data_mut(|d| d.insert_temp(id, (t, v.clone())));
                v
            }
        }
    };
    if port.is_empty() {
        if let Some(p) = ports.first() {
            *port = p.clone();
        }
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        field(ui, t("Porta serial", "Serial port"), width - 40.0, "COM3", port);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(muted(" "));
            let b = icon_button(ui, icons::CARET_DOWN, t("Portas encontradas", "Ports found"), 34.0, true);
            egui::Popup::menu(&b).show(|ui| {
                if ports.is_empty() {
                    ui.label(muted(t("Nenhuma porta encontrada", "No ports found")));
                }
                for p in ports {
                    if ui.button(&p).clicked() {
                        *port = p;
                    }
                }
            });
        });
    });
}

pub fn baud(ui: &mut Ui, value: &mut u32, width: f32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(muted(t("Velocidade", "Speed")));
        ui.spacing_mut().interact_size.y = 34.0;
        egui::ComboBox::from_id_salt("baud").width(width).selected_text(value.to_string()).show_ui(ui, |ui| {
            for b in [1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600] {
                ui.selectable_value(value, b, b.to_string());
            }
        });
    });
}

pub fn ago(at: u64) -> String {
    let s = now().saturating_sub(at);
    match s {
        0..=59 => t("agora", "just now").into(),
        60..=3599 => tf("há {} min", "{} min ago", s / 60),
        3600..=86399 => tf("há {} h", "{} h ago", s / 3600),
        86400..=172799 => t("ontem", "yesterday").into(),
        _ => tf("há {} dias", "{} days ago", s / 86400),
    }
}
