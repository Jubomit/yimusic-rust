import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { launch, sleep } from "./harness.mjs";

const [exe, shots] = process.argv.slice(2);
const seal = (file) =>
  execFileSync("powershell", [
    "-NoProfile",
    "-Command",
    `Add-Type -AssemblyName System.Security; $p = [Text.Encoding]::UTF8.GetBytes('SAPISID=falso; SID=falso'); $b = [Security.Cryptography.ProtectedData]::Protect($p, $null, 'CurrentUser'); [IO.File]::WriteAllBytes('${file.replaceAll("'", "''")}', [byte[]]([Text.Encoding]::ASCII.GetBytes('YMV1') + $b))`,
  ]);
const app = await launch(exe, {
  seed: (data) => {
    seal(join(data, "vault.rs.enc"));
    writeFileSync(join(data, "state.json"), JSON.stringify({ account: { isConnected: true, name: "Pessoa Teste" }, prefs: { autoRadio: false } }));
  },
});
const { check } = app;
const boot = async (options) => {
  await app.send("Page.addScriptToEvaluateOnNewDocument", {
    source: `(() => {
      const real = window.__realFetch ?? (window.__realFetch = window.fetch);
      const options = ${JSON.stringify(options)};
      const reply = (value, status = "ok") => new Response(JSON.stringify(value), { headers: { "Content-Type": "application/json", "Tauri-Response": status } });
      const wait = (ms) => new Promise((r) => setTimeout(r, ms));
      window.__fresh = options.fresh;
      window.__calls = [];
      window.fetch = async (url, init) => {
        const cmd = String(url?.url ?? url).split("/").at(-1);
        if (cmd === "auth_get_account") {
          await wait(options.delay);
          window.__fresh = true;
          return reply({ is_connected: true, reason: "", message: "", renewed: options.renewed, account: { is_connected: true, name: "Pessoa Teste" } });
        }
        if (cmd === "ytm_home") {
          window.__calls.push(window.__fresh ? "home" : "home-visitante");
          const title = window.__fresh ? "Do seu histórico" : "Em alta";
          return reply({ sections: [{ title, tracks: [], playlists: [{ id: "PLx", kind: "playlist", title, subtitle: "" }] }] });
        }
        if (cmd === "ytm_library") {
          window.__calls.push(window.__fresh ? "library" : "library-visitante");
          if (!window.__fresh || window.__broken) return reply({ code: "parse", message: "Falha" }, "error");
          return reply({ playlists: [{ id: "PLfoco", kind: "playlist", title: "Foco", subtitle: "12 músicas" }, { id: "PLviagem", kind: "playlist", title: "Viagem", subtitle: "8 músicas" }] });
        }
        return real(url, init);
      };
    })()`,
  });
  await app.send("Page.reload");
  await sleep(600);
  await app.until(`!!document.querySelector(".app-workspace")`);
};
const home = (title) => `[...document.querySelectorAll(".home-view .section-title")].some((e) => e.textContent === ${JSON.stringify(title)})`;
const side = `[...document.querySelectorAll(".playlist-item .playlist-title")].map((e) => e.textContent).join()`;

try {
  await app.send("Page.enable");
  await boot({ fresh: false, renewed: true, delay: 3000 });
  await app.js(`document.querySelector(".sidebar").classList.contains("collapsed") && document.querySelector(".sidebar-collapse-btn").click()`);
  check("espera a sessão antes de carregar", (await app.js(`window.__calls.length === 0`)) && (await app.until(`document.querySelector(".sidebar-playlists").textContent.includes("Carregando playlists")`, 1500)), await app.js(`window.__calls`));
  check("início vem da conta", await app.until(home("Do seu histórico")));
  check("lateral mostra as playlists da conta", await app.until(`${side} === "Foco,Viagem"`), await app.js(side));
  check("nada foi pedido como visitante", await app.js(`window.__calls.every((c) => !c.endsWith("visitante"))`), await app.js(`window.__calls`));
  if (shots) await app.shot(`${shots}/lateral.png`);

  await boot({ fresh: false, renewed: true, delay: 24000 });
  check("verificação lenta não trava a tela", await app.until(home("Em alta"), 23000));
  check("falha na lateral oferece nova tentativa", await app.until(`!!document.querySelector("#btn-retry-account-playlists")`));
  if (shots) await app.shot(`${shots}/lateral-erro.png`);
  check("renovação tardia recarrega o início", await app.until(home("Do seu histórico"), 10000));
  check("e a lateral", await app.until(`${side} === "Foco,Viagem"`), await app.js(side));
} catch (e) {
  check("execução", false, e.stack);
} finally {
  await app.finish();
}
