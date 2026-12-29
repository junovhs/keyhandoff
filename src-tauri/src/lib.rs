//! KeyHandoff backend. This Rust side alone holds secret values;
//! commands give the screens names, states and ids only.
//!
//! `core` holds every flow, `os` the per-OS clipboard, key protection,
//! drag-out and key socket, `store` and `vault` the protected files, and
//! `pointer` what programs asking for keys send. This file is the Tauri glue:
//! commands, the one window and opening files.

mod core;
mod envfile;
mod folder;
mod mask;
mod nearby;
mod os;
mod placeholder;
mod pointer;
mod run;
mod session;
mod slots;
mod store;
mod tpm;
mod typing;
mod update;
mod vault;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, UserAttentionType, WebviewWindow, WindowEvent};
use zeroize::Zeroizing;

use crate::core::{Answer, Clipboard, Handoff, View};

/// `keyhandoff run …`: start a command with its keys; returns the exit code.
pub fn run_command(args: &[String]) -> i32 {
    run::main(args)
}
use crate::session::Session;
use crate::update::{UpdateView, Updates};
use crate::vault::Keep;

const MAIN: &str = "main";
const EXPIRY_CHECK: Duration = Duration::from_secs(60);
const LOCK_CHECK: Duration = Duration::from_secs(5);
/// A check this late means the computer was asleep.
const SLEPT: Duration = Duration::from_secs(60);
/// A program asking while locked waits this long for you to unlock.
const UNLOCK_WAIT: Duration = Duration::from_secs(120);

/// Tell the screens to refresh. While Safe Copy is on, the window stays above
/// other apps so you can copy a key from them; it keeps its size, so nothing
/// jumps between screens. A program asking for a key only requests attention.
fn changed(app: &AppHandle) {
    let Some(handoff) = app.try_state::<Arc<Session>>().and_then(|s| s.current()) else {
        let _ = app.emit("changed", ());
        return;
    };
    let view = handoff.view();
    let state = view.safe.state;
    if let Some(win) = app.get_webview_window(MAIN) {
        set_safe_copy_mode(&win, state != "off");
        if view.program.is_some() {
            let _ = win.request_user_attention(Some(UserAttentionType::Informational));
        } else if state == "caught" {
            // Naming a key the user just caught needs the keyboard.
            let _ = win.set_focus();
        }
    }
    let _ = app.emit("changed", ());
}

/// Whether Safe Copy last put the window on top, so it's only changed on the switch.
static ON_TOP: Mutex<bool> = Mutex::new(false);

fn set_safe_copy_mode(win: &WebviewWindow, on: bool) {
    let mut on_top = ON_TOP.lock().unwrap_or_else(|e| e.into_inner());
    if *on_top != on {
        *on_top = on;
        let _ = win.set_always_on_top(on);
        if on {
            let _ = win.unminimize();
            let _ = win.show();
        }
    }
}

/// Refresh after a command and pass its result on.
fn done(app: &AppHandle, result: Result<(), String>) -> Result<(), String> {
    changed(app);
    result
}

type S<'a> = State<'a, Arc<Session>>;

/// The open core, for a command from the window; locked, the command fails.
/// Using it counts as activity, so the idle lock waits.
struct H(Arc<Handoff>);

impl std::ops::Deref for H {
    type Target = Handoff;
    fn deref(&self) -> &Handoff {
        &self.0
    }
}

