//! Importa sessões do KiTTY e do PuTTY originais, só lendo: o registro do
//! Windows (`HKCU\Software\...`) ou a pasta `Sessions` do modo portátil.
//! Senhas não são importadas: o formato antigo apenas as embaralha.

use crate::config::{Charset, Protocol, ProxyKind, Session, Tunnel, TunnelKind};
use std::collections::HashMap;
use std::path::Path;

type Values = HashMap<String, String>;

/// Desfaz o `%XX` usado nos nomes de sessão (bytes na página de código do Windows).
pub fn unmunge(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap_or(b'?'));
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    decode_ansi(&out)
}

fn decode_ansi(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(b).0.into_owned(),
    }
}

/// `L8080=host:80,D1080=,4R9000=[::1]:22`
fn parse_tunnels(s: &str) -> Vec<Tunnel> {
    let mut out = Vec::new();
    for item in s.split(',').filter(|x| !x.trim().is_empty()) {
        let (src, dst) = item.split_once('=').unwrap_or((item, ""));
        let src = src.trim().trim_start_matches(['4', '6']);
        let mut chars = src.chars();
        let kind = match chars.next() {
            Some('L') => TunnelKind::Local,
            Some('R') => TunnelKind::Remote,
            Some('D') => TunnelKind::Dynamic,
            _ => continue,
        };
        let rest = chars.as_str().replace('\\', "");
        let (addr, port) = rest.rsplit_once(':').unwrap_or(("", &rest));
        let Ok(listen_port) = port.parse() else { continue };
        let public = addr == "*" || addr == "0.0.0.0";
        // `D` com destino vazio, ou `L...=D` no formato antigo.
        let kind = if dst == "D" { TunnelKind::Dynamic } else { kind };
        let (host, tport) = match dst.replace('\\', "").rsplit_once(':') {
            Some((h, p)) => (h.trim_matches(['[', ']']).to_string(), p.parse().unwrap_or(0)),
            None => (String::new(), 0),
        };
        if kind != TunnelKind::Dynamic && (host.is_empty() || tport == 0) {
            continue;
        }
        out.push(Tunnel { kind, listen_port, target_host: host, target_port: tport, public });
    }
    out
}

fn to_session(name: &str, v: &Values) -> Option<Session> {
    let get = |k: &str| v.get(k).map(|s| s.trim()).unwrap_or("");
    let num = |k: &str| get(k).parse::<u32>().ok();
    let protocol = match get("Protocol") {
        "ssh" | "" => Protocol::Ssh,
        "telnet" => Protocol::Telnet,
        "raw" => Protocol::Raw,
        "serial" => Protocol::Serial,
        _ => return None,
    };
    let mut host = if protocol == Protocol::Serial { get("SerialLine") } else { get("HostName") }.to_string();
    if host.is_empty() {
        return None;
    }
    let mut user = get("UserName").to_string();
    if let Some((u, h)) = host.clone().rsplit_once('@') {
        if user.is_empty() {
            user = u.to_string();
        }
        host = h.to_string();
    }
    let folder = match get("Folder") {
        "Default" => "",
        f => f,
    };
    Some(Session {
        name: name.to_string(),
        folder: unmunge(folder).replace('\\', "/"),
        protocol,
        host,
        port: num("PortNumber").filter(|p| *p > 0 && *p < 65536).map(|p| p as u16).unwrap_or(protocol.default_port()),
        user,
        key_file: get("PublicKeyFile").to_string(),
        compression: num("Compression") == Some(1),
        use_agent: num("TryAgent") != Some(0),
        remote_command: get("RemoteCommand").to_string(),
        term: match get("TerminalType") {
            // O padrão antigo "xterm" limita a 8 cores; aqui há suporte completo.
            "" | "xterm" => "xterm-256color".into(),
            t => t.into(),
        },
        charset: match get("LineCodePage").to_ascii_uppercase() {
            c if c.contains("850") || c.contains("437") => Charset::Cp850,
            c if c.contains("8859") || c.contains("1252") => Charset::Windows1252,
            _ => Charset::Utf8,
        },
        notes: get("Comment").to_string(),
        auto_command: get("Autocommand").replace("\\n", "\n"),
        tunnels: parse_tunnels(get("PortForwardings")),
        proxy: match num("ProxyMethod") {
            Some(2) => ProxyKind::Socks5,
            Some(3) => ProxyKind::Http,
            _ => ProxyKind::None,
        },
        proxy_host: if num("ProxyMethod").unwrap_or(0) > 0 { get("ProxyHost").into() } else { String::new() },
        proxy_port: num("ProxyPort").map(|p| p as u16).unwrap_or(1080),
        proxy_user: get("ProxyUsername").to_string(),
        baud: num("SerialSpeed").unwrap_or(9600),
        data_bits: num("SerialDataBits").unwrap_or(8) as u8,
        stop_bits: if num("SerialStopHalfbits") == Some(4) { 2 } else { 1 },
        parity: match num("SerialParity") {
            Some(1) => 'O',
            Some(2) => 'E',
            _ => 'N',
        },
        flow: match num("SerialFlowControl") {
            Some(1) => 'X',
            Some(2) => 'R',
            _ => 'N',
        },
        ..Session::default()
    })
}

