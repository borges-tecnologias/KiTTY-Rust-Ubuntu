//! Desenha o terminal e trata teclado, mouse, seleção e rolagem.

use super::keys::{encode_key, encode_mouse, encode_paste, encode_text};
use crate::config::Settings;
use crate::term::{Emulator, Size};
use crate::theme::{c, mono_bold, Palette};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use egui::{pos2, vec2, Color32, Event, EventFilter, FontFamily, FontId, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

#[derive(Default)]
pub struct ViewState {
    pub selecting: bool,
    pub wheel: f32,
    pub mouse_cell: Option<(usize, usize)>,
    pub want_focus: bool,
}

#[derive(Default)]
pub struct Output {
    pub text: Vec<String>,
    pub data: Vec<Vec<u8>>,
    pub resize: Option<Size>,
    /// Texto da área de transferência a colar.
    pub paste: Option<String>,
    pub request_paste: bool,
    pub copy: Option<String>,
    pub open: Option<String>,
    pub menu: Option<Pos2>,
}

pub struct Cell {
    pub w: f32,
    pub h: f32,
    spacing: f32,
    font: f32,
}

fn metrics(ui: &Ui, s: &Settings) -> Cell {
    let ppp = ui.ctx().pixels_per_point();
    let font = FontId::monospace(s.term_size);
    let (adv, rh) = ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
    // Células com número inteiro de pixels: texto nítido e sem frestas.
    let w = (adv * ppp).round().max(1.0) / ppp;
    let h = (s.term_size * s.term_line_height * ppp).round().max(1.0) / ppp;
    let _ = rh;
    Cell { w, h, spacing: w - adv, font: s.term_size }
}

fn resolve(color: Color, p: &Palette, custom: &alacritty_terminal::term::color::Colors) -> Color32 {
    let conv = |r: alacritty_terminal::vte::ansi::Rgb| Color32::from_rgb(r.r, r.g, r.b);
    match color {
        Color::Spec(r) => conv(r),
        Color::Indexed(i) => custom[i as usize].map(conv).unwrap_or_else(|| p.indexed(i)),
        Color::Named(n) => {
            let i = n as usize;
            if let Some(r) = custom[i] {
                return conv(r);
            }
            match n {
                NamedColor::Foreground | NamedColor::BrightForeground => p.fg,
                NamedColor::Background => p.bg,
                NamedColor::Cursor => p.cursor,
                NamedColor::DimForeground => p.fg.gamma_multiply(0.66),
                _ if i < 16 => p.ansi[i],
                _ => p.ansi[(i - NamedColor::DimBlack as usize).min(7)].gamma_multiply(0.66),
            }
        }
    }
}

/// Acha o endereço web sob a coluna, na linha dada.
fn url_at(line: &[char], col: usize) -> Option<(usize, usize, String)> {
    let stop = |ch: char| ch.is_whitespace() || ch.is_control() || "\"'<>`{}|\\^│".contains(ch);
    if col >= line.len() || stop(line[col]) {
        return None;
    }
    let a = (0..=col).rev().take_while(|&i| !stop(line[i])).last()?;
    let b = (col..line.len()).take_while(|&i| !stop(line[i])).last()? + 1;
    let word: String = line[a..b].iter().collect();
    let at = word.find("https://").or_else(|| word.find("http://"))?;
    let start = a + word[..at].chars().count();
    let mut url = word[at..].trim_end_matches(['.', ',', ';', ':', '!', '?', ']']).to_string();
    while url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
        url.pop();
    }
    let end = start + url.chars().count();
    (col >= start && col < end).then_some((start, end, url))
}

