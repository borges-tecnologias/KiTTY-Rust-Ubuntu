//! Abre a conexão TCP, direta ou por proxy SOCKS5/HTTP, e atende o lado
//! servidor do SOCKS5 usado pelos túneis dinâmicos.

use super::{Fail, Params};
use crate::config::ProxyKind;
use crate::i18n::{t, tf};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn direct(host: &str, port: u16) -> Result<TcpStream, Fail> {
    let addrs: Vec<_> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| Fail::new(tf("Endereço não encontrado: {}", "Address not found: {}", host)))?
        .collect();
    let mut last = Fail::new(tf("Endereço não encontrado: {}", "Address not found: {}", host));
    for a in addrs {
        match tokio::time::timeout(Duration::from_secs(15), TcpStream::connect(a)).await {
            Ok(Ok(s)) => {
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Ok(Err(e)) => last = e.into(),
            Err(_) => last = std::io::Error::from(std::io::ErrorKind::TimedOut).into(),
        }
    }
    Err(last)
}

pub async fn open(p: &Params) -> Result<TcpStream, Fail> {
    let s = &p.session;
    if s.host.trim().is_empty() {
        return Err(Fail::new(t("Informe o endereço do servidor.", "Enter the server address.")));
    }
    if s.proxy == ProxyKind::None {
        return direct(s.host.trim(), s.port).await;
    }
    let mut c = direct(s.proxy_host.trim(), s.proxy_port).await.map_err(|e| Fail::new(format!("Proxy: {}", e.message)))?;
    let pass = p.proxy_password.clone().unwrap_or_default();
    let work = async {
        match s.proxy {
            ProxyKind::Socks5 => socks5_client(&mut c, s.host.trim(), s.port, &s.proxy_user, &pass).await,
            _ => http_client(&mut c, s.host.trim(), s.port, &s.proxy_user, &pass).await,
        }
    };
    tokio::time::timeout(Duration::from_secs(20), work)
        .await
        .map_err(|_| Fail::new(t("O proxy não respondeu a tempo.", "The proxy did not answer in time.")))??;
    Ok(c)
}

async fn socks5_client(c: &mut TcpStream, host: &str, port: u16, user: &str, pass: &str) -> Result<(), Fail> {
    let auth = !user.is_empty();
    c.write_all(if auth { &[5, 2, 0, 2] } else { &[5, 1, 0] }).await?;
    let mut r = [0u8; 2];
    c.read_exact(&mut r).await?;
    if r == [5, 2] && auth {
        if user.len() > 255 || pass.len() > 255 {
            return Err(Fail::new(t("Usuário ou senha do proxy longos demais.", "Proxy user or password too long.")));
        }
        let mut m = vec![1, user.len() as u8];
        m.extend(user.as_bytes());
        m.push(pass.len() as u8);
        m.extend(pass.as_bytes());
        c.write_all(&m).await?;
        c.read_exact(&mut r).await?;
        if r[1] != 0 {
            return Err(Fail::new(t("O proxy recusou o usuário ou a senha.", "The proxy rejected the user or password.")));
        }
    } else if r != [5, 0] {
        return Err(Fail::new(t("O proxy não aceita este tipo de acesso.", "The proxy does not accept this kind of access.")));
    }
    if host.len() > 255 {
        return Err(Fail::new(t("Endereço longo demais.", "Address too long.")));
    }
    let mut m = vec![5, 1, 0, 3, host.len() as u8];
    m.extend(host.as_bytes());
    m.extend(port.to_be_bytes());
    c.write_all(&m).await?;
    let mut h = [0u8; 4];
    c.read_exact(&mut h).await?;
    if h[1] != 0 {
        return Err(Fail::new(tf("O proxy não conseguiu chegar ao servidor (código {}).", "The proxy could not reach the server (code {}).", h[1])));
    }
    let skip = match h[3] {
        1 => 6,
        4 => 18,
        _ => c.read_u8().await? as usize + 2,
    };
    let mut buf = vec![0; skip];
    c.read_exact(&mut buf).await?;
    Ok(())
}

async fn http_client(c: &mut TcpStream, host: &str, port: u16, user: &str, pass: &str) -> Result<(), Fail> {
    use base64::Engine;
    let target = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
    let mut req = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
    if !user.is_empty() {
        let cred = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
        req.push_str(&format!("Proxy-Authorization: Basic {cred}\r\n"));
    }
    req.push_str("\r\n");
    c.write_all(req.as_bytes()).await?;
    // Byte a byte para não engolir o começo da conversa com o servidor.
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 8192 {
            return Err(Fail::new(t("Resposta inválida do proxy.", "Invalid proxy response.")));
        }
        head.push(c.read_u8().await?);
    }
    let head = String::from_utf8_lossy(&head);
    let status = head.lines().next().unwrap_or("");
    if status.split(' ').nth(1).is_some_and(|c| c.starts_with('2')) {
        Ok(())
    } else {
        Err(Fail::new(tf("O proxy respondeu: {}", "The proxy answered: {}", status)))
    }
}

/// Recebe um pedido SOCKS5 e devolve o destino. A resposta de sucesso ou
/// falha é enviada depois com [`socks5_reply`].
pub async fn socks5_accept(c: &mut TcpStream) -> std::io::Result<(String, u16)> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    if c.read_u8().await? != 5 {
        return Err(bad());
    }
    let n = c.read_u8().await? as usize;
    let mut methods = vec![0; n];
    c.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        c.write_all(&[5, 0xff]).await?;
        return Err(bad());
    }
    c.write_all(&[5, 0]).await?;
    let mut h = [0u8; 4];
    c.read_exact(&mut h).await?;
    let host = match h[3] {
        1 => {
            let mut a = [0u8; 4];
            c.read_exact(&mut a).await?;
            std::net::Ipv4Addr::from(a).to_string()
        }
        4 => {
            let mut a = [0u8; 16];
            c.read_exact(&mut a).await?;
            std::net::Ipv6Addr::from(a).to_string()
        }
        3 => {
            let n = c.read_u8().await? as usize;
            let mut a = vec![0; n];
            c.read_exact(&mut a).await?;
            String::from_utf8(a).map_err(|_| bad())?
        }
        _ => return Err(bad()),
    };
    let port = c.read_u16().await?;
    if h[1] != 1 {
        socks5_reply(c, 7).await?;
        return Err(bad());
    }
    Ok((host, port))
}

pub async fn socks5_reply(c: &mut TcpStream, code: u8) -> std::io::Result<()> {
    c.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await
}
