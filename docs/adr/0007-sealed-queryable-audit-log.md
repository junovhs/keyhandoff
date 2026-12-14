# ADR 0007: Sealed, tamper-evident local audit log with `keyhandoff log` CLI

**Status:** superseded by [DEC-12](../decisions/DEC-12.md) on 2026-12-14. The original record below is historical. Sealed local history remains a later goal. Broad queries and plaintext mirrors are outside v1.
**Date:** 2026-12-02
**Work:** FEAT-34, FEAT-35, FEAT-36 (and FEAT-21 mirrors the same events to OS system logs)

## Context

KeyHandoff currently records only placeholder runs and tripwire leak alerts in `tripwire.bin`. There is no complete, searchable record of vault mutations (keys added, rotated, renamed, expired, removed, or `Once`-consumed), program key grants/denials, stand-in swaps, **Type** runs, approval or agent-session-grant changes, sharing/team events, or vault lock/unlock attempts.

A person returning to their desk — or an AI assistant they ask to scan overnight activity — should be able to answer questions like *"did any app use a secret overnight?"* or *"what keys were added, changed, or denied this week?"* in one command with minimal friction, without weakening KeyHandoff's core security promises:

1. **No secret leakage:** secret values, passphrases, recovery codes, and raw stand-ins must never appear in any log.
2. **Locked means opaque (SR-05):** while KeyHandoff is locked, files on disk must not expose key names, project folders, commands, destination hosts, or contacts to other programs running as the user.
3. **Tamper-evident:** a local process shouldn't be able to silently delete or rewrite overnight log entries without leaving evidence.
4. **One shared core (ADR 0006):** the audit log must work identically on Windows, Linux, and macOS with zero per-OS code.

## Decision

1. **Append-only sealed, tamper-evident local audit log (`audit.bin` + rotated segments, FEAT-34).**
   - Every security-relevant event in `core` emits a structured, secret-free `AuditEvent` (`seq`, UTC `ts`, `kind`, `outcome`, `key_id`, `key_label`, `actor`, `process`, `details`, `prev_hash`).
   - Events are appended in O(1) as AEAD-sealed frames (ChaCha20-Poly1305) under a dedicated subkey derived from the vault master key, with a vault-keyed HMAC/SHA-256 `prev_hash` chain across entries and rotated segments.
   - Events that happen while KeyHandoff is locked (failed unlock attempts, rejected key requests) are sealed to the profile's public sealing key in a small locked-events buffer and folded into the main chain on the next unlock.
   - `AuditEvent` structurally forbids `Secret`, `Zeroizing`, passphrases, recovery codes, and raw placeholder strings; an automated regression test greps all on-disk files and decoded JSONL output for every test secret and placeholder.

2. **Zero-friction AI & human querying via `keyhandoff log` (FEAT-35).**
   - While KeyHandoff is unlocked, `keyhandoff log` queries the running instance over the existing per-user local key socket/pipe (using the same OS peer credential and agent-detection checks) and outputs clean JSONL (`--json`) or a concise human table.
   - Supports `--since`, `--until`, `--kind`, `--key`, `--program`, `--agent`, `--unattended`, `--outcome`, `--limit`, `--summary` (compact rollup ideal for AI morning scans), and `--verify` (checks the hash chain).
   - Read-only `keyhandoff log` queries work while unlocked with no per-query prompt (controlled by a Security setting, on by default while unlocked), and every query itself is recorded as an `audit.queried` event naming the calling process/agent.

3. **In-app Activity view and optional opt-in plaintext JSONL mirror (FEAT-36).**
   - The desktop window gets a plain Activity view over the same events (never showing secret values).
   - Users who need locked-vault scanning or external SIEM ingestion can explicitly turn on **Mirror activity log as plain JSONL** in Security (off by default, `0600`/owner-only ACL, size-rotated), with the metadata-while-locked tradeoff stated plainly before enabling (matching SR-05).

4. **One event stream for system logs and leak triage.**
   - `FEAT-21` (Windows Event Log, journald, macOS unified log) mirrors the same `AuditEvent` stream once the service (`FEAT-17`) lands.
   - `HAND-22` ("Where is this key") and `FEAT-30` (post-leak rotation list) project over the same history.

## Why

Sealing the log under the vault master key by default preserves KeyHandoff's locked-vault confidentiality (SR-05) and prevents silent tampering by local malware, while serving filtered JSONL over the local key socket via `keyhandoff log` gives both humans and AI agents instant, zero-friction querying the moment KeyHandoff is unlocked (and automatically once ADR 0003's service is always open).

## Alternatives rejected

- **Plaintext `audit.jsonl` by default:** Leaks every key name, command, folder, destination host, and contact on disk even while locked, and lets any local process delete or edit lines to cover its tracks. Offered only as an explicit opt-in mirror (FEAT-36).
- **Prompting on every `keyhandoff log` read:** High friction for routine morning checks and AI log scans when the response contains zero secret values and the vault is already unlocked; logging every `audit.queried` call preserves accountability without nag prompts.
- **Re-encrypting a single monolithic log file on every event:** O(N) disk write per swap/grant; append-only AEAD frames keep appends O(1).
- **Relying solely on OS system logs (`FEAT-21`):** Blocked on `FEAT-17` (service account), differs per OS (violating ADR 0006's OS-neutral preference), and is harder to query uniformly across Windows, Linux, and macOS.

## Consequences

- `src-tauri/src/audit.rs` becomes the single place every vault mutation, key usage, approval, session grant, sharing event, and lock transition is recorded.
- `audit.bin` (and rotated segments) are backed up with the profile (or kept local; backups should keep them sealed under the master key).
- `FEAT-21` depends on `FEAT-34` so OS system logs reuse the shared event model.
