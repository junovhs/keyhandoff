+++
area = "keyhandoff"
becomes = "test:session_grants_follow_the_runner_and_stop_at_the_scope_boundary"
date = "2026-12-14"
evidence = ["DOC-04", "FEAT-25", "PAR-11", "base:0ea8118e916acbd2bb1dbeff78c0c0c5dc29d642", "c32c14c"]
id = "DEC-07"
revised_at = "2026-12-14T17:03:04.1866046Z"
scope = ["src-tauri/src/core.rs", "src-tauri/src/os", "src/MainWindow.tsx"]
status = "accepted"
superseded_by = []
supersedes = []
title = "Show exactly what each approval covers and keep scheduled jobs separate"

[author]
agent = "agent-44348"
person = "Spencer Nunamaker"
+++

# DEC-07: Show exactly what each approval covers and keep scheduled jobs separate

## Context

In daily coding, two requests minutes apart can come from different commands, folders or processes. A shared desktop host can serve several conversations. People should never need to pose as a scheduled job to get through a coding session.

## Decision

Offer one request by default when a detected agent lacks a verified dedicated session. For a verified foreground runner, name two distinct options: this exact command or any command in this session. Both cover only the listed keys in this folder for a fixed 30 minutes from approval. Show expiry, scope, recent use and revoke. Explain a repeat prompt without logging secrets. Never pool by app name, repository or shared host. Detected agents cannot create, extend or consume lasting grants. A person can explicitly enable background use for an exact personal approval. A scheduler prompt may only extend existing matching personal approvals for all requested keys. Make that setting reachable from approval management.

## Why

A predictable window lets a developer iterate while keeping unrelated projects, conversations and unattended work outside the grant. Grant identity and lifetime are independent of whether a runtime receives a stand-in.

## Alternatives rejected

Always allowing an agent or sharing a timer across a desktop host can authorize unrelated work. Asking on every verified command invites reflexive approval. Requiring a live timer to discover setup hides a consequential choice.

## Consequences

Shared hosts remain one request at a time until isolation is demonstrated. A new process, folder, extra key, expiry or revocation can require another prompt. A command-only grant also requires the same binding. Revocation applies to future requests. The clearer controls and explanations are planned work.
