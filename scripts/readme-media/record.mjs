// Records the README's banner and GIFs from the built site (site/dist) to docs/readme/.
// Run from the repo root after `npm run build` in site/: node scripts/readme-media/record.mjs
// Needs ffmpeg and a Chromium (set SHOT_BROWSER if it isn't at /usr/bin/chromium).
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as wait } from "node:timers/promises";

const SITE_PORT = 4390;
const DEBUG_PORT = 9334;
const out = resolve("docs/readme");
const FPS = 12;
// [file, scene (site/src/scripts), first and last second, page width, pixel ratio, GIF width]
// A phone-width page follows the action close up; a wide one shows the whole scene.
// Below zero is the line of light that starts a scene.
const CLIPS = [
  ["hero", "handoff", -.9, 16.3, 1440, 1, 800],
  ["keep", "keep", -.9, 8.8, 1440, 1, 800],
  ["send", "handoff", 2.4, 16.3, 390, 1.5, 390],
  ["teams", "replace", -.9, 9.2, 1440, 1, 800],
];

mkdirSync(out, { recursive: true });
const temp = mkdtempSync(join(tmpdir(), "keyhandoff-readme-"));
const site = spawn(process.platform === "win32" ? "python" : "python3", ["-m", "http.server", "--bind", "127.0.0.1", String(SITE_PORT), "-d", resolve("site/dist")], { stdio: "ignore" });
const chrome = spawn(process.env.SHOT_BROWSER ?? "/usr/bin/chromium",
  ["--headless=new", `--remote-debugging-port=${DEBUG_PORT}`, `--user-data-dir=${join(temp, "profile")}`, "--hide-scrollbars", "about:blank"], { stdio: "ignore" });

async function endpoint(path, method = "GET") {
  for (let tries = 0; tries < 50; tries++) {
    try { return await (await fetch(`http://127.0.0.1:${DEBUG_PORT}${path}`, { method })).json(); } catch { await wait(200); }
  }
  throw new Error("The browser's debugging port never opened.");
}
const page = await endpoint("/json/new?about:blank", "PUT");
const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise((open) => socket.addEventListener("open", open));
let nextId = 0;
const pending = new Map();
socket.addEventListener("message", (e) => {
  const msg = JSON.parse(e.data);
  pending.get(msg.id)?.(msg.result);
  pending.delete(msg.id);
});
const send = (method, params = {}) => new Promise((done) => {
  pending.set(++nextId, done);
  socket.send(JSON.stringify({ id: nextId, method, params }));
});
const evaluate = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result.value;

try {
  await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });

  // The banner: the logo and the line, in the site's own fonts and colours.
  const fonts = resolve("site/node_modules/@fontsource-variable");
  writeFileSync(join(temp, "banner.html"), readFileSync(resolve("scripts/readme-media/banner.html"), "utf8").replaceAll("FONTS", pathToFileURL(fonts).href));
  await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 400, deviceScaleFactor: 1, mobile: false });
  await send("Page.navigate", { url: pathToFileURL(join(temp, "banner.html")).href });
  await wait(1200);
  const banner = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(out, "banner.png"), Buffer.from(banner.data, "base64"));
  writeFileSync(resolve("site/public/keyhandoff.png"), Buffer.from(banner.data, "base64"));

  for (const [file, scene, from, to, pageWidth, ratio, width] of CLIPS) {
    await send("Emulation.setDeviceMetricsOverride", { width: pageWidth, height: 900, deviceScaleFactor: ratio, mobile: false });
    const selector = `[data-scene=${scene}] .sc-view`;
    await send("Page.navigate", { url: `http://127.0.0.1:${SITE_PORT}/` });
    for (let tries = 0; tries < 100; tries++) {
      if (await evaluate(`!!document.querySelector("${selector}") && document.readyState === "complete"`)) break;
      await wait(100);
    }
    if (!await evaluate(`!!document.querySelector("${selector}")`)) throw new Error("Missing " + selector);
    await evaluate("document.fonts.ready.then(() => true)");
    await evaluate(`document.head.insertAdjacentHTML("beforeend", "<style>nav, .sc-pause { display: none !important } * { transition: none !important }</style>")`);
    await evaluate(`document.documentElement.style.scrollBehavior = "auto";
      document.querySelector("${selector}").scrollIntoView({block:"center"})`);
    await wait(350);
    // The scene and the beats above it.
    const box = await evaluate(`(() => { const r = document.querySelector("${selector}").getBoundingClientRect(), top = document.querySelector("[data-scene=${scene}] .sc-beats").getBoundingClientRect().top, pad = Math.min(24, r.left); return { x: r.left + scrollX - pad, y: top + scrollY - 16, width: r.width + pad * 2, height: r.bottom - top + 32 }; })()`);
    const frames = join(temp, file);
    mkdirSync(frames);
    // Every frame of a scene is a function of time, so step through it exactly.
    // The buttons' idle shimmer is held still: it repaints every frame and doubles the file.
    const total = Math.round((to - from) * FPS);
    for (let i = 0; i <= total; i++) {
      await evaluate(`seekScene["${scene}"](${from + i / FPS});
        document.getAnimations().forEach((a) => { a.pause(); a.currentTime = 0; }); true`);
      const { data } = await send("Page.captureScreenshot", { format: "png", clip: { ...box, scale: 1 }, captureBeyondViewport: false });
      writeFileSync(join(frames, `${String(i).padStart(5, "0")}.png`), Buffer.from(data, "base64"));
    }
    execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-framerate", String(FPS), "-i", join(frames, "%05d.png"),
      "-vf", `tpad=stop_mode=clone:stop_duration=1.5,scale=${width}:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=192:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle`,
      join(out, `${file}.gif`)]);
    console.log(`${file}.gif: ${total} frames`);
  }
} finally {
  await Promise.race([send("Browser.close"), wait(1500)]);
  socket.close();
  await wait(1000);
  if (chrome.exitCode === null) chrome.kill();
  site.kill();
  await wait(500);
  rmSync(temp, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
