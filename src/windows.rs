//! What Windows does differently: fonts, startup, notifications and the console.

use crate::{app::COMMANDS, resources};
use anyhow::{ensure, Result};
use gtk::{cairo, gdk, glib::translate::ToGlibPtr, prelude::*};
use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_int, c_void, CString},
    path::Path,
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{
            GetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HWND, LPARAM, LRESULT, WPARAM,
        },
        Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
        },
        System::{
            Console::{AttachConsole, ATTACH_PARENT_PROCESS},
            LibraryLoader::GetModuleHandleW,
            Registry::{
                RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
                RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
            },
            Threading::{
                CreateMutexW, GetCurrentProcessId, OpenProcess, WaitForSingleObject,
                PROCESS_SYNCHRONIZE,
            },
        },
        UI::{
            Accessibility::{SetWinEventHook, HWINEVENTHOOK},
            HiDpi::GetDpiForSystem,
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE},
            Shell::{
                DefSubclassProc, SetWindowSubclass, Shell_NotifyIconW, NIF_ICON, NIF_INFO,
                NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_LARGE_ICON, NIIF_USER, NIM_ADD, NIM_DELETE,
                NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICONDATAW,
                NOTIFYICON_VERSION_4,
            },
            WindowsAndMessaging::{
                AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, FindWindowW,
                GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongPtrW,
                GetWindowThreadProcessId, LoadIconW, PostMessageW, RegisterClassW,
                SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, EVENT_SYSTEM_FOREGROUND,
                GWL_EXSTYLE, GW_HWNDPREV, HWND_BOTTOM, HWND_TOPMOST, STYLESTRUCT, SWP_NOACTIVATE,
                SWP_NOMOVE, SWP_NOSIZE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CONTEXTMENU,
                WM_STYLECHANGING, WNDCLASSW, WS_EX_TOOLWINDOW,
            },
        },
    },
};

