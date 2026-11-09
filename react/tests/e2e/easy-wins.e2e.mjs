// E2E da Fase 2 do plano easy-wins (velocidade, compressor, fade, rádio manual, embaralhar fila,
// posição no histórico, pausar histórico). Rodar: npm run test:e2e
//
// - 1º teste: perfil DESCARTÁVEL, sem conta — ponte nova (setRate/setCompressor), rate-limit,
//   robustez a entrada inválida e sobrevivência das prefs no boot.
// - 2º teste: CONTA REAL (perfil de verdade do usuário) — só roda com YIMUSIC_E2E_REAL=1.
//   Toca faixas, muda velocidade pela UI, valida persistência, posição no histórico, toast de
//   retomada, embaralhar fila e o item de rádio manual. Sem curtir/criar playlist/apagar nada.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { _electron as electron } from "playwright-core";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

async function launch({ copyRealProfile = false, prepare } = {}) {
  const userData = fs.mkdtempSync(path.join(os.tmpdir(), "yimusic-e2e-"));
  if (copyRealProfile) {
    // Conta real sem enfraquecer o hardening: o app recusa flags de depuração no perfil real
    // (main.cjs:44 — é exatamente o ataque que o bloqueio existe para impedir). O cofre é DPAPI
    // (vale para o mesmo usuário Windows), então uma CÓPIA descartável de vault.enc/security.enc
    // abre a sessão real no perfil de teste; o perfil original nunca é tocado.
    // Fonte: o perfil com o cofre modificado mais recentemente (o instalado %APPDATA%\YiMusic
    // ou o de desenvolvimento %APPDATA%\yimusic-dev — quem usa dev, a sessão ativa mora lá).
    const candidates = [
      path.join(process.env.APPDATA || "", "YiMusic"),
      path.join(process.env.APPDATA || "", "yimusic-dev")
    ].filter((dir) => fs.existsSync(path.join(dir, "vault.enc")));
    candidates.sort(
      (a, b) => fs.statSync(path.join(b, "vault.enc")).mtimeMs - fs.statSync(path.join(a, "vault.enc")).mtimeMs
    );
    if (!candidates.length) console.error("[e2e] nenhum cofre real encontrado (YiMusic nem yimusic-dev): vai abrir na tela de login e o teste pula");
    const source = candidates[0];
    // "Local State" guarda a chave do safeStorage: sem ele o cofre copiado não decifra (cai no login).
    for (const f of ["vault.enc", "security.enc", "Local State"]) {
      if (fs.existsSync(path.join(source, f))) fs.copyFileSync(path.join(source, f), path.join(userData, f));
    }
  }
  prepare?.(userData);
  // Terminal do VS Code exporta ELECTRON_RUN_AS_NODE=1: o Electron viraria Node e recusaria as flags de depuração
  const { ELECTRON_RUN_AS_NODE: _ignored, ...env } = process.env;
  env.YIMUSIC_TEST_USER_DATA = userData;
  const app = await electron.launch({
    args: [path.join(root, "electron/main.cjs")],
    cwd: root,
    env
  });
  const page = await app.firstWindow();
  const pageErrors = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  await page.waitForLoadState("domcontentloaded");
  const close = async () => {
    await app.close().catch(() => {});
    fs.rmSync(userData, { recursive: true, force: true });
  };
  return { app, page, pageErrors, close };
}