pub fn show(ui: &mut Ui, id: egui::Id, emu: &mut Emulator, view: &mut ViewState, s: &Settings, pal: &Palette, locked: bool, online: bool) -> Output {
    let mut out = Output::default();
    let full = ui.available_rect_before_wrap();
    let r = ui.interact(full, id, Sense::click_and_drag());
    ui.advance_cursor_after_rect(full);
    let cell = metrics(ui, s);
    let ppp = ui.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let area = Rect::from_min_max(pos2(snap(full.left() + 12.0), snap(full.top() + 8.0)), full.max - vec2(14.0, 6.0));
    let size = Size {
        cols: ((area.width() / cell.w) as u16).clamp(2, 1000),
        rows: ((area.height() / cell.h) as u16).clamp(1, 500),
    };
    if emu.term.columns() != size.cols as usize || emu.term.screen_lines() != size.rows as usize {
        emu.term.resize(size);
        out.resize = Some(size);
    }

    if view.want_focus || r.clicked() || r.secondary_clicked() || r.drag_started() {
        r.request_focus();
        view.want_focus = false;
    }
    let focused = r.has_focus();
    if focused {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
    }

    let mode = *emu.term.mode();
    let mods = ui.input(|i| i.modifiers);
    if focused && !locked {
        keyboard(ui, emu, s, mode, &mut out);
    }
    if !out.text.is_empty() || !out.data.is_empty() {
        emu.term.scroll_display(Scroll::Bottom);
        emu.term.selection = None;
    }
    mouse(ui, &r, area, &cell, emu, view, s, mode, &mods, locked, &mut out);
    paint(ui, full, area, &cell, emu, pal, focused, online, s, &r, &mods, &mut out);
    scrollbar(ui, full, emu, id);
    out
}

fn keyboard(ui: &Ui, emu: &mut Emulator, s: &Settings, mode: TermMode, out: &mut Output) {
    let events = ui.input(|i| i.events.clone());
    let now = ui.input(|i| i.modifiers);
    for e in events {
        match e {
            Event::Text(t) => out.text.push(encode_text(&t, &now)),
            Event::Ime(egui::ImeEvent::Commit(t)) => out.text.push(t),
            Event::Copy => {
                let sel = emu.term.selection_to_string().filter(|t| !t.is_empty());
                let wants = now.shift || (s.windows_clipboard_keys && !s.copy_on_select && sel.is_some());
                if wants {
                    out.copy = sel;
                } else {
                    out.data.push(vec![0x03]);
                }
            }
            Event::Cut => out.data.push(vec![0x18]),
            Event::Paste(t) => {
                if now.shift || s.windows_clipboard_keys {
                    out.paste = Some(t);
                } else {
                    out.data.push(vec![0x16]);
                }
            }
            Event::Key { key, pressed: true, modifiers: m, .. } => {
                if m.shift && !m.ctrl && matches!(key, Key::PageUp | Key::PageDown) && !mode.contains(TermMode::ALT_SCREEN) {
                    emu.term.scroll_display(if key == Key::PageUp { Scroll::PageUp } else { Scroll::PageDown });
                    continue;
                }
                if m.ctrl && m.shift && key == Key::V {
                    out.request_paste = true;
                    continue;
                }
                if m.ctrl && m.shift && key == Key::C {
                    out.copy = emu.term.selection_to_string().filter(|t| !t.is_empty());
                    continue;
                }
                // Ctrl+Shift+letra é reservado aos atalhos do programa.
                if m.ctrl && m.shift && key.name().len() == 1 {
                    continue;
                }
                if let Some(b) = encode_key(key, &m, mode) {
                    out.data.push(b);
                }
            }
            _ => {}
        }
    }
}

fn cell_at(p: Pos2, area: Rect, cell: &Cell, emu: &Emulator) -> (Point, Side, usize, usize) {
    let x = ((p.x - area.left()) / cell.w).max(0.0);
    let y = ((p.y - area.top()) / cell.h).max(0.0);
    let col = (x as usize).min(emu.term.columns() - 1);
    let row = (y as usize).min(emu.term.screen_lines() - 1);
    let side = if x as usize > col || x.fract() > 0.5 { Side::Right } else { Side::Left };
    (Point::new(Line(row as i32 - emu.term.grid().display_offset() as i32), Column(col)), side, col, row)
}