impl<'de, R: tauri::Runtime> tauri::ipc::CommandArg<'de, R> for H {
    fn from_command(command: tauri::ipc::CommandItem<'de, R>) -> Result<Self, tauri::ipc::InvokeError> {
        let session = command.message.webview().state::<Arc<Session>>().inner().clone();
        session.touch(now_ms()).map(H).map_err(Into::into)
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[derive(Serialize)]
struct GateView {
    open_automations: bool,
    overnight: bool,
    /// setup (no passphrase yet), locked or open.
    state: &'static str,
    /// An older profile whose keys move behind the new passphrase.
    migrating: bool,
    /// Shown once, after setup, to write down.
    recovery: Option<String>,
    /// The two groups of it (0 to 7) to type back before it goes.
    recovery_ask: Option<[usize; 2]>,
    min_passphrase: usize,
    /// A TPM PIN unlocks it, so the lock screen asks for that first.
    pin: bool,
    min_pin: usize,
    /// A signed update, downloaded and waiting for a restart.
    update: Option<UpdateView>,
}

#[tauri::command]
fn gate(s: S, jobs: State<'_, Arc<core::Jobs>>, updates: State<'_, Arc<Updates>>) -> GateView {
    let (state, migrating) = s.state();
    let recovery = s.recovery.lock().unwrap_or_else(|e| e.into_inner());
    GateView {
        open_automations: std::env::args().skip(1).any(|arg| arg == "--automations"),
        overnight: jobs.armed(),
        state,
        migrating,
        recovery: recovery.as_ref().map(|r| r.code.to_string()),
        recovery_ask: recovery.as_ref().map(|r| r.ask),
        min_passphrase: slots::MIN_PASSPHRASE,
        pin: s.has_pin(),
        min_pin: slots::MIN_PIN,
        update: updates.view(),
    }
}

/// Restart to update: install the waiting update now.
#[tauri::command]
fn update_now(app: AppHandle, updates: State<'_, Arc<Updates>>) -> Result<(), String> {
    updates.install(&app)
}

/// Open KeyHandoff's or its maker's website in the default browser. Only
/// these two fixed addresses: the screens name a site, never a URL.
#[tauri::command]
fn open_site(site: String) -> Result<(), String> {
    let url = match site.as_str() {
        "keyhandoff" => "https://keyhandoff.dev",
        "maker" => "https://strangesystems.dev",
        _ => return Err("Unknown site.".into()),
    };
    os::open_url(url).map_err(|_| "Couldn't open your browser.".into())
}

/// Five random words to use as the passphrase.
#[tauri::command]
fn suggest() -> String {
    slots::suggest().to_string()
}

/// Argon2id takes about a second, so these run off the main thread.
#[tauri::command]
async fn set_up(app: AppHandle, passphrase: String) -> Result<(), String> {
    let passphrase = Zeroizing::new(passphrase);
    opening(app, Box::new(move |locked, session| {
        let (store, settings, code) = locked.set_up(&passphrase)?;
        session.hold_recovery(code);
        Ok((store, settings))
    }))
    .await
}

#[tauri::command]
async fn unlock(app: AppHandle, passphrase: String) -> Result<(), String> {
    let passphrase = Zeroizing::new(passphrase);
    opening(app, Box::new(move |locked, _| locked.unlock(&passphrase))).await
}

#[tauri::command]
async fn recover(app: AppHandle, code: String, passphrase: String) -> Result<(), String> {
    let (code, passphrase) = (Zeroizing::new(code), Zeroizing::new(passphrase));
    opening(app, Box::new(move |locked, _| locked.recover(&code, &passphrase))).await
}

#[tauri::command]
async fn unlock_pin(app: AppHandle, pin: String) -> Result<(), String> {
    let pin = Zeroizing::new(pin);
    opening(app, Box::new(move |locked, _| locked.unlock_pin(&mut *tpm::open()?, &pin))).await
}

#[tauri::command]
async fn add_pin(app: AppHandle, h: H, pin: String) -> Result<(), String> {
    let pin = Zeroizing::new(pin);
    let handoff = h.0.clone();
    let result = tauri::async_runtime::spawn_blocking(move || handoff.add_pin(&pin)).await.map_err(|e| e.to_string())?;
    done(&app, result)
}

/// Save a backup where you choose. False if you cancelled.
#[tauri::command]
async fn save_backup(app: AppHandle, h: H, date: String) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let bytes = h.backup()?;
    drop(h);
    // Today's date from the screen, for the suggested file name only.
    let date: String = date.chars().filter(|c| c.is_ascii_digit() || *c == '-').take(10).collect();
    let picked = app.dialog().file().set_title("Save a backup").set_file_name(format!("KeyHandoff backup{}{date}.{}", if date.is_empty() { "" } else { " " }, store::BACKUP_EXTENSION))
        .add_filter("KeyHandoff backup", &[store::BACKUP_EXTENSION]).blocking_save_file();
    let Some(picked) = picked else { return Ok(false) };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| format!("Could not save the backup: {e}"))?;
    Ok(true)
}

/// Fill a new profile from a backup you pick, opened with its recovery code,
/// and set a new passphrase. False if you cancelled the file picker.
#[tauri::command]
async fn restore_backup(app: AppHandle, code: String, passphrase: String) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let (code, passphrase) = (Zeroizing::new(code), Zeroizing::new(passphrase));
    let picked = app.dialog().file().set_title("Choose your backup")
        .add_filter("KeyHandoff backup", &[store::BACKUP_EXTENSION]).blocking_pick_file();
    let Some(picked) = picked else { return Ok(false) };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&path).map_err(|e| format!("Could not read the backup: {e}"))?;
    app.state::<Arc<core::Jobs>>().clear();
    opening(app, Box::new(move |locked, _| locked.restore(&bytes, &code, &passphrase))).await?;
    Ok(true)
}

