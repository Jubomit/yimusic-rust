// Abre o app real (dist/) já logado, para testes com conta. Não toca no perfil do usuário:
// copia só o necessário de %APPDATA%\yimusic-dev (cofre + chave do safeStorage + PIN, se houver) para uma pasta temporária.
// O cofre é selado por DPAPI (usuário do Windows), então o Electron lançado pelo mesmo usuário decifra.
// Uso: import { launchLoggedIn } from "./dev-session.mjs"  (precisa de `npm run build` antes)
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { _electron as electron } from "playwright-core";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SOURCE = process.env.YIMUSIC_SESSION_SOURCE || path.join(process.env.APPDATA || "", "yimusic-dev");
const FILES = ["vault.enc", "security.enc", "Local State"];

const TEST_VOLUME = 0.05; // volume dos testes logados (5%)

export function hasSavedSession() {
  return fs.existsSync(path.join(SOURCE, "vault.enc"));
}

export async function launchLoggedIn() {
  if (!hasSavedSession()) throw new Error(`Sem cofre em ${SOURCE}: logar uma vez com npm run dev`);
  const userData = fs.mkdtempSync(path.join(os.tmpdir(), "yimusic-live-"));
  for (const f of FILES) {
    const from = path.join(SOURCE, f);
    if (fs.existsSync(from)) fs.copyFileSync(from, path.join(userData, f));
  }
  // Terminal do VS Code exporta ELECTRON_RUN_AS_NODE=1: o Electron viraria Node
  const { ELECTRON_RUN_AS_NODE: _ignored, ...env } = process.env;
  const app = await electron.launch({
    args: [path.join(root, "electron/main.cjs")],
    cwd: root,
    env: { ...env, YIMUSIC_TEST_USER_DATA: userData }
  });
  // A página do YouTube na janela oculta registra beforeunload; o Playwright recusa diálogos sozinho
  // (a troca de faixa falhava nos testes): aceita o beforeunload e recusa o resto
  const handleDialogs = (p) =>
    p.on("dialog", (d) => (d.type() === "beforeunload" ? d.accept() : d.dismiss()).catch(() => {}));
  app.on("window", handleDialogs);
  const page = await app.firstWindow();
  const pageErrors = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  // Testes tocam áudio de verdade: volume fixo em 5% (o padrão do app é 80%) a cada carga da página
  await page.addInitScript((volume) => {
    try {
      const k = "ytm_player_prefs";
      const p = JSON.parse(localStorage.getItem(k) || "{}");
      localStorage.setItem(k, JSON.stringify({ ...p, volume, muted: false }));
    } catch {
      // sem localStorage: segue com o padrão
    }
  }, TEST_VOLUME);
  await page.waitForLoadState("domcontentloaded");
  await page.reload({ waitUntil: "domcontentloaded" });
  const close = async () => {
    await page.evaluate(() => window.electronAPI?.player?.pause()).catch(() => {});
    await app.close().catch(() => {});
    fs.rmSync(userData, { recursive: true, force: true });
  };
  return { app, page, pageErrors, userData, close };
}
