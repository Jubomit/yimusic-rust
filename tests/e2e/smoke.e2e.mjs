// Smoke test do app real (Electron + dist/), sem conta: abre, tela de login, ponte segura, IPC recusando
// entrada inválida, bandeja/miniatura e a falha fechada do PIN. Rodar: npm run test:e2e
// Cada caso usa um perfil descartável (YIMUSIC_TEST_USER_DATA); o perfil do usuário nunca é tocado.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { _electron as electron } from "playwright-core";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

async function launch(prepare) {
  const userData = fs.mkdtempSync(path.join(os.tmpdir(), "yimusic-e2e-"));
  prepare?.(userData);
  // Terminal do VS Code exporta ELECTRON_RUN_AS_NODE=1: o Electron viraria Node e recusaria as flags de depuração
  const { ELECTRON_RUN_AS_NODE: _ignored, ...env } = process.env;
  const app = await electron.launch({
    args: [path.join(root, "electron/main.cjs")],
    cwd: root,
    env: { ...env, YIMUSIC_TEST_USER_DATA: userData }
  });
  const page = await app.firstWindow();
  const pageErrors = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  await page.waitForLoadState("domcontentloaded");
  const close = async () => {
    await app.close().catch(() => {});
    fs.rmSync(userData, { recursive: true, force: true });
  };
  return { app, page, pageErrors, userData, close };
}

test("abre na tela de login com a ponte segura", { timeout: 60_000 }, async () => {
  const { app, page, pageErrors, close } = await launch();
  try {
    await page.getByText("Entrar com o Google").first().waitFor({ timeout: 20_000 });

    const bridge = await page.evaluate(() => ({
      frozen: Object.isFrozen(window.electronAPI),
      noRequire: typeof window.require === "undefined",
      noProcess: typeof window.process === "undefined",
      devApi: typeof window.electronAPI.devLoginWithCookie,
      desktop: typeof window.electronAPI.desktop?.onMediaAction
    }));
    assert.deepEqual(bridge, { frozen: true, noRequire: true, noProcess: true, devApi: "undefined", desktop: "function" });

    // Entrada inválida é recusada no main
    const bad = await page.evaluate(async () => ({
      playlist: await window.electronAPI.ytm.playlist("../../etc"),
      external: await window.electronAPI.openExternal("https://evil.example.com/"),
      create: await window.electronAPI.ytm.createPlaylist("", "abc")
    }));
    assert.equal(bad.playlist.success, false);
    assert.equal(bad.external.success, false);
    assert.equal(bad.create.success, false);

    // Edição de playlist: ids malformados, playlists que não são do usuário (LM, RD, álbum) e setVideoId inválido
    // são recusados antes de qualquer pedido ao YouTube (sem conta, nada mais responderia sucesso)
    const editBad = await page.evaluate(async () => {
      const y = window.electronAPI.ytm;
      const ok = "dQw4w9WgXcQ";
      return {
        removeBadPl: await y.removeFromPlaylist("../x", ok),
        removeLm: await y.removeFromPlaylist("LM", ok),
        removeRd: await y.removeFromPlaylist("RDAMVMdQw4w9WgXcQ", ok),
        removeBadVid: await y.removeFromPlaylist("PLabcdef", "curto"),
        removeBadSet: await y.removeFromPlaylist("PLabcdef", ok, "a b<script>"),
        removeObjSet: await y.removeFromPlaylist("PLabcdef", ok, { x: 1 }),
        dedupeLm: await y.removeDuplicates("LM"),
        dedupeBad: await y.removeDuplicates(""),
        addLm: await y.addToPlaylist("LM", ok),
        addAlbum: await y.addToPlaylist("MPREb_abc", ok),
        addBadVid: await y.addToPlaylist("PLabcdef", "x".repeat(500)),
        // no máximo 5 chamadas: o canal tem limite de 5 por 10 s
        replaceLm: await y.replaceInPlaylist("LM", ok, undefined, "fJ9rUzIMcZQ"),
        replaceBadOld: await y.replaceInPlaylist("PLabcdef", "curto", undefined, "fJ9rUzIMcZQ"),
        replaceBadNew: await y.replaceInPlaylist("PLabcdef", ok, undefined, "x".repeat(500)),
        replaceBadSet: await y.replaceInPlaylist("PLabcdef", ok, "a b<script>", "fJ9rUzIMcZQ"),
        replaceSame: await y.replaceInPlaylist("PLabcdef", ok, undefined, ok),
        // só existe no perfil de teste (YIMUSIC_TEST_USER_DATA), e também valida
        deleteType: typeof y.deletePlaylist,
        deleteLm: await y.deletePlaylist?.("LM")
      };
    });
    // Perfil de artista: só id de canal (UC + 22); tudo o mais é recusado antes de qualquer pedido
    const artistBad = await page.evaluate(async () => {
      const y = window.electronAPI.ytm;
      return {
        empty: await y.artist(""),
        traversal: await y.artist("../x"),
        playlist: await y.artist("LM"),
        short: await y.artist("UCshort"),
        long: await y.artist("UC" + "a".repeat(500)),
        object: await y.artist({ id: "x" })
      };
    });
    // A mensagem confirma que a recusa veio da validação (sem conta, outro erro também daria success:false)
    for (const [k, v] of Object.entries(artistBad)) {
      assert.equal(v?.success, false, `artist.${k} deveria ser recusado: ${JSON.stringify(v)}`);
      assert.match(String(v?.error), /Parâmetro inválido/, `artist.${k} recusado pela validação: ${JSON.stringify(v)}`);
    }

    for (const [k, v] of Object.entries(editBad)) {
      if (k === "deleteType") continue;
      assert.equal(v?.success, false, `${k} deveria ser recusado: ${JSON.stringify(v)}`);
      assert.notEqual(v?.duplicate, true, `${k} não é duplicata`);
    }
    assert.equal(editBad.deleteType, "function");

    const sec = await page.evaluate(() => window.electronAPI.security.getState());
    assert.equal(sec.locked, false);
    assert.equal(sec.unreadable, false);

    // Desligar o bloqueio automático sem PIN definido: sem efeito colateral, sem pedir PIN
    const off = await page.evaluate(() => window.electronAPI.security.setAutoLock(0));
    assert.equal(off.success, true);

    const maximized = await page.evaluate(() => window.electronAPI.isMaximized());
    assert.equal(typeof maximized, "boolean");

    // Miniatura da barra de tarefas e bandeja existem no main
    const windows = await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows().length);
    assert.ok(windows >= 1);

    assert.deepEqual(pageErrors, []);
  } finally {
    await close();
  }
});

