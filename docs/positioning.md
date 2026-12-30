# KeyHandoff positioning

Approved 2026-12-29 · Ishoo North Star v6 · applies to the website, GitHub, demos, release writing and product decisions.

## The promise

**API keys without the copy-paste.**

Keep your secrets on your computer. Send them to teammates. Let your code use them. Decide when AI agents get access.

Free and open source. No account. No server to run.

Call KeyHandoff **the open-source API key manager**. Use “secrets manager” for discovery and technical context. The desktop app also handles other secrets. Lead with the concrete case of a person getting a project running. Use “Download KeyHandoff” and “See how it works” as the two homepage actions.

## What should earn an installation?

Personal utility earns the first installation. Sharing earns the next one. Someone on their own can take a project off plaintext .env values, run it with references and repeat the run tomorrow. When a colleague asks for a key, “Just send it with KeyHandoff” should be a natural answer. Make human steps accessible without terminal experience. A handoff ends with working code.

The ambition is a familiar everyday utility that knows what to do with a key. If someone has to leave the product to paste a value into chat, source or an agent prompt, document the obstacle. Treat compatibility, recovery and understandable permission requests as product features. Keep working without AI, an account, a hosted vault or a required administrator.

## Show one key’s journey

Use the same synthetic Stripe test key throughout. Keep the app’s black glass, pearl accent, monolith and Geist type. Show actions and consequences, with a static equivalent and motion controls. Keep technical detail one click away.

1. **Keep.** “Get the secrets out of your .env.” Ben saves a test key locally. Show the value replaced by a handoff:Stripe reference. For a newly issued key, Safe Copy is armed before copying.
2. **Send.** “Send an API key without pasting it in chat.” Both people install the app. Ann sends her card, Ben verifies it and sends a sealed file through their existing chat. Ann opens it and keeps the key.
3. **Use.** Ann connects the reference to her local key and runs the project. Make the difference between a reference on disk and runtime delivery clear.
4. **Control.** “Let AI write your code. You decide when it gets your keys.” Claude Code requests a Node test run. Show the command, project, key, delivery mode and Allow once. End on the passing test. One API key, two developers, zero keys pasted into chat or code.
5. **Replace.** Show the next day. Remove a departing teammate, rotate at the provider and distribute the replacement to remaining members. Preserve the old setup until the user confirms a switch.

## Editorial boundaries

- Write public copy in plain language, following ISO 24495-1:2023. Use full sentences that name the thing: say what is stored, what is sent and who can open it. Avoid clipped fragments such as “Sent sealed.”
- “Without the copy-paste” describes the workflow. A first capture can involve one copy. Avoid universal clipboard or history guarantees.
- A file opens once under normal use. A recipient can retain the key. Revoking a permission or excluding a member stops future access through that path. It cannot retract delivered credentials.
- Say what the program gets before approval. Stand-ins depend on the runtime and platform. Real-value delivery can expose a key to the program. Session grants may cover multiple commands. Never promise absolute isolation.
- “No server to run” describes the local product. People can use existing cloud chat or shared folders. Update checks and provider calls still use the network.
- Keep historical releases accurate. Check current claims against [security limits](threats.md), [platform evidence](parity.md) and the shipping manual. Separate aspirations from available behavior. Avoid exclusivity and untested comparisons.
- For a launch, lead with “KeyHandoff – Keep, share and use API keys without a server.” For a short sharing demo, open with “I got tired of sending API keys over Teams, so I built this.”

## Check the message

Can a new visitor explain what they can do alone, what Ann must install, where the key goes and who can use it next? Can they run a project without a second user? Can they tell a real-value grant from a stand-in before consenting? Verify on the supported platforms before expanding a claim.

