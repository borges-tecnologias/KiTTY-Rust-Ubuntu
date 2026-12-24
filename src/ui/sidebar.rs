//! Lista de sessões salvas, com pastas e busca.

use super::widgets::*;
use crate::app::{Action, App, Dialog};
use crate::config::Session;
use crate::i18n::t;
use crate::{icons, theme};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Ui, WidgetInfo, Role};
use std::collections::BTreeMap;

/// Compara sem diferenciar maiúsculas nem acentos comuns do português.
pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ô' | 'õ' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

pub fn matches(s: &Session, query: &str) -> bool {
    let hay = fold(&format!("{} {} {} {} {}", s.name, s.host, s.user, s.folder, s.notes));
    fold(query).split_whitespace().all(|w| hay.contains(w))
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let c = theme::c();
    ui.spacing_mut().item_spacing.y = 4.0;
    let hint = format!("{}  {}", icons::MAGNIFYING_GLASS, t("Buscar sessão", "Search sessions"));
    let r = ui.add(edit(&mut app.search).desired_width(f32::INFINITY).hint_text(muted(hint)));
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(6.0);

    egui::Panel::bottom("side-new").frame(egui::Frame::new()).show_separator_line(false).show(ui, |ui| {
        ui.add_space(8.0);
        let b = egui::Button::new(format!("{}  {}", icons::PLUS, t("Nova sessão", "New session"))).min_size(vec2(ui.available_width(), 36.0));
        if ui.add(b).on_hover_text("Ctrl+Shift+N").clicked() {
            app.actions.push(Action::New);
        }
    });

    let searching = !app.search.trim().is_empty();
    let mut groups: BTreeMap<String, Vec<Session>> = BTreeMap::new();
    for s in app.sessions.iter().filter(|s| !searching || matches(s, &app.search)) {
        groups.entry(s.folder.trim().to_string()).or_default().push(s.clone());
    }
    if enter {
        if let Some(s) = groups.values().flatten().min_by_key(|s| fold(&s.title())) {
            app.actions.push(Action::OpenSaved(s.id));
        }
    }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        if groups.is_empty() {
            ui.add_space(12.0);
            let text = if searching { t("Nenhuma sessão encontrada.", "No sessions found.") } else { t("As sessões que você salvar aparecem aqui.", "Sessions you save appear here.") };
            ui.add(egui::Label::new(muted(text)).wrap());
        }
        for (folder, mut list) in groups {
            list.sort_by_key(|s| fold(&s.title()));
            let mut open = true;
            if !folder.is_empty() {
                open = searching || !app.collapsed.contains(&folder);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::DisclosureTriangle, true, open, &folder));
                let color = if resp.hovered() { c.text } else { c.muted };
                ui.painter().text(pos2(r.left() + 8.0, r.center().y), Align2::CENTER_CENTER, CHEVRON[open as usize], FontId::proportional(12.0), color);
                ui.painter().text(pos2(r.left() + 26.0, r.center().y), Align2::CENTER_CENTER, if open { icons::FOLDER_OPEN } else { icons::FOLDER }, FontId::proportional(15.0), color);
                ui.painter().with_clip_rect(r.with_max_x(r.right() - 26.0)).text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, &folder, FontId::proportional(13.0), color);
                ui.painter().text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, list.len().to_string(), FontId::proportional(12.0), c.muted);
                if resp.clicked() && !app.collapsed.remove(&folder) {
                    app.collapsed.insert(folder.clone());
                }
            }
            if open {
                for s in &list {
                    item(app, ui, s, if folder.is_empty() { 0.0 } else { 14.0 });
                }
            }
        }
    });
}

fn item(app: &mut App, ui: &mut Ui, s: &Session, indent: f32) {
    let c = theme::c();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    let r = r.with_min_x(r.left() + indent);
    let selected = app.selected == Some(s.id);
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, s.title()));
    let hot = ui.rect_contains_pointer(r) && ui.is_enabled();
    if selected || hot || resp.has_focus() {
        ui.painter().rect_filled(r, 7.0, if selected { c.raised } else { c.raised.gamma_multiply(0.55) });
    }
    let color = theme::TAGS[s.color as usize % 8];
    if color != Color32::TRANSPARENT {
        ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + 3.0, r.top() + 11.0), vec2(3.0, 24.0)), 1.5, color);
    }
    let clip = ui.painter().with_clip_rect(r.with_max_x(r.right() - if hot { 40.0 } else { 6.0 }).intersect(ui.clip_rect()));
    clip.text(pos2(r.left() + 13.0, r.top() + 16.0), Align2::LEFT_CENTER, s.title(), FontId::proportional(14.0), c.text);
    clip.text(pos2(r.left() + 13.0, r.top() + 33.0), Align2::LEFT_CENTER, s.address(), FontId::proportional(12.0), c.muted);
    let mut connect = resp.double_clicked() || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
    if hot {
        let b = Rect::from_center_size(pos2(r.right() - 21.0, r.center().y), vec2(28.0, 28.0));
        let p = ui.interact(b, ui.scope_id().with(("play", s.id)), Sense::click());
        p.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Conectar", "Connect")));
        ui.painter().rect_filled(b, 7.0, if p.hovered() { c.accent } else { c.hover });
        ui.painter().text(b.center(), Align2::CENTER_CENTER, icons::PLAY, FontId::proportional(14.0), if p.hovered() { c.on_accent } else { c.text });
        connect |= p.on_hover_text(t("Conectar", "Connect")).clicked();
    }
    if resp.clicked() {
        app.selected = Some(s.id);
        resp.request_focus();
    }
    if connect {
        app.actions.push(Action::OpenSaved(s.id));
    }
    if !s.notes.trim().is_empty() {
        resp.clone().on_hover_text(s.notes.trim());
    }
    resp.context_menu(|ui| {
        ui.set_min_width(180.0);
        if ui.button(format!("{}  {}", icons::PLAY, t("Conectar", "Connect"))).clicked() {
            app.actions.push(Action::OpenSaved(s.id));
        }
        if ui.button(format!("{}  {}", icons::PENCIL_SIMPLE, t("Editar", "Edit"))).clicked() {
            app.actions.push(Action::Edit(s.id));
        }
        if ui.button(format!("{}  {}", icons::COPY, t("Duplicar", "Duplicate"))).clicked() {
            app.actions.push(Action::Duplicate(s.id));
        }
        ui.separator();
        if ui.button(RichText::new(format!("{}  {}", icons::TRASH, t("Excluir", "Delete"))).color(c.danger)).clicked() {
            app.dialog = Some(Dialog::DeleteSession(s.id));
        }
    });
}
