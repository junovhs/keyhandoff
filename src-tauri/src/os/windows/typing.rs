//! Typing a key into another app's field on Windows, through `SendInput`
//! (`KEYEVENTF_UNICODE`) and UI Automation. No clipboard and no shell commands.
//!
//! - The destination is the foreground window and its focused control (from
//!   `GetGUIThreadInfo`), plus UI Automation's focused element when available
//!   (to tell password boxes apart and catch focus moving between fields in the
//!   same window, such as two inputs in a browser tab).
//! - Each character is sent as UTF-16 `KEYEVENTF_UNICODE` key-down/key-up
//!   events (including surrogate pairs for non-BMP characters). Before every
//!   character, the same window, control and UIA element must still hold focus,
//!   its process must not be blocked by UIPI, and no modifier or Caps Lock may
//!   be held.
//! - The floating panel is kept non-activating (`WS_EX_NOACTIVATE` plus a
//!   subclass handling `WM_MOUSEACTIVATE` and `WM_SETFOCUS`) so clicking
//!   **Type** leaves the destination field focused.

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use ::windows::core::PWSTR;
use ::windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, HANDLE, HWND, LPARAM, LRESULT, RPC_E_CHANGED_MODE, S_FALSE, S_OK, WPARAM,
};
use ::windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TokenUIAccess, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use ::windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, SAFEARRAY};
use ::windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData};
use ::windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use ::windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationElement};
use ::windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    VIRTUAL_KEY, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use ::windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use ::windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, SetForegroundWindow, SetWindowLongW, SetWindowPos, GA_ROOT, GUITHREADINFO, GWL_EXSTYLE,
    MA_NOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WM_MOUSEACTIVATE, WM_NCACTIVATE, WM_NCDESTROY,
    WM_SETFOCUS, WS_EX_NOACTIVATE,
};

type Result<T> = std::result::Result<T, String>;

const ELEVATED_ERR: &str =
    "This window has higher Windows privileges (for example, running as administrator), so Windows blocks KeyHandoff from typing into it.";

const SUBCLASS_ID: usize = 0x4B48_5459; // "KHTY"

/// The floating typing panel's top-level HWND, registered by `make_non_activating`.
static PANEL_HWND: AtomicIsize = AtomicIsize::new(0);

/// Last confirmed external destination. Used ONLY if WebView2 activates
/// `PANEL_HWND` on a click despite `WS_EX_NOACTIVATE`; never used when the
/// user focuses KeyHandoff's main window or any other app.
static LAST: Mutex<Option<Target>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub title: String,
    /// Executable stem(s) and window class, which the shared controller checks
    /// against the chat and mail apps it refuses.
    pub class: String,
    /// True only when UI Automation reports the focused control is a password
    /// field (`CurrentIsPassword`). Anything unknown stays false so the panel
    /// keeps its visible-field warning.
    pub password: bool,
    hwnd: isize,
    focus: isize,
    pid: u32,
    focus_pid: u32,
    uia_pid: Option<u32>,
    uia_runtime_id: Option<Vec<i32>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Integrity {
    rid: u32,
    ui_access: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IntegrityErr {
    Denied,
    Other,
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: owned kernel handle.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

struct SafeArrayGuard(*mut SAFEARRAY);

impl Drop for SafeArrayGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owned SAFEARRAY returned by GetRuntimeId.
            let _ = unsafe { SafeArrayDestroy(self.0) };
        }
    }
}

