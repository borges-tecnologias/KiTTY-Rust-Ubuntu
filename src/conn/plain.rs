//! Telnet (com negociação de terminal e tamanho) e TCP puro.

use super::{automation, Fail, FromConn, Link, Params, ToConn};
use crate::config::Protocol;
use crate::i18n::tf;
use crate::term::{encode, Size};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;
const ECHO: u8 = 1;
const SGA: u8 = 3;
const TTYPE: u8 = 24;
const NAWS: u8 = 31;

enum State {
    Data,
    Cr,
    Iac,
    Opt(u8),
    Sub,
    SubIac,
}

pub struct Telnet {
    state: State,
    sub: Vec<u8>,
    term: String,
    size: Size,
    naws: bool,
    /// Opções já aceitas de cada lado, para não responder em círculo.
    ours: [bool; 256],
    theirs: [bool; 256],
}

impl Telnet {
    pub fn new(term: &str, size: Size) -> Self {
        Self { state: State::Data, sub: vec![], term: term.into(), size, naws: false, ours: [false; 256], theirs: [false; 256] }
    }

    /// Separa os dados do terminal dos comandos; devolve (dados, resposta).
    pub fn receive(&mut self, input: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let (mut data, mut reply) = (Vec::with_capacity(input.len()), Vec::new());
        for &b in input {
            self.state = match std::mem::replace(&mut self.state, State::Data) {
                State::Cr if b == 0 => State::Data,
                State::Data | State::Cr => match b {
                    IAC => State::Iac,
                    b'\r' => {
                        data.push(b);
                        State::Cr
                    }
                    _ => {
                        data.push(b);
                        State::Data
                    }
                },
                State::Iac => match b {
                    IAC => {
                        data.push(IAC);
                        State::Data
                    }
                    DO | DONT | WILL | WONT => State::Opt(b),
                    SB => {
                        self.sub.clear();
                        State::Sub
                    }
                    _ => State::Data,
                },
                State::Opt(cmd) => {
                    self.negotiate(cmd, b, &mut reply);
                    State::Data
                }
                State::Sub if b == IAC => State::SubIac,
                State::Sub => {
                    if self.sub.len() < 1024 {
                        self.sub.push(b);
                    }
                    State::Sub
                }
                State::SubIac if b == SE => {
                    if self.sub.starts_with(&[TTYPE, 1]) {
                        reply.extend([IAC, SB, TTYPE, 0]);
                        reply.extend(self.term.to_uppercase().bytes());
                        reply.extend([IAC, SE]);
                    }
                    State::Data
                }
                State::SubIac => State::Sub,
            };
        }
        (data, reply)
    }

    fn negotiate(&mut self, cmd: u8, opt: u8, reply: &mut Vec<u8>) {
        let i = opt as usize;
        match cmd {
            WILL if matches!(opt, ECHO | SGA) => {
                if !self.theirs[i] {
                    self.theirs[i] = true;
                    reply.extend([IAC, DO, opt]);
                }
            }
            WILL => reply.extend([IAC, DONT, opt]),
            WONT => {
                if self.theirs[i] {
                    self.theirs[i] = false;
                    reply.extend([IAC, DONT, opt]);
                }
            }
            DO if matches!(opt, SGA | TTYPE | NAWS) => {
                if !self.ours[i] {
                    self.ours[i] = true;
                    reply.extend([IAC, WILL, opt]);
                    if opt == NAWS {
                        self.naws = true;
                        reply.extend(self.window());
                    }
                }
            }
            DO => reply.extend([IAC, WONT, opt]),
            _ => {
                if self.ours[i] {
                    self.ours[i] = false;
                    self.naws &= opt != NAWS;
                    reply.extend([IAC, WONT, opt]);
                }
            }
        }
    }

    fn window(&self) -> Vec<u8> {
        let mut v = vec![IAC, SB, NAWS];
        for b in [self.size.cols.to_be_bytes(), self.size.rows.to_be_bytes()].concat() {
            v.push(b);
            if b == IAC {
                v.push(IAC);
            }
        }
        v.extend([IAC, SE]);
        v
    }

    pub fn resize(&mut self, size: Size) -> Vec<u8> {
        self.size = size;
        if self.naws { self.window() } else { vec![] }
    }

    pub fn escape(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(data.len() + 2);
        for &b in data {
            out.push(b);
            match b {
                IAC => out.push(IAC),
                b'\r' => out.push(b'\n'),
                _ => {}
            }
        }
        out
    }
}

pub async fn run(p: Params, link: Link, mut rx: mpsc::UnboundedReceiver<ToConn>) -> Result<(), Fail> {
    link.log(tf("Conectando a {}…", "Connecting to {}…", p.session.address()));
    let (mut rd, mut wr) = super::proxy::open(&p).await?.into_split();
    link.event(FromConn::Connected);
    let telnet = p.session.protocol == Protocol::Telnet;
    let mut tn = Telnet::new(&p.session.term, p.size);
    let mut tasks = tokio::task::JoinSet::new();
    automation(&mut tasks, &p, &link);
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        tokio::select! {
            n = rd.read(&mut buf) => {
                let n = n?;
                if n == 0 { return Ok(()); }
                if telnet {
                    let (data, reply) = tn.receive(&buf[..n]);
                    if !reply.is_empty() { wr.write_all(&reply).await?; }
                    link.feed(&data);
                } else {
                    link.feed(&buf[..n]);
                }
            }
            cmd = rx.recv() => {
                let data = match cmd {
                    None => return Ok(()),
                    Some(ToConn::Data(d)) => d,
                    Some(ToConn::Text(t)) => encode(p.session.charset, &t),
                    Some(ToConn::Resize(size)) => {
                        let b = tn.resize(size);
                        if telnet && !b.is_empty() { wr.write_all(&b).await?; }
                        continue;
                    }
                    Some(_) => continue,
                };
                if p.session.local_echo { link.feed(&String::from_utf8_lossy(&data).replace('\r', "\r\n").into_bytes()); }
                let out = if telnet { Telnet::escape(&data) } else {
                    data.iter().flat_map(|&b| if b == b'\r' { vec![b'\r', b'\n'] } else { vec![b] }).collect()
                };
                wr.write_all(&out).await?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiation_split_and_no_loops() {
        let mut t = Telnet::new("xterm", Size { cols: 80, rows: 24 });
        let (d, r) = t.receive(&[b'a', IAC, DO]);
        assert_eq!((d, r), (vec![b'a'], vec![]));
        let (d, r) = t.receive(&[NAWS, b'b', IAC, IAC]);
        assert_eq!(d, [b'b', 255]);
        assert_eq!(r, [IAC, WILL, NAWS, IAC, SB, NAWS, 0, 80, 0, 24, IAC, SE]);
        assert!(t.receive(&[IAC, DO, NAWS]).1.is_empty());
        assert_eq!(t.receive(&[IAC, WILL, 99]).1, [IAC, DONT, 99]);
        let (_, r) = t.receive(&[IAC, SB, TTYPE, 1, IAC, SE]);
        assert_eq!(r, [&[IAC, SB, TTYPE, 0][..], b"XTERM", &[IAC, SE]].concat());
        assert_eq!(t.receive(b"x\r\0y").0, b"x\ry");
    }
}
