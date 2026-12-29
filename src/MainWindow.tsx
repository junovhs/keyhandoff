import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Glyph, Icon, Logo, MakerMark, VaultMark, useDragOut } from "./art";
import {
  api,
  typingApi,
  attempt,
  gateApi,
  KEEP_CHOICES,
  useGate,
  useView,
  type ContactView,
  type FolderTeamView,
  type PairingView,
  type InviteView,
  type Keep,
  type KeyView,
  type ProgramView,
  type AlertView,
  type TeamView,
  type View,
  type WelcomePreview,
} from "./ipc";
import { enter, flip, stagger } from "./motion";
import { Gate } from "./Gate";
import { HISTORY } from "./history";
import { Presence } from "./Presence";
import { SafeCopy } from "./SafeCopy";
import { CodeSheet, ImportResult, ImportSheet, ImportStart } from "./Visual";
import { ArrowUpRight, Bot, Check, ChevronDown, Copy, Download, FileInput, Folder, FolderOpen, IdCard, Keyboard, KeyRound, LockKeyhole, Plus, RefreshCw, Send, Server, Settings, SquareTerminal, X } from "lucide-react";

const DAY_MS = 24 * 60 * 60 * 1000;

export function MainWindow() {
  const [retry, setRetry] = useState(0);
  const gate = useGate(retry);
  const open = gate?.state === "open" && !gate.recovery;
  const view = useView(open, retry);
  const waiting = !gate || (open && !view);
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    setSlow(false);
    if (!waiting) return;
    const timer = window.setTimeout(() => setSlow(true), 4000);
    return () => window.clearTimeout(timer);
  }, [waiting, retry]);
  const stage = useRef<HTMLDivElement>(null);
  const [error, setError] = useState<string | null>(null);
  const shown = useRef(false);

  useEffect(() => {
    // The window starts hidden and is shown once React has rendered, so it
    // never flashes white. (No requestAnimationFrame here: webviews don't run
    // it while the window is hidden.)
    if ((!gate && !slow) || shown.current) return;
    shown.current = true;
    if (open && view) stagger(stage.current);
    void api.ready();
  }, [gate, slow, open, view]);

  // Ctrl+V anywhere pastes a KeyHandoff file or message (Rust reads the clipboard).
  // Typing anywhere, "/" or Ctrl+F jumps to the key search.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement;
      const mod = e.ctrlKey || e.metaKey;
      if (!typing && mod && e.key.toLowerCase() === "v" && !document.querySelector(".sheet, .safe, .gate, dialog[open]")) {
        e.preventDefault();
        void run(api.paste());
        return;
      }
      const search = document.getElementById(SEARCH_ID);
      const covered = document.querySelector(".sheet, .safe, .gate, dialog[open]") !== null;
      if (typing || covered || !(search instanceof HTMLInputElement)) return;
      if ((mod && e.key.toLowerCase() === "f") || e.key === "/") {
        e.preventDefault();
        search.focus();
      } else if (!mod && !e.altKey && e.key.length === 1 && e.key !== " ") {
        search.focus(); // the key press itself lands in the box
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const run = async (p: Promise<unknown>) => setError(await attempt(p));
  const win = getCurrentWindow();
  // A program waiting for Allow keeps its buttons clear.
  const bad = error ?? view?.problem ?? null;
  const toast = view?.program ? null : (bad ?? view?.notice ?? null);
  const safeOn = view !== null && view.safe.state !== "off";
  // Send a key: open at the person-or-team list, or straight at someone's keys.
  const [sending, setSending] = useState<To | "pick" | null>(null);
  const [settings, setSettings] = useState(false);
  const [automations, setAutomations] = useState(false);
  useEffect(() => { if (!open || view?.program) setAutomations(false); }, [open, view?.program]);
  const [history, setHistory] = useState(false);
  const [security, setSecurity] = useState(false);
  const [code, setCode] = useState(false);
  // The team being edited, "new" for a new one.
  const [editing, setEditing] = useState<TeamView | "new" | null>(null);

  const overlay = Boolean(view && (safeOn || sending || editing || security || code || settings || view.accepted || view.invited ||
    view.pairing || view.asked || view.added || view.import || view.import_receipt || view.alert || view.program));
  const openedJobs = useRef(false);
  useEffect(() => {
    if (gate?.open_automations && open && view && !overlay && !openedJobs.current) {
      openedJobs.current = true;
      setAutomations(true);
    }
  }, [gate?.open_automations, open, view, overlay]);
  useLayoutEffect(() => { if (stage.current) stage.current.inert = overlay; }, [overlay]);

  return (
    <div className="app">
      <header className="titlebar" data-tauri-drag-region>
        <button className="brand" aria-label="Version history" title="Version history" onClick={() => setHistory(true)}><Logo /></button>
        <span className="name" data-tauri-drag-region>KeyHandoff</span>
        {!open && gate?.overnight && <span style={{fontSize:12,color:"var(--accent-ink)"}} title="Approved jobs can still receive selected keys. Unlock to manage access.">Overnight access on</span>}
        {open && view && !overlay && <button className="update" title="Automations and activity" onClick={() => setAutomations(true)}>{gate?.update ? "Jobs" : "Automations"}</button>}
        {gate?.update && (
          <button
            className="update"
            title={`KeyHandoff ${gate.update.version} is downloaded and verified.${gate.update.asks_password ? " Installing asks for your password." : ""} Restarting locks KeyHandoff.`}
            onClick={() => void run(gateApi.updateNow())}
          >
            {gate?.overnight || open ? "Update" : "Restart to update"}
          </button>
        )}
        {open && view && !view.remembered && (
          <button aria-label="Lock" title="Lock KeyHandoff" onClick={() => void run(gateApi.lock())}>
            <Icon name="lock" />
          </button>
        )}
        <button aria-label="Minimize" onClick={() => void win.minimize()}>
          <Icon name="minimize" />
        </button>
        <button aria-label="Close" onClick={() => void win.close()}>
          <Icon name="close" />
        </button>
      </header>
      <main className="stage" ref={stage}>
        {waiting && (
          <div role="status" style={{ padding: 32, textAlign: "center" }}>
            <p>{slow ? "Still waiting for KeyHandoff to respond." : "Opening KeyHandoff…"}</p>
            {slow && <button className="btn" onClick={() => setRetry(n => n + 1)}>Try again</button>}
          </div>
        )}
        {gate && !open && <Gate gate={gate} />}
        <Presence show={Boolean(view && !safeOn)}>{view && !safeOn && <Home view={view} run={run} onCard={() => void run(api.prepareCard())} onSend={() => setSending("pick")} onSettings={() => setSettings(true)} onCode={() => setCode(true)} />}</Presence>
      </main>
      {open && view && automations && !overlay && <AutomationDialog remembered={view.remembered} onSecurity={() => setSecurity(true)} onClose={() => setAutomations(false)} />}
      <Presence show={history} fx="pop" inMs={320} outMs={220}>{history && <HistoryDialog onClose={() => setHistory(false)} />}</Presence>
      <Presence show={Boolean(view && safeOn)} fx="fade">{view && safeOn && <SafeCopy view={view} />}</Presence>
      <Presence show={Boolean(view?.accepted)}>{view?.accepted && <AcceptSheet item={view.accepted} run={run} />}</Presence>
      <Presence show={Boolean(view?.invited && !view.accepted)}>{view?.invited && !view.accepted && <InviteSheet invite={view.invited} run={run} />}</Presence>
      <Presence show={Boolean(view?.pairing && !view.added)}>{view?.pairing && !view.added && <PairingSheet pairing={view.pairing} run={run} />}</Presence>
      <Presence show={Boolean(view?.asked && !view.accepted)}>{view?.asked && !view.accepted && <CardSheet fileName={view.asked} computer={view.computer} run={run} />}</Presence>
      <Presence show={Boolean(view?.added)}>{view?.added && (
        <ContactSheet contact={view.added} onSend={(c) => void api.dismiss().then(() => setSending({ team: false, id: c.id, name: c.name }))} />
      )}</Presence>
      <Presence show={Boolean(view && sending && !safeOn && !editing && !view.pairing && !view.added)}>{view && sending && !safeOn && !editing && !view.pairing && !view.added && (
        <SendSheet view={view} run={run} start={sending === "pick" ? null : sending} onEdit={setEditing} onClose={() => setSending(null)} />
      )}</Presence>
      <Presence show={Boolean(view && editing && !safeOn)}>{view && editing && !safeOn && (
        <TeamSheet
          team={editing === "new" ? null : (view.teams.find((t) => t.id === editing.id) ?? null)}
          contacts={view.contacts}
          run={run}
          onClose={() => setEditing(null)}
        />
      )}</Presence>
      <Presence show={Boolean(view && settings && !safeOn && !security)}>{view && settings && !safeOn && !security && <SettingsSheet view={view} run={run} onSecurity={() => setSecurity(true)} onClose={() => setSettings(false)} />}</Presence>
      <Presence show={Boolean(view && security && !safeOn)}>{view && security && !safeOn && <SecuritySheet view={view} run={run} onClose={() => setSecurity(false)} />}</Presence>
      <Presence show={Boolean(view && code && !safeOn)}>{view && code && !safeOn && <CodeSheet view={view} onClose={() => setCode(false)} />}</Presence>
      <Presence show={Boolean(view?.import_receipt && !safeOn)}>{view?.import_receipt && !safeOn && <ImportResult receipt={view.import_receipt} run={run} />}</Presence>
      <Presence show={Boolean(view?.import && !safeOn)}>{view?.import && !safeOn && <ImportSheet imp={view.import} keep={view.keep} run={run} />}</Presence>
      <Presence show={Boolean(view?.alert && !view.program)}>{view?.alert && !view.program && <AlertSheet alert={view.alert} />}</Presence>
      <Presence show={Boolean(view?.program)}>{view?.program && <ProgramSheet key={view.program.id} program={view.program} run={run} />}</Presence>
      <Presence show={Boolean(toast)} fx="fade" inMs={220} outMs={220}>{toast && (
        <button className={`toast ${bad ? "bad" : ""}`} onClick={() => { setError(null); void api.dismiss(); }}>
          {!bad && <Icon name="check" />}
          {toast}
        </button>
      )}</Presence>
    </div>
  );
}

type Run = (p: Promise<unknown>) => Promise<void>;

