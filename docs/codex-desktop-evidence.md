# Windows Codex desktop conversation evidence

REVISIT-01 · Technical recommendation for AUTH-09 under DEC-07

Keep one-use approval when a desktop request lacks independent proof of its
conversation and lifetime. We found no such proof in the launch path tested.
This investigation makes no policy change or claim of owner approval.

## Observed on Windows

- A parent task and a delegated agent in the same project each launched
  PowerShell directly under codex.exe. Both observed the same process ID
  and creation time, compared locally by digest. Even a live handle to
  that host would cover both execution contexts.
- The delegated agent tried once to send a harmless marker to the parent's
  disposable terminal using its session number. The tool reported an
  unknown process. The parent then sent the marker successfully. That
  routing boundary supplies no verifiable caller identity to Keyhandoff.
- Two simultaneous disposable PowerShell children in one empty directory
  shared a parent. Closing one left its sibling and parent alive. A child
  exit therefore tells us only about that invocation. The probe also
  rejected a simulated recycled ID using a previous process's start time.
  Windows did not need to recycle an actual ID for this check.

These were related agent contexts and local shells. We did not create two
independent top-level desktop chats, close the desktop app, or observe
a verified chat-end event. We did not inspect transcripts or credentials.

## Repeat and extend the check

Run [the probe](../scripts/probe-codex-desktop.ps1) directly in each
PowerShell 7 tool shell from the same disposable local directory using
the call operator and absolute script path. An extra PowerShell wrapper
would change the observed parent. Compare only the immediate parent
name and whether the local tags match. Keep the tags private.

For the outstanding desktop test, use two independent simultaneous chats.
Repeat after several edits, closing the first chat, and restarting the
app. Record whether the surviving chat retains the same host. A match
disproves exclusivity. Different tags alone cannot prove it. Require a
trusted binding from each requesting process to one approved conversation
and reliable invalidation even if a hook is skipped or SessionEnd is lost.
A claimed thread ID, environment variable, hook, folder, stdio stream or
optional MCP connection cannot supply that binding on its own.

## Alternative for owner review

A dedicated foreground runner could scope consent to one continuous run.
Show the exact command, folder, keys, delivery risk and maximum 30-minute
lifetime before approval. Keep the runner handle in the trusted broker.
Give no reconnect capability to other shells or scheduled jobs. Require
an owner-controlled rerun action outside agent-supplied stdin or a proven
isolated controller. A watcher on a writable project lets another chat
trigger execution. Even a fixed command can load changed files, so require
review of executable inputs or isolate the approved working copy.

Recheck scope and revocation before every launch. End access on runner
exit, lost control, expiry, lock, revoke or broker restart. A new instance
must start fresh even with a recycled PID. Test these boundaries and 100
reruns with dummy values before claiming session support. This proposal
does not establish unattended per-chat approval.
