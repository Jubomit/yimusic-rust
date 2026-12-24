import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { launch, sleep } from "./harness.mjs";

const [exe, shot] = process.argv.slice(2);
const VIDEO = "aaaaaaaaaaa";
const LOCAL = "local-0123456789abcdef";
const song = (id) => ({ id, title: "Teste", artist: "Teste", played_at: 1 });
let audio, vault;
const app = await launch(exe, {
  seed: (data) => {
    const library = join(data, "local", "downloads");
    mkdirSync(join(library, "audio"), { recursive: true });
    audio = join(library, "audio", `${VIDEO}.webm`);
    writeFileSync(audio, Buffer.alloc(2048, 1));
    writeFileSync(join(library, "index.json"), JSON.stringify({ version: 1, tracks: [{ ...song(VIDEO), ext: "webm", mimeType: "audio/webm", bytes: 2048 }] }));
    vault = join(data, "vault.rs.enc");
    writeFileSync(vault, "sessao-falsa");
    writeFileSync(
      join(data, "state.json"),
      JSON.stringify({ history: [song(VIDEO), song(LOCAL)], liked: [VIDEO, LOCAL] }),
    );
  },
});
const { check } = app;
const titles = () => app.js(`[...document.querySelectorAll(".nav-item")].map((b) => b.title)`);
const state = async () => (await app.invoke("store_get_all")).v;
const has = (sel) => `!!document.querySelector(${JSON.stringify(sel)})`;

try {
  check("abre sem exigir login", await app.until(has(".home-view")));
  check("sem conta não mostra telas da conta", !(await titles()).includes("Explorar"));
  await app.click(".header-login-btn");
  check("botão abre a janela de login", await app.until(has("#login-dialog #btn-google-login-native")));
  if (shot) await app.shot(shot);
  await app.click(".lg-advanced-toggle");
  check("opções avançadas abrem", await app.until(has("#lg-cookie-input")));
  await app.click(".lg-close");
  check("janela de login fecha", await app.until(`!${has("#login-dialog")}`));

  const bad = await app.invoke("auth_import_cookie", { cookie: "nada" });
  check("cookie inválido é recusado", !!bad?.code, bad);
  for (const cmd of ["sync_login_google", "sync_now"]) {
    const r = await app.invoke(cmd);
    check(`${cmd} continua desligado`, r?.code === "contained", r);
  }
  check("nenhuma janela oculta ao abrir", (await app.pages()).filter((p) => p.type === "page").length === 1);

  await app.stop();
  const file = join(app.data, "state.json");
  const saved = JSON.parse(readFileSync(file, "utf8"));
  writeFileSync(file, JSON.stringify({ ...saved, account: { isConnected: true, name: "Pessoa Teste" } }));
  await app.start();
  check("com conta aparecem as telas dela", await app.until(`[...document.querySelectorAll(".nav-item")].some((b) => b.title === "Explorar")`));
  await app.click(".user-profile-avatar-btn");
  check("conta mostra o nome", await app.until(`document.querySelector(".am-name")?.textContent === "Pessoa Teste"`));
  await app.js(`[...document.querySelectorAll(".am-foot .am-link")].at(-1).click()`);
  check("sair volta ao modo sem conta", await app.until(`${has(".header-login-btn")} && ![...document.querySelectorAll(".nav-item")].some((b) => b.title === "Explorar")`));
  await sleep(1500);
  const after = await state();
  check("sair apaga a sessão", !existsSync(vault) && !after.account);
  check("histórico local fica, o da conta sai", JSON.stringify(after.history?.map((h) => h.id)) === JSON.stringify([LOCAL]), after.history);
  check("curtida local fica, a da conta sai", JSON.stringify(after.liked) === JSON.stringify([LOCAL]), after.liked);

  await app.stop();
  const kept = { history: [song(VIDEO), song(LOCAL)], liked: [VIDEO, LOCAL] };
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), ...kept, account: { isConnected: true, name: "Pessoa Teste" } }));
  await app.start();
  check("sessão perdida volta ao modo sem conta", await app.until(has(".header-login-btn")));
  await sleep(3000);
  const lost = await state();
  check("sessão perdida não apaga histórico nem curtidas", lost.history?.length === 2 && lost.liked?.length === 2, lost);

  await app.nav("Ajustes");
  await app.click("#btn-stored");
  await app.until(has("#stored-view"));
  const erase = async (sel) => {
    await app.click(sel);
    check(`${sel} pede confirmação`, await app.until(has("#contained-warning")));
    await app.click("#btn-confirm-erase");
    return app.until(`!${has(sel)} && !${has("#contained-warning")}`);
  };
  const locker = spawn("powershell", ["-NoProfile", "-Command", `$f=[IO.File]::Open('${audio}','Open','Read','None'); 'ok'; Start-Sleep 60; $f.Close()`]);
  await new Promise((r) => locker.stdout.once("data", r));
  await app.click("#btn-erase-downloads");
  await app.click("#btn-confirm-erase");
  check("faixa em uso: avisa que nem tudo foi apagado", await app.until(`${has(".app-toast-error")}`));
  check("faixa em uso: continua no disco", existsSync(audio));
  const released = new Promise((r) => locker.once("exit", r));
  locker.kill();
  await released;
  check("apagar faixas funciona", (await erase("#btn-erase-downloads")) && !existsSync(audio));
  check("apagar histórico e curtidas funciona", (await erase("#btn-erase-library")) && !(await state())?.history?.length);
  check("sem erro no console", app.errors.length === 0, app.errors);
} catch (e) {
  check("execução", false, e.stack);
} finally {
  await app.finish();
}