/** Window widths where the vault changes shape: wide puts the heading beside the buttons and keys in tiles. */
const WIDE_AT = 820;
const THREE_COLUMNS_AT = 1120;

/**
 * Pick the vault's shape from the stage's width: narrow, wide with two
 * columns, or wide with three. Only these three, and each change glides.
 */
function useVaultShape(anchor: React.RefObject<HTMLElement>) {
  useLayoutEffect(() => {
    const stage = anchor.current?.closest<HTMLElement>(".stage");
    if (!stage) return;
    let frame = 0;
    const apply = (animate: boolean) => {
      frame = 0;
      const w = stage.clientWidth;
      const shape = w < WIDE_AT ? "narrow" : w < THREE_COLUMNS_AT ? "wide-2" : "wide-3";
      if (stage.dataset.shape === shape) return;
      const set = () => { stage.dataset.shape = shape; };
      if (!animate) return set();
      const ledger = stage.querySelector(".key-ledger")?.getBoundingClientRect();
      const rows = Array.from(stage.querySelectorAll<HTMLElement>(".ledger-row")).filter((r) => {
        const b = r.getBoundingClientRect();
        return !ledger || (b.bottom > ledger.top && b.top < ledger.bottom);
      }).slice(0, 48);
      const parts = Array.from(stage.querySelectorAll<HTMLElement>(".vault-heading, .vault-actions, .tools-row, .vault .search, .import-start, .session-grants"));
      flip([...parts, ...rows], set, 460);
    };
    apply(false);
    const watch = new ResizeObserver(() => { if (!frame) frame = requestAnimationFrame(() => apply(true)); });
    watch.observe(stage);
    return () => { watch.disconnect(); cancelAnimationFrame(frame); delete stage.dataset.shape; };
  }, []);
}

function Home({ view, run, onSend, onSettings, onCode, onCard }: { onCard: () => void; view: View; run: Run; onSend: () => void; onSettings: () => void; onCode: () => void }) {
  const n = view.keys.length;
  const heading = useRef<HTMLDivElement>(null);
  useVaultShape(heading);
  return (
    <>
      <div className="vault-heading" ref={heading}>
        <VaultMark />
        <div><h1 className="display sm">Your secure keys</h1>
        <p className="lede">{n === 0 ? "Keep your first key on this machine." : summary(view.keys)}</p></div>
      </div>
      <div className="btn-row vault-actions">
        <button className="btn primary grow" onClick={() => void run(api.add())}><Plus size={17} aria-hidden />Add a key</button>
        <button className="btn secondary grow" onClick={onSend}><Send size={16} aria-hidden />Send a key</button>
      </div>
      <div className="tools-row">
          <button className="quiet" onClick={() => void run(api.openFile())}><FolderOpen size={15} aria-hidden />Open file</button>
          {n > 0 && (<>
          <button className="quiet" onClick={() => void run(api.importEnv())}>
            <FileInput size={15} strokeWidth={1.75} aria-hidden /> Import .env
          </button>
          <button className="quiet" onClick={onCode}>
            <SquareTerminal size={15} strokeWidth={1.75} aria-hidden /> Use in code
          </button>
          </>)}
        </div>
      {view.session_grants.length > 0 && (
        <section className="session-grants" aria-label="Active grants">
          {view.session_grants.map((grant) => (
            <details className="session-grant" key={grant.id}>
              <summary><strong>{grant.session}</strong> · Review access</summary>
              <p>{grant.keys.join(", ")} in <span className="mono">{grant.folder}</span></p>
              <p>Allowed until {new Date(grant.until * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}</p>
              <strong>Recent commands</strong>
              <ol>{grant.recent.map((command, index) => <li className="mono" key={index}>{command}</li>)}</ol>
              <button className="btn secondary small" onClick={() => void run(api.revokeSession(grant.id))}>Revoke access</button>
            </details>
          ))}
        </section>
      )}
      <Vault keys={view.keys} run={run} />
      <Me onCard={onCard} name={view.name} onSettings={onSettings} />
    </>
  );
}

/** "3 keys · 1 expires this week": the count, and the one thing that needs you, if any. */
function summary(keys: KeyView[]): string {
  const now = Date.now() / 1000;
  const soon = keys.filter((k) => k.expires_at !== null && k.expires_at - now < 7 * 24 * 60 * 60).length;
  const once = keys.filter((k) => k.keep === "once").length;
  const parts = [`${keys.length} ${keys.length === 1 ? "key" : "keys"} sealed on this machine`];
  if (soon > 0) parts.push(`${soon} ${soon === 1 ? "expires" : "expire"} this week`);
  else if (once > 0) parts.push(`${once} ${once === 1 ? "opens" : "open"} once`);
  return parts.join(" · ");
}

const SEARCH_ID = "key-search";
type Filter = "all" | "others" | "yours" | "expiring";
type Order = "newest" | "az" | "expiring";

const FILTERS: { id: Filter; label: string; test: (k: KeyView) => boolean }[] = [
  { id: "all", label: "All", test: () => true },
  { id: "others", label: "Shared", test: (k) => k.from !== null },
  { id: "yours", label: "Yours", test: (k) => k.from === null },
  { id: "expiring", label: "Expiring", test: (k) => k.keep !== "keep" },
];
const ORDER_LABEL: Record<Order, string> = { newest: "Newest", az: "A–Z", expiring: "Expiring first" };

/** Once-only keys first, then the soonest to expire, then kept keys. */
function expiryRank(k: KeyView): number {
  if (k.keep === "once") return -1;
  return k.expires_at ?? Number.MAX_SAFE_INTEGER;
}

const COMPARE: Record<Order, (a: KeyView, b: KeyView) => number> = {
  newest: (a, b) => b.added_at - a.added_at,
  az: (a, b) => a.label.localeCompare(b.label, undefined, { sensitivity: "base", numeric: true }),
  expiring: (a, b) => expiryRank(a) - expiryRank(b),
};

function Vault({ keys, run }: { keys: KeyView[]; run: Run }) {

  const [removing, setRemoving] = useState<KeyView | null>(null);
  // Typing a key into another app's field (Linux X11 only for now).
  const [typing, setTyping] = useState(false);
  useEffect(() => {
    void typingApi.available().then(() => setTyping(true)).catch(() => setTyping(false));
  }, []);
  // The key whose servers are being typed, and what's typed so far.
  const [hosting, setHosting] = useState<{ id: string; draft: string } | null>(null);
  const saveHosts = () => {
    if (hosting) void run(api.setHosts(hosting.id, hosting.draft).then(() => setHosting(null)));
  };
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [order, setOrder] = useState<Order>("newest");
  const ledger = useRef<HTMLDivElement>(null);
  const placed = useRef(new Map<string, DOMRect>());
  const q = query.trim().toLowerCase();
  const pass = FILTERS.find((f) => f.id === filter)!.test;
  const shown = keys.filter((key) => pass(key) &&
    [key.label, key.from, key.team, ...key.hosts].some((field) => field?.toLowerCase().includes(q))).sort(COMPARE[order]);
  const shownIds = shown.map((k) => k.id).join(",");
  useLayoutEffect(() => {
    const rows = Array.from(ledger.current?.querySelectorAll<HTMLElement>(".ledger-row") ?? []);
    const before = placed.current;
    const now = new Map<string, DOMRect>();
    for (const row of rows) {
      const id = row.dataset.id!;
      const b = row.getBoundingClientRect();
      now.set(id, b);
      const a = before.get(id);
      if (before.size === 0) continue;
      if (!a) { void enter(row, "fade", 260); continue; }
      const dx = a.left - b.left, dy = a.top - b.top;
      if (Math.abs(dx) > 1 || Math.abs(dy) > 1) row.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "translate(0, 0)" }], { duration: 340, easing: "cubic-bezier(.22,1,.36,1)" });
    }
    placed.current = now;
  }, [shownIds]);
  if (keys.length === 0) {
    return <ImportStart run={run} />;
  }
  return (
    <div className="vault">
      <div className="search">
        <Icon name="search" />
        <input
          id={SEARCH_ID}
          type="search"
          value={query}
          placeholder={`Search ${keys.length} ${keys.length === 1 ? "key" : "keys"}`}
          aria-label="Search keys"
          spellCheck={false}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              setQuery("");
              e.currentTarget.blur();
            }
          }}
        />
        <details className="sort-menu" onBlur={(event) => {
          if (!event.currentTarget.contains(event.relatedTarget)) event.currentTarget.open = false;
        }} onKeyDown={(event) => { if (event.key === "Escape") event.currentTarget.open = false; }}>
          <summary>{filter === "all" ? ORDER_LABEL[order] : FILTERS.find(f => f.id === filter)?.label}<ChevronDown size={14}/></summary>
          <div className="sort-options">
            <label>Sort<select value={order} onChange={e => setOrder(e.target.value as Order)}>
              {Object.entries(ORDER_LABEL).map(([id, label]) => <option key={id} value={id}>{label}</option>)}
            </select></label>
            <label>Show<select value={filter} onChange={e => setFilter(e.target.value as Filter)}>
              {FILTERS.map(f => <option key={f.id} value={f.id}>{f.label}</option>)}
            </select></label>
          </div>
        </details>
      </div>
      {shown.length === 0 && <p className="help no-match">No keys match{q ? ` \u201c${query.trim()}\u201d` : ""}.</p>}
      <div className="key-ledger" ref={ledger} style={{ "--ledger-height": `calc(${shown.length} * var(--row-height, 38px))` } as React.CSSProperties}>
        {shown.map(k => (
          <div className="ledger-row" key={k.id} data-id={k.id}>
            <span className="ledger-key" title={describe(k)}><KeyRound size={15} aria-hidden /></span>
            <span className="ledger-text">
              <span className="ledger-name mono" title={`${describe(k)} · ${lifetime(k)}${k.hosts.length ? " · " + k.hosts.join(", ") : ""}`}>{k.label}</span>
              <span className="ledger-meta">{k.from ? `From ${k.from}` : "Yours"} · {lifetime(k)}{k.hosts.length ? ` · ${k.hosts.join(", ")}` : ""}</span>
            </span>
            <div className="ledger-tools">
              <button title={k.hosts.length ? `Edit allowed servers: ${k.hosts.join(", ")}` : "Set allowed server"} aria-label={`Set allowed server for ${k.label}`}
                onClick={() => setHosting({ id: k.id, draft: k.hosts.join(", ") })}><Server /></button>
              {k.from === null && <button title="Replace stored value" aria-label={`Replace stored value for ${k.label}`} onClick={() => void run(api.replace(k.id))}><RefreshCw /></button>}
              {typing && <button title="Type into a field without using the clipboard" aria-label={`Type ${k.label}`} onClick={() => void run(typingApi.start(k.id))}><Keyboard /></button>}
              <button title="Copy .env pointer" aria-label={`Copy pointer for ${k.label}`} onClick={() => void run(api.copyPointer(k.id))}><Copy /></button>
              <button title="Remove from vault" aria-label={`Remove ${k.label} from vault`} onClick={() => setRemoving(k)}><X /></button>
            </div>
          </div>
        ))}
      </div>
      <Presence show={Boolean(hosting || removing)} fx="pop" inMs={240} outMs={200}>{(hosting || removing) && <VaultDialog onClose={() => { setHosting(null); setRemoving(null); }}>
        {hosting ? <form onSubmit={e => { e.preventDefault(); saveHosts(); }}>
          <h2 className="title">Allowed servers</h2>
          <p className="mono">{keys.find(k => k.id === hosting.id)?.label}</p>
          <label>Server names, separated by commas<input className="name-in" autoFocus value={hosting.draft} placeholder="api.example.com"
            onChange={e => setHosting({ ...hosting, draft: e.target.value })} spellCheck={false} /></label>
          <div className="btn-row"><button type="button" className="btn secondary" onClick={() => setHosting(null)}>Cancel</button><button className="btn primary grow">Save servers</button></div>
        </form> : removing && <>
          <h2 className="title">Remove from vault?</h2><p className="mono">{removing.label}</p>
          <div className="btn-row"><button autoFocus className="btn secondary grow" onClick={() => setRemoving(null)}>Cancel</button>
            <button className="btn secondary" onClick={() => void run(api.forget(removing.id).then(() => setRemoving(null)))}>Remove key</button></div>
        </>}
      </VaultDialog>}</Presence>
    </div>
  );
}