#[allow(clippy::too_many_arguments)]
fn mouse(ui: &Ui, r: &egui::Response, area: Rect, cell: &Cell, emu: &mut Emulator, view: &mut ViewState, s: &Settings, mode: TermMode, mods: &Modifiers, locked: bool, out: &mut Output) {
    let reporting = mode.intersects(TermMode::MOUSE_MODE) && !mods.shift && !locked;
    let events = ui.input(|i| i.events.clone());
    let hovered = r.hovered() || r.dragged();
    for e in &events {
        match e {
            Event::PointerButton { pos, button, pressed, modifiers } if hovered || view.selecting => {
                let (pt, side, col, row) = cell_at(*pos, area, cell, emu);
                if reporting && !view.selecting {
                    let b = match button {
                        PointerButton::Primary => 0,
                        PointerButton::Middle => 1,
                        PointerButton::Secondary => 2,
                        _ => continue,
                    };
                    out.data.extend(encode_mouse(b, col, row, *pressed, modifiers, mode));
                    view.mouse_cell = Some((col, row));
                    continue;
                }
                match (button, pressed) {
                    (PointerButton::Primary, true) if modifiers.ctrl => {}
                    (PointerButton::Primary, true) => {
                        let clicks = if ui.input(|i| i.pointer.button_triple_clicked(PointerButton::Primary)) { 3 } else { 1 };
                        if modifiers.shift && emu.term.selection.is_some() {
                            if let Some(sel) = &mut emu.term.selection {
                                sel.update(pt, side);
                            }
                        } else if clicks == 1 {
                            let ty = if modifiers.alt { SelectionType::Block } else { SelectionType::Simple };
                            emu.term.selection = Some(Selection::new(ty, pt, side));
                        }
                        view.selecting = true;
                    }
                    (PointerButton::Primary, false) if view.selecting => {
                        view.selecting = false;
                        if r.double_clicked() || r.triple_clicked() {
                            let ty = if r.triple_clicked() { SelectionType::Lines } else { SelectionType::Semantic };
                            emu.term.selection = Some(Selection::new(ty, pt, side));
                        }
                        let text = emu.term.selection_to_string().filter(|t| !t.is_empty());
                        if text.is_none() {
                            emu.term.selection = None;
                        } else if s.copy_on_select {
                            out.copy = text;
                        }
                    }
                    (PointerButton::Middle, true) => out.request_paste = true,
                    _ => {}
                }
            }
            Event::PointerMoved(pos) => {
                let (pt, side, col, row) = cell_at(*pos, area, cell, emu);
                if view.selecting {
                    if let Some(sel) = &mut emu.term.selection {
                        sel.update(pt, side);
                    }
                } else if reporting && hovered && view.mouse_cell != Some((col, row)) {
                    let down = ui.input(|i| i.pointer.primary_down());
                    if mode.contains(TermMode::MOUSE_MOTION) || (down && mode.contains(TermMode::MOUSE_DRAG)) {
                        out.data.extend(encode_mouse(if down { 32 } else { 35 }, col, row, true, mods, mode));
                    }
                    view.mouse_cell = Some((col, row));
                }
            }
            Event::MouseWheel { unit, delta, modifiers, .. } if r.hovered() && !modifiers.ctrl => {
                view.wheel += match unit {
                    egui::MouseWheelUnit::Line => delta.y * 3.0,
                    egui::MouseWheelUnit::Page => delta.y * emu.term.screen_lines() as f32,
                    egui::MouseWheelUnit::Point => delta.y / cell.h,
                };
                let n = view.wheel.trunc() as i32;
                view.wheel -= n as f32;
                if n == 0 {
                    continue;
                }
                if reporting {
                    let (_, _, col, row) = cell_at(r.hover_pos().unwrap_or(area.min), area, cell, emu);
                    for _ in 0..n.unsigned_abs().div_ceil(3) {
                        out.data.extend(encode_mouse(if n > 0 { 64 } else { 65 }, col, row, true, modifiers, mode));
                    }
                } else if mode.contains(TermMode::ALT_SCREEN) {
                    if mode.contains(TermMode::ALTERNATE_SCROLL) && !locked {
                        let k = if n > 0 { Key::ArrowUp } else { Key::ArrowDown };
                        for _ in 0..n.abs() {
                            out.data.extend(encode_key(k, &Modifiers::NONE, mode));
                        }
                    }
                } else {
                    emu.term.scroll_display(Scroll::Delta(n));
                }
            }
            _ => {}
        }
    }
    // Arrastar para fora da tela continua rolando.
    if view.selecting {
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            let d = if p.y < area.top() { 1 } else if p.y > area.bottom() { -1 } else { 0 };
            if d != 0 {
                emu.term.scroll_display(Scroll::Delta(d));
                let (pt, side, ..) = cell_at(p, area, cell, emu);
                if let Some(sel) = &mut emu.term.selection {
                    sel.update(pt, side);
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
            }
        }
    }
    if r.secondary_clicked() && !reporting {
        if s.right_click_paste && !mods.ctrl {
            out.request_paste = true;
        } else {
            out.menu = r.interact_pointer_pos().or(r.hover_pos());
        }
    }
}