#[tauri::command]
fn remove_pin(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.remove_pin().inspect(|_| h.jobs().record("Vault", "Removed PIN", &[])))
}

/// Two groups of the recovery code, typed back to show it was written down.
#[tauri::command]
fn recovery_done(app: AppHandle, s: S, groups: Vec<String>) -> Result<(), String> {
    let groups = Zeroizing::new(groups);
    done(&app, s.confirm_recovery(&groups))
}

#[tauri::command]
fn remember(app: AppHandle, s: S, on: bool) -> Result<(), String> {
    let result = s.remember(on);
    if result.is_ok() {
        let jobs = app.state::<Arc<core::Jobs>>();
        if on { jobs.clear(); }
        jobs.record("KeyHandoff", if on { "Remember enabled" } else { "Ask to unlock enabled" }, &[]);
    }
    done(&app, result)
}

#[tauri::command]
fn set_lock_after(app: AppHandle, s: S, minutes: Option<u32>) -> Result<(), String> {
    done(&app, s.set_lock_after(minutes, now_ms()).inspect(|_| app.state::<Arc<core::Jobs>>().record("KeyHandoff", "Automatic lock settings changed", &[])))
}

#[tauri::command]
fn lock(app: AppHandle, s: S) -> Result<(), String> {
    let result = s.lock();
    if result.is_ok() { app.state::<Arc<core::Jobs>>().record("KeyHandoff", "Vault locked", &[]); }
    done(&app, result)
}

/// Open the locked profile with `how`, then open the files that waited.
async fn opening(app: AppHandle, how: session::How<'static>) -> Result<(), String> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let session = app.state::<Arc<Session>>().inner().clone();
        session.open(how, now_ms())?;
        let files = std::mem::take(&mut *session.files.lock().unwrap_or_else(|e| e.into_inner()));
        open_files(&app, &files, false);
        changed(&app);
        Ok(())
    })
    .await;
    result.map_err(|e| e.to_string())?
}

// Only a known absence of Hello permits a passphrase. Errors, busy devices
// and rejected requests are terminal for this attempt.
#[cfg(windows)]
fn hello(window: Option<&WebviewWindow>, message: &str) -> Result<bool, String> {
    use windows::{core::{factory, HSTRING}, Security::Credentials::UI::{
        UserConsentVerifier, UserConsentVerifierAvailability as Availability, UserConsentVerificationResult as Verification,
    }, Win32::System::WinRT::{IUserConsentVerifierInterop, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED}};
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { RoUninitialize() } }
    }
    let failed = |_| "Windows Hello could not complete verification. Try again.".to_string();
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(failed)?;
    let _apartment = Apartment;
    match UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.join()).map_err(failed)? {
        Availability::Available => (),
        Availability::DeviceNotPresent | Availability::NotConfiguredForUser | Availability::DisabledByPolicy => return Ok(false),
        _ => return Err("Windows Hello is busy. Try again.".into()),
    }
    let Some(window) = window else { return Ok(true) };
    let hwnd = window.hwnd().map_err(|_| "Open the main KeyHandoff window.")?;
    let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>().map_err(failed)?;
    let request: windows_future::IAsyncOperation<Verification> = unsafe {
        verifier.RequestVerificationForWindowAsync(hwnd, &HSTRING::from(message))
    }.map_err(failed)?;
    match request.join().map_err(failed)? {
        Verification::Verified => Ok(true),
        Verification::Canceled => Err("Confirmation canceled. No access was saved.".into()),
        _ => Err("Windows Hello did not verify you. No access was saved.".into()),
    }
}

#[cfg(not(windows))]
fn hello(_: Option<&WebviewWindow>, _: &str) -> Result<bool, String> { Ok(false) }

#[tauri::command]
async fn hello_available() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(|| hello(None, "")).await.map_err(|e| e.to_string())?
}

fn confirm_access(window: &WebviewWindow, profile: &str, password: &str, message: &str) -> Result<(), String> {
    verify_access(hello(Some(window), message), password, |password| {
        let slots = slots::Slots::load(&store::profile_dir(profile))?;
        slots.unlock(password).map(|_| ()).map_err(|_| "Check your vault passphrase and try again.".into())
    })
}

fn verify_access(verification: Result<bool, String>, password: &str,
    check: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    if verification? { return Ok(()) }
    if password.is_empty() { return Err("A configured vault passphrase is required. Reopen the review and try again.".into()) }
    check(password)
}

