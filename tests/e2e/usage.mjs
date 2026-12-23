import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { launch, makeMusic, sleep } from "./harness.mjs";

const [exe, shots] = process.argv.slice(2);
const env = {};
const app = await launch(exe, {
  env,
  seed: (_, root) => {
    makeMusic(join(root, "musicas"));
    env.YIMUSIC_TEST_PICK = join(root, "musicas");
  },
});
const measure = () =>
  JSON.parse(
    execFileSync("powershell", [
      "-NoProfile",
      "-Command",
      `$all = Get-CimInstance Win32_Process; $ids = @(${app.child.pid}); do { $n = $ids.Count; $ids = @($ids + ($all | Where-Object { $ids -contains $_.ParentProcessId }).ProcessId | Sort-Object -Unique) } while ($ids.Count -gt $n); $p = Get-Process -Id $ids -ErrorAction SilentlyContinue; $own = $p | Where-Object Id -eq ${app.child.pid}; @{ cpu = ($p | Measure-Object CPU -Sum).Sum; mb = [math]::Round(($p | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB); own = $own.CPU; ownMb = [math]::Round($own.PrivateMemorySize64 / 1MB) } | ConvertTo-Json -Compress`,
    ], { encoding: "utf8" }),
  );
try {
  await app.click("#btn-add-folder");
  await app.until(`document.querySelectorAll(".track-row-hit").length === 6`);
  await app.click(".track-row-hit");
  await app.until(`document.querySelector(".main-play-btn").classList.contains("is-playing")`);
  await app.click('[aria-label="Alternar Mini-Player"]');
  app.check("mini-player abre", await app.until(`!!document.querySelector(".mini-player-card")`));
  if (shots) await app.shot(join(shots, "10-mini-player.png"));
  await app.click('[aria-label="Expandir para o App Completo"]');
  await app.nav("Configurações");
  await app.click('.theme-toggle-btn');
  await app.nav("Suas músicas");
  await sleep(500);
  if (shots) await app.shot(join(shots, "11-tema-claro.png"));
  await app.invoke("window_minimize");
  await sleep(2000);
  const a = measure();
  await sleep(20000);
  const b = measure();
  const wall = 21;
  console.log(`minimizado: app ${b.ownMb} MB e ${(((b.own - a.own) / wall) * 100).toFixed(1)}% de um núcleo; com o WebView2 ${b.mb} MB e ${(((b.cpu - a.cpu) / wall) * 100).toFixed(1)}%`);
  app.check("interface descansa minimizada", (b.cpu - a.cpu) / wall < 0.1);
  app.check("segue tocando", await app.js(`document.querySelector(".main-play-btn").classList.contains("is-playing")`));
} catch (e) {
  app.check("execução", false, e.stack);
} finally {
  await app.finish();
}
