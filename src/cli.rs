//! Linha de comando, compatível com as opções mais usadas do KiTTY:
//! `kitty.exe -load "Sessão"`, `kitty.exe usuario@servidor -P 2222 -i chave`.

use crate::config::{Protocol, Session};

#[derive(Default)]
pub struct Launch {
    pub load: Vec<String>,
    pub direct: Option<(Session, Option<String>)>,
}

pub fn parse(args: impl Iterator<Item = String>) -> Launch {
    let mut out = Launch::default();
    let mut s = Session::default();
    let mut password = None;
    let mut target = false;
    let mut port = None;
    let mut args = args.peekable();
    while let Some(a) = args.next() {
        match a.as_str() {
            "-load" | "-launch" => out.load.extend(args.next()),
            "-ssh" | "-telnet" | "-raw" | "-serial" => {
                s.protocol = match a.as_str() {
                    "-telnet" => Protocol::Telnet,
                    "-raw" => Protocol::Raw,
                    "-serial" => Protocol::Serial,
                    _ => Protocol::Ssh,
                };
                s.port = s.protocol.default_port();
            }
            "-P" => port = args.next().and_then(|p| p.parse().ok()),
            "-l" => s.user = args.next().unwrap_or_default(),
            "-pw" => password = args.next(),
            "-i" => s.key_file = args.next().unwrap_or_default(),
            "-cmd" => s.auto_command = args.next().unwrap_or_default().replace("\\n", "\n"),
            x if x.starts_with('-') => {}
            x if !target => {
                let user = s.user.clone();
                s.parse_target(x);
                if s.user.is_empty() {
                    s.user = user;
                }
                target = true;
            }
            x => {
                if let Ok(p) = x.parse() {
                    port = Some(p);
                }
            }
        }
    }
    if let Some(p) = port {
        s.port = p;
    }
    if target {
        out.direct = Some((s, password));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options() {
        let run = |s: &str| parse(s.split(' ').map(String::from));
        let l = run("-ssh ana@srv -P 2222 -pw x");
        let (s, pw) = l.direct.unwrap();
        assert_eq!((s.user.as_str(), s.host.as_str(), s.port, pw.as_deref()), ("ana", "srv", 2222, Some("x")));
        let (s, _) = run("-telnet 10.0.0.1 2323").direct.unwrap();
        assert_eq!((s.protocol, s.port), (Protocol::Telnet, 2323));
        assert_eq!(run("-load Matriz").load, ["Matriz"]);
    }
}
