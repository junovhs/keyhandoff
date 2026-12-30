// The hero scene: Ben sends Ann a key, and it makes no difference what carries it.
import { type Point, type Rect, between, clamp, glide, hash, hex, io, mix, play, point, press, seg, show, spot, win } from "./scene";

play("handoff", ($, all) => {
const ben = $("#sc-ben"), ann = $("#sc-ann"), chat = $("[data-chat]");
const screens = {
  benHome: $("#sc-ben [data-screen=home]"), send: $("[data-screen=send]"), sealed: $("[data-screen=sealed]"),
  annHome: $("#sc-ann [data-screen=home]"), accept: $("[data-screen=accept]"),
};
const fly = $("[data-fly]"), card = $("[data-card]"), flyRow = $(".fly-row"), flyCard = $(".fly-card");
const cursor = $<SVGElement>("[data-cursor]"), canvas = $<HTMLCanvasElement>("[data-bytes]"), ctx = canvas.getContext("2d")!;
const sendBtn = $("[data-send]"), pick = $("[data-pick]"), sealBtn = $("[data-seal]"), keep = $("[data-keep]");
const newRow = $("#sc-ann .ledger-row.new"), count = $("#sc-ann [data-count]"), reply = $("[data-reply]");
const railLit = $(".sc-rail i");

const fileName = $("[data-file-name]");
const channels = all("[data-channel]"), dock = all("[data-dock]");

const END = 16.9;
/* The file waits in the middle while the places that could carry it flip past. The rest
   of the scene is written as if that pause weren't there. */
const HOLD = 6.6, PAUSE = 2.5, FLIPS = [0, 6.8, 7.4, 8, 8.6];
const story = (t: number) => (t < HOLD ? t : Math.max(HOLD, t - PAUSE));
const ROW_H = 44;
let R: Record<"row" | "ben" | "chat" | "ann" | "land" | "send" | "seal" | "keep" | "lens", Rect>;
let dpr = 1;

function cardAt(t: number): Rect {
  if (t < 4.2) return between(R.row, R.ben, seg(t, 3.3, 4.15, io));
  if (t < 6.5) return between(R.ben, R.chat, seg(t, 5, 6.4, io), 26);
  if (t < 9) return between(R.chat, R.ann, seg(t, 7.35, 8.6, io), 26);
  return between(R.ann, R.land, seg(t, 10.3, 11.05, io));
}


/* Ciphertext. Each cell of a fixed grid holds a hex digit that re-rolls on its own
   beat; the sealed card is visible only as the cells it lights. */
const CW = 9.4, CH = 13.2;
const PEARL = [[221, 213, 255], [196, 236, 230], [244, 212, 232], [211, 205, 255], [203, 238, 238]];
const pearl = (k: number, a: number) => { const f = clamp(k) * 3.999, i = f | 0, u = f - i, p = PEARL[i], q = PEARL[i + 1]; return `rgba(${mix(p[0], q[0], u) | 0},${mix(p[1], q[1], u) | 0},${mix(p[2], q[2], u) | 0},${a})`; };
function cipher(t: number, c: Rect, power: number, churn: number) {
  const x0 = c.x - R.lens.x - 1, y0 = c.y - R.lens.y - 1;
  if (power < .01 || x0 > R.lens.w || x0 + c.w < 0) return;
  ctx.save();
  ctx.beginPath(); ctx.roundRect(x0, y0, c.w, c.h, 13);
  ctx.fillStyle = "#0e0c16"; ctx.fill();
  ctx.strokeStyle = pearl(.5 + .5 * Math.sin(t * 1.3), .5 * power); ctx.lineWidth = 1; ctx.stroke();
  ctx.clip();
  const from = Math.floor(x0 / CW), to = Math.ceil((x0 + c.w) / CW);
  for (let i = from; i <= to; i++) for (let j = Math.floor(y0 / CH); j <= Math.ceil((y0 + c.h) / CH); j++) {
    const seed = hash(i, j, 7), beat = Math.floor(t * (3 + seed * 13) * churn + seed * 50), h = hash(i, j, beat);
    const px = i * CW, py = j * CH, edge = clamp(Math.min(px - x0, x0 + c.w - px - CW, py - y0 + 5, y0 + c.h - py - CH + 5) / 16, .25);
    const sweep = Math.exp(-(((px - x0) / c.w - ((t * .55) % 1.6) + .3) ** 2) * 60);
    ctx.fillStyle = pearl((px - x0) / c.w + (h - .5) * .2, power * edge * clamp(.24 + h * .62 + sweep * .7));
    ctx.fillText(hex(h), px, py + CH - 2.5);
  }
  ctx.restore();
}
function drawLens(t: number, c: Rect, now: number) {
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, R.lens.w, R.lens.h);
  ctx.font = '500 11.5px "Geist Mono Variable", monospace';
  if (t > 5 && t < 9) cipher(now, c, 1, 1);
  // What Slack keeps: the same bytes, going cold once Ann has opened the file.
  if (t >= 7.35) cipher(now, R.chat, mix(1, .6, seg(t, 7.6, 9)), .35);
  // The boundary lights where the card is crossing it.
  for (const [edge, dir] of [[0, 1], [R.lens.w - 2, -1]]) {
    const near = c.x < R.lens.x + edge && c.x + c.w > R.lens.x + edge && t > 5 && t < 9 ? 1 : 0;
    if (!near) continue;
    const y = c.y - R.lens.y, reach = 46;
    const across = clamp(Math.min(R.lens.x + edge - c.x, c.x + c.w - R.lens.x - edge) / 40);
    const g = ctx.createLinearGradient(edge, 0, edge + reach * dir, 0);
    g.addColorStop(0, `rgba(226,218,255,${.34 * across})`); g.addColorStop(1, "rgba(226,218,255,0)");
    ctx.fillStyle = g; ctx.fillRect(dir > 0 ? 0 : edge - reach, y - 8, reach + 2, c.h + 16);
    ctx.fillStyle = `rgba(255,255,255,${.95 * across})`; ctx.fillRect(edge, y - 8, 2, c.h + 16);
  }
}


function draw(now: number, stage: HTMLElement) {
  const t = story(now);
  // Which screen each window is on.
  show(screens.send, win(t, 1.35, 1.75, 3.3, 3.7), 16);
  show(screens.sealed, win(t, 3.45, 3.95, 7.5, 7.9), 0);
  show(screens.benHome, 1 - win(t, 1.35, 1.7, 7.5, 7.95));
  show(screens.accept, win(t, 8.05, 8.5, 10.25, 10.6), 18);
  show(screens.annHome, 1 - win(t, 8.05, 8.4, 10.25, 10.7));

  const c = cardAt(t), v = (cardAt(t + .012).x - cardAt(t - .012).x) / .024;
  const visible = t > 3.3 && t < 11.12;
  const asCard = t < 9 ? seg(t, 3.45, 3.95) : 1 - seg(t, 10.45, 10.95);
  const inLens = clamp(Math.min(c.x + c.w - R.lens.x, R.lens.x + R.lens.w - c.x) / 90);
  fly.style.visibility = visible ? "visible" : "hidden";
  // Tilts with its speed, and flattens as it goes under the glass so the two halves meet.
  const lean = clamp(v / 1500, -1, 1) * (1 - inLens);
  fly.style.transform = `translate(${c.x}px,${c.y}px) perspective(700px) rotateY(${lean * 26}deg) rotateZ(${lean * 4}deg)`;
  card.style.width = `${c.w}px`; card.style.height = `${c.h}px`;
  card.style.borderRadius = `${mix(8, 13, asCard)}px`;
  const flash = Math.max(win(t, 3.85, 4.05, 4.1, 4.9), win(t, 8.45, 8.65, 8.7, 9.4), win(t, 10.8, 11, 11, 11.1));
  card.style.boxShadow = `inset 0 1px 0 rgba(255,255,255,.14), 0 ${18 + Math.abs(lean) * 20}px 50px -18px rgba(214,205,255,${.5 + flash * .4}), 0 0 ${flash * 60}px rgba(221,213,255,${flash * .5})`;
  card.style.setProperty("--gx", `${50 + 60 * Math.sin(t * 1.1 + c.x / 260)}%`);
  card.style.setProperty("--gy", `${40 + 40 * Math.cos(t * .9)}%`);
  card.style.setProperty("--edge", `${115 + c.x * .3 + t * 20}deg`);
  card.style.setProperty("--sweep", `${mix(-60, 160, Math.max(seg(t, 3.75, 4.75), t > 8 ? seg(t, 8.45, 9.4) : 0) % 1)}%`);
  flyRow.style.opacity = `${1 - clamp(asCard * 1.8)}`; flyCard.style.opacity = `${clamp(asCard * 2 - 1)}`;

  // Controls answer the cursor.
  const p1 = press(t, 1.22), p3 = press(t, 3.12), p5 = press(t, 10.02);
  sendBtn.style.transform = `scale(${1 - p1 * .05})`; sendBtn.style.background = `rgba(255,255,255,${win(t, .9, 1.1, 1.3, 1.6) * .1})`;
  const picked = seg(t, 2.16, 2.34);
  pick.setAttribute("aria-pressed", t > 2.2 ? "true" : "false");
  pick.style.opacity = t > 3.3 && t < 7.9 ? "0" : "1";
  sealBtn.style.opacity = `${picked}`; sealBtn.style.transform = `translateY(${(1 - picked) * 8}px) scale(${1 - p3 * .04})`;
  sealBtn.style.backgroundPosition = `${seg(t, 2.3, 3.6) * 100}% 0`;
  keep.classList.toggle("pick", t > 9.95 && t < 11); keep.style.transform = `scale(${1 - p5 * .05})`;

  // Ann's new row opens, takes the key, and stays lit.
  const open = seg(t, 10.3, 10.8, io), has = t >= 11.05;
  newRow.style.height = `${ROW_H * open}px`; newRow.style.opacity = has ? "1" : "0";
  newRow.style.setProperty("--glow", `${has ? mix(1, .42, seg(t, 11.1, 12.4)) : 0}`);
  count.textContent = has ? "2 keys" : "1 key";

  // What carries it: each place slides over the last, and the row below marks which.
  show(reply, seg(t, 5.7, 6.2), 10);
  const place = FLIPS.filter((at) => now >= at).length - 1;
  channels.forEach((el, i) => { const k = i ? seg(now, FLIPS[i], FLIPS[i] + .2) : 1; el.style.visibility = i < place - 1 || !k ? "hidden" : "visible"; el.style.transform = `translateX(${(1 - k) * 100}%)`; });
  dock.forEach((el, i) => el.toggleAttribute("data-on", i === place));
  drawLens(t, c, now);
  show(fileName, seg(t, 6.1, 6.5) * (1 - seg(t, 7.2, 7.6)));
  fileName.toggleAttribute("data-dark", place === 1 || place === 4);

  // One cursor: Ben's until the file is in the chat, then Ann's.
  const held = t > 5 && t < 6.4;
  let p: Point;
  if (t < 7.5) p = held || t >= 6.4 && t < 7.5 ? spot(t >= 6.4 ? R.chat : c, .6, .62) : glide(t, [R.send.x + 60, 500], [[.35, 1.1, spot(R.send)], [1.5, 2.1, spot(R.row, .5)], [2.4, 3, spot(R.seal)], [4.15, 4.8, spot(R.ben, .6, .62)]]);
  else p = glide(t, [R.keep.x + 40, 500], [[9, 9.85, spot(R.keep, .55)]]);
  const cv = t < 7.5 ? win(t, .15, .4, 6.5, 6.8) : win(t, 8.8, 9.1, 10.3, 10.6);
  const down = Math.max(p1, press(t, 2.2), p3, p5, win(t, 4.82, 4.95, 6.38, 6.5));
  point(cursor, p, cv, down);

  // Attention: the column that matters is lit, the others wait. At rest all three are.
  const all = seg(t, 11.3, 12.1);
  const f = [1 - seg(t, 5.3, 6.1), win(t, 5, 5.7, 7.6, 8.4), seg(t, 7.7, 8.4)];
  [ben, chat, ann].forEach((el, i) => el.style.setProperty("--on", `${Math.max(f[i], all)}`));

  // The key is the light source: the grid and the rail answer to where it is.
  const lx = visible ? c.x + c.w / 2 : t < 5 ? mix(R.row.x + 170, R.ben.x + 118, seg(t, 3, 4)) : R.land.x + 160;
  stage.style.setProperty("--lx", `${lx}px`); stage.style.setProperty("--ly", `${visible ? c.y + c.h / 2 : 270}px`);
  stage.style.setProperty("--lit", `${mix(.5, 1, win(t, 3.4, 4.2, 10.8, 12.2))}`);
  const span = R.ann.x - R.ben.x;
  railLit.style.transform = `scaleX(${clamp((c.x - R.ben.x) / span) * (t > 5 ? 1 : 0)})`;
}

return {
  end: END, still: 15.1, narrow: 380, lead: 64, draw,
  // On a laptop the whole scene fits under the headline.
  fit: () => Math.min(1.2, Math.max(.74, (innerHeight - 470) / 524)),
  focus: (now) => { const t = story(now); return mix(mix(170, 620, seg(t, 5, 6.3, io)), 1070, seg(t, 7.35, 8.6, io)); },
  measure(rect, scale) {
    newRow.style.height = `${ROW_H}px`;
    R = { row: rect(pick), ben: rect($("[data-slot-ben]")), chat: rect($("[data-slot-chat]")), ann: rect($("[data-slot-ann]")), land: rect(newRow), send: rect(sendBtn), seal: rect(sealBtn), keep: rect(keep), lens: rect(chat) };
    $("[data-stage]").style.setProperty("--rail", `${R.chat.y + R.chat.h / 2}px`);
    dpr = Math.min(2.5, (devicePixelRatio || 1) * Math.max(1, scale));
    canvas.width = R.lens.w * dpr; canvas.height = R.lens.h * dpr;
  },
};
});