pub struct Desktop {
    self_integrity: Integrity,
    uia: Option<IUIAutomation>,
    com_initialized: bool,
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // Release the COM object before uninitializing COM on this thread.
        self.uia = None;
        if self.com_initialized {
            // SAFETY: paired with CoInitializeEx on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

impl Desktop {
    pub fn open() -> Result<Self> {
        let self_integrity = current_integrity().map_err(|_| "Couldn't read Windows process permissions.".to_string())?;
        // SAFETY: initialize COM in MTA on this thread; tolerate an already-initialized STA thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let com_initialized = hr == S_OK || hr == S_FALSE;
        let uia = if com_initialized || hr == RPC_E_CHANGED_MODE {
            // SAFETY: standard in-proc UI Automation client creation.
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok()
        } else {
            None
        };
        Ok(Self { self_integrity, uia, com_initialized })
    }

    /// The focused field outside KeyHandoff. `None` is one of our own windows.
    /// Refused, shell, elevated or unknown destinations return `Err` so any
    /// earlier selection is cleared.
    pub fn capture(&self) -> Result<Option<Target>> {
        if is_panel_foreground() {
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(saved) = last.clone() {
                if self.saved_still_ready(&saved) {
                    return Ok(Some(saved));
                }
                *last = None;
            }
            return Ok(None);
        }
        match self.capture_live() {
            Ok(Some(t)) => {
                *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(t.clone());
                Ok(Some(t))
            }
            Ok(None) => {
                *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
                Ok(None)
            }
            Err(e) => {
                *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
                Err(e)
            }
        }
    }

    /// Reads the live foreground window without consulting `LAST`.
    fn capture_live(&self) -> Result<Option<Target>> {
        // SAFETY: plain window query.
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return Err("Click the field you want to type into.".into());
        }
        // SAFETY: `fg` is non-null.
        let root = unsafe { GetAncestor(fg, GA_ROOT) };
        let root = if root.0.is_null() { fg } else { root };

        let win_class = window_class(root);
        if is_shell_surface(&win_class) {
            return Err("Click the field you want to type into.".into());
        }

        let mut root_pid = 0u32;
        // SAFETY: `root` is a window handle; `root_pid` is writable.
        let tid = unsafe { GetWindowThreadProcessId(root, Some(&mut root_pid)) };
        if tid == 0 || root_pid == 0 {
            return Err("Click the field you want to type into.".into());
        }
        if root_pid == std::process::id() {
            return Ok(None);
        }

        let mut gui = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        // SAFETY: `gui.cbSize` is initialized.
        let focus = if unsafe { GetGUIThreadInfo(tid, &mut gui) }.is_ok() && !gui.hwndFocus.0.is_null() {
            gui.hwndFocus
        } else {
            fg
        };
        let mut focus_pid = 0u32;
        // SAFETY: `focus` is a window handle.
        unsafe { GetWindowThreadProcessId(focus, Some(&mut focus_pid)) };
        if focus_pid == 0 {
            focus_pid = root_pid;
        }
        if focus_pid == std::process::id() {
            return Ok(None);
        }

        self.check_pid_uipi(root_pid)?;
        if focus_pid != root_pid {
            self.check_pid_uipi(focus_pid)?;
        }

        let root_exe = exe_stem(root_pid);
        let focus_exe = if focus_pid != root_pid { exe_stem(focus_pid) } else { None };
        let is_uwp_host = root_exe.as_deref().is_some_and(|e| e.eq_ignore_ascii_case("applicationframehost"));

        let uia_info = self.query_uia(root_pid, focus_pid, is_uwp_host);
        if let Some(ref info) = uia_info {
            if info.pid == std::process::id() {
                return Ok(None);
            }
            if info.pid != root_pid && info.pid != focus_pid {
                self.check_pid_uipi(info.pid)?;
            }
        }
        let uia_exe = uia_info.as_ref().and_then(|i| {
            if i.pid != root_pid && i.pid != focus_pid {
                exe_stem(i.pid)
            } else {
                None
            }
        });

        let class = build_class(root_exe.as_deref(), focus_exe.as_deref(), uia_exe.as_deref(), &win_class);
        if class.to_lowercase().contains("keyhandoff") {
            return Ok(None);
        }
        if class.is_empty() {
            return Err("This window doesn't identify its app. Choose another destination.".into());
        }

        let title = window_title(root);
        let title = if !title.is_empty() {
            title
        } else if let Some(exe) = uia_exe.or(focus_exe).or(root_exe) {
            exe
        } else {
            class.clone()
        };

        let (password, uia_pid, uia_runtime_id) = match uia_info {
            Some(info) => (info.password, Some(info.pid), info.runtime_id),
            None => (false, None, None),
        };

        Ok(Some(Target {
            title,
            class,
            password,
            hwnd: root.0 as isize,
            focus: focus.0 as isize,
            pid: root_pid,
            focus_pid,
            uia_pid,
            uia_runtime_id,
        }))
    }

    /// Checks whether a destination saved right before WebView2 activated the
    /// typing panel still exists and holds the same internal focus.
    fn saved_still_ready(&self, saved: &Target) -> bool {
        let root = HWND(saved.hwnd as *mut _);
        // SAFETY: plain window validity queries.
        if unsafe { !IsWindow(Some(root)).as_bool() || !IsWindowVisible(root).as_bool() } {
            return false;
        }
        let mut pid = 0u32;
        let tid = unsafe { GetWindowThreadProcessId(root, Some(&mut pid)) };
        if tid == 0 || pid != saved.pid || self.check_pid_uipi(pid).is_err() {
            return false;
        }
        let mut gui = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if unsafe { GetGUIThreadInfo(tid, &mut gui) }.is_ok() && !gui.hwndFocus.0.is_null() {
            if gui.hwndFocus.0 as isize != saved.focus {
                return false;
            }
        }
        true
    }

    /// If WebView2 activated our typing panel on click despite `WS_EX_NOACTIVATE`,
    /// hand foreground focus back to `target.hwnd` and wait until the same
    /// control is live again. Never steals focus from any window other than
    /// our own typing panel.
    fn restore_if_panel_took_focus(&self, target: &Target) -> Result<()> {
        if !is_panel_foreground() {
            return Ok(());
        }
        let dest = HWND(target.hwnd as *mut _);
        // SAFETY: our typing panel is currently foreground, so Windows permits
        // handing foreground activation back to the destination window.
        if unsafe { !IsWindow(Some(dest)).as_bool() || !SetForegroundWindow(dest).as_bool() } {
            return Err("The destination window is no longer available. Choose Type again.".into());
        }
        let deadline = Instant::now() + Duration::from_millis(600);
        loop {
            if foreground_root() == Some(dest) && self.matches_live(target) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("The destination window didn't come forward. Click the field and choose Type again.".into());
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn matches_live(&self, target: &Target) -> bool {
        self.capture_live().ok().flatten().is_some_and(|a| {
            a.hwnd == target.hwnd
                && a.focus == target.focus
                && a.pid == target.pid
                && a.focus_pid == target.focus_pid
                && a.class == target.class
                && a.uia_runtime_id == target.uia_runtime_id
                && (!target.password || a.password)
        })
    }

    pub fn type_text(
        &self,
        target: &Target,
        text: &str,
        alive: &dyn Fn() -> bool,
        started: &mut dyn FnMut() -> Result<()>,
    ) -> Result<()> {
        crate::typing::validate(text.as_bytes())?;
        self.check_target_uipi(target)?;
        self.restore_if_panel_took_focus(target)?;
        self.same(target)?;
        let mut began = false;
        for c in text.chars() {
            if !alive() {
                return Err(
                    "Typing stopped: KeyHandoff locked, timed out or was cancelled. Some characters may already be in the field.".into(),
                );
            }
            self.same(target)?;
            if !began {
                started()?;
                began = true;
            }
            send_char(c)?;
            thread::sleep(Duration::from_millis(8));
        }
        Ok(())
    }

    fn check_pid_uipi(&self, pid: u32) -> Result<()> {
        check_uipi(self.self_integrity, target_integrity_rid(pid))
    }

    fn check_target_uipi(&self, target: &Target) -> Result<()> {
        self.check_pid_uipi(target.pid)?;
        if target.focus_pid != target.pid {
            self.check_pid_uipi(target.focus_pid)?;
        }
        if let Some(uia_pid) = target.uia_pid {
            if uia_pid != target.pid && uia_pid != target.focus_pid {
                self.check_pid_uipi(uia_pid)?;
            }
        }
        Ok(())
    }

    fn query_uia(&self, root_pid: u32, focus_pid: u32, is_uwp_host: bool) -> Option<UiaFocus> {
        let uia = self.uia.as_ref()?;
        // SAFETY: COM call on initialized IUIAutomation.
        let elem = unsafe { uia.GetFocusedElement() }.ok()?;
        let pid = unsafe { elem.CurrentProcessId() }.ok()? as u32;
        if pid == 0 {
            return None;
        }
        if pid != std::process::id() && pid != root_pid && pid != focus_pid && !is_uwp_host {
            return None;
        }
        let password = unsafe { elem.CurrentIsPassword() }.map(|b| b.as_bool()).unwrap_or(false);
        let runtime_id = read_runtime_id(&elem);
        Some(UiaFocus { pid, password, runtime_id })
    }

    fn same(&self, target: &Target) -> Result<()> {
        // Check UIPI before focus so an elevated target reports its real cause.
        self.check_target_uipi(target)?;
        let actual = self.capture_live()?;
        let same_target = actual.as_ref().is_some_and(|a| {
            a.hwnd == target.hwnd
                && a.focus == target.focus
                && a.pid == target.pid
                && a.focus_pid == target.focus_pid
                && a.class == target.class
                && a.uia_runtime_id == target.uia_runtime_id
                && (!target.password || a.password)
        });
        if !same_target {
            return Err(
                "Typing stopped because focus moved or the destination changed. Some characters may already be in the field.".into(),
            );
        }
        if modifiers_active() {
            return Err("Release modifier keys and turn off Caps Lock before typing.".into());
        }
        Ok(())
    }
}

fn foreground_root() -> Option<HWND> {
    // SAFETY: plain window query.
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        return None;
    }
    // SAFETY: `fg` is non-null.
    let root = unsafe { GetAncestor(fg, GA_ROOT) };
    Some(if root.0.is_null() { fg } else { root })
}

fn is_panel_foreground() -> bool {
    let panel = PANEL_HWND.load(Ordering::Relaxed);
    panel != 0 && foreground_root().is_some_and(|root| root.0 as isize == panel)
}

struct UiaFocus {
    pid: u32,
    password: bool,
    runtime_id: Option<Vec<i32>>,
}

fn read_runtime_id(elem: &IUIAutomationElement) -> Option<Vec<i32>> {
    // SAFETY: GetRuntimeId allocates a 1D SAFEARRAY of VT_I4 owned by the caller.
    let sa = unsafe { elem.GetRuntimeId() }.ok()?;
    if sa.is_null() {
        return None;
    }
    let _guard = SafeArrayGuard(sa);
    // SAFETY: valid 1D SAFEARRAY from GetRuntimeId.
    unsafe {
        let lbound = SafeArrayGetLBound(sa, 1).ok()?;
        let ubound = SafeArrayGetUBound(sa, 1).ok()?;
        let len = ubound.checked_sub(lbound)?.checked_add(1)?;
        if len <= 0 || len > 64 {
            return None;
        }
        let mut data: *mut c_void = std::ptr::null_mut();
        SafeArrayAccessData(sa, &mut data).ok()?;
        let slice = std::slice::from_raw_parts(data as *const i32, len as usize);
        let out = slice.to_vec();
        let _ = SafeArrayUnaccessData(sa);
        Some(out)
    }
}

fn is_shell_surface(win_class: &str) -> bool {
    matches!(
        win_class,
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow"
    )
}

fn build_class(root_exe: Option<&str>, focus_exe: Option<&str>, uia_exe: Option<&str>, win_class: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for exe in [root_exe, focus_exe, uia_exe].into_iter().flatten() {
        let lower = exe.to_lowercase();
        if lower.is_empty() || lower == "applicationframehost" {
            continue;
        }
        if !parts.contains(&lower) {
            parts.push(lower.clone());
        }
        // New Outlook runs as `olk.exe` (window class `Olk Host`); map it so the
        // shared chat/mail refusal in `typing.rs` catches it.
        if lower == "olk" && !parts.iter().any(|p| p == "outlook") {
            parts.push("outlook".into());
        }
    }
    if !win_class.is_empty() && !parts.iter().any(|p| p.eq_ignore_ascii_case(win_class)) {
        parts.push(win_class.to_string());
    }
    parts.join(" ")
}

fn window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` is a writable UTF-16 buffer.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

fn window_title(hwnd: HWND) -> String {
    // SAFETY: plain window query.
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 1];
    // SAFETY: `buf` has space for `len + 1` UTF-16 code units.
    let written = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if written <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..written as usize]).trim().to_string()
}

fn exe_stem(pid: u32) -> Option<String> {
    // SAFETY: limited process query handle, closed via OwnedHandle.
    let process = OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` UTF-16 units; `len` receives length written.
    unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    Path::new(&full).file_stem().and_then(|s| s.to_str()).map(ToString::to_string)
}

fn current_integrity() -> std::result::Result<Integrity, IntegrityErr> {
    let mut token = HANDLE::default();
    // SAFETY: current process pseudo-handle; closed via OwnedHandle.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.map_err(classify_err)?;
    let token = OwnedHandle(token);
    let rid = token_integrity_rid(token.0)?;
    let ui_access = token_ui_access(token.0).unwrap_or(false);
    Ok(Integrity { rid, ui_access })
}

fn target_integrity_rid(pid: u32) -> std::result::Result<u32, IntegrityErr> {
    // SAFETY: limited process query handle, closed via OwnedHandle.
    let process = OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.map_err(classify_err)?);
    let mut token = HANDLE::default();
    // SAFETY: valid process handle; closed via OwnedHandle.
    unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) }.map_err(classify_err)?;
    let token = OwnedHandle(token);
    token_integrity_rid(token.0)
}

