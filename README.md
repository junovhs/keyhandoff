<p align="center">
  <a href="https://keyhandoff.dev"><img src="docs/readme/banner.png" alt="KeyHandoff — API keys without the copy-paste." width="100%"></a>
</p>

<p align="center">
  <a href="https://github.com/junovhs/keyhandoff/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/junovhs/keyhandoff?style=for-the-badge&labelColor=0b1220&color=1a6dff&label=release"></a>
  <a href="https://github.com/junovhs/keyhandoff/actions/workflows/check.yml"><img alt="Checks" src="https://img.shields.io/github/actions/workflow/status/junovhs/keyhandoff/check.yml?branch=main&style=for-the-badge&labelColor=0b1220&label=checks"></a>
  <img alt="Windows, macOS and Linux" src="https://img.shields.io/badge/platform-windows%20%7C%20macos%20%7C%20linux-6aa2ff?style=for-the-badge&labelColor=0b1220">
  <img alt="No servers, no accounts" src="https://img.shields.io/badge/servers-none-14b88a?style=for-the-badge&labelColor=0b1220">
  <a href="LICENSE"><img alt="Apache 2.0 license" src="https://img.shields.io/badge/license-Apache%202.0-a7b0c0?style=for-the-badge&labelColor=0b1220"></a>
</p>

<p align="center">
  <img alt="Built with Rust" src="https://img.shields.io/badge/Rust-0b1220?style=flat-square&logo=rust&logoColor=white">
  <img alt="Built with Tauri" src="https://img.shields.io/badge/Tauri-0b1220?style=flat-square&logo=tauri&logoColor=24C8DB">
  <img alt="TypeScript" src="https://img.shields.io/badge/TypeScript-0b1220?style=flat-square&logo=typescript&logoColor=3178C6">
</p>

<p align="center">
  <a href="https://keyhandoff.dev/#download"><b>Download</b></a> &nbsp;·&nbsp;
  <a href="https://keyhandoff.dev">Website</a> &nbsp;·&nbsp;
  <a href="https://keyhandoff.dev/docs/">Docs</a> &nbsp;·&nbsp;
  <a href="docs/threats.md">Threat model</a> &nbsp;·&nbsp;
  <a href="paper/paper.pdf">Paper</a>
</p>

## API keys without the copy-paste.

KeyHandoff is a free, open-source API key manager for Windows, macOS and Linux. Keep your secrets on your computer. Send them to teammates. Let your code use them. Decide when AI agents get access.

