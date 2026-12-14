+++
area = "keyhandoff"
becomes = "product.2"
date = "2026-12-14"
evidence = ["DOC-06", "base:ac6b6b50316b3e25bed75ec174878e1e1f9a3c76"]
id = "DEC-10"
revised_at = "2026-12-14T17:48:25.3409242Z"
scope = ["src", "src-tauri/src", "docs"]
status = "accepted"
superseded_by = []
supersedes = []
title = "Offer two optional local MCP tools and keep execution in the runner"

[author]
agent = "agent-44348"
person = "Spencer Nunamaker"
+++

# DEC-10: Offer two optional local MCP tools and keep execution in the runner

## Context

People building with agents need a supported alternative to pasting credentials. A desktop agent host may serve multiple chats. Its process and a claimed workspace do not prove authorization.

## Decision

Use mcp-product-infra for local stdio and optional host setup. keyhandoff_status reports only an explicitly connected project’s requirements and safe diagnostic codes. keyhandoff_request asks the desktop app to connect one or several variables in that project. Validate input and scope in the app, show the exact destination and proposed changes, require human confirmation and return only bounded results. A connection grants no execution permission.

## Why

The agent can resolve missing setup without seeing values or unrelated metadata. The existing runner and approval engine already mediate execution.

## Alternatives rejected

A management CLI, general vault search, shell execution, arbitrary file editing or agent-controlled approval adds authority. A transport connection alone cannot identify one conversation.

## Consequences

Keep the desktop app the sole vault authority. No MCP reveal, list-all, deletion, approval, execution, history feed or security settings. No remote listener. Handle retries and disconnects without duplicate edits or stale consent. Manual setup and keyhandoff run work independently.