/** A modal dialog. Escape (and, with `light`, a click outside) asks to
 * close rather than closing at once, so Presence can ease it out. */
function VaultDialog({ children, onClose, className = "", light = false }: { children: React.ReactNode; onClose: () => void; className?: string; light?: boolean }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { const el = dialog.current; el?.showModal(); return () => el?.close(); }, []);
  return <dialog className={`vault-dialog ${className}`} ref={dialog}
    onCancel={e => { e.preventDefault(); onClose(); }}
    onClick={e => { if (light && e.target === e.currentTarget) onClose(); }}>{children}</dialog>;
}

/** Clicking the logo: the version and what changed, newest first. */
function HistoryDialog({ onClose }: { onClose: () => void }) {
  const [version, setVersion] = useState("");
  useEffect(() => { void getVersion().then(setVersion, () => undefined); }, []);
  const day = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" });
  return <VaultDialog className="history" light onClose={onClose}>
    <div className="history-inner">
      <header className="history-head">
        <Logo height={30} />
        <div><h2>KeyHandoff</h2><p>{version ? `Version ${version}` : " "}</p></div>
        <button className="history-close" aria-label="Close" onClick={onClose}><X size={16} /></button>
      </header>
      <ol className="history-list">
        {HISTORY.map(r => <li key={r.version} className={r.version === version ? "latest" : ""}>
          <time dateTime={r.date}>{day(r.date)} · v{r.version}</time>
          <h3>{r.title}{r.version === version && <span className="history-tag">Installed</span>}</h3>
          <ul>{r.notes.map(n => <li key={n}>{n}</li>)}</ul>
        </li>)}
      </ol>
    </div>
  </VaultDialog>;
}

function Me({ name, onSettings, onCard }: { name: string; onSettings: () => void; onCard: () => void }) {
  return <footer className="identity-dock">
    <button className="pocket-card" onClick={onCard}><IdCard aria-hidden /><span>Share my card<small>.handoff file</small></span><ArrowUpRight size={14} aria-hidden /></button>
    <strong className="dock-name" title={name}>{name}</strong>
    <button className="dock-settings" title="Settings" aria-label="Settings" onClick={onSettings}><Settings /></button>
  </footer>;
}

function SettingsSheet({ view, run, onSecurity, onClose }: { view: View; run: Run; onSecurity: () => void; onClose: () => void }) {
  const [name, setName] = useState(view.name);
  const [version, setVersion] = useState("");
  useEffect(() => { void run(getVersion().then(setVersion)); }, []);
  return <section className="sheet preferences" role="dialog" aria-labelledby="settings-title">
    <h2 className="display md" id="settings-title">Settings</h2>
    <form onSubmit={e => { e.preventDefault(); void run(api.setName(name.trim())); }}>
      <label htmlFor="card-name">Name on your receiving card</label>
      <div className="btn-row"><input id="card-name" className="name-in" value={name} maxLength={64} onChange={e => setName(e.target.value)}/>
        <button className="btn secondary" disabled={!name.trim() || name.trim() === view.name}>Save</button></div>
    </form>
    <button className="pref-link" onClick={onSecurity}><LockKeyhole size={20}/>Vault security<ArrowUpRight size={16}/></button>
    <button className="pref-link about-site" onClick={() => void run(api.openSite("keyhandoff"))}>
      <Logo /><span>KeyHandoff<small>keyhandoff.dev{version && ` · Version ${version}`}</small></span><ArrowUpRight size={16}/></button>
    <button className="pref-link about-site" onClick={() => void run(api.openSite("maker"))}>
      <MakerMark height={24} /><span>Made by Strange Systems<small>strangesystems.dev</small></span><ArrowUpRight size={16}/></button>
    <span className="grow-space"/><button className="btn secondary" onClick={onClose}>Done</button>
  </section>;
}

const KEEP_HELP: Record<Keep, string> = {
  once: "Opens one time, then it's destroyed.",
  days30: "Destroyed automatically in 30 days.",
  keep: "Kept until you remove it.",
};

/** Opening a sealed key: it unlocks itself, then one tap picks how long to keep it. */
/** The Lock after choices, in minutes; null is Never. */
const LOCK_AFTER: [number | null, string][] = [[null, "Never"], [15, "15 minutes"], [60, "1 hour"]];

/** How the vault opens: a TPM PIN, the passphrase, or remembered here. */
function SecuritySheet({ view, run, onClose }: { view: View; run: Run; onClose: () => void }) {
  const sheet = useRef<HTMLDivElement>(null);
  const [pick, setPick] = useState(view.remembered);
  const [adding, setAdding] = useState(false);
  const [pin, setPin] = useState("");
  const [again, setAgain] = useState("");
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  useEffect(() => void enter(sheet.current, "rise", 360), []);
  const save = () => void run(gateApi.remember(pick)).then(onClose);
  const addPin = async () => {
    setBusy(true);
    await run(gateApi.addPin(pin));
    setBusy(false);
    setAdding(false);
    setPin("");
    setAgain("");
  };
  return (
    <div className="sheet" ref={sheet}>
      <div className="head">
        <Glyph mark="key" />
        <div>
          <span className="lede">Security</span>
          <h2 className="display md">How it opens</h2>
        </div>
      </div>
      <div className="keep-buttons two">
        <button className={pick ? "" : "pick"} onClick={() => setPick(false)}>
          <Icon name="lock" /> Ask to unlock
        </button>
        <button className={pick ? "pick" : ""} onClick={() => setPick(true)}>
          <Icon name="key" /> Remember here
        </button>
      </div>
      {pick ? (
        <div className="warning" role="alert">
          <Icon name="alert" />
          <div>
            <b>Any program running as you could open your keys.</b>
            <p>
              KeyHandoff opens without asking, and stays open when the computer sleeps or the screen locks. Your
              computer's sign-in is the only lock left. Your passphrase and recovery code still work.
            </p>
          </div>
        </div>
      ) : (
        <>
          <p className="help">
            KeyHandoff asks when it starts, and again after the computer sleeps or the screen locks. While it's
            locked, no other program can open your keys.
          </p>
          <div className="pin-block">
            <span className="label">Lock after</span>
            <div className="keep-buttons" role="group" aria-label="Lock after">
              {LOCK_AFTER.map(([minutes, label]) => (
                <button key={label} className={view.lock_after === minutes ? "pick" : ""} onClick={() => void run(gateApi.setLockAfter(minutes))}>
                  {label}
                </button>
              ))}
            </div>
            <p className="help">How long KeyHandoff stays open while you're not using it.</p>
          </div>
          <div className="pin-block">
            <span className="label">PIN instead of the passphrase</span>
            {view.tpm === "missing" && (
              <p className="help">
                This needs a TPM, and none is turned on here. Many computers have one switched off in the firmware
                settings (AMD fTPM or Intel PTT).
              </p>
            )}
            {view.tpm === "no-access" && (
              <p className="help">
                This computer has a TPM, but KeyHandoff isn't allowed to use it yet. Run{" "}
                <span className="mono">sudo usermod -aG tss $USER</span>, then sign out and back in.
              </p>
            )}
            {view.tpm === "ready" && view.pin && !adding && (
              <p className="help">
                On. This computer's TPM checks the PIN and stops anyone guessing it.{" "}
                <button className="link inline" onClick={() => void run(gateApi.removePin())}>Turn off</button>
              </p>
            )}
            {view.tpm === "ready" && !view.pin && !adding && (
              <p className="help">
                A short PIN, checked by this computer's TPM, which stops anyone guessing it.{" "}
                <button className="link inline" onClick={() => setAdding(true)}>Add a PIN</button>
              </p>
            )}
            {adding && (
              <div className="pin-add">
                <input className="name-in" type="password" autoFocus value={pin} placeholder="PIN" aria-label="PIN" onChange={(e) => setPin(e.target.value)} />
                <input className="name-in" type="password" value={again} placeholder="Again" aria-label="PIN again" onChange={(e) => setAgain(e.target.value)} />
                <button className="btn secondary small" disabled={busy || pin.trim().length < 4 || pin !== again} onClick={() => void addPin()}>
                  {busy ? "Adding…" : "Add"}
                </button>
              </div>
            )}
          </div>
        </>
      )}
      <div className="pin-block">
        <span className="label">Backup</span>
        <p className="help">
          A file that opens only with your recovery code, so it's safe on a thumb drive or in cloud storage. Restore
          it when you set up KeyHandoff on a new computer.{" "}
          <button className="link inline" onClick={() => void run(gateApi.saveBackup().then(setSaved))}>
            {saved ? "Saved. Save another" : "Save a backup"}
          </button>
        </p>
      </div>
      <span className="grow-space" />
      <div className="btn-row">
        <button className="btn secondary" onClick={onClose}>{pick === view.remembered ? "Done" : "Cancel"}</button>
        <button className="btn primary grow" disabled={pick === view.remembered} onClick={save}>
          {pick ? "Remember on this computer" : "Ask to unlock"}
        </button>
      </div>
    </div>
  );
}