#[derive(PartialEq, Clone, Copy)]
struct Look {
    fg: Color32,
    bold: bool,
    italic: bool,
}

#[allow(clippy::too_many_arguments)]
fn paint(ui: &Ui, full: Rect, area: Rect, cell: &Cell, emu: &Emulator, pal: &Palette, focused: bool, online: bool, s: &Settings, r: &egui::Response, mods: &Modifiers, out: &mut Output) {
    let p = ui.painter().with_clip_rect(full);
    p.rect_filled(full, 0.0, pal.bg);
    let content = emu.term.renderable_content();
    let offset = content.display_offset as i32;
    let selection = content.selection;
    let cur = content.cursor;
    let cols = emu.term.columns();

    // Link sob o mouse, com Ctrl.
    let mut link: Option<(i32, usize, usize)> = None;
    if let (Some(pos), true) = (r.hover_pos(), mods.ctrl) {
        let (pt, ..) = cell_at(pos, area, cell, emu);
        let row = &emu.term.grid()[pt.line];
        let found = if let Some(h) = row[pt.column].hyperlink() {
            let same = |i: &usize| row[Column(*i)].hyperlink().as_ref() == Some(&h);
            let a = (0..=pt.column.0).rev().take_while(same).last().unwrap_or(pt.column.0);
            let b = (pt.column.0..cols).take_while(same).last().unwrap_or(pt.column.0) + 1;
            Some((a, b, h.uri().to_string()))
        } else {
            let text: Vec<char> = (0..cols).map(|i| row[Column(i)].c).collect();
            url_at(&text, pt.column.0)
        };
        if let Some((a, b, url)) = found.filter(|f| f.2.starts_with("http://") || f.2.starts_with("https://")) {
            link = Some((pt.line.0, a, b));
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if r.clicked() {
                out.open = Some(url);
            }
        }
    } else if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }

    let blink_off = s.cursor_blink && focused && online && {
        let t = ui.input(|i| i.time);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(530));
        (t / 0.53) as i64 % 2 == 1 && ui.input(|i| i.events.is_empty())
    };
    let cursor_block = focused && online && !blink_off && matches!(cur.shape, CursorShape::Block);
    let sel_bg = c().accent.lerp_to_gamma(pal.bg, 0.62);

    let mut run = String::new();
    let mut run_start = (0i32, 0usize);
    let mut run_look = Look { fg: pal.fg, bold: false, italic: false };
    let mut bg_run: Option<(i32, usize, usize, Color32)> = None;
    let x_of = |col: usize| area.left() + col as f32 * cell.w;
    let y_of = |line: i32| area.top() + (line + offset) as f32 * cell.h;
    let mut texts: Vec<(Pos2, String, Look)> = Vec::new();
    let mut fills: Vec<(Rect, Color32)> = Vec::new();
    let mut lines: Vec<([Pos2; 2], Stroke)> = Vec::new();
    let mut boxes: Vec<(Rect, char, Color32)> = Vec::new();

    let cell_rect = |line: i32, a: usize, b: usize| Rect::from_min_max(pos2(x_of(a), y_of(line)), pos2(x_of(b), y_of(line) + cell.h));

    for i in content.display_iter {
        let (line, col) = (i.point.line.0, i.point.column.0);
        let f = i.cell.flags;
        let mut fg = resolve(i.cell.fg, pal, content.colors);
        let mut bg = resolve(i.cell.bg, pal, content.colors);
        if f.contains(Flags::DIM) {
            fg = fg.lerp_to_gamma(bg, 0.35);
        }
        if f.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        let wide = f.contains(Flags::WIDE_CHAR);
        if selection.is_some_and(|sel| sel.contains_cell(&i, cur.point, cur.shape)) {
            bg = sel_bg;
        }
        if cursor_block && i.point == cur.point {
            bg = pal.cursor;
            fg = pal.bg;
        }
        // Fundo
        let w = if wide { 2 } else { 1 };
        if !f.contains(Flags::WIDE_CHAR_SPACER) {
            match &mut bg_run {
                Some((l, _, end, color)) if *l == line && *end == col && *color == bg => *end += w,
                _ => {
                    if let Some((l, a, b, color)) = bg_run.replace((line, col, col + w, bg)) {
                        if color != pal.bg {
                            fills.push((cell_rect(l, a, b), color));
                        }
                    }
                }
            }
        }
        // Sublinhado e riscado
        let linked = link.is_some_and(|(l, a, b)| l == line && col >= a && col < b);
        if f.intersects(Flags::ALL_UNDERLINES) || linked {
            let color = i.cell.underline_color().map(|u| resolve(u, pal, content.colors)).unwrap_or(fg);
            let y = y_of(line) + cell.h - 1.5;
            lines.push(([pos2(x_of(col), y), pos2(x_of(col + w), y)], Stroke::new(1.0, color)));
        }
        if f.contains(Flags::STRIKEOUT) {
            let y = y_of(line) + cell.h * 0.52;
            lines.push(([pos2(x_of(col), y), pos2(x_of(col + w), y)], Stroke::new(1.0, fg)));
        }
        // Texto
        let ch = i.cell.c;
        let blank = ch == ' ' || ch == '\t' || ch == '\0' || f.intersects(Flags::HIDDEN | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
        let look = Look { fg, bold: f.contains(Flags::BOLD), italic: f.contains(Flags::ITALIC) };
        let next = run_start.1 + run.len();
        let fits = !run.is_empty() && run_start.0 == line && next == col;
        if blank {
            if fits {
                run.push(' ');
            }
            continue;
        }
        // Sem ligaturas: `!=` e `->` devem aparecer como foram digitados.
        let ligature = run.chars().last().is_some_and(|b| (b.is_ascii_punctuation() && ch.is_ascii_punctuation()) || (b == '0' && ch == 'x'));
        if ch.is_ascii() && fits && run_look == look && !ligature {
            run.push(ch);
            continue;
        }
        if !run.trim_end().is_empty() {
            texts.push((pos2(x_of(run_start.1), y_of(run_start.0)), std::mem::take(&mut run), run_look));
        }
        run.clear();
        if ('\u{2500}'..='\u{259f}').contains(&ch) && draws_box(ch) {
            boxes.push((cell_rect(line, col, col + 1), ch, fg));
        } else if ch.is_ascii() {
            run.push(ch);
            run_start = (line, col);
            run_look = look;
        } else {
            let mut t = ch.to_string();
            t.extend(i.cell.zerowidth().unwrap_or_default());
            texts.push((pos2(x_of(col), y_of(line)), t, look));
        }
    }
    if !run.trim_end().is_empty() {
        texts.push((pos2(x_of(run_start.1), y_of(run_start.0)), run, run_look));
    }
    if let Some((l, a, b, color)) = bg_run {
        if color != pal.bg {
            fills.push((cell_rect(l, a, b), color));
        }
    }

    for (rect, color) in fills {
        p.rect_filled(rect, 0.0, color);
    }
    for (rect, ch, color) in boxes {
        draw_box(&p, rect, ch, color, 1.0 / ui.ctx().pixels_per_point());
    }
    for (at, text, look) in texts {
        let family = if look.bold { mono_bold() } else { FontFamily::Monospace };
        let format = egui::TextFormat {
            font_id: FontId::new(cell.font, family),
            extra_letter_spacing: cell.spacing,
            line_height: Some(cell.h),
            color: look.fg,
            italics: look.italic,
            ..Default::default()
        };
        let mut job = egui::text::LayoutJob::single_section(text.trim_end().to_string(), format);
        job.wrap.max_width = f32::INFINITY;
        let g = p.layout_job(job);
        p.galley(at, g, look.fg);
    }
    for (l, stroke) in lines {
        p.line_segment(l, stroke);
    }

    // Cursor que não é bloco cheio
    if online && !matches!(cur.shape, CursorShape::Hidden) && !cursor_block {
        let rect = cell_rect(cur.point.line.0, cur.point.column.0, cur.point.column.0 + 1);
        if full.contains(rect.min) {
            if !focused {
                p.rect_stroke(rect, 0.0, Stroke::new(1.0, pal.cursor), StrokeKind::Inside);
            } else if !blink_off {
                match cur.shape {
                    CursorShape::Beam => p.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, cell.h)), 0.0, pal.cursor),
                    CursorShape::Underline => p.rect_filled(Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max), 0.0, pal.cursor),
                    _ => p.rect_stroke(rect, 0.0, Stroke::new(1.0, pal.cursor), StrokeKind::Inside),
                };
            }
        }
    }
}

