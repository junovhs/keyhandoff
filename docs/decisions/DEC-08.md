+++
area = "keyhandoff"
becomes = "test:a_release_installs_only_48_hours_after_it_was_signed"
date = "2026-12-14"
evidence = ["DOC-05", "SR-13", "SR-14", "SR-17", "base:ac105fe7cc822de14067d1133cbc5d7a63a5f06f"]
id = "DEC-08"
revised_at = "2026-12-14T17:06:15.0802599Z"
scope = ["scripts/sign-release.sh", "src-tauri/src/update.rs", "docs/releasing.md"]
status = "accepted"
superseded_by = []
supersedes = ["DEC-03"]
title = "Keep update signing offline and distinguish installed updates from fresh downloads"

[author]
agent = "agent-44348"
person = "Spencer Nunamaker"
+++

# DEC-08: Keep update signing offline and distinguish installed updates from fresh downloads

## Context

CI used to hold the updater key. SR-13 moved signing to the owner, SR-14 added the delay and SR-17 records removal of the CI secrets and verified offline custody of the original key. The owner chose offline storage independent of a particular drive.

## Decision

CI builds and drafts. The owner reviews and signs locally with the key kept offline between releases. Keep signing credentials out of CI. Installed copies verify the signature and wait 48 hours from signed time. Keep hardware account protection, spare key and reproducible builds as release goals. Track fresh downloads separately in SR-19.

## Why

Compromise of the hosting account alone must not authorize an installed update. The custody boundary matters regardless of storage medium. Users need to know where the delay applies.

## Alternatives rejected

CI-held credentials expose signing to workflow changes. Mandating one removable drive excludes the offline method already verified by the owner. A delay alone does not authenticate the signer.

## Consequences

The owner still has to trust the signing machine and inspect the build. A fresh download lacks the installed updater check. Until SR-15, losing the key requires manual reinstall. SR-18 is a proposal and provides no bypass today.