function AcceptSheet({ item, run }: { item: KeyView; run: Run }) {
  const sheet = useRef<HTMLDivElement>(null);
  useEffect(() => void enter(sheet.current, "rise", 360), [item.id]);
  return (
    <div className="sheet" ref={sheet}>
      <div className="head">
        <Glyph mark="check" />
        <div>
          <span className="lede">
            {item.from ? `${item.from} sent you a key` : "Your key"}
            {item.team ? ` for ${item.team}` : ""}
          </span>
          <h2 className="display md">{item.label}</h2>
        </div>
      </div>
      <div className="keep-block">
        <div className="keep-buttons" role="group" aria-label="How long to keep it">
          {KEEP_CHOICES.map((c) => (
            <button
              key={c.keep}
              className={item.keep === c.keep ? "pick" : ""}
              aria-pressed={item.keep === c.keep}
              onClick={() => void run(api.setKeep(item.id, c.keep).then(api.dismiss))}
            >
              <Icon name={c.icon} />
              {c.label}
            </button>
          ))}
        </div>
        <p className="help">{KEEP_HELP[item.keep]}</p>
      </div>
      <p className="help">It's in your keys. The copy in the chat can't be opened again.</p>
      <span className="grow-space" />
      <button className="btn primary" onClick={() => void api.dismiss()}>Done</button>
    </div>
  );
}

const approvalReasons: Record<NonNullable<ProgramView["miss"]>, string> = {
  no_match: "No current approval covers this request.",
  unverified_session: "", // Explained beside the one-use choice.
  different_session: "An approval for these keys belongs to another session.",
  different_folder: "An approval for these keys covers a different folder.",
  different_command: "The approved command or script differs from this one.",
  different_key: "The existing approval covers other keys.",
  expired: "Temporary access expired.",
  revoked: "Temporary access was revoked.",
  background: "Interactive approval does not cover this background request.",
  mixed: "The listed keys need approval for different reasons.",
};

/**
 * A program asks for kept keys, through a `handoff:` pointer or `keyhandoff run`.
 * The launch origin determines which approvals the sheet offers.
 */
// This check only selects the prompt. Rust verifies availability again on submit.
function useHello(enabled: boolean) {
  const [hello, setHello] = useState<boolean | null>(null);
  useEffect(() => {
    if (!enabled) return;
    let active = true;
    invoke<boolean>("hello_available").then(
      available => { if (active) setHello(available); },
      () => { if (active) setHello(null); },
    );
    return () => { active = false; };
  }, [enabled]);
  return hello;
}

function ProgramSheet({ program, run }: { program: ProgramView & { review_background?: boolean }; run: Run }) {
  const sheet = useRef<HTMLDivElement>(null);
  useEffect(() => void enter(sheet.current, "rise", 360), [program.path, program.folder, program.command]);
  const one = program.keys.length === 1;
  const agent = program.agent;
  const claudeRepeat = agent === "Claude Code repeat runner";
  const repeat = claudeRepeat || agent === "Codex repeat runner";
  const review = program.review_background;
  const [background, setBackground] = useState(false);
  const lasting = !agent && (review || !program.unattended || !!program.extends);
  const hello = useHello(!!lasting);
  const password = useRef<HTMLInputElement>(null);
  const [confirming, setConfirming] = useState(false);
  const allow = async (includeBackground: boolean) => {
    if (confirming) return;
    setConfirming(true);
    const pending = invoke<void>("answer", {
      id: program.id, answer: includeBackground ? "always-background" : "always",
      passphrase: password.current?.value ?? "",
    });
    if (password.current) password.current.value = "";
    try { await run(pending); } finally { setConfirming(false); }
  };
  useEffect(() => setBackground(false), [program.id]);
  return (
    <div className="sheet" ref={sheet}>
      <div className="head">
        <Glyph base="window" mark="key" />
        <div>
          <span className="lede">{review ? "Review background access for" : agent ? `${agent} wants` : "A program wants"} {one ? "a key" : `${program.keys.length} keys`}</span>
          <h2 className="display md">{program.name}</h2>
        </div>
      </div>
      <div className="facts">
        <div className="fact" title="The exact command">
          <SquareTerminal size={17} strokeWidth={1.75} aria-hidden />
          <span className="mono" style={repeat ? { whiteSpace: "pre-wrap", overflowWrap: "anywhere" } : undefined}>{program.command ?? program.name}</span>
        </div>
        <div className="fact" title="The folder it runs in">
          <Folder size={17} strokeWidth={1.75} aria-hidden />
          <span className="mono">{program.folder ?? "a folder KeyHandoff can't see"}</span>
        </div>
        <div className="fact on" title="The keys it asks for">
          <KeyRound size={17} strokeWidth={1.75} aria-hidden />
          <span>{program.keys.join(", ")}</span>
        </div>
      </div>
      <p className="help">
        {program.repeats_blocked && <strong role="status">KeyHandoff refused repeat requests. They will receive no keys from this prompt. </strong>}
        {program.miss && approvalReasons[program.miss] && approvalReasons[program.miss] + " "}
        {review ? (
          "Nothing runs now. This command can use these keys in this folder whenever KeyHandoff is unlocked, including scheduled runs. It may receive the actual values. A changed script asks again."
        ) : repeat ? (
          <>{program.session}. {claudeRepeat ? "This Claude worker can rerun only" : "This runner can rerun only"} the Python command above for up to 30 minutes. It receives real key values. Edits to the script or its dependencies by anyone can use or expose those keys. {claudeRepeat ? "Any chat or tool using this same Claude worker and session ID can rerun it. KeyHandoff cannot verify chat boundaries." : "Anyone controlling this terminal can request another run."} Choose Review access to revoke.</>
        ) : agent && !program.session ? (
          <>
            {program.unattended && `Started by ${program.unattended}. `}
            KeyHandoff can't tell {agent} chats apart here. Allow once covers only this request, so running it again asks again.
            {program.show_session_tip && " For repeat runs, try keyhandoff run in a dedicated agent CLI. If KeyHandoff verifies the session, you can allow the listed keys in this folder for up to 30 minutes."}
          </>
        ) : program.unattended ? (
          program.extends
            ? `Started by ${program.unattended}. You allowed this exact command in this folder yourself. Let it run in the background from now on? A changed script asks again.`
            : `Started by ${program.unattended}. Approval covers this request only. To let it run on its own, open a standalone terminal in this folder and add --review-background after keyhandoff run to review it without running it.`
        ) : agent ? (
          <><Bot size={13} strokeWidth={2} aria-hidden className="inline-ico" /> {program.session}. Allow any command from this session to use the listed keys in this folder for 30 minutes. Agent terminals cannot save background access, even when you type the command.</>
        ) : (
          "Always covers this exact command in this folder. A changed script asks again."
        )}
      </p>
      {!review && !agent && !program.unattended && (
        <label className="help bg-check">
          <input type="checkbox" checked={background} onChange={(e) => setBackground(e.target.checked)} />{" "}
          With Always, also when it runs in the background (a timer, cron, a service)
        </label>
      )}
      {program.session_image && (
        <details className="help"><summary>Agent executable</summary><span className="mono">{program.session_image}</span></details>
      )}
      {program.session && !repeat && (
        <button className="quiet" onClick={() => void run(api.answer(program.id, "30min"))}>Allow only this command for 30 min</button>
      )}
      {lasting && (hello === false
        ? <label className="help">Vault passphrase for lasting access
            <input className="name-in" ref={password} type="password" autoComplete="off" />
          </label>
        : <p className="help">Lasting access requires verification{hello ? " with Windows Hello" : ""}.</p>)}
      <span className="grow-space" />
      <div className="btn-row">
        <button className="btn secondary" onClick={() => void run(api.answer(program.id, "deny"))}>Deny</button>
        {!review && <button className="btn secondary" onClick={() => void run(api.answer(program.id, "once"))}>Allow once</button>}
        {program.session && !repeat && (
          <button className="btn primary grow" onClick={() => void run(api.answer(program.id, "session"))}>Allow for 30 minutes</button>
        )}
        {!review && !agent && !program.unattended && (
          <button className="btn primary grow" disabled={confirming} onClick={() => void allow(background)}>Always allow</button>
        )}
        {!agent && (review || (program.unattended && program.extends)) && (
          <button className="btn primary grow" disabled={confirming} onClick={() => void allow(true)}>{review ? "Always allow in the background" : "Allow in the background"}</button>
        )}
      </div>
      {repeat && (
        <button className="btn secondary" onClick={() => void run(api.answer(program.id, "30min"))}>Allow reruns with edits for 30 min</button>
      )}
    </div>
  );
}

/** A program under `keyhandoff run` tried to send a key's stand-in somewhere else, and was stopped. */
function AlertSheet({ alert }: { alert: AlertView }) {
  const sheet = useRef<HTMLDivElement>(null);
  useEffect(() => void enter(sheet.current, "rise", 360), [alert.at, alert.destination]);
  const teams = alert.shared_with;
  return (
    <div className="sheet" ref={sheet}>
      <div className="head">
        <Glyph base="window" mark="stop" />
        <div>
          <span className="lede">KeyHandoff stopped a leak</span>
          <h2 className="display md">{alert.key}</h2>
        </div>
      </div>
      <div className="chip">
        <Icon name="file" />
        <span className="mono">{alert.command}</span>
      </div>
      <p className="lede">
        It tried to send {alert.key}'s stand-in to <strong>{alert.destination}</strong>. Nothing left your computer, and the stand-in was never the key.
      </p>
      <p className="help">
        From now on, programs you start with keyhandoff run can't reach {alert.destination}
        {teams.length ? `, and neither can anyone on ${teams.join(", ")}` : ""}. If you didn't expect this, look at what{" "}
        <span className="mono">{alert.command}</span> runs.
      </p>
      <span className="grow-space" />
      <div className="btn-row">
        <button className="btn primary grow" autoFocus onClick={() => void api.dismiss()}>Done</button>
      </div>
    </div>
  );
}

