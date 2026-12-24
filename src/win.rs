//! Recursos próprios do Windows: transparência, bandeja, cantos e som.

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

    pub fn pick_file(title: &str) -> Option<std::path::PathBuf> {
        rfd::FileDialog::new().set_title(title).pick_file()
    }
    pub fn pick_files(title: &str) -> Vec<std::path::PathBuf> {
        rfd::FileDialog::new().set_title(title).pick_files().unwrap_or_default()
    }
    pub fn pick_folder(title: &str) -> Option<std::path::PathBuf> {
        rfd::FileDialog::new().set_title(title).pick_folder()
    }
    pub fn save_file(title: &str, name: &str) -> Option<std::path::PathBuf> {
        rfd::FileDialog::new().set_title(title).set_file_name(name).save_file()
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;
    pub fn attach(_: &winit::window::Window) {}
    pub fn set_opacity(_: f32) {}
    pub fn beep() {}
    pub fn to_tray() -> bool {
        false
    }
    pub fn cleanup() {}
    pub fn pick_file(_: &str) -> Option<PathBuf> {
        std::env::var_os("KITTY_PICK").map(|p| p.into())
    }
    /// Fora do Windows não há seletor; a variável serve para testes.
    pub fn pick_files(_: &str) -> Vec<PathBuf> {
        std::env::var_os("KITTY_PICK").map(|p| vec![p.into()]).unwrap_or_default()
    }
    pub fn pick_folder(_: &str) -> Option<PathBuf> {
        None
    }
    pub fn save_file(_: &str, _: &str) -> Option<PathBuf> {
        None
    }
}

pub use imp::*;

pub fn downloads_dir() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|h| std::path::PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(|| ".".into())
}
