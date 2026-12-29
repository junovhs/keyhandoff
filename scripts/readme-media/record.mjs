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
// [file, element, seconds to record, widest crop in page pixels]
const CLIPS = [
  ["hero", ".journey", 31.2, 650],
  ["keep", "#blind-spot .example", 4, 640],
  ["send", "#team .example", 4, 640],
  ["teams", "#replace .example", 4, 640],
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
  await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });

  for (const [file, selector, seconds, widest] of CLIPS) {
    await send("Page.navigate", { url: `http://127.0.0.1:${SITE_PORT}/` });
    for (let tries = 0; tries < 100; tries++) {
      if (await evaluate(`!!document.querySelector("${selector}") && document.readyState === "complete"`)) break;
      await wait(100);
    }
    if (!await evaluate(`!!document.querySelector("${selector}")`)) throw new Error("Missing " + selector);
    await evaluate("document.fonts.ready.then(() => true)");
    await evaluate(`document.querySelector("nav").style.display = "none"`);
    await evaluate(`document.documentElement.style.scrollBehavior = "auto";
      document.querySelector("${selector}").scrollIntoView({block:"center"})`);
    await wait(350);
    const box = await evaluate(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); const w = Math.min(r.width + 48, ${widest}); return { x: r.left + scrollX + (r.width - w) / 2, y: r.top + scrollY - 24, width: w, height: r.height + 48 }; })()`);
    const frames = join(temp, file);
    mkdirSync(frames);
    const list = [];
    if (file === "hero") {
      await evaluate(`document.querySelector(".jump").click();
        document.querySelector(".toggle").click()`);
    } else {
      await evaluate(`document.querySelector("${selector}").getAnimations({subtree:true}).forEach(a => a.currentTime = 0)`);
    }
    const start = Date.now();
    let last = start;
    for (let i = 0; Date.now() - start < seconds * 1000; i++) {
      const { data } = await send("Page.captureScreenshot", { format: "jpeg", quality: 92, clip: { ...box, scale: 1 }, captureBeyondViewport: false });
      const name = `${String(i).padStart(5, "0")}.jpg`;
      writeFileSync(join(frames, name), Buffer.from(data, "base64"));
      const now = Date.now();
      if (list.length) list[list.length - 1].d = (now - last) / 1000;
      list.push({ name, d: 0.08 });
      last = now;
      await wait(Math.max(0, 60 - (Date.now() - now)));
    }
    writeFileSync(join(frames, "list.txt"), list.map((f) => `file '${f.name}'\nduration ${f.d.toFixed(3)}`).join("\n") + `\nfile '${list.at(-1).name}'\n`);
    const width = Math.round(box.width);
    execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", join(frames, "list.txt"),
      "-vf", `fps=15,scale=${width}:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle`,
      join(out, `${file}.gif`)]);
    console.log(`${file}.gif: ${list.length} frames`);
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
