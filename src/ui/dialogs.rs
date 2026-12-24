//! Perguntas que interrompem: identidade do servidor, senha, confirmações.

use super::widgets::*;
use crate::app::{App, Dialog};
use crate::conn::{sftp, HostAnswer};
use crate::i18n::{t, tf};
use crate::{icons, theme, win};
use egui::{Margin, RichText, Ui};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct KeyGen {
    pub rsa: bool,
    pub comment: String,
    pub pass: String,
    pub again: String,
    /// (chave privada, chave pública) ou erro.
    pub result: Arc<Mutex<Option<Result<(String, String), String>>>>,
    pub running: bool,
    pub saved: Option<String>,
}

/// Devolve `true` para fechar o programa.
pub fn show(app: &mut App, ctx: &egui::Context) -> bool {
    if let Some(id) = app.active_id() {
        tab_questions(app, ctx, id);
    }
    let Some(d) = app.dialog.take() else { return false };
    let keep;
    let mut quit = false;
    let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
    let mut d = d;
    let mut after: Option<Box<dyn FnOnce(&mut App)>> = None;
    match &mut d {
        Dialog::CloseTab(id) => {
            let id = *id;
            let name = app.tab(id).map(|t| t.label()).unwrap_or_default();
            let (yes, esc) = confirm(ctx, "close-tab", &tf("Encerrar “{}”?", "End “{}”?", name), t("A sessão está conectada e o que estiver rodando nela pode parar.", "The session is connected and anything running in it may stop."), t("Encerrar", "End session"));
            keep = yes.is_none() && !esc && !enter;
            if yes == Some(true) || enter {
                after = Some(Box::new(move |a| a.close_tab(id)));
            }
        }
        Dialog::CloseApp => {
            let n = app.tabs.iter().filter(|t| t.online()).count();
            let text = if n == 1 { t("Há 1 sessão conectada. Ela será encerrada.", "There is 1 connected session. It will be ended.").to_string() } else { tf("Há {} sessões conectadas. Todas serão encerradas.", "There are {} connected sessions. All will be ended.", n) };
            let (yes, esc) = confirm(ctx, "close-app", t("Fechar o KiTTY?", "Close KiTTY?"), &text, t("Fechar tudo", "Close all"));
            keep = yes.is_none() && !esc;
            quit = yes == Some(true);
        }
        Dialog::DeleteSession(id) => {
            let id = *id;
            let name = app.sessions.iter().find(|s| s.id == id).map(|s| s.title()).unwrap_or_default();
            let (yes, esc) = confirm(ctx, "del-session", &tf("Excluir “{}”?", "Delete “{}”?", name), t("A sessão salva será apagada. Isso não pode ser desfeito.", "The saved session will be deleted. This cannot be undone."), t("Excluir", "Delete"));
            keep = yes.is_none() && !esc;
            if yes == Some(true) {
                after = Some(Box::new(move |a| {
                    a.sessions.retain(|s| s.id != id);
                    a.save_sessions();
                }));
            }
        }
        Dialog::Paste(id, text) => {
            let id = *id;
            let lines = text.trim_end().lines().count();
            let (r, esc) = dialog(ctx, "paste", 520.0, |ui| {
                ui.label(strong(tf("Colar {} linhas?", "Paste {} lines?", lines), 18.0));
                ui.label(muted(t("Cada linha pode ser executada como comando. Você pode ajustar antes.", "Each line may run as a command. You can adjust it first.")));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(6).margin(Margin::same(10)));
                });
                let mut r = None;
                actions(ui, |ui| {
                    if primary(ui, t("Colar", "Paste")).clicked() {
                        r = Some(true);
                    }
                    if button(ui, "", t("Cancelar", "Cancel")).clicked() {
                        r = Some(false);
                    }
                });
                r
            });
            keep = r.is_none() && !esc;
            if r == Some(true) {
                let text = text.clone();
                after = Some(Box::new(move |a| a.do_paste(id, &text)));
            }
        }
        Dialog::Commands { tab, text } => {
            let id = *tab;
            let (r, esc) = dialog(ctx, "commands", 560.0, |ui| {
                ui.label(strong(t("Escrever comando", "Write a command"), 18.0));
                ui.label(muted(t("Escreva com calma e envie de uma vez. Ctrl+Enter envia.", "Write at your own pace and send at once. Ctrl+Enter sends.")));
                ui.add_space(6.0);
                let e = ui.add(egui::TextEdit::multiline(text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(7).margin(Margin::same(10)));
                if text.is_empty() {
                    e.request_focus();
                }
                let mut r = ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter)).then_some(true);
                actions(ui, |ui| {
                    if primary(ui, t("Enviar", "Send")).clicked() {
                        r = Some(true);
                    }
                    if button(ui, "", t("Cancelar", "Cancel")).clicked() {
                        r = Some(false);
                    }
                });
                r
            });
            keep = r.is_none() && !esc;
            if r == Some(true) {
                let text = text.clone();
                after = Some(Box::new(move |a| {
                    a.send_lines(id, &text);
                    if let Some(t) = a.tab(id) {
                        t.view.want_focus = true;
                    }
                }));
            }
        }
        Dialog::KeyGen(k) => {
            let mut copy = None;
            let (close, esc) = dialog(ctx, "keygen", 520.0, |ui| keygen(ui, k, &mut copy));
            keep = !close && !esc;
            if let Some(c) = copy {
                after = Some(Box::new(move |a| {
                    a.copy(c);
                    a.toast(t("Chave pública copiada", "Public key copied"), false);
                }));
            }
        }
    }
    if keep {
        app.dialog = Some(d);
    } else if let Some(t) = app.active_id().and_then(|id| app.tab(id)) {
        t.view.want_focus = true;
    }
    if let Some(f) = after {
        f(app);
    }
    quit
}

