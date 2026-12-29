// The only bridge to the Rust core. These calls carry names, states
// and ids; no key ever crosses into TypeScript.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Keep = "once" | "days30" | "keep";
export type SafeState = "off" | "listening" | "timeout" | "failed" | "caught" | "sealed";

export interface KeyView {
  id: string;
  label: string;
  /** Who sent it; null when you added it yourself. */
  from: string | null;
  added_at: number;
  expires_at: number | null;
  keep: Keep;
  /** The team it was shared with, if any (legacy/display metadata). */
  team: string | null;
  /** Display names of teams this key is explicitly bound to. */
  teams: string[];
  /** Non-null when this is an older name-only key that must be resolved before matching Welcome sends. */
  legacy_team: string | null;
  /** The servers it's for: under `keyhandoff run` a program gets a stand-in that becomes the key only there. */
  hosts: string[];
}

export interface SafeView {
  state: SafeState;
  /** Who a sealed key is for; null while catching a key of your own. */
  for_name: string | null;
  /** It's for a team: every member gets their own copy. */
  for_team: boolean;
  /** Unix ms when listening stops. */
  ends_at: number;
  file_name: string | null;
  message: string | null;
  /** Known clipboard apps that were running when Safe Copy armed. */
  apps: string[];
  /** Something read the clipboard bait while Safe Copy listened. */
  read: boolean;
  /** Safe Copy watches for clipboard reads on this system (Linux today). */
  bait: boolean;
  /** The key a new value is being caught for, when replacing one. */
  replacing: string | null;
  /** Sealed for someone whose computer is nearby: it can go straight there. */
  nearby: boolean;
}

/** A program asking for kept keys, waiting for Allow. */
export interface ProgramView {
  repeats_blocked: boolean;
  id: number;
  /** What started it when no person did ("a systemd user service or timer"). */
  unattended: string | null;
  /** A background request whose keys you already allowed for this exact command and folder. */
  extends: boolean;
  session: string | null;
  miss: "no_match" | "unverified_session" | "different_session" | "different_folder" |
    "different_command" | "different_key" | "expired" | "revoked" | "background" | "mixed" | null;
  show_session_tip: boolean;
  session_image: string | null;
  /** `python3`, `node.exe`. */
  name: string;
  path: string;
  /** `python3 report.py`; null when the system won't say. */
  command: string | null;
  /** Where it runs; null when the system won't say. */
  folder: string | null;
  keys: string[];
  /** The AI coding agent that started it ("Claude Code"); null when none was found. */
  agent: string | null;
}

/**
 * `30min`: offered instead of Always when an AI agent started the program.
 * `always-background`: Always, and also when this exact command runs in the
 * background (a timer, cron, a service).
 */
export type Answer = "session" | "always" | "always-background" | "30min" | "once" | "deny";

/** Someone whose card you opened. */
export interface ContactView {
  id: string;
  name: string;
  /** Their computer's fingerprint, to check with them. */
  computer: string;
  /** Keys you can still send with the card you have. */
  sends_left: number;
  /** True when the card came from a restored backup and spent state is uncertain. */
  uncertain: boolean;
  /** Their computer is on this network with Nearby on. */
  nearby: boolean;
}

export interface WelcomeKeyView {
  id: string;
  label: string;
}

export interface LegacyConflictView {
  id: string;
  label: string;
  legacy_team: string;
}

export interface WelcomePreview {
  team_id: string;
  team_name: string;
  recipient_id: string;
  recipient_name: string;
  recipient_computer: string;
  sends_left: number;
  keys: WelcomeKeyView[];
  blocked_legacy: LegacyConflictView[];
}

/** A team on this computer: a name and some of your contacts. */
export interface TeamView {
  id: string;
  name: string;
  members: ContactView[];
  /** Keys you hold that are explicitly bound to this team. */
  keys: number;
  /** Older name-only keys matching this team's name that freeze Welcome until resolved. */
  legacy_conflicts: number;
}

/** Adding someone nearby. */
export interface PairingView {
  /** When it stops by itself, in Unix milliseconds. */
  ends_at: number;
  /** People nearby who are adding people too; id is their computer. */
  people: ContactView[];
  /** The person you're swapping cards with. */
  with: string | null;
  /** The code to compare with theirs, once both cards are here. */
  code: string | null;
}

/** A member offered for explicit opt-in during keeper reconciliation. */
export interface ReconcileCandidate {
  id: string;
  name: string;
  computer: string;
  /** True when no verified membership file matches their team lock. */
  missing_membership: boolean;
}

