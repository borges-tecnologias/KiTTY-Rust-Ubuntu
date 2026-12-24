//! Recursos próprios de cada sistema: transparência, bandeja, cantos, som e
//! janelas de arquivo.

use crate::app::App;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
    use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    /// Janela invisível que recebe os cliques no ícone da bandeja.
    static TRAY: AtomicIsize = AtomicIsize::new(0);
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
    const TRAY_MSG: u32 = WM_APP + 1;

    fn hwnd() -> HWND {
        WINDOW.load(Ordering::Relaxed) as HWND
    }

    pub fn attach(window: &winit::window::Window) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = window.window_handle() {
            if let RawWindowHandle::Win32(h) = h.as_raw() {
                WINDOW.store(h.hwnd.get(), Ordering::Relaxed);
                let round: u32 = 2;
                // SAFETY: janela viva e ponteiro para um u32, como a API pede.
                unsafe { DwmSetWindowAttribute(hwnd(), DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const u32 as _, 4) };
            }
        }
    }

    pub fn set_opacity(value: f32) {
        if hwnd().is_null() {
            return;
        }
        // SAFETY: chamadas simples sobre a janela do próprio programa.
        unsafe {
            let style = GetWindowLongPtrW(hwnd(), GWL_EXSTYLE);
            if value >= 0.995 {
                if style & WS_EX_LAYERED as isize != 0 {
                    SetLayeredWindowAttributes(hwnd(), 0, 255, LWA_ALPHA);
                }
                return;
            }
            SetWindowLongPtrW(hwnd(), GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
            SetLayeredWindowAttributes(hwnd(), 0, (value.clamp(0.3, 1.0) * 255.0) as u8, LWA_ALPHA);
        }
    }

    pub fn beep() {
        // SAFETY: sem ponteiros.
        unsafe { MessageBeep(MB_OK) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn icon_data(owner: HWND) -> NOTIFYICONDATAW {
        // SAFETY: estrutura C simples, válida toda em zero.
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = owner;
        d.uID = 1;
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = TRAY_MSG;
        let tip = wide(crate::i18n::t("KiTTY — clique para abrir", "KiTTY — click to open"));
        d.szTip[..tip.len()].copy_from_slice(&tip);
        // O ícone do executável; se faltar, o padrão do sistema.
        // SAFETY: consulta de recursos do próprio módulo.
        unsafe {
            d.hIcon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as _);
            if d.hIcon.is_null() {
                d.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
            }
        }
        d
    }

    fn restore() {
        let d = icon_data(TRAY.load(Ordering::Relaxed) as HWND);
        // SAFETY: janelas do próprio programa. Mostra antes de tirar o ícone.
        unsafe {
            ShowWindow(hwnd(), SW_SHOW);
            SetForegroundWindow(hwnd());
            Shell_NotifyIconW(NIM_DELETE, &d);
        }
    }

    unsafe extern "system" fn tray_proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == TRAY_MSG {
            if matches!(lp as u32, WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONUP) {
                restore();
            }
            return 0;
        }
        if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) && IsWindowVisible(hwnd()) == 0 {
            // O Explorer reiniciou e apagou os ícones: põe de volta ou mostra a janela.
            if Shell_NotifyIconW(NIM_ADD, &icon_data(w)) == 0 {
                restore();
            }
            return 0;
        }
        DefWindowProcW(w, msg, wp, lp)
    }

    fn tray_window() -> HWND {
        let old = TRAY.load(Ordering::Relaxed);
        if old != 0 {
            return old as HWND;
        }
        let class = wide("KiTTYRustTray");
        // SAFETY: registro e criação de janela comuns; `class` vive até o fim.
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(tray_proc);
            wc.hInstance = module;
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc);
            TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
            let w = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), module, std::ptr::null());
            TRAY.store(w as isize, Ordering::Relaxed);
            w
        }
    }

    pub fn to_tray() -> bool {
        let w = tray_window();
        // Só esconde depois que o ícone existe, para a janela nunca se perder.
        // SAFETY: janelas do próprio programa.
        unsafe {
            if w.is_null() || hwnd().is_null() || Shell_NotifyIconW(NIM_ADD, &icon_data(w)) == 0 {
                return false;
            }
            ShowWindow(hwnd(), SW_HIDE);
        }
        true
    }

    /// Ao sair, para não deixar um ícone morto na bandeja.
    pub fn cleanup() {
        let w = TRAY.load(Ordering::Relaxed);
        if w != 0 {
            // SAFETY: idem.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(w as HWND)) };
        }
    }

    /// A janela do Windows trata as mensagens do programa enquanto está aberta.
    pub fn run(job: impl FnOnce() + Send + 'static) {
        job()
    }
    pub fn dialog() -> rfd::FileDialog {
        rfd::FileDialog::new()
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use ksni::blocking::{Handle, TrayMethods};
    use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, WindowHandle, XlibDisplayHandle, XlibWindowHandle};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{mpsc, Mutex};
    use std::time::Duration;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::*;
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    static WINDOW: AtomicU32 = AtomicU32::new(0);
    static TRAY: Mutex<Option<Handle<Icon>>> = Mutex::new(None);

    pub fn attach(window: &winit::window::Window) {
        if let Ok(RawWindowHandle::Xlib(h)) = window.window_handle().map(|h| h.as_raw()) {
            WINDOW.store(h.window as u32, Ordering::Relaxed);
        }
    }

    type Done = Result<(), Box<dyn std::error::Error>>;

    /// Fala com o X11 por uma conexão própria, que serve em qualquer linha.
    fn x11(job: impl FnOnce(&RustConnection, Window, Window) -> Done) -> bool {
        let window = WINDOW.load(Ordering::Relaxed);
        let run = || -> Done {
            let (c, screen) = x11rb::connect(None)?;
            job(&c, window, c.setup().roots[screen].root)?;
            // Espera o servidor receber tudo antes de fechar a conexão.
            Ok(c.sync()?)
        };
        window != 0 && run().is_ok()
    }

    fn atom(c: &RustConnection, name: &str) -> Result<Atom, Box<dyn std::error::Error>> {
        Ok(c.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }

    /// Pedido ao gerenciador de janelas.
    fn ask(c: &RustConnection, w: Window, root: Window, kind: &str, data: [u32; 5]) -> Done {
        let e = ClientMessageEvent::new(32, w, atom(c, kind)?, data);
        c.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, e)?;
        Ok(())
    }

    /// Com a janela na bandeja, ela também sai da barra e do Alt+Tab.
    fn skip_taskbar(c: &RustConnection, w: Window, root: Window, on: bool) -> Done {
        let (bar, pager) = (atom(c, "_NET_WM_STATE_SKIP_TASKBAR")?, atom(c, "_NET_WM_STATE_SKIP_PAGER")?);
        ask(c, w, root, "_NET_WM_STATE", [on as u32, bar, pager, 1, 0])
    }

    pub fn set_opacity(value: f32) {
        x11(|c, w, _| {
            let opacity = atom(c, "_NET_WM_WINDOW_OPACITY")?;
            if value >= 0.995 {
                c.delete_property(w, opacity)?;
            } else {
                let v = (value.clamp(0.3, 1.0) as f64 * u32::MAX as f64) as u32;
                c.change_property32(PropMode::REPLACE, w, opacity, AtomEnum::CARDINAL, &[v])?;
            }
            Ok(())
        });
    }

    /// O ambiente gráfico troca a campainha do X11 pelo som de alerta dele.
    pub fn beep() {
        x11(|c, _, _| {
            c.bell(0)?;
            Ok(())
        });
    }

    struct Icon;

    impl ksni::Tray for Icon {
        fn id(&self) -> String {
            "kitty-rust".into()
        }
        fn title(&self) -> String {
            "KiTTY".into()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            let (mut data, size) = crate::logo::icon(64);
            // RGBA para ARGB, como o protocolo pede.
            data.chunks_exact_mut(4).for_each(|p| p.rotate_right(1));
            vec![ksni::Icon { width: size as i32, height: size as i32, data }]
        }
        fn activate(&mut self, _: i32, _: i32) {
            restore();
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            let label = crate::i18n::t("Abrir o KiTTY", "Open KiTTY").into();
            vec![ksni::menu::StandardItem { label, activate: Box::new(|_| restore()), ..Default::default() }.into()]
        }
        /// A bandeja sumiu (o ambiente gráfico reiniciou): mostra a janela.
        fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
            restore();
            true
        }
    }

    fn restore() {
        // Mostra a janela antes de tirar o ícone, para ela nunca se perder.
        let shown = x11(|c, w, root| {
            skip_taskbar(c, w, root, false)?;
            // 2: pedido direto do usuário, que o gerenciador não recusa.
            ask(c, w, root, "_NET_ACTIVE_WINDOW", [2, 0, 0, 0, 0])
        });
        if shown {
            cleanup();
        }
    }

    pub fn to_tray() -> bool {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok(icon) = Icon.spawn() else { return };
            // Só esconde depois que o ícone existe e se ainda houver quem espere.
            if tx.send(()).is_err() {
                icon.shutdown();
                return;
            }
            if let Some(old) = TRAY.lock().unwrap().replace(icon) {
                old.shutdown();
            }
            let hidden = x11(|c, w, root| {
                // 3: minimizada. Vem antes: o GNOME não minimiza o que já saiu da barra.
                ask(c, w, root, "WM_CHANGE_STATE", [3, 0, 0, 0, 0])?;
                skip_taskbar(c, w, root, true)
            });
            if !hidden {
                cleanup();
            }
        });
        rx.recv_timeout(Duration::from_secs(3)).is_ok()
    }

    pub fn cleanup() {
        if let Some(icon) = TRAY.lock().unwrap().take() {
            icon.shutdown();
        }
    }

    /// A janela de arquivo é de outro programa: esperar aqui congelaria a tela.
    pub fn run(job: impl FnOnce() + Send + 'static) {
        std::thread::spawn(job);
    }

    struct Parent(u32);
    impl HasWindowHandle for Parent {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            // SAFETY: só o número da janela é usado, e ela dura até o fim do programa.
            Ok(unsafe { WindowHandle::borrow_raw(XlibWindowHandle::new(self.0 as _).into()) })
        }
    }
    impl HasDisplayHandle for Parent {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            // SAFETY: sem ponteiro de conexão.
            Ok(unsafe { DisplayHandle::borrow_raw(XlibDisplayHandle::new(None, 0).into()) })
        }
    }

    pub fn dialog() -> rfd::FileDialog {
        match WINDOW.load(Ordering::Relaxed) {
            0 => rfd::FileDialog::new(),
            w => rfd::FileDialog::new().set_parent(&Parent(w)),
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn attach(_: &winit::window::Window) {}
    pub fn set_opacity(_: f32) {}
    pub fn beep() {}
    pub fn to_tray() -> bool {
        false
    }
    pub fn cleanup() {}
    pub fn run(job: impl FnOnce() + Send + 'static) {
        job()
    }
}

pub use imp::{beep, cleanup, set_opacity, to_tray};

pub fn attach(window: &winit::window::Window, ctx: &egui::Context) {
    imp::attach(window);
    let _ = CTX.set(ctx.clone());
}

type Then = Box<dyn FnOnce(&mut App, Vec<PathBuf>) + Send>;

static CTX: OnceLock<egui::Context> = OnceLock::new();
static PICKED: Mutex<Vec<(Then, Vec<PathBuf>)>> = Mutex::new(Vec::new());
/// Uma janela de arquivo por vez.
static PICKING: AtomicBool = AtomicBool::new(false);

pub enum Pick {
    File,
    Files,
    Folder,
    /// Com o nome sugerido.
    Save(String),
}

/// Abre a janela de arquivo do sistema. `then` roda na linha da interface, e só
/// se algo foi escolhido; até lá a tela pode ter mudado.
pub fn pick(kind: Pick, title: &'static str, then: impl FnOnce(&mut App, Vec<PathBuf>) + Send + 'static) {
    if PICKING.swap(true, Ordering::Relaxed) {
        return;
    }
    imp::run(move || {
        let paths = choose(kind, title);
        PICKING.store(false, Ordering::Relaxed);
        if !paths.is_empty() {
            PICKED.lock().unwrap().push((Box::new(then), paths));
            if let Some(c) = CTX.get() {
                c.request_repaint();
            }
        }
    });
}

/// Escolhas feitas desde o último quadro.
pub fn picked() -> Vec<(Then, Vec<PathBuf>)> {
    std::mem::take(&mut PICKED.lock().unwrap())
}

fn choose(kind: Pick, title: &str) -> Vec<PathBuf> {
    // Fora do Windows, a variável responde no lugar da janela, para os testes.
    #[cfg(not(windows))]
    if let Some(p) = std::env::var_os("KITTY_PICK") {
        return vec![p.into()];
    }
    #[cfg(any(windows, target_os = "linux"))]
    {
        let d = imp::dialog().set_title(title);
        match kind {
            Pick::File => d.pick_file().into_iter().collect(),
            Pick::Files => d.pick_files().unwrap_or_default(),
            Pick::Folder => d.pick_folder().into_iter().collect(),
            Pick::Save(name) => d.set_file_name(name).save_file().into_iter().collect(),
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (kind, title);
        Vec::new()
    }
}

/// Grava um arquivo que só o dono pode ler; o ssh recusa chaves abertas a todos.
pub fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(path)?;
    // O modo acima só vale para arquivo novo.
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    f.write_all(data)
}


pub fn downloads_dir() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| std::path::PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(|| ".".into())
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn private_file_is_closed_to_others() {
        use std::os::unix::fs::PermissionsExt;
        let p = std::env::temp_dir().join(format!("kitty-key-{}", std::process::id()));
        std::fs::write(&p, "conteúdo antigo e maior").unwrap();
        std::fs::set_permissions(&p, PermissionsExt::from_mode(0o644)).unwrap();
        super::write_private(&p, b"chave").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"chave");
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = std::fs::remove_file(p);
    }
}