#[test]
fn only_unavailable_hello_permits_passphrase_confirmation() {
    assert!(verify_access(Err("Canceled".into()), "valid", |_| panic!()).is_err());
    assert!(verify_access(Ok(true), "", |_| panic!()).is_ok());
    assert!(verify_access(Ok(false), "", |_| panic!()).is_err());
    assert!(verify_access(Ok(false), "wrong", |_| Err("Invalid".into())).is_err());
    assert!(verify_access(Ok(false), "valid", |p| { assert_eq!(p, "valid"); Ok(()) }).is_ok());
}

struct JobProfile(String);

#[tauri::command]
async fn automations(window: WebviewWindow, app: AppHandle, action: String, task: String, fingerprint: String, passphrase: String) -> Result<serde_json::Value, String> {
    let password = Zeroizing::new(passphrase);
    if window.label() != MAIN { return Err("Open the main KeyHandoff window.".into()) }
    let profile = app.state::<JobProfile>().0.clone();
    let session = app.state::<Arc<Session>>().inner().clone();
    let jobs = app.state::<Arc<core::Jobs>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let h = session.touch(now_ms())?;
        if action == "activity" { return Ok(serde_json::json!(jobs.activity())) }
        if action == "stop" { h.stop_overnight(&task)?; return Ok(serde_json::Value::Null) }
        if action == "remove" { h.revoke_saved(&fingerprint)?; return Ok(serde_json::Value::Null) }
        let tasks = if profile == "default" { core::scheduled(None) } else { Err("Task discovery requires the default profile.".into()) };
        if action == "list" {
            let warning = tasks.as_ref().err().cloned();
            let rows = h.job_views(tasks.unwrap_or_default());
            return Ok(serde_json::json!({"rows":rows,"warning":warning,"active":jobs.active(),"saved":h.saved_jobs()}))
        }
        let mut row = tasks?.into_iter().find(|t| t.task == task).ok_or("Task no longer found. Refresh the list.")?;
        let arming = action == "arm" || action.starts_with("arm-direct/");
        let reviewed = if action == "approve" || arming {
            if arming && session.remembered() {
                return Err("Turn off Remember in Security before allowing a locked run.".into())
            }
            let keys = h.review_job_keys(&row, &fingerprint)?;
            let message = if arming { "Allow this job to use the reviewed keys while locked" }
                else { "Approve background access for this job" };
            if let Err(error) = confirm_access(&window, &profile, &password, message) {
                jobs.record("Automations", "Confirmation failed", &[]);
                return Err(error)
            }
            row = core::scheduled(None)?.into_iter().find(|t| t.task == task).ok_or("Task no longer found. Refresh the list.")?;
            Some(keys)
        } else { None };
        if !session.current().is_some_and(|current| Arc::ptr_eq(&current, &h)) { return Err("Vault locked. Review again.".into()) }
        h.apply_job(row, &fingerprint, &action, reviewed.as_deref())?;
        Ok(serde_json::Value::Null)
    }).await.map_err(|_| "Could not finish the automation review.".to_string())?
}

/// Not activity: the screens refresh on every change, including the clock.
#[tauri::command]
fn view(s: S) -> Result<View, String> {
    Ok(s.current().ok_or("KeyHandoff is locked.")?.view())
}

#[tauri::command]
fn prepare_card(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.prepare_card())
}

#[tauri::command]
async fn save_card_file(app: AppHandle, h: H) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let (file, card) = h.drag_source("request").ok_or("Create a receiving card first.")?;
    drop(h);
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("Receiving card.handoff");
    let picked = app.dialog().file().set_title("Save receiving card").set_file_name(name)
        .add_filter("KeyHandoff card", &["handoff"]).blocking_save_file();
    let Some(picked) = picked else { return Ok(false) };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    std::fs::write(path, card).map_err(|e| format!("Could not save the card: {e}"))?;
    Ok(true)
}

#[tauri::command]
async fn open_handoff_file(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog().file().set_title("Open a KeyHandoff file")
        .add_filter("KeyHandoff", &["handoff"]).blocking_pick_file();
    if let Some(file) = picked {
        let path = file.into_path().map_err(|e| e.to_string())?;
        let session = app.state::<Arc<Session>>();
        done(&app, session.touch(now_ms())?.open_path(&path))?;
    }
    Ok(())
}

#[tauri::command]
fn copy_card(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.copy_card())
}

#[tauri::command]
fn save_team(app: AppHandle, h: H, id: Option<String>, name: String, members: Vec<String>) -> Result<String, String> {
    let result = h.save_team(id.as_deref(), &name, &members);
    changed(&app);
    result
}

#[tauri::command]
fn delete_team(app: AppHandle, h: H, id: String) -> Result<(), String> {
    done(&app, h.delete_team(&id))
}