/** Your card is on the clipboard; it can also be dragged out. */
function CardSheet({ fileName, computer, run }: { fileName: string; computer: string; run: Run }) {
  const sheet = useRef<HTMLElement>(null);
  const drag = useDragOut(() => void run(api.dragOut("request")));
  useEffect(() => void enter(sheet.current, "rise", 360), [fileName]);
  const [saved, setSaved] = useState(false);
  const [copied, setCopied] = useState(false);
  return (
    <section className="sheet receiving-sheet" ref={sheet} role="dialog" aria-labelledby="receiving-title">
      <h2 className="display md" id="receiving-title">Share your card</h2>
      <p className="lede">Give this file to someone so they can send you keys.</p>
      <div className="card-file" {...drag} title="Drag this card into a folder or message">
        <IdCard size={32}/><strong>{fileName}</strong><small>Drag card file</small>
      </div>
      <button className="btn primary" onClick={() => void run(api.saveCard().then(ok => { if (ok) setSaved(true); }))}>
        {saved ? <Check size={17}/> : <Download size={17}/>} {saved ? "Save another copy" : "Save card file"}
      </button>
      <button className="quiet" onClick={() => void run(api.copyRequest().then(() => setCopied(true)))}>{copied ? "Copied" : "Copy card instead"}</button>
      <details className="help"><summary>Card details</summary><p>For one recipient, up to 12 keys. Sharing copies of the same card with multiple senders does not guarantee separate deliveries — if sends overlap or run out, share a fresh card. Computer fingerprint: <span className="mono">{computer}</span>.</p></details>
      <span className="grow-space"/><button className="btn secondary" onClick={() => void run(api.dismiss())}>Done</button>
    </section>
  );
}

/** Someone's card was just opened: they're a contact now. */
function ContactSheet({ contact, onSend }: { contact: ContactView; onSend: (c: ContactView) => void }) {
  const sheet = useRef<HTMLDivElement>(null);
  useEffect(() => void enter(sheet.current, "rise", 360), [contact.id]);
  return (
    <div className="sheet" ref={sheet}>
      <div className="head">
        <Glyph mark="check" />
        <div>
          <span className="lede">Card added</span>
          <h2 className="display md">{contact.name}</h2>
        </div>
      </div>
      <p className="lede">
        {contact.sends_left === 0
          ? `${contact.name}'s card is used up. Ask ${contact.name} for a fresh card.`
          : contact.uncertain
            ? `${contact.name}'s card came from a restored backup, so its remaining sends (${contact.sends_left}) are uncertain. Ask ${contact.name} for a fresh card.`
            : `Up to ${contact.sends_left} ${contact.sends_left === 1 ? "send" : "sends"} left on this card. A card copied to other senders shares those sends, so ask ${contact.name} for a fresh card if sends fail or run low.`}
      </p>
      <p className="help">
        {contact.name}'s computer is <span className="mono">{contact.computer}</span>. If it matters, check it with them.
      </p>
      <span className="grow-space" />
      <div className="btn-row">
        <button className="btn secondary" onClick={() => void api.dismiss()}>Done</button>
        <button className="btn primary grow" onClick={() => onSend(contact)}>
          Send {contact.name} a key
        </button>
      </div>
    </div>
  );
}

/** At this many sends left or fewer, Send a key marks the contact: time to ask for a new card. */
const LOW_SENDS = 2;
const runningLow = (c: ContactView) => c.sends_left <= LOW_SENDS || c.uncertain;
const sendsLeft = (c: ContactView) =>
  c.sends_left === 0
    ? "card used up"
    : c.uncertain
      ? `${c.sends_left} ${c.sends_left === 1 ? "send" : "sends"} left (uncertain — ask for a new card)`
      : `${c.sends_left} ${c.sends_left === 1 ? "send" : "sends"} left`;

/** Who Send a key sends to: a contact or a team. */
/** `folder`: a team folder you keep; the key goes into its next version. */
type To = { team: boolean; id: string; name: string; folder?: boolean };

/** Send a key: pick a person or a team (unless `start` picked one), then one of your saved keys. */
function SendSheet({ view, run, start, onEdit, onClose }: { view: View; run: Run; start: To | null; onEdit: (t: TeamView | "new") => void; onClose: () => void }) {
  const sheet = useRef<HTMLDivElement>(null);
  const [to, setTo] = useState<To | null>(start);
  const [picked, setPicked] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // The contact whose Forget was clicked once; a second click forgets them.
  const [armed, setArmed] = useState<string | null>(null);
  useEffect(() => void enter(sheet.current, "rise", 360), [to === null]);
  const { contacts, teams } = view;
  if (to) {
    const selected = view.keys.find((k) => k.id === picked);
    const recipient = !to.team && !to.folder ? contacts.find((c) => c.id === to.id) : undefined;
    const send = (key: KeyView) => {
      setBusy(true);
      const action = to.folder ? api.shareWithFolderTeam(to.id, key.id) : to.team ? api.sendKeptToTeam(to.id, key.id) : api.sendKept(to.id, key.id);
      void run(action.then(onClose)).finally(() => setBusy(false));
    };
    return (
      <div className="sheet" ref={sheet}>
        <div className="hero">
          <h2 className="display md">Send to {to.name}</h2>
          <p className="lede">{view.keys.length ? "Which key?" : "You have no keys to send yet."}</p>
        </div>
        {recipient && (recipient.uncertain || recipient.sends_left === 0) && (
          <p className="help">
            {recipient.sends_left === 0
              ? `This card is used up. Ask ${recipient.name} for a fresh card.`
              : `This card came from a restored backup and its remaining sends are uncertain. Ask ${recipient.name} for a fresh card if a send doesn't open.`}
          </p>
        )}
        {view.keys.length ? (
          <div className="keys">
            {view.keys.map((k) => (
              <button key={k.id} className="key-row contact send-choice" aria-pressed={picked === k.id} onClick={() => setPicked(k.id)}>
                <span className="key-ico"><Icon name="key" /></span>
                <span className="who">
                  <span className="nm">{k.label}</span>
                  <span className="meta">
                    {k.from ? `From ${k.from}` : "Yours"}
                    {k.team ? ` · ${k.team}` : ""}
                  </span>
                </span>
              </button>
            ))}
          </div>
        ) : (
          <p className="help">Use <b>Add a key</b> on the home screen to keep a key first. Then you can send it to anyone on your list.</p>
        )}
        <span className="grow-space" />
        <div className="btn-row">
          <button className="btn secondary" disabled={busy} onClick={() => { setPicked(null); setTo(null); }}>Back</button>
          {selected && <button className="btn primary grow send-confirm" disabled={busy} onClick={() => send(selected)}>
            {to.folder ? "Share" : "Seal"} {selected.label} {to.folder ? "with" : "for"} {to.name}
          </button>}
        </div>
      </div>
    );
  }
  return (
    <div className="sheet" ref={sheet}>
      <div className="hero">
        <h2 className="display md">Send a key</h2>
        <p className="lede">{contacts.length ? "Who's it for?" : "Nobody to send to yet."}</p>
      </div>
      <button
        className="chip nearby-toggle"
        aria-pressed={view.nearby}
        title="Let people on this network find this computer. Only people on your list can send you keys."
        onClick={() => void run(api.setNearby(!view.nearby))}
      >
        <Icon name={view.nearby ? "check" : "users"} />
        <span>{view.nearby ? "Nearby is on: people on this network can find you" : "Find people on this network"}</span>
      </button>
      {view.nearby && <p className="help nearby-status">{nearbyStatus(contacts, view.nearby_others)}</p>}
      <button className="chip nearby-toggle" onClick={() => void run(api.startPairing())} title="Meet someone in person: both of you choose this, then compare a code.">
        <Icon name="user" />
        <span>Add someone nearby</span>
      </button>
      {view.folder_teams.length > 0 && (
        <div className="keys">
          <span className="label">Team folders</span>
          {view.folder_teams.map((t) => (
            <FolderTeamRows key={t.id} team={t} run={run} onPick={() => setTo({ team: true, folder: true, id: t.id, name: t.name })} />
          ))}
        </div>
      )}
      {teams.length > 0 && (
        <div className="keys">
          <span className="label">Teams</span>
          {teams.map((t) => (
            <div key={t.id} className="key-row">
              <button className="who contact" onClick={() => setTo({ team: true, id: t.id, name: t.name })}>
                <span className="key-ico"><Icon name="users" /></span>
                <span className="who">
                  <span className="nm">{t.name}</span>
                  <span className="meta">
                    {t.members.map((m) => m.name).join(", ")}
                    {t.members.filter(runningLow).map((m) => (
                      <span key={m.id} className="low"> · {m.name}: {sendsLeft(m)}</span>
                    ))}
                  </span>
                </span>
              </button>
              <button className="use always" onClick={() => onEdit(t)}>Edit</button>
            </div>
          ))}
        </div>
      )}
      {contacts.length ? (
        <div className="keys">
          {teams.length > 0 && <span className="label">People</span>}
          {contacts.map((c) => (
            <div key={c.id} className="key-row">
              <button className="who contact" onClick={() => setTo({ team: false, id: c.id, name: c.name })}>
                <span className="key-ico"><Icon name="user" /></span>
                <span className="who">
                  <span className="nm">{c.name}</span>
                  <span className="meta">
                    {c.nearby && <span className="near">Nearby · </span>}
                    <span className={runningLow(c) ? "low" : ""}>
                      {c.sends_left > 0 ? sendsLeft(c) : "Card used up: ask for a fresh card"}
                    </span>
                    {" · "}
                    <span className="mono">{c.computer}</span>
                  </span>
                </span>
              </button>
              <button
                className={`forget ${armed === c.id ? "sure" : ""}`}
                aria-label={`Forget ${c.name}`}
                title={`Forget ${c.name}. Keys you already sent stay with them.`}
                onClick={() => {
                  if (armed === c.id) void run(api.forgetContact(c.id));
                  else setArmed(c.id);
                }}
                onBlur={() => setArmed(null)}
              >
                {armed === c.id ? "Forget for good?" : <Icon name="close" />}
              </button>
            </div>
          ))}
        </div>
      ) : (
        <p className="help">
          Ask the person for their KeyHandoff card, then open it here: double-click it, drop it on this window, or paste it with
          Ctrl V.
        </p>
      )}
      <span className="grow-space" />
      <div className="btn-row">
        <button className="btn secondary grow" onClick={onClose}>Close</button>
        <button className="btn secondary grow" onClick={() => onEdit("new")}>
          <Icon name="users" /> New team
        </button>
      </div>
    </div>
  );
}