fn classify_err(err: ::windows::core::Error) -> IntegrityErr {
    if err.code() == ERROR_ACCESS_DENIED.to_hresult() {
        IntegrityErr::Denied
    } else {
        IntegrityErr::Other
    }
}

fn token_integrity_rid(token: HANDLE) -> std::result::Result<u32, IntegrityErr> {
    let mut needed = 0u32;
    // SAFETY: size probe for TokenIntegrityLevel.
    let _ = unsafe { GetTokenInformation(token, TokenIntegrityLevel, None, 0, &mut needed) };
    if needed < std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32 {
        return Err(IntegrityErr::Other);
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: `buf` is at least `needed` bytes and aligned for TOKEN_MANDATORY_LABEL via read_unaligned.
    unsafe { GetTokenInformation(token, TokenIntegrityLevel, Some(buf.as_mut_ptr().cast()), needed, &mut needed) }.map_err(classify_err)?;
    let label = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()) };
    let sid = label.Label.Sid;
    if sid.is_invalid() {
        return Err(IntegrityErr::Other);
    }
    // SAFETY: valid SID owned by `buf`.
    let count = unsafe { *GetSidSubAuthorityCount(sid) };
    if count == 0 {
        return Err(IntegrityErr::Other);
    }
    // SAFETY: `count - 1` is the last sub-authority (the integrity RID).
    let rid = unsafe { *GetSidSubAuthority(sid, (count - 1) as u32) };
    Ok(rid)
}