/// The folder picker for a team folder. Runs off the main thread, since it
/// waits for the person to choose.
#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog().file().blocking_pick_folder().and_then(|f| f.into_path().ok()).map(|p| p.display().to_string())
}

#[tauri::command]
fn make_folder_team(app: AppHandle, h: H, name: String, folder: String) -> Result<String, String> {
    let result = h.make_folder_team(&name, &PathBuf::from(folder));
    changed(&app);
    result
}

#[tauri::command]
fn join_team(app: AppHandle, h: H, folder: Option<String>) -> Result<(), String> {
    done(&app, h.join_team(folder.map(PathBuf::from).as_deref()))
}

#[tauri::command]
fn close_invite(app: AppHandle, h: H) {
    h.close_invite();
    changed(&app);
}

#[tauri::command]
fn add_to_team(app: AppHandle, h: H, team: String, member: String) -> Result<(), String> {
    done(&app, h.add_to_team(&team, &member))
}

#[tauri::command]
fn share_with_folder_team(app: AppHandle, h: H, team: String, key: String) -> Result<(), String> {
    done(&app, h.share_with_folder_team(&team, &key))
}

#[tauri::command]
fn replace(app: AppHandle, h: H, key: String) -> Result<(), String> {
    done(&app, h.replace(&key))
}

#[tauri::command]
fn keep_replacement(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.keep_replacement())
}

#[tauri::command]
fn remove_from_team(app: AppHandle, h: H, team: String, member: String) -> Result<(), String> {
    done(&app, h.remove_from_team(&team, &member))
}

#[tauri::command]
fn reconcile_folder_team(
    app: AppHandle,
    h: H,
    team: String,
    approved_members: Vec<String>,
    observed_version: u64,
    confirm_equal_version: bool,
) -> Result<(), String> {
    done(&app, h.reconcile_folder_team(&team, &approved_members, observed_version, confirm_equal_version))
}

#[tauri::command]
fn retire_folder_team(app: AppHandle, h: H, team: String) -> Result<(), String> {
    done(&app, h.retire_folder_team(&team))
}

#[tauri::command]
fn set_nearby(app: AppHandle, h: H, on: bool) -> Result<(), String> {
    done(&app, h.set_nearby(on))
}

/// Hands the sealed key to its person's computer on the local network. Off the
/// main thread: it waits for their computer to answer.
#[tauri::command]
async fn send_nearby(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.send_nearby())
}

#[tauri::command]
fn start_pairing(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.start_pairing())
}

#[tauri::command]
fn cancel_pairing(app: AppHandle, h: H) {
    h.cancel_pairing();
    changed(&app);
}

/// Sends your card to someone nearby. Off the main thread: it waits for them.
#[tauri::command]
async fn pair_with(app: AppHandle, h: H, computer: String) -> Result<(), String> {
    done(&app, h.pair_with(&computer))
}

#[tauri::command]
fn confirm_pairing(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.confirm_pairing())
}

#[tauri::command]
fn turn_away(app: AppHandle, h: H, team: String, member: String) -> Result<(), String> {
    done(&app, h.turn_away(&team, &member))
}

#[tauri::command]
fn welcome_preview(h: H, team: String, member: String) -> Result<core::WelcomePreview, String> {
    h.welcome_preview(&team, &member)
}

#[tauri::command]
fn resolve_legacy_team_key(app: AppHandle, h: H, key: String, team: Option<String>) -> Result<(), String> {
    done(&app, h.resolve_legacy_team_key(&key, team.as_deref()))
}

#[tauri::command]
fn welcome(app: AppHandle, h: H, team: String, member: String, keys: Vec<String>) -> Result<(), String> {
    done(&app, h.welcome_reviewed(&team, &member, &keys))
}

#[tauri::command]
fn forget_contact(app: AppHandle, h: H, id: String) -> Result<(), String> {
    done(&app, h.forget_contact(&id))
}

#[tauri::command]
fn send_kept(app: AppHandle, h: H, contact: String, key: String) -> Result<(), String> {
    done(&app, h.send_kept(&contact, &key).inspect(|_| h.record_key_action("Prepared a key for a contact", &key)))
}

#[tauri::command]
fn send_kept_to_team(app: AppHandle, h: H, team: String, key: String) -> Result<(), String> {
    done(&app, h.send_kept_to_team(&team, &key).inspect(|_| h.record_key_action("Prepared a key for a team", &key)))
}

#[tauri::command]
fn add(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.add())
}

#[tauri::command]
fn retry(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.retry())
}

#[tauri::command]
fn paste(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.paste())
}

