# Releasing

Installed copies install any update signed with the updater key, so that key decides what runs on every user's computer. The owner keeps it offline between releases. CI builds and drafts each release but can't sign it, so taking over the GitHub account can't ship an update ([ADR 0005](adr/0005-a-github-takeover-cannot-ship-an-update.md)).

## A release, step by step

1. **Bump and describe.** Set the version in the desktop Cargo manifest, refresh the matching package in its lockfile and add the release section to the changelog. Run the locked tests and land the changes on main.
2. **CI drafts it.** The `release` workflow builds the Windows installer, the Linux `.deb` and AppImage, and the universal macOS disk image and app archive, and creates a **draft** release with them and `SHA256SUMS`. A draft has no tag. Installed copies and the website can't see it. The `draft` step's log prints the hashes.
3. **Sign it on your machine.** Make the offline key available for this signing run. From a trusted checkout of `main`, supply its local path as shown below.

   ```bash
   TAURI_SIGNING_PRIVATE_KEY_PATH=/path/to/keyhandoff.key scripts/sign-release.sh 0.2.0
   ```

   The script:
   - checks the draft targets a commit on `main` whose version is the one you named;
   - downloads the packages and checks them against `SHA256SUMS`;
   - prints the hashes so you can compare them with the `draft` step's log;
   - asks for the key's password once, without showing it;
   - signs each package;
   - checks every signature against the public key in `src-tauri/tauri.conf.json`, so a wrong key file is caught before anything is uploaded;
   - uploads the signatures and `latest.json`.
4. **Publish.** The script asks `Publish v0.2.0 to everyone now?`. Answering `y` publishes the release. That creates the tag, the script deploys the website from your computer so its download links follow (`scripts/deploy-site.sh`), and installed copies take it **48 hours after you signed it** (SR-14). That window is for noticing a release you didn't make: GitHub emails you about every release, so pull any you don't recognise. There's no way to skip the wait yet, so even an urgent fix takes two days to reach installed copies; new downloads from the website get it at once. Any other answer leaves a signed draft; publish it later with `gh release edit v0.2.0 --draft=false --latest`.

**Publishing before you can sign.** If the signing key isn't available, you can publish the draft from its GitHub page (**Publish release**). Verify all five package hashes against the draft job log, then deploy the website from main and check the live downloads. Installed copies do not see the update yet, because it has no `latest.json`. When you have the key, run `scripts/sign-release.sh VERSION` as usual: it accepts the published release, compares hashes the same way (so still check them against the `draft` step's log), uploads the signatures and `latest.json`, and deploys the website. The 48-hour wait for installed copies starts then.
5. **Take the key offline again**, even if signing failed. Remove temporary copies and disconnect any signing media.

The script needs `gh` (signed in), `git`, `jq`, `node`, `npx` and `sha256sum`. Git Bash on Windows has all of them once `gh` and Node are installed.

## Offline custody

Keep the updater key and its passphrase offline and separate. An encrypted removable drive is one option. Keep a recoverable offline backup in a second safe location. Losing every copy means installed users must reinstall by hand until SR-15 adds a spare key.

## One-time switch from CI signing

The owner completed the switch on 2026-11-20 (SR-17). Both `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` were removed from repository secrets. The original key was retained offline, so installed copies still trust the same public key. Keep signing material out of CI.

## What this does and doesn't stop

- **A GitHub takeover** can change code, run CI and publish releases, but it can't sign them. Installed copies refuse an unsigned or wrongly signed package.
- **A package swapped on the draft after CI built it** no longer matches the hashes in the `draft` step's log. The script's own `SHA256SUMS` check only catches damage in transit, since whoever swaps a package can swap that file too, so compare with the log. Sign only drafts you started with a version bump.
- **A build CI itself was made to produce wrongly** (a changed workflow, say) has matching hashes everywhere. Read the commits since the last release before signing. Reproducible builds (SR-16) will let anyone check a package against the source.
- **A stolen copy of the key** is still protected by the key's passphrase.
- **Your own computer, if compromised while the key is available,** could sign something else. Limit access to the signing run.

## The website

keyhandoff.dev is deployed from the owner's computer with `scripts/deploy-site.sh`, never from GitHub Actions, so the repository holds no Cloudflare credential and taking over the GitHub account can't change the site's download links. The `site` workflow only checks the site builds. Run the script from an up-to-date `main` after site changes land; `sign-release.sh` runs it after publishing. It uses your own `npx wrangler login` and waits until the live site serves the commit it built.
