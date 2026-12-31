pub const MAIN_TITLE: &str = "WinWhisperFlow";
pub const OVERLAY_TITLE: &str = "WinWhisperFlow Overlay";

#[cfg(target_os = "windows")]
mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, OnceLock};

    use parking_lot::Mutex;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
        DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, LoadIconW,
        LoadImageW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
        SetForegroundWindow, TrackPopupMenu, TranslateMessage, GWL_EXSTYLE, HWND_TOPMOST,
        IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE, MF_STRING, MSG, SW_SHOW,
        SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WINDOW_STYLE, WM_DESTROY,
        WM_LBUTTONDBLCLK, WM_LBUTTONUP, WS_BORDER, WS_CAPTION, WS_DLGFRAME, WS_MAXIMIZEBOX,
        WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, SendMessageW,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, ICON_BIG, ICON_SMALL, WM_SETICON,
    };
    use windows::Win32::UI::WindowsAndMessaging::{HICON, WM_APP};

    use super::{MAIN_TITLE, OVERLAY_TITLE};

    const TRAY_ICON_ID: u32 = 1;
    const TRAY_CALLBACK_MSG: u32 = WM_APP + 81;
    const CMD_SHOW: usize = 1;
    const CMD_TOGGLE: usize = 2;
    const CMD_EXIT: usize = 3;

    pub static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

    struct TrayCallbacks {
        on_show: Arc<dyn Fn() + Send + Sync>,
        on_toggle: Arc<dyn Fn() + Send + Sync>,
        on_exit: Arc<dyn Fn() + Send + Sync>,
    }

    struct TrayState {
        callback_message: u32,
        taskbar_created: u32,
        show_message: u32,
        icon: isize,
    }

    static CALLBACKS: OnceLock<TrayCallbacks> = OnceLock::new();
    static STATE: OnceLock<Mutex<Option<TrayState>>> = OnceLock::new();

    fn state() -> &'static Mutex<Option<TrayState>> {
        STATE.get_or_init(|| Mutex::new(None))
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn find_window(title: &str) -> Option<HWND> {
        let w = wide(title);
        unsafe { FindWindowW(PCWSTR::null(), PCWSTR(w.as_ptr())).ok() }
    }

    pub fn show_main_window() {
        if let Some(hwnd) = find_window(MAIN_TITLE) {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    pub fn hide_main_window() {
        if let Some(hwnd) = find_window(MAIN_TITLE) {
            unsafe {
                let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
            }
        }
    }

    pub fn signal_show() {
        if let Some(hwnd) = find_window("WinWhisperFlowTrayWindow") {
            let msg = state().lock().as_ref().map(|st| st.show_message).unwrap_or(0);
            if msg != 0 {
                unsafe {
                    let _ = PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0));
                }
                return;
            }
        }
        show_main_window();
    }

    pub fn request_exit() {
        EXIT_REQUESTED.store(true, Ordering::SeqCst);
        if let Some(hwnd) = find_window(MAIN_TITLE) {
            unsafe {
                let _ = PostMessageW(
                    Some(hwnd),
                    windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn load_tray_icon() -> HICON {
        unsafe {
            if let Some(path) = crate::paths::asset_dir("Icon.ico") {
                if path.is_file() {
                    let w = wide(&path.to_string_lossy());
                    if let Ok(handle) = LoadImageW(
                        None,
                        PCWSTR(w.as_ptr()),
                        IMAGE_ICON,
                        0,
                        0,
                        LR_LOADFROMFILE | LR_DEFAULTSIZE,
                    ) {
                        return HICON(handle.0);
                    }
                }
            }
            LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
        }
    }

    fn fill_notify_data(hwnd: HWND, icon: HICON, callback_message: u32) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW::default();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ICON_ID;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = callback_message;
        data.hIcon = icon;
        let tip: Vec<u16> = "WinWhisperFlow".encode_utf16().collect();
        let len = tip.len().min(data.szTip.len() - 1);
        data.szTip[..len].copy_from_slice(&tip[..len]);
        data
    }

    fn add_icon() {
        let guard = state().lock();
        let Some(st) = guard.as_ref() else {
            return;
        };
        let Some(hwnd) = find_window("WinWhisperFlowTrayWindow") else {
            return;
        };
        let icon = HICON(st.icon as *mut core::ffi::c_void);
        let data = fill_notify_data(hwnd, icon, st.callback_message);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &data);
        }
    }

    fn invoke_show() {
        if let Some(cb) = CALLBACKS.get() {
            crate::paths::log_line("[tray] show");
            (cb.on_show)();
        } else {
            crate::paths::log_line("[tray] show: no callbacks");
        }
    }

    fn invoke_toggle() {
        if let Some(cb) = CALLBACKS.get() {
            (cb.on_toggle)();
        }
    }

    fn invoke_exit() {
        if let Some(cb) = CALLBACKS.get() {
            (cb.on_exit)();
        }
    }

    fn open_menu(hwnd: HWND) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let show = wide("Show WinWhisperFlow");
            let toggle = wide("Start / stop dictation");
            let exit = wide("Exit");
            let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW, PCWSTR(show.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_TOGGLE, PCWSTR(toggle.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, PCWSTR(exit.as_ptr()));
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let result = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                Some(0),
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            match result.0 as usize {
                CMD_SHOW => invoke_show(),
                CMD_TOGGLE => invoke_toggle(),
                CMD_EXIT => invoke_exit(),
                _ => {}
            }
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let (callback_message, taskbar_created, show_message) = {
            let guard = state().lock();
            match guard.as_ref() {
                Some(st) => (st.callback_message, st.taskbar_created, st.show_message),
                None => (0, 0, 0),
            }
        };
        if msg == callback_message && callback_message != 0 {
            match lparam.0 as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => invoke_show(),
                WM_RBUTTONUP => open_menu(hwnd),
                _ => {}
            }
            return LRESULT(0);
        }
        if show_message != 0 && msg == show_message {
            invoke_show();
            return LRESULT(0);
        }
        if taskbar_created != 0 && msg == taskbar_created {
            add_icon();
            return LRESULT(0);
        }
        if msg == WM_DESTROY {
            let guard = state().lock();
            if let Some(st) = guard.as_ref() {
                let icon = HICON(st.icon as *mut core::ffi::c_void);
                if let Some(h) = find_window("WinWhisperFlowTrayWindow") {
                    let data = fill_notify_data(h, icon, st.callback_message);
                    let _ = Shell_NotifyIconW(NIM_DELETE, &data);
                }
                let _ = DestroyIcon(icon);
            }
            drop(guard);
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn start_tray<F, G, H>(on_show: F, on_toggle: G, on_exit: H)
    where
        F: Fn() + Send + Sync + 'static,
        G: Fn() + Send + Sync + 'static,
        H: Fn() + Send + Sync + 'static,
    {
        let _ = CALLBACKS.set(TrayCallbacks {
            on_show: Arc::new(on_show),
            on_toggle: Arc::new(on_toggle),
            on_exit: Arc::new(on_exit),
        });

        std::thread::Builder::new()
            .name("wwf-tray".into())
            .spawn(|| unsafe {
                let hinstance = GetModuleHandleW(None).unwrap_or_default();
                let instance = HINSTANCE(hinstance.0);
                let class_name = wide("WinWhisperFlowTrayWindow");
                let window_name = wide("WinWhisperFlowTrayWindow");
                let wc = WNDCLASSW {
                    style: Default::default(),
                    lpfnWndProc: Some(tray_wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: instance,
                    hIcon: load_tray_icon(),
                    hCursor: Default::default(),
                    hbrBackground: Default::default(),
                    lpszMenuName: PCWSTR::null(),
                    lpszClassName: PCWSTR(class_name.as_ptr()),
                };
                RegisterClassW(&wc);
                let Ok(hwnd) = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    PCWSTR(class_name.as_ptr()),
                    PCWSTR(window_name.as_ptr()),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(instance),
                    None,
                ) else {
                    return;
                };
                let taskbar_created =
                    RegisterWindowMessageW(PCWSTR(wide("TaskbarCreated").as_ptr()));
                let show_message =
                    RegisterWindowMessageW(PCWSTR(wide("WinWhisperFlowShowMain").as_ptr()));
                {
                    let icon = HICON(wc.hIcon.0);
                    *state().lock() = Some(TrayState {
                        callback_message: TRAY_CALLBACK_MSG,
                        taskbar_created,
                        show_message,
                        icon: icon.0 as isize,
                    });
                }
                add_icon();

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = DestroyWindow(hwnd);
            })
            .ok();
    }

    /// Give the main window the app icon (title bar, Alt-Tab and taskbar).
    /// The exe carries no embedded icon resource, so Windows would otherwise
    /// fall back to the generic default icon.
    pub fn apply_main_window_icon() {
        let Some(hwnd) = find_window(MAIN_TITLE) else {
            return;
        };
        let Some(path) = crate::paths::asset_dir("Icon.ico") else {
            return;
        };
        let w = wide(&path.to_string_lossy());
        unsafe {
            for (kind, size) in [(ICON_SMALL, 16), (ICON_BIG, 32)] {
                if let Ok(handle) = LoadImageW(
                    None,
                    PCWSTR(w.as_ptr()),
                    IMAGE_ICON,
                    size,
                    size,
                    LR_LOADFROMFILE,
                ) {
                    let _ = SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(kind as usize)),
                        Some(LPARAM(handle.0 as isize)),
                    );
                }
            }
        }
    }

    pub fn apply_overlay_styles(hwnd: HWND) {
        unsafe {
            let current =
                windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let style = current
                | WS_EX_TRANSPARENT.0 as isize
                | WS_EX_NOACTIVATE.0 as isize
                | WS_EX_TOOLWINDOW.0 as isize
                | WS_EX_TOPMOST.0 as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
            // Remove the caption frame so only the floating pill shows (no title bar).
            let gwl_style = windows::Win32::UI::WindowsAndMessaging::WINDOW_LONG_PTR_INDEX(-16);
            let base =
                windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, gwl_style);
            let frame = WS_CAPTION.0 as isize
                | WS_THICKFRAME.0 as isize
                | WS_BORDER.0 as isize
                | WS_DLGFRAME.0 as isize
                | WS_SYSMENU.0 as isize
                | WS_MINIMIZEBOX.0 as isize
                | WS_MAXIMIZEBOX.0 as isize;
            SetWindowLongPtrW(hwnd, gwl_style, (base & !frame) | 0x10000000_isize);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn set_overlay_visible(visible: bool) {
        if let Some(hwnd) = find_window(OVERLAY_TITLE) {
            unsafe {
                if visible {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                } else {
                    let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub use imp::*;

#[cfg(not(target_os = "windows"))]
mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    pub static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

    pub fn find_window(_title: &str) -> Option<()> {
        None
    }
    pub fn show_main_window() {}
    pub fn hide_main_window() {}
    pub fn signal_show() {}
    pub fn request_exit() {
        EXIT_REQUESTED.store(true, Ordering::SeqCst);
    }
    pub fn start_tray<F, G, H>(_on_show: F, _on_toggle: G, _on_exit: H)
    where
        F: Fn() + Send + Sync + 'static,
        G: Fn() + Send + Sync + 'static,
        H: Fn() + Send + Sync + 'static,
    {
    }
    pub fn apply_overlay_styles(_hwnd: ()) {}
    pub fn set_overlay_visible(_visible: bool) {}
    pub fn apply_main_window_icon() {}
}

#[cfg(not(target_os = "windows"))]
pub use imp::*;
