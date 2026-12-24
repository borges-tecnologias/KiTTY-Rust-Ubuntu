//! SSH 2: chave do servidor, autenticação, terminal, túneis e SFTP.

use super::{automation, proxy, sftp, x11, Fail, FromConn, HostAnswer, HostQuestion, Hosts, Link, Params, ToConn};
use crate::config::{Tunnel, TunnelKind};
use crate::i18n::{t, tf};
use crate::term::encode;
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse as Kbd};
use russh::keys::agent::client::AgentClient;
use russh::keys::{Algorithm, EcdsaCurve, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{cipher, compression, kex, mac, ChannelMsg, MethodKind, MethodSet, Preferred};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

type Targets = Arc<Mutex<HashMap<u32, (String, u16)>>>;

pub struct Client {
    link: Link,
    hosts: Hosts,
    id: String,
    targets: Targets,
    /// Só existe se a sessão pediu as janelas gráficas.
    x11: Arc<OnceLock<x11::Cookie>>,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn auth_banner(&mut self, banner: &str, _: &mut client::Session) -> Result<(), Self::Error> {
        self.link.feed(banner.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes());
        Ok(())
    }

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else { return Ok(false) };
        let Ok(text) = key.to_openssh() else { return Ok(false) };
        let text = text.split(' ').take(2).collect::<Vec<_>>().join(" ");
        let known = self.hosts.get(&self.id);
        if known.as_deref() == Some(text.as_str()) {
            self.link.log(t("Identidade do servidor confirmada", "Server identity confirmed"));
            return Ok(true);
        }
        let (reply, rx) = oneshot::channel();
        self.link.event(FromConn::HostKey(HostQuestion {
            host: self.id.clone(),
            algorithm: key.algorithm().to_string(),
            fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
            changed: known.is_some(),
            reply,
        }));
        match rx.await {
            Ok(HostAnswer::Save) => {
                self.hosts.put(&self.id, &text);
                Ok(true)
            }
            Ok(HostAnswer::Once) => Ok(true),
            _ => Ok(false),
        }
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _address: &str,
        port: u32,
        _from: &str,
        _from_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let target = self.targets.lock().unwrap().get(&port).cloned();
        let Some((host, port)) = target else { return Ok(()) };
        let link = self.link.clone();
        tokio::spawn(async move {
            match TcpStream::connect((host.as_str(), port)).await {
                Ok(mut tcp) => {
                    reply.accept().await;
                    let _ = copy_bidirectional(&mut tcp, &mut channel.into_stream()).await;
                }
                Err(e) => {
                    reply.reject(russh::ChannelOpenFailure::ConnectFailed).await;
                    link.log(format!("{host}:{port}: {}", super::io_message(&e)));
                }
            }
        });
        Ok(())
    }

    async fn server_channel_open_x11(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _from: &str,
        _from_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        // Sem pedido nosso, `reply` é descartado e o canal, recusado.
        let Some(fake) = self.x11.get().copied() else { return Ok(()) };
        let link = self.link.clone();
        tokio::spawn(async move {
            reply.accept().await;
            if let Err(e) = x11::relay(channel.into_stream(), &fake).await {
                link.log(tf("Janela gráfica (X11): {}", "Graphical window (X11): {}", super::io_message(&e)));
            }
        });
        Ok(())
    }
}

fn preferred(p: &Params, known: Option<&str>) -> Preferred {
    let base = Preferred::default();
    let mut kexs = base.kex.to_vec();
    let mut keys = base.key.to_vec();
    let mut ciphers = base.cipher.to_vec();
    let mut macs = base.mac.to_vec();
    kexs.extend([kex::ECDH_SHA2_NISTP256, kex::ECDH_SHA2_NISTP384, kex::ECDH_SHA2_NISTP521, kex::DH_G16_SHA512]);
    if p.session.legacy_algorithms {
        kexs.extend([kex::DH_G14_SHA1, kex::DH_GEX_SHA1, kex::DH_G1_SHA1]);
        ciphers.extend([cipher::AES_256_CBC, cipher::AES_192_CBC, cipher::AES_128_CBC, cipher::TRIPLE_DES_CBC]);
        macs.extend([mac::HMAC_SHA1_ETM, mac::HMAC_SHA1]);
    } else {
        // Assinaturas SHA-1 (ssh-rsa) só no modo de compatibilidade.
        keys.retain(|k| *k != Algorithm::Rsa { hash: None });
    }
    // Pede primeiro o tipo de chave já conhecido, para não acusar troca à toa.
    if let Some(kind) = known.and_then(|k| k.split(' ').next()) {
        let same = |a: &Algorithm| match a {
            Algorithm::Rsa { .. } => kind == "ssh-rsa",
            Algorithm::Ecdsa { curve } => kind == match curve {
                EcdsaCurve::NistP256 => "ecdsa-sha2-nistp256",
                EcdsaCurve::NistP384 => "ecdsa-sha2-nistp384",
                EcdsaCurve::NistP521 => "ecdsa-sha2-nistp521",
            },
            a => a.as_str() == kind,
        };
        keys.sort_by_key(|a| !same(a));
    }
    Preferred {
        kex: Cow::Owned(kexs),
        key: Cow::Owned(keys),
        cipher: Cow::Owned(ciphers),
        mac: Cow::Owned(macs),
        compression: if p.session.compression {
            Cow::Owned(vec![compression::ZLIB_LEGACY, compression::ZLIB, compression::NONE])
        } else {
            Cow::Owned(vec![compression::NONE])
        },
        ..base
    }
}

