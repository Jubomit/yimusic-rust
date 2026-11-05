// E2E das correções do bug bounty 2, no app real e sem conta: regras do PIN/auto-lock, tela de bloqueio
// (foco, inert), redirecionadores, tema antes do 1º render, teto de recargas do renderer e purga sem log.
// Rodar: npm run test:e2e. Perfil descartável (YIMUSIC_TEST_USER_DATA); o perfil do usuário nunca é tocado.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { _electron as electron } from "playwright-core";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

async function launch() {
  const userData = fs.mkdtempSync(path.join(os.tmpdir(), "yimusic-e2e-"));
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
  await page.getByText("Entrar com o Google").first().waitFor({ timeout: 20_000 });
  const close = async () => {
    await app.close().catch(() => {});
    fs.rmSync(userData, { recursive: true, force: true });
  };
  return { app, page, pageErrors, userData, close };
}

const sec = (page, method, ...args) => page.evaluate(([m, a]) => window.electronAPI.security[m](...a), [method, args]);

test("auto-lock: ligar/diminuir é livre, desligar/aumentar pede o PIN; sem .tmp sobrando", { timeout: 90_000 }, async () => {
  const { page, pageErrors, userData, close } = await launch();
  try {
    // PIN curto (mínimo é 6): recusado, e nada fica salvo
    const short = await sec(page, "setPin", "1234");
    assert.equal(short.success, false);
    assert.equal(short.error, "O PIN deve ter de 6 a 32 caracteres.");
    assert.equal((await sec(page, "getState")).hasPin, false);

    assert.equal((await sec(page, "setPin", "123456")).success, true);
    assert.equal((await sec(page, "setAutoLock", 5)).success, true); // ligar: livre

    const raise = await sec(page, "setAutoLock", 15); // aumentar sem PIN
    assert.equal(raise.success, false);
    assert.equal(raise.needsPin, true);
    assert.equal((await sec(page, "getState")).autoLockMinutes, 5);

    const wrong = await sec(page, "setAutoLock", 15, "999999");
    assert.equal(wrong.success, false);
    assert.equal((await sec(page, "getState")).autoLockMinutes, 5);

    assert.equal((await sec(page, "setAutoLock", 15, "123456")).success, true); // aumentar com PIN
    assert.equal((await sec(page, "setAutoLock", 1)).success, true); // diminuir: livre
    const off = await sec(page, "setAutoLock", 0); // desligar sem PIN
    assert.equal(off.needsPin, true);
    assert.equal((await sec(page, "getState")).autoLockMinutes, 1);
    assert.equal((await sec(page, "setAutoLock", 0, "123456")).success, true);

    // Escrita atômica não deixa temporários cifrados para trás
    const leftovers = fs.readdirSync(userData).filter((f) => f.endsWith(".tmp"));
    assert.deepEqual(leftovers, []);
    assert.deepEqual(pageErrors, []);
  } finally {
    await close();
  }
});

test("tela de bloqueio: #root inerte, foco no PIN, Tab/Esc não escapam, PIN errado devolve o foco", { timeout: 90_000 }, async () => {
  const { page, pageErrors, close } = await launch();
  try {
    await sec(page, "setPin", "123456");
    await sec(page, "setAutoLock", 5);
    await sec(page, "lock");

    const input = page.getByLabel("PIN", { exact: true });
    await input.waitFor({ timeout: 10_000 });
    assert.equal(await page.evaluate(() => document.getElementById("root").inert), true);
    await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "PIN");

    // Tab e Esc não tiram o foco da tela de PIN (Tab anda entre o PIN e os botões minimizar/fechar dela)
    const focusInLock = () => page.evaluate(() => !!document.activeElement?.closest(".lock-screen"));
    await page.keyboard.press("Tab");
    assert.equal(await focusInLock(), true);
    await page.keyboard.press("Escape");
    assert.equal(await focusInLock(), true);
    for (let i = 0; i < 4; i++) {
      await page.keyboard.press("Tab");
      assert.equal(await focusInLock(), true, `Tab ${i + 2} saiu da tela de bloqueio`);
    }

    // Dados recusados enquanto bloqueado
    await assert.rejects(page.evaluate(() => window.electronAPI.ytm.home()));

    // PIN errado: mensagem e foco de volta no campo
    await input.fill("000000");
    await page.keyboard.press("Enter");
    await page.getByText(/incorreto/i).first().waitFor({ timeout: 10_000 });
    await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "PIN");

    // PIN certo destrava
    await input.fill("123456");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => !document.getElementById("root").inert, null, { timeout: 10_000 });
    assert.equal((await sec(page, "getState")).locked, false);
    assert.deepEqual(pageErrors, []);
  } finally {
    await close();
  }
});

