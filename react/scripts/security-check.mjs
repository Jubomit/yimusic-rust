// Verificação estática de segurança do YiMusic. Uso:
//   node scripts/security-check.mjs            → relatório (falhas = exit 1; avisos não bloqueiam)
//   node scripts/security-check.mjs --strict   → rodar antes de gerar o instalador: Electron defasado e varredura git indisponível também bloqueiam
import fs from 'node:fs'
import path from 'node:path'
import { createRequire } from 'node:module'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const require = createRequire(import.meta.url)
const strict = process.argv.includes('--strict')
const read = (p) => fs.readFileSync(path.join(root, p), 'utf8')

const fails = []
const warns = []
const oks = []
const fail = (m) => fails.push(m)
const warn = (m) => warns.push(m)
const ok = (m) => oks.push(m)

// ---------- 1. webPreferences e flags perigosas ----------
const electronFiles = fs.readdirSync(path.join(root, 'electron')).filter((f) => f.endsWith('.cjs'))
const FORBIDDEN = [
  [/nodeIntegration\s*:\s*true/, 'nodeIntegration: true'],
  [/contextIsolation\s*:\s*false/, 'contextIsolation: false'],
  [/sandbox\s*:\s*false/, 'sandbox: false'],
  [/webSecurity\s*:\s*false/, 'webSecurity: false'],
  [/allowRunningInsecureContent\s*:\s*true/, 'allowRunningInsecureContent: true'],
  [/webviewTag\s*:\s*true/, 'webviewTag: true'],
  [/enableRemoteModule/, 'enableRemoteModule'],
  [/ELECTRON_RUN_AS_NODE/, 'ELECTRON_RUN_AS_NODE'],
  // Uso da flag (--x ou appendSwitch); o nome solto aparece na lista de flags recusadas do main.cjs
  [
    /--(?:no-sandbox|disable-web-security|ignore-certificate-errors)|appendSwitch\(\s*["'](?:no-sandbox|disable-web-security|ignore-certificate-errors)/,
    'flag de linha de comando insegura'
  ]
]
let prefBlocks = 0
for (const file of electronFiles) {
  const src = read(`electron/${file}`)
  for (const [re, label] of FORBIDDEN) if (re.test(src)) fail(`electron/${file}: ${label}`)
  for (const m of src.matchAll(/webPreferences\s*:\s*\{([^}]*)\}/g)) {
    prefBlocks++
    const body = m[1]
    for (const need of [/nodeIntegration\s*:\s*false/, /contextIsolation\s*:\s*true/, /sandbox\s*:\s*true/]) {
      if (!need.test(body)) fail(`electron/${file}: webPreferences sem ${need.source}`)
    }
  }
}
if (prefBlocks === 0) fail('nenhum webPreferences encontrado (verificação quebrada?)')
else ok(`${prefBlocks} blocos webPreferences com nodeIntegration=false, contextIsolation=true, sandbox=true`)

// ---------- 2. Fuses ----------
const pkg = JSON.parse(read('package.json'))
const fuses = pkg.build?.electronFuses || {}
const wantFuses = {
  runAsNode: false,
  enableNodeOptionsEnvironmentVariable: false,
  enableNodeCliInspectArguments: false,
  enableEmbeddedAsarIntegrityValidation: true,
  onlyLoadAppFromAsar: true,
  enableCookieEncryption: true
}
for (const [k, v] of Object.entries(wantFuses)) {
  if (fuses[k] !== v) fail(`package.json build.electronFuses.${k} deve ser ${v}`)
}
if (pkg.build?.asar === false) fail('build.asar não pode ser false (fuses dependem do asar)')
if (!fails.some((f) => f.includes('electronFuses'))) ok('fuses do Electron configurados')

// ---------- 3. CSP ----------
const { PROD_CSP, PROD_CSP_HEADER } = require(path.join(root, 'electron/csp.cjs'))
for (const d of ["default-src 'self'", "script-src 'self'", "object-src 'none'", "base-uri 'none'", "form-action 'none'", "frame-src 'none'"]) {
  if (!PROD_CSP.includes(d)) fail(`CSP sem ${d}`)
}
if (/script-src[^;]*'unsafe-(inline|eval)'/.test(PROD_CSP)) fail("CSP: script-src com 'unsafe-*'")
if (!PROD_CSP_HEADER.includes("frame-ancestors 'none'")) fail("CSP de cabeçalho sem frame-ancestors 'none'")
ok('CSP de produção verificada')

// ---------- 4. .gitignore ----------
const gitignore = read('.gitignore').split(/\r?\n/).map((l) => l.trim())
for (const need of ['logs', '.env', '.env.*', '*.pfx', '*.p12', '*.pem', '*.key', 'vault.enc', 'release']) {
  if (!gitignore.includes(need)) fail(`.gitignore sem "${need}"`)
}

// ---------- 5. Arquivos rastreados e segredos ----------
const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024, stdio: ['ignore', 'pipe', 'ignore'] })
const SECRET_PATTERNS = [
  [/AIza[0-9A-Za-z_-]{35}/, 'chave de API Google'],
  [/ghp_[A-Za-z0-9]{36}/, 'token GitHub clássico'],
  [/github_pat_[A-Za-z0-9_]{50,}/, 'token GitHub fine-grained'],
  [/ya29\.[\w-]{30,}/, 'access token Google'],
  [/\b1\/\/[\w-]{40,}/, 'refresh token Google'],
  [/-----BEGIN (?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----/, 'chave privada'],
  [/\bSAPISID=(?!demo)[\w/-]{20,}/, 'cookie SAPISID'], // "demo_..." = valor de exemplo do modo web
  [/\bAKIA[0-9A-Z]{16}\b/, 'chave AWS'],
  [/\bxox[baprs]-[\w-]{10,}/, 'token Slack']
]
const SELF = new Set(['scripts/security-check.mjs', 'tests/security-utils.test.cjs'])
try {
  const tracked = git('ls-files').split('\n').filter(Boolean)
  const BAD_NAME = /(^|\/)(\.env(\..*)?|vault\.enc|security\.enc|.*\.(pfx|p12|pem|key)|dev-errors\.log.*)$/i
  for (const f of tracked) if (BAD_NAME.test(f)) fail(`arquivo sensível versionado: ${f}`)
  for (const f of tracked) {
    if (SELF.has(f) || !/\.(c?js|mjs|jsx|json|md|html|css|bat|ya?ml|toml|txt)$/i.test(f) || f === 'package-lock.json') continue
    let text
    try { text = fs.readFileSync(path.join(root, f), 'utf8') } catch { continue }
    for (const [re, label] of SECRET_PATTERNS) if (re.test(text)) fail(`possível ${label} em ${f}`)
  }
  // Histórico completo (substitui o gitleaks quando ele não está instalado).
  // rust/ e crates/ ficam de fora: são o protótipo Rust antigo (branch remota rust) que embute a chave
  // PÚBLICA do web client do YouTube Music (AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30) — falso positivo
  // conhecido, fora do instalador (ver CLAUDE.md seção 11, registro de 2026-11-07).
  const history = git('log', '--all', '-p', '--no-color', '--', '.', ':(exclude)package-lock.json', ':(exclude)scripts/security-check.mjs', ':(exclude)tests', ':(exclude)rust', ':(exclude)crates')
  for (const [re, label] of SECRET_PATTERNS) if (re.test(history)) fail(`possível ${label} no histórico do git (reescreva o histórico e REVOGUE o segredo)`)
  ok(`${tracked.length} arquivos rastreados e histórico do git varridos`)
} catch (err) {
  // Sem a varredura do histórico não dá para afirmar que não há segredo: no pré-release (--strict) é falha
  ;(strict ? fail : warn)(`varredura git indisponível: ${err.message.split('\n')[0]}`)
}

// ---------- 5b. Canais IPC e abertura externa só nos módulos conhecidos ----------
// Um ipcMain novo fora destes arquivos escaparia do secureHandle (remetente, bloqueio, taxa, validação)
const IPC_ALLOWED = new Set(['ipc-guard.cjs', 'ipc-handlers.cjs', 'desktop.cjs', 'player.cjs', 'logging.cjs', 'app-env.cjs'])
const OPEN_EXTERNAL_ALLOWED = new Set(['app-env.cjs'])
// fetch do Node ignora o proxy do Windows: pedidos de rede do main usam apiFetch/netFetch (app-env.cjs) ou net.fetch
for (const f of fs.readdirSync(path.join(root, 'electron')).filter((x) => x.endsWith('.cjs'))) {
  const code = read(`electron/${f}`).split(/\r?\n/).filter((l) => !/^\s*(\/\/|\*|\/\*)/.test(l)).join('\n')
  if (/ipcMain\.(?:handle|on|once)\s*\(/.test(code) && !IPC_ALLOWED.has(f)) fail(`electron/${f} registra canal IPC fora dos módulos conhecidos (use secureHandle em ipc-handlers.cjs)`)
  if (/shell\.openExternal\s*\(/.test(code) && !OPEN_EXTERNAL_ALLOWED.has(f)) fail(`electron/${f} chama shell.openExternal direto (use openExternalSafe de app-env.cjs)`)
  if (/(?<![\w.])fetch\s*\(/.test(code)) fail(`electron/${f} usa o fetch do Node (ignora o proxy do sistema; use apiFetch/netFetch de app-env.cjs)`)
}
ok('canais IPC, abertura externa e fetch restritos aos módulos conhecidos')

// ---------- 6. Electron atualizado ----------
try {
  const current = pkg.devDependencies?.electron?.replace(/^[^\d]*/, '') || ''
  const latest = execFileSync('npm', ['view', 'electron', 'version'], { cwd: root, encoding: 'utf8', timeout: 15000, shell: process.platform === 'win32', stdio: ['ignore', 'pipe', 'ignore'] }).trim()
  const behind = Number(latest.split('.')[0]) - Number(current.split('.')[0])
  if (behind > 2) (strict ? fail : warn)(`Electron ${current} está ${behind} majors atrás (último: ${latest}). Política: no máximo 2 majors de atraso.`)
  else ok(`Electron ${current} (último: ${latest}, ${behind} major(s) de atraso)`)
} catch {
  warn('não foi possível consultar a versão mais recente do Electron (offline?)')
}

// ---------- 7. Assinatura de código ----------
if (!process.env.CSC_LINK && !process.env.WIN_CSC_LINK) warn('sem certificado de assinatura (CSC_LINK): o instalador sairá sem assinatura — veja SECURITY.md')

// ---------- Relatório ----------
for (const m of oks) console.log(`  ok    ${m}`)
for (const m of warns) console.log(`  AVISO ${m}`)
for (const m of fails) console.log(`  FALHA ${m}`)
console.log(`\n${fails.length ? 'REPROVADO' : 'APROVADO'}: ${fails.length} falha(s), ${warns.length} aviso(s).`)
process.exit(fails.length ? 1 : 0)
