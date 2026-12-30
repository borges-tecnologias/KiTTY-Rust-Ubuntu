//! Atualização: compara com a última Release do GitHub, baixa o `.deb`, confere
//! o SHA-256 e instala. Usa o `curl` e o `pkexec` do sistema, em outra linha.

use crate::i18n::{t, tf};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PAGE: &str = "https://github.com/borges-tecnologias/KiTTY-Rust-Ubuntu/releases/latest";
const API: &str = "https://api.github.com/repos/borges-tecnologias/KiTTY-Rust-Ubuntu/releases/latest";
const FILES: &str = "https://github.com/borges-tecnologias/KiTTY-Rust-Ubuntu/releases/download/";
/// Onde o pacote instala. Rodando de outro lugar, não há o que atualizar.
const INSTALLED: &str = "/usr/bin/kitty-rust";

/// Roda como administrador. Confere uma cópia que só ele altera, para ninguém
/// trocar o arquivo entre a conferência e a instalação.
const INSTALL: &str = r#"set -e
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; chmod 755 "$d"
cp -- "$1" "$d/kitty-rust.deb"; chmod 644 "$d/kitty-rust.deb"
echo "$2  $d/kitty-rust.deb" | sha256sum -c --quiet - || exit 65
DEBIAN_FRONTEND=noninteractive apt-get install -y -o DPkg::Lock::Timeout=60 "$d/kitty-rust.deb""#;

#[derive(Clone, PartialEq, Debug)]
pub struct Installer {
    name: String,
    url: String,
    sha256: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Release {
    pub version: String,
    pub installer: Option<Installer>,
}

impl Release {
    pub fn newer(&self) -> bool {
        numbers(&self.version) > numbers(VERSION)
    }
    /// A resposta mostra sempre a versão instalada e a do GitHub.
    pub fn compare(&self) -> String {
        if self.version == VERSION {
            tf("Você está na versão {}, a mesma versão que está no GitHub.", "You are on version {}, the same version that is on GitHub.", VERSION)
        } else {
            t("Você está na versão {a} e no GitHub está a versão {b}.", "You are on version {a} and GitHub has version {b}.").replace("{a}", VERSION).replace("{b}", &self.version)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Step {
    #[default]
    Idle,
    Checking,
    Downloading,
    Installing,
    /// Instalada; falta reabrir o programa.
    Installed,
}

#[derive(Clone, Default)]
pub struct Status {
    pub step: Step,
    pub latest: Option<Release>,
    pub error: Option<String>,
}

impl Status {
    pub fn busy(&self) -> bool {
        matches!(self.step, Step::Checking | Step::Downloading | Step::Installing)
    }
}

#[derive(Clone)]
pub struct Updater {
    status: Arc<Mutex<Status>>,
    ctx: egui::Context,
}

impl Updater {
    pub fn new(ctx: &egui::Context) -> Self {
        Self { status: Default::default(), ctx: ctx.clone() }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn set(&self, change: impl FnOnce(&mut Status)) {
        change(&mut self.status.lock().unwrap());
        self.ctx.request_repaint();
    }

    /// Ocupa o atualizador; `false` se já há algo em curso ou instalado.
    fn begin(&self, step: Step) -> bool {
        let mut s = self.status.lock().unwrap();
        let free = s.step == Step::Idle;
        if free {
            (s.step, s.error) = (step, None);
        }
        free
    }

    pub fn check(&self) {
        if !self.begin(Step::Checking) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let found = published_version();
            me.set(|s| {
                s.step = Step::Idle;
                match found {
                    Ok(r) => s.latest = Some(r),
                    Err(e) => s.error = Some(e),
                }
            });
        });
    }

    /// Baixa em `dir`, que só o usuário altera, e instala.
    pub fn install(&self, dir: &Path) {
        let Some(i) = self.status().latest.filter(Release::newer).and_then(|r| r.installer) else { return };
        if !self.begin(Step::Downloading) {
            return;
        }
        let (me, file) = (self.clone(), dir.join(&i.name));
        std::thread::spawn(move || {
            let done = download(&i, &file).and_then(|_| {
                me.set(|s| s.step = Step::Installing);
                install(&i, &file)
            });
            let _ = std::fs::remove_file(&file);
            me.set(|s| match done {
                Ok(()) => s.step = Step::Installed,
                Err(e) => (s.step, s.error) = (Step::Idle, Some(e)),
            });
        });
    }
}

/// Abre a versão recém-instalada; quem chama fecha esta.
pub fn reopen() -> bool {
    Command::new(INSTALLED).stdin(Stdio::null()).spawn().is_ok()
}

fn curl() -> Command {
    let mut c = Command::new("curl");
    c.args(["-fsSL", "--proto", "=https", "--connect-timeout", "15", "-A", "kitty-rust"]).stdin(Stdio::null());
    // Sem isto, uma janela preta pisca ao abrir o programa.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    c
}

/// Última Release publicada, com o instalador deste sistema.
fn published_version() -> Result<Release, String> {
    let out = curl().args(["--max-time", "30", "-H", "Accept: application/vnd.github+json", API]).output();
    let failed = || t("Não foi possível consultar o GitHub. Confira a internet e tente de novo.", "Could not reach GitHub. Check the internet and try again.").to_string();
    let out = out.ok().filter(|o| o.status.success()).ok_or_else(failed)?;
    let packaged = cfg!(target_os = "linux") && std::env::current_exe().is_ok_and(|p| p == Path::new(INSTALLED));
    let arch = match std::env::consts::ARCH {
        "x86_64" => Some("amd64"),
        "aarch64" => Some("arm64"),
        _ => None,
    };
    parse(&out.stdout, arch.filter(|_| packaged)).ok_or_else(|| t("O GitHub respondeu algo inesperado.", "GitHub sent an unexpected reply.").into())
}

fn parse(json: &[u8], arch: Option<&str>) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    numbers(&version)?;
    let installer = arch.and_then(|arch| {
        let name = format!("kitty-rust_{version}_{arch}.deb");
        let a = v["assets"].as_array()?.iter().find(|a| a["name"] == name.as_str())?;
        let url = a["browser_download_url"].as_str().filter(|u| u.starts_with(FILES))?.to_string();
        let sha256 = a["digest"].as_str()?.strip_prefix("sha256:").filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))?.to_string();
        Some(Installer { name, url, sha256 })
    });
    Some(Release { version, installer })
}