fn fail(e: russh::Error) -> Fail {
    use russh::Error as E;
    match e {
        E::IO(e) => e.into(),
        E::UnknownKey => Fail { message: t("Conexão cancelada: a identidade do servidor não foi aceita.", "Connection cancelled: the server identity was not accepted.").into(), error: false },
        E::NoCommonAlgo { .. } => Fail::new(t(
            "O servidor só oferece criptografia antiga. Edite a sessão e ligue “Aceitar algoritmos antigos” em Autenticação.",
            "The server only offers old encryption. Edit the session and turn on “Accept old algorithms” under Authentication.",
        )),
        E::KeepaliveTimeout | E::InactivityTimeout => Fail::new(t("O servidor parou de responder.", "The server stopped responding.")),
        E::HUP | E::Disconnect | E::SendError | E::RecvError => Fail::new(t("A conexão foi interrompida pelo outro lado.", "The connection was cut by the other side.")),
        e => Fail::new(tf("Erro SSH: {}", "SSH error: {}", e)),
    }
}

pub async fn run(p: Params, link: Link, mut rx: mpsc::UnboundedReceiver<ToConn>) -> Result<(), Fail> {
    let s = &p.session;
    link.log(tf("Conectando a {}…", "Connecting to {}…", s.address()));
    let tcp = proxy::open(&p).await?;
    let id = format!("{}:{}", s.host.trim().to_lowercase(), s.port);
    let known = p.hosts.get(&id);
    let mut config = client::Config::default();
    config.client_id = russh::SshId::Standard(Cow::Borrowed(concat!("SSH-2.0-KiTTY_", env!("CARGO_PKG_VERSION"))));
    config.preferred = preferred(&p, known.as_deref());
    config.keepalive_interval = (!p.keepalive.is_zero()).then_some(p.keepalive);
    config.keepalive_max = 3;
    config.nodelay = true;
    let targets: Targets = Default::default();
    let x11_cookie: Arc<OnceLock<x11::Cookie>> = Default::default();
    let handler = Client { link: link.clone(), hosts: p.hosts.clone(), id, targets: targets.clone(), x11: x11_cookie.clone() };
    link.log(t("Negociando criptografia…", "Negotiating encryption…"));
    let mut handle = client::connect_stream(Arc::new(config), tcp, handler).await.map_err(fail)?;

    let mut user = s.user.trim().to_string();
    if user.is_empty() {
        let a = link.ask(tf("Entrar em {}", "Sign in to {}", &s.host), String::new(), vec![(t("Usuário", "User").into(), true)], false).await;
        user = a.and_then(|a| a.values.into_iter().next()).ok_or_else(cancelled)?.trim().to_string();
        link.event(FromConn::User(user.clone()));
    }
    authenticate(&mut handle, &p, &user, &link).await?;
    link.log(tf("Autenticado como {}", "Signed in as {}", &user));

    let handle = Arc::new(handle);
    let mut channel = handle.channel_open_session().await.map_err(fail)?;
    channel.request_pty(false, &s.term, p.size.cols as u32, p.size.rows as u32, 0, 0, &[]).await.map_err(fail)?;
    // O pedido vem antes do terminal, para o servidor já definir DISPLAY nele.
    let mut x11_reply = false;
    if s.x11_forwarding {
        if let Some(screen) = x11::screen().await {
            let fake: x11::Cookie = rand::random();
            let _ = x11_cookie.set(fake);
            let hex: String = fake.iter().map(|b| format!("{b:02x}")).collect();
            channel.request_x11(true, false, x11::PROTOCOL, hex, screen).await.map_err(fail)?;
            x11_reply = true;
        } else {
            link.warn(t("Janelas gráficas (X11): nenhuma tela disponível neste computador. A conexão segue sem elas.", "Graphical windows (X11): no display available on this computer. The connection continues without them."));
        }
    }
    if s.remote_command.trim().is_empty() {
        channel.request_shell(true).await.map_err(fail)?;
    } else {
        channel.exec(true, s.remote_command.as_bytes()).await.map_err(fail)?;
    }
    link.event(FromConn::Connected);

    let mut tasks = JoinSet::new();
    for tn in &s.tunnels {
        tunnel(&mut tasks, tn.clone(), handle.clone(), targets.clone(), link.clone()).await;
    }
    automation(&mut tasks, &p, &link);

    let mut files: Option<mpsc::UnboundedSender<sftp::Cmd>> = None;
    let mut status = None;
    loop {
        tokio::select! {
            msg = channel.wait() => match msg {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => link.feed(&data),
                Some(ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status),
                Some(ChannelMsg::ExitSignal { .. }) => status = Some(255),
                // As respostas vêm na ordem dos pedidos: a primeira é a do X11.
                Some(ChannelMsg::Success) if x11_reply => {
                    x11_reply = false;
                    link.log(t("Janelas gráficas (X11) ligadas", "Graphical windows (X11) enabled"));
                }
                Some(ChannelMsg::Failure) if x11_reply => {
                    x11_reply = false;
                    link.warn(t("Janelas gráficas (X11): o servidor recusou. A conexão segue sem elas.", "Graphical windows (X11): the server refused. The connection continues without them."));
                }
                Some(ChannelMsg::Failure) => return Err(Fail::new(t("O servidor não permitiu abrir um terminal.", "The server did not allow a terminal."))),
                Some(ChannelMsg::Close) => break,
                Some(_) => {}
                None => break,
            },
            cmd = rx.recv() => {
                let data = match cmd {
                    None => break,
                    Some(ToConn::Data(d)) => d,
                    Some(ToConn::Text(t)) => encode(s.charset, &t),
                    Some(ToConn::Resize(z)) => {
                        channel.window_change(z.cols as u32, z.rows as u32, 0, 0).await.map_err(fail)?;
                        continue;
                    }
                    Some(ToConn::OpenSftp(cancel)) => {
                        if files.as_ref().is_none_or(|f| f.is_closed()) {
                            let (tx, frx) = mpsc::unbounded_channel();
                            files = Some(tx);
                            tasks.spawn(sftp::run(handle.clone(), link.clone(), cancel, frx));
                        }
                        continue;
                    }
                    Some(ToConn::Sftp(c)) => {
                        if let Some(f) = &files { let _ = f.send(c); }
                        continue;
                    }
                };
                if s.local_echo { link.feed(&data); }
                channel.data_bytes(data).await.map_err(fail)?;
            }
        }
    }
    // Sem código de saída, o canal caiu junto com a rede: vale reconectar.
    if status.is_none() && handle.is_closed() {
        return Err(Fail::new(t("A conexão caiu.", "The connection dropped.")));
    }
    let _ = handle.disconnect(russh::Disconnect::ByApplication, "", "").await;
    Ok(())
}

