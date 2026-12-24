import { execFileSync } from "node:child_process";
import { mkdirSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { launch } from "./harness.mjs";

const [exe] = process.argv.slice(2);
const songs = [
  { id: "aaaaaaaaaaa", title: "Baixada Um", artist: "Teste", ext: "webm", mimeType: "audio/webm", codec: "libopus", hz: 330 },
  { id: "bbbbbbbbbbb", title: "Baixada Dois", artist: "Teste", ext: "m4a", mimeType: "audio/mp4", codec: "aac", hz: 440 },
];
const app = await launch(exe, {
  seed: (data) => {
    const library = join(data, "local", "downloads");
    mkdirSync(join(library, "audio"), { recursive: true });
    const tracks = songs.map(({ codec, hz, ...t }) => {
      const file = join(library, "audio", `${t.id}.${t.ext}`);
      execFileSync("ffmpeg", ["-loglevel", "error", "-y", "-f", "lavfi", "-i", `sine=frequency=${hz}:sample_rate=48000:duration=8`, "-c:a", codec, "-ac", "2", file]);
      return { ...t, bytes: statSync(file).size, durationSeconds: 8, lkfs: -14 };
    });
    writeFileSync(join(library, "index.json"), JSON.stringify({ version: 1, tracks }));
  },
});
const { check } = app;
const playing = `document.querySelector(".main-play-btn").classList.contains("is-playing")`;
const time = `Number(document.querySelector(".timeline-track-wrapper")?.ariaValueNow ?? 0)`;
const title = `document.querySelector(".player-title")?.textContent`;

try {
  check("downloads antigos aparecem sem conta", await app.until(`[...document.querySelectorAll(".nav-item")].some((b) => b.title === "Downloads Offline")`));
  await app.nav("Downloads Offline");
  check("as duas faixas estão na lista", await app.until(`document.querySelectorAll(".downloads-view .track-row-hit").length === 2`));
  check("não oferece baixar", !(await app.js(`document.querySelector(".downloads-view").innerText.includes("Baixar ao ouvir")`)));
  await app.js(`[...document.querySelectorAll(".downloads-view .track-row-hit")].find((b) => b.ariaLabel.includes("Baixada Um")).click()`);
  check("toca no motor nativo", await app.until(`${title} === "Baixada Um" && ${playing} && ${time} >= 1`));
  check("sem o quadro do YouTube", !(await app.js(`!!document.querySelector(".youtube-dock")`)));
  check("nenhuma janela oculta", (await app.pages()).filter((p) => p.type === "page").length === 1);
  await app.invoke("player_cmd", { kind: "seek", value: 5 });
  check("passa para a outra faixa", await app.until(`${title} === "Baixada Dois" && ${playing} && ${time} >= 1`, 12000));
  const refused = await app.invoke("downloads_add", { tracks: [{ id: "ccccccccccc", title: "x", artist: "y" }] });
  check("baixar novas está desligado", refused?.code === "contained", refused);
  check("sem erro no console", app.errors.length === 0, app.errors);
} catch (e) {
  check("execução", false, e.stack);
} finally {
  await app.finish();
}
