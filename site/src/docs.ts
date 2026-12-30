import { readFileSync } from "node:fs";
import { defineDocs, defineFacts } from "dopedocs";
import { reference } from "./reference-docs.ts";

/** The Strange Systems glyph, for the maker card: the same vectors No Ceremony's uses. */
const STRANGE_SYSTEMS = `<svg viewBox="0 0 505 474" xmlns="http://www.w3.org/2000/svg" fill="currentColor">
  <path d="M0,0 L0,411.878 L216.914,411.878 L216.914,350.713 L62.937,350.713 L62.937,61.163 L216.914,61.163 L216.914,0 Z" />
  <path d="M216.914,153.657 L288.081,122.522 L288.081,319.256 L216.914,350.391 Z" />
  <path d="M505,61.503 L505,473.381 L288.081,473.381 L288.081,412.216 L442.058,412.216 L442.058,122.666 L288.081,122.666 L288.081,61.503 Z" />
</svg>`;

const GITHUB = "https://github.com/junovhs/keyhandoff";
const REVIEWED = "2026-12-29";
const manifest = readFileSync(new URL("../../src-tauri/Cargo.toml", import.meta.url), "utf8");
const version = manifest.match(/^version\s*=\s*"(\d+\.\d+\.\d+)"/m)?.[1];
if (!version) throw new Error("No desktop version for the KeyHandoff manual");

