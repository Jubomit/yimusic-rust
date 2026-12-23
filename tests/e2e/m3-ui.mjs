// E2E das telas do M3 pela interface (CDP do WebView2). Só leitura na conta: nada é escrito no YouTube Music.
// Ações locais (privar no app, salvar da comunidade, histórico, buscas recentes) ficam no dataDir temporário.
// Uso: node tests/e2e/m3-ui.mjs <exe-debug> <dataDir> <legacyDir>
import { spawn } from "node:child_process";
import { readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import { silence } from "./audio.mjs";

const [exe, dataDir, legacyDir] = process.argv.slice(2);
const PORT = 9345;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const results = [];
const check = (name, ok, extra = "") => {
  results.push(`${ok ? "PASS" : "FAIL"} ${name}${extra ? " — " + extra : ""}`);
  console.log(results.at(-1));
};

silence(dataDir);
const child = spawn(exe, [], {
  env: { ...process.env, YIMUSIC_DATA_DIR: dataDir, YIMUSIC_LEGACY_DIR: legacyDir, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, YIMUSIC_MAIN_DEBUG_PORT: String(PORT) },
  stdio: "ignore"
});
let t;
for (let i = 0; i < 80 && !t; i++) {
  await sleep(500);
  try {
    t = (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).find((x) => x.type === "page");
  } catch {}
}
const ws = new WebSocket(t.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0;
const P = new Map();
const consoleErrors = [];
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (P.has(d.id)) {
    P.get(d.id)(d);
    P.delete(d.id);
  } else if (d.method === "Runtime.exceptionThrown") {
    consoleErrors.push(d.params.exceptionDetails?.exception?.description || d.params.exceptionDetails?.text);
  } else if (d.method === "Runtime.consoleAPICalled" && d.params.type === "error") {
    consoleErrors.push(d.params.args.map((a) => a.value ?? a.description).join(" "));
  }
};
const send = (method, params = {}) => new Promise((r) => { const i = ++id; P.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const js = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.result?.value;
const waitFor = async (expr, ms = 20000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    const v = await js(expr);
    if (v) return v;
    await sleep(200);
  }
  return null;
};
const count = (sel) => js(`document.querySelectorAll(${JSON.stringify(sel)}).length`);
const text = (sel) => js(`document.querySelector(${JSON.stringify(sel)})?.textContent?.trim() || ""`);
const click = (sel) => js(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return false; e.click(); return true; })()`);
const nav = (title) => js(`(() => { const b = [...document.querySelectorAll(".nav-item")].find(x => x.title === ${JSON.stringify(title)}); if (!b) return false; b.click(); return true; })()`);
const clickText = (sel, t) => js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find((x) => x.textContent.includes(${JSON.stringify(t)})); if (!e) return false; e.click(); return true; })()`);
const typeSearch = (v) => js(`(() => { const i = document.querySelector(".desktop-search-box input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(v)}); i.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
const rightClick = (sel) => js(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return false; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 40, clientY: r.top + 20 })); return true; })()`);
const key = (k) => js(`(() => { window.dispatchEvent(new KeyboardEvent("keydown", { key: ${JSON.stringify(k)}, bubbles: true })); return true; })()`);
const store = () => JSON.parse(readFileSync(join(dataDir, "state.json"), "utf8"));

await send("Runtime.enable");
check("app abriu", !!(await waitFor(`!!document.querySelector(".playerbar")`)));

