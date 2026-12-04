// Deixa os E2E em silêncio: mute por sessão de áudio do WebView2 dos processos
// que usam a pasta de dados da suíte (o mixer do usuário e as preferências de
// volume do app não são tocados; o mute morre com o processo).
//
// Ligado por padrão. `YIMUSIC_E2E_MUTE=0` desliga.
//
// NÃO use em m4-play, m4-eq e m6-downloads: eles medem espectro/energia do Web
// Audio e uma sessão muda zera a medição.
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";

const SCRIPT = fileURLToPath(new URL("./mute-audio.ps1", import.meta.url));

export function silence(dataDir) {
  if (process.env.YIMUSIC_E2E_MUTE === "0" || !dataDir) return () => {};
  const child = spawn(
    "powershell",
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", SCRIPT, "-DataDir", dataDir],
    { stdio: "ignore", windowsHide: true }
  );
  // Sem PowerShell ou script, o E2E segue com som: silêncio é conforto, não teste.
  child.on("error", () => {});
  child.unref();
  const stop = () => {
    try {
      child.kill();
    } catch {}
  };
  process.once("exit", stop);
  return stop;
}
