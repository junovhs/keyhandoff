import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const windows = process.platform === "win32";
const loaders = fileURLToPath(new URL(".", import.meta.url));
for (const [program, args] of [
  [process.execPath, ["--input-type=module", "-e", `
    import { load } from "./keyhandoff_env.mjs";
    await load(process.env.FIXTURE, "test", { mask: false });
    console.log(process.env.KEY, process.env.FILE_ONLY);`]],
  [windows ? "python" : "python3", ["-B", "-c", `
import os, keyhandoff_env
keyhandoff_env.load(os.environ["FIXTURE"], "test", mask=False)
print(os.environ["KEY"], os.environ["FILE_ONLY"])`]],
]) {
  test(program + " prefers the process pointer", async (t) => {
    const dir = mkdtempSync(join(tmpdir(), "kh-"));
    const env = { ...process.env, USERNAME: "test" + process.pid, XDG_RUNTIME_DIR: dir,
      FIXTURE: join(dir, ".env") };
    for (const key of Object.keys(env)) {
      if (env[key].startsWith("handoff:") || /^(key|file_only)$/i.test(key)) delete env[key];
    }
    env.KEY = "handoff:EnvKey";
    writeFileSync(env.FIXTURE, "KEY=handoff:DotEnvKey\nFILE_ONLY=\"handoff:Fallback\" # note");
    const requests = [];
    const server = createServer((socket) => {
      let data = "";
      socket.on("data", (chunk) => {
        data += chunk;
        if (!data.includes("\n")) return;
        requests.push(JSON.parse(data).names);
        socket.end('{"values":{"EnvKey":"selected","DotEnvKey":"wrong","Fallback":"file"}}\n');
      });
    });
    t.after(() => {
      server.close();
      rmSync(dir, { recursive: true, force: true });
    });
    server.listen(windows ? String.raw`\\.\pipe\handoff-${env.USERNAME}-test-keys`
      : join(dir, "handoff-test-keys.sock"));
    await new Promise((resolve, reject) => server.once("listening", resolve).once("error", reject));
    const { stdout } = await promisify(execFile)(program, args, { cwd: loaders, env, timeout: 10000 });
    assert.deepEqual(requests, [["EnvKey", "Fallback"]]);
    assert.equal(stdout.trim(), "selected file");
    for (const fixture of ["FILE_ONLY=handoff:Fallback\r\nexport FILE_ONLY=", 'TOKEN="sample_private\nlast"', Buffer.from([255]), null]) {
      if (fixture === null) rmSync(env.FIXTURE);
      else writeFileSync(env.FIXTURE, fixture);
      await assert.rejects(promisify(execFile)(program, args, { cwd: loaders, env, timeout: 10000 }),
        (e) => e.stderr.includes("environment file") && !e.stderr.includes("sample_private"));
      assert.equal(requests.length, 1, "invalid file must stop before asking for even inherited pointers");
    }
  });
}