/** A team kept in a folder the team already syncs. */
export interface FolderTeamView {
  id: string;
  name: string;
  folder: string;
  keeper: string;
  /** You keep it: you add people and write its keys. */
  keeping: boolean;
  /** Who is on it, as of the last version. */
  members: string[];
  /** For the keeper: people who asked to join and wait for Add. */
  asking: ContactView[];
  /** For a joiner: asked, and the keeper hasn't added you yet. */
  waiting: boolean;
  /** For the keeper: people on the team, to remove. */
  people: ContactView[];
  /** For the keeper: team keys someone who left still has, to replace with the provider. */
  to_replace: string[];
  /** Keeper publishing state: "active", "restored_quarantined", or "diverged_quarantined". */
  authority: "active" | "restored_quarantined" | "diverged_quarantined";
  /** Diagnostic folder state when quarantined. */
  quarantine_status: string | null;
  /** Human-readable explanation when quarantined or awaiting offline publish. */
  quarantine_message: string | null;
  /** Whether explicit opt-in reconciliation is allowed for the observed folder state. */
  can_reconcile: boolean;
  /** True when disk version equals backup version and needs explicit confirmation. */
  requires_equal_version_confirm: boolean;
  /** Observed version of team.handoff (passed back to prevent TOCTOU races). */
  observed_version: number | null;
  /** True when a local removal has not yet been written to team.handoff. */
  pending_publish: boolean;
  /** Candidates from the folder state (all unchecked by default). */
  reconcile_candidates: ReconcileCandidate[];
  /** Show reminder that previously disclosed provider credentials still need rotation. */
  rotation_warning: boolean;
}

/** A team invite you opened, waiting for Join. */
export interface InviteView {
  team: string;
  keeper: string;
  /** The keeper's computer fingerprint, to check with them. */
  computer: string;
  /** The folder it was opened from; null when it came some other way. */
  folder: string | null;
}

export interface View {
  name: string;
  /** This computer's fingerprint, which people you ask will see. */
  computer: string;
  protection: string;
  /** "Remember on this computer" is on: it opens without the passphrase. */
  remembered: boolean;
  /** Minutes without use before it locks; null for never. */
  lock_after: number | null;
  /** A TPM PIN unlocks it. */
  pin: boolean;
  /** This computer's TPM: ready, no-access (not in the tss group) or missing. */
  tpm: "ready" | "no-access" | "missing";
  keep: Keep;
  keys: KeyView[];
  pending: number;
  safe: SafeView;
  accepted: KeyView | null;
  asked: string | null;
  notice: string | null;
  /** Something went wrong outside a command, such as opening a file. */
  problem: string | null;
  program: ProgramView | null;
  session_grants: { id: number; session: string; folder: string; keys: string[]; until: number; recent: string[] }[];
  contacts: ContactView[];
  /** Whose card was just opened. */
  added: ContactView | null;
  teams: TeamView[];
  folder_teams: FolderTeamView[];
  invited: InviteView | null;
  /** Nearby is on. */
  nearby: boolean;
  /** Computers on this network with Nearby on that aren't on your list. */
  nearby_others: number;
  pairing: PairingView | null;
  /** The latest attempt to send a key's stand-in somewhere else, until dismissed. */
  alert: AlertView | null;
  /** A .env file being imported: its variables by name. Values stay in Rust. */
  import: ImportView | null;
  import_receipt: ImportReceipt | null;
}

export interface ImportReceipt {
  file: string;
  folder: string;
  pointers: string[];
  added: number;
}

export interface ImportView {
  /** `.env` */
  file: string;
  /** `~/tp-dialpad` */
  folder: string;
  vars: { var: string; likely: boolean; kept_as: string | null }[];
}

/** A program tried to send a key's stand-in somewhere other than its servers, and was stopped. */
export interface AlertView {
  key: string;
  command: string;
  destination: string;
  at: number;
  run_started: number;
  /** Teams whose folders now carry the warning. */
  shared_with: string[];
}

/** Before the vault opens: no passphrase yet, locked, or open. */
export interface GateView {
  overnight?: boolean;
  open_automations?: boolean;
  state: "setup" | "locked" | "open";
  /** An older profile whose keys move behind the new passphrase. */
  migrating: boolean;
  /** The recovery code, shown once after setup to write down. */
  recovery: string | null;
  /** The two of its eight groups (0 to 7) to type back before it goes. */
  recovery_ask: [number, number] | null;
  min_passphrase: number;
  /** A TPM PIN unlocks it, so the lock screen asks for that first. */
  pin: boolean;
  min_pin: number;
  /** A signed update, downloaded and waiting for a restart. */
  update: { version: string; asks_password: boolean } | null;
}