/// Braços (esquerda, direita, cima, baixo): 0 nada, 1 fino, 2 grosso, 3 duplo.
fn arms(ch: char) -> Option<[u8; 4]> {
    Some(match ch {
        '─' | '╌' | '┄' | '┈' => [1, 1, 0, 0],
        '━' | '╍' | '┅' | '┉' => [2, 2, 0, 0],
        '│' | '╎' | '┆' | '┊' => [0, 0, 1, 1],
        '┃' | '╏' | '┇' | '┋' => [0, 0, 2, 2],
        '┌' | '╭' => [0, 1, 0, 1],
        '┐' | '╮' => [1, 0, 0, 1],
        '└' | '╰' => [0, 1, 1, 0],
        '┘' | '╯' => [1, 0, 1, 0],
        '├' => [0, 1, 1, 1],
        '┤' => [1, 0, 1, 1],
        '┬' => [1, 1, 0, 1],
        '┴' => [1, 1, 1, 0],
        '┼' => [1, 1, 1, 1],
        '┏' => [0, 2, 0, 2],
        '┓' => [2, 0, 0, 2],
        '┗' => [0, 2, 2, 0],
        '┛' => [2, 0, 2, 0],
        '┣' => [0, 2, 2, 2],
        '┫' => [2, 0, 2, 2],
        '┳' => [2, 2, 0, 2],
        '┻' => [2, 2, 2, 0],
        '╋' => [2, 2, 2, 2],
        '═' => [3, 3, 0, 0],
        '║' => [0, 0, 3, 3],
        '╔' => [0, 3, 0, 3],
        '╗' => [3, 0, 0, 3],
        '╚' => [0, 3, 3, 0],
        '╝' => [3, 0, 3, 0],
        '╠' => [0, 3, 3, 3],
        '╣' => [3, 0, 3, 3],
        '╦' => [3, 3, 0, 3],
        '╩' => [3, 3, 3, 0],
        '╬' => [3, 3, 3, 3],
        '╴' => [1, 0, 0, 0],
        '╵' => [0, 0, 1, 0],
        '╶' => [0, 1, 0, 0],
        '╷' => [0, 0, 0, 1],
        _ => return None,
    })
}

