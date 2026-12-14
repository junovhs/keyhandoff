+++
area = "keyhandoff"
becomes = "product.4"
date = "2026-12-14"
evidence = ["DOC-06", "base:ac6b6b50316b3e25bed75ec174878e1e1f9a3c76"]
id = "DEC-12"
revised_at = "2026-12-14T17:48:43.2511072Z"
scope = ["src", "src-tauri/src", "docs"]
status = "accepted"
superseded_by = []
supersedes = ["DEC-06"]
title = "Keep activity local and review access on the key"

[author]
agent = "agent-44348"
person = "Spencer Nunamaker"
+++

# DEC-12: Keep activity local and review access on the key

## Context

DEC-06 combines sealed storage with broad unlocked queries. The latter discloses activity across projects beyond what a setup agent needs. Saved command approvals also travel in current backups.

## Decision

Show known references and revocable access on the key. Keep local history sealed, minimal and free of secret values, raw arguments and stand-ins. Require review before restored lasting access takes effect. Preserve the later goal of tamper-evident history in the shared core. V1 has no general log CLI, global Activity dashboard, plaintext mirror or MCP history query.

## Why

The user can make an informed decision about access without granting every local caller visibility into other projects.

## Alternatives rejected

A global JSONL feed is convenient for analysis but widens metadata access. Requiring a complete audit subsystem first delays basic revocation and key replacement.

## Consequences

Known references, authorizations and observed uses mean different things. Label missing coverage. Any wider export or enterprise mirror needs a separate owner decision. Keep existing backups readable and preserve recovery-only key protection.
