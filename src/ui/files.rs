//! Painel lateral de arquivos do servidor (SFTP).

use super::widgets::*;
use crate::app::App;
use crate::conn::sftp::{join, parent, Cmd};
use crate::i18n::{t, tf};
use crate::{icons, theme, win};
use egui::{pos2, vec2, Align2, FontId, RichText, Sense, Ui, WidgetInfo, Role};
use std::sync::atomic::Ordering;

pub fn show(app: &mut App, ui: &mut Ui, id: u64) {
    let c = theme::c();
    let downloads = super::settings::download_dir(&app.settings);
    let Some(tab) = app.tab(id) else { return };
    let mut cmds: Vec<Cmd> = Vec::new();
    let mut close = false;
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.horizontal(|ui| {
        ui.label(strong(t("Arquivos do servidor", "Server files"), 15.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = icon_button(ui, icons::X, t("Fechar painel", "Close panel"), 28.0, false).clicked();
        });
    });
    let f = &mut tab.files;
    ui.add_enabled_ui(f.ready, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if icon_button(ui, icons::ARROW_UP, t("Pasta acima", "Parent folder"), 32.0, false).clicked() {
                cmds.push(Cmd::List(parent(&f.path)));
            }
            let r = ui.add(edit(&mut f.path_edit).desired_width(ui.available_width() - 56.0));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                cmds.push(Cmd::List(f.path_edit.trim().to_string()));
            }
            if icon_button(ui, icons::ARROW_CLOCKWISE, t("Atualizar", "Refresh"), 32.0, false).clicked() {
                cmds.push(Cmd::List(f.path.clone()));
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if button(ui, icons::UPLOAD_SIMPLE, t("Enviar…", "Upload…")).clicked() {
                win::pick(win::Pick::Files, t("Arquivos para enviar", "Files to upload"), move |a, p| {
                    if let Some(tab) = a.tab(id) {
                        tab.upload(p);
                    }
                });
            }
            let file = f.selected.as_ref().and_then(|n| f.entries.iter().find(|e| &e.name == n && !e.is_dir));
            ui.add_enabled_ui(file.is_some(), |ui| {
                if button(ui, icons::DOWNLOAD_SIMPLE, t("Baixar", "Download")).clicked() {
                    if let Some(e) = file {
                        cmds.push(Cmd::Download { remote: join(&f.path, &e.name), dir: downloads.clone() });
                    }
                }
            });
            if icon_button(ui, icons::FOLDER_PLUS, t("Nova pasta", "New folder"), 34.0, false).clicked() {
                f.new_folder = Some(String::new());
            }
        });
    });

    // Avisos e andamento, no rodapé do painel
    egui::Panel::bottom("files-foot").frame(egui::Frame::new()).show_separator_line(false).show(ui, |ui| {
        if let Some((name, done, total, up)) = &f.progress {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(if *up { icons::UPLOAD_SIMPLE } else { icons::DOWNLOAD_SIMPLE }).color(c.accent_text));
                ui.add(egui::Label::new(name).truncate());
            });
            let k = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
            ui.add(egui::ProgressBar::new(k).fill(c.accent).desired_height(6.0));
            ui.horizontal(|ui| {
                let more = if f.queue > 1 { format!("  ·  {}", tf("mais {} na fila", "{} more queued", f.queue - 1)) } else { String::new() };
                ui.label(muted(format!("{} {} {}{more}", bytes(*done), t("de", "of"), bytes(*total))));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.link(t("Cancelar", "Cancel")).clicked() {
                        f.cancel.store(true, Ordering::Relaxed);
                    }
                });
            });
        } else if let Some((m, error)) = f.message.clone() {
            ui.add_space(6.0);
            notice(ui, if error { icons::WARNING } else { icons::CHECK }, if error { c.danger } else { c.ok }, &m);
        } else if f.ready {
            ui.add_space(4.0);
            ui.label(muted(t("Solte arquivos na janela para enviar.", "Drop files on the window to upload.")));
        }
    });

    if let Some(name) = &mut f.new_folder {
        let mut done = false;
        ui.horizontal(|ui| {
            let r = ui.add(edit(name).desired_width(ui.available_width() - 90.0).hint_text(muted(t("Nome da pasta", "Folder name"))));
            if name.is_empty() {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (icon_button(ui, icons::CHECK, t("Criar", "Create"), 32.0, true).clicked() || enter) && !name.trim().is_empty() {
                cmds.push(Cmd::Mkdir(join(&f.path, name.trim())));
                done = true;
            }
            done |= icon_button(ui, icons::X, t("Cancelar", "Cancel"), 32.0, false).clicked();
        });
        if done {
            f.new_folder = None;
        }
    }
    if let Some((old, name)) = &mut f.rename {
        let mut done = false;
        ui.horizontal(|ui| {
            let r = ui.add(edit(name).desired_width(ui.available_width() - 90.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (icon_button(ui, icons::CHECK, t("Renomear", "Rename"), 32.0, true).clicked() || enter) && !name.trim().is_empty() {
                cmds.push(Cmd::Rename(join(&f.path, old), join(&f.path, name.trim())));
                done = true;
            }
            done |= icon_button(ui, icons::X, t("Cancelar", "Cancel"), 32.0, false).clicked();
        });
        if done {
            f.rename = None;
        }
    }

    if !f.ready && f.message.is_none() {
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            ui.add(egui::Spinner::new().color(c.accent_text));
            ui.label(muted(t("Abrindo arquivos…", "Opening files…")));
        });
    }
    if f.ready && f.entries.is_empty() {
        ui.add_space(12.0);
        ui.label(muted(t("Pasta vazia.", "Empty folder.")));
    }
    let entries = std::mem::take(&mut f.entries);
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 30.0, if f.ready { entries.len() } else { 0 }, |ui, range| {
        for e in &entries[range] {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
            let on = f.selected.as_deref() == Some(&e.name);
            resp.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &e.name));
            if on || resp.hovered() {
                ui.painter().rect_filled(r, 6.0, if on { c.raised } else { c.raised.gamma_multiply(0.5) });
            }
            ui.painter().text(pos2(r.left() + 16.0, r.center().y), Align2::CENTER_CENTER, if e.is_dir { icons::FOLDER } else { icons::FILE }, FontId::proportional(17.0), if e.is_dir { c.accent_text } else { c.muted });
            let size = if e.is_dir { String::new() } else { bytes(e.size) };
            let sr = ui.painter().text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, size, FontId::proportional(12.0), c.muted);
            let mut job = egui::text::LayoutJob::simple_singleline(e.name.clone(), FontId::proportional(13.5), c.text);
            job.wrap = egui::text::TextWrapping::truncate_at_width((sr.left() - r.left() - 42.0).max(20.0));
            let g = ui.painter().layout_job(job);
            ui.painter().galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, c.text);
            let full = join(&f.path, &e.name);
            if resp.clicked() || resp.secondary_clicked() {
                f.selected = Some(e.name.clone());
            }
            if resp.double_clicked() {
                cmds.push(if e.is_dir { Cmd::List(full.clone()) } else { Cmd::Download { remote: full.clone(), dir: downloads.clone() } });
            }
            resp.context_menu(|ui| {
                ui.set_min_width(170.0);
                if e.is_dir {
                    if ui.button(t("Abrir", "Open")).clicked() {
                        cmds.push(Cmd::List(full.clone()));
                    }
                } else if ui.button(t("Baixar", "Download")).clicked() {
                    cmds.push(Cmd::Download { remote: full.clone(), dir: downloads.clone() });
                }
                if ui.button(t("Copiar caminho", "Copy path")).clicked() {
                    ui.ctx().copy_text(full.clone());
                }
                if ui.button(t("Renomear", "Rename")).clicked() {
                    f.rename = Some((e.name.clone(), e.name.clone()));
                }
                ui.separator();
                if ui.button(RichText::new(t("Excluir", "Delete")).color(c.danger)).clicked() {
                    f.delete = Some((e.name.clone(), e.is_dir));
                }
            });
        }
    });
    f.entries = entries;
    for cmd in cmds {
        tab.sftp(cmd);
    }
    if close {
        app.toggle_files(id);
    }
}
