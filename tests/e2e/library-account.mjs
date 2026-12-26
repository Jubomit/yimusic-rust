import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { launch, makeMusic, sleep } from "./harness.mjs";

const [exe, shots] = process.argv.slice(2);
const env = {};
const app = await launch(exe, {
  env,
  seed: (data, root) => {
    const music = join(root, "musicas");
    makeMusic(join(music, "Disco"));
    env.YIMUSIC_TEST_PICK = music;
    writeFileSync(join(data, "vault.rs.enc"), "sessao-falsa");
    writeFileSync(
      join(data, "state.json"),
      JSON.stringify({
        account: { isConnected: true, name: "Pessoa Teste" },
        prefs: { historyEnabled: true, repeat: "off", autoRadio: false },
        local_playlists: [{ id: "pl-teste", name: "Viagem", tracks: [] }],
        saved_playlists: [
          { id: "PLsalva", kind: "playlist", title: "Descobertas", subtitle: "Outra pessoa", savedAt: 2 },
          { id: "PLfoco", kind: "playlist", title: "Foco", subtitle: "Repetida", savedAt: 1 },
        ],
      }),
    );
  },
});
const { check } = app;
const shot = (name) => shots && app.shot(`${shots}/${name}.png`);
const mockAccount = `(() => {
  const real = window.fetch;
  const reply = (value, status = "ok") => new Response(JSON.stringify(value), { headers: { "Content-Type": "application/json", "Tauri-Response": status } });
  window.__created = [];
  const list = [
    { id: "PLfoco", kind: "playlist", title: "Foco", subtitle: "12 músicas" },
    { id: "MPREalbum", kind: "album", title: "Rotina", subtitle: "Marta Lins" },
  ];
  window.fetch = async (url, options) => {
    const cmd = String(url?.url ?? url).split("/").at(-1);
    if (cmd === "ytm_library") return reply({ playlists: list });
    if (cmd === "ytm_playlist_create") {
      const args = JSON.parse(options.body);
      window.__created.push(args);
      if (window.__refuse) return reply({ code: "error", message: "Não" }, "error");
      list.unshift({ id: "PLnova", kind: "playlist", title: args.title, subtitle: "Privada" });
      return reply("PLnova");
    }
    return real(url, options);
  };
  return window.fetch !== real;
})()`;
const titles = `[...document.querySelectorAll("#library-playlists .card-title")].map((e) => e.textContent)`;
const shows = (list) => app.until(`JSON.stringify(${titles}) === ${JSON.stringify(JSON.stringify(list))}`);
const songs = `document.querySelectorAll("#library-songs .track-row-hit").length`;
const filter = (n) => app.js(`document.querySelectorAll(".library-switch button")[${n}].click()`);

try {
  await app.until(`!!document.querySelector(".home-view")`);
  check("conta simulada", await app.js(mockAccount));
  await app.js(`document.querySelector(".sidebar").classList.contains("collapsed") && document.querySelector(".sidebar-collapse-btn").click()`);
  await app.nav("Biblioteca");
  await app.js(`[...document.querySelectorAll(".library-view .storage-btn")].forEach((b) => b.click())`);
  check("biblioteca reúne tudo, sem repetir", await shows(["Músicas curtidas", "Foco", "Descobertas", "Viagem"]), await app.js(titles));
  check("cada cartão diz a origem", await app.js(`[...document.querySelectorAll("#library-playlists .playlist-card")].every((c) => c.querySelector(".card-origin-badge")?.ariaLabel)`));
  check("álbum fica em separado", (await app.js(`document.querySelector("#library-albums .card-title")?.textContent`)) === "Rotina");
  await app.click("#btn-add-folder");
  check("músicas do computador entram", await app.until(`${songs} === 6`));
  await shot("biblioteca-tudo");
  await filter(1);
  check("filtro YouTube Music", (await shows(["Músicas curtidas", "Foco", "Descobertas"])) && (await app.js(`!document.querySelector("#library-songs")`)), await app.js(titles));
  await filter(2);
  check("filtro Neste computador", (await shows(["Viagem"])) && (await app.js(`!document.querySelector("#library-albums") && !!document.querySelector("#library-songs")`)), await app.js(titles));
  await filter(0);
  await app.type(".library-view .tracks-search input", "marta");
  check("busca filtra as músicas", await app.until(`${songs} === 2 && !document.querySelector("#library-playlists")`));
  await app.js(`document.querySelector(".library-view .tracks-search-clear").click()`);
  check("limpar a busca devolve tudo", await app.until(`${songs} === 6`));

  await app.click("#btn-new-account-playlist");
  await app.type("#new-playlist-name", "Domingo");
  await shot("nova-playlist");
  check("destino padrão é o YouTube Music", await app.js(`document.querySelector(".new-playlist-option.active").textContent.includes("YouTube Music")`));
  await app.js(`window.__refuse = true; document.querySelector(".new-playlist-form").requestSubmit()`);
  check("erro mantém o nome", (await app.until(`!!document.querySelector(".app-toast-error")`)) && (await app.js(`document.querySelector("#new-playlist-name").value`)) === "Domingo");
  await app.js(`window.__refuse = false; document.querySelector(".new-playlist-form").requestSubmit()`);
  check("cria no YouTube Music e abre", await app.until(`document.querySelector(".playlist-detail-view .detail-title")?.textContent === "Domingo"`));
  check("vai sem músicas", (await app.js(`JSON.stringify(window.__created.at(-1))`)) === '{"title":"Domingo","videoIds":[]}', await app.js(`window.__created.at(-1)`));
  check("menu mostra a nova", await app.until(`[...document.querySelectorAll(".playlist-item .playlist-title")].some((e) => e.textContent === "Domingo")`));

  await app.nav("Biblioteca");
  for (const theme of ["light", "dark"]) {
    await app.js(`document.documentElement.dataset.theme = "${theme}"`);
    await shot(`biblioteca-${theme}`);
  }
  await app.send("Emulation.setDeviceMetricsOverride", { width: 900, height: 700, deviceScaleFactor: 1, mobile: false });
  await sleep(400);
  check("cabe em 900 px", await app.js(`(() => { const e = document.querySelector("#main-scroll-area"); return e.scrollWidth <= e.clientWidth; })()`));
  check("playlists do menu alcançáveis em janela baixa", await app.js(`document.querySelector(".sidebar-playlists").clientHeight > 100`), await app.js(`document.querySelector(".sidebar-playlists").clientHeight`));
  await shot("biblioteca-900");
  check("títulos do menu inteiros", await app.js(`[...document.querySelectorAll(".sidebar-section-header > span")].every((e) => e.scrollWidth <= e.clientWidth)`));
  check("sem erro no console", app.errors.length === 0, app.errors);
} catch (e) {
  check("execução", false, e.stack);
} finally {
  await app.finish();
}
