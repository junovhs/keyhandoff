// The homepage scenes share this. A scene is a fixed-size stage whose every position,
// fade and glyph is a function of one time t, so it can pause, loop or stand still
// on any frame and always look right.

export type Rect = { x: number; y: number; w: number; h: number };
export type Point = [number, number];
export const clamp = (v: number, a = 0, b = 1) => Math.min(b, Math.max(a, v));
export const mix = (a: number, b: number, k: number) => a + (b - a) * k;
export const io = (k: number) => (k < .5 ? 8 * k ** 4 : 1 - (-2 * k + 2) ** 4 / 2);
export const soft = (k: number) => k * k * (3 - 2 * k);
export const seg = (t: number, a: number, b: number, e = soft) => e(clamp((t - a) / (b - a)));
/** Up between a and b, down between c and d. */
export const win = (t: number, a: number, b: number, c: number, d: number) => seg(t, a, b) * (1 - seg(t, c, d));
/** A quick press and release centred on t0. */
export const press = (t: number, t0: number) => Math.max(0, 1 - Math.abs(t - t0) / .13);
export const between = (a: Rect, b: Rect, k: number, lift = 0): Rect => ({ x: mix(a.x, b.x, k), y: mix(a.y, b.y, k) - Math.sin(Math.PI * k) * lift, w: mix(a.w, b.w, k), h: mix(a.h, b.h, k) });
export const spot = (r: Rect, fx = .62, fy = .6): Point => [r.x + r.w * fx, r.y + r.h * fy];
/** Follow a list of [start, end, target] moves. */
export const glide = (t: number, from: Point, stops: [number, number, Point][]): Point => {
  let p = from;
  for (const [a, b, to] of stops) { const k = seg(t, a, b, io); if (k > 0) p = [mix(p[0], to[0], k), mix(p[1], to[1], k)]; }
  return p;
};
const HEX = "0123456789abcdef";
export const hash = (a: number, b: number, c: number) => { let h = (a * 374761393 + b * 668265263 + c * 2147483647) | 0; h = Math.imul(h ^ (h >>> 13), 1274126177); return ((h ^ (h >>> 16)) >>> 0) / 4294967296; };
export const hex = (h: number) => HEX[(h * 16) | 0];
/** Text turning into other text through ciphertext, k 0..1. */
export function scramble(from: string, to: string, k: number, t: number): string {
  const n = Math.round(mix(from.length, to.length, k));
  let s = "";
  for (let i = 0; i < n; i++) {
    const at = i / Math.max(1, n);
    s += k * 2.2 < at + .02 ? from[i] ?? hex(hash(i, 1, Math.floor(t * 24))) : (k - .5) * 2.2 > at ? to[i] ?? "" : hex(hash(i, 3, Math.floor(t * 24)));
  }
  return k <= 0 ? from : k >= 1 ? to : s;
}
export function show(el: HTMLElement | SVGElement, k: number, rise = 0) {
  el.style.opacity = `${k}`; el.style.visibility = k < .004 ? "hidden" : "visible";
  if (rise) el.style.transform = `translateY(${(1 - k) * rise}px)`;
}
/** Put a scene's cursor somewhere; `down` presses it. */
export function point(el: SVGElement, p: Point, opacity: number, down = 0) {
  el.style.opacity = `${opacity}`; el.style.transform = `translate(${p[0]}px,${p[1]}px) scale(${1 - down * .14})`;
}

export interface Scene {
  end: number;
  /** The frame shown when the reader prefers no motion. */
  still: number;
  /** On phones the stage keeps this many of its pixels in view, and follows focus(t). */
  narrow: number;
  focus: (t: number) => number;
  /** Extra limit on the stage's scale. */
  fit?: () => number;
  /** Empty stage pixels above the windows, which the beat bar takes over. */
  lead?: number;
  measure: (rect: (el: HTMLElement) => Rect, scale: number) => void;
  draw: (t: number, stage: HTMLElement) => void;
}

/** Seconds before t = 0 in which a scene lights up, so its start is never missed. */
const CUE = 1;
const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
const seeks: Record<string, (t: number) => void> = {};
// For checking a single frame: seekScene.handoff(6.2)
Object.assign(window, { seekScene: seeks });