fn confirm(ctx: &egui::Context, id: &str, title: &str, text: &str, yes: &str) -> (Option<bool>, bool) {
    dialog(ctx, id, 420.0, |ui| {
        ui.label(strong(title, 18.0));
        ui.add(egui::Label::new(RichText::new(text).color(theme::c().muted)).wrap());
        let mut r = None;
        actions(ui, |ui| {
            if danger(ui, yes).clicked() {
                r = Some(true);
            }
            if button(ui, "", t("Cancelar", "Cancel")).clicked() {
                r = Some(false);
            }
        });
        r
    })
}

fn tab_questions(app: &mut App, ctx: &egui::Context, id: u64) {
    let c = theme::c();
    let Some(tab) = app.tab(id) else { return };

    if tab.show_log {
        let mut open = true;
        let logs = tab.logs.clone();
        let (close, esc) = dialog(ctx, "log", 520.0, |ui| {
            ui.label(strong(t("Eventos da conexão", "Connection events"), 18.0));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(320.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                let start = logs.first().map(|l| l.0).unwrap_or(0);
                for (at, m) in &logs {
                    ui.horizontal_top(|ui| {
                        ui.label(muted(format!("+{} s", at - start)));
                        ui.add(egui::Label::new(m).wrap());
                    });
                }
            });
            let mut r = false;
            actions(ui, |ui| {
                r = button(ui, "", t("Fechar", "Close")).clicked();
                if button(ui, icons::COPY, t("Copiar", "Copy")).clicked() {
                    ui.ctx().copy_text(logs.iter().map(|l| l.1.as_str()).collect::<Vec<_>>().join("\n"));
                }
            });
            r
        });
        if close || esc {
            open = false;
        }
        tab.show_log = open;
    }

    if let Some(q) = &tab.host_question {
        let (r, esc) = dialog(ctx, "hostkey", 500.0, |ui| {
            if q.changed {
                ui.label(strong(t("A identidade do servidor mudou", "The server identity changed"), 19.0));
                notice(ui, icons::SHIELD_WARNING, c.danger, t(
                    "Isso acontece quando o servidor é reinstalado, mas também quando alguém está se passando por ele. Só continue se você souber o motivo da mudança.",
                    "This happens when the server is reinstalled, but also when someone is impersonating it. Only continue if you know why it changed.",
                ));
            } else {
                ui.label(strong(t("Primeira conexão com este servidor", "First connection to this server"), 19.0));
                ui.add(egui::Label::new(RichText::new(t(
                    "Confira a impressão digital com quem administra o servidor. Nas próximas vezes o KiTTY confere sozinho.",
                    "Check the fingerprint with whoever manages the server. Next time KiTTY checks it for you.",
                )).color(c.muted)).wrap());
            }
            ui.add_space(4.0);
            egui::Frame::new().fill(c.field).corner_radius(8.0).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(strong(&q.host, 14.0));
                ui.label(muted(&q.algorithm));
                ui.add(egui::Label::new(RichText::new(&q.fingerprint).monospace().size(12.5)).wrap().selectable(true));
            });
            let mut r = None;
            actions(ui, |ui| {
                if q.changed {
                    if button(ui, "", t("Cancelar", "Cancel")).clicked() {
                        r = Some(HostAnswer::Refuse);
                    }
                    if danger(ui, t("Aceitar a nova identidade", "Accept the new identity")).clicked() {
                        r = Some(HostAnswer::Save);
                    }
                } else {
                    if primary(ui, t("Confiar e conectar", "Trust and connect")).clicked() {
                        r = Some(HostAnswer::Save);
                    }
                    if button(ui, "", t("Só desta vez", "Just this once")).clicked() {
                        r = Some(HostAnswer::Once);
                    }
                    if button(ui, "", t("Cancelar", "Cancel")).clicked() {
                        r = Some(HostAnswer::Refuse);
                    }
                }
            });
            r
        });
        if let Some(a) = r.or(esc.then_some(HostAnswer::Refuse)) {
            tab.answer_host(a);
        }
        return;
    }

    let saved_session = tab.session.id != 0;
    if let Some(p) = &mut tab.prompt {
        let (r, esc) = dialog(ctx, "prompt", 400.0, |ui| {
            ui.label(strong(&p.ask.title, 18.0));
            if !p.ask.text.is_empty() {
                ui.add(egui::Label::new(RichText::new(&p.ask.text).color(c.accent_text)).wrap());
            }
            let mut send = false;
            for (i, (label, echo)) in p.ask.fields.iter().enumerate() {
                let r = if *echo { field(ui, label, 400.0, "", &mut p.values[i]) } else { password_field(ui, label, 400.0, "", &mut p.values[i]) };
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                send |= enter && i + 1 == p.ask.fields.len();
                // Clicar fora não deve deixar o campo sem teclado.
                let idle = ui.memory(|m| m.focused().is_none()) && !enter && !ui.input(|i| i.pointer.any_down());
                if i == 0 && (p.focus || idle) {
                    r.request_focus();
                    p.focus = false;
                }
            }
            if p.ask.can_save && saved_session {
                ui.add_space(2.0);
                check(ui, &mut p.save, t("Guardar a senha nesta sessão", "Save the password in this session"), "");
            }
            let mut r = send.then_some(true);
            actions(ui, |ui| {
                if primary(ui, t("Entrar", "Sign in")).clicked() {
                    r = Some(true);
                }
                if button(ui, "", t("Cancelar", "Cancel")).clicked() {
                    r = Some(false);
                }
            });
            r
        });
        if let Some(ok) = r.or(esc.then_some(false)) {
            tab.answer_prompt(ok);
        }
        return;
    }

    if let Some((name, is_dir)) = tab.files.delete.clone() {
        let (yes, esc) = confirm(ctx, "del-file", &tf("Excluir “{}” do servidor?", "Delete “{}” from the server?", &name), t("Isso não pode ser desfeito.", "This cannot be undone."), t("Excluir", "Delete"));
        if yes == Some(true) {
            let path = sftp::join(&tab.files.path, &name);
            tab.sftp(sftp::Cmd::Delete { path, is_dir });
        }
        if yes.is_some() || esc {
            tab.files.delete = None;
        }
    }
}

