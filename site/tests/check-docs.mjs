// Validate the generated site, including DopeDocs pages outside Astro's route list.
import assert from "node:assert/strict";
import { validateRelease } from "../src/lib/releases.mjs";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, sep } from "node:path";

const read = path => readFileSync(path, "utf8");
// Exercise the same package checks the public download buttons use.
const fixture = JSON.parse(read("tests/fixtures/release.json"));
const verify = (release, text = fixture.checksums) => validateRelease(release, text, "");
const good = verify(fixture.release);
const pkg = good.packages[0];
const altered = changes => ({
  ...fixture.release,
  assets: fixture.release.assets.map(a => a.name === pkg.name ? { ...a, ...changes } : a),
});
assert.throws(() => verify(altered({ state: "missing" })), /missing a package/);
assert.throws(() => verify(altered({ browser_download_url: pkg.url.replace(good.tag, "v0.0.0") })), /URL/);
assert.throws(() => verify(altered({ digest: "sha256:wrong" })), /digest/);
assert.throws(() => verify(fixture.release, fixture.checksums.trim() + "\n" + fixture.checksums.trim()), /Duplicate/);

const version = read("../src-tauri/Cargo.toml").match(/^version\s*=\s*"([^"]+)"/m)?.[1];
assert(version && read("../CHANGELOG.md").includes("## [" + version + "]"), "Missing desktop changelog entry");
assert(read("dist/docs/index.html").includes(version), "Manual version differs from desktop");
const required = ["automations", "activity", "backup", "import-env", "keyhandoff-run", "install", "reference"];
for (const page of required) assert(existsSync("dist/docs/" + page + "/index.html"), "Missing guide " + page);

const pages = new Map();
for (const path of readdirSync("dist", { recursive: true })) {
  if (!path.endsWith("index.html")) continue;
  const html = read(join("dist", path));
  const route = "/" + path.split(sep).join("/").slice(0, -"index.html".length);
  pages.set(route, { html, ids: new Set(Array.from(html.matchAll(/\sid="([^"]+)"/g), m => m[1])) });
}
const base = "https://keyhandoff.dev";
for (const [route, { html }] of pages) {
  for (const [, href] of html.matchAll(/<a\b[^>]*\shref="([^"]+)"/g)) {
    const url = new URL(href, base + route);
    if (url.origin !== base) continue;
    const path = decodeURIComponent(url.pathname);
    const note = route + " links to " + href;
    assert(existsSync(join("dist", path)), note);
    if (url.hash && pages.has(path)) assert(pages.get(path).ids.has(decodeURIComponent(url.hash.slice(1))), note);
  }
}
const reference = pages.get("/docs/reference/").html;
const windowsHelp = read("../src-tauri/src/bin/keyhandoff-cli.rs");
for (const flag of ["--env", "--review-background", "--repeat", "--profile"]) {
  assert(read("../src-tauri/src/run.rs").includes('"' + flag + '"') && windowsHelp.includes(flag) && reference.includes(flag), "Runner reference drift " + flag);
}
const example = "keyhandoff run --repeat -- python script.py";
const guide = pages.get("/docs/keyhandoff-run/").html.replace(/<[^>]*>/g, "");
assert(read("../src-tauri/src/run.rs").includes(example) && guide.includes(example), "Repeat example differs from CLI usage");
for (const page of [guide, reference]) {
  assert(page.includes("worker and session") && page.includes("challenge"), "Explain both Windows repeat modes");
}
console.log("Verified desktop version " + version + ", CLI options and internal links on " + pages.size + " pages.");
