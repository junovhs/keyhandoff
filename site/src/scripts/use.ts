// Run your code. Never paste a key.
import { clamp, io, mix, play, seg, show, soft, win } from "./scene";

play("use", ($, all) => {
  const cursor = $<SVGElement>("[data-cursor]"), typed = $("[data-type]"), stand = $<SVGElement>("[data-stand]"), draw0 = stand.querySelector("path")!;
  const hollow = $("[data-hollow]"), real = $("[data-real]"), line = $("[data-line]"), hot = $("[data-hot]");
  const ok = $("[data-ok]"), pass = $("[data-pass]"), panes = all("[data-col]"), kh = $("#us-win"), steps = all("[data-step]");
  const command = typed.textContent!, KW = 70, SPLIT = 580;
  const xAt = (t: number) => t < 3.35 ? mix(150, 520, seg(t, 2.2, 3.35, io)) : t < 4.25 ? mix(520, 640, seg(t, 3.35, 4.25, (k) => k)) : mix(640, 1000, seg(t, 4.25, 5.3, io));

  return {
    end: 9, still: 7.6, narrow: 380,
    focus: (t) => mix(mix(150, 580, seg(t, 2.3, 3.3, io)), 1010, seg(t, 4.3, 5.2, io)),
    measure() { cursor.style.display = "none"; },
    draw(t, stage) {
      const n = Math.round(clamp((t - .4) / 1) * command.length);
      typed.textContent = `$ ${command.slice(0, n)}${t < 2.2 && (t * 2.4) % 1 < .6 ? "▍" : ""}`;
      show(stand, seg(t, 1.5, 1.7)); draw0.style.strokeDashoffset = "0"; stand.style.clipPath = `inset(0 0 ${(1 - seg(t, 1.5, 2.1)) * 100}% 0)`;

      // One key crosses the line: hollow on the left of it, real on the right.
      const x = xAt(t), left = x - KW / 2, cut = clamp((SPLIT - left) / KW), bob = Math.sin(t * 2.2) * 2, on = t > 2.2;
      for (const el of [hollow, real]) { el.style.transform = `translate(${left}px,${222 + bob}px)`; el.style.visibility = on ? "visible" : "hidden"; }
      hollow.style.clipPath = `inset(-30px ${(1 - cut) * 100}% -30px -30px)`; real.style.clipPath = `inset(-60px -60px -60px ${cut > 0 ? `${cut * 100}%` : "-60px"})`;
      const near = Math.max(0, 1 - Math.abs(x - SPLIT) / 75);
      line.style.opacity = `${.16 + near * .84}`; line.style.transform = `scaleY(${.55 + soft(near) * .45})`;
      const land = win(t, 5.15, 5.35, 5.5, 6.4);
      real.style.setProperty("--burst", `${Math.max(near * .7, land)}`);
      hot.style.transform = `scaleX(${clamp((x - 760) / 80)})`; hot.style.opacity = t > 4.2 ? "1" : "0";
      show(ok, seg(t, 5.4, 5.75), 8); show(pass, seg(t, 5.9, 6.25), 8);

      const all3 = seg(t, 6, 6.8), f = [1 - seg(t, 2.8, 3.5), win(t, 2.6, 3.3, 4.5, 5.1), seg(t, 4.5, 5.2)], spans = [[0, 2.9], [2.9, 4.5], [4.5, 6]];
      [panes[0], kh, panes[1]].forEach((el, i) => el.style.setProperty("--on", `${Math.max(f[i], all3)}`));
      steps.forEach((el, i) => { el.style.setProperty("--on", `${Math.max(f[i], all3)}`); el.style.setProperty("--p", `${clamp((t - spans[i][0]) / (spans[i][1] - spans[i][0]))}`); });
      stage.style.setProperty("--lx", `${on ? x : 150}px`); stage.style.setProperty("--ly", "270px"); stage.style.setProperty("--lit", `${.35 + clamp((x - 540) / 90) * .6}`);
    },
  };
});