fn token_ui_access(token: HANDLE) -> std::result::Result<bool, IntegrityErr> {
    let mut val = 0u32;
    let mut needed = 0u32;
    // SAFETY: `val` is a 4-byte u32 receiving TokenUIAccess.
    unsafe {
        GetTokenInformation(
            token,
            TokenUIAccess,
            Some((&mut val as *mut u32).cast()),
            std::mem::size_of::<u32>() as u32,
            &mut needed,
        )
    }
    .map_err(classify_err)?;
    Ok(val != 0)
}

fn check_uipi(self_integrity: Integrity, target: std::result::Result<u32, IntegrityErr>) -> Result<()> {
    if self_integrity.ui_access {
        return Ok(());
    }
    match target {
        Ok(rid) if rid > self_integrity.rid => Err(ELEVATED_ERR.into()),
        Ok(_) => Ok(()),
        Err(IntegrityErr::Denied) => Err(ELEVATED_ERR.into()),
        Err(IntegrityErr::Other) => Err("Couldn't verify the destination window's permissions.".into()),
    }
}

fn modifiers_active() -> bool {
    let held = [
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
    ];
    // SAFETY: plain keyboard state queries.
    unsafe {
        if held.iter().any(|vk| ((GetAsyncKeyState(vk.0 as i32) as u16) & 0x8000) != 0) {
            return true;
        }
        ((GetAsyncKeyState(VK_CAPITAL.0 as i32) as u16) & 0x8000) != 0 || (GetKeyState(VK_CAPITAL.0 as i32) & 1) != 0
    }
}