fn keygen(ui: &mut Ui, k: &mut KeyGen, copy: &mut Option<String>) -> bool {
    let c = theme::c();
    ui.label(strong(t("Gerar chave de acesso", "Generate access key"), 18.0));
    let result = k.result.lock().unwrap().clone();
    let mut close = false;
    match result {
        Some(Ok((private, public))) => {
            k.running = false;
            ui.label(muted(t("Cole a chave pública em ~/.ssh/authorized_keys no servidor.", "Paste the public key into ~/.ssh/authorized_keys on the server.")));
            egui::Frame::new().fill(c.field).corner_radius(8.0).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let short: String = if public.len() > 260 { format!("{}…", &public[..260]) } else { public.clone() };
                ui.add(egui::Label::new(RichText::new(short).monospace().size(12.0)).wrap());
            });
            if let Some(p) = &k.saved {
                notice(ui, icons::CHECK, c.ok, &tf("Chave privada salva em {}", "Private key saved to {}", p));
            } else {
                notice(ui, icons::WARNING, c.accent_text, t("Salve a chave privada antes de fechar. Ela não fica guardada aqui.", "Save the private key before closing. It is not kept here."));
            }
            actions(ui, |ui| {
                if primary(ui, t("Salvar chave privada…", "Save private key…")).clicked() {
                    let (private, public) = (private.clone(), public.clone());
                    let name = if k.rsa { "id_rsa" } else { "id_ed25519" };
                    win::pick(win::Pick::Save(name.into()), t("Salvar chave privada", "Save private key"), move |a, p| {
                        let mut pubp = p[0].clone().into_os_string();
                        pubp.push(".pub");
                        match win::write_private(&p[0], private.as_bytes()).and_then(|_| std::fs::write(pubp, public.as_bytes())) {
                            Ok(()) => {
                                a.toast(t("Chave salva", "Key saved"), false);
                                if let Some(Dialog::KeyGen(k)) = &mut a.dialog {
                                    k.saved = Some(p[0].display().to_string());
                                }
                            }
                            Err(e) => a.toast(e.to_string(), true),
                        }
                    });
                }
                if button(ui, icons::COPY, t("Copiar pública", "Copy public")).clicked() {
                    *copy = Some(public.clone());
                }
                close = button(ui, "", t("Fechar", "Close")).clicked();
            });
        }
        r => {
            if let Some(Err(e)) = r {
                k.running = false;
                notice(ui, icons::WARNING, c.danger, &e);
            }
            segmented(ui, &mut k.rsa, &[(false, t("Ed25519 (recomendada)", "Ed25519 (recommended)")), (true, t("RSA 4096 (equipamento antigo)", "RSA 4096 (old equipment)"))]);
            field(ui, t("Identificação (opcional)", "Comment (optional)"), 520.0, "israel@notebook", &mut k.comment);
            password_field(ui, t("Senha da chave (recomendada)", "Passphrase (recommended)"), 520.0, "", &mut k.pass);
            password_field(ui, t("Repita a senha", "Repeat passphrase"), 520.0, "", &mut k.again);
            let same = k.pass == k.again;
            if !same && !k.again.is_empty() {
                ui.label(RichText::new(t("As senhas não são iguais.", "The passphrases do not match.")).color(c.danger));
            }
            actions(ui, |ui| {
                if k.running {
                    ui.add(egui::Spinner::new().color(c.accent_text));
                    ui.label(muted(t("Gerando…", "Generating…")));
                } else {
                    ui.add_enabled_ui(same, |ui| {
                        if primary(ui, t("Gerar", "Generate")).clicked() {
                            k.running = true;
                            let (out, rsa, comment, pass, ctx) = (k.result.clone(), k.rsa, k.comment.clone(), k.pass.clone(), ui.ctx().clone());
                            *out.lock().unwrap() = None;
                            std::thread::spawn(move || {
                                let r = generate(rsa, &comment, &pass);
                                *out.lock().unwrap() = Some(r);
                                ctx.request_repaint();
                            });
                        }
                    });
                    close = button(ui, "", t("Cancelar", "Cancel")).clicked();
                }
            });
        }
    }
    close
}

