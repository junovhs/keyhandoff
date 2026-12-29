//! A profile's files in the app data folder. The identity, the pending
//! one-time keys, the vault, the programs you allowed, your contacts, teams and team folders are sealed under the master key,
//! which only your passphrase or recovery code opens (`slots`).
//! `settings.json` holds no secret.
//!
//! Profiles let two identities share one computer for testing
//! (`--profile ben` or `KEYHANDOFF_PROFILE=ben`).

use std::fs;
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use keyhandoff_seal::{Identity, Keyring, Request};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::os::{self, MasterKey};
use crate::slots::{self, Slots};
use crate::tpm;
use crate::vault::{Keep, Vault};

const MAGIC: &[u8; 4] = b"HOFP";
const WAL_MAGIC: &[u8; 4] = b"HOFW";
const VERSION: u8 = 0;
const IDENTITY: &str = "identity.bin";
const PENDING: &str = "pending.bin";
const VAULT: &str = "vault.bin";
// Local-only recovery record for atomic receipt commits. Strictly excluded
// from BACKED_UP because it holds pending one-time private keys.
const RECEIPT_COMMIT: &str = "receipt-commit.bin";
const APPROVALS: &str = "approvals.bin";
// Device-local consent, deliberately excluded from BACKED_UP. The normal
// unlocked store seals it. No job key or alternate unlock method lives here.
const OVERNIGHT: &str = "overnight-v1.bin";
const TRIPWIRE: &str = "tripwire.bin";
const CONTACTS: &str = "contacts.bin";
const TEAMS: &str = "teams.bin";
const FOLDER_TEAMS: &str = "folder-teams.bin";
const SETTINGS: &str = "settings.json";

/// A backup file (ADR 0004): `HOFB`, version, entry count, then per entry a
/// name (u8 length) and its bytes (u32 LE length), then a nonce and the
/// SHA-256 of everything before it sealed under the master key. The entries
/// are the sealed files below, unchanged, plus `keyslots.bin` with only the
/// recovery-code slot and `settings.json` without Remember.
const BACKUP_MAGIC: &[u8; 4] = b"HOFB";
const BACKUP_AAD: &[u8] = b"handoff:backup:v0";
pub const BACKUP_EXTENSION: &str = "khbackup";
/// What a backup carries. `pending.bin` stays out: its one-time keys must
/// die with the computer they were made on, so a sealed file opened before
/// the backup stays unopenable after a restore (rule 5). The TPM slot and the
/// Remember copy are bound to this computer.
const BACKED_UP: &[&str] = &[IDENTITY, VAULT, APPROVALS, TRIPWIRE, CONTACTS, TEAMS, FOLDER_TEAMS];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Settings {
    /// Your display name, shown on your requests.
    pub name: String,
    /// The last keep-time chosen; the next default.
    #[serde(default)]
    pub keep: Keep,
    /// What protects the master key: `passphrase` once it has key slots;
    /// an OS backend for a profile from before them.
    #[serde(default)]
    pub protection: Option<String>,
    /// "Remember on this computer": the OS backend holding a copy of the
    /// master key, so the vault opens without the passphrase.
    #[serde(default)]
    pub remembered: Option<String>,
    /// Lock after this many minutes with nothing done in the window. Off by
    /// default: it locks when the computer sleeps or the screen locks.
    #[serde(default)]
    pub lock_after_minutes: Option<u32>,
    /// Nearby is on: other KeyHandoffs on the local network can find this one
    /// while it's unlocked. Off unless you turn it on.
    #[serde(default)]
    pub nearby: bool,
}

/// A command allowed to get one kept key when it runs in one folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub program: PathBuf,
    pub folder: Option<PathBuf>,
    pub key: [u8; 16],
    /// [`crate::os::Peer::binding`]: its arguments and the files they name.
    /// Approvals from before commands were bound have none and no longer count.
    #[serde(default)]
    pub command: Option<[u8; 32]>,
    /// Also when the command runs in the background (a systemd timer or
    /// service, cron, at, Task Scheduler, launchd). Set only from a person's
    /// own prompt, or by extending an approval such a prompt made; absent in
    /// older files, so their approvals still ask at every background run.
    #[serde(default)]
    pub background: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Overnight {
    // Older permissions never authorized direct delivery of keys with a
    // recognized server. Bind new consent to each exact saved host list.
    #[serde(default)]
    pub direct_hosts: std::collections::BTreeMap<String, Vec<String>>,
    pub task: String,
    pub fingerprint: String,
    pub binding: [u8; 32],
    pub program: PathBuf,
    pub folder: Option<PathBuf>,
    pub keys: Vec<([u8; 16], String)>,
}

/// What placeholders have caught: every run's stand-ins, so one found later
/// says where it came from; every attempt to send one somewhere else; and
/// the destinations refused from then on.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Tripwire {
    pub runs: Vec<RunRecord>,
    pub alerts: Vec<Alert>,
    pub blocked: Vec<String>,
}

/// One `keyhandoff run` with placeholders.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunRecord {
    pub started: u64,
    /// `python3 pay.py`.
    pub command: String,
    pub folder: Option<String>,
    /// Each key's name and the placeholder this run got for it.
    pub placeholders: Vec<(String, String)>,
}

/// A program tried to send a placeholder somewhere other than its key's servers.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Alert {
    pub at: u64,
    pub key: String,
    pub command: String,
    pub destination: String,
    /// When that run started, which with the command names it.
    pub run_started: u64,
    #[serde(default)]
    pub seen: bool,
}

/// A card lock that has already been spent, remembered until it expires so
/// re-importing the same or an older card can never resurrect it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpentLock {
    pub id: [u8; 16],
    pub expires_at: u64,
}