test("open-external recusa redirecionadores do Google e do YouTube", { timeout: 60_000 }, async () => {
  const { page, close } = await launch();
  try {
    for (const url of [
      "https://www.youtube.com/redirect?q=https%3A%2F%2Fevil.example",
      "https://youtube.com/attribution_link?u=%2Fwatch",
      "https://www.google.com/url?q=https://evil.example",
      "https://sites.google.com/view/x",
      "http://www.google.com/device"
    ]) {
      const res = await page.evaluate((u) => window.electronAPI.openExternal(u), url);
      assert.equal(res.success, false, url);
    }
  } finally {
    await close();
  }
});

test("tema salvo já está aplicado ao recarregar (sem depender do efeito do React)", { timeout: 60_000 }, async () => {
  const { page, close } = await launch();
  try {
    for (const theme of ["dark", "light"]) {
      await page.evaluate((t) => localStorage.setItem("ytm_theme", t), theme);
      await page.reload();
      // Logo após o DOM pronto, antes de qualquer espera por conteúdo do React
      const applied = await page.evaluate(() => document.documentElement.dataset.theme);
      assert.equal(applied, theme);
    }
  } finally {
    await close();
  }
});

test("renderer que cai em loop é recarregado no máximo 3 vezes por minuto", { timeout: 120_000 }, async () => {
  const { app, close } = await launch();
  try {
    await app.evaluate(({ BrowserWindow }) => {
      const wc = BrowserWindow.getAllWindows()[0].webContents;
      globalThis.__loads = 0;
      wc.on("did-finish-load", () => {
        globalThis.__loads += 1;
      });
    });
    const loads = () => app.evaluate(() => globalThis.__loads);
    const crash = () => app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.forcefullyCrashRenderer());

    for (let i = 1; i <= 3; i++) {
      await crash();
      const deadline = Date.now() + 20_000;
      while ((await loads()) < i && Date.now() < deadline) await new Promise((r) => setTimeout(r, 200));
      assert.equal(await loads(), i, `recarga ${i} deveria ter acontecido`);
    }
    await crash();
    await new Promise((r) => setTimeout(r, 4_000));
    assert.equal(await loads(), 3, "a 4ª queda em 1 minuto não pode recarregar");
  } finally {
    await close();
  }
});

test("purga de pânico não recria o arquivo de log que acabou de destruir", { timeout: 90_000 }, async () => {
  const { page, userData, close } = await launch();
  try {
    const logFile = path.join(userData, "logs", "dev-errors.log");
    // Força uma linha de log (canal inexistente no main não loga; chamada recusada por entrada inválida sim ou não):
    // garante o diretório e o arquivo para a purga ter o que destruir
    fs.mkdirSync(path.dirname(logFile), { recursive: true });
    fs.writeFileSync(logFile, "linha antiga\n");
    fs.writeFileSync(`${logFile}.1`, "rotacionado\n");

    await page.evaluate(() => window.electronAPI.panicPurge());
    await new Promise((r) => setTimeout(r, 1_500));
    assert.equal(fs.existsSync(logFile), false, "dev-errors.log não deveria existir depois da purga");
    assert.equal(fs.existsSync(`${logFile}.1`), false, "dev-errors.log.1 não deveria existir depois da purga");
  } finally {
    await close();
  }
});

test("CoverImage: <img> e ícone de fallback ocupam a mesma caixa na Sidebar, no hero e no melhor resultado", { timeout: 60_000 }, async () => {
  const { page, close } = await launch();
  try {
    const px = "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==";
    const boxes = await page.evaluate((src) => {
      const make = (html) => {
        const host = document.createElement("div");
        host.style.cssText = "position:fixed;left:0;top:0;z-index:99999";
        host.innerHTML = html;
        document.body.appendChild(host);
        return host;
      };
      const size = (el) => {
        const r = el.getBoundingClientRect();
        return [Math.round(r.width), Math.round(r.height)];
      };
      const cases = {
        sidebar: (inner) => `<div class="playlist-thumb">${inner("playlist-thumb-img")}</div>`,
        hero: (inner) => `<div class="hero-art-card art-2" style="position:relative">${inner("hero-art-img")}</div>`,
        top: (inner) => `<div class="top-result-card">${inner("top-result-img")}</div>`
      };
      const out = {};
      for (const [name, wrap] of Object.entries(cases)) {
        const img = make(wrap((c) => `<img src="${src}" class="${c}" alt="">`));
        const fb = make(wrap((c) => `<div class="cover-fallback ${c}" role="img"></div>`));
        out[name] = { img: size(img.querySelector("img")), fallback: size(fb.querySelector(".cover-fallback")) };
        img.remove();
        fb.remove();
      }
      return out;
    }, px);
    for (const [name, b] of Object.entries(boxes)) {
      assert.deepEqual(b.fallback, b.img, `${name}: fallback ${b.fallback} ≠ img ${b.img}`);
    }
    assert.deepEqual(boxes.sidebar.img, [36, 36]);
    assert.deepEqual(boxes.top.img, [80, 80]);
  } finally {
    await close();
  }
});

