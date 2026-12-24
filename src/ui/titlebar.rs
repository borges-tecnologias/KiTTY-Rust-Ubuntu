//! Barra de título própria: marca, abas e botões da janela.

use super::widgets::icon_button;
use crate::app::{Action, App, View};
use crate::i18n::t;
use crate::tab::State;
use crate::{icons, logo, theme};
use egui::viewport::ResizeDirection as Dir;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, FontId, Id, Rect, Sense, Stroke, Ui, ViewportCommand, WidgetInfo, Role};

pub const HEIGHT: f32 = 44.0;

/// Bordas para redimensionar, já que a janela não usa a moldura do sistema.
pub fn resize_edges(app: &App, ctx: &egui::Context) {
    if app.rolled.is_some() || app.fullscreen || ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let (r, m) = (ctx.viewport_rect(), 5.0);
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    if ctx.input(|i| i.pointer.any_down() && !i.pointer.any_pressed()) {
        return;
    }
    let (w, e, n, s) = (p.x < r.left() + m, p.x > r.right() - m, p.y < r.top() + m, p.y > r.bottom() - m);
    let (dir, cur) = match (n, s, w, e) {
        (true, _, true, _) => (Dir::NorthWest, CursorIcon::ResizeNwSe),
        (true, _, _, true) => (Dir::NorthEast, CursorIcon::ResizeNeSw),
        (_, true, true, _) => (Dir::SouthWest, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (Dir::SouthEast, CursorIcon::ResizeNwSe),
        (true, ..) => (Dir::North, CursorIcon::ResizeVertical),
        (_, true, ..) => (Dir::South, CursorIcon::ResizeVertical),
        (_, _, true, _) => (Dir::West, CursorIcon::ResizeHorizontal),
        (_, _, _, true) => (Dir::East, CursorIcon::ResizeHorizontal),
        _ => return,
    };
    ctx.output_mut(|o| o.cursor_icon = cur);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let c = theme::c();
    let full = ui.max_rect();
    let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    // Arrastar a barra move a janela; dois cliques maximizam.
    let drag = ui.interact(full, Id::unique("drag"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag.double_clicked() && app.rolled.is_none() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    // Botões da janela
    let mut x = full.right();
    let mut win_button = |ui: &mut Ui, icon: &str, tip: &str, close: bool| {
        x -= 46.0;
        let r = Rect::from_min_size(pos2(x, full.top()), vec2(46.0, HEIGHT));
        let resp = ui.interact(r, Id::unique(("win", tip.len(), icon)), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, tip));
        if resp.hovered() {
            ui.painter().rect_filled(r, 0.0, if close { Color32::from_rgb(0xC4, 0x2B, 0x35) } else { c.raised });
        }
        let color = if resp.hovered() { if close { Color32::WHITE } else { c.text } } else { c.muted };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(15.0), color);
        resp.clicked()
    };
    if win_button(ui, icons::X, t("Fechar", "Close"), true) {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
    let (icon, tip) = if maximized { (icons::COPY_SIMPLE, t("Restaurar", "Restore")) } else { (icons::SQUARE, t("Maximizar", "Maximize")) };
    if win_button(ui, icon, tip, false) && app.rolled.is_none() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
    if win_button(ui, icons::MINUS, t("Minimizar", "Minimize"), false) {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    let left = Rect::from_min_max(full.min + vec2(10.0, 0.0), pos2(x - 8.0, full.bottom()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if icon_button(ui, icons::SIDEBAR_SIMPLE, t("Mostrar ou esconder sessões (Ctrl+Shift+B)", "Show or hide sessions (Ctrl+Shift+B)"), 32.0, false).clicked() {
            app.settings.sidebar = !app.settings.sidebar;
        }
        // Início
        let home = matches!(app.view, View::Home);
        let (r, resp) = ui.allocate_exact_size(vec2(38.0, 32.0), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, home, t("Início", "Home")));
        if home || resp.hovered() {
            ui.painter().rect_filled(r, 7.0, if home { c.page } else { c.raised });
        }
        logo::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(20.0, 20.0)), c.accent, c.on_accent);
        if resp.on_hover_text(t("Início (Ctrl+Shift+T)", "Home (Ctrl+Shift+T)")).clicked() {
            app.view = View::Home;
        }
        ui.add_space(4.0);

        let room = ui.available_width() - 80.0;
        let n = app.tabs.len().max(1) as f32;
        let width = ((room - 4.0 * n) / n).clamp(44.0, 210.0);
        egui::ScrollArea::horizontal().max_width(room.max(60.0)).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| tabs(app, ui, width));
        if icon_button(ui, icons::PLUS, t("Nova conexão (Ctrl+Shift+T)", "New connection (Ctrl+Shift+T)"), 32.0, false).clicked() {
            app.view = View::Home;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let on = matches!(app.view, View::Settings);
            if icon_button(ui, icons::GEAR_SIX, t("Configurações (Ctrl+,)", "Settings (Ctrl+,)"), 32.0, on).clicked() {
                app.view = View::Settings;
            }
        });
    });
}