fn cancelled() -> Fail {
    Fail { message: t("Entrada cancelada", "Sign-in cancelled").into(), error: false }
}

/// Lê a chave privada (OpenSSH, PEM ou .ppk do PuTTY), pedindo a senha dela se houver.
async fn load_key(path: &str, link: &Link) -> Result<Option<PrivateKey>, Fail> {
    let text = match tokio::fs::read_to_string(path).await {
        Ok(t) => t,
        Err(e) => {
            link.log(tf("Não foi possível ler a chave: {}", "Could not read the key: {}", super::io_message(&e)));
            return Ok(None);
        }
    };
    let first = russh::keys::decode_secret_key(&text, None);
    let error = match first {
        Ok(k) if !k.is_encrypted() => return Ok(Some(k)),
        Ok(_) => String::new(),
        Err(e) => e.to_string(),
    };
    let ppk_plain = text.lines().any(|l| l.trim() == "Encryption: none");
    let looks_encrypted = text.contains("ENCRYPTED") || (text.starts_with("PuTTY-User-Key-File") && !ppk_plain) || text.contains("OPENSSH PRIVATE KEY");
    if !looks_encrypted || ppk_plain {
        link.log(tf("Chave não reconhecida: {}", "Unrecognised key: {}", error));
        return Ok(None);
    }
    let mut note = String::new();
    for _ in 0..3 {
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let a = link
            .ask(tf("Senha da chave {}", "Passphrase for {}", name), note.clone(), vec![(t("Senha da chave", "Passphrase").into(), false)], false)
            .await
            .ok_or_else(cancelled)?;
        let pass = a.values.into_iter().next().unwrap_or_default();
        let source = text.clone();
        // A derivação da senha é pesada de propósito; fora da tarefa de rede.
        let key = tokio::task::spawn_blocking(move || russh::keys::decode_secret_key(&source, Some(&pass)).ok()).await.ok().flatten();
        if let Some(k) = key {
            return Ok(Some(k));
        }
        note = t("Senha incorreta. Tente de novo.", "Wrong passphrase. Try again.").into();
    }
    Ok(None)
}