test("fila de reprodução: a lista rola dentro do drawer em vez de vazar por baixo", { timeout: 60_000 }, async () => {
  const { page, close } = await launch();
  try {
    const m = await page.evaluate(() => {
      const host = document.createElement("div");
      host.style.cssText = "position:fixed;left:0;top:0;width:380px;height:600px;z-index:99999";
      const items = Array.from({ length: 40 }, (_, i) => `<div class="queue-item" style="height:60px">${i}</div>`).join("");
      host.innerHTML = `<aside class="queue-drawer"><div class="queue-now-playing-section"><span class="queue-section-label">TOCANDO AGORA</span></div><div class="queue-upcoming-section"><span class="queue-section-label">A SEGUIR</span><div class="queue-list">${items}</div></div></aside>`;
      document.body.appendChild(host);
      const d = host.querySelector(".queue-drawer").getBoundingClientRect();
      const l = host.querySelector(".queue-list");
      const out = { drawerBottom: Math.round(d.bottom), listBottom: Math.round(l.getBoundingClientRect().bottom), scrollH: l.scrollHeight, clientH: l.clientHeight };
      host.remove();
      return out;
    });
    assert.ok(m.listBottom <= m.drawerBottom, `lista vaza do drawer: ${JSON.stringify(m)}`);
    assert.ok(m.scrollH > m.clientH, `lista não rola: ${JSON.stringify(m)}`);
  } finally {
    await close();
  }
});

test("mini-player nativo: redimensiona para 368x166 alwaysOnTop e restaura ao sair ou bloquear", { timeout: 60_000 }, async () => {
  const { app, page, pageErrors, close } = await launch();
  try {
    await app.evaluate(({ BrowserWindow }) => {
      const w = BrowserWindow.getAllWindows()[0];
      w.__topCalls = [];
      const origSet = w.setAlwaysOnTop.bind(w);
      w.setAlwaysOnTop = (...args) => {
        w.__topCalls.push(args);
        return origSet(...args);
      };
    });
    const readWin = () =>
      app.evaluate(({ BrowserWindow }) => {
        const w = BrowserWindow.getAllWindows()[0];
        const b = w.getBounds();
        return { width: b.width, height: b.height, resizable: w.isResizable(), topCalls: w.__topCalls };
      });

    const initial = await readWin();
    assert.ok(initial.width >= 940 && initial.height >= 620, `janela inicial inesperada: ${JSON.stringify(initial)}`);

    await page.evaluate(() => window.electronAPI.setMiniMode(true));
    await page.waitForFunction(() => window.innerWidth <= 400 && window.innerHeight <= 200, null, { timeout: 5_000 });
    const mini = await readWin();
    assert.ok(Math.abs(mini.width - 368) <= 4, `width: ${mini.width}`);
    assert.ok(Math.abs(mini.height - 166) <= 4, `height: ${mini.height}`);
    assert.equal(mini.resizable, false);
    assert.deepEqual(mini.topCalls.at(-1), [true, "floating"]);

    // Bloquear por PIN durante o mini-player restaura a janela para exibir o bloqueio inteiro
    await sec(page, "setPin", "123456");
    await sec(page, "lock");
    await page.waitForFunction(() => window.innerHeight >= 600, null, { timeout: 5_000 });
    const afterLock = await readWin();
    assert.ok(Math.abs(afterLock.width - initial.width) <= 4, `afterLock.width: ${afterLock.width}`);
    assert.ok(Math.abs(afterLock.height - initial.height) <= 4, `afterLock.height: ${afterLock.height}`);
    assert.equal(afterLock.resizable, true);
    assert.deepEqual(afterLock.topCalls.at(-1), [false]);
    assert.deepEqual(pageErrors, []);
  } finally {
    await close();
  }
});