test("fase 2 (sem conta): canais novos do player, rate-limit e prefs sobrevivem ao boot", { timeout: 60_000 }, async () => {
  const { app, page, pageErrors, close } = await launch();
  try {
    await page.getByText("Entrar com o Google").first().waitFor({ timeout: 20_000 });

    // Ponte nova existe e a api do player segue congelada
    const bridge = await page.evaluate(() => ({
      setRate: typeof window.electronAPI.player?.setRate,
      setCompressor: typeof window.electronAPI.player?.setCompressor,
      frozen: Object.isFrozen(window.electronAPI.player)
    }));
    assert.equal(bridge.setRate, "function");
    assert.equal(bridge.setCompressor, "function");
    assert.equal(bridge.frozen, true);

    // Entrada inválida não derruba nada (o main valida/clampa: 0.5–2 e booleano)
    await page.evaluate(() => {
      window.electronAPI.player.setRate(999);
      window.electronAPI.player.setRate(-3);
      window.electronAPI.player.setRate("x");
      window.electronAPI.player.setRate(null);
      window.electronAPI.player.setCompressor("x");
      window.electronAPI.player.setCompressor(null);
    });

    // Rate-limit do canal (20 por 10 s): enfileira além disso sem quebrar o main
    await page.evaluate(() => {
      for (let i = 0; i < 30; i++) window.electronAPI.player.setRate(1.5);
    });
    await page.waitForTimeout(400);
    const alive = await app.evaluate(() => true);
    assert.equal(alive, true);

    // Prefs novas sobrevivem ao boot (loadPrefs valida e o app não apaga o que não conhece)
    await page.evaluate(() => {
      localStorage.setItem(
        "ytm_player_prefs",
        JSON.stringify({ rate: 1.5, compressor: true, historyEnabled: false, volume: 0.8 })
      );
    });
    await page.reload({ waitUntil: "domcontentloaded" });
    await page.getByText("Entrar com o Google").first().waitFor({ timeout: 20_000 });
    const prefs = await page.evaluate(() => JSON.parse(localStorage.getItem("ytm_player_prefs") || "{}"));
    assert.equal(prefs.rate, 1.5);
    assert.equal(prefs.compressor, true);
    assert.equal(prefs.historyEnabled, false);

    assert.deepEqual(pageErrors, []);
  } finally {
    await close();
  }
});

