// Someone left. Swap the key.
import { type Rect, clamp, glide, hash, io, mix, play, point, press, seg, show, spot, win } from "./scene";

play("replace", ($, all) => {
  const cursor = $<SVGElement>("[data-cursor]"), team = $("[data-screen=team]"), caught = $("[data-screen=caught]"), warn = $("[data-warn]"), pages = $<SVGElement>(".pages");
  const lee = $("[data-person=Lee]"), sure = $("[data-sure]"), replace = $("[data-replace]"), cards = all("[data-card]"), olds = all("[data-old]"), slots = all("[data-slot]"), hollows = all(".rp-key .hollow"), news = all("[data-new]");
  const beams = [...document.querySelectorAll<SVGPathElement>("[data-scene=replace] .sc-beams path")];
  let R: { x: Rect; replace: Rect; slots: Rect[]; row: number };

  return {
    end: 9.8, still: 8.6, narrow: 420,
    focus: (t) => mix(330, 965, Math.max(win(t, 2.4, 3, 4.1, 4.6), seg(t, 5.1, 5.8, io))),
    measure(rect) {
      lee.style.height = "56px";
      R = { x: rect(sure), replace: rect(replace), slots: slots.map(rect), row: 56 };
      beams.forEach((b, i) => { const s = R.slots[i], y = s.y + s.h / 2; b.setAttribute("d", `M530 235C660 235 660 ${y} ${s.x} ${y}`); });
    },
    draw(t, stage) {
      show(team, 1 - seg(t, 3.75, 4.1)); show(caught, seg(t, 3.75, 4.1)); pages.classList.toggle("check", t > 4.05); pages.classList.toggle("none", t <= 4.05);
      const p1 = press(t, 1.15), p2 = press(t, 1.95), p3 = press(t, 5.05);
      show(sure, seg(t, 1.15, 1.3)); sure.style.transform = `scale(${1 - p2 * .05})`;
      // Lee's row closes up; Lee's line is cut.
      const gone = seg(t, 2.05, 2.55, io);
      lee.style.height = `${R.row * (1 - gone)}px`; lee.style.minHeight = "0"; lee.style.opacity = `${1 - gone}`;
      show(warn, seg(t, 2.4, 2.8), 10);
      replace.style.transform = `scale(${1 - p3 * .04})`; replace.style.backgroundPosition = `${seg(t, 4.2, 5.4) * 100}% 0`;
      point(cursor, glide(t, [470, 440], [[.3, 1, spot(R.x, .78)], [4.15, 4.85, spot(R.replace)]]), Math.max(win(t, .1, .35, 2.2, 2.5), win(t, 4, 4.3, 5.4, 5.7)), Math.max(p1, p2, p3));

      // The old key dies everywhere at once, with a flicker.
      olds.forEach((o, i) => { const k = seg(t, 2.95 + i * .06, 3.6 + i * .06); o.style.opacity = `${k <= 0 ? 1 : k >= 1 ? 0 : (1 - k) * (hash(i, Math.floor(t * 26), 2) > .45 ? 1 : .15)}`; });
      beams.forEach((b, i) => {
        const fresh = i < 2 ? seg(t, 5.25 + i * .18, 6.1 + i * .18, io) : 0, stale = i < 2 ? 1 - seg(t, 2.95, 3.5) : 1 - gone;
        b.style.strokeDasharray = "1"; b.style.strokeDashoffset = `${fresh ? 1 - fresh : 0}`;
        b.style.opacity = `${fresh ? 1 : stale * .3}`;
      });
      let lx = 330, ly = 235;
      news.forEach((n, i) => {
        const a = 5.25 + i * .18, k = seg(t, a, a + .85, io), s = R.slots[i], L = beams[i].getTotalLength(), at = beams[i].getPointAtLength(L * k), end = s.x + s.w / 2;
        const x = mix(at.x, end, seg(k, .8, 1)), land = win(t, a + .75, a + .9, a + 1, a + 1.9);
        n.style.visibility = t > a ? "visible" : "hidden"; n.style.opacity = `${seg(t, a, a + .15)}`;
        n.style.transform = `translate(${x - 35}px,${at.y - 55.5}px) scale(${mix(.45, .72, k)})`; n.style.setProperty("--burst", `${land}`);
        if (t > a) { lx = x; ly = at.y; }
      });
      cards.forEach((c, i) => { c.style.setProperty("--has", `${i < 2 ? seg(t, 5.9 + i * .18, 6.3 + i * .18) : 0}`); hollows[i].style.opacity = `${(1 - +olds[i].style.opacity) * (i < 2 ? 1 - seg(t, 5.95 + i * .18, 6.1 + i * .18) : 1)}`; c.style.opacity = `${i === 2 ? mix(1, .5, gone) : 1}`; });
      stage.style.setProperty("--lx", `${lx}px`); stage.style.setProperty("--ly", `${ly}px`); stage.style.setProperty("--lit", `${.45 + clamp(win(t, 5.1, 5.6, 6.6, 7.6)) * .5}`);
    },
  };
});
