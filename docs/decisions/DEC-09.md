+++
area = "keyhandoff"
becomes = "product.1"
date = "2026-12-14"
evidence = ["DOC-06", "base:ac6b6b50316b3e25bed75ec174878e1e1f9a3c76"]
id = "DEC-09"
revised_at = "2026-12-14T17:47:46.4454783Z"
scope = ["src", "src-tauri/src", "docs"]
status = "accepted"
superseded_by = []
supersedes = []
title = "Keep the surface small around keys, people and access"

[author]
agent = "agent-44348"
person = "Spencer Nunamaker"
+++

# DEC-09: Keep the surface small around keys, people and access

## Context

Someone maintaining many projects may delegate technical work to AI. A colleague sending a key may never use a terminal. Both should understand the consequences of a click.

## Decision

Start on the existing key or person. Put connections, recent activity, replacement and permissions within reach there. Use ordinary language first. Show delivery risk, scope, duration and the reason for asking before approval. Offer precise technical evidence on demand. Test the common path with keyboard navigation, narrow windows and reduced motion.

## Why

A few consistent actions can serve home projects and a small office. Keeping consequences visible lets people choose without understanding process ancestry.

## Alternatives rejected

Separate dashboards for projects, jobs, agents and logs add navigation and duplicate state. Hiding material risk behind a details link sacrifices informed consent.

## Consequences

Projects and scheduled runs are relationships to keys. Present a known reference separately from observed use. Preserve manual workflows and the existing runner. Defer new global navigation until evidence warrants it.
