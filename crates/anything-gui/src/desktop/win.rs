//! The notification-area icon and the global shortcut on Windows.
//!
//! Both need a window to receive their messages. It lives on a thread of
//! its own, is never shown, and has nothing to do with the main window.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, LoadIconW, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, SetMenuDefaultItem, SetWindowLongPtrW,
    SetWindowsHookExW, TrackPopupMenu, TranslateMessage, UnhookWindowsHookEx, GWLP_USERDATA, HHOOK,
    HICON, IDI_APPLICATION, IMAGE_ICON, KBDLLHOOKSTRUCT, LR_DEFAULTCOLOR, MF_SEPARATOR, MF_STRING,
    MSG, SM_CXSMICON, SM_CYSMICON, TPM_BOTTOMALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    WH_KEYBOARD_LL, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSW,
};

use flashfind_core::branding;

use super::hotkey::{Hotkey, LauncherHotkey, ModifierChord};
use super::{Command, Desktop, HotkeyState, LauncherHotkeyState};
use crate::i18n::tr;

/// The icon tells us about clicks with this message.
const WM_TRAY: u32 = WM_APP + 1;
/// Asks the thread to register the wanted shortcut.
const WM_APPLY_HOTKEY: u32 = WM_APP + 2;
/// Asks the thread to register or hook the Quick Launcher shortcut.
const WM_APPLY_LAUNCHER_HOTKEY: u32 = WM_APP + 3;
/// Sent by the low-level keyboard hook when the launcher chord completes.
const WM_TOGGLE_LAUNCHER: u32 = WM_APP + 4;

const ICON_ID: u32 = 1;
const HOTKEY_ID: i32 = 1;
const HOTKEY_ID_LAUNCHER: i32 = 2;

const MENU_SHOW: usize = 1;
const MENU_LAUNCHER: usize = 2;
const MENU_SETTINGS: usize = 3;
const MENU_QUIT: usize = 4;

const MOD_BIT_CTRL: u8 = 1 << 0;
const MOD_BIT_ALT: u8 = 1 << 1;
const MOD_BIT_SHIFT: u8 = 1 << 2;
const MOD_BIT_LOGO: u8 = 1 << 3;

static HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_REQUIRED_MASK: AtomicU8 = AtomicU8::new(0);
static HOOK_HELD_MASK: AtomicU8 = AtomicU8::new(0);
static HOOK_ARMED: AtomicBool = AtomicBool::new(false);

fn chord_mask(chord: ModifierChord) -> u8 {
    let mut mask = 0;
    if chord.ctrl {
        mask |= MOD_BIT_CTRL;
    }
    if chord.alt {
        mask |= MOD_BIT_ALT;
    }
    if chord.shift {
        mask |= MOD_BIT_SHIFT;
    }
    if chord.logo {
        mask |= MOD_BIT_LOGO;
    }
    mask
}

