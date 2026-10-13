// Gera release/SHA512SUMS.txt com o SHA-512 do instalador e do latest.yml (para conferência manual).
// O electron-updater já valida o sha512 publicado no latest.yml antes de instalar uma atualização.
import crypto from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const dir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'release')
if (!fs.existsSync(dir)) {
  console.error('Pasta release/ não existe. Rode `npm run dist` primeiro.')
  process.exit(1)
}

const files = fs.readdirSync(dir).filter((f) => /\.(exe|blockmap|yml|json)$/i.test(f) && f !== 'SHA512SUMS.txt')
const lines = files.map((f) => {
  const hash = crypto.createHash('sha512').update(fs.readFileSync(path.join(dir, f))).digest('hex')
  return `${hash}  ${f}`
})
fs.writeFileSync(path.join(dir, 'SHA512SUMS.txt'), lines.join('\n') + '\n')
console.log(`SHA512SUMS.txt gerado (${lines.length} arquivos).`)