/* One scene plays at a time: the one nearest the middle of the window, once scrolling
   has settled. It starts at its beginning, plays through and rests on its ending.
   A scene that has left the window is rewound, ready to be met again. */
interface Player { root: HTMLElement; seen: () => { share: number; off: number }; begin: () => void; sleep: () => void; rewind: () => void; awake: (on: boolean) => void }
const players: Player[] = [];
let active: Player | undefined;
function direct() {
  let best: Player | undefined, near = Infinity;
  for (const p of players) {
    const { share, off } = p.seen();
    p.awake(share > 0);
    if (!share) { p.rewind(); if (active === p) active = undefined; }
    if (share >= .6 && off < near) { best = p; near = off; }
  }
  if (!best || best === active) return;
  active?.sleep(); active = best; best.begin();
}
/* Stop near a scene and the page carries on the last little way to its middle. It only
   ever continues in the direction you were going, so it can't pull you back. */
let heading = 0, was = scrollY, glided = false;
function ease() {
  const section = active?.root.closest("section");
  if (reduced || glided || !section || innerWidth < 861 || innerHeight < 700) return;
  const r = section.getBoundingClientRect(), off = (r.top + r.bottom - innerHeight - 76) / 2;
  if (off * heading > 12 && Math.abs(off) < innerHeight * .24) { glided = true; scrollBy({ top: off, behavior: "smooth" }); }
}
let settle = 0;
const soon = () => { clearTimeout(settle); settle = window.setTimeout(() => { direct(); ease(); }, 130); };
addEventListener("scroll", () => { heading = Math.sign(scrollY - was) || heading; was = scrollY; soon(); }, { passive: true });
for (const kind of ["wheel", "touchmove", "keydown", "pointerdown"]) addEventListener(kind, () => { glided = false; }, { passive: true });
addEventListener("resize", soon);

