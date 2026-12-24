//! Janelas gráficas do servidor na tela deste computador, como no `ssh -X` do
//! Ubuntu. O servidor recebe um código de autorização falso; o verdadeiro, do
//! Xauthority, só entra aqui, na hora de falar com a tela.

/// Código falso, um por conexão SSH.
pub type Cookie = [u8; 16];

pub const PROTOCOL: &str = "MIT-MAGIC-COOKIE-1";

#[cfg(target_os = "linux")]
mod imp {
    use super::{Cookie, PROTOCOL};
    use std::io::{Error, Result};
    use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};
    use tokio::io::{copy_bidirectional, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
    use x11rb::reexports::x11rb_protocol::{parse_display::parse_display, xauth};
    use x11rb::rust_connection::DefaultStream;

    struct Display {
        fd: OwnedFd,
        local: bool,
        screen: u32,
        /// Protocolo e código verdadeiros; vazios se a tela não pede autorização.
        auth: (Vec<u8>, Vec<u8>),
    }

    /// Liga na tela de `DISPLAY` e lê a autorização dela, que pode mudar com o tempo.
    async fn open() -> Result<Display> {
        let job = || {
            let d = parse_display(None).map_err(Error::other)?;
            let mut last = Error::other("DISPLAY");
            for address in d.connect_instruction() {
                match DefaultStream::connect(&address) {
                    Ok((stream, (family, host))) => {
                        // Sem Xauthority legível, tenta sem código: a tela decide.
                        let auth = xauth::get_auth(family, &host, d.display).ok().flatten().unwrap_or_default();
                        // SAFETY: `into_raw_fd` entrega a posse do descritor.
                        let fd = unsafe { OwnedFd::from_raw_fd(stream.into_raw_fd()) };
                        return Ok(Display { fd, local: family == xauth::Family::LOCAL, screen: d.screen as u32, auth });
                    }
                    Err(e) => last = e,
                }
            }
            Err(last)
        };
        tokio::task::spawn_blocking(job).await.map_err(Error::other)?
    }

    /// Número da tela, se ela existe e responde.
    pub async fn screen() -> Option<u32> {
        open().await.ok().map(|d| d.screen)
    }

    fn padded(n: usize) -> usize {
        n.next_multiple_of(4)
    }

    /// Lê o primeiro pacote do programa e troca o código falso pelo verdadeiro.
    /// `None` se o código não confere.
    async fn greeting(from: &mut (impl AsyncRead + Unpin), fake: &Cookie) -> Result<Option<[u8; 12]>> {
        let mut head = [0; 12];
        from.read_exact(&mut head).await?;
        let len = |i: usize| match head[0] {
            b'B' => u16::from_be_bytes([head[i], head[i + 1]]) as usize,
            _ => u16::from_le_bytes([head[i], head[i + 1]]) as usize,
        };
        let (name, data) = (len(6), len(8));
        if !matches!(head[0], b'B' | b'l') || name != PROTOCOL.len() || data != fake.len() {
            return Ok(None);
        }
        let mut auth = vec![0; padded(name) + padded(data)];
        from.read_exact(&mut auth).await?;
        let good = &auth[..name] == PROTOCOL.as_bytes() && &auth[padded(name)..][..data] == fake;
        Ok(good.then_some(head))
    }

    fn with_auth(mut head: [u8; 12], (name, data): &(Vec<u8>, Vec<u8>)) -> Vec<u8> {
        for (i, n) in [(6, name.len() as u16), (8, data.len() as u16)] {
            let n = if head[0] == b'B' { n.to_be_bytes() } else { n.to_le_bytes() };
            head[i..i + 2].copy_from_slice(&n);
        }
        let mut out = head.to_vec();
        for part in [name, data] {
            out.extend(part);
            out.resize(padded(out.len()), 0);
        }
        out
    }

    /// Une um programa do servidor à tela.
    pub async fn relay(mut channel: impl AsyncRead + AsyncWrite + Unpin, fake: &Cookie) -> Result<()> {
        let Some(head) = greeting(&mut channel, fake).await? else {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        };
        let d = open().await?;
        let first = with_auth(head, &d.auth);
        // O descritor já vem no modo sem bloqueio.
        if d.local {
            join(tokio::net::UnixStream::from_std(d.fd.into())?, channel, &first).await
        } else {
            join(tokio::net::TcpStream::from_std(d.fd.into())?, channel, &first).await
        }
    }

    async fn join(mut screen: impl AsyncRead + AsyncWrite + Unpin, mut channel: impl AsyncRead + AsyncWrite + Unpin, first: &[u8]) -> Result<()> {
        screen.write_all(first).await?;
        copy_bidirectional(&mut screen, &mut channel).await.map(|_| ())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        async fn swap(order: u8, cookie: &[u8], real: &(Vec<u8>, Vec<u8>)) -> Option<Vec<u8>> {
            let head = [order, 0, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            let packet = with_auth(head, &(PROTOCOL.into(), cookie.to_vec()));
            let mut rest = packet.as_slice();
            let head = greeting(&mut rest, &[7; 16]).await.unwrap()?;
            assert!(rest.is_empty());
            Some(with_auth(head, real))
        }

        #[tokio::test]
        async fn only_the_fake_cookie_becomes_the_real_one() {
            let real = (PROTOCOL.as_bytes().to_vec(), vec![9; 16]);
            for order in [b'l', b'B'] {
                let out = swap(order, &[7; 16], &real).await.unwrap();
                assert_eq!(out.len(), 12 + 20 + 16);
                assert_eq!(out[6..10], if order == b'l' { [18, 0, 16, 0] } else { [0, 18, 0, 16] });
                assert_eq!(out[32..], [9; 16]);
            }
            assert_eq!(swap(b'l', &[7; 16], &Default::default()).await.unwrap().len(), 12);
            assert!(swap(b'l', &[8; 16], &real).await.is_none());
            assert!(swap(b'l', &[], &real).await.is_none());
            assert!(swap(b'x', &[7; 16], &real).await.is_none());
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use tokio::io::{AsyncRead, AsyncWrite};
    pub async fn screen() -> Option<u32> {
        None
    }
    pub async fn relay(_: impl AsyncRead + AsyncWrite + Unpin, _: &super::Cookie) -> std::io::Result<()> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

pub use imp::{relay, screen};