fn modifier_bit_for_vk(vk: u32) -> Option<u8> {
    match vk as u16 {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => Some(MOD_BIT_CTRL),
        VK_MENU | VK_LMENU | VK_RMENU => Some(MOD_BIT_ALT),
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => Some(MOD_BIT_SHIFT),
        VK_LWIN | VK_RWIN => Some(MOD_BIT_LOGO),
        _ => None,
    }
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam != 0 {
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let msg = wparam as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let required = HOOK_REQUIRED_MASK.load(Ordering::Relaxed);
        if required != 0 {
            if let Some(bit) = modifier_bit_for_vk(info.vkCode) {
                if is_down {
                    let prev = HOOK_HELD_MASK.fetch_or(bit, Ordering::Relaxed);
                    let next = prev | bit;
                    if next == required {
                        HOOK_ARMED.store(true, Ordering::Relaxed);
                    } else if (next & !required) != 0 {
                        HOOK_ARMED.store(false, Ordering::Relaxed);
                    }
                } else if is_up {
                    let prev = HOOK_HELD_MASK.fetch_and(!bit, Ordering::Relaxed);
                    if (prev & required) == required
                        && (bit & required) != 0
                        && HOOK_ARMED.swap(false, Ordering::Relaxed)
                    {
                        let hwnd = HOOK_HWND.load(Ordering::Relaxed) as HWND;
                        if !hwnd.is_null() {
                            unsafe { PostMessageW(hwnd, WM_TOGGLE_LAUNCHER, 0, 0) };
                        }
                    }
                }
            } else if is_down {
                // Any non-modifier key cancels the chord so Alt+Ctrl+Shift+X never misfires.
                HOOK_ARMED.store(false, Ordering::Relaxed);
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Handle of the thread that owns the icon and the shortcut.
pub struct Shell {
    window: Arc<AtomicIsize>,
    wanted: Arc<Mutex<Option<Hotkey>>>,
    wanted_launcher: Arc<Mutex<Option<LauncherHotkey>>>,
    thread: JoinHandle<()>,
}

/// What the window procedure works with. Only ever shared: the window
/// procedure is re-entered while a menu is open.
struct State {
    desktop: Desktop,
    wanted: Arc<Mutex<Option<Hotkey>>>,
    wanted_launcher: Arc<Mutex<Option<LauncherHotkey>>>,
    icon: HICON,
    /// Explorer broadcasts this when the taskbar is (re)created.
    taskbar_created: u32,
    registered: Cell<bool>,
    launcher_registered: Cell<bool>,
    launcher_hook: Cell<HHOOK>,
}

impl Shell {
    pub fn start(desktop: Desktop) -> Option<Shell> {
        let window = Arc::new(AtomicIsize::new(0));
        let wanted = Arc::new(Mutex::new(None));
        let wanted_launcher = Arc::new(Mutex::new(None));
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = {
            let (window, wanted, wanted_launcher) =
                (window.clone(), wanted.clone(), wanted_launcher.clone());
            std::thread::Builder::new()
                .name("tray".into())
                .spawn(move || run(desktop, wanted, wanted_launcher, window, ready_tx))
                .ok()?
        };
        // The thread says whether its window exists.
        match ready_rx.recv() {
            Ok(true) => Some(Shell {
                window,
                wanted,
                wanted_launcher,
                thread,
            }),
            _ => {
                log::warn!("no tray icon and no global shortcut: cannot create their window");
                None
            }
        }
    }

    fn post(&self, message: u32) {
        let hwnd = self.window.load(Ordering::Relaxed) as HWND;
        // SAFETY: posting to a window handle is safe from any thread; a
        // stale handle makes the call fail.
        unsafe { PostMessageW(hwnd, message, 0, 0) };
    }

    /// Change the shortcut; the thread reports how it went.
    pub fn set_hotkey(&self, hotkey: Option<Hotkey>) {
        *self.wanted.lock().unwrap() = hotkey;
        self.post(WM_APPLY_HOTKEY);
    }

    /// Change the Quick Launcher shortcut; the thread reports how it went.
    pub fn set_launcher_hotkey(&self, hotkey: Option<LauncherHotkey>) {
        *self.wanted_launcher.lock().unwrap() = hotkey;
        self.post(WM_APPLY_LAUNCHER_HOTKEY);
    }

    pub fn stop(self) {
        self.post(WM_CLOSE);
        let _ = self.thread.join();
    }
}

fn run(
    desktop: Desktop,
    wanted: Arc<Mutex<Option<Hotkey>>>,
    wanted_launcher: Arc<Mutex<Option<LauncherHotkey>>>,
    window: Arc<AtomicIsize>,
    ready: mpsc::Sender<bool>,
) {
    // SAFETY: plain Win32 calls with valid, NUL-terminated strings; the
    // state stored in the window is freed only after the message loop, when
    // the window is gone.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("FlashFindShell");
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        let title = wide(branding::APP_NAME);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            let _ = ready.send(false);
            return;
        }
        // The application icon is resource 1 of the executable.
        let mut icon = LoadImageW(
            instance,
            // MAKEINTRESOURCE: a resource number in place of a name.
            std::ptr::without_provenance::<u16>(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        ) as HICON;
        if icon.is_null() {
            icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
        }
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        let state = Box::into_raw(Box::new(State {
            desktop,
            wanted,
            wanted_launcher,
            icon,
            taskbar_created,
            registered: Cell::new(false),
            launcher_registered: Cell::new(false),
            launcher_hook: Cell::new(std::ptr::null_mut()),
        }));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
        HOOK_HWND.store(hwnd as isize, Ordering::Relaxed);
        add_icon(hwnd, &*state);
        window.store(hwnd as isize, Ordering::Relaxed);
        let _ = ready.send(true);

        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        window.store(0, Ordering::Relaxed);
        drop(Box::from_raw(state));
    }
}

fn icon_data(hwnd: HWND, state: &State) -> NOTIFYICONDATAW {
    // SAFETY: the structure is plain data; all-zero is a valid value.
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = ICON_ID;
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = state.icon;
    for (slot, unit) in data.szTip.iter_mut().zip(branding::APP_NAME.encode_utf16()) {
        *slot = unit;
    }
    data
}

fn add_icon(hwnd: HWND, state: &State) {
    let data = icon_data(hwnd, state);
    // Fails while the taskbar does not exist yet (right after sign-in);
    // the "TaskbarCreated" message brings us back here.
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) } != 0;
    state.desktop.set_tray_visible(added);
}

fn apply_hotkey(hwnd: HWND, state: &State) {
    if state.registered.replace(false) {
        unsafe { UnregisterHotKey(hwnd, HOTKEY_ID) };
    }
    let Some(hotkey) = *state.wanted.lock().unwrap() else {
        return;
    };
    let mut modifiers = MOD_NOREPEAT;
    for (held, flag) in [
        (hotkey.ctrl, MOD_CONTROL),
        (hotkey.alt, MOD_ALT),
        (hotkey.shift, MOD_SHIFT),
        (hotkey.logo, MOD_WIN),
    ] {
        if held {
            modifiers |= flag;
        }
    }
    // Fails when another program registered the same combination.
    let registered = unsafe { RegisterHotKey(hwnd, HOTKEY_ID, modifiers, hotkey.vk()) } != 0;
    state.registered.set(registered);
    state.desktop.set_hotkey_state(if registered {
        HotkeyState::Active(hotkey)
    } else {
        HotkeyState::Taken(hotkey)
    });
}

fn clear_launcher_hook(state: &State) {
    HOOK_REQUIRED_MASK.store(0, Ordering::Relaxed);
    HOOK_HELD_MASK.store(0, Ordering::Relaxed);
    HOOK_ARMED.store(false, Ordering::Relaxed);
    let hook = state.launcher_hook.replace(std::ptr::null_mut());
    if !hook.is_null() {
        unsafe { UnhookWindowsHookEx(hook) };
    }
}

fn apply_launcher_hotkey(hwnd: HWND, state: &State) {
    if state.launcher_registered.replace(false) {
        unsafe { UnregisterHotKey(hwnd, HOTKEY_ID_LAUNCHER) };
    }
    clear_launcher_hook(state);

    let Some(shortcut) = *state.wanted_launcher.lock().unwrap() else {
        return;
    };
    match shortcut {
        LauncherHotkey::Key(hotkey) => {
            let mut modifiers = MOD_NOREPEAT;
            for (held, flag) in [
                (hotkey.ctrl, MOD_CONTROL),
                (hotkey.alt, MOD_ALT),
                (hotkey.shift, MOD_SHIFT),
                (hotkey.logo, MOD_WIN),
            ] {
                if held {
                    modifiers |= flag;
                }
            }
            let registered =
                unsafe { RegisterHotKey(hwnd, HOTKEY_ID_LAUNCHER, modifiers, hotkey.vk()) } != 0;
            state.launcher_registered.set(registered);
            state.desktop.set_launcher_hotkey_state(if registered {
                LauncherHotkeyState::Active(shortcut)
            } else {
                LauncherHotkeyState::Taken(shortcut)
            });
        }
        LauncherHotkey::Chord(chord) => {
            HOOK_REQUIRED_MASK.store(chord_mask(chord), Ordering::Relaxed);
            HOOK_HELD_MASK.store(0, Ordering::Relaxed);
            HOOK_ARMED.store(false, Ordering::Relaxed);
            let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
            let hook =
                unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), instance, 0) };
            if hook.is_null() {
                HOOK_REQUIRED_MASK.store(0, Ordering::Relaxed);
                state
                    .desktop
                    .set_launcher_hotkey_state(LauncherHotkeyState::Unavailable);
            } else {
                state.launcher_hook.set(hook);
                state
                    .desktop
                    .set_launcher_hotkey_state(LauncherHotkeyState::Active(shortcut));
            }
        }
    }
}