export function play(name: string, make: ($: <T extends Element = HTMLElement>(s: string) => T, all: (s: string) => HTMLElement[]) => Scene) {
  const root = document.querySelector<HTMLElement>(`[data-scene="${name}"]`);
  if (!root) return;
  const $ = <T extends Element = HTMLElement>(s: string) => root.querySelector<T>(s)!;
  const scene = make($, (s) => [...root.querySelectorAll<HTMLElement>(s)]);
  const stage = $("[data-stage]"), view = $(".sc-view"), button = $<HTMLButtonElement>("[data-pause]"), scan = $("[data-scan]");
  const bar = $("[data-beats]"), beats = [...bar.querySelectorAll<HTMLButtonElement>("button")], at = beats.map((b) => Number(b.dataset.at));
  const W = stage.offsetWidth, H = stage.offsetHeight, stop = scene.end - .6;
  let scale = 1, camera = false;
  /** Where an element sits on the stage, ignoring every transform. */
  const rect = (el: HTMLElement): Rect => {
    let x = 0, y = 0, n: HTMLElement | null = el;
    while (n && n !== stage) { x += n.offsetLeft + (n === el ? 0 : n.clientLeft); y += n.offsetTop + (n === el ? 0 : n.clientTop); n = n.offsetParent as HTMLElement | null; }
    return { x, y, w: el.offsetWidth, h: el.offsetHeight };
  };
  const measure = () => {
    const w = view.clientWidth;
    camera = w < 760;
    scale = camera ? Math.min(1, w / scene.narrow) : Math.min(w / W, scene.fit?.() ?? clamp((innerHeight - 440) / H, .74, 1.25));
    view.style.height = `${H * scale}px`; view.style.marginTop = `${-(scene.lead ?? 0) * scale}px`;
    root.style.setProperty("--stage", `${camera ? w - 40 : W * scale}px`);
    scene.measure(rect, scale);
  };
  const tilt = [0, 0], aim = [0, 0];
  let t = -CUE, last = 0, running = false, held = reduced, awake = false, jumped = -9, raf = 0;
  const draw = () => {
    scene.draw(Math.max(0, t), stage);
    // Waiting scenes stand dim. The start is a line of light that crosses and switches them on.
    stage.style.opacity = `${mix(.55, 1, seg(t, -CUE + .15, -.1)) * mix(.45, 1, clamp((t - jumped) / .3))}`;
    const pass = clamp((t + CUE) / CUE);
    scan.style.transform = `translateX(${mix(-40, W + 40, soft(pass))}px)`; scan.style.opacity = `${Math.sin(Math.PI * pass)}`;
    beats.forEach((b, i) => {
      const to = at[i + 1] ?? stop, k = clamp((t - at[i]) / (to - at[i])), on = t >= at[i] && (t < to || i === beats.length - 1);
      b.style.setProperty("--p", `${k}`); b.style.setProperty("--new", `${on ? 1 - clamp((t - at[i]) / .7) : 0}`);
      if (b.hasAttribute("aria-current") !== on) on ? b.setAttribute("aria-current", "step") : b.removeAttribute("aria-current");
    });
    stage.style.transform = camera
      ? `translateX(${view.clientWidth / 2 - scene.focus(Math.max(0, t)) * scale}px) scale(${scale})`
      : `translateX(${(view.clientWidth - W * scale) / 2}px) scale(${scale}) perspective(2200px) rotateX(${tilt[1]}deg) rotateY(${tilt[0]}deg)`;
  };
  const label = () => {
    const state = running ? "playing" : t >= stop ? "done" : "paused";
    button.dataset.state = state; button.setAttribute("aria-label", state === "playing" ? "Pause animation" : state === "done" ? "Replay animation" : "Play animation");
  };
  const frame = (now: number) => {
    const dt = Math.min(.05, (now - last) / 1000); last = now;
    if (running && (t += dt) >= stop) { t = stop; running = false; label(); }
    tilt[0] += (aim[0] - tilt[0]) * .06; tilt[1] += (aim[1] - tilt[1]) * .06;
    draw();
    raf = awake && (running || Math.abs(aim[0] - tilt[0]) + Math.abs(aim[1] - tilt[1]) > .01) ? requestAnimationFrame(frame) : 0;
  };
  const wake = () => { if (!raf && awake) { last = performance.now(); raf = requestAnimationFrame(frame); } };
  const run = (on: boolean) => { running = on; label(); wake(); };
  const me: Player = {
    root,
    seen() { const r = view.getBoundingClientRect(), top = 76, seen = Math.min(r.bottom, innerHeight) - Math.max(r.top, top); return { share: Math.max(0, seen) / Math.min(r.height, innerHeight - top), off: Math.abs((r.top + r.bottom - innerHeight - top) / 2) }; },
    begin() { if (!held && t < stop) run(true); },
    sleep() { if (running) run(false); },
    rewind() { if (reduced || t === -CUE) return; t = -CUE; held = false; running = false; label(); draw(); },
    awake(on) { awake = on; if (on) wake(); },
  };
  /** The reader took over: this scene plays from here, whatever is centred. */
  const from = (to: number) => { if (active !== me) active?.sleep(); active = me; awake = true; held = false; t = to; run(true); };
  button.onclick = () => { if (running) { held = true; run(false); } else from(t >= stop || (reduced && t === scene.still) ? -CUE : t); };
  beats.forEach((b, i) => (b.onclick = () => {
    // Without motion a beat shows how it ends.
    if (reduced) { t = (at[i + 1] ?? scene.still + .05) - .05; label(); draw(); return; }
    jumped = at[i]; from(i ? at[i] : -CUE);
  }));
  seeks[name] = (to) => { held = true; running = false; jumped = -9; t = to; label(); draw(); };
  if (!reduced) addEventListener("pointermove", (e) => { if (e.pointerType !== "mouse") return; aim[0] = (e.clientX / innerWidth - .5) * 3.2; aim[1] = -(e.clientY / innerHeight - .5) * 2.2; wake(); }, { passive: true });
  document.fonts.ready.then(() => {
    if (reduced) t = scene.still;
    label();
    new ResizeObserver(() => { measure(); draw(); }).observe(view);
    addEventListener("resize", () => { measure(); draw(); });
    players.push(me); soon();
  });
}