/// Let `--version` and the other text commands print in the terminal that started them.
pub fn attach_console() {
    // Fails harmlessly when Roozlet was not started from a terminal.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

#[link(name = "fontconfig")]
extern "C" {
    fn FcConfigCreate() -> *mut c_void;
    fn FcConfigParseAndLoad(config: *mut c_void, file: *const c_char, complain: c_int) -> c_int;
    fn FcConfigBuildFonts(config: *mut c_void) -> c_int;
    fn FcConfigSetCurrent(config: *mut c_void) -> c_int;
}

/// Draw text with Fontconfig and FreeType, as on Linux, instead of the Windows font engine.
/// Call this before GTK starts, because GTK keeps the first font map it sees.
pub fn use_fontconfig() -> bool {
    let file = resources::data().join("fonts/windows.conf");
    let Some(file) = file.to_str().and_then(|file| CString::new(file).ok()) else {
        return false;
    };
    // The configuration lives as long as the process. The file name is NUL-terminated.
    let configured = unsafe {
        let config = FcConfigCreate();
        !config.is_null()
            && FcConfigParseAndLoad(config, file.as_ptr(), 1) != 0
            && FcConfigBuildFonts(config) != 0
            && FcConfigSetCurrent(config) != 0
    };
    let map = pangocairo::FontMap::for_font_type(cairo::FontType::FontTypeFt)
        .and_then(|map| map.downcast::<pangocairo::FontMap>().ok());
    pangocairo::FontMap::set_default(map.as_ref());
    configured && map.is_some()
}

/// GTK 3 only scales by whole numbers, so 150% becomes 100%. This is the part that is left.
pub fn density() -> f64 {
    // GTK has already declared that Roozlet scales itself, so this is the real value.
    let scale = f64::from(unsafe { GetDpiForSystem() }) / 96.;
    (scale / scale.floor().max(1.)).max(1.)
}

#[link(name = "gdk-3")]
extern "C" {
    fn gdk_win32_window_get_handle(window: *mut gdk::ffi::GdkWindow) -> HWND;
}

/// How Windows should draw title bars: dark or light, then the bar, its text and the border.
pub struct Frame {
    pub dark: bool,
    pub colors: [String; 3],
}

/// Color the title bars that Windows draws, so each window is one surface.
pub fn dress(frame: Frame) {
    FRAME.set(Some(frame));
    for window in gtk::Window::list_toplevels() {
        if let Ok(window) = window.downcast::<gtk::Window>() {
            dress_window(&window);
        }
    }
}

pub fn dress_window(window: &gtk::Window) {
    let Some(surface) = window.window().filter(|_| window.is_decorated()) else {
        return;
    };
    let target = handle(&surface);
    FRAME.with_borrow(|frame| {
        let Some(Frame { dark, colors }) = frame else {
            return;
        };
        let set = |attribute: i32, value: u32| {
            // Windows copies the four bytes. Windows 10 does not know the colors and ignores them.
            unsafe {
                DwmSetWindowAttribute(target, attribute as u32, (&raw const value).cast(), 4);
            }
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(*dark));
        let attributes = [DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_BORDER_COLOR];
        for (attribute, color) in attributes.into_iter().zip(colors) {
            set(attribute, color_ref(color));
        }
    });
}

/// Windows stores colors as blue, green and red.
fn color_ref(color: &str) -> u32 {
    u32::from_str_radix(&color[1..], 16).map_or(0, |rgb| rgb.swap_bytes() >> 8)
}

thread_local! {
    static FRAME: RefCell<Option<Frame>> = const { RefCell::new(None) };
    /// The card, while it belongs behind other windows.
    static CARD: Cell<HWND> = const { Cell::new(null_mut()) };
    static RAISED: Cell<bool> = const { Cell::new(false) };
    static WATCHING: Cell<bool> = const { Cell::new(false) };
}

fn handle(window: &gdk::Window) -> HWND {
    // The GDK window stays alive during the call.
    unsafe { gdk_win32_window_get_handle(window.to_glib_none().0) }
}

/// The card never takes the keyboard focus, and Windows only tells the focused program about keys
/// and about clicks elsewhere. Activate the open menu, and close it for Escape or a click elsewhere.
pub fn activate_menu(menu: &gtk::Menu) {
    let Some(window) = menu.toplevel().and_then(|top| top.window()) else {
        return;
    };
    let mut front = handle(&window);
    unsafe {
        let active = GetForegroundWindow();
        let mut process = 0;
        GetWindowThreadProcessId(active, &mut process);
        if process == GetCurrentProcessId() {
            // GTK closes the menu at once when another window of this program loses the focus.
            front = active;
        } else {
            SetForegroundWindow(front);
        }
        // Forget an earlier press of the key.
        GetAsyncKeyState(VK_ESCAPE.into());
    }
    let menu = menu.downgrade();
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        let Some(menu) = menu.upgrade().filter(|menu| menu.is_visible()) else {
            return gtk::glib::ControlFlow::Break;
        };
        let (active, escape) = unsafe {
            (
                GetForegroundWindow() == front,
                GetAsyncKeyState(VK_ESCAPE.into()) != 0,
            )
        };
        if active && !escape {
            return gtk::glib::ControlFlow::Continue;
        }
        menu.popdown();
        gtk::glib::ControlFlow::Break
    });
}

/// Leave the card out of the taskbar and the Alt+Tab list. GTK's own hint does not do this, and
/// GTK resets the style when it shows the window, so add it to every change.
pub fn leave_taskbar(window: &impl IsA<gtk::Widget>) {
    if let Some(window) = window.window() {
        let card = handle(&window);
        // The procedure stays valid until the window is destroyed and handles this window only.
        unsafe {
            SetWindowSubclass(card, Some(card_procedure), 1, 0);
            SetWindowLongPtrW(card, GWL_EXSTYLE, GetWindowLongPtrW(card, GWL_EXSTYLE));
        }
    }
}

unsafe extern "system" fn card_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let result = DefSubclassProc(window, message, wparam, lparam);
    if message == WM_STYLECHANGING && wparam as i32 == GWL_EXSTYLE {
        // For this message `lparam` points to the styles that Windows is about to use.
        (*(lparam as *mut STYLESTRUCT)).styleNew |= WS_EX_TOOLWINDOW;
    }
    result
}

/// Keep the card behind other windows, or leave it to GTK. "Show desktop" puts the desktop in
/// front of every window, so the card then goes in front of the desktop until another window opens.
pub fn keep_on_desktop(window: &impl IsA<gtk::Widget>, keep: bool) {
    let Some(window) = window.window() else {
        return;
    };
    let card = handle(&window);
    if !keep {
        CARD.set(null_mut());
        return;
    }
    CARD.set(card);
    RAISED.set(false);
    place(card, HWND_BOTTOM);
    check_desktop();
    if !WATCHING.replace(true) {
        // GTK's main loop delivers these events on this thread.
        unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
        }
    }
}

fn place(window: HWND, order: HWND) {
    let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
    unsafe { SetWindowPos(window, order, 0, 0, 0, 0, flags) };
}