try {
  check("Início: seções do feed", !!(await waitFor(`document.querySelectorAll(".home-view .content-section").length > 2`)), `${await count(".home-view .content-section")} seções`);
  check("Início: cartões de faixa e capas do herói", (await count(".quick-pick-item")) > 0 && (await count(".hero-art-card")) === 3);
  const more = await js(`!!document.querySelector(".section-more-btn")`);
  if (more) {
    const before = await count(".quick-pick-item");
    await click(".section-more-btn");
    await sleep(300);
    check("Início: Ver mais abre a seção", (await count(".quick-pick-item")) > before);
    await click(".section-more-btn");
  }
  await js(`(() => { [...document.querySelectorAll(".mood-chip")].find(b => b.textContent.includes("Relaxar"))?.click(); return true; })()`);
  check("Humor: vira busca \"Para o seu momento\"", !!(await waitFor(`[...document.querySelectorAll(".section-title")].some(h => h.textContent === "Para o seu momento") && document.querySelectorAll(".quick-pick-item").length > 0`)));
  await js(`(() => { [...document.querySelectorAll(".mood-chip")][0]?.click(); return true; })()`);

  check("Menu lateral: suas playlists", !!(await waitFor(`document.querySelectorAll(".playlists-list .playlist-item").length > 0`)), `${await count(".playlists-list .playlist-item")} playlists`);
  const badge = await waitFor(`(() => { const t = document.querySelector(".nav-badge")?.textContent; return t && t !== "–" ? t : null; })()`);
  check("Menu lateral: contador de curtidas", Number(badge) > 0, `${badge}`);

  await nav("Explorar");
  check("Explorar: Top Paradas com faixas", !!(await waitFor(`document.querySelectorAll(".explore-view .top-track-row").length > 0`)));
  check("Explorar: 3 paradas e 8 gêneros", (await count(".explore-btn-card")) === 3 && (await count(".genre-card")) === 8);
  await clickText(".genre-card", "Phonk");
  check("Explorar: gênero troca a lista", !!(await waitFor(`[...document.querySelectorAll(".section-title")].some(h => h.textContent.includes("Phonk")) && document.querySelector(".genre-card.is-selected")?.textContent.includes("Phonk")`)));

  await typeSearch("daft punk");
  check("Busca: Melhor Resultado", !!(await waitFor(`!!document.querySelector(".top-result-card")`)), await text(".top-result-title"));
  check("Busca: abas por tipo", (await count(".search-tabs .search-tag-chip")) >= 3, `${await count(".search-tabs .search-tag-chip")} abas`);
  await clickText(".search-tabs .search-tag-chip", "Artistas");
  check("Busca: aba Artistas mostra só artistas", !!(await waitFor(`document.querySelectorAll(".artist-result-card").length > 0 && !document.querySelector(".top-result-card")`)));
  await clickText(".search-tabs .search-tag-chip", "Tudo");
  await typeSearch("");
  check("Busca: termo entra nos recentes", !!(await waitFor(`[...document.querySelectorAll(".search-suggestions-row")].some(r => r.textContent.includes("RECENTES") && r.textContent.includes("daft punk"))`)));
  await sleep(600);
  check("Busca recente salva no store", JSON.stringify(store().search_history || []).includes("daft punk"));
  await typeSearch("dafy punk");
  await waitFor(`document.querySelector(".section-title")?.textContent.includes("dafy")`);
  const corrected = await waitFor(`document.querySelector(".search-corrected")?.textContent || null`, 12000);
  check("Busca: termo corrigido pelo YouTube", !!corrected, corrected || "sem correção");

  await typeSearch("daft punk");
  await waitFor(`document.querySelectorAll(".search-view .top-track-row").length > 3`);
  const rowsBefore = await count(".search-view .top-track-row");
  await js(`(() => { const i = document.querySelector(".tracks-search input"); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, "get lucky"); i.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
  check("Filtro da lista: \"get lucky\"", !!(await waitFor(`(() => { const n = document.querySelectorAll(".search-view .top-track-row").length; return n > 0 && n < ${rowsBefore}; })()`)), await text(".tracks-count"));
  await click(".tracks-search-clear");
  await click(".tracks-sort-btn");
  check("Ordenação: menu com 9 opções", (await count(".tracks-sort-menu li")) === 9);
  await clickText(".tracks-sort-menu button", "Título (A–Z)");
  const titles = await js(`[...document.querySelectorAll(".search-view .top-tracks-table .track-row-title-text")].slice(0, 5).map(e => e.textContent)`);
  const sorted = [...titles].sort((a, b) => a.localeCompare(b, "pt-BR", { sensitivity: "base", numeric: true }));
  check("Ordenação: Título (A–Z)", JSON.stringify(titles) === JSON.stringify(sorted), titles.join(" | "));

  await rightClick(".search-view .top-track-row");
  check("Menu da faixa abre no clique direito", !!(await waitFor(`!!document.querySelector(".track-menu")`)), `${await count(".track-menu [role=menuitem]")} itens`);
  check("Menu da faixa: foco no 1º item", await js(`document.activeElement?.getAttribute("role") === "menuitem"`));
  await key("ArrowDown");
  check("Menu da faixa: seta anda", await js(`document.activeElement?.textContent.includes("Adicionar à fila")`));
  await key("Escape");
  check("Menu da faixa: Esc fecha", !!(await waitFor(`!document.querySelector(".track-menu")`)));
  await rightClick(".search-view .top-track-row");
  await waitFor(`!!document.querySelector(".track-menu")`);
  await clickText(".track-menu button", "Adicionar à fila");
  check("Adicionar à fila → toca (fila vazia) e aviso", !!(await waitFor(`!!document.querySelector(".app-toast")`)) || (await text(".player-title")).length > 0, await text(".player-title"));
  await rightClick(".search-view .top-track-row");
  await waitFor(`!!document.querySelector(".track-menu")`);
  await clickText(".track-menu button", "Adicionar à playlist");
  check("Adicionar à playlist: lista suas playlists", !!(await waitFor(`document.querySelectorAll(".atp-item:not(.atp-new)").length > 0`)), `${await count(".atp-item:not(.atp-new)")} playlists`);
  await click(".atp-new");
  check("Adicionar à playlist: formulário de nova", !!(await waitFor(`!!document.querySelector(".atp-new-form input")`)));
  await js(`(() => { document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); return true; })()`);
  check("Adicionar à playlist: Esc fecha sem criar nada", !!(await waitFor(`!document.querySelector(".atp-card")`)));

  await click(".search-view .top-track-row");
  await sleep(500);
  const playing = await text(".player-title");
  check("Clique na linha escolhe a faixa", playing.length > 0 && playing !== "Nada tocando", playing);
  await sleep(600);
  check("Histórico salvo no store", (store().history || []).length > 0, `${(store().history || []).length} faixas`);

  await typeSearch("");
  await nav("Biblioteca");
  check("Biblioteca: playlists da conta", !!(await waitFor(`document.querySelectorAll(".library-view .playlist-card").length > 0`)), `${await count(".library-view .playlist-card")} cartões`);
  check("Biblioteca: atalhos e tocadas recentemente", (await count(".lib-card")) === 3 && (await count(".library-view .quick-pick-item")) > 0);

  await click(".playlists-list .playlist-item");
  check("Playlist: abre com faixas", !!(await waitFor(`document.querySelectorAll(".playlist-detail-view .top-track-row").length > 0`)), await text(".detail-title"));
  check("Playlist do usuário: editar/excluir/importar", (await count(".playlist-detail-view .detail-actions-row button")) >= 5);
  await clickText(".detail-actions-row button", "Editar");
  check("Playlist: formulário de edição com o nome", !!(await waitFor(`document.querySelector(".playlist-edit-form input")?.value.length > 0`)));
  await clickText(".playlist-edit-actions button", "Cancelar");
  await rightClick(".playlist-detail-view .top-track-row");
  await waitFor(`!!document.querySelector(".track-menu")`);
  const items = await js(`[...document.querySelectorAll(".track-menu [role=menuitem]")].map(b => b.textContent.trim())`);
  check("Menu na playlist editável: Substituir e Remover", items.some((x) => x.startsWith("Substituir")) && items.some((x) => x.startsWith("Remover")), items.join(", "));
  await clickText(".track-menu button", "Substituir");
  check("Substituir: busca pelo título já preenchida", !!(await waitFor(`document.querySelectorAll(".atp-item").length > 0 && document.querySelector(".atp-filter input")?.value.length > 0`)));
  await js(`(() => { document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); return true; })()`);
  await waitFor(`!document.querySelector(".atp-card")`);

  const big = await js(`(async () => {
    const lib = await window.__TAURI__.core.invoke("ytm_library");
    for (const p of lib.playlists.filter(p => p.id.startsWith("PL"))) {
      const d = await window.__TAURI__.core.invoke("ytm_playlist", { id: p.id });
      if (d.tracks.length > 60) return p.title;
    }
    return null; })()`);
  if (big) {
    await clickText(".playlists-list .playlist-item", big);
    await waitFor(`!!document.querySelector(".virtual-tracks-slice")`);
    const rendered = await count(".virtual-tracks-slice .top-track-row");
    const total = await js(`Number(document.querySelector(".virtual-tracks-slice")?.getAttribute("aria-label")?.split(" ")[0])`);
    check("Lista virtual: só a janela visível", rendered > 0 && rendered < total, `${rendered} de ${total}`);
    await js(`(() => { const s = document.querySelector(".main-scroll-area"); s.scrollTop = s.scrollHeight; return true; })()`);
    await sleep(400);
    const last = await js(`Number([...document.querySelectorAll(".virtual-tracks-slice [role=listitem]")].at(-1)?.getAttribute("aria-posinset"))`);
    check("Lista virtual: rolar até o fim mostra a última", last === total, `${last}/${total}`);
    const fps = await js(`new Promise((ok) => { const s = document.querySelector(".main-scroll-area"); s.scrollTop = 0; let frames = 0; const t0 = performance.now();
      const step = () => { frames++; s.scrollTop += 120; if (performance.now() - t0 < 2000) requestAnimationFrame(step); else ok(Math.round(frames / ((performance.now() - t0) / 1000))); }; requestAnimationFrame(step); })`);
    check("Lista virtual: rolagem fluida", fps >= 50, `${fps} fps`);
    await js(`(() => { document.querySelector(".main-scroll-area").scrollTop = 0; return true; })()`);
  } else {
    check("Lista virtual (sem playlist > 60 faixas na conta)", true, "pulado");
  }

  await click(".playlist-detail-view .top-track-row .artist-link");
  check("Artista: abre pelo nome na linha", !!(await waitFor(`!!document.querySelector(".artist-hero") && document.querySelectorAll(".artist-view .top-track-row").length > 0`)), await text(".detail-title"));
  check("Artista: Top músicas (5) e seções", (await count(".artist-view .quick-picks-grid")) >= 1 && (await count(".artist-view .content-section")) >= 2);
  await click(".artist-back-btn");
  check("Artista: Voltar retorna à playlist", !!(await waitFor(`!!document.querySelector(".playlist-detail-view")`)));

  await typeSearch("lofi hip hop");
  await waitFor(`[...document.querySelectorAll(".search-tabs .search-tag-chip")].some(b => b.textContent === "Playlists")`);
  await clickText(".search-tabs .search-tag-chip", "Playlists");
  await waitFor(`document.querySelectorAll(".search-view .playlist-card").length > 0`);
  const plTitle = await text(".search-view .playlist-card .card-title");
  await click(".search-view .playlist-card");
  await waitFor(`!!document.querySelector(".playlist-detail-view .detail-actions-row")`);
  await clickText(".detail-actions-row button", "Salvar na biblioteca");
  check("Salvar da comunidade: aviso e botão", !!(await waitFor(`[...document.querySelectorAll(".detail-actions-row button")].some(b => b.textContent.includes("Salva da comunidade"))`)));
  await sleep(500);
  check("Salvas no store", JSON.stringify(store().saved_playlists || []).includes(plTitle.slice(0, 10)), plTitle);
  await nav("Biblioteca");
  check("Biblioteca: Playlists Salvas mostra a salva", !!(await waitFor(`document.querySelectorAll("#saved-playlists-section .playlist-card").length === 1`)));
  await click("#saved-playlists-section .card-remove-btn");
  check("Remover das salvas", !!(await waitFor(`document.querySelectorAll("#saved-playlists-section .playlist-card").length === 0`)));

  await nav("Músicas Curtidas");
  check("Curtidas: lista da conta", !!(await waitFor(`document.querySelectorAll(".liked-view .top-track-row").length > 0`)), await text(".detail-stats"));
  const shown = await js(`Number(document.querySelector(".detail-stats")?.textContent.match(/(\\d+) músicas/)?.[1])`);
  check("Curtidas: contador do menu = lista", String(shown) === (await text(".nav-badge")), `${shown} × ${await text(".nav-badge")}`);

  await nav("Histórico");
  check("Histórico: faixa tocada aparece com \"hoje às\"", !!(await waitFor(`document.querySelector(".history-row-when")?.textContent.startsWith("hoje às")`)));
  check("Histórico: gráfico 7 dias e sequência", (await count(".history-chart-col")) === 7 && (await text(".history-streak")).includes("1 dia"));
  await clickText(".history-chart-toggle button", "30 dias");
  check("Histórico: 30 dias", (await count(".history-chart-col")) === 30);
} catch (err) {
  check("roteiro sem exceção", false, String(err));
} finally {
  check("console sem erro", consoleErrors.length === 0, consoleErrors.slice(0, 3).join(" | "));
  child.kill();
  console.log(`\n${results.filter((r) => r.startsWith("PASS")).length}/${results.length} PASS`);
  process.exit(0);
}