fn unicode_input(unit: u16, extra: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE | extra,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn encode_inputs(c: char) -> ([INPUT; 4], usize) {
    let mut units = [0u16; 2];
    let encoded = c.encode_utf16(&mut units);
    let mut inputs = [INPUT::default(); 4];
    let mut count = 0;
    for &unit in encoded.iter() {
        inputs[count] = unicode_input(unit, KEYBD_EVENT_FLAGS(0));
        count += 1;
        inputs[count] = unicode_input(unit, KEYEVENTF_KEYUP);
        count += 1;
    }
    (inputs, count)
}

fn send_char(c: char) -> Result<()> {
    let (inputs, count) = encode_inputs(c);
    // SAFETY: `inputs[..count]` holds valid keyboard INPUT structs.
    let sent = unsafe { SendInput(&inputs[..count], std::mem::size_of::<INPUT>() as i32) };
    if sent != count as u32 {
        // SAFETY: reads thread-local Win32 error from the failed SendInput.
        if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
            return Err(ELEVATED_ERR.into());
        }
        return Err("Windows blocked or dropped a keystroke. Some characters may already be in the field.".into());
    }
    Ok(())
}

/// Keep a floating panel non-activating on Windows, even when clicked or
/// hosting WebView2, so clicking **Type** leaves the destination field focused.
pub fn make_non_activating(panel: &tauri::WebviewWindow) -> tauri::Result<()> {
    let hwnd = HWND(panel.hwnd()?.0 as *mut _);
    PANEL_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    // SAFETY: `hwnd` is our own live Tauri window on the UI thread.
    unsafe {
        apply_no_activate(hwnd);
    }
    Ok(())
}

/// Apply `WS_EX_NOACTIVATE` and install the `WM_MOUSEACTIVATE`/`WM_SETFOCUS`
/// subclass on a top-level HWND. Separated so tests can verify it directly on
/// a real Win32 window.
unsafe fn apply_no_activate(hwnd: HWND) {
    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
    SetWindowLongW(hwnd, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 as i32));
    let _ = SetWindowPos(
        hwnd,
        None,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    );
    let _ = SetWindowSubclass(hwnd, Some(no_activate_subclass), SUBCLASS_ID, 0);
}