unsafe extern "system" fn foreground_changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    check_desktop();
    // Windows can still be moving the desktop to the front at this moment.
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), check_desktop);
}

fn check_desktop() {
    let card = CARD.get();
    if card.is_null() {
        return;
    }
    let mut class = [0u16; 16];
    // The buffer is writable and its length is given in characters.
    let (front, length) = unsafe {
        let front = GetForegroundWindow();
        (front, GetClassNameW(front, class.as_mut_ptr(), 16))
    };
    let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
    let desktop = matches!(class.as_str(), "Progman" | "WorkerW");
    let raise = desktop && (RAISED.get() || is_above(front, card));
    if raise != RAISED.replace(raise) {
        place(card, if raise { HWND_TOPMOST } else { HWND_BOTTOM });
    }
}

fn is_above(window: HWND, below: HWND) -> bool {
    let mut next = below;
    // The limit only guards against windows that are reordered during the search.
    for _ in 0..10_000 {
        next = unsafe { GetWindow(next, GW_HWNDPREV) };
        if next.is_null() {
            return false;
        }
        if next == window {
            return true;
        }
    }
    false
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Task Manager records here which startup apps the user turned off.
const APPROVED: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("Roozlet");

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn startup_command(executable: &Path) -> Vec<u16> {
    wide(&format!("\"{}\" --widget", executable.display()))
}

pub fn startup_enabled(executable: &Path) -> bool {
    let mut value = [0u16; 1024];
    let mut size = size_of_val(&value) as u32;
    let mut state = [0u8; 12];
    let mut state_size = size_of_val(&state) as u32;
    // Both buffers are writable and their sizes are given in bytes.
    let (command, approval) = unsafe {
        (
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                RRF_RT_REG_SZ,
                null_mut(),
                value.as_mut_ptr().cast(),
                &mut size,
            ),
            RegGetValueW(
                HKEY_CURRENT_USER,
                APPROVED,
                NAME,
                RRF_RT_REG_BINARY,
                null_mut(),
                state.as_mut_ptr().cast(),
                &mut state_size,
            ),
        )
    };
    let turned_off = approval == ERROR_SUCCESS && state[0] & 1 == 1;
    command == ERROR_SUCCESS && value.starts_with(&startup_command(executable)) && !turned_off
}

pub fn set_startup(executable: &Path, enabled: bool) -> Result<()> {
    let command = startup_command(executable);
    // The strings are NUL-terminated and the size is given in bytes.
    unsafe {
        if enabled {
            let result = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                command.as_ptr().cast(),
                size_of_val(command.as_slice()) as u32,
            );
            ensure!(result == ERROR_SUCCESS, "Windows error {result}");
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        }
        RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
    }
    ensure!(
        startup_enabled(executable) == enabled,
        "Windows did not save the startup choice."
    );
    Ok(())
}

/// Hand the command to the copy that is already running. Only one copy runs for each user.
pub fn forward(command: &str) -> bool {
    // The mutex stays open until this process ends, which marks the first copy.
    let running = unsafe {
        CreateMutexW(null(), 0, w!("Local\\org.roozcalendar.Rooz"));
        GetLastError() == ERROR_ALREADY_EXISTS
    };
    let quit = command == "--quit";
    if !running {
        return quit;
    }
    // The first copy may still be starting.
    for _ in 0..100 {
        let window = unsafe { FindWindowW(CLASS, null()) };
        if window.is_null() {
            std::thread::sleep(std::time::Duration::from_millis(100));
            continue;
        }
        let index = COMMANDS.iter().position(|name| *name == command);
        // The window belongs to the first copy, which may now bring itself to the front.
        unsafe {
            let mut process = 0;
            GetWindowThreadProcessId(window, &mut process);
            AllowSetForegroundWindow(process);
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
            PostMessageW(window, COMMAND, index.unwrap_or(usize::MAX), 0);
            if quit && !handle.is_null() {
                // The installer replaces the files next.
                WaitForSingleObject(handle, 10_000);
            }
        }
        break;
    }
    true
}

/// Answer commands from copies that start later.
pub fn listen(respond: impl Fn(&str) + 'static) {
    RESPOND.set(Some(Rc::new(respond)));
    window();
}

const CLASS: PCWSTR = w!("RoozletMessages");
const COMMAND: u32 = WM_APP;
const CLICKED: u32 = WM_APP + 1;