/** A team folder in Send a key: its row, then anyone asking to join it, for the keeper to add. */
function FolderTeamRows({ team, run, onPick }: { team: FolderTeamView; run: Run; onPick: () => void }) {
  // The person whose cross was clicked once; a second click removes them.
  const [armed, setArmed] = useState<string | null>(null);
  // Explicit opt-in member selection for reconciliation: always starts empty (unchecked).
  const [approved, setApproved] = useState<Record<string, boolean>>({});
  const [confirmEqual, setConfirmEqual] = useState(false);
  useEffect(() => {
    setApproved({});
    setConfirmEqual(false);
  }, [team.id, team.observed_version, team.quarantine_status]);
  const quarantined = team.keeping && team.authority !== "active";
  const toggleApproved = (id: string) => setApproved((prev) => ({ ...prev, [id]: !prev[id] }));
  const approvedList = team.reconcile_candidates.filter((c) => !c.missing_membership && approved[c.id]).map((c) => c.id);
  const meta = quarantined
    ? "Publishing paused — review before resuming"
    : team.waiting
      ? `Waiting for ${team.keeper} to add you`
      : team.members.length
        ? team.members.join(", ")
        : team.keeping
          ? "No one yet. People join from invite.handoff in the folder."
          : `Kept by ${team.keeper}`;
  return (
    <>
      <div className="key-row" title={team.folder}>
        {/* The keeper picks the team to share a key with it; members and quarantined keepers can't. */}
        <button className="who contact" disabled={!team.keeping || quarantined || team.members.length === 0} onClick={onPick}>
          <span className="key-ico"><Icon name="users" /></span>
          <span className="who">
            <span className="nm">{team.name}</span>
            <span className="meta">{meta}</span>
          </span>
        </button>
      </div>
      {quarantined && (
        <div className="warning">
          <Icon name="alert" />
          <div>
            <b>
              {team.authority === "restored_quarantined"
                ? "Restored team paused from publishing"
                : "Team folder diverged — publishing paused"}
            </b>
            {team.quarantine_message && <p>{team.quarantine_message}</p>}
            {team.rotation_warning && (
              <p>Previously disclosed provider credentials still need rotation with the provider.</p>
            )}
            {team.can_reconcile && team.observed_version !== null && (
              <div>
                <p>Select only members who should remain on {team.name} (all unchecked by default):</p>
                {team.reconcile_candidates.map((c) => (
                  <label key={c.id} className="meta" style={{ display: "block", margin: "4px 0" }}>
                    <input
                      type="checkbox"
                      disabled={c.missing_membership}
                      checked={!c.missing_membership && Boolean(approved[c.id])}
                      onChange={() => toggleApproved(c.id)}
                    />{" "}
                    {c.name} <span className="mono">{c.computer}</span>
                    {c.missing_membership ? " — missing verified membership file (wait for members/ sync or start a safe new team)" : ""}
                  </label>
                ))}
                {team.requires_equal_version_confirm && (
                  <label className="meta" style={{ display: "block", margin: "6px 0" }}>
                    <input
                      type="checkbox"
                      checked={confirmEqual}
                      onChange={(e) => setConfirmEqual(e.target.checked)}
                    />{" "}
                    I understand v{team.observed_version} matches my backup and cannot prove no offline removal happened elsewhere.
                  </label>
                )}
                <button
                  className="use always"
                  disabled={team.requires_equal_version_confirm && !confirmEqual}
                  onClick={() =>
                    void run(
                      api.reconcileFolderTeam(team.id, approvedList, team.observed_version!, confirmEqual),
                    )
                  }
                >
                  {approvedList.length === 0 ? "Reconcile with 0 members" : "Reconcile and resume"}
                </button>
              </div>
            )}
            <div style={{ marginTop: 6 }}>
              <button
                className="use always"
                onClick={() => void run(api.retireFolderTeam(team.id))}
                title="Remove this local team entry without changing folder files, then create a new team in a clean folder."
              >
                Start a safe new team / Retire
              </button>
            </div>
          </div>
        </div>
      )}
      {!quarantined && team.pending_publish && team.quarantine_message && (
        <div className="warning">
          <Icon name="alert" />
          <div>
            <b>Pending folder update</b>
            <p>{team.quarantine_message}</p>
          </div>
        </div>
      )}
      {team.to_replace.length > 0 && (
        <div className="warning">
          <Icon name="alert" />
          <div>
            <b>Replace with the provider: {team.to_replace.join(", ")}</b>
            <p>Someone who left still has these. Make new ones, then click Replace on each, and the team gets them.</p>
          </div>
        </div>
      )}
      {!quarantined && team.people.map((p) => (
        <div key={p.id} className="key-row">
          <span className="key-ico"><Icon name="user" /></span>
          <span className="who">
            <span className="nm">{p.name}</span>
            <span className="meta mono">{p.computer}</span>
          </span>
          <button
            className={`forget ${armed === p.id ? "sure" : ""}`}
            aria-label={`Take ${p.name} off ${team.name}`}
            title={`Take ${p.name} off ${team.name}. They get nothing new, and you see which keys to replace.`}
            onClick={() => (armed === p.id ? void run(api.removeFromTeam(team.id, p.id)) : setArmed(p.id))}
            onBlur={() => setArmed(null)}
          >
            {armed === p.id ? `Take off ${team.name}?` : <Icon name="close" />}
          </button>
        </div>
      ))}
      {!quarantined && team.asking.map((p) => (
        <div key={p.id} className="key-row">
          <span className="key-ico on"><Icon name="user" /></span>
          <span className="who">
            <span className="nm">{p.name} wants to join</span>
            <span className="meta">
              Their computer is <span className="mono">{p.computer}</span>
            </span>
          </span>
          <button className="use always" onClick={() => void run(api.turnAway(team.id, p.id))}>Not now</button>
          <button className="use always" onClick={() => void run(api.addToTeam(team.id, p.id))}>Add</button>
        </div>
      ))}
    </>
  );
}

/** What Nearby can see right now, and what to do about it. */
export function nearbyStatus(contacts: ContactView[], others: number): string {
  const near = contacts.filter((c) => c.nearby).map((c) => c.name);
  if (!near.length && !others) return "No one else on this network has Nearby on yet. Ask them to open KeyHandoff and turn it on.";
  const parts: string[] = [];
  if (near.length) parts.push(`${near.join(", ")} ${near.length === 1 ? "is" : "are"} nearby: pick them below to send straight to their computer.`);
  if (others) {
    const n = others === 1 ? "1 other computer here has" : `${others} other computers here have`;
    parts.push(`${n} Nearby on. To add them, both of you choose Add someone nearby.`);
  }
  return parts.join(" ");
}

/** Adding someone nearby: pick them, then compare the code on both screens. */
function PairingSheet({ pairing, run }: { pairing: PairingView; run: Run }) {
  const sheet = useRef<HTMLDivElement>(null);
  useEffect(() => void enter(sheet.current, "rise", 360), []);
  const cancel = () => void run(api.cancelPairing());
  if (pairing.with && pairing.code) {
    return (
      <div className="sheet" ref={sheet}>
        <div className="hero">
          <span className="lede">Compare with {pairing.with}</span>
          <h2 className="display pairing-code mono">{pairing.code}</h2>
        </div>
        <p className="lede">Does {pairing.with}'s screen show the same code? If it doesn't, someone may be in the middle: choose No.</p>
        <span className="grow-space" />
        <div className="btn-row">
          <button className="btn secondary" onClick={cancel}>No</button>
          <button className="btn primary grow" onClick={() => void run(api.confirmPairing())}>Yes, add {pairing.with}</button>
        </div>
      </div>
    );
  }
  return (
    <div className="sheet" ref={sheet}>
      <div className="hero">
        <h2 className="display md">Add someone nearby</h2>
        <p className="lede">
          {pairing.with ? `Waiting for ${pairing.with}'s card…` : "Ask them to choose Add someone nearby too, then pick them here."}
        </p>
      </div>
      <div className="keys">
        {pairing.people.length === 0 && <p className="help">No one nearby is adding people yet.</p>}
        {pairing.people.map((p) => (
          <div key={p.id} className="key-row">
            <button className="who contact" disabled={pairing.with !== null} onClick={() => void run(api.pairWith(p.id))}>
              <span className="key-ico"><Icon name="user" /></span>
              <span className="who">
                <span className="nm">{p.name}</span>
                <span className="meta mono">{p.computer}</span>
              </span>
            </button>
          </div>
        ))}
      </div>
      <span className="grow-space" />
      <div className="btn-row">
        <button className="btn secondary grow" onClick={cancel}>Cancel</button>
      </div>
    </div>
  );
}

/** A team invite you opened: who keeps the team, and Join. */
function InviteSheet({ invite, run }: { invite: InviteView; run: Run }) {
  const sheet = useRef<HTMLDivElement>(null);
  useEffect(() => void enter(sheet.current, "rise", 360), [invite.team]);
  const join = () =>
    void run(
      invite.folder
        ? api.joinTeam(null)
        : api.pickFolder().then((folder) => (folder ? api.joinTeam(folder) : undefined)),
    );
  return (
    <div className="sheet" ref={sheet}>
      <div className="head">
        <Glyph mark="send" />
        <div>
          <span className="lede">{invite.keeper} invited you to</span>
          <h2 className="display md">{invite.team}</h2>
        </div>
      </div>
      <p className="lede">
        {invite.folder
          ? `You'll join through this folder, and ${invite.keeper} adds you from there.`
          : `Pick your copy of the team's shared folder. ${invite.keeper} adds you from there.`}
      </p>
      {invite.folder && <p className="info mono">{invite.folder}</p>}
      <p className="help">
        {invite.keeper}'s computer is <span className="mono">{invite.computer}</span>. If it matters, check it with them.
      </p>
      <span className="grow-space" />
      <div className="btn-row">
        <button className="btn secondary" onClick={() => void run(api.closeInvite())}>Not now</button>
        <button className="btn primary grow" onClick={join}>
          {invite.folder ? `Join ${invite.team}` : "Pick folder and join"}
        </button>
      </div>
    </div>
  );
}