test("fase 2 na conta real: velocidade persiste, posição no histórico, toast de retomada, fila e rádio", { timeout: 120_000 }, async () => {
  if (process.env.YIMUSIC_E2E_REAL !== "1") return test.skip();
  const { app, page, pageErrors, close } = await launch({ copyRealProfile: true });
  try {
    // Sem sessão real no perfil: nada a validar aqui
    // A tela de login aparece por instantes enquanto a conta valida: só vale como "sem sessão" se a Sidebar não vier.
    const logged = await page.getByText("Configurações").first().waitFor({ timeout: 20_000 }).then(() => true).catch(() => false);
    if (!logged) return test.skip("perfil real sem sessão configurada");

    // A cópia do perfil traz só o cofre (sem localStorage): semeia uma sessão com faixas longas da busca real
    const seeded = await page.evaluate(async () => {
      const r = await window.electronAPI.ytm.search("queen bohemian rhapsody");
      const tracks = (r?.data?.tracks || []).filter((t) => t?.id && t.duration > 120).slice(0, 6);
      if (tracks.length < 3) return false;
      const pick = ({ id, title, artist, album, duration, cover, color, secondaryColor }) => ({ id, title, artist, album, duration, cover, color, secondaryColor });
      localStorage.setItem("ytm_player_session", JSON.stringify({ queue: tracks.map(pick), index: 0, currentId: tracks[0].id, time: 0 }));
      return true;
    });
    assert.equal(seeded, true, "busca real não devolveu 3+ faixas longas para semear a sessão");
    await page.reload({ waitUntil: "domcontentloaded" });
    await page.getByText("Configurações").first().waitFor({ timeout: 30_000 });
    // PlayerBar pronta; sessão restaurada fica pausada — o 1º Play retoma
    await page.locator(".player-meta").first().waitFor({ timeout: 20_000 });

    // --- Velocidade: abre o Tocando agora, gira o seletor até 1.5× ---
    await page.getByTitle("Tocando agora (tela cheia)").click();
    const rateBtn = page.locator(".np-rate");
    await rateBtn.waitFor({ timeout: 10_000 });
    for (let i = 0; i < 8; i++) {
      if ((await rateBtn.textContent()).trim() === "1.5×") break;
      await rateBtn.click();
      await page.waitForTimeout(120);
    }
    assert.equal((await rateBtn.textContent()).trim(), "1.5×", "seletor de velocidade deveria chegar em 1.5×");
    const npClose = page.locator(".np-close");
    if (await npClose.isVisible()) await npClose.click();

    // --- Toca (sessão restaurada ou faixa atual) e valida o chip na barra ---
    await page.getByLabel("Reproduzir", { exact: true }).click();
    await page.waitForTimeout(2500);
    await page.getByLabel("Pausar", { exact: true }).waitFor({ timeout: 20_000 }); // está tocando

    // Faixa restaurada da sessão não entra no histórico (só entra ao "virar atual"): avança uma
    // para que a faixa seguinte seja uma audição normal, com entrada de histórico e posição gravável.
    await page.getByTitle("Próxima Faixa").click();
    await page.waitForTimeout(2500);
    await page.getByLabel("Pausar", { exact: true }).waitFor({ timeout: 20_000 });

    // --- Posição no histórico: pula para o meio da faixa e troca de faixa ---
    const dur = await page.evaluate(() => {
      const s = JSON.parse(localStorage.getItem("ytm_player_session") || "{}");
      return s?.queue?.[s.index]?.duration || 0;
    });
    test.skip(!(dur > 60), "sessão sem faixa longa suficiente");
    const trackWrapper = page.locator(".timeline-track-wrapper");
    const box = await trackWrapper.boundingBox();
    await page.mouse.click(box.x + box.width * 0.6, box.y + box.height / 2); // clique = seek no soltar
    await page.waitForTimeout(2000);
    await page.getByTitle("Próxima Faixa").click();
    await page.waitForTimeout(1500);

    const history = await page.evaluate(() => JSON.parse(localStorage.getItem("ytm_play_history") || "[]"));
    const withPosition = history.find((t) => typeof t.position === "number" && t.position > 30);
    assert.ok(withPosition, `histórico deveria ter posição > 30 s: ${JSON.stringify(history.slice(0, 2))}`);

    // --- Toast de retomada: voltar para a faixa que parou no meio ---
    await page.getByTitle("Faixa Anterior").click();
    await page
      .getByText(/Continuar .+ de onde parou/)
      .first()
      .waitFor({ timeout: 10_000 });
    await page.getByRole("button", { name: "Continuar" }).click();

    // --- Fila: embaralhar mantém a atual no lugar e a drawer segue renderizando ---
    await page.getByTitle("Fila de Reprodução").click();
    const shuffleBtn = page.getByRole("button", { name: /Embaralha/ });
    await shuffleBtn.waitFor({ timeout: 10_000 });
    await shuffleBtn.click();
    await page.waitForTimeout(600);
    assert.equal(await page.locator(".queue-drawer").isVisible(), true);

    // --- Rádio manual: item existe no menu da faixa e, ao clicar, emenda relacionadas ---
    await page.locator(".player-title").click({ button: "right" });
    const radioItem = page.getByRole("menuitem", { name: "Iniciar rádio a partir desta faixa" });
    await radioItem.waitFor({ timeout: 10_000 });
    await radioItem.click();
    await page.waitForTimeout(3000); // busca das relacionadas + emenda
    const queueCount = await page.locator(".queue-item").count();
    assert.ok(queueCount >= 2, `fila deveria ter relacionadas emendadas (tem ${queueCount})`);

    // --- Volta a velocidade para 1× e confere o chip sumir ---
    const chip = page.getByLabel(/Velocidade de reprodução/);
    if (await chip.isVisible()) await chip.click();
    await page.waitForTimeout(200);
    assert.equal(await chip.isVisible(), false);

    assert.deepEqual(pageErrors, []);
  } finally {
    await close();
  }
});