fn show_menu(hwnd: HWND, state: &State) {
    let lang = state.desktop.language();
    // SAFETY: the menu handle is created and destroyed here.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let show_label = match lang {
            crate::i18n::Language::English => format!("Show {}", branding::APP_NAME),
            crate::i18n::Language::French => format!("Afficher {}", branding::APP_NAME),
        };
        AppendMenuW(menu, MF_STRING, MENU_SHOW, wide(&show_label).as_ptr());
        SetMenuDefaultItem(menu, MENU_SHOW as u32, 0);
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_LAUNCHER,
            wide(tr(lang, "Quick Launcher", "Lanceur rapide")).as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_SETTINGS,
            wide(tr(lang, "Settings\u{2026}", "Paramètres\u{2026}")).as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(
            menu,
            MF_STRING,
            MENU_QUIT,
            wide(tr(lang, "Quit", "Quitter")).as_ptr(),
        );
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // Without this the menu does not close when the user clicks away.
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            at.x,
            at.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match chosen as usize {
            MENU_SHOW => state.desktop.send(Command::Show { query: None }),
            MENU_LAUNCHER => state.desktop.send(Command::ToggleLauncher),
            MENU_SETTINGS => state.desktop.send(Command::Settings),
            MENU_QUIT => state.desktop.send(Command::Quit),
            _ => {}
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the pointer is set by `run` before any message of ours can
    // arrive and stays valid until the message loop ends.
    let state = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State).as_ref() };
    let Some(state) = state else {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    };
    match message {
        WM_TRAY => match lparam as u32 {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => state.desktop.send(Command::Show { query: None }),
            WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, state),
            _ => {}
        },
        WM_HOTKEY => {
            if wparam as i32 == HOTKEY_ID_LAUNCHER {
                state.desktop.send(Command::ToggleLauncher);
            } else {
                state.desktop.send(Command::Toggle);
            }
        }
        WM_APPLY_HOTKEY => apply_hotkey(hwnd, state),
        WM_APPLY_LAUNCHER_HOTKEY => apply_launcher_hotkey(hwnd, state),
        WM_TOGGLE_LAUNCHER => state.desktop.send(Command::ToggleLauncher),
        WM_CLOSE => unsafe {
            DestroyWindow(hwnd);
        },
        WM_DESTROY => unsafe {
            HOOK_HWND.store(0, Ordering::Relaxed);
            clear_launcher_hook(state);
            if state.launcher_registered.replace(false) {
                UnregisterHotKey(hwnd, HOTKEY_ID_LAUNCHER);
            }
            if state.registered.replace(false) {
                UnregisterHotKey(hwnd, HOTKEY_ID);
            }
            Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd, state));
            state.desktop.set_tray_visible(false);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            PostQuitMessage(0);
        },
        other if other == state.taskbar_created && other != 0 => add_icon(hwnd, state),
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    0
}
