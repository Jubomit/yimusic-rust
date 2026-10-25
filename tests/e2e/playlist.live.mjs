// Playlist COM conta (opt-in, não roda no `npm run test:e2e`): npm run test:e2e:playlist
// Escreve na conta só numa playlist PRIVADA temporária ("YiMusic teste <hora>") criada aqui e apagada no fim
// (e sobras de execuções que caíram). Playlists reais não são tocadas. Não toca áudio.
// Usa uma cópia do perfil dev logado (scripts/dev-session.mjs).
import { test } from "node:test";
import assert from "node:assert/strict";
import { launchLoggedIn, hasSavedSession } from "../../scripts/dev-session.mjs";

const PREFIX = "YiMusic teste";
const A = "BSTsnWoslP4"; // Bohemian Rhapsody (versão "música")
const V = "fJ9rUzIMcZQ"; // Bohemian Rhapsody (videoclipe oficial): contraparte de A
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

test("logado: adicionar/remover em playlist (temporária)", { timeout: 600_000, skip: !hasSavedSession() && "sem cofre dev" }, async (t) => {
  const { page, pageErrors, close } = await launchLoggedIn();
  const api = (method, ...args) => page.evaluate(({ method, args }) => window.electronAPI.ytm[method](...args), { method, args });
  const read = async (pid) => {
    const r = await api("playlist", pid);
    assert.equal(r.success, true, `ler playlist: ${r.error}`);
    return r.data;
  };
  // Leitura logo após escrita pode vir atrasada: repete até a condição (ou 15 s)
  const waitFor = async (pid, cond, label) => {
    let last;
    for (let i = 0; i < 15; i++) {
      last = await read(pid);
      if (cond(last)) return last;
      await sleep(1000);
    }
    assert.fail(`${label}: ${JSON.stringify(last.tracks.map((t) => [t.id, t.copies]))}`);
  };
  const copiesOf = (pl, id) => pl.tracks.find((t) => t.id === id)?.copies || 0;
  const cleanupLeftovers = async () => {
    const lib = await api("library");
    for (const pl of lib.data?.playlists || []) {
      if (pl.kind === "playlist" && String(pl.title).startsWith(PREFIX)) await api("deletePlaylist", pl.id);
    }
  };

  let pid = null;
  try {
    await page.waitForFunction(() => !!window.electronAPI?.ytm?.deletePlaylist, null, { timeout: 30_000 });
    await page.evaluate(() => window.electronAPI.player.pause());
    await page.getByText("Configurações").first().waitFor({ timeout: 30_000 });
    await cleanupLeftovers();

    // Faixas B e C: da busca, diferentes de A/V
    const s = await api("search", "daft punk");
    assert.equal(s.success, true, s.error);
    const [B, C] = s.data.tracks.map((t) => t.id).filter((id) => id !== A && id !== V);
    assert.ok(B && C, "busca sem faixas suficientes");

    // 1. criar com A
    const title = `${PREFIX} ${new Date().toISOString().slice(0, 19)}`;
    const created = await api("createPlaylist", title, A);
    assert.equal(created.success, true, created.error);
    pid = created.data.playlistId;
    let pl = await waitFor(pid, (p) => copiesOf(p, A) === 1, "1. A depois de criar");
    assert.equal(pl.editable, true, "playlist própria tem de ser editável");
    assert.equal(pl.duplicates, 0);

    // 2. A de novo sem force → duplicata exata, nada muda
    let r = await api("addToPlaylist", pid, A);
    assert.equal(r.duplicate, true, `2. ${JSON.stringify(r)}`);
    assert.equal(r.version, false);
    await sleep(1500);
    assert.equal(copiesOf(await read(pid), A), 1, "2. A continua com 1 cópia");

    // 3. videoclipe de A (id diferente) → "outra versão", nada muda (o bug relatado: o YouTube aceitava)
    r = await api("addToPlaylist", pid, V);
    assert.equal(r.duplicate, true, `3. ${JSON.stringify(r)}`);
    assert.equal(r.version, true);
    assert.ok(r.existingTitle, "3. título da versão que já está");
    await sleep(1500);
    pl = await read(pid);
    assert.equal(pl.tracks.length, 1, "3. nada entrou");
    assert.equal(pl.duplicates, 0);

    // 4. A com force → 2 cópias
    r = await api("addToPlaylist", pid, A, true);
    assert.equal(r.success, true, `4. ${r.error}`);
    pl = await waitFor(pid, (p) => copiesOf(p, A) === 2, "4. A com 2 cópias");
    assert.equal(pl.duplicates, 1);
    assert.equal(new Set(pl.tracks[0].setVideoIds).size, 2, "4. cada cópia com seu setVideoId");

    // 5. remover repetidas → 1 cópia
    r = await api("removeDuplicates", pid);
    assert.equal(r.success, true, `5. ${r.error}`);
    assert.equal(r.data.removed, 1);
    pl = await waitFor(pid, (p) => copiesOf(p, A) === 1, "5. A volta a 1 cópia");
    assert.equal(pl.duplicates, 0);
    r = await api("removeDuplicates", pid);
    assert.equal(r.data?.removed, 0, "5. sem repetidas, nada a remover");

    // 6. B entra; B de novo → duplicata (pré-checagem pelo cache, a leitura ainda pode não ter B)
    r = await api("addToPlaylist", pid, B);
    assert.equal(r.success, true, `6. ${r.error}`);
    r = await api("addToPlaylist", pid, B);
    assert.equal(r.duplicate, true, `6. B repetida: ${JSON.stringify(r)}`);
    pl = await waitFor(pid, (p) => copiesOf(p, B) === 1, "6. B com 1 cópia");

    // 7. duas adições simultâneas de C → 1 sucesso + 1 duplicata, 1 cópia
    const both = await page.evaluate(
      ({ pid, C }) => Promise.all([window.electronAPI.ytm.addToPlaylist(pid, C), window.electronAPI.ytm.addToPlaylist(pid, C)]),
      { pid, C }
    );
    assert.equal(both.filter((x) => x.success).length, 1, `7. ${JSON.stringify(both)}`);
    assert.equal(both.filter((x) => x.duplicate).length, 1, `7. ${JSON.stringify(both)}`);
    pl = await waitFor(pid, (p) => copiesOf(p, C) === 1, "7. C com 1 cópia");
    await sleep(3000);
    assert.equal(copiesOf(await read(pid), C), 1, "7. C não ganhou cópia atrasada");

    // 8. remover B pelo setVideoId → some; remover o mesmo de novo → erro (não pode parecer sucesso)
    const setB = pl.tracks.find((t) => t.id === B).setVideoIds[0];
    r = await api("removeFromPlaylist", pid, B, setB);
    assert.equal(r.success, true, `8. ${r.error}`);
    pl = await waitFor(pid, (p) => copiesOf(p, B) === 0, "8. B removida");
    r = await api("removeFromPlaylist", pid, B, setB);
    assert.equal(r.success, false, "8. remover de novo falha");

    // 9. sem setVideoId remove a última cópia
    r = await api("addToPlaylist", pid, A, true);
    assert.equal(r.success, true, `9. ${r.error}`);
    pl = await waitFor(pid, (p) => copiesOf(p, A) === 2, "9. A com 2 cópias");
    const [firstA, lastA] = pl.tracks.find((t) => t.id === A).setVideoIds;
    r = await api("removeFromPlaylist", pid, A);
    assert.equal(r.success, true, `9. ${r.error}`);
    // Sai a última cópia que a leitura do main enxerga (logo após a escrita a leitura pode ainda não ter a nova):
    // qualquer uma das duas serve, são a mesma faixa
    assert.ok([firstA, lastA].includes(r.data.setVideoId), "9. saiu uma das cópias");
    pl = await waitFor(pid, (p) => copiesOf(p, A) === 1, "9. A volta a 1 cópia");
    assert.ok([firstA, lastA].includes(pl.tracks.find((t) => t.id === A).setVideoIds[0]), "9. ficou a outra cópia");

    // 10. B removida já não conta como duplicata (cache atualizado): entra de novo
    r = await api("addToPlaylist", pid, B);
    assert.equal(r.success, true, `10. B depois de removida: ${JSON.stringify(r)}`);
    await waitFor(pid, (p) => copiesOf(p, B) === 1, "10. B de volta");

    // 10b. substituir: a faixa nova assume a posição exata da antiga; "Desfazer" (substituir de volta) restaura
    const D = s.data.tracks.map((t) => t.id).filter((id) => ![A, V, B, C].includes(id))[2];
    assert.ok(D, "busca sem faixa extra para substituir");
    pl = await read(pid);
    const order = () => pl.tracks.map((t) => t.id);
    const before = order();
    assert.ok(before.length >= 3, `10b. playlist com ${before.length} faixas`);
    const victim = before[1]; // a do meio: a posição só vale se não for fim nem topo por acaso
    const victimSet = pl.tracks[1].setVideoIds[0];
    r = await api("replaceInPlaylist", pid, victim, victimSet, victim);
    assert.equal(r.success, false, "10b. substituir por si mesma é recusado");
    r = await api("replaceInPlaylist", pid, victim, victimSet, before[0]);
    assert.equal(r.duplicate, true, `10b. nova já na playlist → duplicata: ${JSON.stringify(r)}`);
    r = await api("replaceInPlaylist", pid, victim, victimSet, D);
    assert.equal(r.success, true, `10b. ${r.error}`);
    const { newSetVideoId } = r.data;
    pl = await waitFor(pid, (p) => copiesOf(p, D) === 1 && copiesOf(p, victim) === 0, "10b. D no lugar de " + victim);
    const expected = [...before];
    expected[1] = D;
    assert.deepEqual(order(), expected, "10b. mesma posição, resto da ordem intacta");
    r = await api("replaceInPlaylist", pid, D, newSetVideoId, victim, true);
    assert.equal(r.success, true, `10b. desfazer: ${r.error}`);
    pl = await waitFor(pid, (p) => copiesOf(p, victim) === 1 && copiesOf(p, D) === 0, "10b. desfeito");
    assert.deepEqual(order(), before, "10b. desfazer restaura a ordem original");

    // 11. recusas: curtidas, playlist de outro dono
    r = await api("addToPlaylist", "LM", B);
    assert.equal(r.success, false, "11. LM recusada");
    const foreign = (await api("search", "queen greatest hits")).data?.playlists?.find((p) => /^(VL)?PL/.test(p.id) && !p.title.startsWith(PREFIX));
    if (foreign) {
      const fpl = await read(foreign.id);
      assert.equal(fpl.editable, false, "11. playlist de terceiros não é editável");
      if (fpl.tracks[0]) {
        r = await api("removeFromPlaylist", foreign.id, fpl.tracks[0].id);
        assert.equal(r.success, false, "11. remover de playlist de terceiros falha");
        r = await api("replaceInPlaylist", foreign.id, fpl.tracks[0].id, undefined, B);
        assert.equal(r.success, false, "11. substituir em playlist de terceiros falha");
      }
    }

    // 12. UI: playlist pela Sidebar, menu da faixa, modal de duplicata, remover + Desfazer.
    // A biblioteca do YouTube demora a listar playlist nova (medido em 2026-10-21: > 40 s); Sidebar e modal vêm dela.
    // Espera até 3 min; se não aparecer, a parte de UI fica de fora (avisado) e é coberta na playlist real.
    let inLibrary = false;
    for (let i = 0; i < 18 && !inLibrary; i++) {
      const lib = await api("library");
      inLibrary = !!lib.data?.playlists?.some((p) => p.title === title);
      if (!inLibrary) await sleep(10_000);
    }
    if (!inLibrary) {
      t.diagnostic("12. UI pulada: a biblioteca do YouTube ainda não lista a playlist nova");
    } else {
      await page.reload({ waitUntil: "domcontentloaded" });
      await page.locator(".playlist-item", { hasText: title }).first().click({ timeout: 30_000 });
      const rowA = page.locator(".top-track-row", { hasText: "Bohemian Rhapsody" }).first();
      await rowA.waitFor({ timeout: 30_000 });
      await rowA.click({ button: "right" });
      await page.getByRole("menuitem", { name: "Remover desta playlist" }).waitFor({ timeout: 5000 });
      await page.getByRole("menuitem", { name: "Adicionar à playlist" }).click();
      await page.locator(".atp-item", { hasText: title }).first().click();
      await page.locator(".atp-confirm", { hasText: "já está em" }).waitFor({ timeout: 15_000 });
      await page.locator(".atp-confirm").getByRole("button", { name: "Cancelar" }).click();
      await page.keyboard.press("Escape");
      await sleep(1500);
      assert.equal(copiesOf(await read(pid), A), 1, "12. Cancelar não adicionou");

      await rowA.click({ button: "right" });
      await page.getByRole("menuitem", { name: "Remover desta playlist" }).click();
      await page.locator(".app-toast", { hasText: "Removida da playlist" }).waitFor({ timeout: 15_000 });
      await waitFor(pid, (p) => copiesOf(p, A) === 0, "12. A removida pela UI");
      await page.locator(".app-toast-action", { hasText: "Desfazer" }).first().click();
      await waitFor(pid, (p) => copiesOf(p, A) === 1, "12. Desfazer devolveu A");
    }

    assert.deepEqual(pageErrors, []);
  } finally {
    if (pid) {
      const d = await api("deletePlaylist", pid).catch((e) => ({ success: false, error: e.message }));
      if (!d.success) console.error(`ATENÇÃO: playlist de teste ${pid} não foi apagada: ${d.error}`);
    }
    await close();
  }
});
