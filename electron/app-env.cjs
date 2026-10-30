// Modo de execução, origens confiáveis e abertura de links externos (compartilhado pelos módulos do main)
const { app, shell, session } = require("electron");
const path = require("path");
const { pathToFileURL } = require("url");
const { isExternalOpenAllowed } = require("./security-utils.cjs");

// Dev só com a flag explícita --dev E app não empacotado (variável de ambiente sozinha não ativa dev)
const IS_DEV = process.argv.includes("--dev") && !app.isPackaged;
// Dev usa outro perfil (%APPDATA%\yimusic-dev): não mexe no cofre, PIN nem prefs do app instalado
if (IS_DEV) app.setPath("userData", path.join(app.getPath("appData"), "yimusic-dev"));
// Testes E2E (só fora do app instalado): perfil descartável, nunca o do usuário
const IS_TEST_PROFILE = !IS_DEV && !app.isPackaged && !!process.env.YIMUSIC_TEST_USER_DATA;
if (IS_TEST_PROFILE) app.setPath("userData", process.env.YIMUSIC_TEST_USER_DATA);
const DEV_URL = process.env.VITE_DEV_SERVER_URL || "http://localhost:5173";

// User-Agent padrão do Google Chrome para a janela principal do app. A versão é a do Chromium embutido:
// fixa (era 133) ela divergia do Sec-CH-UA real que o Chromium manda, sinal de bot para o Google
const CHROME_MAJOR = String(process.versions.chrome || "").split(".")[0] || "133";
const CHROME_USER_AGENT = `Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${CHROME_MAJOR}.0.0.0 Safari/537.36`;

// Pedidos HTTP do processo main pela pilha de rede do Chromium (session.fetch): segue o proxy do sistema,
// que o fetch do Node ignora (em rede com proxy nada carregava). Partições só em memória e sem cookies
// próprios: o cookie da conta vai no cabeçalho de cada pedido. ytm_api: Innertube; ytm_net: LRCLIB e revogação.
const NET_PARTITIONS = ["ytm_api", "ytm_net"];
const partitionFetch = (partition) => (input, init) => session.fromPartition(partition).fetch(input, init);
const apiFetch = partitionFetch("ytm_api");
const netFetch = partitionFetch("ytm_net");

// Purga: o cache HTTP dessas partições pode guardar respostas com dados da conta
async function wipeNetPartitions() {
  let ok = true;
  for (const p of NET_PARTITIONS) {
    try {
      const ses = session.fromPartition(p);
      await ses.clearStorageData();
      await ses.clearCache();
      await ses.clearAuthCache();
    } catch (err) {
      ok = false;
      console.warn(`[Rede] Falha ao limpar a partição ${p}:`, err?.message);
    }
  }
  return ok;
}

// Só o build do app (dist/) é "página do app": file:// fora dele nunca recebe a electronAPI
const DIST_URL_PREFIX = pathToFileURL(path.join(__dirname, "../dist")).href.toLowerCase();
function isAppFileUrl(url) {
  return typeof url === "string" && url.toLowerCase().startsWith(`${DIST_URL_PREFIX}/`);
}

// Origem do Vite: só é confiável em modo dev. Em produção, localhost:5173 nunca recebe a electronAPI.
function isDevOrigin(url) {
  if (!IS_DEV) return false;
  try {
    return new URL(url).origin === new URL(DEV_URL).origin;
  } catch {
    return false;
  }
}

// Só abre no navegador do sistema links https de hostnames exatos do Google/YouTube (ver security-utils)
function openExternalSafe(url) {
  if (!isExternalOpenAllowed(url)) return false;
  shell.openExternal(new URL(url).href).catch(() => {});
  return true;
}

module.exports = {
  IS_DEV,
  IS_TEST_PROFILE,
  DEV_URL,
  CHROME_USER_AGENT,
  isAppFileUrl,
  isDevOrigin,
  openExternalSafe,
  apiFetch,
  netFetch,
  wipeNetPartitions
};