fn tabs(app: &mut App, ui: &mut Ui, width: f32) {
    let c = theme::c();
    let active = app.active_id();
    let mut go = None;
    let mut swap = None;
    let mut pending = Vec::new();
    let count = app.tabs.len();
    for (i, tab) in app.tabs.iter().enumerate() {
        let on = active == Some(tab.id);
        let (r, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, tab.label()));
        let hot = resp.hovered() || ui.rect_contains_pointer(r);
        if on || hot {
            ui.painter().rect_filled(r, 7.0, if on { c.page } else { c.raised });
        }
        let color = theme::TAGS[tab.session.color as usize % 8];
        if color != Color32::TRANSPARENT {
            ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + 10.0, r.bottom() - 3.0), vec2(r.width() - 20.0, 2.0)), 1.0, color);
        }
        let dot = pos2(r.left() + 15.0, r.center().y);
        if tab.needs_attention() {
            ui.painter().circle_filled(dot, 4.5, c.accent);
        } else {
            match &tab.state {
                State::Online(_) => { ui.painter().circle_filled(dot, 4.0, c.ok); }
                State::Connecting => { ui.painter().circle_stroke(dot, 3.5, Stroke::new(1.8, c.accent_text)); }
                State::Ended(f) => { ui.painter().circle_stroke(dot, 3.5, Stroke::new(1.5, if f.error { c.danger } else { c.muted })); }
            }
        }
        let close = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(20.0, 20.0));
        let show_x = (on || hot) && width > 70.0;
        let text_right = if show_x { close.left() - 4.0 } else { r.right() - 8.0 };
        let clip = Rect::from_min_max(pos2(r.left() + 27.0, r.top()), pos2(text_right, r.bottom()));
        if clip.width() > 8.0 {
            let mut job = egui::text::LayoutJob::simple_singleline(tab.label(), FontId::proportional(13.5), if on || tab.unseen { c.text } else { c.muted });
            job.wrap = egui::text::TextWrapping::truncate_at_width(clip.width());
            let g = ui.painter().layout_job(job);
            ui.painter().galley(pos2(clip.left(), r.center().y - g.size().y / 2.0), g, c.text);
        }
        let mut closed = resp.middle_clicked();
        if show_x {
            let x = ui.interact(close, Id::unique(("close", tab.id)), Sense::click());
            x.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Fechar aba", "Close tab")));
            if x.hovered() {
                ui.painter().rect_filled(close, 5.0, c.hover);
            }
            ui.painter().text(close.center(), Align2::CENTER_CENTER, icons::X, FontId::proportional(12.0), if x.hovered() { c.text } else { c.muted });
            closed |= x.clicked();
        }
        if closed {
            app.actions.push(Action::CloseTab(tab.id));
        } else if resp.clicked() || resp.drag_started() {
            go = Some(tab.id);
        }
        if resp.dragged() {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                if p.x > r.right() + 12.0 && i + 1 < count {
                    swap = Some((i, i + 1));
                } else if p.x < r.left() - 12.0 && i > 0 {
                    swap = Some((i, i - 1));
                }
            }
        }
        let saved = app.sessions.iter().find(|s| s.id == tab.session.id);
        let complete = saved.is_some_and(|s| !s.password.is_empty() || tab.password.is_none());
        let connecting = matches!(tab.state, State::Connecting);
        let mut chosen = None;
        resp.context_menu(|ui| {
            ui.set_min_width(230.0);
            let label = if saved.is_none() {
                t("Salvar Favorito", "Save Favourite")
            } else if complete {
                t("Já está nos favoritos", "Already a favourite")
            } else {
                t("Guardar a senha no favorito", "Store password in favourite")
            };
            if ui.add_enabled(!complete && !connecting, egui::Button::new(format!("{}  {label}", icons::STAR))).clicked() {
                chosen = Some(Action::Favorite(tab.id));
            }
            if let Some(s) = saved {
                if ui.button(format!("{}  {}", icons::PENCIL_SIMPLE, t("Editar favorito", "Edit favourite"))).clicked() {
                    chosen = Some(Action::Edit(s.id));
                }
            }
            ui.separator();
            if ui.button(format!("{}  {}", icons::COPY, t("Duplicar aba", "Duplicate tab"))).clicked() {
                chosen = Some(Action::Connect(tab.session.clone(), tab.password.clone()));
            }
            if ui.button(format!("{}  {}", icons::ARROW_CLOCKWISE, t("Reiniciar sessão", "Restart session"))).clicked() {
                chosen = Some(Action::Reconnect(tab.id));
            }
            ui.separator();
            if ui.button(format!("{}  {}", icons::X, t("Fechar aba", "Close tab"))).clicked() {
                chosen = Some(Action::CloseTab(tab.id));
            }
            if count > 1 && ui.button(t("Fechar as outras desconectadas", "Close other disconnected tabs")).clicked() {
                chosen = Some(Action::CloseOthers(tab.id));
            }
        });
        pending.extend(chosen);
        let mut tip = tab.session.address();
        if let Some(title) = &tab.title {
            tip = format!("{tip}\n{title}");
        }
        resp.on_hover_text(tip);
    }
    app.actions.extend(pending);
    if let Some(id) = go {
        app.goto_tab(id);
    }
    if let Some((a, b)) = swap {
        app.tabs.swap(a, b);
    }
}