/**
 * Make or change a team: a name and some of your contacts. Welcome sends a
 * member every key you hold that was shared with the team.
 */
function TeamSheet({ team, contacts, run, onClose }: { team: TeamView | null; contacts: ContactView[]; run: Run; onClose: () => void }) {
  const sheet = useRef<HTMLDivElement>(null);
  const [name, setName] = useState(team?.name ?? "");
  const [picked, setPicked] = useState<string[]>(team?.members.map((m) => m.id) ?? []);
  const [review, setReview] = useState<WelcomePreview | null>(null);
  useEffect(() => void enter(sheet.current, "rise", 360), []);
  const saved = new Set(team?.members.map((m) => m.id) ?? []);
  const toggle = (id: string) => setPicked(picked.includes(id) ? picked.filter((p) => p !== id) : [...picked, id]);
  const save = () => void run(api.saveTeam(team?.id ?? null, name, picked).then(onClose));
  const openReview = (memberId: string) => {
    if (!team) return;
    void run(api.welcomePreview(team.id, memberId).then((preview) => setReview(preview)));
  };
  const resolveLegacy = (keyId: string, targetTeamId: string | null) => {
    if (!review) return;
    void run(
      api
        .resolveLegacyTeamKey(keyId, targetTeamId)
        .then(() => api.welcomePreview(review.team_id, review.recipient_id))
        .then((next) => setReview(next)),
    );
  };
  const sealWelcome = () => {
    if (!review) return;
    void run(
      api
        .welcome(
          review.team_id,
          review.recipient_id,
          review.keys.map((k) => k.id),
        )
        .then(() => setReview(null)),
    );
  };
  // A new team can live in a folder the team already syncs instead.
  const shareFolder = () =>
    void run(
      api.pickFolder().then((folder) => (folder ? api.makeFolderTeam(name, folder).then(onClose) : undefined)),
    );
  const canWelcome = !!team && (team.keys > 0 || team.legacy_conflicts > 0);
  return (
    <div className="sheet" ref={sheet}>
      <div className="hero">
        <h2 className="display md">{team ? team.name : "New team"}</h2>
        <p className="lede">
          {team
            ? `You hold ${team.keys} ${team.keys === 1 ? "key" : "keys"} shared with this team.`
            : "Share a key with everyone on it at once."}
        </p>
      </div>
      {team && team.legacy_conflicts > 0 && !review && (
        <p className="help">
          {team.legacy_conflicts} older name-only {team.legacy_conflicts === 1 ? "key matches" : "keys match"} {team.name}. Open Welcome to review and relink or keep unlinked before sending.
        </p>
      )}
      {review && (
        <div className="keys">
          <div className="key-row">
            <span className="who">
              <span className="nm">Welcome for {review.recipient_name}</span>
              <span className="meta mono">{review.recipient_computer} · {review.sends_left} sends left</span>
            </span>
          </div>
          {review.blocked_legacy.length > 0 && (
            <>
              <p className="help">
                Welcome is paused until each older name-only key matching {review.team_name} is resolved.
              </p>
              {review.blocked_legacy.map((legacy) => (
                <div key={legacy.id} className="key-row">
                  <span className="who">
                    <span className="nm">{legacy.label}</span>
                    <span className="meta">Legacy label: {legacy.legacy_team}</span>
                  </span>
                  <button className="use always" onClick={() => resolveLegacy(legacy.id, review.team_id)}>
                    Link to {review.team_name}
                  </button>
                  <button className="use" onClick={() => resolveLegacy(legacy.id, null)}>
                    Keep unlinked
                  </button>
                </div>
              ))}
            </>
          )}
          {review.keys.length > 0 ? (
            <p className="help">Keys to seal ({review.keys.length}): {review.keys.map((k) => k.label).join(", ")}</p>
          ) : (
            <p className="help">No keys are linked to {review.team_name} yet.</p>
          )}
          {review.keys.length > 0 && review.sends_left < review.keys.length && (
            <p className="help">
              {review.recipient_name}'s card only has {review.sends_left} {review.sends_left === 1 ? "send" : "sends"} left, but {review.team_name} has {review.keys.length} {review.keys.length === 1 ? "key" : "keys"}. Ask {review.recipient_name} for a new card first.
            </p>
          )}
          <div className="btn-row">
            <button className="btn secondary" onClick={() => setReview(null)}>Back</button>
            <button
              className="btn primary grow"
              disabled={review.blocked_legacy.length > 0 || review.keys.length === 0 || review.sends_left < review.keys.length}
              onClick={sealWelcome}
            >
              Seal welcome
            </button>
          </div>
        </div>
      )}
      <input className="name-in" value={name} maxLength={64} placeholder="Team name" aria-label="Team name" onChange={(e) => setName(e.target.value)} />
      <div className="keys">
        {contacts.map((c) => (
          <div key={c.id} className="key-row">
            <button className="who contact" onClick={() => toggle(c.id)} aria-pressed={picked.includes(c.id)}>
              <span className={`key-ico ${picked.includes(c.id) ? "on" : ""}`}>
                <Icon name={picked.includes(c.id) ? "check" : "user"} />
              </span>
              <span className="who">
                <span className="nm">{c.name}</span>
                <span className="meta">{c.sends_left} sends left{c.uncertain ? " · uncertain" : ""}</span>
              </span>
            </button>
            {canWelcome && saved.has(c.id) && (
              <button className="use always" onClick={() => openReview(c.id)} title={`Review keys to send ${c.name}`}>
                Welcome
              </button>
            )}
          </div>
        ))}
      </div>
      <p className="help">
        {team || contacts.length
          ? "Everyone on the team needs to have sent you their card. Anyone can set up the same team on their computer to share too."
          : "No cards yet? Keep the team in a folder you all sync instead, and people join from there."}
      </p>
      {!team && contacts.length > 0 && (
        <button className="btn secondary" onClick={shareFolder} title="Dropbox, Google Drive, OneDrive, a repo or a network share">
          <Icon name="file" /> Keep it in a shared folder
        </button>
      )}
      <span className="grow-space" />
      <div className="btn-row">
        {team && (
          <button className="btn secondary" onClick={() => void run(api.deleteTeam(team.id).then(onClose))}>Delete</button>
        )}
        <button className="btn secondary" onClick={onClose}>Cancel</button>
        {team || contacts.length ? (
          <button className="btn primary grow" onClick={save}>Save</button>
        ) : (
          <button className="btn primary grow" onClick={shareFolder} title="Dropbox, Google Drive, OneDrive, a repo or a network share">
            Pick the shared folder
          </button>
        )}
      </div>
    </div>
  );
}

function lifetime(k: KeyView): string {
  if (k.keep === "once") return "Opens once";
  if (k.expires_at === null) return "Kept";
  const days = Math.max(0, Math.ceil((k.expires_at * 1000 - Date.now()) / DAY_MS));
  return days <= 1 ? "Goes today" : `${days} days left`;
}