pub fn generate(rsa: bool, comment: &str, pass: &str) -> Result<(String, String), String> {
    use russh::keys::ssh_key::{private::RsaKeypair, LineEnding};
    use russh::keys::{Algorithm, PrivateKey};
    let mut rng = rand::rng();
    let mut key = if rsa {
        PrivateKey::from(RsaKeypair::random(&mut rng, 4096).map_err(|e| e.to_string())?)
    } else {
        PrivateKey::random(&mut rng, Algorithm::Ed25519).map_err(|e| e.to_string())?
    };
    key.set_comment(comment);
    let public = key.public_key().to_openssh().map_err(|e| e.to_string())?;
    if !pass.is_empty() {
        key = key.encrypt(&mut rng, pass).map_err(|e| e.to_string())?;
    }
    Ok((key.to_openssh(LineEnding::LF).map_err(|e| e.to_string())?.to_string(), public))
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_key_opens_only_with_passphrase() {
        let (private, public) = super::generate(false, "teste", "segredo").unwrap();
        assert!(public.starts_with("ssh-ed25519 ") && public.ends_with("teste"));
        assert!(russh::keys::decode_secret_key(&private, Some("segredo")).is_ok());
        assert!(russh::keys::decode_secret_key(&private, Some("errada")).is_err());
    }
}
