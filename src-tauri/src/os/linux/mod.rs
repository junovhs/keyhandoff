//! Linux backends: X11 clipboard, Secret Service master key, GTK drag-out,
//! a Unix socket that keeps one instance per profile, and one that programs
//! ask for kept keys over.

mod clipboard;
mod drag;
mod instance;
mod keys;
mod process;
mod protect;
pub mod typing;

pub use clipboard::{arm_capture, offer_file, offer_text, read_clipboard};
pub use drag::drag_file;
pub use instance::{forward_to_running, launch_files, listen_for_launches};
pub use keys::{agent, agent_session, connect_keys, descends_from, listen_for_keys, socket as key_socket};
pub use process::{exit_code, hook_env, hooked, ignore_interrupts, is_program, open_url, program_suffixes, same_file};
pub use protect::{forget_master_key, master_key, remember_master_key, remembered_master_key};

thread_local! {
    static SYSTEM_BUS: std::cell::RefCell<Option<dbus::blocking::Connection>> = const { std::cell::RefCell::new(None) };
}

/// Whether this login session's screen is locked, as logind reports it
/// (GNOME, KDE and most lockers set `LockedHint`). False when it can't say.
pub fn screen_locked() -> bool {
    use dbus::blocking::stdintf::org_freedesktop_dbus::Properties;
    SYSTEM_BUS.with(|bus| {
        let mut bus = bus.borrow_mut();
        if bus.is_none() {
            *bus = dbus::blocking::Connection::new_system().ok();
        }
        let Some(conn) = bus.as_ref() else { return false };
        let session = conn.with_proxy("org.freedesktop.login1", "/org/freedesktop/login1/session/auto", std::time::Duration::from_secs(1));
        session.get::<bool>("org.freedesktop.login1.Session", "LockedHint").unwrap_or(false)
    })
}

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

/// Create a directory only this user can enter.
pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

/// Write a file only this user can read, replacing it atomically.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let result = (|| {
        let mut f = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn a_running_clipboard_app_is_named_and_gone_once_closed() {
        // A stand-in process whose name is a known clipboard manager.
        let dir = std::env::temp_dir().join(format!("handoff-apps-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("copyq");
        fs::copy("/bin/sleep", &fake).unwrap();
        let mut child = Command::new(&fake).arg("30").spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(clipboard_apps().contains(&"CopyQ".to_string()));
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!clipboard_apps().contains(&"CopyQ".to_string()));
        fs::remove_dir_all(dir).unwrap();
    }
}

/// Serve a Unix socket at `path`, only this user can connect, on a thread
/// called `thread`, handing each client to `on_client`. Launch forwarding and
/// key requests share this. A stale socket from an earlier run is replaced.
fn serve_socket(path: &Path, thread: &str, mut on_client: impl FnMut(UnixStream) + Send + 'static) -> Result<(), String> {
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path).map_err(|e| e.to_string())?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    std::thread::Builder::new()
        .name(thread.into())
        .spawn(move || listener.incoming().flatten().for_each(&mut on_client))
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Per-login memory-backed directory (`$XDG_RUNTIME_DIR`), wiped at logout.
pub fn runtime_dir() -> PathBuf {
    dirs::runtime_dir().unwrap_or_else(std::env::temp_dir)
}

/// Clipboard managers that keep what you copy, by `/proc/<pid>/comm` name.
const CLIPBOARD_APPS: &[(&str, &str)] = &[
    ("gpaste-daemon", "GPaste"),
    ("copyq", "CopyQ"),
    ("klipper", "Klipper"),
    ("clipit", "ClipIt"),
    ("diodon", "Diodon"),
    ("parcellite", "Parcellite"),
    ("xfce4-clipman", "Clipman"),
    ("greenclip", "Greenclip"),
    ("clipmenud", "clipmenu"),
    ("clipcatd", "Clipcat"),
    ("qlipper", "Qlipper"),
];

/// Known clipboard managers running now, from the process list. Clipboard
/// extensions inside a desktop shell don't show up as processes.
pub fn clipboard_apps() -> Vec<String> {
    let running = fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())))
        .filter_map(|e| fs::read_to_string(e.path().join("comm")).ok())
        .map(|comm| comm.trim_end().to_string());
    super::known_apps(running, CLIPBOARD_APPS)
}

/// The login name; the screens let you change the name you go by.
pub fn user_name() -> Option<String> {
    std::env::var("USER").ok()
}

/// Keep a panel from ever taking keyboard focus, even when shown, so typing
/// never moves focus away from the field it types into.
pub fn never_take_focus(panel: &tauri::WebviewWindow) -> tauri::Result<()> {
    use gtk::prelude::*;
    let native = panel.gtk_window()?;
    native.set_accept_focus(false);
    native.set_focus_on_map(false);
    Ok(())
}

/// For tests: the backend a profile from before key slots kept its master
/// key in without a keyring, a `0600` file.
#[cfg(test)]
pub const OLD_KEY_BACKEND: Option<&str> = Some(protect::FILE);

/// Safe Copy can tell when something reads the clipboard while it listens.
/// Safe Copy owns the clipboard with bait while it listens and sees who reads it.
pub const CLIPBOARD_BAIT: bool = true;

/// The `keyhandoff` command is put on `PATH` by the installer or package here.
pub fn install_command() -> Option<PathBuf> {
    None
}