// The passphrase and recovery code are the one thing typed or shown here
// that guards keys: they go straight to Rust and are never stored.
export const gateApi = {
  gate: () => invoke<GateView>("gate"),
  suggest: () => invoke<string>("suggest"),
  setUp: (passphrase: string) => invoke<void>("set_up", { passphrase }),
  unlock: (passphrase: string) => invoke<void>("unlock", { passphrase }),
  unlockPin: (pin: string) => invoke<void>("unlock_pin", { pin }),
  addPin: (pin: string) => invoke<void>("add_pin", { pin }),
  removePin: () => invoke<void>("remove_pin"),
  recover: (code: string, passphrase: string) => invoke<void>("recover", { code, passphrase }),
  /** The asked groups of the recovery code, typed back; refused if they don't match. */
  recoveryDone: (groups: string[]) => invoke<void>("recovery_done", { groups }),
  /** Save a backup that opens only with the recovery code; false if cancelled. */
  saveBackup: () => invoke<boolean>("save_backup", { date: new Date().toLocaleDateString("en-CA") }),
  /** Pick a backup and restore it into this new profile; false if cancelled. */
  restoreBackup: (code: string, passphrase: string) => invoke<boolean>("restore_backup", { code, passphrase }),
  lock: () => invoke<void>("lock"),
  remember: (on: boolean) => invoke<void>("remember", { on }),
  /** Install the waiting update and restart into it. */
  updateNow: () => invoke<void>("update_now"),
  setLockAfter: (minutes: number | null) => invoke<void>("set_lock_after", { minutes }),
};

/** The gate, refreshed whenever the core reports a change. */
// Subscribe before the initial read completes. A late response from an older
// window state must never replace a newer response, especially after locking.
function observeSnapshot<T>(read: () => Promise<T>, set: (value: T | null) => void) {
  let active = true;
  let sequence = 0;
  const refresh = () => {
    if (!active) return;
    const ticket = ++sequence;
    void read().then(
      value => { if (active && ticket === sequence) set(value); },
      () => { if (active && ticket === sequence) set(null); },
    );
  };
  const off = listen("changed", refresh);
  refresh();
  return () => {
    active = false;
    void off.then(unlisten => unlisten());
  };
}

export function useGate(retry: number): GateView | null {
  const [gate, setGate] = useState<GateView | null>(null);
  useEffect(() => {
    return observeSnapshot(gateApi.gate, setGate);
  }, [retry]);
  return gate;
}

