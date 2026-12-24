//! Painel de arquivos: lista, envia e baixa pela própria conexão SSH.

use super::{ssh::Client, FromConn, Link};
use crate::i18n::{t, tf};
use russh::client::Handle;
use russh_sftp::client::SftpSession;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

pub enum Cmd {
    List(String),
    Download { remote: String, dir: PathBuf },
    Upload { local: PathBuf, dir: String },
    Mkdir(String),
    Rename(String, String),
    Delete { path: String, is_dir: bool },
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

pub enum Event {
    Listing { path: String, entries: Vec<Entry> },
    Progress { name: String, done: u64, total: u64, upload: bool },
    Done(String),
    Error(String),
    /// O servidor não tem SFTP.
    Unavailable(String),
}

pub fn join(dir: &str, name: &str) -> String {
    if dir.ends_with('/') { format!("{dir}{name}") } else { format!("{dir}/{name}") }
}

pub fn parent(path: &str) -> String {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) | None => "/".into(),
        Some((p, _)) => p.into(),
    }
}

/// Nome seguro para gravar no Windows: o servidor não escolhe a pasta.
pub fn safe_name(remote: &str) -> String {
    let base = remote.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let s: String = base.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let s = s.trim_end_matches(['.', ' ']).to_string();
    let stem = s.split('.').next().unwrap_or("").to_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    if s.is_empty() || device { format!("_{s}") } else { s }
}

fn free_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (1..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

struct Job<'a> {
    link: &'a Link,
    cancel: &'a AtomicBool,
    name: String,
    total: u64,
    upload: bool,
    done: u64,
    last: Instant,
}

impl Job<'_> {
    fn step(&mut self, n: usize) -> Result<(), String> {
        self.done += n as u64;
        if self.cancel.load(Ordering::Relaxed) {
            return Err(t("Transferência cancelada", "Transfer cancelled").into());
        }
        if self.last.elapsed() > Duration::from_millis(80) || self.done >= self.total {
            self.last = Instant::now();
            self.link.event(FromConn::Sftp(Event::Progress { name: self.name.clone(), done: self.done, total: self.total, upload: self.upload }));
        }
        Ok(())
    }
}

pub(super) async fn run(handle: Arc<Handle<Client>>, link: Link, cancel: Arc<AtomicBool>, mut rx: mpsc::UnboundedReceiver<Cmd>) {
    let send = |e: Event| link.event(FromConn::Sftp(e));
    let open = async {
        let ch = handle.channel_open_session().await.map_err(|e| e.to_string())?;
        ch.request_subsystem(true, "sftp").await.map_err(|e| e.to_string())?;
        SftpSession::new(ch.into_stream()).await.map_err(|e| e.to_string())
    };
    let sftp = match tokio::time::timeout(Duration::from_secs(15), open).await {
        Ok(Ok(s)) => s,
        _ => {
            send(Event::Unavailable(t("Este servidor não oferece transferência de arquivos (SFTP).", "This server does not offer file transfer (SFTP).").into()));
            return;
        }
    };
    let mut cwd = sftp.canonicalize(".").await.map(|p| p.to_string()).unwrap_or_else(|_| "/".into());
    let mut next = Some(Cmd::List(cwd.clone()));
    loop {
        let cmd = match next.take() {
            Some(c) => c,
            None => match rx.recv().await {
                Some(c) => c,
                None => return,
            },
        };
        let result = match cmd {
            Cmd::List(path) => match list(&sftp, &path).await {
                Ok(entries) => {
                    cwd = path.clone();
                    send(Event::Listing { path, entries });
                    Ok(None)
                }
                Err(e) => Err(e),
            },
            Cmd::Download { remote, dir } => download(&sftp, &link, &cancel, &remote, &dir)
                .await
                .map(|p| Some(tf("Baixado: {}", "Downloaded: {}", p.display()))),
            Cmd::Upload { local, dir } => {
                let r = upload(&sftp, &link, &cancel, &local, &dir).await;
                next = Some(Cmd::List(cwd.clone()));
                r.map(|n| Some(tf("Enviado: {}", "Uploaded: {}", n)))
            }
            Cmd::Mkdir(p) => {
                next = Some(Cmd::List(cwd.clone()));
                sftp.create_dir(p).await.map(|_| None).map_err(|e| e.to_string())
            }
            Cmd::Rename(a, b) => {
                next = Some(Cmd::List(cwd.clone()));
                sftp.rename(a, b).await.map(|_| None).map_err(|e| e.to_string())
            }
            Cmd::Delete { path, is_dir } => {
                next = Some(Cmd::List(cwd.clone()));
                let r = if is_dir { sftp.remove_dir(path).await } else { sftp.remove_file(path).await };
                r.map(|_| Some(t("Excluído", "Deleted").to_string())).map_err(|e| {
                    if is_dir { tf("Não foi possível excluir (a pasta precisa estar vazia): {}", "Could not delete (the folder must be empty): {}", e) } else { e.to_string() }
                })
            }
        };
        match result {
            Ok(Some(m)) => send(Event::Done(m)),
            Ok(None) => {}
            Err(e) => send(Event::Error(e)),
        }
    }
}