function describe(k: KeyView): string {
  const added = new Date(k.added_at * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short" });
  return `${k.label}, ${k.from ? `from ${k.from}` : "added by you"} on ${added}`;
}
type JobRow = {
  task: string; folder: string; command: string; keys: string[]; mapping: Record<string,string>; previous: string[];
  next: string; last: string; result: number; state: string; approved: boolean;
  delivery: {blocked: string[]; direct_hosts: Record<string,string[]>; action: string}; overnight: boolean; fingerprint: string; problem: string | null;
};
type JobList = { rows: JobRow[]; warning: string | null; active: string[]; saved: [string,string,string,string[]][] };
type JobEvent = { at: number; subject: string; action: string; keys: string[] };
type JobChoice = { action: string; title: string; detail: string; row?: JobRow; task?: string; fingerprint?: string };
const prettyTask = (name: string) => name.replace(/^\\/, "");
function AutomationDialog({ remembered, onClose, onSecurity }: { remembered: boolean; onClose: () => void; onSecurity: () => void }) {
  const [activity, setActivity] = useState(false);
  const [list, setList] = useState<JobList | null>(null);
  const [events, setEvents] = useState<JobEvent[]>([]);
  const [filter, setFilter] = useState("");
  const [choice, setChoice] = useState<JobChoice | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const password = useRef<HTMLInputElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const call = <T,>(action: string, c?: JobChoice, passphrase = "") => invoke<T>("automations", {
    action, task: c?.row?.task ?? c?.task ?? "", fingerprint: c?.row?.fingerprint ?? c?.fingerprint ?? "", passphrase,
  });
  async function refresh(log: boolean) {
    setBusy(true); setError("");
    try {
      if (log) {
        const [rows, warning] = await call<[JobEvent[],boolean]>("activity");
        setEvents(rows);
        if (warning) setError("Some history could not be verified or saved. This list may be incomplete.");
      } else { setList(await call<JobList>("list")); }
    } catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }
  useEffect(() => { void refresh(activity); }, [activity]);
  useEffect(() => { if (body.current) body.current.scrollTop = 0; if (!choice?.action.startsWith("arm-direct/")) password.current?.focus(); }, [choice, activity]);
  const change = (c: JobChoice | null) => { setChoice(c); setError(""); setNotice(""); };
  async function confirm(c: JobChoice) {
    setBusy(true); setError("");
    if (body.current) body.current.scrollTop = 0;
    try {
      const pending = call(c.action, c, password.current?.value);
      if (password.current) password.current.value = "";
      await pending;
      setChoice(null);
      setNotice(c.action.startsWith("arm") ? "Approved while locked. Keep KeyHandoff running. You can lock the vault now." : "Access updated. The Windows schedule hasn’t changed.");
      await refresh(false);
    } catch (e) { setError(String(e)); setBusy(false); }
  }
  const matching = events.filter(e => [e.subject,e.action,...e.keys].join(" ").toLowerCase().includes(filter.trim().toLowerCase()));
  const direct = choice?.action.startsWith("arm-direct/");
  const needsConfirmation = choice?.action === "approve" || choice?.action.startsWith("arm");
  const hello = useHello(!!needsConfirmation);
  function setup(r: JobRow) {
    if (remembered) { onSecurity(); return; }
    if (r.delivery.blocked.length) return;
    change({action:r.delivery.action,row:r,title:"Allow until revoked",
      detail:"Keep these keys available for this exact scheduled job when the vault locks. After a restart, unlock KeyHandoff once. You can stop access at any time."});
  }
  const details = (r: JobRow) => <div className="job-facts">
    <strong>Variables and saved keys</strong>{Object.entries(r.mapping).map(([variable,key]) => <div key={variable}>{variable} → {key}</div>)}
    <strong>Folder</strong><div>{r.folder}</div>
    <strong>Command</strong><div>{r.command}</div>
  </div>;
  return <VaultDialog className="history jobs" onClose={onClose}>
    <style>{`
      .jobs .job-body{overflow:auto;padding:14px 16px 18px;min-height:0;font-size:13px;line-height:1.45;overflow-wrap:anywhere}
      .jobs .history-head{padding:13px 16px;gap:8px}
      .jobs .tabs{display:flex;gap:5px;align-items:center;flex:1}
      .jobs .tabs button,.jobs .job-link{font:inherit;font-size:13px;padding:7px 9px;border-radius:7px;color:var(--text-2)}
      .jobs .tabs button[aria-pressed=true]{background:#c6b6ff20;color:var(--accent-ink);font-weight:600}
      .jobs .job-card{background:#ffffff05;border:1px solid var(--hair-strong);border-radius:12px;padding:14px;margin:0 0 12px}
      .jobs h3{font-size:15px;line-height:1.3;margin:0 0 7px;color:var(--text)}
      .jobs p{margin:6px 0 10px;color:var(--text-2)}
      .jobs .job-ok{color:#9ddcca}.jobs .job-warn{color:#ffc689}
      .jobs .job-facts{margin:10px 0;padding:0 0 4px;color:var(--text-2);white-space:pre-wrap;user-select:text}
      .jobs .job-facts strong{display:block;margin-top:9px;font-weight:500;font-size:11px;color:var(--text-3)}
      .jobs summary{cursor:pointer;font-size:12px;color:var(--accent-ink);padding:5px 0}
      .jobs .btn{width:100%;height:auto;min-height:36px;white-space:normal;padding:8px;margin-top:8px;font-size:13px}
      .jobs input{box-sizing:border-box;width:100%;background:#ffffff08;border:1px solid var(--hair-strong);color:var(--text);border-radius:7px;padding:10px}
      .jobs .event{border-bottom:1px solid var(--hair);padding:12px 0}
      .jobs time,.jobs small{display:block;color:var(--text-2);font-size:12px}
      .jobs button:disabled{opacity:.55}.jobs .job-link:hover{background:#ffffff0d}
    `}</style>
    <div className="history-inner">
      <header className="history-head">
        <div className="tabs">{["Automations","Activity"].map((t,i) => <button key={t} disabled={busy} aria-pressed={activity === Boolean(i)}
          onClick={() => { change(null); setActivity(Boolean(i)); }}>{t}</button>)}</div>
        {!choice && <button className="job-link" aria-label="Refresh" disabled={busy} onClick={() => void refresh(activity)}><RefreshCw size={15}/></button>}
        <button className="history-close" aria-label="Close" onClick={onClose}><X size={16}/></button>
      </header>
      <div className="job-body" ref={body}>
        {busy && <p role="status">{choice ? "Checking access…" : activity ? "Reading activity…" : "Checking Windows tasks…"}</p>}
        {error && <p role="alert" className="job-warn">{error}</p>}
        {notice && <p role="status" className="job-ok">{notice}</p>}
        {choice ? <form onSubmit={e => {e.preventDefault(); if (!busy) void confirm(choice);}}>
          <h3>{choice.title}</h3>
          <strong>{prettyTask(choice.row?.task ?? choice.task ?? "")}</strong>
          <p>{choice.detail}</p>
          {direct && choice.row && <section className="job-card">
            <strong className="job-warn">PowerShell gets real keys</strong>
            <p>PowerShell can use these keys anywhere. KeyHandoff cannot limit this job to the listed servers.</p>
            {Object.entries(choice.row.delivery.direct_hosts).map(([name,hosts]) => <div key={name}><strong>{name}</strong> · {hosts.join(", ")}</div>)}
            <p>Other programs keep their existing server settings.</p>
          </section>}
          {choice.row && details(choice.row)}
          {direct && <label style={{display:"flex",alignItems:"flex-start",gap:9,margin:"12px 0"}}>
            <input style={{width:16,height:16,flexShrink:0}} type="checkbox" required/>
            <span>I trust this job to receive the real keys while the vault is locked.</span>
          </label>}
          {needsConfirmation && <>{!direct && <p className="job-warn">PowerShell receives the actual key values. Only approve scripts and folders you trust, including other files the script loads.</p>}
            {hello === false ? <label>Vault passphrase<input ref={password} type="password" autoComplete="off" required/></label>
              : <p>Confirm access{hello ? " with Windows Hello" : ""} to continue.</p>}</>}
          <button className="btn primary" disabled={busy}>{choice.title}</button>
          <button className="btn secondary" type="button" disabled={busy} onClick={() => change(null)}>Cancel</button>
        </form> : activity ? <>
          <h3>Recent activity</h3>
          <p>Up to 1,000 access and vault events on this computer. A successful exit doesn’t confirm report delivery.</p>
          <input type="search" placeholder="Find a job, key or result" aria-label="Filter activity" value={filter} onChange={e => setFilter(e.target.value)}/>
          {!busy && !matching.length && <p>{filter ? "No matching events." : "No events yet."}</p>}
          {matching.map((e,i) => <div className="event" key={i}>
            <time>{new Date(e.at*1000).toLocaleString()}</time>
            <strong className={/denied|unknown|refused|fail/i.test(e.action) ? "job-warn" : /Finished/.test(e.action) ? "job-ok" : ""}>{e.action}</strong>
            <div>{e.subject}</div><small>{e.keys.join(", ")}</small>
          </div>)}
        </> : list && <>
          {list.warning && <p className="job-warn">{list.warning}</p>}
          {list.rows.length === 0 && !list.warning && <><h3>No scheduled jobs found</h3><p>Windows tasks that start the installed KeyHandoff command directly appear here.</p></>}
          {list.rows.map(r => <section className="job-card" key={r.task}>
            <h3>{prettyTask(r.task)}</h3>
            <strong className={r.approved ? "job-ok" : "job-warn"}>{r.overnight ? "Approved while locked" : r.approved ? "Approved while unlocked" : "Needs review"}</strong>
            <p>{r.state === "Disabled" ? "Disabled in Windows" : r.state === "Running" ? "Running now" : r.next ? "Next run · " + r.next : "No next time reported"}</p>
            {r.last && <small>Windows last run · {r.last} · {r.result === 0 ? "Success" : "Result " + r.result}</small>}
            {r.problem && <p className="job-warn">{r.problem}</p>}
            {r.command && <>
              <p>Keys · {r.keys.join(", ")}</p>
              {r.previous.length > 0 && <><p className="job-warn">Also approved earlier · {r.previous.join(", ")}</p>
                <button className="job-link" onClick={() => change({action:"old",row:r,title:"Remove earlier approvals",detail:"Remove access to " + r.previous.join(", ") + " for this exact command and stop its locked access."})}>Remove earlier approvals</button></>}
              <details><summary>Review command and folder</summary>{details(r)}</details>
              {!r.problem && !r.approved && <button className="btn primary" onClick={() => change({action:"approve",row:r,title:"Approve background access",detail:"Allow this exact command and these keys in this folder whenever the vault is open. This includes other matching launches. Nothing runs now."})}>Review and approve</button>}
              {r.approved && !r.overnight && <>
                {r.delivery.blocked.length > 0 && <div role="note">
                  <strong className="job-warn">Locked access needs attention</strong>
                  {r.delivery.blocked.map((reason,i) => <p key={i}>{reason}</p>)}
                  <p>The job can still run with the vault open. Review its key list with the person who maintains the script.</p>
                </div>}
                {remembered && !r.delivery.blocked.length && <p>First choose <strong>Ask to unlock</strong> and save. You’ll return here to finish setup.</p>}
                {!remembered && r.delivery.action.startsWith("arm-direct/") && <p>Review direct key access for {Object.keys(r.delivery.direct_hosts).join(", ")}.</p>}
                <button className="btn primary" disabled={busy || r.delivery.blocked.length > 0} onClick={() => setup(r)}>Allow while locked</button>
              </>}
              {r.approved && <button className="job-link" onClick={() => change({action:"pause",row:r,title:"Pause background access",detail:"Stop automatic access for all keys for this command. Personal approvals stay in place. Windows may still try to run it."})}>Pause</button>}
              {r.approved && <button className="job-link" onClick={() => change({action:"revoke",row:r,title:"Revoke command access",detail:"Remove all saved personal and scheduled approvals for this command in this folder. This does not stop a run already in progress."})}>Revoke access</button>}
            </>}
          </section>)}
          {list.active.map(task => <section key={task} className="job-card">
            <strong>{prettyTask(task)}</strong><p>{list.rows.some(r => r.task === task && r.overnight) ? "No renewal needed. After a restart, unlock once to resume." : "Saved permission for an earlier or unavailable job. Only an exact match can use it."}</p>
            <button className="btn secondary" onClick={() => change({task,action:"stop",title:"Stop locked access",detail:"The job can still run when the vault is open."})}>Stop locked access</button>
          </section>)}
          {list.saved.length > 0 && <details><summary>All saved background approvals ({list.saved.length})</summary>
            <p>Includes older commands and removed tasks. Saved fingerprints cannot reconstruct the original arguments.</p>
            {list.saved.map(([id,program,folder,names]) => <section className="job-card" key={id+program+folder}>
              <strong>{names.join(", ")}</strong><p>{program}<br/>{folder}</p><small>Command {id.slice(0,12)}</small>
              <button className="btn secondary" onClick={() => change({action:"remove",fingerprint:id,title:"Remove saved approval",task:program,detail:folder+" · "+names.join(", ")+" · "+id.slice(0,12)+". Removes personal and background access for these saved grants."})}>Remove approval</button>
            </section>)}</details>}
          <p>Stay signed in and keep KeyHandoff running. After a restart, unlock once before the next job. Stopping access won’t stop a running program.</p>
        </>}
      </div>
    </div>
  </VaultDialog>;
}
