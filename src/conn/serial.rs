//! Porta serial (consoles de roteadores, switches, microcontroladores).

use super::{automation, Fail, FromConn, Link, Params, ToConn};
use crate::i18n::tf;
use crate::term::encode;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

pub fn ports() -> Vec<String> {
    serialport::available_ports().map(|v| v.into_iter().map(|p| p.port_name).collect()).unwrap_or_default()
}

struct StopOnDrop(Arc<AtomicBool>);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub async fn run(p: Params, link: Link, mut rx: mpsc::UnboundedReceiver<ToConn>) -> Result<(), Fail> {
    use serialport::{DataBits, FlowControl, Parity, StopBits};
    let s = &p.session;
    link.log(tf("Abrindo a porta {}…", "Opening port {}…", &s.host));
    let mut port = serialport::new(s.host.trim(), s.baud)
        .data_bits(match s.data_bits {
            5 => DataBits::Five,
            6 => DataBits::Six,
            7 => DataBits::Seven,
            _ => DataBits::Eight,
        })
        .stop_bits(if s.stop_bits == 2 { StopBits::Two } else { StopBits::One })
        .parity(match s.parity {
            'O' => Parity::Odd,
            'E' => Parity::Even,
            _ => Parity::None,
        })
        .flow_control(match s.flow {
            'X' => FlowControl::Software,
            'R' => FlowControl::Hardware,
            _ => FlowControl::None,
        })
        .timeout(Duration::from_millis(40))
        .open()
        .map_err(|e| Fail::new(tf("Não foi possível abrir a porta serial: {}", "Could not open the serial port: {}", e)))?;
    let mut reader = port.try_clone().map_err(|e| Fail::new(e.to_string()))?;
    link.event(FromConn::Connected);

    let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
    let (err_tx, mut err_rx) = mpsc::unbounded_channel::<std::io::Error>();
    let (l, flag) = (link.clone(), stop.0.clone());
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while !flag.load(Ordering::Relaxed) {
            match reader.read(&mut buf) {
                Ok(0) => std::thread::sleep(Duration::from_millis(5)),
                Ok(n) => l.feed(&buf[..n]),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock) => {}
                Err(e) => {
                    let _ = err_tx.send(e);
                    return;
                }
            }
        }
    });

    // Escrita em linha própria: com controle de fluxo ela pode ficar parada.
    let (wr_tx, wr_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let flag = stop.0.clone();
    std::thread::spawn(move || {
        while let Ok(data) = wr_rx.recv() {
            let mut rest = &data[..];
            while !rest.is_empty() && !flag.load(Ordering::Relaxed) {
                match port.write(rest) {
                    Ok(n) => rest = &rest[n..],
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
                    Err(_) => return,
                }
            }
        }
    });

    let mut tasks = tokio::task::JoinSet::new();
    automation(&mut tasks, &p, &link);
    loop {
        tokio::select! {
            e = err_rx.recv() => return Err(e.map(Fail::from).unwrap_or_else(Fail::ended)),
            cmd = rx.recv() => {
                let data = match cmd {
                    None => return Ok(()),
                    Some(ToConn::Data(d)) => d,
                    Some(ToConn::Text(t)) => encode(p.session.charset, &t),
                    Some(_) => continue,
                };
                if p.session.local_echo { link.feed(&data); }
                if wr_tx.send(data).is_err() { return Err(Fail::new(crate::i18n::t("A porta serial parou de responder.", "The serial port stopped responding."))); }
            }
        }
    }
}