fn draws_box(ch: char) -> bool {
    ch >= '\u{2580}' || arms(ch).is_some()
}

fn draw_box(p: &egui::Painter, r: Rect, ch: char, color: Color32, px: f32) {
    let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(pos2(r.left() + r.width() * x0, r.top() + r.height() * y0), pos2(r.left() + r.width() * x1, r.top() + r.height() * y1))
    };
    let fill = |rect: Rect, col: Color32| {
        p.rect_filled(rect, 0.0, col);
    };
    if let Some(a) = arms(ch) {
        let snap = |v: f32| (v / px).round() * px;
        let (cx, cy) = (snap(r.center().x), snap(r.center().y));
        let thin = px.max(1.0);
        let gap = snap((r.width() * 0.18).max(1.5));
        let width = |k: u8| if k == 2 { thin * 2.5 } else { thin };
        let double = a.contains(&3);
        for (i, &k) in a.iter().enumerate() {
            if k == 0 {
                continue;
            }
            let offsets: &[f32] = if k == 3 { &[-1.0, 1.0] } else { &[0.0] };
            for &o in offsets {
                let (h, d, w) = (i < 2, o * gap, width(k));
                // Onde as linhas duplas se encontram: a de fora vai até o canto.
                let mut end = if double { gap + w } else { w };
                if double {
                    let side = if h { if o < 0.0 { a[2] } else { a[3] } } else if o < 0.0 { a[0] } else { a[1] };
                    end = if side != 0 { -gap + w } else { gap + w };
                    let opposite = a[i ^ 1];
                    if side == 0 && opposite != 0 {
                        end = w;
                    }
                }
                let rect = match i {
                    0 => Rect::from_min_max(pos2(r.left(), cy + d), pos2(cx + end, cy + d + w)),
                    1 => Rect::from_min_max(pos2(cx - end + w, cy + d), pos2(r.right(), cy + d + w)),
                    2 => Rect::from_min_max(pos2(cx + d, r.top()), pos2(cx + d + w, cy + end)),
                    _ => Rect::from_min_max(pos2(cx + d, cy - end + w), pos2(cx + d + w, r.bottom())),
                };
                fill(rect, color);
            }
        }
        return;
    }
    let e = 1.0 / 8.0;
    match ch {
        '▀' => fill(part(0.0, 0.0, 1.0, 0.5), color),
        '\u{2581}'..='\u{2588}' => fill(part(0.0, 1.0 - (ch as u32 - 0x2580) as f32 * e, 1.0, 1.0), color),
        '\u{2589}'..='\u{258f}' => fill(part(0.0, 0.0, (0x2590 - ch as u32) as f32 * e, 1.0), color),
        '▐' => fill(part(0.5, 0.0, 1.0, 1.0), color),
        '░' => fill(r, color.gamma_multiply(0.25)),
        '▒' => fill(r, color.gamma_multiply(0.5)),
        '▓' => fill(r, color.gamma_multiply(0.75)),
        '▔' => fill(part(0.0, 0.0, 1.0, e), color),
        '▕' => fill(part(1.0 - e, 0.0, 1.0, 1.0), color),
        _ => {
            // Quadrantes: bits sup.esq, sup.dir, inf.esq, inf.dir.
            let bits = match ch {
                '▖' => 0b0010,
                '▗' => 0b0001,
                '▘' => 0b1000,
                '▙' => 0b1011,
                '▚' => 0b1001,
                '▛' => 0b1110,
                '▜' => 0b1101,
                '▝' => 0b0100,
                '▞' => 0b0110,
                _ => 0b0111,
            };
            for (bit, x, y) in [(8, 0.0, 0.0), (4, 0.5, 0.0), (2, 0.0, 0.5), (1, 0.5, 0.5)] {
                if bits & bit != 0 {
                    fill(part(x, y, x + 0.5, y + 0.5), color);
                }
            }
        }
    }
}

