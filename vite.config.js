import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'
import electron from 'electron'
import { spawn } from 'child_process'
import path from 'path'
import { fileURLToPath } from 'url'

const __dirname = path.dirname(fileURLToPath(import.meta.url))

function electronPlugin() {
  let electronProcess = null
  let started = false

  return {
    name: 'electron-auto-opener',
    apply: 'serve',
    configureServer(server) {
      if (process.env.NO_ELECTRON) return

      const launchElectron = () => {
        if (started) return
        started = true

        const address = server.httpServer?.address()
        const port = typeof address === 'object' && address ? address.port : 5173
        const devUrl = `http://localhost:${port}`

        const mainScript = path.resolve(__dirname, 'electron/main.cjs')

        electronProcess = spawn(electron, [mainScript, '--dev'], {
          stdio: 'inherit',
          env: {
            ...process.env,
            VITE_DEV_SERVER_URL: devUrl
          }
        })

        electronProcess.on('close', () => {
          electronProcess = null
          server.close()
          process.exit(0)
        })

        electronProcess.on('error', (err) => {
          console.error('[Electron] Falha ao iniciar aplicativo:', err)
        })
      }

      if (server.httpServer) {
        if (server.httpServer.listening) {
          launchElectron()
        } else {
          server.httpServer.once('listening', launchElectron)
        }
      }

      const cleanup = () => {
        if (electronProcess) {
          try {
            electronProcess.kill()
          } catch (_) {}
          electronProcess = null
        }
      }

      process.on('SIGINT', () => {
        cleanup()
        process.exit(0)
      })
      process.on('SIGTERM', () => {
        cleanup()
        process.exit(0)
      })
      process.on('exit', cleanup)
    }
  }
}

// Content-Security-Policy do build de produção. Só no build: o dev server do Vite
// injeta scripts inline (React Refresh) que uma CSP estrita bloquearia.
// - script-src 'self': nenhum script inline/remoto (XSS não alcança window.electronAPI)
// - media/connect só para o proxy local de streaming (127.0.0.1)
const PROD_CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self' 'unsafe-inline' https://fonts.googleapis.com",
  "font-src 'self' data: https://fonts.gstatic.com",
  "img-src 'self' data: blob: https:",
  "media-src 'self' blob: http://127.0.0.1:*",
  "connect-src 'self' http://127.0.0.1:*",
  "object-src 'none'",
  "frame-src 'none'",
  "base-uri 'none'",
  "form-action 'none'"
].join('; ')

function cspPlugin() {
  return {
    name: 'yimusic-csp',
    apply: 'build',
    transformIndexHtml() {
      return [{ tag: 'meta', attrs: { 'http-equiv': 'Content-Security-Policy', content: PROD_CSP }, injectTo: 'head-prepend' }]
    }
  }
}

// https://vite.dev/config/
export default defineConfig({
  base: './',
  server: {
    open: false
  },
  plugins: [react(), electronPlugin(), cspPlugin()]
})

