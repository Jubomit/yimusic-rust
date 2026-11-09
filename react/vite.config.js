import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'
import electron from 'electron'
import { spawn } from 'child_process'
import path from 'path'
import { fileURLToPath } from 'url'
import { createRequire } from 'module'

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

        // ELECTRON_RUN_AS_NODE (herdado de VS Code/Claude Code) faz o Electron rodar como Node puro e quebra o `require("electron")`
        const env = { ...process.env, VITE_DEV_SERVER_URL: devUrl }
        delete env.ELECTRON_RUN_AS_NODE

        electronProcess = spawn(electron, [mainScript, '--dev'], {
          stdio: 'inherit',
          env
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
          } catch {}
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
// Fonte única em electron/csp.cjs (o main aplica a mesma política também por cabeçalho).
const { PROD_CSP } = createRequire(import.meta.url)('./electron/csp.cjs')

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
  plugins: [react(), electronPlugin(), cspPlugin()],
  build: {
    rollupOptions: {
      output: {
        // Vendor estável em chunks próprios: mudam raramente, então o cache
        // do navegador sobrevive a atualizações do código do app.
        manualChunks(id) {
          if (id.includes('/node_modules/lucide-react/')) return 'lucide'
          if (id.includes('/node_modules/react/') || id.includes('/node_modules/react-dom/') || id.includes('/node_modules/scheduler/')) return 'react'
        }
      }
    }
  }
})