/// Someone whose card you opened: their computer and the locks you can still
/// seal a key to, each used once.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Contact {
    pub name: String,
    pub identity: [u8; 32],
    /// Requests from their card, as sent.
    pub locks: Vec<Vec<u8>>,
    /// Request IDs already spent from this contact's cards, kept until expiry.
    #[serde(default)]
    pub spent: Vec<SpentLock>,
    /// Request IDs whose spent state is uncertain (from a restored backup).
    #[serde(default)]
    pub uncertain: Vec<[u8; 16]>,
    /// True when restored from a backup with locks and no fresh card imported yet.
    #[serde(default)]
    pub restored_snapshot: bool,
}

/// A team: a name and the contacts in it, on this computer. Anyone can set up
/// the same team on theirs; keys shared with it carry its name.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Team {
    pub id: [u8; 16],
    pub name: String,
    /// Contacts' identities.
    pub members: Vec<[u8; 32]>,
}

/// A team kept in a folder its members already sync (`folder`). The keeper is
/// pinned when the team is made or joined: only states it signs count.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FolderTeam {
    pub id: [u8; 16],
    pub name: String,
    /// Where this computer reads and writes the team's files.
    pub folder: PathBuf,
    pub keeper: [u8; 32],
    pub keeper_name: String,
    pub role: Role,
}

/// Whether a keeper's local copy is trusted to publish new team versions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeeperAuthority {
    #[default]
    Active,
    RestoredQuarantined,
    DivergedQuarantined,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Role {
    /// You keep it: the memberships you added, the people you turned away,
    /// the last version written and the vault items shared with the team.
    Keeper {
        members: Vec<Vec<u8>>,
        declined: Vec<[u8; 32]>,
        version: u64,
        #[serde(default)]
        keys: Vec<[u8; 16]>,
        /// Team keys someone who left still holds, until you replace each one.
        #[serde(default)]
        to_replace: Vec<[u8; 16]>,
        #[serde(default)]
        authority: KeeperAuthority,
        /// True when a local removal has not yet been written to `team.handoff`.
        #[serde(default)]
        pending_publish: bool,
        /// Last version confirmed written to `team.handoff` (defaults to `version` for legacy files).
        #[serde(default)]
        published_version: Option<u64>,
    },
    /// You joined: your team lock, the last version you opened, who was on it,
    /// and each team key's name with the vault item that holds your copy.
    Member {
        lock: [u8; 32],
        version: u64,
        members: Vec<String>,
        #[serde(default)]
        keys: Vec<(String, [u8; 16])>,
    },
}

/// Outcome of [`Store::commit_receipt`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitError {
    /// Neither `vault.bin` nor `pending.bin` committed, and no recovery record
    /// remains on disk. Callers leave in-memory state unchanged so the handoff
    /// stays unopened and retryable.
    Aborted(String),
    /// The recovery record remains on disk (or could not be removed) and will
    /// replay forward. Callers MUST advance in-memory `vault`/`keyring` to the
    /// staged state while still returning `Err` (no acknowledgement).
    CommittedIncomplete(String),
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FaultOp {
    Write,
    Remove,
}

#[cfg(test)]
pub(crate) type FaultHook = std::sync::Arc<dyn Fn(FaultOp, &str) -> Option<String> + Send + Sync>;
pub struct Store {
    dir: PathBuf,
    profile: String,
    key: MasterKey,
    #[cfg(test)]
    fault: std::sync::Mutex<Option<FaultHook>>,
}