#[tauri::command]
fn keep_own(app: AppHandle, h: H, label: String, keep: Keep) -> Result<(), String> {
    done(&app, h.keep_own(&label, keep).inspect(|_| h.jobs().record("Vault", "Saved a key", &[])))
}

/// The file picker for a .env file to import. Off the main thread, since it
/// waits for the person to choose; returns the path, or none if cancelled.
#[tauri::command]
async fn pick_env_file(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog().file().set_title("Choose a .env file to import").blocking_pick_file().and_then(|f| f.into_path().ok()).map(|p| p.display().to_string())
}

#[tauri::command]
fn start_import(app: AppHandle, h: H, file: String) -> Result<(), String> {
    done(&app, h.start_import(&PathBuf::from(file)))
}

#[tauri::command]
fn finish_import(app: AppHandle, h: H, vars: Vec<String>, keep: Keep) -> Result<(), String> {
    done(&app, h.finish_import(&vars, keep).inspect(|_| h.jobs().record("Vault", "Imported keys", &[])))
}

#[tauri::command]
fn close_import(app: AppHandle, h: H) {
    h.close_import();
    changed(&app);
}

#[tauri::command]
fn copy_sealed(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.copy_sealed())
}

#[tauri::command]
fn copy_request(app: AppHandle, h: H) -> Result<(), String> {
    done(&app, h.copy_request())
}

/// Start dragging the sealed or request file out of the calling window.
/// Sync commands run on the main thread, which GTK needs.
#[tauri::command]
fn drag_out(window: WebviewWindow, h: H, what: String) -> Result<(), String> {
    let (file, text) = h.drag_source(&what).ok_or("Nothing to drag.")?;
    os::drag_file(&window, &file, text)
}

#[tauri::command]
fn close_safe(app: AppHandle, h: H) {
    h.close_safe();
    changed(&app);
}

#[tauri::command]
fn set_keep(app: AppHandle, h: H, id: String, keep: Keep) -> Result<(), String> {
    done(&app, h.set_keep(&id, keep).inspect(|_| h.record_key_action("Changed key lifetime", &id)))
}

#[tauri::command]
fn forget(app: AppHandle, h: H, id: String) -> Result<(), String> {
    done(&app, h.forget(&id))
}

#[tauri::command]
fn copy_pointer(app: AppHandle, h: H, id: String) -> Result<(), String> {
    done(&app, h.copy_pointer(&id))
}

#[tauri::command]
fn set_hosts(app: AppHandle, h: H, id: String, hosts: String) -> Result<(), String> {
    done(&app, h.set_hosts(&id, &hosts).inspect(|_| h.record_key_action("Changed allowed servers", &id)))
}

#[tauri::command]
fn set_name(app: AppHandle, h: H, name: String) -> Result<(), String> {
    done(&app, h.set_name(&name))
}

#[tauri::command]
async fn answer(window: WebviewWindow, app: AppHandle, h: H, id: u64, answer: Answer, passphrase: Option<String>) -> Result<(), String> {
    if !matches!(answer, Answer::Always | Answer::AlwaysBackground) {
        return done(&app, h.review_answer(id, answer, || Err("Confirmation required.".into())))
    }
    let password = Zeroizing::new(passphrase.unwrap_or_default());
    if window.label() != MAIN { return Err("Open the main KeyHandoff window.".into()) }
    let profile = app.state::<JobProfile>().0.clone();
    let session = app.state::<Arc<Session>>().inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        h.review_answer(id, answer, || {
            let message = if answer == Answer::AlwaysBackground { "Always allow this command, including background runs" }
                else { "Always allow this command to use the reviewed keys" };
            confirm_access(&window, &profile, &password, message)?;
            if !session.current().is_some_and(|current| Arc::ptr_eq(&current, &h.0)) {
                return Err("Vault locked. Review again.".into())
            }
            Ok(())
        })
    }).await.map_err(|e| e.to_string())?;
    done(&app, result)
}

#[tauri::command]
fn revoke_session(h: H, id: u64) {
    h.revoke_session(id);
}

#[tauri::command]
fn dismiss(app: AppHandle, h: H) {
    h.dismiss();
    changed(&app);
}

#[tauri::command]
fn typing_available() -> Result<(), String> { typing::Typing::availability() }

