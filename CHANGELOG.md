# Changelog

Each version's notes become its GitHub Release. To prepare a draft, set `version` in
`src-tauri/Cargo.toml` and add its section here; the release workflow builds and
creates a draft once both are on `main`.

## [Unreleased]

## [0.4.5] - 2026-12-29

### Office reliability, Windows Hello and repeat runners

- **Welcome stays bound to the original team.** Team keys are now linked
  by immutable team identity instead of display name, so recreating,
  renaming or duplicating a team name cannot pull in another team's keys.
  Ambiguous legacy entries pause Welcome until you explicitly relink or
  unlink them, and Team view shows the exact recipient and keys to review
  before sealing.
- **Restored team keepers pause publishing until reconciled.** Restoring
  a backup quarantines keeper folder teams (separately from program
  approvals) so a removed member cannot receive new or rotated keys.
  Removals persist even when the last member leaves or the folder is
  offline, and missing, stale or conflicting folders block publishing
  until you reconcile current members or start a safe new team.
- **One-time receipts survive write failures.** Single, bundle and Nearby
  receipts now commit durably through an encrypted local write-ahead log
  before destroying the opening key, leaving either a retryable handoff
  or one durable copy with no silent loss or duplicates.
- **Spent card locks stay spent.** Reimporting an older or previously
  used card no longer resets remaining sends, restored cards flag
  uncertainty until a fresh card arrives, and failed sends do not burn
  locks before the sealed file is written.
- **Windows Hello for lasting permissions.** Approving lasting personal
  and background permissions on Windows now requires Windows Hello,
  falling back to your vault passphrase only when Hello is unavailable,
  and rechecks the pending request, command and keys after confirmation.
- **Optional Windows repeat runner for Codex and Claude Desktop.**
  Explicit `--repeat` runs for a single Python script can be approved for
  30 minutes under a verified Windows Codex Desktop or Claude Desktop Code
  worker, pinned to the runner, folder, interpreter, script path and keys
  with clear disclosure of rerun and edit risks. Ordinary shared-host
  requests stay single-use.
- **Clearer repeat prompts and flood protection.** Approval prompts
  explain why a previous permission did not match or why an unverified
  agent asked again, refuse overlapping repeat requests without sharing a
  pending answer, and rate-limit rapid prompts per process.

## [0.4.4] - 2026-12-17

### Version history and startup

- Each section in Version history now shows the release date and version.
  The app reads the same changelog as the release notes, including separate
  entries for versions published on the same day.
- If the vault is slow to respond, the window shows a waiting message and
  a **Try again** button. You can retry without restarting KeyHandoff.

## [0.4.3] - 2026-12-17

### Safer imports and scheduled runs

- **Import without leaving old values behind.** Repeated variables and
  incomplete quotes stop the import before it changes the file. Correct
  the indicated lines and try again. Existing files are not rescanned
  automatically. Check older imports for duplicate or multiline entries.
- **Catch configuration mistakes before a job starts.** The runner and
  both loaders reject ambiguous assignments and unreadable explicit files.
  An absent default .env is still fine for environment-only projects.
- **Know when output is lost.** The runner now reports a failure if a
  successful command's output cannot be delivered. Check the destination
  before retrying a job that may already have run.
- **Protected runs** stop on incomplete provider keys without hanging,
  sending the real value instead or consuming a one-time key.
- Large vaults open more efficiently. Existing key IDs and approvals stay
  in place. Updated cryptography, JSON, URL and frontend dependencies.
- **Coming from 0.3.1?** Open Automations on Windows to review scheduled
  PowerShell jobs. Activity separates key requests from command results.
  Locked access needs a separate decision. See the manual before enabling it.

## [0.4.2] - 2026-12-15

### Locked access and PowerShell permissions

- **Find Allow while locked.** Approved Windows jobs now keep this control
  visible during setup. Open Security directly if needed. When a key blocks
  setup, the job explains which key and why.
- **Review real key delivery.** For recognized provider keys, PowerShell
  needs separate confirmation because it receives the actual values and
  can use them outside the listed servers. This applies to the exact job.
  Existing grants and server settings stay unchanged. Temporary and shared
  keys, custom host lists and private certificates remain blocked.

## [0.4.1] - 2026-12-15

### Keep approved jobs running after unlock

- **No weekly renewal for unchanged jobs.** In Automations, choose
  **Allow while locked** and confirm **Allow until revoked** once. Earlier
  seven-day approvals are not extended automatically.
- **After a restart**, unlock KeyHandoff once before the next scheduled
  run. You can lock it again immediately. Keep the app running and stay
  signed in to Windows. No keys are available to locked jobs before that
  first unlock.
- Locked permissions are encrypted on this computer and excluded from
  backups. They contain no key values. Use **Stop locked access** to
  withdraw permission without changing the schedule.

## [0.4.0] - 2026-12-15

### Automations and Activity

- **Automations.** Review scheduled PowerShell jobs on Windows, see the next
  run and previous result, and approve, pause or revoke access from the app.
  Remove older approvals even after the command or schedule has changed.
- **Allow while locked.** Confirm with your vault passphrase to keep only
  the selected keys available for a matching scheduled job for seven days
  or until KeyHandoff quits. Existing approvals stay unchanged. This
  requires Ask to unlock and eligible personal keys.
- **Activity.** Search up to 1,000 encrypted local events. See key requests,
  approval decisions, locked runs and program exit results separately.
  History starts with this version. It cannot prove that a report arrived.

## [0.3.2] - 2026-12-15

### Background job approvals

- **Review a scheduled job without running it.** In a standalone terminal,
  add `--review-background` after `keyhandoff run` to see the command,
  folder and current keys. Choose **Always allow in the background** to
  approve future runs. Review sends no keys to the program. Leave the
  scheduled command unchanged.