/// A profile name: 1-32 of `a-z 0-9 - _`.
pub fn valid_profile(name: &str) -> bool {
    !name.is_empty() && name.len() <= 32 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn profile_dir(profile: &str) -> PathBuf {
    // Keeps its pre-rename name so existing profiles stay where they are.
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("handoff").join(profile)
}

/// A profile before its master key is in hand: the passphrase (or recovery
/// code) opens it. A profile from before key slots carries its OS-held key
/// until a passphrase is set, then that OS copy is deleted.
pub struct Locked {
    dir: PathBuf,
    profile: String,
    settings: Settings,
    /// No slots yet: a new profile (`None`), or an older one and its OS backend.
    setup: Option<Option<(MasterKey, String)>>,
}

/// What `settings.protection` says once a profile has key slots.
pub const PASSPHRASE: &str = "passphrase";

impl Locked {
    pub(crate) fn open_in(dir: PathBuf, profile: &str) -> Result<Self, String> {
        os::private_dir(&dir).map_err(|e| e.to_string())?;
        let mut settings = read_settings(&dir).unwrap_or_default();
        if settings.name.is_empty() {
            settings.name = default_name(profile);
        }
        let setup = if Slots::exists(&dir) {
            None
        } else {
            match settings.protection.as_deref() {
                None => Some(None),
                Some(PASSPHRASE) => return Err("This profile's key slots file is missing, so its saved keys can't be opened.".into()),
                Some(old) => {
                    let (key, backend) = os::master_key(&dir, profile, Some(old))?;
                    Some(Some((key, backend.to_string())))
                }
            }
        };
        Ok(Self { dir, profile: profile.to_string(), settings, setup })
    }

    /// No passphrase yet: the first run, or the first since key slots.
    pub fn needs_setup(&self) -> bool {
        self.setup.is_some()
    }

    /// An older profile whose keys move behind the passphrase on setup.
    pub fn migrating(&self) -> bool {
        matches!(self.setup, Some(Some(_)))
    }

    /// Set the first passphrase. Returns the open store and the recovery
    /// code, shown once.
    pub fn set_up(&mut self, passphrase: &str) -> Result<(Store, Settings, Zeroizing<String>), String> {
        let legacy = self.setup.take().ok_or("This profile already has a passphrase.")?;
        let (key, old) = match legacy {
            Some((key, backend)) => (key, Some(backend)),
            None => (fresh_key(), None),
        };
        let code = match Slots::create(&self.dir, &key, passphrase) {
            Ok(code) => code,
            Err(e) => {
                self.setup = Some(old.map(|b| (MasterKey(key.0.clone()), b)));
                return Err(e);
            }
        };
        if let Some(backend) = old {
            // The slots are written; the copy any program could read goes.
            if let Err(e) = os::forget_master_key(&self.dir, &self.profile, &backend) {
                eprintln!("keyhandoff: the old copy of the master key could not be deleted: {e}");
            }
        }
        let (store, settings) = self.opened(key)?;
        Ok((store, settings, code))
    }

    /// You chose "Remember on this computer", so it can open without asking.
    pub fn remembered(&self) -> bool {
        self.setup.is_none() && self.settings.remembered.is_some()
    }

    /// Open with the OS-held copy, when you chose to remember.
    pub fn open_remembered(&self) -> Result<(Store, Settings), String> {
        let backend = self.settings.remembered.as_deref().ok_or("KeyHandoff isn't remembered on this computer.")?;
        let key = os::remembered_master_key(&self.dir, &self.profile, backend)?
            .ok_or("The remembered key is gone. Type your passphrase.")?;
        self.opened(key)
    }

    /// A TPM PIN is set up, so the lock screen asks for it first.
    pub fn has_pin(&self) -> bool {
        self.setup.is_none() && slots::has_pin(&self.dir)
    }

    pub fn unlock_pin(&self, t: &mut dyn tpm::Transport, pin: &str) -> Result<(Store, Settings), String> {
        let key = slots::unlock_pin(&self.dir, t, pin)?;
        self.opened(key)
    }

    pub fn unlock(&self, passphrase: &str) -> Result<(Store, Settings), String> {
        let key = Slots::load(&self.dir)?.unlock(passphrase)?;
        self.opened(key)
    }

    /// Open with the recovery code, setting a new passphrase.
    pub fn recover(&self, code: &str, passphrase: &str) -> Result<(Store, Settings), String> {
        let key = Slots::load(&self.dir)?.recover(&self.dir, code, passphrase)?;
        self.opened(key)
    }

    /// Fill this new, empty profile from a backup, opened with its recovery
    /// code, and set a new passphrase. The identity comes back, so contacts
    /// and teams know this computer; pending one-time keys don't (ADR 0004).
    /// Nothing is written unless the code opens it and every byte checks out.
    pub fn restore(&mut self, backup: &[u8], code: &str, passphrase: &str) -> Result<(Store, Settings), String> {
        if !matches!(self.setup, Some(None)) {
            return Err("A backup can only be restored into a new profile, before a passphrase is set.".into());
        }
        slots::checked(passphrase)?;
        let entries = parse_backup(backup)?;
        let slots_file = entries.iter().find(|(n, _)| n == slots::FILE).ok_or("This backup is damaged.")?;
        let (slots, key) = Slots::open_backup(&slots_file.1, code)?;
        let body = backup.len() - 12 - 32 - 16;
        let digest = ChaCha20Poly1305::new(Key::from_slice(&key.0[..]))
            .decrypt(Nonce::from_slice(&backup[body..body + 12]), Payload { msg: &backup[body + 12..], aad: BACKUP_AAD })
            .map_err(|_| "This backup was changed or is damaged.".to_string())?;
        if digest[..] != sha256(&backup[..body])[..] {
            return Err("This backup was changed or is damaged.".into());
        }
        let mut settings = match entries.iter().find(|(n, _)| n == SETTINGS) {
            Some((_, bytes)) => serde_json::from_slice(bytes).map_err(|_| "This backup's settings are damaged.".to_string())?,
            None => Settings::default(),
        };
        settings.remembered = None;
        if settings.name.is_empty() {
            settings.name = self.settings.name.clone();
        }
        let mut files: Vec<(String, Vec<u8>)> = entries
            .iter()
            .filter(|(n, _)| n != SETTINGS && n != slots::FILE)
            .map(|(n, b)| (n.clone(), b.clone()))
            .collect();
        // Stamp every restored keeper as quarantined in memory BEFORE writing
        // folder-teams.bin or keyslots.bin so there is zero unquarantined window.
        if let Some((_, ft_bytes)) = files.iter_mut().find(|(n, _)| n == FOLDER_TEAMS) {
            let plain = decrypt_file(&key, FOLDER_TEAMS, ft_bytes)?;
            let mut folder_teams: Vec<FolderTeam> =
                serde_json::from_slice(&plain).map_err(|_| "The team folders file is damaged.".to_string())?;
            for team in &mut folder_teams {
                if let Role::Keeper { authority, .. } = &mut team.role {
                    *authority = KeeperAuthority::RestoredQuarantined;
                }
            }
            let json = Zeroizing::new(serde_json::to_vec(&folder_teams).map_err(|e| e.to_string())?);
            *ft_bytes = encrypt_file(&key, FOLDER_TEAMS, &json)?;
        }
        // Stamp every restored contact with non-empty locks as uncertain in
        // memory BEFORE writing contacts.bin or keyslots.bin so a backup
        // without spent-lock history never appears fresh.
        if let Some((_, c_bytes)) = files.iter_mut().find(|(n, _)| n == CONTACTS) {
            let plain = decrypt_file(&key, CONTACTS, c_bytes)?;
            let mut contacts: Vec<Contact> =
                serde_json::from_slice(&plain).map_err(|_| "The contacts file is damaged.".to_string())?;
            for contact in &mut contacts {
                if !contact.locks.is_empty() {
                    contact.restored_snapshot = true;
                    for raw in &contact.locks {
                        if let Ok(req) = Request::parse(raw) {
                            let id = req.id();
                            if !contact.uncertain.contains(&id) {
                                contact.uncertain.push(id);
                            }
                        }
                    }
                }
            }
            let json = Zeroizing::new(serde_json::to_vec(&contacts).map_err(|e| e.to_string())?);
            *c_bytes = encrypt_file(&key, CONTACTS, &json)?;
        }
        // The slots go last: until they exist, the profile still reads as new.
        let written = files
            .iter()
            .try_for_each(|(name, bytes)| os::write_private(&self.dir.join(name), bytes).map_err(|e| e.to_string()))
            .and_then(|()| slots.save_restored(&self.dir, &key, passphrase));
        if let Err(e) = written {
            for (name, _) in &files {
                let _ = fs::remove_file(self.dir.join(name));
            }
            return Err(e);
        }
        self.settings = settings;
        self.setup = None;
        self.opened(key)
    }

    fn opened(&self, key: MasterKey) -> Result<(Store, Settings), String> {
        let mut settings = self.settings.clone();
        settings.protection = Some(PASSPHRASE.to_string());
        let store = Store {
            dir: self.dir.clone(),
            profile: self.profile.clone(),
            key,
            #[cfg(test)]
            fault: std::sync::Mutex::new(None),
        };
        store.save_settings(&settings)?;
        Ok((store, settings))
    }
}

fn fresh_key() -> MasterKey {
    let mut key = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(&mut key[..]);
    MasterKey(key)
}

impl Store {
    #[cfg(test)]
    pub fn in_dir(dir: &Path, key: MasterKey) -> Self {
        Self { dir: dir.to_path_buf(), profile: "test".into(), key, fault: std::sync::Mutex::new(None) }
    }

    #[cfg(test)]
    pub(crate) fn set_fault(&self, hook: FaultHook) {
        *self.fault.lock().unwrap_or_else(|p| p.into_inner()) = Some(hook);
    }

    #[cfg(test)]
    pub(crate) fn clear_fault(&self) {
        *self.fault.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// Turn "Remember on this computer" on (keep a copy of the master key
    /// with the OS) or off (delete it). `prefer` picks the backend in tests.
    pub fn remember(&self, settings: &mut Settings, on: bool, prefer: Option<&str>) -> Result<(), String> {
        if on {
            let backend = os::remember_master_key(&self.dir, &self.profile, &self.key, prefer)?;
            settings.remembered = Some(backend.to_string());
        } else if let Some(backend) = settings.remembered.take() {
            if let Err(e) = os::forget_master_key(&self.dir, &self.profile, &backend) {
                settings.remembered = Some(backend);
                return Err(format!("The remembered key couldn't be deleted: {e}"));
            }
        }
        self.save_settings(settings)
    }

    /// Seal the master key in the TPM behind `pin` (replacing any earlier PIN).
    pub fn add_pin(&self, t: &mut dyn tpm::Transport, pin: &str) -> Result<(), String> {
        slots::add_pin(&self.dir, t, &self.key, pin)
    }

    pub fn remove_pin(&self) -> Result<(), String> {
        slots::remove_pin(&self.dir)
    }

    pub fn has_pin(&self) -> bool {
        slots::has_pin(&self.dir)
    }

    /// A backup of this profile (ADR 0004). It opens only with the recovery
    /// code, which can't be guessed, so it can be kept anywhere.
    pub fn backup(&self) -> Result<Vec<u8>, String> {
        self.recover_receipt_commit()?;
        let mut entries: Vec<(&str, Vec<u8>)> = vec![(slots::FILE, Slots::recovery_only(&self.dir)?)];
        for name in BACKED_UP {
            match fs::read(self.dir.join(name)) {
                Ok(bytes) => entries.push((name, bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{name} can't be read: {e}")),
            }
        }
        let mut settings = read_settings(&self.dir).unwrap_or_default();
        settings.remembered = None;
        entries.push((SETTINGS, serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?));

        let mut out = Vec::new();
        out.extend_from_slice(BACKUP_MAGIC);
        out.push(VERSION);
        out.push(entries.len() as u8);
        for (name, bytes) in &entries {
            out.push(name.len() as u8);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut nonce);
        let digest = sha256(&out);
        let tag = self
            .cipher()
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: &digest, aad: BACKUP_AAD })
            .map_err(|_| "Could not protect the backup.".to_string())?;
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&tag);
        Ok(out)
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
        os::write_private(&self.dir.join(SETTINGS), &json).map_err(|e| e.to_string())
    }

    /// This computer's identity, created on first use.
    pub fn identity(&self) -> Result<Identity, String> {
        if let Some(bytes) = self.read(IDENTITY)? {
            let arr: [u8; 32] = bytes[..].try_into().map_err(|_| "The identity file is damaged.".to_string())?;
            return Ok(Identity::from_bytes(&Zeroizing::new(arr)));
        }
        let identity = Identity::generate();
        self.write(IDENTITY, &identity.to_bytes()[..])?;
        Ok(identity)
    }

    /// Replay an unfinished receipt commit forward, if one exists on disk.
    /// Idempotent: validates both staged payloads before writing `vault.bin`,
    /// then `pending.bin`, and finally removes `receipt-commit.bin`.
    pub fn recover_receipt_commit(&self) -> Result<(), String> {
        let Some(wal) = self.read(RECEIPT_COMMIT)? else { return Ok(()) };
        let (vault_bytes, keyring_bytes) = decode_receipt_wal(&wal)?;
        Vault::from_bytes(&vault_bytes)?;
        Keyring::from_bytes(&keyring_bytes).map_err(|_| "The pending requests file is damaged.".to_string())?;
        self.write(VAULT, &vault_bytes)?;
        self.write(PENDING, &keyring_bytes)?;
        self.remove(RECEIPT_COMMIT)?;
        Ok(())
    }

    /// Commit staged `vault.bin` and `pending.bin` bytes as one recoverable
    /// operation using the local-only encrypted WAL `receipt-commit.bin`.
    pub fn commit_receipt(&self, vault_bytes: &[u8], keyring_bytes: &[u8]) -> Result<(), CommitError> {
        self.recover_receipt_commit().map_err(CommitError::Aborted)?;
        let wal = encode_receipt_wal(vault_bytes, keyring_bytes).map_err(CommitError::Aborted)?;
        // Phase 1: commit point. If this fails, nothing on disk changed.
        self.write(RECEIPT_COMMIT, &wal).map_err(CommitError::Aborted)?;
        // Phase 2: write vault. On failure, attempt to roll back the WAL.
        if let Err(e) = self.write(VAULT, vault_bytes) {
            return match self.remove(RECEIPT_COMMIT) {
                Ok(()) => Err(CommitError::Aborted(e)),
                Err(rm_err) => Err(CommitError::CommittedIncomplete(format!(
                    "{e} (and receipt recovery record could not be removed: {rm_err})"
                ))),
            };
        }
        // Phase 3: consume the opening key in pending.bin. Keep the WAL on
        // disk so recovery replays forward rather than rolling back vault.bin.
        if let Err(e) = self.write(PENDING, keyring_bytes) {
            return Err(CommitError::CommittedIncomplete(e));
        }
        // Phase 4: remove the WAL once both target files are durable.
        if let Err(e) = self.remove(RECEIPT_COMMIT) {
            return Err(CommitError::CommittedIncomplete(e));
        }
        Ok(())
    }

    pub fn keyring(&self) -> Result<Keyring, String> {
        self.recover_receipt_commit()?;
        match self.read(PENDING)? {
            Some(bytes) => Keyring::from_bytes(&bytes).map_err(|_| "The pending requests file is damaged.".to_string()),
            None => Ok(Keyring::new()),
        }
    }

    pub fn save_keyring(&self, keyring: &Keyring) -> Result<(), String> {
        self.recover_receipt_commit()?;
        self.write(PENDING, &keyring.to_bytes())
    }

    pub fn vault(&self) -> Result<Vault, String> {
        self.recover_receipt_commit()?;
        match self.read(VAULT)? {
            Some(bytes) => Vault::from_bytes(&bytes),
            None => Ok(Vault::new()),
        }
    }

    pub fn save_vault(&self, vault: &Vault) -> Result<(), String> {
        self.recover_receipt_commit()?;
        self.write(VAULT, &vault.to_bytes())
    }

    pub(crate) fn overnight(&self) -> Result<Vec<Overnight>, String> {
        match self.read(OVERNIGHT)? {
            Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| "Could not verify locked job permissions.".into()),
            None => Ok(vec![]),
        }
    }

    pub(crate) fn save_overnight(&self, permissions: &[Overnight]) -> Result<(), String> {
        let json = serde_json::to_vec(permissions).map_err(|e| e.to_string())?;
        self.write(OVERNIGHT, &json)
    }

    pub fn approvals(&self) -> Result<Vec<Approval>, String> {
        match self.read(APPROVALS)? {
            Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| "The allowed programs file is damaged.".to_string()),
            None => Ok(Vec::new()),
        }
    }

    pub fn tripwire(&self) -> Result<Tripwire, String> {
        match self.read(TRIPWIRE)? {
            Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| "The tripwire file is damaged.".to_string()),
            None => Ok(Tripwire::default()),
        }
    }

    pub fn save_tripwire(&self, tripwire: &Tripwire) -> Result<(), String> {
        let json = serde_json::to_vec(tripwire).map_err(|e| e.to_string())?;
        self.write(TRIPWIRE, &json)
    }

    pub fn save_approvals(&self, approvals: &[Approval]) -> Result<(), String> {
        let json = serde_json::to_vec(approvals).map_err(|e| e.to_string())?;
        self.write(APPROVALS, &json)
    }

    pub fn contacts(&self) -> Result<Vec<Contact>, String> {
        match self.read(CONTACTS)? {
            Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| "The contacts file is damaged.".to_string()),
            None => Ok(Vec::new()),
        }
    }

    pub fn save_contacts(&self, contacts: &[Contact]) -> Result<(), String> {
        let json = serde_json::to_vec(contacts).map_err(|e| e.to_string())?;
        self.write(CONTACTS, &json)
    }

    pub fn teams(&self) -> Result<Vec<Team>, String> {
        match self.read(TEAMS)? {
            Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| "The teams file is damaged.".to_string()),
            None => Ok(Vec::new()),
        }
    }

    pub fn save_teams(&self, teams: &[Team]) -> Result<(), String> {
        let json = serde_json::to_vec(teams).map_err(|e| e.to_string())?;
        self.write(TEAMS, &json)
    }

    pub fn folder_teams(&self) -> Result<Vec<FolderTeam>, String> {
        match self.read(FOLDER_TEAMS)? {
            Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| "The team folders file is damaged.".to_string()),
            None => Ok(Vec::new()),
        }
    }

    pub fn save_folder_teams(&self, teams: &[FolderTeam]) -> Result<(), String> {
        let json = Zeroizing::new(serde_json::to_vec(teams).map_err(|e| e.to_string())?);
        self.write(FOLDER_TEAMS, &json)
    }

    fn cipher(&self) -> ChaCha20Poly1305 {
        ChaCha20Poly1305::new(Key::from_slice(&self.key.0[..]))
    }

    fn write(&self, name: &str, plain: &[u8]) -> Result<(), String> {
        #[cfg(test)]
        {
            let hook = self.fault.lock().unwrap_or_else(|p| p.into_inner()).clone();
            if let Some(hook) = hook {
                if let Some(err) = hook(FaultOp::Write, name) {
                    return Err(err);
                }
            }
        }
        let out = encrypt_file(&self.key, name, plain)?;
        os::write_private(&self.dir.join(name), &out).map_err(|e| e.to_string())
    }

    fn remove(&self, name: &str) -> Result<(), String> {
        #[cfg(test)]
        {
            let hook = self.fault.lock().unwrap_or_else(|p| p.into_inner()).clone();
            if let Some(hook) = hook {
                if let Some(err) = hook(FaultOp::Remove, name) {
                    return Err(err);
                }
            }
        }
        match fs::remove_file(self.dir.join(name)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    fn read(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        let bytes = match fs::read(self.dir.join(name)) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        decrypt_file(&self.key, name, &bytes).map(Some)
    }
}

fn encrypt_file(key: &MasterKey, name: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    let aad = aad(name);
    let sealed = ChaCha20Poly1305::new(Key::from_slice(&key.0[..]))
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: &aad })
        .map_err(|_| "Could not protect a file.".to_string())?;
    let mut out = Vec::with_capacity(MAGIC.len() + 1 + nonce.len() + sealed.len());
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    Ok(out)
}

