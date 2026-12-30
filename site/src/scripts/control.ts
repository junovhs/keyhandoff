// AI asks. You decide.
import { type Rect, between, clamp, glide, io, mix, play, point, press, seg, show, spot, win } from "./scene";

play("control", ($, all) => {
  const cursor = $<SVGElement>("[data-cursor]"), term = $("[data-term]"), typed = $("[data-type]"), call = $("[data-call]"), wait = $("[data-wait]"), done = $("[data-done]");
  const kh = $("#ct-win"), ask = $("[data-screen=ask]"), home = $("[data-screen=home]"), once = $("[data-once]"), chip = $("[data-chip]"), dots = all("[data-wait] i");
  const prompt = typed.textContent!;
  let R: { once: Rect; wait: Rect; key: Rect };

  return {
    end: 9.2, still: 3.4, narrow: 440,
    focus: (t) => mix(mix(250, 910, seg(t, 1.9, 2.6, io)), 250, seg(t, 4.3, 5, io)),
    measure(rect) { const f = rect($(".fact.on")); R = { once: rect(once), wait: rect(wait), key: { ...f, w: 110, h: 40, x: f.x + 6, y: f.y + 3 } }; },
    draw(t, stage) {
      typed.textContent = `> ${prompt.slice(0, Math.round(clamp((t - .3) / .7) * prompt.length))}`;
      show(call, seg(t, 1.1, 1.3), 6);
      show(wait, win(t, 1.5, 1.7, 4.95, 5.1)); dots.forEach((d, i) => (d.style.opacity = `${.25 + .75 * clamp(Math.sin(t * 5 - i * .9))}`));
      show(done, seg(t, 5.05, 5.4), 8);

      // KeyHandoff comes to the front with the question, and steps back once you answer.
      const up = seg(t, 1.85, 2.5, (k) => 1 - (1 - k) ** 4), back = seg(t, 4.6, 5.4);
      kh.style.opacity = `${up}`; kh.style.transform = `translateY(${(1 - up) * 70}px) scale(${mix(.93, 1, up) - back * .035})`;
      const ring = win(t, 2.1, 2.5, 2.7, 3.7);
      kh.style.setProperty("--ring", `${ring}`);
      kh.style.setProperty("--on", `${1 - back * .8 + seg(t, 6.6, 7.4) * .5}`); term.style.setProperty("--on", `${mix(1, .25, win(t, 2, 2.6, 4.2, 4.9))}`);
      show(ask, 1 - seg(t, 4.3, 4.65)); show(home, seg(t, 4.3, 4.65));

      const p = press(t, 3.95), hover = win(t, 3.5, 3.75, 4.3, 4.5);
      once.style.transform = `scale(${1 - p * .06})`; once.style.setProperty("--hot", `${clamp(p * 2 + win(t, 3.93, 4, 4.3, 4.5))}`); once.style.borderColor = `rgba(255,255,255,${.14 + hover * .4})`;
      point(cursor, glide(t, [1060, 480], [[2.7, 3.75, spot(R.once)]]), win(t, 2.5, 2.8, 4.3, 4.6), p);

      // The key goes where you let it, once.
      const k = seg(t, 4.1, 5, io), c = between(R.key, { ...R.wait, w: 110, h: 40, y: R.wait.y - 4 }, k, 46);
      chip.style.visibility = t > 4.02 && t < 5.15 ? "visible" : "hidden"; chip.style.opacity = `${win(t, 4.02, 4.12, 4.95, 5.12)}`;
      chip.style.transform = `translate(${c.x}px,${c.y}px)`; chip.style.width = `${c.w}px`; chip.style.height = `${c.h}px`; chip.style.setProperty("--k", "1");
      const lx = t < 2 ? 330 : t < 4.1 ? mix(330, 850, up) : c.x + 50;
      stage.style.setProperty("--lx", `${lx}px`); stage.style.setProperty("--ly", "250px"); stage.style.setProperty("--lit", `${.4 + ring * .6 + win(t, 4.1, 4.4, 5, 6) * .5}`);
    },
  };
});
