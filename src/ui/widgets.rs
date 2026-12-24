//! Peças de interface reaproveitadas nas telas.

use crate::icons;
use crate::theme::{bold, c};
use egui::{pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, Role};

pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, bold())).color(c().text)
}
pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.5).color(c().muted)
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    ui.scope(|ui| {
        let v = &mut ui.visuals_mut().widgets;
        for (w, fill) in [(&mut v.inactive, c().accent), (&mut v.hovered, c().accent_hover), (&mut v.active, c().accent)] {
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke.color = c().on_accent;
        }
        ui.add(egui::Button::new(RichText::new(text).font(FontId::new(14.0, bold()))).min_size(vec2(0.0, 34.0)))
    })
    .inner
}

pub fn button(ui: &mut Ui, icon: &str, text: &str) -> Response {
    let label = if icon.is_empty() { text.to_string() } else { format!("{icon}  {text}") };
    ui.add(egui::Button::new(label).min_size(vec2(0.0, 34.0)))
}

pub fn danger(ui: &mut Ui, text: &str) -> Response {
    ui.scope(|ui| {
        let v = &mut ui.visuals_mut().widgets;
        for w in [&mut v.inactive, &mut v.hovered, &mut v.active] {
            w.fg_stroke.color = c().danger;
        }
        ui.add(egui::Button::new(text).min_size(vec2(0.0, 34.0)))
    })
    .inner
}

/// Botão quadrado só com ícone; a dica também serve de nome acessível.
pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str, size: f32, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, tip));
    let fill = if r.is_pointer_button_down_on() || r.hovered() { c().hover } else if on { c().raised } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, 7.0, fill);
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 7.0, Stroke::new(1.5, c().accent_text), StrokeKind::Inside);
    }
    let color = if !ui.is_enabled() { c().muted.gamma_multiply(0.5) } else if on { c().accent_text } else if r.hovered() { c().text } else { c().muted };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon, FontId::proportional(size * 0.56), color);
    if tip.is_empty() { r } else { r.on_hover_text(tip) }
}

pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (rect, mut r) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, name));
    let k = ui.ctx().animate_bool_responsive(r.id, *on);
    let mix = |a: Color32, b: Color32| a.lerp_to_gamma(b, k);
    let p = ui.painter();
    p.rect(rect, 12.0, mix(c().raised, c().accent), Stroke::new(1.0, mix(c().muted.gamma_multiply(0.7), c().accent)), StrokeKind::Inside);
    p.circle_filled(pos2(egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, k), rect.center().y), 7.5, mix(c().muted, c().on_accent));
    if r.has_focus() {
        p.rect_stroke(rect.expand(3.0), 15.0, Stroke::new(1.5, c().accent_text), StrokeKind::Inside);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Escolha entre poucas opções lado a lado.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let font = FontId::proportional(13.5);
    let widths: Vec<f32> = options.iter().map(|o| ui.painter().layout_no_wrap(o.1.to_string(), font.clone(), c().text).size().x + 26.0).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 6.0, 34.0), Sense::hover());
    ui.painter().rect(rect, 8.0, c().field, Stroke::new(1.0, c().line), StrokeKind::Inside);
    let mut x = rect.left() + 3.0;
    let mut changed = false;
    for (i, (v, label)) in options.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(widths[i], 28.0));
        x += widths[i];
        let r = ui.interact(cell, ui.scope_id().with(("seg", rect.left() as i32, rect.top() as i32, i)), Sense::click());
        let on = *value == *v;
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *label));
        if on {
            ui.painter().rect_filled(cell, 6.0, c().hover);
        }
        if r.has_focus() {
            ui.painter().rect_stroke(cell, 6.0, Stroke::new(1.5, c().accent_text), StrokeKind::Inside);
        }
        let color = if on { c().text } else if r.hovered() { c().text } else { c().muted };
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, label, font.clone(), color);
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// Linha de preferência: nome e explicação à esquerda, controle à direita.
pub fn row(ui: &mut Ui, label: &str, hint: &str, add: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let col = (w * 0.52).min(380.0);
    let name = ui.painter().layout(label.into(), FontId::proportional(14.0), c().text, col);
    let hint = (!hint.is_empty()).then(|| ui.painter().layout(hint.into(), FontId::proportional(12.5), c().muted, col));
    let text_h = name.size().y + hint.as_ref().map(|g| g.size().y + 2.0).unwrap_or(0.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, (text_h + 22.0).max(54.0)), Sense::hover());
    let mut y = rect.center().y - text_h / 2.0;
    let h = name.size().y;
    ui.painter().galley(pos2(rect.left(), y), name, c().text);
    y += h + 2.0;
    if let Some(g) = hint {
        ui.painter().galley(pos2(rect.left(), y), g, c().muted);
    }
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, c().line));
    let right = rect.with_min_x(rect.left() + col + 12.0);
    ui.scope_builder(egui::UiBuilder::new().id_salt(label).max_rect(right).layout(Layout::right_to_left(Align::Center)), add);
}