/// Lê um arquivo de sessão portátil: uma linha `Chave\valor\` por opção.
fn parse_file(text: &str) -> Values {
    text.lines()
        .filter_map(|l| {
            let l = l.trim_end_matches('\r');
            let (k, v) = l.split_once('\\')?;
            Some((k.to_string(), unmunge(v.strip_suffix('\\').unwrap_or(v))))
        })
        .collect()
}

pub fn from_dir(dir: &Path) -> Vec<Session> {
    let nested = dir.join("Sessions");
    let root = if nested.is_dir() { nested } else { dir.to_path_buf() };
    let mut out = Vec::new();
    walk(&root, "", &mut out, 0);
    out
}

fn walk(dir: &Path, folder: &str, out: &mut Vec<Session>, depth: u8) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let raw = e.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if depth < 6 {
                let sub = if folder.is_empty() { unmunge(&raw) } else { format!("{folder}/{}", unmunge(&raw)) };
                walk(&path, &sub, out, depth + 1);
            }
            continue;
        }
        if e.metadata().map(|m| m.len() > 1 << 20).unwrap_or(true) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let text = decode_ansi(&bytes);
        let values = parse_file(&text);
        if !values.contains_key("HostName") && !values.contains_key("SerialLine") {
            continue;
        }
        let name = unmunge(raw.strip_suffix(".ktx").unwrap_or(&raw));
        if let Some(mut s) = to_session(&name, &values) {
            if s.folder.is_empty() {
                s.folder = folder.to_string();
            }
            out.push(s);
        }
    }
}

#[cfg(windows)]
pub fn from_registry() -> Vec<Session> {
    use winreg::enums::{RegType, HKEY_CURRENT_USER};
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut out = Vec::new();
    for base in ["Software\\9bis.com\\KiTTY\\Sessions", "Software\\SimonTatham\\PuTTY\\Sessions"] {
        let Ok(root) = hkcu.open_subkey(base) else { continue };
        for key in root.enum_keys().flatten() {
            let Ok(sub) = root.open_subkey(&key) else { continue };
            let values: Values = sub
                .enum_values()
                .flatten()
                .filter_map(|(name, v)| {
                    let text = match v.vtype {
                        RegType::REG_DWORD if v.bytes.len() >= 4 => {
                            u32::from_le_bytes([v.bytes[0], v.bytes[1], v.bytes[2], v.bytes[3]]).to_string()
                        }
                        RegType::REG_SZ | RegType::REG_EXPAND_SZ => {
                            sub.get_value::<String, _>(&name).ok()?
                        }
                        _ => return None,
                    };
                    Some((name, text))
                })
                .collect();
            if let Some(s) = to_session(&unmunge(&key), &values) {
                out.push(s);
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn from_registry() -> Vec<Session> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_file() {
        let text = "Present\\1\\\r\nHostName\\admin@10.1.1.1\\\r\nProtocol\\ssh\\\r\nPortNumber\\2222\\\r\nComment\\Servidor%20da%20matriz\\\r\nPortForwardings\\L8080=intranet:80,D1080=,R9000=127.0.0.1:22\\\r\nLineCodePage\\CP850\\\r\nAutocommand\\cd%20/var\\n ls\\\r\n";
        let s = to_session(&unmunge("S%E3o%20Jos%E9"), &parse_file(text)).unwrap();
        assert_eq!((s.name.as_str(), s.user.as_str(), s.host.as_str(), s.port), ("São José", "admin", "10.1.1.1", 2222));
        assert_eq!(s.notes, "Servidor da matriz");
        assert_eq!(s.charset, Charset::Cp850);
        assert_eq!(s.auto_command, "cd /var\n ls");
        assert_eq!(s.tunnels.len(), 3);
        assert_eq!(s.tunnels[1].kind, TunnelKind::Dynamic);
    }

    #[test]
    fn unmunge_edges() {
        assert_eq!(unmunge("100%"), "100%");
        assert_eq!(unmunge("a%2"), "a%2");
        assert_eq!(unmunge("a%20"), "a ");
        assert_eq!(unmunge("%é"), "%é");
    }
}
