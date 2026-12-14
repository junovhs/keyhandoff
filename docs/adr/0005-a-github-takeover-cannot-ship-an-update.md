# ADR 0005: A GitHub takeover can't ship an update

**Status:** accepted on 2026-11-19, revised on 2026-12-14 by [DEC-08](../decisions/DEC-08.md).

## Context

The original GitHub Actions setup let one account build and sign updates. KeyHandoff has one maintainer. The release process has to work without a second signer or dedicated signing hardware.

## In place

1. **Offline signing** (SR-13, SR-17). CI builds and drafts the release. The owner removed both signing secrets from GitHub and retained the original key offline. The owner reviews the changes, compares package hashes with the build log and signs locally. See the [release procedure](../releasing.md).
2. **Installed copies wait 48 hours** (SR-14). The updater checks the signature and measures the delay from the signed time. This gives the owner time to withdraw an unexpected release. The wait also applies to urgent fixes.

## Remaining work

- SR-12 covers hardware keys and recovery for the owner's account.
- SR-15 covers a spare key for retiring a compromised signer. Until then, loss of the signing key requires manual reinstallation.
- SR-16 covers independent reproduction of builds. Comparing hashes alone cannot detect a compromised build.
- SR-18 proposes a separately authorized urgent update path.
- SR-19 covers the download button. People downloading a fresh installer do not have the installed updater's checks or delay.

## Why

Hosting access alone cannot sign an installed update. The owner must still trust the local signing machine and review what CI built. The choice of offline storage medium can change without changing the public key.

## Alternatives rejected

- **Keep signing in CI with GitHub Environments and required reviewers.** Whoever controls the account can approve their own deployment.
- **A YubiHSM or cloud KMS for the signing key.** Costly, and the KMS credential is one more secret to steal.
- **Sign with a YubiKey directly.** Tauri's updater uses minisign keys, which a YubiKey can't hold; it can be revisited if the updater moves to keys a YubiKey can hold.
- **No auto-update.** Slow security fixes are worse for users than a well-guarded update key.