pub fn slider<T: egui::emath::Numeric>(ui: &mut Ui, value: &mut T, range: std::ops::RangeInclusive<T>, step: f64, suffix: &str) -> Response {
    ui.scope(|ui| {
        let accent = c().accent;
        ui.visuals_mut().selection.bg_fill = accent;
        ui.spacing_mut().slider_width = 170.0;
        ui.spacing_mut().interact_size.y = 22.0;
        let v = &mut ui.visuals_mut().widgets;
        for w in [&mut v.inactive, &mut v.hovered, &mut v.active] {
            w.fg_stroke = Stroke::new(2.0, accent);
        }
        ui.add(egui::Slider::new(value, range).step_by(step).suffix(suffix).show_value(false).handle_shape(egui::style::HandleShape::Circle))
    })
    .inner
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(strong(text, 22.0));
    ui.add_space(8.0);
}

pub fn edit<'a>(text: &'a mut String) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text).margin(Margin::symmetric(10, 8))
}

/// Campo com rótulo em cima.
pub fn field(ui: &mut Ui, label: &str, width: f32, hint: &str, text: &mut String) -> Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let l = ui.label(muted(label));
        ui.add(edit(text).desired_width(width).hint_text(muted(hint))).labelled_by(l.id)
    })
    .inner
}

pub fn password_field(ui: &mut Ui, label: &str, width: f32, hint: &str, text: &mut String) -> Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let l = ui.label(muted(label));
        ui.add(edit(text).password(true).desired_width(width).hint_text(muted(hint))).labelled_by(l.id)
    })
    .inner
}

pub fn port_field(ui: &mut Ui, label: &str, port: &mut u16) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        let l = ui.add(egui::Label::new(muted(label)).extend());
        let id = ui.scope_id().with(("port", label));
        let mut text = ui.data(|d| d.get_temp::<String>(id)).filter(|t| t.parse().unwrap_or(0) == *port).unwrap_or_else(|| port.to_string());
        if ui.add(edit(&mut text).desired_width(64.0)).labelled_by(l.id).changed() {
            text.retain(|ch| ch.is_ascii_digit());
            *port = text.parse().unwrap_or(if text.is_empty() { 0 } else { *port });
            ui.data_mut(|d| d.insert_temp(id, text));
        }
    });
}

pub fn check(ui: &mut Ui, on: &mut bool, label: &str, hint: &str) {
    ui.horizontal(|ui| {
        toggle(ui, on, label);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if hint.is_empty() {
                ui.add_space(3.0);
            }
            let r = ui.add(egui::Label::new(RichText::new(label).color(c().text)).sense(Sense::click()));
            if r.clicked() {
                *on = !*on;
            }
            if !hint.is_empty() {
                ui.label(muted(hint));
            }
        });
    });
}

/// Aviso com ícone, para erros e atenções.
pub fn notice(ui: &mut Ui, icon: &str, color: Color32, text: &str) {
    egui::Frame::new().fill(color.gamma_multiply(0.13)).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.label(RichText::new(icon).size(17.0).color(color));
            ui.add(egui::Label::new(RichText::new(text).color(c().text)).wrap());
        });
    });
}

/// Caixa de diálogo. Devolve `true` se a pessoa apertou Esc.
pub fn dialog<R>(ctx: &egui::Context, id: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let frame = egui::Frame::new()
        .fill(c().page)
        .stroke(Stroke::new(1.0, c().line))
        .corner_radius(CornerRadius::same(12))
        .shadow(ctx.global_style().visuals.window_shadow)
        .inner_margin(Margin::same(22));
    let r = egui::Modal::new(egui::Id::unique(id)).frame(frame).backdrop_color(Color32::from_black_alpha(120)).show(ctx, |ui| {
        ui.set_width(width);
        add(ui)
    });
    (r.inner, ctx.input(|i| i.key_pressed(egui::Key::Escape)))
}

pub fn actions(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(12.0);
    ui.with_layout(Layout::right_to_left(Align::Center), add);
}

/// Item de menu lateral das telas de configuração.
pub fn nav_item(ui: &mut Ui, icon: &str, label: &str, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    if on || r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, 7.0, if on { c().raised } else { c().raised.gamma_multiply(0.5) });
    }
    let color = if on { c().accent_text } else { c().muted };
    ui.painter().text(pos2(rect.left() + 20.0, rect.center().y), Align2::CENTER_CENTER, icon, FontId::proportional(17.0), color);
    ui.painter().text(pos2(rect.left() + 38.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), if on || r.hovered() { c().text } else { c().muted });
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn bytes(n: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1000.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{n} B") } else { format!("{v:.1} {}", units[i]).replace('.', crate::i18n::t(",", ".")) }
}

pub const CHEVRON: [&str; 2] = [icons::CARET_RIGHT, icons::CARET_DOWN];