fn decrypt_file(key: &MasterKey, name: &str, bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    let damaged = || format!("{name} is damaged or was protected by a different sign-in.");
    if bytes.len() < 17 || &bytes[..4] != MAGIC || bytes[4] != VERSION {
        return Err(damaged());
    }
    let aad = aad(name);
    let plain = ChaCha20Poly1305::new(Key::from_slice(&key.0[..]))
        .decrypt(Nonce::from_slice(&bytes[5..17]), Payload { msg: &bytes[17..], aad: &aad })
        .map_err(|_| damaged())?;
    Ok(Zeroizing::new(plain))
}

fn encode_receipt_wal(vault: &[u8], keyring: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    let vault_len = u32::try_from(vault.len()).map_err(|_| "The receipt recovery record is too large.".to_string())?;
    let keyring_len = u32::try_from(keyring.len()).map_err(|_| "The receipt recovery record is too large.".to_string())?;
    let total = WAL_MAGIC
        .len()
        .checked_add(1 + 4)
        .and_then(|n| n.checked_add(vault.len()))
        .and_then(|n| n.checked_add(4))
        .and_then(|n| n.checked_add(keyring.len()))
        .ok_or_else(|| "The receipt recovery record is too large.".to_string())?;
    let mut out = Zeroizing::new(Vec::with_capacity(total));
    out.extend_from_slice(WAL_MAGIC);
    out.push(VERSION);
    out.extend_from_slice(&vault_len.to_le_bytes());
    out.extend_from_slice(vault);
    out.extend_from_slice(&keyring_len.to_le_bytes());
    out.extend_from_slice(keyring);
    Ok(out)
}