- **Run approved jobs unattended.** Task Scheduler, cron, systemd and launchd
  can use the approval while KeyHandoff is open and unlocked. A changed
  script, command, folder or new key needs approval. Switching keys leaves
  the old approval in place until you remove it.
- **Clearer agent prompts.** Terminals inside agent apps may count as agent
  requests even when you type the command. Windows now distinguishes
  desktop Codex from a scheduled job. Agents cannot save lasting access.
- An explicit key pointer in the process environment now takes precedence
  over the project’s .env file in the runner and both loaders.
- On Linux, the TLS hook rejects incomplete policy replies. Temporary
  systemd services with a terminal still count as background jobs.

## [0.3.1] - 2026-11-22

### KeyHandoff for macOS

KeyHandoff is still pre-release and has not had a security audit: use it with
test keys.

- **KeyHandoff for macOS:** one app for Intel and Apple silicon Macs, macOS
  10.15 or later. The vault, cards and sealed keys, teams and team folders,
  Nearby, Safe Copy, `keyhandoff run` and the loaders all work as on Windows
  and Linux. Double-click a `.handoff` file in Finder to open it.
- **Safe Copy on the Mac:** it checks the clipboard only while it listens,
  takes your one copy, clears it, and names clipboard managers such as Maccy,
  Paste, Alfred or Raycast if they're running.
- **Programs and AI agents on the Mac:** KeyHandoff names the program asking
  for a key from macOS itself, recognises Claude Code and the other agents,
  and always asks when a cron job or a launchd agent is the one asking.
  Node.js programs get stand-in keys; other programs get the key itself for
  now, with every printed copy hidden.
- **Type a key into a field on the Mac:** allow KeyHandoff under Privacy &
  Security, Accessibility once, and Type works as on Linux.
- **Remember on this computer** keeps its copy in the Mac's login Keychain.
- **The `keyhandoff` command** is linked into `/usr/local/bin` when KeyHandoff
  can write there; the install guide has the one-line command otherwise.
- **Safe Copy shows what it checked** while it listens, instead of staying
  quiet when all is well.
- **Nearby says what it can see**: with Nearby on, Send a key says who is on
  this network, so turning it on visibly finds someone. Add someone nearby
  now opens straight away instead of hiding behind Send a key.
- **Sealed keys show as a card** in Send a key: drag it into a chat, an email
  or a folder, or copy it as text.

The Mac app is new (beta) and isn't notarized yet: the first time, open it,
then choose System Settings, Privacy & Security, Open Anyway (on macOS 14 or
earlier, right-click it in Applications and choose Open).

## [0.2.0] - 2026-11-20

### A new vault, teams and project keys

KeyHandoff is still pre-release and has not had a security audit: use it with
test keys.

- **A new look:** the vault is a one-line list of your keys, built around
  finding, using and handing one off, in slick black with a pearl accent.
- **Import a .env:** KeyHandoff seals the file's keys into the vault and leaves
  `handoff:` pointers behind, so the plain keys are gone from the file.
- **`keyhandoff run -- COMMAND`:** starts any program with the keys its `.env`
  points to, with no code changes. Works from Windows terminals too; the
  installer puts the `keyhandoff` command on your PATH.
- **Stand-in keys:** under `keyhandoff run`, a program gets a look-alike key
  instead of the real one. The real key is swapped in only on the way to that
  key's own server. If the stand-in goes anywhere else, the send is stopped
  before a byte leaves and you get an alert. On Linux this covers every
  program; on Windows, Node.js programs for now.
- **Teams in a shared folder:** keep a team in a folder its members already
  sync. Rotating a key reaches everyone, a keeper can take someone off, and a
  place one person's program was stopped sending to is refused for the whole
  team.
- **Nearby:** add someone in the same room and send keys straight to contacts
  on your local network. Off until you turn it on.
- **AI coding agents:** KeyHandoff recognises Claude Code and Codex. Saved
  approvals don't count for them; you can allow one agent session instead, see
  what it ran, and revoke it.
- **Scheduled jobs and services** (Task Scheduler, Windows services, cron,
  systemd) always ask; they never reuse an approval.
- **Backups:** Save a backup writes a `.khbackup` file that opens only with
  your recovery code. After setup, you type back two groups of the recovery
  code to show you wrote it down.
- **Safer updates:** releases are signed offline, never by GitHub, and
  installed copies wait 48 hours after a release was signed before taking it.
- **Fixes:** many Windows pipe and process fixes, and a resize glitch on Linux.
- **Open source** under Apache 2.0.

## [0.1.0] - 2026-10-31

### First desktop release

The first build to install. KeyHandoff is pre-release and has not had a security
audit: use it with test keys.

- **Installers:** a Windows installer, and a Linux `.deb` and AppImage (X11).
  Opening a `.handoff` file starts KeyHandoff.
- **Updates:** installed copies check for a new version at launch and every six
  hours, and install only updates signed with the release key. While
  KeyHandoff is locked they install and restart on their own; otherwise
  **Restart to update** shows in the title bar.
- **Cards and sending:** share your card once; send a teammate any key you hold
  as a sealed file that opens once, on their computer. Teams get one file for
  everyone.
- **Your keys:** Add a key with Safe Copy; keep it once, 30 days or for good.
- **Keys in code:** `.env` pointers such as `DIALPAD_API_KEY=handoff:Dialpad`,
  loaded by the Python and Node loaders after you allow the program.
- **Locking:** a passphrase or a TPM PIN, a printed recovery code, and locking
  on sleep, screen lock or after a quiet spell you choose.