async fn list(sftp: &SftpSession, path: &str) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    for e in sftp.read_dir(path.to_string()).await.map_err(|e| e.to_string())? {
        let name = e.file_name().to_string();
        if name == "." || name == ".." {
            continue;
        }
        let mut m = e.metadata();
        // Atalho para pasta deve abrir como pasta.
        if m.is_symlink() {
            if let Ok(real) = sftp.metadata(join(path, &name)).await {
                m = real;
            }
        }
        out.push(Entry { name, is_dir: m.is_dir(), size: m.len() });
    }
    out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(out)
}

async fn download(sftp: &SftpSession, link: &Link, cancel: &AtomicBool, remote: &str, dir: &Path) -> Result<PathBuf, String> {
    let name = safe_name(remote);
    let err = |e: &dyn std::fmt::Display| format!("{name}: {e}");
    let total = sftp.metadata(remote.to_string()).await.map(|m| m.len()).unwrap_or(0);
    let mut src = sftp.open(remote.to_string()).await.map_err(|e| err(&e))?;
    tokio::fs::create_dir_all(dir).await.map_err(|e| err(&e))?;
    let part = free_path(dir, &format!("{name}.part"));
    let mut job = Job { link, cancel, name: name.clone(), total, upload: false, done: 0, last: Instant::now() };
    let work = async {
        let mut dst = tokio::fs::File::create(&part).await.map_err(|e| err(&e))?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = src.read(&mut buf).await.map_err(|e| err(&e))?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n]).await.map_err(|e| err(&e))?;
            job.step(n)?;
        }
        dst.flush().await.map_err(|e| err(&e))
    };
    if let Err(e) = work.await {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }
    let path = free_path(dir, &name);
    tokio::fs::rename(&part, &path).await.map_err(|e| err(&e))?;
    Ok(path)
}

async fn upload(sftp: &SftpSession, link: &Link, cancel: &AtomicBool, local: &Path, dir: &str) -> Result<String, String> {
    let name = local.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let err = |e: &dyn std::fmt::Display| format!("{name}: {e}");
    let meta = tokio::fs::metadata(local).await.map_err(|e| err(&e))?;
    if meta.is_dir() {
        return Err(tf("“{}” é uma pasta. Envie os arquivos de dentro dela ou um .zip.", "“{}” is a folder. Upload the files inside it or a .zip.", &name));
    }
    let mut src = tokio::fs::File::open(local).await.map_err(|e| err(&e))?;
    let mut dst = sftp.create(join(dir, &name)).await.map_err(|e| err(&e))?;
    let mut job = Job { link, cancel, name: name.clone(), total: meta.len(), upload: true, done: 0, last: Instant::now() };
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = src.read(&mut buf).await.map_err(|e| err(&e))?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n]).await.map_err(|e| err(&e))?;
        job.step(n)?;
    }
    dst.shutdown().await.map_err(|e| err(&e))?;
    Ok(name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_server_stay_in_folder() {
        assert_eq!(safe_name("/etc/passwd"), "passwd");
        assert_eq!(safe_name("/x/..\\..\\evil.exe"), ".._.._evil.exe");
        assert_eq!(safe_name("/x/.."), "_");
        assert_eq!(safe_name("/x/con.txt"), "_con.txt");
        assert_eq!(safe_name("/x/a:b"), "a_b");
        assert_eq!(safe_name("/x/relatório.pdf"), "relatório.pdf");
    }

    #[test]
    fn paths() {
        assert_eq!(parent("/home/ana"), "/home");
        assert_eq!(parent("/home"), "/");
        assert_eq!(parent("/"), "/");
        assert_eq!(join("/", "a"), "/a");
    }
}
