+++
area = "keyhandoff"
becomes = "history"
date = "2026-12-02"
evidence = ["DOC-03", "FEAT-21", "FEAT-34", "FEAT-35", "FEAT-36", "SR-05", "base:462c034b93bf2dcc9d0c6e5b5ff5f1fca1f5fb29"]
id = "DEC-06"
revised_at = "2026-12-02T18:34:08.9567618Z"
scope = ["src-tauri/src/audit.rs", "src-tauri/src/core.rs", "src-tauri/src/store.rs", "src-tauri/src/bin/keyhandoff-cli.rs", "docs/adr/0007-sealed-queryable-audit-log.md"]
status = "superseded"
superseded_by = ["DEC-12"]
supersedes = []
title = "Detailed local audit log is sealed and tamper-evident on disk, queried as JSONL via keyhandoff log"

[author]
agent = "agent-71116"
person = "Spencer Nunamaker"
+++

# DEC-06: Detailed local audit log is sealed and tamper-evident on disk, queried as JSONL via keyhandoff log

## Context

KeyHandoff only records placeholder runs and leak alerts in tripwire.bin, leaving no detailed searchable trail of vault mutations, grants, denials, swaps, typing, approvals, sharing or lock/unlock events. Users want an AI or person to scan overnight and historical activity with minimal friction while preserving locked-vault confidentiality (SR-05) and secret-free logs.

## Decision

Record every vault, usage, approval, sharing and lock event in an append-only, AEAD-sealed, hash-chained local audit log (audit.bin, subkey derived from the vault master key; locked-state events sealed to the profile public key and folded in on unlock), structurally forbidding secrets and raw stand-ins (FEAT-34). Query it with zero prompt friction while unlocked via `keyhandoff log` JSONL/summary/verify CLI over the local key socket, recording every `audit.queried` call (FEAT-35). Keep any plaintext JSONL mirror off by default as an explicit Security opt-in (FEAT-36). Full text: docs/adr/0007.

## Why

Balances minimal friction for AI and human activity scans (one `keyhandoff log --since ... --json` command while unlocked, no extra clicks) with maximal security (zero secret values, zero metadata leaked on disk while locked, and cryptographic tamper detection across overnight runs).

## Alternatives rejected

Plaintext audit.jsonl by default (exposes key names, commands, folders and hosts while locked, and lets local processes delete or forge lines; kept only as an opt-in mirror in FEAT-36). Prompting on every log read (high friction for routine AI/human morning scans when no secret values are returned). Rewriting a monolithic encrypted file on every event (O(N) write per swap). Relying only on OS system logs / FEAT-21 (blocked on FEAT-17 and OS-specific).

## Consequences

src-tauri/src/audit.rs becomes the single shared event log across Windows, Linux and macOS. FEAT-21 mirrors the same AuditEvent stream into OS system logs. Any plaintext JSONL mirror is strictly opt-in and documented in threats.md per SR-05.