export const api = {
  view: () => invoke<View>("view"),
  prepareCard: () => invoke<void>("prepare_card"),
  saveCard: () => invoke<boolean>("save_card_file"),
  openFile: () => invoke<void>("open_handoff_file"),
  copyCard: () => invoke<void>("copy_card"),
  saveTeam: (id: string | null, name: string, members: string[]) => invoke<string>("save_team", { id, name, members }),
  deleteTeam: (id: string) => invoke<void>("delete_team", { id }),
  /** The system folder picker; null when the person cancels. */
  pickFolder: () => invoke<string | null>("pick_folder"),
  makeFolderTeam: (name: string, folder: string) => invoke<string>("make_folder_team", { name, folder }),
  /** Join the invite just opened; null uses the folder it was opened from. */
  joinTeam: (folder: string | null) => invoke<void>("join_team", { folder }),
  closeInvite: () => invoke<void>("close_invite"),
  addToTeam: (team: string, member: string) => invoke<void>("add_to_team", { team, member }),
  turnAway: (team: string, member: string) => invoke<void>("turn_away", { team, member }),
  /** Take someone off a team folder you keep; what they had waits to be replaced. */
  removeFromTeam: (team: string, member: string) => invoke<void>("remove_from_team", { team, member }),
  /** Reconcile a quarantined keeper team against the observed folder version. */
  reconcileFolderTeam: (team: string, approvedMembers: string[], observedVersion: number, confirmEqualVersion: boolean) =>
    invoke<void>("reconcile_folder_team", {
      team,
      approvedMembers,
      observedVersion,
      confirmEqualVersion,
    }),
  /** Retire a local keeper team entry without modifying the folder files. */
  retireFolderTeam: (team: string) => invoke<void>("retire_folder_team", { team }),
  /** Share a saved key with a team folder you keep; members get it through the folder. */
  shareWithFolderTeam: (team: string, key: string) => invoke<void>("share_with_folder_team", { team, key }),
  /** Catch a new value for a key you added, keeping its name and allowed programs. */
  replace: (key: string) => invoke<void>("replace", { key }),
  keepReplacement: () => invoke<void>("keep_replacement"),
  /** Let people on this network find this computer, and take keys from people on your list. */
  setNearby: (on: boolean) => invoke<void>("set_nearby", { on }),
  /** Hand the sealed key straight to its person's computer. */
  sendNearby: () => invoke<void>("send_nearby"),
  /** Add someone nearby: both people choose it, swap cards and compare a code. */
  startPairing: () => invoke<void>("start_pairing"),
  cancelPairing: () => invoke<void>("cancel_pairing"),
  pairWith: (computer: string) => invoke<void>("pair_with", { computer }),
  confirmPairing: () => invoke<void>("confirm_pairing"),
  /** Forget a contact and take them off your teams. */
  forgetContact: (id: string) => invoke<void>("forget_contact", { id }),
  /** Seal a key you already hold to a contact, or to every member of a team. */
  sendKept: (contact: string, key: string) => invoke<void>("send_kept", { contact, key }),
  sendKeptToTeam: (team: string, key: string) => invoke<void>("send_kept_to_team", { team, key }),
  welcomePreview: (team: string, member: string) => invoke<WelcomePreview>("welcome_preview", { team, member }),
  resolveLegacyTeamKey: (key: string, team: string | null) => invoke<void>("resolve_legacy_team_key", { key, team }),
  welcome: (team: string, member: string, keys: string[]) => invoke<void>("welcome", { team, member, keys }),
  add: () => invoke<void>("add"),
  retry: () => invoke<void>("retry"),
  paste: () => invoke<void>("paste"),
  keepOwn: (label: string, keep: Keep) => invoke<void>("keep_own", { label, keep }),
  /** Pick a .env file, then list its variables (names only) for import. */
  importEnv: async () => {
    const file = await invoke<string | null>("pick_env_file");
    if (file) await invoke<void>("start_import", { file });
  },
  finishImport: (vars: string[], keep: Keep) => invoke<void>("finish_import", { vars, keep }),
  closeImport: () => invoke<void>("close_import"),
  copySealed: () => invoke<void>("copy_sealed"),
  copyRequest: () => invoke<void>("copy_request"),
  dragOut: (what: "sealed" | "request") => invoke<void>("drag_out", { what }),
  closeSafe: () => invoke<void>("close_safe"),
  setKeep: (id: string, keep: Keep) => invoke<void>("set_keep", { id, keep }),
  forget: (id: string) => invoke<void>("forget", { id }),
  copyPointer: (id: string) => invoke<void>("copy_pointer", { id }),
  setHosts: (id: string, hosts: string) => invoke<void>("set_hosts", { id, hosts }),
  setName: (name: string) => invoke<void>("set_name", { name }),
  openSite: (site: "keyhandoff" | "maker") => invoke<void>("open_site", { site }),
  answer: (id: number, answer: Answer) => invoke<void>("answer", { id, answer }),
  revokeSession: (id: number) => invoke<void>("revoke_session", { id }),
  dismiss: () => invoke<void>("dismiss"),
  ready: () => invoke<void>("ready"),
};

/** The current view, refreshed whenever the core reports a change. */
export function useView(open: boolean, retry: number): View | null {
  const [view, setView] = useState<View | null>(null);
  useEffect(() => {
    if (!open) { setView(null); return; }
    return observeSnapshot(api.view, setView);
  }, [open, retry]);
  return open ? view : null;
}

export const KEEP_CHOICES: { keep: Keep; label: string; icon: "once" | "calendar" | "forever" }[] = [
  { keep: "once", label: "Use once", icon: "once" },
  { keep: "days30", label: "Keep 30 days", icon: "calendar" },
  { keep: "keep", label: "Keep forever", icon: "forever" },
];

/** Run a command; resolve to its error text, or null on success. */
export async function attempt(p: Promise<unknown>): Promise<string | null> {
  try {
    await p;
    return null;
  } catch (e) {
    return String(e);
  }
}

/** The floating typing panel sees metadata only; the native backend holds values. */
export interface TypingView {
  token: number;
  revision: number;
  key: KeyView | null;
  target: string | null;
  password: boolean;
  ends_at: number;
  message: string | null;
  busy: boolean;
}
export const typingApi = {
  available: () => invoke<void>("typing_available"),
  view: () => invoke<TypingView>("typing_view"),
  start: (id: string) => invoke<void>("start_typing", { id }),
  send: (token: number, revision: number) => invoke<void>("type_key", { token, revision }),
  cancel: () => invoke<void>("cancel_typing"),
};