/// What the user clicked: the notification itself or its icon beside the clock.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Notification,
    Icon,
}

type Handler = Rc<dyn Fn(Click)>;
type Respond = Rc<dyn Fn(&str)>;

thread_local! {
    static WINDOW: RefCell<Option<HWND>> = const { RefCell::new(None) };
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
    static RESPOND: RefCell<Option<Respond>> = const { RefCell::new(None) };
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == COMMAND {
        let command = COMMANDS.get(wparam).copied().unwrap_or_default();
        // Leave the window procedure before opening a GTK window.
        gtk::glib::idle_add_local_once(move || {
            if let Some(respond) = RESPOND.with_borrow(Clone::clone) {
                respond(command);
            }
        });
        return 0;
    }
    if message != CLICKED {
        return DefWindowProcW(window, message, wparam, lparam);
    }
    let click = match (lparam & 0xFFFF) as u32 {
        NIN_BALLOONUSERCLICK => Click::Notification,
        NIN_SELECT | WM_CONTEXTMENU => Click::Icon,
        _ => return 0,
    };
    gtk::glib::idle_add_local_once(move || {
        if let Some(handler) = HANDLER.with_borrow(Clone::clone) {
            handler(click);
        }
    });
    0
}

fn window() -> Option<HWND> {
    if let Some(window) = WINDOW.with_borrow(|window| *window) {
        return Some(window);
    }
    // GTK's main loop also dispatches the messages of this hidden window.
    let window = unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: CLASS,
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            0,
            class.lpszClassName,
            NAME,
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        )
    };
    (!window.is_null()).then(|| {
        WINDOW.set(Some(window));
        window
    })
}

fn icon(window: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = 1;
    data
}

/// Copy as much text as fits, without splitting a character.
fn fill(target: &mut [u16], text: &str) {
    let mut used = 0;
    for character in text.chars() {
        if used + character.len_utf16() >= target.len() {
            break;
        }
        used += character.encode_utf16(&mut target[used..]).len();
    }
    target[used] = 0;
}

pub fn on_click(handler: impl Fn(Click) + 'static) {
    HANDLER.set(Some(Rc::new(handler)));
}

/// Show a notification. Windows needs an icon beside the clock to attach it to.
pub fn notify(title: &str, body: &str) -> bool {
    let Some(window) = window() else {
        return false;
    };
    let mut message = icon(window);
    message.uFlags = NIF_INFO;
    message.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
    fill(&mut message.szInfoTitle, title);
    fill(&mut message.szInfo, body);
    // All structures are complete and stay valid during the calls.
    unsafe {
        if Shell_NotifyIconW(NIM_MODIFY, &message) != 0 {
            return true;
        }
        let mut data = icon(window);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = CLICKED;
        data.hIcon = LoadIconW(GetModuleHandleW(null()), 1 as PCWSTR);
        fill(&mut data.szTip, "Roozlet");
        if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
            return false;
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &data);
        Shell_NotifyIconW(NIM_MODIFY, &message) != 0
    }
}

pub fn remove_icon() {
    HANDLER.set(None);
    if let Some(window) = WINDOW.with_borrow(|window| *window) {
        unsafe { Shell_NotifyIconW(NIM_DELETE, &icon(window)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_bar_colors_are_reversed_for_windows() {
        assert_eq!(color_ref("#123456"), 0x0056_3412);
    }

    #[test]
    fn long_text_is_cut_between_characters() {
        let mut target = [7u16; 6];
        fill(&mut target, "روز");
        assert_eq!(target[..4], [1585, 1608, 1586, 0]);
        fill(&mut target, "abcd📅");
        assert_eq!(target[..5], [97, 98, 99, 100, 0]);
        fill(&mut target, "abcdefgh");
        assert_eq!(target, [97, 98, 99, 100, 101, 0]);
    }

    #[test]
    fn startup_follows_the_program_and_task_manager() {
        let program = Path::new("C:\\Roozlet test\\bin\\rooz.exe");
        set_startup(program, true).unwrap();
        assert!(startup_enabled(program));
        assert!(!startup_enabled(Path::new("C:\\Other\\rooz.exe")));
        let off = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                APPROVED,
                NAME,
                windows_sys::Win32::System::Registry::REG_BINARY,
                off.as_ptr().cast(),
                12,
            );
        }
        assert!(!startup_enabled(program));
        set_startup(program, true).unwrap();
        assert!(startup_enabled(program));
        set_startup(program, false).unwrap();
        assert!(!startup_enabled(program));
    }
}
