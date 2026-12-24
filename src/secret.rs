//! Senhas salvas. No Windows são cifradas com a DPAPI: só a mesma conta de
//! usuário, no mesmo computador, consegue abrir. No Linux ficam no cofre do
//! sistema (Secret Service: GNOME Keyring, KWallet), e o JSON guarda só um
//! identificador. Sem cofre, a senha simplesmente não é gravada.

#[cfg(windows)]
mod imp {
    use base64::Engine;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: os ponteiros valem durante a chamada; a saída é copiada e
        // liberada com LocalFree, como a API exige.
        unsafe {
            let ok = if protect {
                CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            };
            if ok == 0 || out.pbData.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData as _);
            Some(v)
        }
    }

    pub fn seal(plain: &str) -> Option<String> {
        run(plain.as_bytes(), true).map(|v| base64::engine::general_purpose::STANDARD.encode(v))
    }
    pub fn open(sealed: &str) -> Option<String> {
        let raw = base64::engine::general_purpose::STANDARD.decode(sealed).ok()?;
        String::from_utf8(run(&raw, false)?).ok()
    }
    pub fn available() -> bool {
        true
    }
    pub fn start(_: bool) {}
    /// A senha cifrada mora no próprio JSON: não há o que apagar.
    pub fn forget(_: Vec<String>) {}
}

#[cfg(target_os = "linux")]
mod imp {
    use secret_service::blocking::{Collection, Item, SecretService};
    use secret_service::{EncryptionType, Error};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    const PREFIX: &str = "cofre:";
    static AVAILABLE: AtomicBool = AtomicBool::new(false);
    /// Um pedido de desbloqueio por vez, para não empilhar janelas do sistema.
    static UNLOCKING: AtomicBool = AtomicBool::new(false);

    fn attributes(id: &str) -> HashMap<&str, &str> {
        HashMap::from([("application", "kitty-rust"), ("id", id)])
    }

    fn connect() -> Result<SecretService<'static>, Error> {
        let r = SecretService::connect(EncryptionType::Dh);
        AVAILABLE.store(r.is_ok(), Ordering::Relaxed);
        r
    }

    /// Roda em outra linha, com prazo: um cofre parado não pode travar a tela.
    fn run<T: Send + 'static>(job: impl FnOnce() -> Result<T, Error> + Send + 'static) -> Option<T> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        match rx.recv_timeout(Duration::from_secs(3)).ok()? {
            Ok(v) => Some(v),
            Err(e) => {
                eprintln!("DIAG {e:?}");
                // Trancado ou ainda não criado: o sistema pergunta, sem segurar a tela.
                if matches!(e, Error::Locked | Error::NoResult) {
                    start(true);
                }
                None
            }
        }
    }

    fn unlocked(c: Collection) -> Result<Collection, Error> {
        if c.is_locked()? { Err(Error::Locked) } else { Ok(c) }
    }

    /// Procura em todo o cofre; `Ok(None)` se a senha não está nele.
    fn with_item<T>(id: &str, f: impl FnOnce(&Item) -> Result<T, Error>) -> Result<Option<T>, Error> {
        let ss = connect()?;
        let found = ss.search_items(attributes(id))?;
        match (found.unlocked.first(), found.locked.is_empty()) {
            (Some(i), _) => f(i).map(Some),
            (None, true) => Ok(None),
            (None, false) => Err(Error::Locked),
        }
    }

    pub fn available() -> bool {
        AVAILABLE.load(Ordering::Relaxed)
    }

    /// Confere se há cofre e, com `unlock`, pede ao sistema para abri-lo.
    pub fn start(unlock: bool) {
        if UNLOCKING.swap(true, Ordering::Relaxed) {
            return;
        }
        std::thread::spawn(move || {
            if let Ok(ss) = connect() {
                if unlock {
                    let _ = match ss.get_default_collection() {
                        Err(Error::NoResult) => ss.create_collection("Login", "default").map(|_| ()),
                        c => c.and_then(|c| c.unlock()),
                    };
                }
            }
            UNLOCKING.store(false, Ordering::Relaxed);
        });
    }

    pub fn seal(plain: &str) -> Option<String> {
        let (id, plain) = (format!("{:032x}", rand::random::<u128>()), plain.to_string());
        let sealed = format!("{PREFIX}{id}");
        run(move || {
            let ss = connect()?;
            let c = unlocked(ss.get_default_collection()?)?;
            let label = crate::i18n::t("KiTTY Rust: senha de sessão", "KiTTY Rust: session password");
            c.create_item(label, attributes(&id), plain.as_bytes(), false, "text/plain").map(|_| ())
        })?;
        Some(sealed)
    }

    pub fn open(sealed: &str) -> Option<String> {
        let id = sealed.strip_prefix(PREFIX)?.to_string();
        String::from_utf8(run(move || with_item(&id, |i| i.get_secret()))??).ok()
    }

    pub fn forget(sealed: Vec<String>) {
        let ids: Vec<String> = sealed.iter().filter_map(|s| s.strip_prefix(PREFIX)).map(String::from).collect();
        if !ids.is_empty() {
            run(move || ids.iter().try_for_each(|id| with_item(id, |i| i.delete()).map(|_| ())));
        }
    }

    #[cfg(test)]
    mod tests {
        /// Usa o cofre de verdade; rode só em um D-Bus de teste (veja CLAUDE.md).
        #[test]
        #[ignore]
        fn vault_round_trip() {
            let a = super::seal("sen#a ção").expect("cofre");
            let b = super::seal("outra").expect("cofre");
            assert!(!a.contains("sen#a"));
            assert_eq!(super::open(&a).as_deref(), Some("sen#a ção"));
            super::forget(vec![a.clone(), "base64-do-windows".into()]);
            assert_eq!(super::open(&a), None);
            assert_eq!(super::open(&b).as_deref(), Some("outra"));
            super::forget(vec![b]);
        }

        #[test]
        fn windows_value_is_ignored() {
            assert_eq!(super::open("AQAAANCMnd8BFdERjHoAwE"), None);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn seal(_: &str) -> Option<String> {
        None
    }
    pub fn open(_: &str) -> Option<String> {
        None
    }
    pub fn available() -> bool {
        false
    }
    pub fn start(_: bool) {}
    pub fn forget(_: Vec<String>) {}
}

pub use imp::{available, forget, start};

pub fn seal(plain: &str) -> String {
    if plain.is_empty() {
        return String::new();
    }
    imp::seal(plain).unwrap_or_default()
}

pub fn open(sealed: &str) -> Option<String> {
    if sealed.is_empty() {
        None
    } else {
        imp::open(sealed)
    }
}

pub fn failed() -> &'static str {
    crate::i18n::t(
        "A senha não foi guardada. Confira se o cofre de senhas do sistema está desbloqueado e salve de novo.",
        "The password was not stored. Check that the system password vault is unlocked and save again.",
    )
}