async fn try_agent(h: &mut Handle<Client>, user: &str, hash: Option<HashAlg>, link: &Link) -> Option<AuthResult> {
    #[cfg(windows)]
    let mut agent = match AgentClient::connect_pageant().await {
        Ok(a) => a.dynamic(),
        Err(_) => AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await.ok()?.dynamic(),
    };
    #[cfg(not(windows))]
    let mut agent = AgentClient::connect_env().await.ok()?.dynamic();
    let keys = agent.request_identities().await.ok()?;
    let mut last = None;
    // O servidor costuma derrubar a conexão após 6 tentativas.
    for id in keys.into_iter().take(4) {
        let russh::keys::agent::AgentIdentity::PublicKey { key, comment } = id else { continue };
        link.log(tf("Tentando a chave “{}” do agente", "Trying agent key “{}”", comment));
        let hash = if key.algorithm().is_rsa() { hash } else { None };
        match h.authenticate_publickey_with(user, key, hash, &mut agent).await {
            Ok(AuthResult::Success) => return Some(AuthResult::Success),
            Ok(r @ AuthResult::Failure { partial_success: true, .. }) => return Some(r),
            Ok(r) => last = Some(r),
            Err(_) => return last,
        }
    }
    last
}

async fn authenticate(h: &mut Handle<Client>, p: &Params, user: &str, link: &Link) -> Result<(), Fail> {
    let s = &p.session;
    let mut methods = match h.authenticate_none(user).await.map_err(fail)? {
        AuthResult::Success => return Ok(()),
        AuthResult::Failure { remaining_methods, .. } => remaining_methods,
    };
    let has = |m: &MethodSet, k: MethodKind| m.iter().any(|x| *x == k);

    if has(&methods, MethodKind::PublicKey) {
        let hash = h.best_supported_rsa_hash().await.ok().flatten().unwrap_or(Some(HashAlg::Sha512));
        if !s.key_file.trim().is_empty() {
            if let Some(key) = load_key(s.key_file.trim(), link).await? {
                link.log(t("Tentando a chave privada…", "Trying the private key…"));
                match h.authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash)).await.map_err(fail)? {
                    AuthResult::Success => return Ok(()),
                    AuthResult::Failure { remaining_methods, partial_success } => {
                        methods = remaining_methods;
                        if !partial_success {
                            link.log(t("O servidor não aceitou a chave", "The server did not accept the key"));
                        }
                    }
                }
            }
        }
        if s.use_agent && has(&methods, MethodKind::PublicKey) {
            match try_agent(h, user, hash, link).await {
                Some(AuthResult::Success) => return Ok(()),
                Some(AuthResult::Failure { remaining_methods, .. }) => methods = remaining_methods,
                None => {}
            }
        }
    }

    let title = format!("{user}@{}", s.host);
    let mut saved = p.password.clone().filter(|x| !x.is_empty());
    let mut note = String::new();
    let mut tries = 0;
    while tries < 4 {
        tries += 1;
        if has(&methods, MethodKind::Password) {
            let (pw, save, was_saved) = match saved.take() {
                Some(pw) => (pw, false, true),
                None => {
                    let a = link
                        .ask(title.clone(), note.clone(), vec![(t("Senha", "Password").into(), false)], crate::secret::available())
                        .await
                        .ok_or_else(cancelled)?;
                    (a.values.into_iter().next().unwrap_or_default(), a.save, false)
                }
            };
            match h.authenticate_password(user, pw.clone()).await.map_err(fail)? {
                AuthResult::Success => {
                    link.event(FromConn::Password(pw, save));
                    return Ok(());
                }
                AuthResult::Failure { remaining_methods, partial_success } => {
                    methods = remaining_methods;
                    if partial_success {
                        link.event(FromConn::Password(pw, save));
                        note.clear();
                    } else if was_saved {
                        note = t("A senha guardada não foi aceita.", "The saved password was not accepted.").into();
                    } else {
                        note = t("Senha incorreta. Tente de novo.", "Wrong password. Try again.").into();
                    }
                }
            }
        } else if has(&methods, MethodKind::KeyboardInteractive) {
            let mut r = h.authenticate_keyboard_interactive_start(user, None::<String>).await.map_err(fail)?;
            let mut to_save = None;
            loop {
                match r {
                    Kbd::Success => {
                        if let Some((pw, save)) = to_save {
                            link.event(FromConn::Password(pw, save));
                        }
                        return Ok(());
                    }
                    Kbd::Failure { remaining_methods, partial_success } => {
                        methods = remaining_methods;
                        note = if partial_success { String::new() } else { t("O servidor não aceitou a resposta. Tente de novo.", "The server did not accept the answer. Try again.").into() };
                        break;
                    }
                    Kbd::InfoRequest { instructions, prompts, .. } => {
                        let single = prompts.len() == 1 && !prompts[0].echo;
                        let values = if prompts.is_empty() {
                            vec![]
                        } else if let Some(pw) = saved.take().filter(|_| single) {
                            vec![pw]
                        } else {
                            let is_pw = single && ["assword", "senha"].iter().any(|w| prompts[0].prompt.to_lowercase().contains(w));
                            let fields = prompts.iter().map(|q| (clean(&q.prompt), q.echo)).collect();
                            let text = if note.is_empty() { clean(&instructions) } else { note.clone() };
                            let a = link.ask(title.clone(), text, fields, is_pw && crate::secret::available()).await.ok_or_else(cancelled)?;
                            if is_pw {
                                to_save = a.values.first().cloned().map(|v| (v, a.save));
                            }
                            a.values
                        };
                        r = h.authenticate_keyboard_interactive_respond(values).await.map_err(fail)?;
                    }
                }
            }
        } else {
            return Err(Fail::new(t(
                "O servidor não aceitou o acesso. Ele só permite entrar com chave: configure uma em Autenticação.",
                "The server did not grant access. It only allows key sign-in: set one up under Authentication.",
            )));
        }
    }
    Err(Fail::new(t("Muitas tentativas de senha.", "Too many password attempts.")))
}