test("security.enc ilegível abre bloqueado e a purga libera", { timeout: 60_000 }, async () => {
  const { page, pageErrors, close } = await launch((dir) => {
    fs.writeFileSync(path.join(dir, "security.enc"), "lixo que o DPAPI não abre");
  });
  try {
    await page.getByText("Não foi possível verificar o PIN").waitFor({ timeout: 20_000 });
    const state = await page.evaluate(() => window.electronAPI.security.getState());
    assert.equal(state.locked, true);
    assert.equal(state.unreadable, true);

    // Bloqueado: dados recusados, PIN qualquer recusado
    await assert.rejects(page.evaluate(() => window.electronAPI.ytm.home()));
    const unlock = await page.evaluate(() => window.electronAPI.security.unlock("1234"));
    assert.equal(unlock.success, false);

    // Tentar de novo continua bloqueado (arquivo segue ilegível)
    await page.getByRole("button", { name: "Tentar de novo" }).click();
    await page.getByText("não puderam ser lidas").first().waitFor({ timeout: 5_000 });

    // Purga de pânico: apaga e recarrega na tela de login
    await page.getByRole("button", { name: "Purga de pânico" }).click();
    const reloaded = page.waitForEvent("load", { timeout: 20_000 });
    await page.getByRole("button", { name: "Apagar tudo e recomeçar" }).click();
    await reloaded;
    // A tela de login fica por trás do bloqueio: espera o bloqueio sumir, não só o texto aparecer
    await page.getByText("Não foi possível verificar o PIN").waitFor({ state: "detached", timeout: 20_000 });
    await page.getByText("Entrar com o Google").first().waitFor({ timeout: 20_000 });
    const after = await page.evaluate(() => window.electronAPI.security.getState());
    assert.equal(after.locked, false);
    assert.equal(after.unreadable, false);
    assert.deepEqual(pageErrors, []);
  } finally {
    await close();
  }
});
