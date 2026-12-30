// Get the secrets out of your .env.
import { type Rect, between, clamp, glide, io, mix, play, point, press, scramble, seg, show, spot, win } from "./scene";

play("keep", ($, all) => {
  const cursor = $<SVGElement>("[data-cursor]"), start = $("[data-import]"), seal = $("[data-seal]"), count = $("[data-count]");
  const empty = $("[data-screen=empty]"), home = $("[data-screen=home]"), sheet = $("[data-screen=import]");
  const vals = all("[data-val]"), ptrs = all("[data-ptr]"), chips = all("[data-chip]"), rows = all(".ledger-row");
  const texts = chips.map((c) => c.querySelector<HTMLElement>("[data-text]")!), icons = chips.map((c) => c.querySelector<HTMLElement>(".kp-ico")!);
  const beams = [...document.querySelectorAll<SVGPathElement>("[data-scene=keep] .sc-beams path")];
  const from = vals.map((v) => v.textContent!), to = rows.map((r) => r.dataset.row!);
  let R: { start: Rect; seal: Rect; vals: Rect[]; rows: Rect[]; ends: number[] };
  const T0 = 3.15, GAP = .42, FLY = 1.15;

  return {
    end: 9.4, still: 8, narrow: 460,
    focus: (t) => mix(mix(250, 950, seg(t, .5, 1.1, io)), mix(250, 950, seg(t, 4.2, 5.2, io)), seg(t, 2.65, 3.1, io)),
    measure(rect) {
      R = { start: rect(start), seal: rect(seal), vals: vals.map(rect), rows: rows.map(rect), ends: ptrs.map((p) => { const r = rect(p); return r.x + r.w; }) };
      beams.forEach((b, i) => {
        const x1 = R.ends[i] + 14, y1 = R.vals[i].y + R.vals[i].h / 2, x2 = R.rows[i].x, y2 = R.rows[i].y + R.rows[i].h / 2, m = (x1 + x2) / 2;
        b.setAttribute("d", `M${x1} ${y1}C${m} ${y1} ${m} ${y2} ${x2} ${y2}`);
      });
    },
    draw(t, stage) {
      show(empty, 1 - seg(t, 1.3, 1.6)); show(sheet, win(t, 1.35, 1.75, 2.8, 3.15), 16); show(home, seg(t, 2.8, 3.15));
      const p1 = press(t, 1.2), p2 = press(t, 2.65);
      start.style.transform = `scale(${1 - p1 * .03})`; start.style.background = `rgba(255,255,255,${.04 + win(t, .9, 1.1, 1.3, 1.6) * .07})`;
      seal.style.transform = `scale(${1 - p2 * .04})`; seal.style.backgroundPosition = `${seg(t, 1.5, 3) * 100}% 0`;
      point(cursor, glide(t, [R.start.x + 210, 420], [[.35, 1.1, spot(R.start)], [1.75, 2.5, spot(R.seal)]]), win(t, .15, .4, 2.9, 3.2), Math.max(p1, p2));

      let landed = 0, lx = 250, ly = 240;
      chips.forEach((chip, i) => {
        const a = T0 + i * GAP, k = seg(t, a, a + FLY, io), flying = t > a - .25 && t < a + FLY, done = t >= a + FLY;
        if (done) landed++;
        const c = between(R.vals[i], R.rows[i], k, 34);
        chip.style.visibility = flying ? "visible" : "hidden";
        chip.style.transform = `translate(${c.x}px,${c.y}px) scale(${1 + Math.sin(Math.PI * clamp((t - a + .25) / (FLY + .25))) * .12})`;
        chip.style.width = `${c.w}px`; chip.style.height = `${c.h}px`;
        chip.style.setProperty("--k", `${k}`); chip.style.setProperty("--lift", `${seg(t, a - .25, a)}`);
        texts[i].textContent = scramble(from[i], to[i], clamp(k * 1.15 - .05), t);
        texts[i].style.fontSize = `${mix(20, 14, k)}px`;
        icons[i].style.opacity = `${seg(k, .55, .9)}`; icons[i].style.width = `${24 * seg(k, .4, .85)}px`; icons[i].style.marginRight = `${12 * seg(k, .4, .85)}px`;
        vals[i].style.opacity = t > a - .25 ? "0" : "1";
        // The pointer types itself into the gap the value left.
        const type = clamp((t - a - .12) / .5); ptrs[i].style.clipPath = `inset(-4px ${(1 - type) * 100}% -4px 0)`; ptrs[i].style.visibility = type ? "visible" : "hidden";
        beams[i].style.strokeDashoffset = `${1 - k}`; beams[i].style.opacity = `${(k > 0 ? 1 : 0) * mix(1, .45, seg(t, a + FLY, a + FLY + 1.2))}`;
        rows[i].style.opacity = done ? "1" : "0"; rows[i].style.setProperty("--glow", `${done ? mix(1, .3, seg(t, a + FLY, a + FLY + 1)) : 0}`);
        if (flying) { lx = c.x + c.w / 2; ly = c.y; }
      });
      if (landed === 3) { lx = 960; ly = 300; }
      count.textContent = landed === 1 ? "1 key" : `${landed} keys`;
      stage.style.setProperty("--lx", `${lx}px`); stage.style.setProperty("--ly", `${ly}px`); stage.style.setProperty("--lit", `${.45 + win(t, 3, 3.4, 5.2, 6.2) * .5}`);
    },
  };
});