#[tauri::command]
fn typing_view(t: State<'_, Arc<typing::Typing>>) -> typing::TypingView { t.view() }

#[tauri::command]
fn start_typing(app: AppHandle, t: State<'_, Arc<typing::Typing>>, id: String) -> Result<(), String> { t.start(&app, &id) }

#[tauri::command]
fn cancel_typing(app: AppHandle, t: State<'_, Arc<typing::Typing>>) { t.cancel(&app); }

#[tauri::command]
async fn type_key(app: AppHandle, token: u64, revision: u64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Arc<typing::Typing>>().send(&app, token, revision)).await.map_err(|e| e.to_string())?
}

/// Called by the main window after its first paint: show it and log cold start.
#[tauri::command]
fn ready(app: AppHandle, started: State<Started>) -> Result<(), String> {
    let main = app.get_webview_window(MAIN).ok_or("no main window")?;
    if !main.is_visible().unwrap_or(true) {
        main.show().map_err(|e| e.to_string())?;
        main.set_focus().map_err(|e| e.to_string())?;
        eprintln!("keyhandoff: cold start to visible main window: {} ms", started.0.elapsed().as_millis());
    }
    Ok(())
}

struct Started(Instant);

/// Open files given on the command line, by a later launch or by a drop.
/// Errors become the main window's notice. `raise` brings the main window
/// forward; at startup the screens show it themselves once painted.
fn open_files(app: &AppHandle, files: &[PathBuf], raise: bool) {
    let Some(session) = app.try_state::<Arc<Session>>() else { return };
    let Some(handoff) = session.current() else {
        // Locked: they open once you unlock.
        session.files.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(files);
        if let (true, Some(main)) = (raise, app.get_webview_window(MAIN)) {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
        return;
    };
    for file in files {
        if let Err(e) = handoff.open_path(file) {
            handoff.problem(e);
        }
    }
    if !raise {
        changed(app);
        return;
    }
    if let Some(main) = app.get_webview_window(MAIN) {
        let _ = main.show();
        let _ = main.unminimize();
        if handoff.view().safe.state == "off" {
            let _ = main.set_focus();
        }
    }
    changed(app);
}

struct Args {
    profile: String,
    files: Vec<PathBuf>,
}

/// `keyhandoff [--profile NAME] [FILE...]`; `KEYHANDOFF_PROFILE` also picks the profile.
fn parse_args() -> Result<Args, String> {
    let mut profile = std::env::var("KEYHANDOFF_PROFILE").ok().filter(|p| !p.is_empty());
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--profile" {
            profile = Some(args.next().ok_or("--profile needs a name")?);
        } else if let Some(p) = arg.strip_prefix("--profile=") {
            profile = Some(p.to_string());
        } else if !arg.starts_with('-') {
            let path = PathBuf::from(&arg);
            files.push(path.canonicalize().unwrap_or(path));
        }
    }
    let profile = profile.unwrap_or_else(|| "default".into());
    if !store::valid_profile(&profile) {
        return Err(format!("profile names use a-z, 0-9, - and _: {profile}"));
    }
    Ok(Args { profile, files })
}

pub fn run() {
    let started = Instant::now();
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("keyhandoff: {e}");
            std::process::exit(2);
        }
    };
    if os::forward_to_running(&args.profile, &args.files) {
        return;
    }
    let updates = Arc::new(Updates::default());
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .manage(Started(started))
        .manage(Arc::new(typing::Typing::default()))
        .manage(updates.clone())
        .invoke_handler(tauri::generate_handler![
            automations, gate, open_site, suggest, set_up, unlock, recover, recovery_done, save_backup, restore_backup, lock, remember, set_lock_after, unlock_pin, add_pin, remove_pin, view, send_kept, send_kept_to_team, prepare_card, save_card_file, open_handoff_file, copy_card, save_team, delete_team, forget_contact, welcome_preview, resolve_legacy_team_key, welcome, pick_folder, make_folder_team, join_team, close_invite, add_to_team, remove_from_team, reconcile_folder_team, retire_folder_team, turn_away, set_nearby, send_nearby, start_pairing, cancel_pairing, pair_with, confirm_pairing, share_with_folder_team, replace, keep_replacement, add, retry, paste, keep_own, pick_env_file, start_import, finish_import, close_import, copy_sealed, copy_request, drag_out, close_safe, set_keep,
            forget, copy_pointer, set_hosts, set_name, hello_available, answer, revoke_session, dismiss, ready, update_now,
            typing_available, typing_view, start_typing, cancel_typing, type_key
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let (profile, starter) = (args.profile.clone(), handle.clone());
            let jobs = Arc::new(core::Jobs::default());
            app.manage(jobs.clone());
            app.manage(JobProfile(profile.clone()));
            let opening_jobs = jobs.clone();
            let start: session::Start = Box::new(move |store, settings| {
                let outbox = os::runtime_dir().join(format!("handoff-{profile}"));
                let notify = starter.clone();
                let h = Handoff::open(store, settings, outbox, Clipboard::system(), Box::new(move || changed(&notify)))?;
                h.attach_jobs(opening_jobs.clone(), &store::profile_dir(&profile));
                Ok(h)
            });
            let session = Arc::new(Session::new(store::profile_dir(&args.profile), &args.profile, start)?);
            app.manage(session.clone());
            // This auxiliary panel must never move focus away from the field.
            if let Some(panel) = handle.get_webview_window("typing") {
                os::never_take_focus(&panel)?;
            }
            if let Err(e) = session.open_if_remembered(now_ms()) {
                eprintln!("keyhandoff: {e}");
            }

            // Programs that ask while locked wait for the user to open and unlock the window.
            let asking = handle.clone();
            let serving = session.clone();
            let serving_jobs = jobs.clone();
            let serve: os::ServeKeys = Arc::new(move |peer, stream| {
                if serving.current().is_none() {
                    if os::SUPPORTS_LOCKED_JOBS && serving_jobs.armed() && peer.unattended_origin().is_some() {
                        return pointer::serve_locked(&serving_jobs, &peer, stream);
                    }
                    if let Some(main) = asking.get_webview_window(MAIN) {
                        let _ = main.request_user_attention(Some(UserAttentionType::Informational));
                    }
                }
                match serving.wait_open(UNLOCK_WAIT) {
                    Some(handoff) => pointer::serve(&handoff, &peer, stream),
                    None => {
                        serving_jobs.record("Locked vault", "Access refused · unlock timed out", &[]);
                        pointer::refuse(stream, "KeyHandoff is locked. Unlock it and try again.")
                    }
                }
            });
            if let Err(e) = os::listen_for_keys(&args.profile, serve) {
                eprintln!("keyhandoff: programs can't ask for keys: {e}");
            }

            update::watch(handle.clone(), updates, session.clone(), changed);

            // Linux panels draw the window's own icon. Without this the window has
            // none and the panel scales up a small fallback, which looks blurry.
            // It's the first PNG in bundle.icon, the 256px one.
            if let (Some(main), Some(icon)) = (handle.get_webview_window(MAIN), app.default_window_icon()) {
                let _ = main.set_icon(icon.clone());
            }

            // On macOS the app links the `keyhandoff` command onto PATH itself.
            if let Some(link) = os::install_command() {
                eprintln!("keyhandoff: the keyhandoff command is at {}", link.display());
            }

            open_files(&handle, &args.files, false);
            let launches = handle.clone();
            os::listen_for_launches(&args.profile, move |files| open_files(&launches, &files, true))?;

            // Kept-for-a-while keys and old requests are deleted on schedule,
            // and the vault locks when you're away: idle, asleep or the
            // screen locked. A tick that comes late means the computer slept.
            let ticker = handle.clone();
            std::thread::spawn(move || {
                let (mut last, mut expiry) = (now_ms(), now_ms());
                loop {
                    std::thread::sleep(LOCK_CHECK);
                    let now = now_ms();
                    let slept = now.saturating_sub(last) > SLEPT.as_millis() as u64;
                    last = now;
                    let locked = if session.remembered() {
                        false
                    } else if slept || os::screen_locked() {
                        session.current().is_some() && session.lock().is_ok()
                    } else {
                        session.lock_if_idle(now)
                    };
                    if locked { jobs.record("KeyHandoff", "Vault locked automatically", &[]); }
                    if locked || now.saturating_sub(expiry) >= EXPIRY_CHECK.as_millis() as u64 {
                        expiry = now;
                        changed(&ticker);
                    }
                }
            });

            // Fallback: show the main window even if the screens never call `ready`.
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                if let Some(main) = handle.get_webview_window(MAIN) {
                    if !main.is_visible().unwrap_or(true) {
                        eprintln!("keyhandoff: screens did not report ready; showing main window anyway");
                        let _ = main.show();
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } if window.label() == "typing" => {
                api.prevent_close();
                window.app_handle().state::<Arc<typing::Typing>>().cancel(window.app_handle());
            }
            // Closing the window stops any Safe Copy and quits.
            WindowEvent::CloseRequested { .. } if window.label() == MAIN => {
                if let Some(h) = window.app_handle().try_state::<Arc<Session>>().and_then(|s| s.current()) {
                    h.close_safe();
                }
                window.app_handle().exit(0);
            }
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => open_files(window.app_handle(), paths, false),
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while starting KeyHandoff")
        // macOS hands files from Finder and the Dock to the running app.
        .run(|app, event| {
            if let Some(files) = os::launch_files(&event) {
                open_files(app, &files, true);
            }
        });
}