fn clean(s: &str) -> String {
    s.trim().trim_end_matches(':').chars().filter(|c| !c.is_control() || *c == '\n').collect()
}

async fn tunnel(tasks: &mut JoinSet<()>, tn: Tunnel, handle: Arc<Handle<Client>>, targets: Targets, link: Link) {
    let addr = if tn.public { "0.0.0.0" } else { "127.0.0.1" };
    if tn.kind == TunnelKind::Remote {
        targets.lock().unwrap().insert(tn.listen_port as u32, (tn.target_host.clone(), tn.target_port));
        match handle.tcpip_forward(addr, tn.listen_port as u32).await {
            Ok(_) => link.log(tf("Túnel aberto no servidor, porta {}", "Tunnel open on the server, port {}", tn.listen_port)),
            Err(_) => link.log(tf("O servidor recusou o túnel na porta {}", "The server refused the tunnel on port {}", tn.listen_port)),
        }
        return;
    }
    let listener = match TcpListener::bind((addr, tn.listen_port)).await {
        Ok(l) => l,
        Err(_) => {
            link.log(tf("Túnel: a porta {} já está em uso", "Tunnel: port {} is already in use", tn.listen_port));
            return;
        }
    };
    link.log(tf("Túnel aberto na porta {}", "Tunnel open on port {}", tn.listen_port));
    tasks.spawn(async move {
        let mut conns = JoinSet::new();
        loop {
            while conns.try_join_next().is_some() {}
            let Ok((mut tcp, from)) = listener.accept().await else {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                continue;
            };
            let (tn, handle, link) = (tn.clone(), handle.clone(), link.clone());
            conns.spawn(async move {
                let dynamic = tn.kind == TunnelKind::Dynamic;
                let (host, port) = if dynamic {
                    match proxy::socks5_accept(&mut tcp).await {
                        Ok(x) => x,
                        Err(_) => return,
                    }
                } else {
                    (tn.target_host, tn.target_port)
                };
                match handle.channel_open_direct_tcpip(host.clone(), port as u32, from.ip().to_string(), from.port() as u32).await {
                    Ok(ch) => {
                        if dynamic && proxy::socks5_reply(&mut tcp, 0).await.is_err() {
                            return;
                        }
                        let _ = copy_bidirectional(&mut tcp, &mut ch.into_stream()).await;
                    }
                    Err(_) => {
                        if dynamic {
                            let _ = proxy::socks5_reply(&mut tcp, 5).await;
                        }
                        link.log(tf("Túnel: o servidor não alcançou {}", "Tunnel: the server could not reach {}", format!("{host}:{port}")));
                    }
                }
            });
        }
    });
}
