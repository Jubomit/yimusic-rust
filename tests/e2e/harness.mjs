import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const freePort = () =>
  new Promise((resolve, reject) => {
    const server = createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });

export function makeMusic(dir) {
  const run = (...args) => execFileSync("ffmpeg", ["-loglevel", "error", "-y", ...args]);
  const songs = [
    ["Maré Alta", "Coral do Porto", "Costa", 262, "0x1f6f8b", "mp3", ["-b:a", "128k"], 8],
    ["Linha de Trem", "Os Vizinhos", "Bairro", 330, "0xb5482a", "flac", [], 8],
    ["Café às Seis", "Marta Lins", "Rotina", 392, "0x7a5c2e", "m4a", ["-b:a", "128k"], 8],
    ["Chuva no Telhado", "Marta Lins", "Rotina", 294, "0x7a5c2e", "mp3", ["-b:a", "128k"], 40],
  ];
  mkdirSync(dir, { recursive: true });
  songs.forEach(([title, artist, album, hz, color, ext, codec, secs], i) => {
    const cover = join(dir, `..`, `capa-${i}.png`);
    run("-f", "lavfi", "-i", `color=c=${color}:s=600x600,drawbox=x=120:y=120:w=360:h=360:color=white@0.35:t=fill`, "-frames:v", "1", cover);
    run(
      "-f", "lavfi", "-i", `sine=frequency=${hz}:sample_rate=44100:duration=${secs}`, "-i", cover,
      "-map", "0:a", "-map", "1:v", "-c:v", "png", "-disposition:v", "attached_pic", ...codec, "-ac", "2",
      "-metadata", `title=${title}`, "-metadata", `artist=${artist}`, "-metadata", `album=${album}`,
      join(dir, `${i + 1}.${ext}`),
    );
  });
  run("-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=8", "-c:a", "libopus", "-ac", "2", join(dir, "Trio Sul - Varanda.webm"));
  run("-f", "lavfi", "-i", "sine=frequency=494:sample_rate=48000:duration=8", "-c:a", "libopus", "-ac", "2", join(dir, "Trio Sul - Quintal.opus"));
  writeFileSync(join(dir, "1.lrc"), "[00:00.00]A maré subiu\n[00:03.00]E levou o barco\n[00:06.00]De volta ao mar");
  writeFileSync(join(dir, "quebrada.mp3"), Buffer.alloc(5000, 7));
}

export async function launch(exe, { env = {}, seed } = {}) {
  const root = mkdtempSync(join(tmpdir(), "yimusic-e2e-"));
  const data = join(root, "dados");
  const temp = join(root, "temp");
  mkdirSync(data, { recursive: true });
  mkdirSync(temp, { recursive: true });
  seed?.(data, root);
  const port = await freePort();
  const app = { root, data, failed: 0 };
  app.start = async () => {
    app.child = spawn(exe, [], {
      env: {
        ...process.env,
        TEMP: temp,
        TMP: temp,
        YIMUSIC_DATA_DIR: data,
        YIMUSIC_TEST_MUTE: "1",
        YIMUSIC_TEST_NO_REVOKE: "1",
        YIMUSIC_TEST_SECOND_DISPLAY: "1",
        YIMUSIC_MAIN_DEBUG_PORT: String(port),
        ...env,
      },
      stdio: "ignore",
    });
    let target;
    for (let i = 0; i < 80 && !target; i++) {
      await sleep(250);
      target = await app.pages().then((l) => l.find((t) => t.type === "page"), () => undefined);
    }
    if (!target) throw new Error("CDP não respondeu");
    const ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((r) => (ws.onopen = r));
    let id = 0;
    const pending = new Map();
    app.errors = [];
    ws.onmessage = (m) => {
      const msg = JSON.parse(m.data);
      if (msg.method === "Runtime.exceptionThrown") app.errors.push(msg.params.exceptionDetails.exception?.description);
      if (msg.method === "Runtime.consoleAPICalled" && msg.params.type === "error") app.errors.push(msg.params.args.map((a) => a.value ?? a.description).join(" "));
      pending.get(msg.id)?.(msg.result);
      pending.delete(msg.id);
    };
    app.ws = ws;
    app.send = (method, params = {}) => new Promise((r) => (pending.set(++id, r), ws.send(JSON.stringify({ id, method, params }))));
    await app.send("Runtime.enable");
  };
  app.pages = async () => (await fetch(`http://127.0.0.1:${port}/json`)).json();
  app.js = async (expression) => (await app.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: true }))?.result?.value;
  app.until = async (expression, ms = 12000) => {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      if (await app.js(expression)) return true;
      await sleep(100);
    }
    return false;
  };
  app.click = async (selector) => {
    if (!(await app.until(`!!document.querySelector(${JSON.stringify(selector)})`, 5000))) throw new Error(`sem ${selector}`);
    await app.js(`document.querySelector(${JSON.stringify(selector)}).click()`);
  };
  app.nav = (title) => app.click(`.nav-item[title="${title}"]`);
  app.more = async (item) => {
    await app.click(".player-track-info");
    await app.click('.np-top [aria-label="Mais ações"]');
    await app.click(item);
  };
  app.type = async (selector, text) => {
    await app.click(selector);
    await app.js(`document.querySelector(${JSON.stringify(selector)}).focus()`);
    await app.send("Input.insertText", { text });
  };
  app.invoke = (cmd, args = {}) =>
    app.js(`window.__TAURI__.core.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then((v) => ({ v }), (e) => ({ code: e?.code ?? String(e) }))`);
  app.shot = async (file) => {
    await sleep(500);
    const shot = await app.send("Page.captureScreenshot");
    writeFileSync(file, Buffer.from(shot.data, "base64"));
  };
  app.check = (name, ok, extra = "") => {
    if (!ok) app.failed++;
    console.log(`${ok ? "PASS" : "FAIL"} ${name}${!ok && extra !== "" ? ` — ${JSON.stringify(extra)}` : ""}`);
    return ok;
  };
  app.stop = async () => {
    app.ws?.close();
    const gone = new Promise((r) => app.child.once("exit", r));
    app.child.kill();
    await gone;
    await sleep(600);
  };
  app.finish = async () => {
    await app.stop().catch(() => {});
    rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
    process.exit(app.failed ? 1 : 0);
  };
  await app.start();
  return app;
}