// Derive numeric product facts at build time. Fail closed if a constant
// changes representation so the manual cannot silently keep an old value.
const rust = (file: string) => readFileSync(new URL("../../src-tauri/src/" + file, import.meta.url), "utf8");
const core = rust("core.rs");
const slots = rust("slots.rs");
function setting(source: string, name: string) {
  const line = source.split("\n").find((s) => s.includes("const " + name + ":"));
  const match = line?.match(/=\s*(?:Duration::from_secs\()?(\d+)\)?;/);
  if (!match) throw new Error("Check the manual against " + name);
  return Number(match[1]);
}
const wait = setting(rust("lib.rs"), "UNLOCK_WAIT");
export const docs = defineDocs({
  entity: {
    name: "KeyHandoff",
    url: "https://keyhandoff.dev",
    legalName: "Strange Systems",
    notToBeConfusedWith: ["Other products and services named KeyHandoff or Key Handoff"],
  },
  identity: { name: "KeyHandoff", version, channel: "Pre-release", maker: { name: "Strange Systems", href: "#strange-systems" } },
  title: "User manual",
  lead: "KeyHandoff is a free, open-source desktop app that stores your API keys, sends them to teammates and controls which programs can use them.",
  facts: defineFacts({
    platforms: { value: "Windows, macOS 10.15 or later, and Linux (X11)", reviewed: REVIEWED },
    status: { value: "pre-release software and has not had an independent security audit", reviewed: REVIEWED },
    network: { value: "no hosted vault, accounts or telemetry. It checks GitHub for updates and can use the local network for Nearby sharing", reviewed: REVIEWED },
    cardLocks: { value: String(setting(core, "CARD_LOCKS")), reviewed: REVIEWED },
    cardLife: { value: "180 days", reviewed: REVIEWED },
    safeCopyTime: { value: setting(core, "ARM_TIMEOUT") + " seconds", reviewed: REVIEWED },
    programWait: { value: setting(core, "PROGRAM_TIMEOUT") + " seconds", reviewed: REVIEWED },
    unlockWait: { value: wait % 60 === 0 ? wait / 60 + " minutes" : wait + " seconds", reviewed: REVIEWED },
    minPassphrase: { value: setting(slots, "MIN_PASSPHRASE") + " characters", reviewed: REVIEWED },
    minPin: { value: setting(slots, "MIN_PIN") + " characters", reviewed: REVIEWED },
    suggested: { value: "five random words from the EFF long list, about 64 bits", reviewed: REVIEWED },
  }),
  sections: [
    // ------------------------------------------------------------------ manual
    {
      id: "manual",
      title: "User manual",
      landing: {
        id: "user-manual",
        title: "What KeyHandoff does",
        question: "What does KeyHandoff do?",
        answer: "An API key is a password that lets a program use a service such as Stripe or OpenAI. KeyHandoff stores those keys in encrypted form on your own computer, so they do not have to sit in project files or chat messages.",
        blocks: [
          { kind: "p", text: "You can use KeyHandoff to do three things:" },
          {
            kind: "steps",
            items: [
              { title: "Store your keys", text: "Save a key by hand, or import the keys from a project's `.env` file. KeyHandoff encrypts each key and replaces it in the file with a reference, such as `handoff:Stripe`." },
              { title: "Send a key to a teammate", text: "KeyHandoff makes an encrypted file that only your teammate's computer can open. You can send that file by email, in a chat app or in any other way. Your teammate needs KeyHandoff too." },
              { title: "Decide which programs can use a key", text: "When a program or an AI agent needs a key, KeyHandoff shows you the command and the key it wants. The program gets access only if you approve it." },
            ],
          },
          { kind: "p", text: "You do not need an account, and there is no KeyHandoff server that holds your keys." },
          { kind: "callout", tone: "warn", text: "KeyHandoff is {fact:status}. Use it with test keys for now." },
          {
            kind: "cards",
            items: [
              { title: "Getting started", text: "What KeyHandoff is, how to build it, and the first start.", href: "/docs/what-is-it/", label: "Start" },
              { title: "Sharing keys", text: "Sending a key, keeping one, teammates and teams.", href: "/docs/how-it-works/", label: "Share" },
              { title: "Your keys", text: "Adding your own keys, Safe Copy, and keep times.", href: "/docs/add-a-key/", label: "Keep" },
              { title: "Keys in your code", text: "Pointers in .env, the loaders, and allowing programs.", href: "/docs/env-pointers/", label: "Code" },
              { title: "Scheduled jobs", text: "Review a job without running it and control locked access.", href: "/docs/automations/", label: "Automate" },
              { title: "Activity", text: "Check who asked, what was approved and how a run ended.", href: "/docs/activity/", label: "Review" },
              { title: "Locking", text: "Passphrases, PINs and remembering this computer.", href: "/docs/locking/", label: "Lock" },
              { title: "Help", text: "When something goes wrong, and what KeyHandoff can't do.", href: "/docs/troubleshooting/", label: "Help" },
            ],
          },
        ],
      },
      children: [
        {
          id: "manual-start",
          title: "Getting started",
          children: [
            {
              id: "what-is-it",
              title: "What is KeyHandoff?",
              question: "What is KeyHandoff?",
              answer: "KeyHandoff is a free, open-source app that encrypts your API keys on your computer, sends them to teammates in encrypted files and asks you before a program uses one. It has {fact:network}.",
              blocks: [
                { kind: "p", text: "Start with your own project. Import a `.env` file and replace secret values with references to your local vault. Review the command and delivery mode when a program asks for access." },
                { kind: "p", text: "To share a key, both people install KeyHandoff. Get the recipient’s card and send back an encrypted file through chat or email. The recipient can keep the key after opening the file." },
                {
                  kind: "table",
                  head: ["Thing", "What it is", "Secret inside?"],
                  rows: [
                    ["Card (`KeyHandoff card - Ann.handoff`)", "Ann's public identity and {fact:cardLocks} one-time locks. Whoever has it can send Ann up to {fact:cardLocks} keys.", "No"],
                    ["Sealed key file (`Key for Ann.handoff`)", "The key, locked so only Ann's computer can open it, and only once.", "Yes, encrypted"],
                    ["Team key file (`Key for Platform.handoff`)", "One key, sealed separately for each member of a team.", "Yes, encrypted"],
                    ["Kept key", "An entry in your vault: its name and source, never its value.", "Stored encrypted"],
                  ],
                },
                { kind: "callout", tone: "warn", text: "KeyHandoff is {fact:status}. Use it with test keys for now." },
              ],
            },
            {
              id: "install",
              title: "Install",
              question: "How do I install KeyHandoff?",
              answer: "Get the Windows installer, universal macOS disk image or Linux package from the download section. If no signed update is available in the app, install the latest verified download over the existing app.",
              keywords: ["install", "build", "download", "update"],
              blocks: [
                { kind: "p", text: "Get the latest version from the [download section](https://keyhandoff.dev/#download) on the home page or from [GitHub releases](" + GITHUB + "/releases). KeyHandoff runs on {fact:platforms}." },
                {
                  kind: "steps",
                  items: [
                    { title: "Windows 10 or 11", text: "Save the x64 installer from the release page. Compare its `Get-FileHash` SHA-256 result with the matching line in SHA256SUMS. This build lacks Windows publisher signing. If the source or hash is unexpected, stop. Close KeyHandoff before upgrading and keep the same installation folder." },
                    { title: "macOS 10.15 or later", text: "Open `keyhandoff-…-macos-universal.dmg` and drag KeyHandoff to Applications. One app runs on Intel and Apple silicon Macs. The Mac app is new (beta) and isn't notarized yet, so macOS stops it the first time: open it once, then choose **System Settings → Privacy & Security → Open Anyway** (on macOS 14 or earlier, right-click it in Applications and choose **Open** instead)." },
                    { title: "Ubuntu, Debian and friends", text: "Run `sudo apt install ./keyhandoff-…-linux-amd64.deb`. It needs WebKitGTK 4.1, which apt installs with it." },
                    { title: "Other Linux", text: "Make `keyhandoff-…-linux-x86_64.AppImage` executable (`chmod +x`) and run it. KeyHandoff needs X11; Wayland isn't supported yet." },
                  ],
                },
                { kind: "p", text: "Double-clicking a `.handoff` file opens it in KeyHandoff with the Windows installer, the .deb and the Mac app. Check a download against the release's `SHA256SUMS` if you like." },
                { kind: "p", text: "**Upgrading.** Keep your recovery code and [make a backup](#backup) first. Do not delete the profile. After upgrading, open the same profile and unlock it once before scheduled jobs run. Update any copies of the Python or Node.js loaders in your projects separately." },
                { kind: "p", text: "**Automatic updates.** KeyHandoff checks GitHub at startup and every six hours. Manual downloads may appear first. The updater requires a published update manifest and a valid package signature and waits at least 48 hours after signing. A .deb installation requires confirmation." },
                { kind: "p", text: "**Firewall prompts.** A network permission prompt is separate from installation and key approvals. Nearby uses the local network. If you do not use Nearby, you can decline inbound access. Do not grant public network access just to use the local vault." },
                { kind: "p", text: "**From source:** install [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/), then run the commands below. A copy built from source never checks for updates." },
                { kind: "code", language: "sh", code: "git clone " + GITHUB + "\ncd keyhandoff\nnpm install\nnpm run tauri dev                     # run it\nnpm run tauri build -- --no-bundle    # just the binary\n" },
              ],
            },
            {
              id: "first-start",
              title: "First start",
              question: "What happens the first time I open KeyHandoff?",
              answer: "The first time it opens, KeyHandoff asks you to choose a passphrase, or take five suggested words, and shows a recovery code once to write down. The passphrase opens your keys from then on.",
              blocks: [
                {
                  kind: "steps",
                  items: [
                    { title: "Choose a passphrase", text: "At least {fact:minPassphrase}. **Suggest five** gives you {fact:suggested}, shown whole so you can learn or write them down. **Type my own** goes back to typing." },
                    { title: "Write down the recovery code", text: "Eight groups of four characters. It's the only way back in if you forget the passphrase, and it's shown this once. Keep it on paper, not on the computer." },
                    { title: "Start using it", text: "Your keys screen opens. From now on KeyHandoff starts locked and asks for the passphrase." },
                  ],
                },
                { kind: "p", text: "If you used KeyHandoff before it had a passphrase, the first start says **Lock your keys** instead: your existing keys move behind the new passphrase, and the old copy of the key that any program could read is deleted." },
                { kind: "callout", tone: "note", text: "Forget both the passphrase and the recovery code, and the keys can't be opened by anyone, you included. Replace them with the provider." },
              ],
            },
          ],
        },
        {
          id: "manual-sharing",
          title: "Sharing keys",
          children: [
            {
              id: "how-it-works",
              title: "How a handoff works",
              question: "How does KeyHandoff hand off a key?",
              answer: "In KeyHandoff, the sender picks the receiver from their teammates, picks a key already in their vault, and sends the sealed file KeyHandoff makes. The receiver opens it once to keep the key in their own vault.",
              blocks: [
                {
                  kind: "steps",
                  items: [
                    { title: "Pick a teammate", text: "Ben clicks **Send a key** and picks Ann from his list." },
                    { title: "Seal the key", text: "He picks the key from his saved keys. KeyHandoff seals it so only Ann's computer can open it, once, and he sends her the file." },
                    { title: "Keep", text: "Ann opens the file. The key goes into her vault, and every copy of the sealed file becomes permanently unreadable." },
                  ],
                },
                { kind: "p", text: "To be on Ben's list, Ann sends him her card once. That's [adding a teammate](#your-card), a separate one-time step." },
                { kind: "p", text: "Slack, Teams, email: anything that carries a file works, and the file only ever holds ciphertext. When a channel only takes text, paste the file's text instead; it repairs itself if the chat mangles it." },
              ],
            },
            {
              id: "your-card",
              title: "Add a teammate",
              question: "How do I add a teammate in KeyHandoff?",
              answer: "To be on someone's KeyHandoff list, send them your card once: a file with your computer's public identity and {fact:cardLocks} one-time locks. They open it, and from then on they can send you keys. It holds no secret.",
              blocks: [
                {
                  kind: "list",
                  items: [
                    "Click **Your card** at the bottom of the home screen. The file `KeyHandoff card - <your name>.handoff` goes on the clipboard; paste it into the chat.",
                    "Each copy is for one person. Click **Copy again** for the next person, so each gets fresh locks. Copied cards do not guarantee separate remaining sends across independent senders — if two people share one copy, sends can collide or run out early.",
                    "Your name on the card comes from **You are …** in the footer; click it to change it.",
                    "The card shows your computer's fingerprint, a short code. If it matters, read it to the other person so they can check the card is really yours.",
                    "Unused locks stop working after {fact:cardLife}.",
                  ],
                },
                { kind: "p", text: "**In the same room?** Both of you click **Add someone nearby** in Send a key, on the same network. Pick each other, and both screens show a six-digit code. If the codes match, click **Yes, add**: you're on each other's lists, and you can send keys straight across with Nearby. If they don't match, choose **No**: something on the network got in the middle." },
                { kind: "p", text: "**When someone sends you their card,** open it: double-click it, drop it on the window, or press Ctrl V in KeyHandoff. **Card added** shows their name and computer fingerprint, and they're on your Send a key list." },
                { kind: "p", text: "When someone opens your card, you become one of their contacts and they see how many keys they can still send you. Spent card locks stay spent across reimport, refresh and restart: reimporting an older or previously used card never resets remaining sends. Cards brought back from a [backup](#backup) are flagged as uncertain until a fresh card arrives. When two or fewer sends are left — or when a card is uncertain — Send a key marks the contact in amber, on their row and on any team they're in, and the send that uses the last lock says to ask for a fresh card." },
                { kind: "p", text: "**To forget a contact,** point at them in Send a key, click the cross and then **Forget for good?**. Their locks go and they come off your teams; a team left with nobody goes too. Keys you already sent them stay with them." },
              ],
            },
            {
              id: "send-a-key",
              title: "Send a key",
              question: "How do I send someone a key with KeyHandoff?",
              answer: "In KeyHandoff, click Send a key, pick the teammate, then pick one of your saved keys. KeyHandoff seals it for them and gives you the file to send. Nothing is copied from anywhere.",
              blocks: [
                {
                  kind: "steps",
                  items: [
                    { title: "Pick them", text: "Click **Send a key** and choose the person, or a team. Not on your list yet? [Add them as a teammate](#your-card) first." },
                    { title: "Pick the key", text: "Choose one of your saved keys. The window shows **Sealed** and the file `Key for <name>.handoff`." },
                    { title: "Send the file", text: "Click **Copy** and paste it into the chat. When you close the window, the sealed file is deleted; your own saved key stays in your keys." },
                  ],
                },
                { kind: "p", text: "Only keys you've saved can be sent. To save one, use [Add a key](#add-a-key). Failed sends do not burn card locks before the sealed file is written, and once a lock is spent it stays spent across reimport, refresh and restart." },
                { kind: "p", text: "**On the same network?** Click **Find people on this network** in Send a key. Contacts whose KeyHandoff is open with Nearby on show **Nearby**, and the Sealed screen offers **Send to Ann's computer**: the key goes straight there, with no file in the chat. Only people on your list can send you keys this way. Nearby stops when KeyHandoff locks." },
                { kind: "callout", tone: "note", text: "Opening a card trusts the channel it came through. If someone else can post as that person, check the computer fingerprint with them before you send anything." },
              ],
            },
            {
              id: "receive",
              title: "Receive and keep a key",
              question: "How do I open a key someone sent me in KeyHandoff?",
              answer: "Open the sealed file: double-click it, drop it on the KeyHandoff window, or press Ctrl V there. Choose how long to keep the key. Receipts commit durably before the one-time lock is destroyed, and once accepted the file can never be opened again.",
              blocks: [
                { kind: "p", text: "The window shows who sent it and the key's name, then asks how long to keep it: **Use once**, **Keep 30 days** or **Keep forever**. Your last choice is the default next time. See [Keep times](#keep-times)." },
                { kind: "p", text: "**Crash-safe receipt.** Opening a one-time handoff — whether a single key, a team bundle or a Nearby transfer — commits durably through an encrypted local write-ahead log before destroying the one-time lock. If a write is interrupted or the app crashes mid-receipt, reopening leaves either a retryable handoff or one durable copy in your vault, with no silent loss or duplicates." },
                { kind: "p", text: "Once committed, the lock it was sealed to is destroyed for good, so the copy still sitting in the chat is useless. Opening it a second time says it was already accepted." },
                { kind: "p", text: "If KeyHandoff is locked when you open a file, it opens right after you unlock." },
              ],
            },
            {
              id: "teams",
              title: "Teams",
              question: "How do teams work in KeyHandoff?",
              answer: "A KeyHandoff team is a named group of your contacts. Sending a saved key to a team seals a separate copy for each member in one file and links your key to that team's immutable identity. Welcome lets you review the recipient and exact keys before sealing a bundle for a newcomer.",
              blocks: [
                {
                  kind: "list",
                  items: [
                    "In **Send a key**, click **New team**, name it and tick the people. Everyone on it must have sent you their card.",
                    "Pick the team in Send a key to share a key with everyone at once. Each member opens their own copy, once.",
                    "**Edit** a team to change its people. Click **Welcome** next to a member to review the exact recipient (including their computer fingerprint and remaining sends) and the exact list of keys before clicking **Seal welcome**.",
                    "Keys from a team are filed under its name in your keys.",
                  ],
                },
                { kind: "p", text: "**Bound to team identity, not display name.** Welcome selects keys by each team's immutable team identity rather than its display name, so recreating, renaming or duplicating a team name cannot pull in another team's keys. Incoming bundles and [folder teams](#team-folders) that happen to share the same display name stay isolated." },
                { kind: "p", text: "**Older name-only entries.** If you have legacy name-only keys from an earlier version that match a team's display name, Welcome pauses for that team until you explicitly relink each ambiguous entry to the team or choose **Keep unlinked**. Nothing is deleted or lost." },
                { kind: "p", text: "There's no server, so a team lives on each person's computer. Anyone can set up the same team to share with it. Taking someone off a team stops new keys, but keys they already have stay with them: replace those with the provider." },
              ],
            },
            {
              id: "team-folders",
              title: "Team folders",
              question: "How do I keep a team's keys in sync with KeyHandoff?",
              answer: "Keep the team in a folder everyone already syncs, like Dropbox, Google Drive, OneDrive, a repo or a network share. Members join from the invite in the folder, team keys reach them through it, and when you replace a key, everyone gets the new one and their programs keep working.",
              blocks: [
                {
                  kind: "steps",
                  items: [
                    { title: "Make the team", text: "In **Send a key**, click **New team**, then **Keep it in a shared folder** and pick the folder. KeyHandoff puts `invite.handoff` in it." },
                    { title: "People join", text: "Each person opens `invite.handoff` in their copy of the folder and clicks **Join**. You see **Ann wants to join** in Send a key, with her computer's fingerprint; click **Add**." },
                    { title: "Share keys", text: "Pick the team in Send a key, then a saved key. Everyone on the team gets it the next time their KeyHandoff sees the folder." },
                    { title: "Rotate", text: "Made a new key with the provider? Click **Replace** on the old one and add the new value [the way you add any key](#add-a-key). Everyone's copy updates under the same name, so `.env` pointers and allowed programs keep working." },
                  ],
                },
                { kind: "p", text: "**Taking someone off.** In Send a key, click the cross next to them, then **Take off**. Removals persist safely even if you remove the last member or remove someone while the folder is offline: the pending removal saves locally and flushes automatically when the folder reconnects. They get nothing new from the team, and you see the team keys they had. Replace each with the provider, then click **Replace** on it; it leaves the list and everyone still on the team gets the new one. Their KeyHandoff says they were taken off." },
                { kind: "p", text: "**Restoring a backup and folder conflicts.** Restoring a backup quarantines keeper folder teams (separately from program approvals) so a restored vault cannot publish new or rotated keys to someone who was removed after the backup. Missing, stale, divergent or sync-conflicted folders also block publishing and pause the keeper. To resume, reconcile current membership against the verified `team.handoff` in the folder — candidates start unchecked by default so you opt in only people who should remain, and an equal-version match requires explicit confirmation — or choose **Start a safe new team / Retire** to retire the local entry and create a new team in a clean folder." },
                { kind: "callout", tone: "warn", text: "Removing a member or reconciling a team stops future keys, not values already disclosed. Previously disclosed provider credentials still need rotation with the provider." },
                { kind: "p", text: "KeyHandoff never syncs anything itself; the folder's own app does. Everything in the folder is sealed: who's on the team and when it changed is visible, never the keys or their names. Only the person who made the team can add people or change its keys, and nobody joins until they're added." },
              ],
            },
          ],
        },
        {
          id: "manual-keys",
          title: "Your keys",
          children: [
            {
              id: "add-a-key",
              title: "Add a key of your own",
              question: "How do I add my own key to KeyHandoff?",
              answer: "Click Add a key, copy the key on the provider's page, then name it and choose how long to keep it. No files are involved, and KeyHandoff never shows the key.",
              blocks: [
                { kind: "p", text: "This is how a key gets into KeyHandoff in the first place. Once it's saved, you can [send it](#send-a-key) to anyone on your list without copying it again." },
                { kind: "p", text: "Each key's name is unique, and that name is what a `.env` pointer uses. See [Pointers in .env](#env-pointers)." },
              ],
            },
            {
              id: "import-env",
              title: "Import a .env file",
              question: "How do I move the keys in a .env file into KeyHandoff?",
              answer: "Click Import .env, pick the file, tick the variables that are keys and click Seal. KeyHandoff keeps those values and rewrites their lines as handoff: pointers. Nothing passes through the clipboard.",
              keywords: ["import", "dotenv", ".env", "migrate", "move keys"],
              blocks: [
                { kind: "compare", before: { title: ".env before", text: "`DIALPAD_API_KEY=dp_7Qm2vX9kLw4Tz`" }, after: { title: ".env after Import", text: "`DIALPAD_API_KEY=handoff:DIALPAD_API_KEY`" } },
                { kind: "p", text: "Review the selected variable names. An existing matching value reuses its kept key. Unticked lines stay intact. A trailing comment on a replaced assignment is removed with that assignment." },
                { kind: "p", text: "Use UTF-8 without a byte order mark. Keep one complete assignment per line. Remove duplicates, including empty or exported overrides. On Windows, case variants count as the same name. Multiline values are unsupported. Fix flagged lines and reopen the file if it changed during review." },
                { kind: "callout", tone: "warn", text: "Imported with an older version? Check locally for leftover duplicate assignments and fragments of multiline values. Upgrading does not rewrite old project files. Rotate a value if it reached someone who should not have it." },
                { kind: "p", text: "Your programs then get the keys from their environment, through `keyhandoff run` or a loader. Code that reads the value straight from the file gets the pointer instead: see [Code that reads .env itself](#reads-env-file)." },
                { kind: "callout", tone: "warn", text: "Old copies of the file still hold the keys: git history, backups, your editor's undo. If a key was ever committed, rotate it with the provider and click **Replace**." },
              ],
            },
            {
              id: "safe-copy",
              title: "Safe Copy",
              question: "When does KeyHandoff read my clipboard?",
              answer: "KeyHandoff's Safe Copy reads the clipboard only after you ask it to. It catches one item, then switches off, or times out after {fact:safeCopyTime}.",
              blocks: [
                { kind: "p", text: "Nothing watches the clipboard the rest of the time. After a catch, KeyHandoff wipes the clipboard and removes the copy from clipboard history where the system allows it. While Safe Copy is on, the window stays above other apps so you can copy from them." },
                {
                  kind: "list",
                  items: [
                    "**Clipboard apps.** When it turns on, Safe Copy names known clipboard managers that are running, such as Ditto, CopyQ, Maccy or Paste, since they can store the key as you copy it. Close them first.",
                    "**Something read your clipboard.** On Linux, KeyHandoff puts harmless bait on the clipboard while it listens. If another program reads it, you're warned before you copy. Windows and macOS will follow.",
                    "**Time ran out.** Nothing was copied within {fact:safeCopyTime}. Click **Try again**.",
                  ],
                },
                { kind: "callout", tone: "warn", text: "From your copy until the wipe, the key is on the system clipboard. A program watching the clipboard can read it in that moment. On Linux (X11) it always can. See [What it protects](#limits)." },
              ],
            },
            {
              id: "keep-times",
              title: "Keep times and your list",
              question: "How long does KeyHandoff keep a key?",
              answer: "KeyHandoff keeps each key Once (destroyed after a program first uses it), for 30 days, or until you remove it. You choose when you accept or add it, and can change it on the key's row.",
              blocks: [
                {
                  kind: "table",
                  head: ["Choice", "What happens"],
                  rows: [
                    ["Use once", "Destroyed after a program first gets it."],
                    ["Keep 30 days", "Destroyed automatically after 30 days."],
                    ["Keep forever", "Kept until you remove it."],
                  ],
                },
                { kind: "p", text: "Once you have six or more keys, the list gets a search box (type anywhere, or press `/` or Ctrl F), filters for **Shared**, **Yours** and **Expiring**, and a sort order. To remove a key, click the × on its row, then **Forget for good?** to confirm." },
              ],
            },
          ],
        },
        {
          id: "manual-code",
          title: "Keys in your code",
          children: [
            {
              id: "env-pointers",
              title: "Pointers in .env",
              question: "How do I use a KeyHandoff key in my .env file?",
              answer: "Put a pointer in .env instead of the key, like DIALPAD_API_KEY=handoff:Dialpad. A one-line loader in your program asks KeyHandoff for the key at startup. A search of your files then finds a pointer, not a key.",
              blocks: [
                { kind: "compare", before: { title: ".env today", text: "`DIALPAD_API_KEY=dp_7Qm2vX9kLw4Tz`" }, after: { title: ".env with KeyHandoff", text: "`DIALPAD_API_KEY=handoff:Dialpad`" } },
                { kind: "p", text: "**Copy .env line** on a key's row puts that line on the clipboard, with a variable name made from the key's name; rename the variable if your code expects another. The name after `handoff:` matches a kept key, ignoring case." },
              ],
            },
            {
              id: "loaders",
              title: "Python and Node.js loaders",
              question: "How does my program get a key from KeyHandoff?",
              answer: "Copy KeyHandoff's loader file next to your script and call it once at startup: keyhandoff_env.load() in Python, await load() in Node.js. It fills every handoff: pointer in the environment; your code reads os.environ or process.env as before.",
              blocks: [
                { kind: "p", text: "Replace older loader copies in your project when updating. Both loaders put real values into the process environment. A variable already present there wins, including a pointer. A missing default .env is optional. If you pass a path, the file must be readable." },
                {
                  kind: "tabs",
                  label: "Language",
                  group: "language",
                  panes: [
                    { key: "python", label: "Python", blocks: [
                      { kind: "p", text: "Copy [keyhandoff_env.py](" + GITHUB + "/blob/main/loaders/keyhandoff_env.py) next to your script. Standard library only." },
                      { kind: "code", language: "python", code: "import os\nimport keyhandoff_env\n\nkeyhandoff_env.load()          # after load_dotenv(), if you use it\napi_key = os.environ[\"DIALPAD_API_KEY\"]\n" },
                    ] },
                    { key: "node", label: "Node.js", blocks: [
                      { kind: "p", text: "Copy [keyhandoff_env.mjs](" + GITHUB + "/blob/main/loaders/keyhandoff_env.mjs) next to your script. No dependencies." },
                      { kind: "code", language: "js", code: "import { load } from \"./keyhandoff_env.mjs\";\n\nawait load();                  // after dotenv, if you use it\nconst apiKey = process.env.DIALPAD_API_KEY;\n" },
                    ] },
                  ],
                },
                { kind: "p", text: "The loader asks the running app for every pointed-to key at once, over a local socket (a named pipe on Windows), and sets the variables inside your program. Nothing is written to disk. It runs inside your program rather than launching it with the key, because a program's starting environment can be read by other programs running as you." },
                { kind: "p", text: "For another profile, pass it or set `KEYHANDOFF_PROFILE`. If KeyHandoff is locked, its window comes forward and the loader waits up to {fact:unlockWait} for you to unlock." },
                { kind: "p", text: "Once the keys are loaded, a key your program prints shows as `[KeyHandoff: Dialpad hidden]`, whether it's printed plain, base64, hex, URL-encoded or backwards. In Python that covers everything the process and the programs it starts write to the terminal; in Node.js, what goes through `process.stdout` and `process.stderr`. Pass `mask=False` (Python) or `{ mask: false }` (Node.js) to turn it off." },
                { kind: "callout", tone: "note", text: "Python and JavaScript strings can't be wiped, so the value stays in your program's memory until it exits." },
                { kind: "p", text: "Every parameter, return value and error is in the developer reference: [Python](#py-load), [Node.js](#js-load), and [the socket protocol](#socket-endpoint) for other languages." },
              ],
            },
            {
              id: "keyhandoff-run",
              title: "keyhandoff run",
              question: "How do I give a key to a program without changing its code?",
              answer: "Run keyhandoff run -- python report.py to resolve project and inherited pointers. Review the command, working folder and every requested key. Only approve programs you trust.",
              keywords: ["run", "--repeat", "Codex", "Claude Desktop", "cli", "command", "any language", "op run", "doppler run"],
              blocks: [
                { kind: "code", language: "sh", code: "keyhandoff run -- python report.py\nkeyhandoff run -- npm test\nkeyhandoff run --profile work -- node server.js\n" },
                { kind: "p", text: "An optional `--env FILE` goes before `--`. An unreadable explicit file stops the run. An absent default .env is fine. Existing environment variables win, even if they are pointers. The runner asks for every distinct matching key. Use a clean environment and a dedicated file for a job that needs fewer keys." },
                { kind: "p", text: "On Windows the installer puts `keyhandoff` on PATH. Open a new terminal after installing." },
                { kind: "p", text: "On macOS, KeyHandoff links the `keyhandoff` command into `/usr/local/bin` when it can write there. On a Mac without that folder (no Homebrew), run `sudo mkdir -p /usr/local/bin && sudo ln -sf /Applications/KeyHandoff.app/Contents/MacOS/keyhandoff /usr/local/bin/keyhandoff` once." },
                { kind: "p", text: "By default, it works for any language and any tool: nothing in your project needs to change beyond the `.env` pointers. The approval is for that exact command: the program, its arguments, and the contents of the files it names. Edit the script, or run something else with the same interpreter, and KeyHandoff asks again." },
                { kind: "p", text: "**Repeat a Python script on Windows.** With `--repeat`, open a new, empty folder in the **Code** tab of Claude Desktop or in Codex desktop. For Codex, ask for a dedicated interactive terminal and keep it open. Use a disposable KeyHandoff key named `Demo` with a fake value. Make sure the terminal inherits no pointers and has no existing `KH_DEMO` variable. Ask the agent to run these PowerShell commands." },
                { kind: "code", language: "powershell", code: `'KH_DEMO=handoff:Demo' | Set-Content -Encoding ascii .env
'import os', 'print("Demo loaded", bool(os.environ["KH_DEMO"]))' | Set-Content -Encoding ascii script.py
keyhandoff run --repeat -- python script.py` },
                { kind: "p", text: "Use one script with no Python flags or extra arguments. The script cannot read terminal input. Check the folder, command and keys in KeyHandoff. Choose **Allow reruns with edits for 30 min** only if you trust everyone who can edit the script or its dependencies. Python receives real key values. Edits by anyone can expose them. In Claude, any chat or tool sharing the same worker and session ID can rerun the script. KeyHandoff cannot verify chat boundaries. In Codex, anyone controlling the terminal can request a run." },
                { kind: "p", text: "**Claude Desktop.** After you see `Demo loaded True`, ask Claude to change the message and run `keyhandoff run --repeat -- python script.py` again. Each command runs once and exits. Edits alone do nothing. A different worker, session ID, folder, command or key mapping needs fresh approval. If KeyHandoff cannot verify the Code tab worker, omit `--repeat` for a normal run and expect another prompt after edits." },
                { kind: "p", text: "**Codex desktop.** After the first run prints `Demo loaded True`, ask Codex to change the message and rerun. Codex sends the fresh `run <challenge>` line printed after each exit, followed by Enter, in that same terminal. Edits alone do nothing. Ask Codex to send `quit` and Enter there to stop. Approval covers only this runner, folder, command and key mapping. Other commands and new runners need separate approval, even in the same chat." },
                { kind: "p", text: "**Stop access in either app.** Reruns do not extend the 30 minutes. To end access early, lock KeyHandoff or choose **Review access** then **Revoke access**. This cannot take keys back from a running program. After expiry, locking or revocation, unlock if needed and approve a new request to continue." },
                { kind: "p", text: "To approve a new scheduled Windows task separately, choose **Automations** → **Review and approve** → **Always allow in the background**, and select **Allow while locked** only if you want the task to run while locked." },
                { kind: "p", text: "Everything the command and the programs it starts print to the terminal passes through KeyHandoff on the way, so a key printed plain, base64, hex, URL-encoded or backwards shows as `[KeyHandoff: Stripe hidden]`." },
                { kind: "p", text: "**Stand-ins.** With a supported runtime and a configured server, KeyHandoff can give the program a temporary value and substitute the real key inside a verified TLS connection. An incomplete provider key can stop a protected run. Check the stored value with the provider instead of removing its server restriction." },
                { kind: "p", text: "**Direct delivery.** Loaders, PowerShell and other unsupported programs can receive actual keys. They can send those values anywhere. Output masking reduces accidental disclosure but cannot control what a program writes to files or sends over the network." },
                { kind: "p", text: "Stand-in coverage depends on the runtime and platform. Node.js has a dedicated hook. On Linux, the system OpenSSL hook also covers compatible clients. Check the [platform guide](" + GITHUB + "/blob/main/docs/parity.md) before relying on a particular client." },
                { kind: "p", text: "**On Windows and macOS**, stand-ins work for Node.js programs (`node`, `npm`, `npx`, `pnpm`, `yarn`, `tsx`). Other programs, Python included, receive the real key. Output filtering cannot stop a program from saving or transmitting it. On macOS, System Integrity Protection keeps the hook out of Apple's own programs, such as `/usr/bin/python3` and `curl`." },
                { kind: "p", text: "`--env` picks another file than `.env`, and `--profile` another profile. The command's exit code is passed back." },
                { kind: "callout", tone: "note", text: "Your program has to read the key from its environment. Code that opens `.env` and reads the value itself gets `handoff:Stripe` instead. See [Code that reads .env itself](#reads-env-file)." },
              ],
            },
            {
              id: "reads-env-file",
              title: "Code that reads .env itself",
              question: "Why does my program get handoff:… instead of the key?",
              answer: "KeyHandoff puts keys in your program's environment, not in the .env file, which only holds the pointer. Code that reads the value straight from the file gets the pointer text. Make it use the environment's value when one is set and the file's otherwise. Most .env libraries already work that way.",
              keywords: ["dotenv", "dotenv_values", "override", "env_file", "pointer", "handoff:", "invalid key", "401"],
              blocks: [
                {
                  kind: "table",
                  head: ["How the code reads .env", "Under KeyHandoff"],
                  rows: [
                    ["`load_dotenv()` (python-dotenv), `dotenv` / `dotenv/config` (Node.js), `node --env-file`", "Works. A variable already set in the environment wins."],
                    ["Vite, Next.js and other frameworks that load .env for you", "Works, for the same reason."],
                    ["`load_dotenv(override=True)`, `dotenv.config({ override: true })`", "Gets the pointer: the file overwrites the key."],
                    ["`dotenv_values()`, `dotenv.parse()`, or your own code that opens `.env`", "Gets the pointer: it never looks at the environment."],
                    ["docker compose `env_file:`, an editor's run settings", "Pass the pointer along. Set the variable from the environment instead."],
                  ],
                },
                { kind: "p", text: "The fix is usually one line: read the environment first and fall back to the file." },
                {
                  kind: "tabs",
                  label: "Language",
                  group: "language",
                  panes: [
                    { key: "python", label: "Python", blocks: [
                      { kind: "code", language: "python", code: "import os\nfrom dotenv import dotenv_values\n\n# Before: the file only\nenv = dotenv_values(\".env\")\n\n# After: the environment wins, the file fills the gaps\nenv = {**dotenv_values(\".env\"), **os.environ}\n" },
                    ] },
                    { key: "node", label: "Node.js", blocks: [
                      { kind: "code", language: "js", code: "import dotenv from \"dotenv\";\n\n// Before: overwrites what KeyHandoff set\ndotenv.config({ override: true });\n\n// After: leaves set variables alone\ndotenv.config();\n" },
                    ] },
                  ],
                },
                { kind: "p", text: "Check before you [import a .env file](#import-env): search your code for where it reads `.env`. Lines you leave unticked stay as they were, so a value only file-reading code uses can stay in the file until you fix it." },
              ],
            },
            {
              id: "allowing-programs",
              title: "Allowing a program",
              question: "Why does KeyHandoff ask me to allow a program?",
              answer: "The first time a command asks KeyHandoff for a key, the window shows the command and the folder it runs in. Always allow covers that command, in that folder, for those keys, until the script changes. Just once and Deny are the other choices.",
              blocks: [
                { kind: "p", text: "KeyHandoff asks the operating system which program is asking and where it runs, and shows the command line so you can recognise the script. The approval is bound to the command and the files it names, because allowing `python` everywhere would allow every script, including a one-off `python -c` an AI assistant writes." },
                { kind: "p", text: "**Confirming lasting permissions.** Saving a lasting personal permission (**Always allow**) or lasting background permission (**Always allow in the background**) requires confirmation on all platforms: **Windows Hello** on Windows (falling back to your vault passphrase only when Windows Hello is unavailable), and your **vault passphrase** on macOS and Linux. After you confirm, KeyHandoff rechecks the pending request, command and keys before saving the approval." },
                { kind: "p", text: "**AI agents.** Check the named agent and command. A terminal inside an agent app may also count as an agent request. Agents cannot create or use lasting background permission. A verified session can offer 30-minute access; choose the command-only option for a narrower grant. Prompts explain why an earlier permission did not match or why an unverified agent asked again, refuse overlapping repeat requests without sharing a pending answer, and rate-limit rapid prompts per process." },
                { kind: "p", text: "**Background jobs.** Review a [scheduled command](#automations) in a standalone terminal. An interactive approval alone does not grant unattended access." },
                { kind: "p", text: "Allow up to {fact:programWait} to answer a prompt. Ordinary requests wait up to {fact:unlockWait} for unlock. Separately approved Windows jobs can run while locked. Forgetting a key removes its approvals." },
                { kind: "callout", tone: "warn", text: "The prompt is a decision, not a lock: anything running as you could run the same command in the same folder. And a program that has a key can do anything with it." },
              ],
            },
          ],
        },
        {
          id: "manual-jobs",
          title: "Scheduled work",
          children: [
            {
              id: "automations",
              title: "Automations",
              question: "How can I approve a scheduled job without running it?",
              answer: "On Windows, open Automations and choose Review and approve. Check the script, working folder and keys. Review saves permission without launching the job or handing it any keys.",
              keywords: ["PowerShell", "Task Scheduler", "cron", "background", "locked"],
              blocks: [
                { kind: "p", text: "**Windows setup.** Look for a single-action task using the installed KeyHandoff CLI, default profile, a local working folder and PowerShell with `-NoProfile` and an absolute `-File` path. Confirm the next run and previous Windows result. Review only scripts and dependencies you trust." },
                { kind: "p", text: "**Other jobs.** In a standalone terminal outside an agent app, open the scheduled working folder. Add `--review-background` immediately after `keyhandoff run`. Keep the profile, environment file and arguments identical. For example, to review a Python report, use the command below." },
                { kind: "code", language: "sh", code: "keyhandoff run --review-background -- python report.py" },
                { kind: "p", text: "Choose **Always allow in the background**. Confirming lasting background access requires **Windows Hello** on Windows (falling back to your vault passphrase only when Hello is unavailable) and your **vault passphrase** on macOS and Linux, followed by a recheck of the pending request, command and keys. Leave the actual timer command unchanged. Matching commands can reuse the grant from other timers. Keep KeyHandoff open and unlocked unless you set up the Windows exception below." },
                { kind: "p", text: "**Allow while locked on Windows.** Choose **Ask to unlock** in Security. Open the approved job, select **Allow while locked**, check each key and confirm **Allow until revoked** with **Windows Hello** (falling back to your vault passphrase only when Hello is unavailable); KeyHandoff reloads and rechecks the scheduled task and keys before saving. Only eligible personal, permanent keys qualify. Shared or temporary keys, custom server lists and private certificates are excluded." },
                { kind: "callout", tone: "warn", text: "PowerShell receives real values. For recognized provider keys you must separately confirm direct access. That script can use a key outside the listed servers. This does not change the key’s general server settings." },
                { kind: "p", text: "**After a restart**, sign in, start KeyHandoff and unlock once. You can lock it again immediately. Stay signed in and leave the app running. Only the approved keys stay available for matching locked jobs. Quitting clears them from memory. Locked permission stays on this computer and is excluded from backups." },
                { kind: "p", text: "**Change or stop access.** Recheck the job after a script, argument, folder or key mapping changes. Remove obsolete approvals because an old mapping can work again. **Stop locked access** withdraws the exception. Pause or revoke background access separately. Neither action edits the Windows schedule. Check [Activity](#activity) after a run." },
              ],
            },
            {
              id: "activity",
              title: "Activity",
              question: "Did my scheduled job get its keys and finish?",
              answer: "Open Activity, refresh and search for the job. Check the request, approval, key delivery and command result separately. Confirm the final report at its destination.",
              blocks: [
                { kind: "p", text: "A refusal means the job did not get its requested keys. Check the exact command and folder, the selected keys and whether you have unlocked once since restarting. Review the job again if its scope changed." },
                { kind: "p", text: "A zero exit code is not a delivery receipt. If the runner could not forward output it can report failure even after the program completed. Check the file, inbox or service before retrying to avoid sending a duplicate." },
                { kind: "p", text: "Activity keeps up to 1,000 recent events encrypted locally. Events from before the feature was installed or while the app was closed are unavailable. A crash, deletion or rollback can leave gaps." },
              ],
            },
          ],
        },
        {
          id: "manual-lock",
          title: "Locking",
          children: [
            {
              id: "locking",
              title: "How locking works",
              question: "How is the KeyHandoff vault locked?",
              answer: "KeyHandoff starts locked, and your passphrase opens it. It locks again when the computer sleeps or the screen locks, and from the lock button. A recovery code you wrote down at setup always gets you back in.",
              blocks: [
                { kind: "p", text: "Locking drops the vault key from memory. If you enabled locked jobs on Windows, their selected keys can stay available to the matching tasks. Quit the app to clear those copies." },
                {
                  kind: "list",
                  items: [
                    "**Lock now:** the lock icon in the title bar.",
                    "**Automatically:** when the computer sleeps or the screen locks.",
                    "**After a quiet spell:** off by default. Under Security, pick **Lock after**: 15 minutes or 1 hour. It applies straight away.",
                     "**Programs while locked:** ordinary requests wait up to {fact:unlockWait}. An approved Windows job with [locked access](#automations) can still receive its specified keys.",
                  ],
                },
                { kind: "p", text: "**Security**, at the bottom of the home screen, offers a [PIN instead of the passphrase](#tpm-pin) and [Remember on this computer](#remember)." },
              ],
            },
            {
              id: "tpm-pin",
              title: "A PIN instead of the passphrase",
              question: "Can I unlock KeyHandoff with a PIN?",
              answer: "Yes, where the computer has a TPM KeyHandoff can use: Linux for now. In Security, Add a PIN seals the vault key inside the TPM, which checks the PIN and stops anyone guessing it, so the PIN can be short.",
              blocks: [
                { kind: "steps", items: [
                  { title: "Open Security", text: "Click **Security** at the bottom of the home screen." },
                  { title: "Add a PIN", text: "Type a PIN of at least {fact:minPin}, twice, and click **Add**." },
                  { title: "Unlock with it", text: "The lock screen now asks for the PIN first. **Use your passphrase** and the recovery code still work." },
                ] },
                { kind: "p", text: "The sealed key only opens on this computer's TPM, and the TPM refuses tries for a while after several wrong PINs. **Turn off** in Security removes it." },
                { kind: "details", summary: "Security says the TPM isn't allowed", text: "On Linux the TPM device belongs to the tss group. Run `sudo usermod -aG tss $USER`, then sign out and back in." },
                { kind: "details", summary: "Security says there's no TPM", text: "Many computers have a TPM that's switched off in the firmware settings, often called AMD fTPM or Intel PTT. Your passphrase works without one. KeyHandoff only uses hardware your computer already has." },
                { kind: "p", text: "On Windows, Windows Hello already confirms lasting personal and background permissions (falling back to your vault passphrase when unavailable); unlocking the vault with Windows Hello is planned. On macOS, Touch ID is planned." },
              ],
            },
            {
              id: "remember",
              title: "Remember on this computer",
              question: "Can KeyHandoff open without asking for a passphrase?",
              answer: "Yes, if you turn on Remember on this computer in Security. KeyHandoff then opens without asking and stays open through sleep and screen lock, but any program running as you could open your keys. It's off unless you turn it on.",
              blocks: [
                { kind: "p", text: "Remembering keeps a copy of the vault key with the operating system: Windows' DPAPI, on macOS the login Keychain, or on Linux the system keyring (or a private file without one). Your computer's sign-in is then the only lock left." },
                { kind: "p", text: "Pick **Ask to unlock** in Security to turn it off; the copy is deleted. Your passphrase and recovery code work either way." },
              ],
            },
            {
              id: "backup",
              title: "Backup and restore",
              question: "How do I move my keys to another computer?",
              answer: "Open Security and choose Save a backup. Keep the encrypted backup separate from the recovery code you wrote down at setup. You need that code to restore it.",
              blocks: [
                { kind: "p", text: "On a new installation, choose **Restore a backup** at first setup. Enter the original recovery code and select the backup file. Follow the prompts to secure the new vault. Keep the old computer available until you check the restored keys." },
                { kind: "p", text: "Do not use a backup to transfer one-time keys or locked job permissions. Restoring a backup also quarantines keeper [team folders](#team-folders) separately from program approvals until you reconcile current membership against the folder (or start a safe new team), and marks restored teammate cards as uncertain until fresh cards arrive. Review scheduled tasks and program access on the destination, and remember that previously disclosed provider credentials still need rotation with the provider if anyone was removed. Keep the backup private and never send your recovery code with it." },
              ],
            },
            {
              id: "recovery",
              title: "Forgot your passphrase",
              question: "What do I do if I forget my KeyHandoff passphrase?",
              answer: "On the lock screen, click Forgot it? Use your recovery code, type the code you wrote down at setup, and choose a new passphrase. Without the code, the keys can't be opened.",
              blocks: [
                { kind: "p", text: "The code forgives case, spaces and dashes, and the letters people write for 0 and 1. Using it replaces the passphrase; the code itself keeps working." },
                { kind: "p", text: "There's no reset by email and nobody to call: KeyHandoff has no servers. If both are lost, replace the keys with the provider and set KeyHandoff up again." },
              ],
            },
          ],
        },
        {
          id: "manual-help",
          title: "Help",
          children: [
            {
              id: "troubleshooting",
              title: "Troubleshooting",
              question: "What do KeyHandoff's error messages mean?",
              answer: "Most KeyHandoff problems are a locked or closed app, a used-up card, a file that was already opened, or a program that wasn't allowed. Each is listed here with what to do.",
              blocks: [
                { kind: "details", summary: "KeyHandoff isn't running. Open it and try again.", text: "The loader couldn't reach the app. Start KeyHandoff with the same profile, then run your program again." },
                { kind: "details", summary: "This key was already accepted and can't be opened.", text: "Each sealed file opens once. If you didn't open it, someone else may have had the same card copy: ask the sender to send it again." },
                { kind: "details", summary: "You've used up Ann's card. Ask Ann for a new one.", text: "Every key sent uses one of the card's locks, and spent locks stay spent across reimport, refresh and restart. Ask them for a fresh card and open it." },
                { kind: "details", summary: "This card came from a restored backup and its remaining sends are uncertain.", text: "Restoring a backup cannot know which sends were used afterwards. Ask the teammate for a fresh card so you do not collide on a spent lock." },
                { kind: "details", summary: "Restored team paused from publishing / Team folder diverged", text: "Keeper folder teams pause after a backup restore or when the folder is missing, stale, divergent or sync-conflicted. Wait for sync, reconcile current membership against team.handoff (opting in only current members), or choose Start a safe new team / Retire to start fresh in a clean folder." },
                { kind: "details", summary: "Welcome is paused until older name-only keys are resolved.", text: "Welcome uses immutable team identities. Open Welcome in Teams and explicitly relink each matching legacy key or choose Keep unlinked before sealing." },
                { kind: "details", summary: "Not allowed in KeyHandoff.", text: "You chose Deny, or nobody answered within {fact:programWait}. Run the program again and choose Always allow or Just once." },
                { kind: "details", summary: "No kept key is named …", text: "The name after handoff: doesn't match a key. Check the spelling on the key's row, or use Copy .env line." },
                { kind: "details", summary: "The server says the key is invalid, or it got handoff:…", text: "Your code read the value straight from .env, which only holds the pointer. Make it read the environment first: see [Code that reads .env itself](#reads-env-file)." },
                { kind: "details", summary: "Too many wrong PINs", text: "The TPM is refusing tries for a while. Use your passphrase, then try the PIN later." },
                { kind: "details", summary: "Nothing was caught", text: "Safe Copy saw no copy within {fact:safeCopyTime}. Click Try again and copy the key with the page's copy button or Ctrl C." },
              ],
            },
            {
              id: "limits",
              title: "What it protects, and what it doesn't",
              question: "What does KeyHandoff not protect against?",
              answer: "KeyHandoff can't stop a program watching the clipboard from reading a key at the moment you copy it, or stop malware running as you from reaching the vault while it's unlocked. A program you allow can do anything with the key it gets.",
              blocks: [
                { kind: "compare", before: { title: "What holds", text: "A sealed file is addressed to one computer. The vault encrypts stored keys. Locking blocks ordinary requests. Selected keys can remain available to approved Windows jobs." },
                  after: { title: "What doesn't", text: "The copy moment on the clipboard. Anything running as you while unlocked. What an allowed program does with a key. An administrator, or a computer an attacker controls." } },
                { kind: "p", text: "The full list, with the test or design rule behind each claim, is in [What KeyHandoff protects, and what it doesn't](" + GITHUB + "/blob/main/docs/threats.md)." },
              ],
            },
            {
              id: "platforms",
              title: "Platforms",
              question: "Which platforms does KeyHandoff support?",
              answer: "KeyHandoff supports {fact:platforms}. Wayland is not supported.",
              blocks: [
                { kind: "table", head: ["Feature", "Windows", "macOS", "Linux (X11)"], rows: [
                  ["Cards, sealing, teams", "Yes", "Yes", "Yes"],
                  ["Safe Copy history cleanup", "Removes the Win+V entry", "No history before macOS 26", "No shared history to clean"],
                  ["Clipboard bait warning", "Not yet", "Not yet", "Yes"],
                  ["Passphrase lock", "Yes", "Yes", "Yes"],
                  ["Windows Hello for lasting permissions", "Yes (passphrase fallback if unavailable)", "No", "No"],
                  ["TPM PIN (vault unlock)", "Not yet (Windows Hello unlock planned)", "Not yet (Touch ID planned)", "Yes"],
                  ["Import a .env", "Yes", "Yes", "Yes"],
                  ["keyhandoff run", "Yes, from any terminal", "Yes", "Yes"],
                  ["Stand-in keys under keyhandoff run", "Node.js", "Node.js", "OpenSSL programs and Node.js"],
                  ["Type a key into a field", "Not yet", "Yes, with Accessibility allowed", "Yes"],
                ] },
              ],
            },
            {
              id: "strange-systems",
              title: "Who makes this",
              question: "Who makes KeyHandoff?",
              answer: "KeyHandoff is made by Strange Systems, a one-person indie developer studio in Eugene, Oregon, run by Spencer Nunamaker.",
              blocks: [
                {
                  kind: "facts",
                  title: "Strange Systems",
                  mark: STRANGE_SYSTEMS,
                  href: "https://strangesystems.dev",
                  rows: [
                    ["Based in", "Eugene, Oregon"],
                    ["Size", "One person, for now"],
                    ["That person", "Spencer Nunamaker - UI/UX designer, musician, artist"],
                    ["Also made", "No Ceremony, and Tip Top Brushes for Procreate"],
                  ],
                },
              ],
            },
          ],
        },
      ],
    },
  ],
  reference,
  articles: [
        {
          id: "why-env-files-leak",
          title: "Your .env file is announcing itself",
          published: "2026-10-31",
          question: "Why are API keys in .env files risky?",
          answer: "A .env file is plain text with a predictable name, so anything running as you can find it with one search: a poisoned package, a rogue extension, an infostealer, an AI tool. Ignore rules only keep it out of git. Taking the key out of the file is what helps.",
          keywords: ["dotenv", "supply chain", "infostealer", "secrets"],
          blocks: [
            { kind: "p", text: "Everyone guards keys from being committed. Far fewer guard them from everything else that runs on the machine. A `.env` file sits in every project folder under the same name, which makes it the easiest thing on a developer's computer to find." },
            { kind: "p", text: "Real campaigns did exactly this. In August 2025, poisoned releases of the Nx build system searched for `.env` files, using local AI coding tools as the search party. The Shai-Hulud npm worm, in September 2025, scanned infected machines for secrets and used stolen tokens to spread. In May 2026, a compromised node-ipc release listed `.env.local` and `.env.production` among its targets." },
            { kind: "quote", text: "Ignore rules stop one of these. Take the key out of the file, and a search finds nothing." },
            { kind: "p", text: "One key is never just one key. A Stripe secret reaches customer records and payouts; an AWS key, servers on your bill and whatever is in your buckets; a database URL, every row you have." },
            { kind: "p", text: "KeyHandoff replaces the value with a pointer, `handoff:Dialpad`, and your program asks the app for the key when it starts. The file stays, your code stays, and the secret leaves. See [Pointers in .env](#env-pointers)." },
            { kind: "callout", tone: "note", text: "A pointer doesn't make a program trustworthy: once your code has the key, it can do anything with it. It removes the copy that sits on disk for anything to find." },
          ],
        },
        {
          id: "one-time-sealed-files",
          title: "A file that opens once",
          published: "2026-10-31",
          question: "How can a KeyHandoff sealed file open only once?",
          answer: "Every KeyHandoff key is sealed to a one-time lock whose private half exists only on the receiver's computer. Opening the file destroys that private half, so every other copy of the file, in the chat or a backup, can never be decrypted again.",
          blocks: [
            { kind: "p", text: "Pasting a key into a chat leaves it there: in the scrollback, the search index, the export, every device that synced. Encrypting it with a shared password just moves the problem to the password." },
            { kind: "p", text: "A card fixes this with one-time locks. Each lock is a fresh X25519 public key; its private half stays on the receiver's computer. The sender seals the key to one lock. When the receiver opens it, KeyHandoff commits the receipt durably through an encrypted local write-ahead log before destroying that private half, so write failures never leave silent loss or duplicates and every copy of the file becomes permanently unreadable once accepted." },
            { kind: "compare", before: { title: "A pasted key", text: "Readable by anyone who can read the chat, for as long as the chat exists." }, after: { title: "A sealed file", text: "Readable once, by one computer. After that, every copy is noise." } },
            { kind: "p", text: "The seal is bound to the exact lock, identity and name it was made for, signed by the sender, and fails if any byte changes. Armored text repairs the damage chat apps do to pasted text, and refuses anything it can't repair, rather than misreading it." },
            { kind: "p", text: "The honest limits: the first time you open a card, you're trusting the channel it came through. Check the computer fingerprint if it matters. And a card copy is for one person: if two people use the same copy, they can collide on a lock, and the second key won't open." },
          ],
        },
        {
          id: "what-the-lock-protects",
          title: "What a lock can and can't do",
          published: "2026-10-31",
          question: "What does locking the KeyHandoff vault protect against?",
          answer: "With Ask to unlock, locking closes ordinary vault access. Windows jobs you explicitly allow while locked retain access to their selected keys until you quit or revoke access.",
          blocks: [
            { kind: "p", text: "Many apps encrypt their data with a key the operating system hands to any program running as you: Windows' DPAPI, a desktop keyring. That stops someone who steals the disk. It doesn't stop malware already running as you, which is what infostealers are." },
            { kind: "p", text: "So KeyHandoff's vault key is wrapped by something only you can give: a passphrase, hashed with Argon2id so each guess is slow. A copy of the files is useless without it; five random words are out of reach for any guesser, though a short, common passphrase isn't." },
            { kind: "table", head: ["", "Locked or closed", "Unlocked"], rows: [
              ["Reads every KeyHandoff file", "Gets ciphertext", "Gets ciphertext"],
              ["Asks for a key", "Waits for unlock unless an approved locked job matches", "Needs approval"],
              ["Reads KeyHandoff's memory", "Approved job keys can remain while locked", "Could find the vault key"],
              ["Logs your keyboard", "Could catch the passphrase", "Could catch the passphrase"],
            ] },
            { kind: "p", text: "That's why KeyHandoff locks again whenever you step away: on sleep, on screen lock, from the lock button. **Remember on this computer** gives this up on purpose, for people who'd rather not type anything, and says so before you turn it on." },
            { kind: "p", text: "No app can protect a secret on a computer an attacker controls as an administrator. The lock narrows what an ordinary infostealer can take; the rest is in [What it protects](#limits)." },
          ],
        },
        {
          id: "built-in-hardware",
          title: "No hardware to buy",
          published: "2026-10-31",
          question: "Does KeyHandoff need a TPM or a security key?",
          answer: "No. KeyHandoff works on any computer with a passphrase. Where the computer already has hardware, it can use it: a TPM PIN on Linux and Windows Hello for lasting permissions on Windows (with Windows Hello vault unlock and Touch ID planned). It never asks anyone to buy a security key.",
          blocks: [
            { kind: "p", text: "A TPM is often described as real security and software encryption as fake. The difference that matters is whether a prompt you answer stands between the vault and other programs. A TPM key that any program can use without asking is no better than DPAPI. A TPM key behind a PIN is better, because the TPM counts wrong guesses and the key can't be copied off the machine." },
            { kind: "p", text: "But many computers have no usable TPM. Firmware TPMs ship switched off on lots of desktop boards built before Windows 11, and on Linux a normal user can't open the device until they join the tss group. So KeyHandoff's baseline is the passphrase, which works everywhere, and hardware adds a faster way in where it exists." },
            { kind: "metrics", items: [
              { value: "About 3 in 4", label: "Windows PCs with a usable TPM", detail: "Estimate, from Windows 11 adoption." },
              { value: "5 to 20 in 100", label: "Linux desktops a normal app can use it on", detail: "Estimate: the TPM is often off, or limited to the tss group." },
            ] },
            { kind: "p", text: "Buying a USB security key would add protection for the few who own one, and a reason to give up for everyone else. KeyHandoff only uses what's already there: the passphrase, the Linux TPM, Windows Hello for lasting permissions on Windows, and later Windows Hello vault unlock and the Mac's Secure Enclave." },
          ],
        }
  ],
});
