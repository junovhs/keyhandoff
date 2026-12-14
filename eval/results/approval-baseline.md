# AUTH-01 approval baseline

The Windows shell running under Codex desktop had this normalized ancestry:
`pwsh.exe → codex.exe app-server → ChatGPT.exe → ChatGPT.exe → sihost.exe → svchost.exe → services.exe`.
The classifier replay returned agent **Codex**, dedicated CLI **false**, and
unattended origin **a Windows service or scheduled task** for that same
interactive launch. The unattended explanation took precedence in the approval
view. AUTH-06 should keep the agent label and remove the unattended origin from
this fixture. The approval replay also records the one-request behavior when
both classifications are present.

Each number below counts approval requests, in the order of the actions listed.
The Windows runs used temporary vaults and synthetic credentials. The choice
labels come from the approval view and the counts come from the headless approval
tests.

| Windows lane | Origin and choices | Scope and observed prompts |
| --- | --- | --- |
| Desktop Codex | Codex plus Windows service or scheduled task. Deny / Allow once. | One request. First command, exact repeat and same command in a sibling repository each prompted (**1 / 1 / 1**). The classifier used the captured ancestry and the approval test replayed its result. |
| Dedicated Codex CLI | Codex with a verified dedicated process in the runner harness. Deny / Allow once / Allow for 30 minutes / Allow only this command for 30 min. | Session grant covers the verified process, folder and approved keys. First command and two changed commands in one session prompted **1 / 0 / 0**. Another process, sibling folder and newly requested key each prompted **1**. Exact-command approval prompted **1 / 0 / 1** for first, identical and edited commands. The harness used a console process in place of the live CLI. |
| Node loader under desktop Codex | Codex ancestry over the local key pipe. Deny / Allow once. | One request, with no verified runner session. The first and identical second request prompted **1 / 1**. This loader test overrides unattended classification to exercise the agent-only path. |
| Interactive shell command policy | Interactive, with no agent. Deny / Allow once / Always allow. | A lasting grant covers the requesting program, command, folder and approved keys. First request and exact repeat after Always allow prompted **1 / 0**. Changing folders prompted **1**. The test supplies an interactive peer. |
| Task Scheduler policy | Windows Task Scheduler in the ancestry fixture and the unattended approval replay. Deny / Allow once initially. An existing interactive approval can offer Allow in the background. | First unattended request prompted **1**. After a personal approval of the same command, extending it to the background prompted **1** and the next matching unattended request prompted **0**. The grant covers the exact command, folder and approved keys. |

## Live lanes for AUTH-05

| Lane | Evidence still needed |
| --- | --- |
| Windows desktop, dedicated CLI, loader and shell | Repeat the matrix through the live approval window, using disposable sibling repositories and a synthetic vault. The desktop ancestry was sampled live. The UI was checked in source and the prompt counts were measured headlessly. |
| Windows timer | Run a disposable Task Scheduler fixture through setup, repeated launches and removal. The recorded counts come from an injected scheduler origin. |
| Linux desktop, dedicated CLI, loader, shell and timer | Run all five lanes on a Linux host. This Windows host had no registered WSL distribution. Linux's cron and systemd classifiers exist in the suite, but Linux prompt counts are unmeasured in this baseline. |

From the repository root, run the focused checks with:

```text
cargo test --manifest-path src-tauri/Cargo.toml --locked --lib -- codex_desktop session_grants_follow_the_runner node_loader_gets_the_key programs_get_only_the_keys a_background_approval_covers unattended_launch an_agent_cannot_get_or_use --test-threads=1
```