unsafe extern "system" fn no_activate_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _ref_data: usize,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETFOCUS => LRESULT(0),
        WM_NCACTIVATE if wparam.0 != 0 => DefSubclassProc(hwnd, msg, WPARAM(0), lparam),
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(no_activate_subclass), id);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::core::w;
    use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use ::windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SendMessageW, ShowWindow, CW_USEDEFAULT, HTCLIENT, MA_NOACTIVATE,
        SW_SHOWNOACTIVATE, WM_LBUTTONDOWN, WNDCLASSW, WS_CHILD, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    #[test]
    fn uipi_refuses_elevated_and_system_processes_without_consuming_once() {
        let medium = Integrity { rid: 0x2000, ui_access: false };
        let err = check_uipi(medium, Ok(0x3000)).unwrap_err();
        assert!(err.contains("administrator"), "{err}");
        let denied = check_uipi(medium, Err(IntegrityErr::Denied)).unwrap_err();
        assert!(denied.contains("administrator"), "{denied}");
        assert!(check_uipi(medium, Ok(0x2000)).is_ok());
        assert!(check_uipi(medium, Ok(0x1000)).is_ok());

        // Real Windows OS checks: typing is available, our own process is allowed,
        // PID 4 (System) is blocked, and type_text fails before calling `started`
        // (so Once keys are never consumed).
        assert!(crate::typing::Typing::availability().is_ok());
        let desktop = Desktop::open().unwrap();
        assert!(desktop.check_pid_uipi(std::process::id()).is_ok());
        let sys = desktop.check_pid_uipi(4).unwrap_err();
        assert!(sys.contains("administrator") || sys.contains("privileges"), "{sys}");

        let elevated_target = Target {
            title: "Administrator: Command Prompt".into(),
            class: "cmd ConsoleWindowClass".into(),
            password: false,
            hwnd: 1,
            focus: 1,
            pid: 4,
            focus_pid: 4,
            uia_pid: None,
            uia_runtime_id: None,
        };
        let mut started_calls = 0;
        let err = desktop
            .type_text(&elevated_target, "sk_test", &|| true, &mut || {
                started_calls += 1;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(started_calls, 0, "UIPI preflight failure must never consume a Once key");
        assert!(err.contains("administrator") || err.contains("privileges"), "{err}");

        // New Outlook (`olk.exe`) maps to `outlook` so the shared refusal catches it.
        let olk = build_class(Some("olk"), None, None, "Olk Host");
        assert!(olk.contains("outlook"), "{olk}");
        assert!(!build_class(Some("ApplicationFrameHost"), Some("notepad"), None, "ApplicationFrameWindow").contains("applicationframehost"));
    }

    #[test]
    fn unicode_inputs_encode_bmp_and_surrogate_pairs() {
        let (bmp, n) = encode_inputs('€');
        assert_eq!(n, 2);
        unsafe {
            assert_eq!(bmp[0].Anonymous.ki.wVk, VIRTUAL_KEY(0));
            assert_eq!(bmp[0].Anonymous.ki.wScan, 0x20AC);
            assert_eq!(bmp[0].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE);
            assert_eq!(bmp[1].Anonymous.ki.wScan, 0x20AC);
            assert_eq!(bmp[1].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
        }

        let (pair, n) = encode_inputs('😀');
        assert_eq!(n, 4);
        unsafe {
            assert_eq!(pair[0].Anonymous.ki.wScan, 0xD83D);
            assert_eq!(pair[0].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE);
            assert_eq!(pair[1].Anonymous.ki.wScan, 0xD83D);
            assert_eq!(pair[1].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
            assert_eq!(pair[2].Anonymous.ki.wScan, 0xDE00);
            assert_eq!(pair[2].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE);
            assert_eq!(pair[3].Anonymous.ki.wScan, 0xDE00);
            assert_eq!(pair[3].Anonymous.ki.dwFlags, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
        }
    }

    #[test]
    fn uia_distinguishes_real_win32_password_and_plain_edit_controls() {
        const ES_PASSWORD: u32 = 0x0020;
        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            DefWindowProcW(hwnd, msg, w, l)
        }
        let desktop = Desktop::open().unwrap();
        let uia = desktop.uia.as_ref().expect("Windows UI Automation should initialize");
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap();
            let cls = w!("KeyHandoffUiaEditTest");
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hinst.into(), lpszClassName: cls, ..Default::default() };
            let _ = RegisterClassW(&wc);
            let parent = CreateWindowExW(
                Default::default(),
                cls,
                w!("UIA Test"),
                WS_POPUP,
                0,
                0,
                200,
                120,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .unwrap();
            let plain = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_VISIBLE,
                10,
                10,
                180,
                24,
                Some(parent),
                None,
                Some(hinst.into()),
                None,
            )
            .unwrap();
            let secret = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                w!(""),
                ::windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE((WS_CHILD | WS_VISIBLE).0 | ES_PASSWORD),
                10,
                44,
                180,
                24,
                Some(parent),
                None,
                Some(hinst.into()),
                None,
            )
            .unwrap();

            let plain_el = uia.ElementFromHandle(plain).unwrap();
            let secret_el = uia.ElementFromHandle(secret).unwrap();
            assert!(!plain_el.CurrentIsPassword().unwrap().as_bool(), "plain EDIT must not report IsPassword");
            assert!(secret_el.CurrentIsPassword().unwrap().as_bool(), "ES_PASSWORD EDIT must report IsPassword");

            let id1 = read_runtime_id(&plain_el).expect("plain EDIT runtime id");
            let id2 = read_runtime_id(&secret_el).expect("password EDIT runtime id");
            assert_ne!(id1, id2, "distinct controls in one window must have distinct UIA runtime ids");

            let _ = DestroyWindow(parent);
        }
    }

    #[test]
    fn non_activating_window_rejects_mouse_activation() {
        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            DefWindowProcW(hwnd, msg, w, l)
        }
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap();
            let class_name = w!("KeyHandoffNoActTest");
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hinst.into(), lpszClassName: class_name, ..Default::default() };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST,
                class_name,
                w!("Panel"),
                WS_POPUP,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                120,
                80,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .unwrap();
            // Before applying our subclass, DefWindowProc activates on click (MA_ACTIVATE == 1).
            let before = SendMessageW(hwnd, WM_MOUSEACTIVATE, Some(WPARAM(0)), Some(LPARAM((HTCLIENT as isize) | ((WM_LBUTTONDOWN as isize) << 16))));
            assert_ne!(before.0 as u32, MA_NOACTIVATE);

            apply_no_activate(hwnd);
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            assert_ne!(ex & WS_EX_NOACTIVATE.0, 0, "WS_EX_NOACTIVATE must be set");
            let after = SendMessageW(hwnd, WM_MOUSEACTIVATE, Some(WPARAM(0)), Some(LPARAM((HTCLIENT as isize) | ((WM_LBUTTONDOWN as isize) << 16))));
            assert_eq!(after.0 as u32, MA_NOACTIVATE, "WM_MOUSEACTIVATE must return MA_NOACTIVATE");
            let _ = DestroyWindow(hwnd);
        }
    }

    /// Drives a separate WinForms process with both a plain TextBox and a
    /// password TextBox, verifying Unicode (including surrogate pairs),
    /// dynamic title mutation, UIA `IsPassword`, focus-loss interruption, and
    /// that a non-activating panel keeps the destination focused.
    #[test]
    #[ignore = "drives real Windows windows and SendInput"]
    fn windows_types_unicode_detects_password_and_stops_on_focus_change() {
        use std::io::{BufRead, BufReader, Write};
        use std::process::{Command, Stdio};

        let script = r#"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form = New-Object System.Windows.Forms.Form
$form.Text = 'Stripe Dashboard'
$form.Size = New-Object System.Drawing.Size(420, 180)
$form.StartPosition = 'CenterScreen'
$form.TopMost = $true

$plain = New-Object System.Windows.Forms.TextBox
$plain.Location = New-Object System.Drawing.Point(20, 20)
$plain.Size = New-Object System.Drawing.Size(360, 24)
$plain.Add_TextChanged({ $form.Text = 'Stripe Dashboard - edited' })

$secret = New-Object System.Windows.Forms.TextBox
$secret.Location = New-Object System.Drawing.Point(20, 64)
$secret.Size = New-Object System.Drawing.Size(360, 24)
$secret.UseSystemPasswordChar = $true

$form.Controls.Add($plain)
$form.Controls.Add($secret)

$timer = New-Object System.Windows.Forms.Timer
$timer.Interval = 25
$stdin = [Console]::In
$pending = New-Object System.Collections.Concurrent.ConcurrentQueue[string]
$reader = [System.Threading.Tasks.Task]::Run([Action]{
    while ($true) {
        $line = $stdin.ReadLine()
        if ($null -eq $line) { $pending.Enqueue('quit'); break }
        $pending.Enqueue($line.Trim())
    }
})

$timer.Add_Tick({
    $cmd = $null
    while ($pending.TryDequeue([ref]$cmd)) {
        switch ($cmd) {
            'get_plain'    { [Console]::Out.WriteLine(([System.Text.Json.JsonSerializer]::Serialize($plain.Text))); [Console]::Out.Flush() }
            'get_secret'   { [Console]::Out.WriteLine(([System.Text.Json.JsonSerializer]::Serialize($secret.Text))); [Console]::Out.Flush() }
            'clear'        { $plain.Text = ''; $secret.Text = ''; [Console]::Out.WriteLine('OK'); [Console]::Out.Flush() }
            'focus_plain'  { $form.Activate(); $plain.Focus() | Out-Null; [Console]::Out.WriteLine('OK'); [Console]::Out.Flush() }
            'focus_secret' { $form.Activate(); $secret.Focus() | Out-Null; [Console]::Out.WriteLine('OK'); [Console]::Out.Flush() }
            'quit'         { $timer.Stop(); $form.Close() }
        }
    }
})

$form.Add_Shown({
    $form.Activate()
    $plain.Focus() | Out-Null
    $timer.Start()
    [Console]::Out.WriteLine('READY')
    [Console]::Out.Flush()
})
[System.Windows.Forms.Application]::Run($form)
"#;
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();

        struct ChildGuard(std::process::Child);
        impl Drop for ChildGuard {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let _guard = ChildGuard(child);

        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "READY");
        thread::sleep(Duration::from_millis(250));

        let desktop = Desktop::open().unwrap();
        let target = desktop.capture().unwrap().expect("destination window must be captured");
        assert!(target.title.contains("Stripe"), "{target:?}");
        assert!(!target.password, "plain TextBox must not report password=true");

        // 1. Unicode including BMP + surrogate pair emoji, while the window title mutates.
        let text = "sk_synthetic_Az09-Ä€+/=~😀";
        let mut began = 0;
        desktop
            .type_text(&target, text, &|| true, &mut || {
                began += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(began, 1);
        thread::sleep(Duration::from_millis(100));

        writeln!(input, "get_plain").unwrap();
        input.flush().unwrap();
        line.clear();
        output.read_line(&mut line).unwrap();
        assert_eq!(serde_json::from_str::<String>(&line).unwrap(), text);

        // 2. Password TextBox reports password=true through UI Automation.
        writeln!(input, "focus_secret").unwrap();
        input.flush().unwrap();
        line.clear();
        output.read_line(&mut line).unwrap();
        thread::sleep(Duration::from_millis(200));

        let secret_target = desktop.capture().unwrap().expect("password field must be captured");
        assert!(secret_target.password, "password TextBox must report password=true: {secret_target:?}");
        assert_ne!(secret_target.focus, target.focus);

        // 3. Showing a non-activating panel keeps the destination window focused.
        unsafe extern "system" fn panel_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            DefWindowProcW(hwnd, msg, w, l)
        }
        let panel_hwnd = unsafe {
            let hinst = GetModuleHandleW(None).unwrap();
            let cls = w!("KeyHandoffNoActLive");
            let wc = WNDCLASSW { lpfnWndProc: Some(panel_proc), hInstance: hinst.into(), lpszClassName: cls, ..Default::default() };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST,
                cls,
                w!("Panel"),
                WS_POPUP,
                40,
                40,
                160,
                80,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .unwrap();
            apply_no_activate(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            hwnd
        };
        thread::sleep(Duration::from_millis(100));
        assert_eq!(
            desktop.capture().unwrap().as_ref().map(|t| (t.hwnd, t.focus)),
            Some((secret_target.hwnd, secret_target.focus)),
            "showing non-activating panel must not steal focus"
        );
        unsafe {
            let _ = DestroyWindow(panel_hwnd);
        }

        // 4. Moving focus to the plain box mid-send stops typing immediately.
        writeln!(input, "clear").unwrap();
        input.flush().unwrap();
        line.clear();
        output.read_line(&mut line).unwrap();

        let checks = std::cell::Cell::new(0);
        let input_cell = std::cell::RefCell::new((input, output));
        let alive = || {
            let n = checks.get() + 1;
            checks.set(n);
            if n == 2 {
                let mut io = input_cell.borrow_mut();
                writeln!(io.0, "focus_plain").unwrap();
                io.0.flush().unwrap();
                let mut ack = String::new();
                io.1.read_line(&mut ack).unwrap();
                thread::sleep(Duration::from_millis(80));
            }
            true
        };
        assert!(desktop.type_text(&secret_target, "abcdef", &alive, &mut || Ok(())).is_err());
        thread::sleep(Duration::from_millis(100));

        let (mut input, mut output) = input_cell.into_inner();
        writeln!(input, "get_secret").unwrap();
        input.flush().unwrap();
        line.clear();
        output.read_line(&mut line).unwrap();
        assert_eq!(serde_json::from_str::<String>(&line).unwrap(), "a");

        writeln!(input, "get_plain").unwrap();
        input.flush().unwrap();
        line.clear();
        output.read_line(&mut line).unwrap();
        assert_eq!(serde_json::from_str::<String>(&line).unwrap(), "", "no characters may leak into the newly focused box");

        let _ = writeln!(input, "quit");
        let _ = input.flush();
    }
}
