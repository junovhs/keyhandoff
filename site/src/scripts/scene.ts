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
  measure: (rect: (el: HTMLElement) => Rect, scale: number) => void;
  draw: (t: number, stage: HTMLElement) => void;
}

const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
const seeks: Record<string, (t: number) => void> = {};
// For checking a single frame: seekScene.handoff(6.2)
Object.assign(window, { seekScene: seeks });

export function play(name: string, make: ($: <T extends Element = HTMLElement>(s: string) => T, all: (s: string) => HTMLElement[]) => Scene) {
  const root = document.querySelector<HTMLElement>(`[data-scene="${name}"]`);
  if (!root) return;
  const $ = <T extends Element = HTMLElement>(s: string) => root.querySelector<T>(s)!;
  const scene = make($, (s) => [...root.querySelectorAll<HTMLElement>(s)]);
  const stage = $("[data-stage]"), view = $(".sc-view"), button = $<HTMLButtonElement>("[data-pause]");
  const W = stage.offsetWidth, H = stage.offsetHeight;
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
    scale = camera ? Math.min(1, w / scene.narrow) : Math.min(w / W, scene.fit?.() ?? 1.08);
    view.style.height = `${H * scale}px`;
    scene.measure(rect, scale);
  };
  const tilt = [0, 0], aim = [0, 0];
  let t = 0, last = 0, paused = reduced, onScreen = false, raf = 0;
  const draw = () => {
    scene.draw(t, stage);
    stage.style.opacity = `${Math.min(seg(t, 0, .5), 1 - seg(t, scene.end - .5, scene.end))}`;
    stage.style.transform = camera
      ? `translateX(${view.clientWidth / 2 - scene.focus(t) * scale}px) scale(${scale})`
      : `translateX(${(view.clientWidth - W * scale) / 2}px) scale(${scale}) perspective(2200px) rotateX(${tilt[1]}deg) rotateY(${tilt[0]}deg)`;
  };
  const frame = (now: number) => {
    const dt = Math.min(.05, (now - last) / 1000); last = now;
    if (!paused) t = (t + dt) % scene.end;
    tilt[0] += (aim[0] - tilt[0]) * .06; tilt[1] += (aim[1] - tilt[1]) * .06;
    draw();
    raf = onScreen && (!paused || Math.abs(aim[0] - tilt[0]) + Math.abs(aim[1] - tilt[1]) > .01) ? requestAnimationFrame(frame) : 0;
  };
  const wake = () => { if (!raf && onScreen) { last = performance.now(); raf = requestAnimationFrame(frame); } };
  const label = () => { button.setAttribute("aria-label", paused ? "Play animation" : "Pause animation"); button.toggleAttribute("data-paused", paused); };
  button.onclick = () => { paused = !paused; if (!paused && t === scene.still) t = 0; label(); wake(); };
  label();
  seeks[name] = (at) => { paused = true; label(); t = at; draw(); };
  if (!reduced) addEventListener("pointermove", (e) => { if (e.pointerType !== "mouse") return; aim[0] = (e.clientX / innerWidth - .5) * 3.2; aim[1] = -(e.clientY / innerHeight - .5) * 2.2; wake(); }, { passive: true });
  document.fonts.ready.then(() => {
    t = reduced ? scene.still : 0;
    new ResizeObserver(() => { measure(); draw(); }).observe(view);
    new IntersectionObserver(([e]) => { onScreen = e.isIntersecting; wake(); }, { threshold: .3 }).observe(root);
  });
}