**No account. No server to run.** Start with a test key in your own project. [Import a .env file](https://keyhandoff.dev/docs/import-env/) and replace plaintext keys with references, then [run your code](https://keyhandoff.dev/docs/keyhandoff-run/).

<p align="center">
  <a href="https://keyhandoff.dev/"><img src="docs/readme/hero.gif" alt="Ben picks a Stripe key and KeyHandoff encrypts it for Ann. The encrypted file can travel through Slack, email, Teams, Instagram or the post. Ann opens it and keeps the key." width="800"></a>
</p>

> [!NOTE]
> A program may receive a stand-in or the real value. Review the delivery mode before approving access. See the [security limits](docs/threats.md) and [platform differences](docs/parity.md).

## Keep a key

<img src="docs/readme/keep.gif" alt="KeyHandoff imports a .env file. Three keys move into the vault and the file keeps references in their place." width="800">

On first launch, choose a passphrase and save the recovery code somewhere separate. Add a test key named `Stripe`. For a new key, arm **Safe Copy** before copying it from the provider. Clipboard watchers can still read the original copy. For an existing project, import its `.env` and review the changes. Check old copies and Git history separately.

Your project can now point to the local vault.

```dotenv
STRIPE_KEY=handoff:Stripe
```

[Safe Copy](https://keyhandoff.dev/docs/safe-copy/) · [Keep times](https://keyhandoff.dev/docs/keep-times/) · [Backup and recovery](https://keyhandoff.dev/docs/backup/)

## Send an API key without pasting it in chat

<img src="docs/readme/send.gif" alt="Close up: Ben picks the Stripe key, encrypts it for Ann and sends the file. It stays encrypted in Slack, email, Teams, Instagram and the post. Ann opens it and keeps the key." width="390">

1. **Exchange a card.** Both people install KeyHandoff. Ann shares her card with Ben. He opens it and verifies her fingerprint with her over a trusted channel.
2. **Send the file.** Ben chooses **Send a key**, Ann and his Stripe test key. He sends the encrypted `Key for Ann.handoff` file through Slack, Teams or email.
3. **Open it once.** Ann opens the file and chooses how long to keep the key. Opening spends a one-time lock. Ann can continue using a key she keeps.

Reimporting the same card won't replenish spent locks. Ask for a fresh card when needed. On the same local network, [Nearby](https://keyhandoff.dev/docs/send-a-key/) can deliver a key directly.

## Use it in code

With the pointer above and a Node.js project that reads `process.env.STRIPE_KEY`, run your existing test script from the project folder.

```sh
keyhandoff run -- node test.js
```

Review the command, folder, requested key and delivery mode. A program reading the file directly sees the reference. [Read the environment first](https://keyhandoff.dev/docs/reads-env-file/).

| What the program gets | What that means |
| --- | --- |
| Stand-in | For supported clients and configured servers, KeyHandoff can substitute the real value in a verified TLS connection. On Windows and macOS, stand-ins are available for supported Node.js programs. |
| Real value | The program can read, save or send the credential. This includes Python on Windows and macOS. Output filtering cannot prevent a program from writing the key elsewhere. |

[Runner and platform support](https://keyhandoff.dev/docs/keyhandoff-run/) · [Loaders](https://keyhandoff.dev/docs/loaders/) · [Activity](https://keyhandoff.dev/docs/activity/)

## Control agent and background access

**Claude Code wants to run a test.** Choose **Allow once** for that run. With a verified session, a temporary grant can cover one command or multiple commands in that session for the approved folder and keys. Check the scope before accepting.

**On Windows**, the optional `--repeat` runner supports one Python script for up to 30 minutes under a verified Codex Desktop or Claude Desktop Code worker. Edits to the script can run under that approval. Lasting personal and background permissions require Windows Hello when available, with the vault passphrase as fallback. This confirmation is separate from unlocking the vault.

[Automations](https://keyhandoff.dev/docs/automations/) lets you review eligible Windows PowerShell jobs. **Allow while locked** is a separate choice that keeps selected keys available to matching jobs while the vault is locked. PowerShell gets real values. Review and remove obsolete permissions.

## Replace a team key

<img src="docs/readme/teams.gif" alt="Lee is taken off the team, the old Stripe key stops working and the new one goes to Ann and Kai only." width="800">

**Welcome** lets you review the recipient and keys linked to the team before sending. Team identity survives a rename. Resolve ambiguous older links before continuing.

For [team folders](https://keyhandoff.dev/docs/team-folders/), use a folder you already sync. Remove departing members, rotate at the provider and distribute the replacement to remaining teammates. Removing a member cannot invalidate a credential already delivered. After restoring a keeper backup, reconcile membership before publishing again.

## Security and recovery

KeyHandoff is pre-release software and has not had an independent security audit. Use test keys while evaluating it. The vault is encrypted locally. There's no hosted vault or telemetry. The app checks GitHub for updates and can use the local network for Nearby.

Keep backups and recovery codes separate. **Remember on this computer** trades protection for convenience and can keep the vault accessible through sleep and screen lock. Software running as you may be able to access an unlocked vault.

Read the [threat model](docs/threats.md) and [platform differences](docs/parity.md). Recorded results vary by platform and runtime. See the [Linux](eval/results/replays.md), [Windows](eval/results/replays-windows.md) and [macOS](eval/results/replays-macos.md) replays.

## Install

[Download KeyHandoff](https://keyhandoff.dev/#download) · [Install guide](https://keyhandoff.dev/docs/install/) · [Release notes](CHANGELOG.md)

Windows 10 or 11, macOS 10.15 or later (beta), or Linux X11. Wayland is unsupported. Check the release source and compare your package with its `SHA256SUMS` entry.

**0.4.5 is a manual download.** The Windows installer lacks a publisher signature and the Mac app is not notarized. Back up first, quit the app, install over your existing copy and unlock the original profile before the next scheduled run.

## For developers

Read the [product direction and messaging](docs/positioning.md) before changing public examples or onboarding.

<details>
<summary><b>Build</b></summary>
<br>

You need [Rust](https://rustup.rs) and [Node.js](https://nodejs.org), plus the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system.

```
npm install
npm run tauri dev                   # run with hot reload
npm run tauri build                 # installer in src-tauri/target/release/bundle
npm run tauri build -- --no-bundle  # just the binary
```

To try two identities on one computer, run each with its own profile: `keyhandoff --profile second`, or set `KEYHANDOFF_PROFILE=second`.

</details>

<details>
<summary><b>Tests</b></summary>
<br>

```
cargo test --locked --manifest-path crates/seal/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib
cargo test --locked --manifest-path src-tauri/Cargo.toml clipboard::tests -- --ignored --test-threads=1   # real clipboard checks
```

Tests only ever use synthetic keys. On Linux the real clipboard checks need `DISPLAY` and `xclip`. On macOS they use `pbcopy` and `pbpaste` and replace what's on your clipboard; `cargo test --manifest-path src-tauri/Cargo.toml os::macos -- --ignored --test-threads=1` also runs the Keychain check.

The typing integration test needs an isolated X server and Python GTK3 (never point it at your working desktop):

```bash
Xephyr :97 -screen 1024x768 -ac -noreset -nolisten tcp -no-host-grab
KEYHANDOFF_TEST_DISPLAY=:97 cargo test --manifest-path src-tauri/Cargo.toml x11_types_unicode -- --ignored
```

See [the typing implementation notes](docs/typing.md) for the native interface and Windows follow-up.

</details>

<details>
<summary><b>Release</b></summary>
<br>

Update the desktop Cargo version and lockfile, then add a matching [changelog](CHANGELOG.md) entry. The [release workflow](.github/workflows/release.yml) drafts the Windows installer, Linux packages, universal Mac disk image and app archive with SHA256SUMS. The owner verifies the artifacts and deploys the website separately. Automatic updates require offline signing. See [the release guide](docs/releasing.md).

</details>

<details>
<summary><b>The README's pictures</b></summary>
<br>

The banner and GIFs come from the website's own animations. Build the site (`npm run build` in `site/`), then run `node scripts/readme-media/record.mjs` from the repo root; it needs `ffmpeg` and Chromium.

</details>

### Documentation

- [Screen reference](docs/screens.png): regenerate with `node scripts/site-shots/board.mjs`
- [What it protects, and what it doesn't](docs/threats.md)
- [What works on which system](docs/parity.md)
- [Capture tests: the copy moment](docs/capture-tests.md)
- [Architecture](docs/architecture.md)
- [Sealing format and key storage](docs/sealing-format.md)
- [Design rules](docs/rules/keyhandoff.md)

<br>

## License

KeyHandoff is free and open source under the [Apache License 2.0](LICENSE): use it, change it and ship it, at work or anywhere else. The sealing library, [`crates/seal`](crates/seal), is under the same license.

Forks keep the [NOTICE](NOTICE) file, which credits the original. "KeyHandoff" and its logo are trademarks, so a fork needs its own name and logo: see [TRADEMARKS.md](TRADEMARKS.md).

Copyright © 2026 Spencer Nunamaker. Outside contributions aren't being accepted right now.

To report a security problem, see [SECURITY.md](SECURITY.md).

<br>

<p align="center">
  <a href="https://keyhandoff.dev"><img src="site/public/icon.png" alt="" width="40"></a>
  <br>
  <sub>Made by <a href="https://strangesystems.dev">strange systems</a></sub>
</p>