fn scrollbar(ui: &Ui, full: Rect, emu: &mut Emulator, id: egui::Id) {
    let history = emu.term.grid().history_size();
    if history == 0 {
        return;
    }
    let track = Rect::from_min_max(pos2(full.right() - 11.0, full.top() + 4.0), pos2(full.right() - 3.0, full.bottom() - 4.0));
    let total = history + emu.term.screen_lines();
    let len = (track.height() * emu.term.screen_lines() as f32 / total as f32).max(28.0);
    let range = track.height() - len;
    let r = ui.interact(track.expand2(vec2(3.0, 0.0)), id.with("scroll"), Sense::click_and_drag());
    if let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
        let k = 1.0 - ((p.y - track.top() - len / 2.0) / range).clamp(0.0, 1.0);
        let want = (k * history as f32).round() as i32;
        emu.term.scroll_display(Scroll::Delta(want - emu.term.grid().display_offset() as i32));
    }
    let offset = emu.term.grid().display_offset();
    if offset == 0 && !r.hovered() && !r.dragged() {
        return;
    }
    let top = track.top() + range * (1.0 - offset as f32 / history as f32);
    let color = c().muted.gamma_multiply(if r.hovered() || r.dragged() { 0.8 } else { 0.45 });
    ui.painter().rect_filled(Rect::from_min_size(pos2(track.left(), top), vec2(track.width(), len)), 4.0, color);
}

pub fn paste_text(text: &str, emu: &Emulator) -> String {
    encode_paste(text, *emu.term.mode())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        let l: Vec<char> = "veja (https://ex.com/a_(b)?q=1). fim".chars().collect();
        assert_eq!(url_at(&l, 10).unwrap().2, "https://ex.com/a_(b)?q=1");
        assert!(url_at(&l, 2).is_none());
        assert!(url_at(&l, 34).is_none());
        assert!(url_at(&l, 500).is_none());
    }
}
