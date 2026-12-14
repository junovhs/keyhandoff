+++
area = "keyhandoff"
becomes = "product.3"
date = "2026-12-14"
evidence = ["DOC-06", "base:ac6b6b50316b3e25bed75ec174878e1e1f9a3c76"]
id = "DEC-11"
revised_at = "2026-12-14T17:48:42.9414694Z"
scope = ["src", "src-tauri/src", "docs"]
status = "accepted"
superseded_by = []
supersedes = []
title = "Try a replacement privately before switching a shared key"

[author]
agent = "agent-44348"
person = "Spencer Nunamaker"
+++

# DEC-11: Try a replacement privately before switching a shared key

## Context

People keep a second key because replacing a working value immediately can break a job or every member of a team. Removing an entry cannot establish whether its replacement works.

## Decision

Keep one stable key identity. Offer a sealed candidate alongside the active value. A person may authorize a single clearly identified trial using that candidate for a chosen project. Only explicit confirmation switches future uses and publishes the new team version. Discard leaves existing access untouched. Show the affected grants, known references and team impact before committing.

## Why

An isolated trial gives a person confidence without requiring a second permanent label, manual pointer edits or provider-specific integrations.

## Alternatives rejected

Deleting first risks downtime. Publishing on capture changes other people’s jobs. Retaining every old credential indefinitely increases exposure. A successful exit code alone cannot prove provider acceptance.

## Consequences

Existing active grants never authorize a candidate trial. No automatic test, provider revocation or silent expansion. Handle interrupted saves and team retries. If the old credential was revoked externally it may already be unusable. A person can remove a local copy independently.
