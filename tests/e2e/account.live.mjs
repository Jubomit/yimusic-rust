// Smoke COM conta (opt-in, não roda no `npm run test:e2e`): npm run test:e2e:account
// Usa uma cópia do perfil dev logado (scripts/dev-session.mjs). Só leitura: não curte, não cria nem edita playlist.
// Toca uma faixa por alguns segundos (sai áudio) e pausa no fim.
import { test } from "node:test";
import assert from "node:assert/strict";
import { launchLoggedIn, hasSavedSession } from "../../scripts/dev-session.mjs";

test("logado: conta, Início, busca e reprodução", { timeout: 120_000, skip: !hasSavedSession() && "sem cofre dev" }, async () => {
  const { page, pageErrors, close } = await launchLoggedIn();
  try {
    await page.waitForLoadState("load");
    await page.waitForFunction(() => !!window.electronAPI && document.querySelector("#root")?.children.length > 0, null, { timeout: 30_000 });
    const acc = await page.evaluate(() => window.electronAPI.getAccount());
    assert.equal(acc.success !== false && !!acc.account?.isConnected, true, `conta: ${JSON.stringify({ ...acc, account: acc.account && { isConnected: acc.account.isConnected } })}`);

    // Sai da tela de login: a Sidebar aparece
    await page.getByText("Configurações").first().waitFor({ timeout: 30_000 });

    const search = await page.evaluate(() => window.electronAPI.ytm.search("daft punk"));
    assert.equal(search.success, true, search.error);
    const first = search.data?.tracks?.[0] || search.data?.[0];
    assert.ok(first?.id, "busca sem faixa");

    await page.evaluate((id) => {
      window.__states = [];
      window.electronAPI.player.onState((s) => window.__states.push(s));
      return window.electronAPI.player.load(id, true);
    }, first.id);
    await page.waitForFunction(() => window.__states.some((s) => s.playing && s.currentTime > 1), null, { timeout: 60_000 });

    assert.deepEqual(pageErrors, []);
  } finally {
    await close();
  }
});