fn decode_receipt_wal(bytes: &[u8]) -> Result<(Zeroizing<Vec<u8>>, Zeroizing<Vec<u8>>), String> {
    let damaged = || "The receipt recovery record is damaged.".to_string();
    if bytes.len() < WAL_MAGIC.len() + 1 + 4 + 4 || &bytes[..4] != WAL_MAGIC || bytes[4] != VERSION {
        return Err(damaged());
    }
    let mut at = WAL_MAGIC.len() + 1;
    let vault_len = u32::from_le_bytes(bytes.get(at..at + 4).ok_or_else(damaged)?.try_into().unwrap()) as usize;
    at += 4;
    let vault_end = at.checked_add(vault_len).ok_or_else(damaged)?;
    let vault = bytes.get(at..vault_end).ok_or_else(damaged)?;
    at = vault_end;
    let keyring_len = u32::from_le_bytes(bytes.get(at..at + 4).ok_or_else(damaged)?.try_into().unwrap()) as usize;
    at += 4;
    let keyring_end = at.checked_add(keyring_len).ok_or_else(damaged)?;
    let keyring = bytes.get(at..keyring_end).ok_or_else(damaged)?;
    if keyring_end != bytes.len() {
        return Err(damaged());
    }
    Ok((Zeroizing::new(vault.to_vec()), Zeroizing::new(keyring.to_vec())))
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

/// A backup's entries, by name. Only names a backup may carry are accepted,
/// each once, so a crafted file can't write anywhere else.
fn parse_backup(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let damaged = || "This isn't a KeyHandoff backup, or it's damaged.".to_string();
    if bytes.len() < 6 + 12 + 32 + 16 || &bytes[..4] != BACKUP_MAGIC || bytes[4] != VERSION {
        return Err(damaged());
    }
    let end = bytes.len() - 12 - 32 - 16;
    let count = bytes[5] as usize;
    let mut at = 6;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(count);
    for _ in 0..count {
        let n = *bytes.get(at).ok_or_else(damaged)? as usize;
        let name = std::str::from_utf8(bytes.get(at + 1..at + 1 + n).ok_or_else(damaged)?).map_err(|_| damaged())?;
        at += 1 + n;
        let len = u32::from_le_bytes(bytes.get(at..at + 4).ok_or_else(damaged)?.try_into().unwrap()) as usize;
        at += 4;
        let body = bytes.get(at..at.checked_add(len).ok_or_else(damaged)?).ok_or_else(damaged)?;
        at += len;
        let allowed = name == slots::FILE || name == SETTINGS || BACKED_UP.contains(&name);
        if !allowed || entries.iter().any(|(e, _)| e == name) || at > end {
            return Err(damaged());
        }
        entries.push((name.to_string(), body.to_vec()));
    }
    if at != end {
        return Err(damaged());
    }
    Ok(entries)
}

fn aad(name: &str) -> Vec<u8> {
    [b"handoff:file:v0:".as_slice(), name.as_bytes()].concat()
}

fn read_settings(dir: &Path) -> Option<Settings> {
    serde_json::from_slice(&fs::read(dir.join(SETTINGS)).ok()?).ok()
}

/// "ben" becomes "Ben"; the default profile uses the login name.
fn default_name(profile: &str) -> String {
    let base = if profile == "default" { os::user_name().unwrap_or_else(|| "Me".into()) } else { profile.to_string() };
    let mut chars = base.chars();
    let name: String = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
    name.chars().filter(|c| !c.is_control()).take(32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use keyhandoff_seal::Secret;

    fn temp_dir(tag: &str) -> PathBuf {
        let mut n = [0u8; 8];
        OsRng.fill_bytes(&mut n);
        let dir = std::env::temp_dir().join(format!("handoff-test-{tag}-{}", u64::from_le_bytes(n)));
        os::private_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn a_backup_restores_with_the_recovery_code_and_brings_no_guessable_slot_or_one_time_key() {
        const PASS: &str = "correct horse battery staple";
        const NEW: &str = "a new passphrase for the restored computer";
        let (old_dir, new_dir) = (temp_dir("backup-from"), temp_dir("backup-to"));
        let (store, _, code) = Locked::open_in(old_dir.clone(), "t").unwrap().set_up(PASS).unwrap();
        let identity = store.identity().unwrap();
        let mut vault = store.vault().unwrap();
        let kept = vault.add("Dialpad", None, None, &Secret::new(b"sk-synthetic-backup".to_vec()), Keep::Forever, 1);
        store.save_vault(&vault).unwrap();
        // A lock this computer handed out, with a key already sealed to it.
        let (request, pending) = keyhandoff_seal::create_request(&identity, "Ann", 1, 3600).unwrap();
        let mut keyring = store.keyring().unwrap();
        keyring.insert(pending);
        store.save_keyring(&keyring).unwrap();
        let payload = keyhandoff_seal::Payload { label: "Stripe".into(), note: String::new(), secret: Secret::new(b"sk-synthetic-sealed".to_vec()) };
        let sealed = keyhandoff_seal::seal(&Identity::generate(), &request, &payload, 2).unwrap();
        let scope = Overnight {
            direct_hosts: Default::default(),
            task: "Synthetic recurring job".into(), fingerprint: "synthetic".into(),
            binding: [42;32], program: "powershell.exe".into(), folder: Some(old_dir.clone()),
            keys: vec![(kept, "Dialpad".into())],
        };
        store.save_overnight(&[scope]).unwrap();
        assert_eq!(store.overnight().unwrap().len(), 1);
        let bytes = fs::read(old_dir.join(OVERNIGHT)).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("Synthetic recurring job"));
        let backup = store.backup().unwrap();

        let entries = parse_backup(&backup).unwrap();
        let slots_entry = &entries.iter().find(|(n, _)| n == slots::FILE).unwrap().1;
        assert!(Slots::only_recovery(slots_entry), "no passphrase slot to guess");
        assert!(entries.iter().all(|(n, _)| n != PENDING && n != slots::TPM_FILE), "no one-time keys, no TPM slot");
        assert!(!backup.windows(19).any(|w| w == b"sk-synthetic-backup"), "keys stay sealed");

        // Refused, and nothing written: a wrong code, a changed byte, a short passphrase.
        let wrong = "0000-0000-0000-0000-0000-0000-0000-0000";
        assert!(Locked::open_in(new_dir.clone(), "t").unwrap().restore(&backup, wrong, NEW).is_err());
        let mut changed = backup.clone();
        let mid = changed.len() / 2;
        changed[mid] ^= 1;
        assert!(Locked::open_in(new_dir.clone(), "t").unwrap().restore(&changed, &code, NEW).is_err());
        assert!(Locked::open_in(new_dir.clone(), "t").unwrap().restore(&backup, &code, "short").is_err());
        assert_eq!(fs::read_dir(&new_dir).unwrap().count(), 0, "a refused restore writes nothing");

        let (restored, _) = Locked::open_in(new_dir.clone(), "t").unwrap().restore(&backup, &code, NEW).unwrap();
        assert!(restored.overnight().unwrap().is_empty(), "locked access must not travel with a backup");
        assert_eq!(restored.identity().unwrap().public(), identity.public(), "same computer to contacts and teams");
        assert_eq!(restored.vault().unwrap().secret(kept).unwrap().expose(), b"sk-synthetic-backup");
        assert!(restored.keyring().unwrap().open(&sealed, 3).is_err(), "a key sealed to an old lock doesn't open");
        assert!(Locked::open_in(new_dir.clone(), "t").unwrap().unlock(NEW).is_ok());
        assert!(Locked::open_in(new_dir.clone(), "t").unwrap().unlock(PASS).is_err(), "the old passphrase doesn't travel");
        assert!(Locked::open_in(old_dir.clone(), "t").unwrap().restore(&backup, &code, NEW).is_err(), "only into a new profile");
        fs::remove_dir_all(old_dir).unwrap();
        fs::remove_dir_all(new_dir).unwrap();
    }

    #[test]
    fn protected_files_hold_no_plaintext_and_need_the_key() {
        let dir = temp_dir("store");
        let store = Store::in_dir(&dir, MasterKey::for_tests());
        let identity = store.identity().unwrap();
        assert_eq!(store.identity().unwrap().public(), identity.public(), "identity persists");

        let mut vault = store.vault().unwrap();
        vault.add("Dialpad", None, None, &Secret::new(b"sk-synthetic-store".to_vec()), Keep::Forever, 1);
        store.save_vault(&vault).unwrap();
        for name in [IDENTITY, VAULT] {
            let raw = fs::read(dir.join(name)).unwrap();
            assert!(!raw.windows(7).any(|w| w == b"Dialpad"), "{name} leaks metadata");
            assert!(!raw.windows(18).any(|w| w == b"sk-synthetic-store"));
        }
        assert!(!fs::read(dir.join(IDENTITY)).unwrap().windows(32).any(|w| w == &identity.to_bytes()[..]));

        let other = Store::in_dir(&dir, MasterKey::for_tests());
        assert!(other.vault().is_err(), "a different master key cannot open the vault");

        // A file renamed onto another slot does not open (name is bound).
        fs::copy(dir.join(VAULT), dir.join(PENDING)).unwrap();
        assert!(store.keyring().is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Every byte in the profile folder, to look for a key in.
    fn folder_bytes(dir: &Path) -> Vec<u8> {
        fs::read_dir(dir).unwrap().flat_map(|e| fs::read(e.unwrap().path()).unwrap()).collect()
    }

    // Starts from a key the OS held (a 0600 file on Linux, DPAPI on
    // Windows), the kind of profile that migrates.
    #[test]
    fn only_the_passphrase_or_recovery_code_opens_the_vault() {
        let dir = temp_dir("slots");
        let secret = b"sk-synthetic-slots";
        let has = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);

        // A profile from before key slots: its key in a 0600 file any program
        // running as you could read.
        let (old, backend) = os::master_key(&dir, "t", os::OLD_KEY_BACKEND).unwrap();
        let key = old.0.clone();
        let store = Store {
            dir: dir.clone(),
            profile: "t".into(),
            key: old,
            #[cfg(test)]
            fault: std::sync::Mutex::new(None),
        };
        let mut vault = store.vault().unwrap();
        vault.add("Dialpad", None, None, &Secret::new(secret.to_vec()), Keep::Forever, 1);
        store.save_vault(&vault).unwrap();
        store.save_settings(&Settings { protection: Some(backend.into()), ..Settings::default() }).unwrap();
        drop(store);

        let mut locked = Locked::open_in(dir.clone(), "t").unwrap();
        assert!(locked.migrating());
        assert!(locked.set_up("too short").is_err(), "a short passphrase is refused");
        let (store, _, code) = locked.set_up("correct horse battery staple").unwrap();
        assert_eq!(store.vault().unwrap().items().len(), 1, "the vault moved with its key");
        drop(store);

        // With nothing open, the folder holds neither the master key nor the secret.
        let bytes = folder_bytes(&dir);
        assert!(!has(&bytes, &key[..]), "master key readable without the passphrase");
        assert!(!has(&bytes, secret));

        let locked = Locked::open_in(dir.clone(), "t").unwrap();
        assert!(!locked.needs_setup());
        assert!(locked.unlock("wrong horse battery staple").is_err());
        assert!(locked.recover("0000-0000-0000-0000-0000-0000-0000-0000", "a new passphrase here").is_err());
        assert_eq!(locked.unlock(" correct horse battery staple ").unwrap().0.vault().unwrap().items().len(), 1);

        // The recovery code gets back in and sets a new passphrase.
        let (store, settings) = locked.recover(&code, "a new passphrase here").unwrap();
        assert_eq!(store.vault().unwrap().items().len(), 1);
        assert_eq!(settings.protection.as_deref(), Some(PASSPHRASE));
        assert!(locked.unlock("correct horse battery staple").is_err(), "the old passphrase stops working");
        assert!(locked.unlock("a new passphrase here").is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn remembering_opens_without_the_passphrase_until_turned_off() {
        let dir = temp_dir("remember");
        let has = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
        let (store, mut settings, _) = Locked::open_in(dir.clone(), "t").unwrap().set_up("correct horse battery staple").unwrap();
        let key = store.key.0.clone();
        let mut vault = store.vault().unwrap();
        vault.add("Dialpad", None, None, &Secret::new(b"sk-synthetic-remember".to_vec()), Keep::Forever, 1);
        store.save_vault(&vault).unwrap();

        store.remember(&mut settings, true, Some("file")).unwrap();
        let locked = Locked::open_in(dir.clone(), "t").unwrap();
        assert!(locked.remembered());
        assert_eq!(locked.open_remembered().unwrap().0.vault().unwrap().items().len(), 1, "opens with no passphrase");

        store.remember(&mut settings, false, Some("file")).unwrap();
        let locked = Locked::open_in(dir.clone(), "t").unwrap();
        assert!(!locked.remembered());
        assert!(locked.open_remembered().is_err());
        assert!(!has(&folder_bytes(&dir), &key[..]), "turning it off leaves no copy of the master key");
        assert!(locked.unlock("correct horse battery staple").is_ok(), "the passphrase still works");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_tpm_pin_opens_the_vault_on_this_tpm_only() {
        let Some(tpm) = tpm::sim::Swtpm::start() else {
            eprintln!("swtpm isn't installed; skipping");
            return;
        };
        let dir = temp_dir("pin");
        let (store, _, _) = Locked::open_in(dir.clone(), "t").unwrap().set_up("correct horse battery staple").unwrap();
        let key = store.key.0.clone();
        assert!(store.add_pin(&mut tpm.connect(), "12").is_err(), "too short");
        store.add_pin(&mut tpm.connect(), "2468").unwrap();
        drop(store);
        assert!(!folder_bytes(&dir).windows(32).any(|w| w == &key[..]));

        let locked = Locked::open_in(dir.clone(), "t").unwrap();
        assert!(locked.has_pin());
        assert!(locked.unlock_pin(&mut tpm.connect(), "1357").err().unwrap().contains("isn't right"));
        let (store, _) = locked.unlock_pin(&mut tpm.connect(), "2468").unwrap();
        assert_eq!(&store.key.0[..], &key[..]);
        let other = tpm::sim::Swtpm::start().unwrap();
        assert!(locked.unlock_pin(&mut other.connect(), "2468").is_err(), "another TPM can't open it");

        store.remove_pin().unwrap();
        assert!(!Locked::open_in(dir.clone(), "t").unwrap().has_pin());
        fs::remove_dir_all(dir).unwrap();
    }

    /// A profile whose key the Secret Service held moves behind the
    /// passphrase and leaves no keyring entry. Needs a Secret Service.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn keyring_held_key_moves_and_is_deleted() {
        let dir = temp_dir("keyring");
        let profile = format!("test-{}", dir.file_name().unwrap().to_string_lossy().rsplit('-').next().unwrap());
        let (key, backend) = os::master_key(&dir, &profile, None).unwrap();
        assert_eq!(backend, "secret-service");
        Store { dir: dir.clone(), profile: profile.clone(), key }
            .save_settings(&Settings { protection: Some(backend.into()), ..Settings::default() })
            .unwrap();
        let mut locked = Locked::open_in(dir.clone(), &profile).unwrap();
        assert!(locked.migrating());
        locked.set_up("correct horse battery staple").unwrap();
        let entry = keyring::Entry::new("Handoff", &profile).unwrap();
        assert!(matches!(entry.get_secret(), Err(keyring::Error::NoEntry)), "the keyring still holds the master key");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn profile_names_and_default_display_names() {
        assert!(valid_profile("ben") && valid_profile("a-1_b"));
        assert!(!valid_profile("") && !valid_profile("../x") && !valid_profile("Ben"));
        assert_eq!(default_name("ben"), "Ben");
    }
}