/// `X.Y.Z`, só com números.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let n: Option<Vec<u32>> = version.split('.').map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok())?).collect();
    n?.try_into().ok()
}

fn download(i: &Installer, file: &Path) -> Result<(), String> {
    // Desiste se a rede parar, mas não apressa uma conexão lenta.
    let ok = curl().args(["--speed-limit", "500", "--speed-time", "30", "-o"]).arg(file).arg(&i.url).status().is_ok_and(|s| s.success());
    ok.then_some(()).ok_or_else(|| t("O download falhou. Confira a internet e tente de novo.", "The download failed. Check the internet and try again.").into())
}

fn install(i: &Installer, file: &Path) -> Result<(), String> {
    let out = Command::new("pkexec").args(["/bin/sh", "-c", INSTALL, "kitty-rust"]).arg(file).arg(&i.sha256).stdin(Stdio::null()).output();
    let out = out.map_err(|e| tf("Não foi possível pedir a senha de administrador: {}", "Could not ask for the administrator password: {}", e))?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(65) => Err(t("O arquivo baixado não confere com o do GitHub e não foi instalado.", "The downloaded file does not match the one on GitHub and was not installed.").into()),
        Some(126 | 127) => Err(t("Atualização cancelada: a senha de administrador não foi confirmada.", "Update cancelled: the administrator password was not confirmed.").into()),
        _ => {
            let log = String::from_utf8_lossy(&out.stderr);
            let why = log.lines().rev().find(|l| l.starts_with("E:")).unwrap_or("apt-get");
            Err(tf("A instalação falhou: {}", "The installation failed: {}", why))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(tag: &str, name: &str, url: &str, digest: &str) -> Vec<u8> {
        serde_json::json!({ "tag_name": tag, "assets": [
            { "name": "outro.deb", "browser_download_url": "https://exemplo.com/outro.deb", "digest": null },
            { "name": name, "browser_download_url": url, "digest": digest },
        ]}).to_string().into_bytes()
    }

    #[test]
    fn only_a_trusted_installer_for_this_system() {
        let (name, sha) = ("kitty-rust_9.10.0_amd64.deb", format!("sha256:{}", "a1".repeat(32)));
        let url = format!("{FILES}v9.10.0/{name}");
        let got = |json: Vec<u8>, arch| parse(&json, arch).unwrap().installer;
        let r = parse(&reply("v9.10.0", name, &url, &sha), Some("amd64")).unwrap();
        assert!(r.newer());
        assert_eq!(r.installer.unwrap().sha256, "a1".repeat(32));
        assert_eq!(got(reply("v9.10.0", name, &url, &sha), Some("arm64")), None);
        assert_eq!(got(reply("v9.10.0", name, &url, &sha), None), None);
        assert_eq!(got(reply("v9.10.0", name, "https://exemplo.com/x.deb", &sha), Some("amd64")), None);
        assert_eq!(got(reply("v9.10.0", name, &url, "sha256:$(id)"), Some("amd64")), None);
        assert!(parse(&reply("v9.10.0/../x", name, &url, &sha), Some("amd64")).is_none());
        assert!(parse(b"<html>", Some("amd64")).is_none());
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(numbers("1.10.0") > numbers("1.9.9"));
        assert_eq!(numbers("1.0"), None);
        assert_eq!(numbers("1.0.+1"), None);
        let same = Release { version: VERSION.into(), installer: None };
        assert!(!same.newer());
        assert!(same.compare().contains("mesma versão"));
        let old = Release { version: "0.9.0".into(), installer: None };
        assert!(!old.newer() && old.compare().contains(VERSION) && old.compare().contains("0.9.0"));
    }
}
