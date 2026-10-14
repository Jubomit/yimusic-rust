# 🎧 YiMusic — YouTube Music Desktop Pro

<div align="center">

![Versão](https://img.shields.io/badge/Versão-1.0.0-red?style=for-the-badge)
![React 19](https://img.shields.io/badge/React-19-61DAFB?style=for-the-badge&logo=react&logoColor=black)
![Vite 8](https://img.shields.io/badge/Vite-8-646CFF?style=for-the-badge&logo=vite&logoColor=white)
![Electron](https://img.shields.io/badge/Electron-44-47848F?style=for-the-badge&logo=electron&logoColor=white)
![Plataforma](https://img.shields.io/badge/Plataforma-Windows-0078D4?style=for-the-badge)

**Player desktop para YouTube Music com visual moderno, equalizador DSP de 5 bandas, letras sincronizadas, visualizador, mini player, bloqueio por PIN e login Google seguro.**

[Recursos](#-recursos) • [Como executar](#-como-executar) • [Login e segurança](#-login-e-sessão) • [Atalhos](#️-atalhos-de-teclado) • [Estrutura](#-estrutura-do-projeto) • [Scripts](#-scripts) • [Documentação](#-documentação)

</div>

---

## 🌟 Visão geral

O YiMusic (`productName`; pacote `yimusic`, autor Junior) usa **dados reais do YouTube Music** (busca, início, biblioteca, curtidas, playlists, álbuns, letras) obtidos via `youtubei.js` no processo principal do Electron. A **reprodução** acontece no player real do YouTube Music, numa janela oculta, o que dispensa o PO Token e permite equalizar o áudio com a Web Audio API. A interface (React 19) nunca vê cookies nem tokens.

---

## ✨ Recursos

### Visual
- Glassmorphism estilo Windows 11, temas **escuro, claro e automático**, luz ambiente que acompanha as cores da capa.
- Barra de título própria com busca, mini player, equalizador, aviso de atualização e controles de janela.
- Sidebar recolhível (72 px), layout responsivo (≤ 900 px e ≤ 640 px), skeletons de carregamento, toasts, transições de aba.
- Acessibilidade: foco visível, `prefers-reduced-motion`, modais com trap de foco e Esc, contraste AA.

### Reprodução e áudio
- Play/pause, anterior/próxima, seek, volume, mudo, repeat (`off | all | one`), shuffle, fila (`QueueDrawer`).
- **Equalizador de 5 bandas** (60 Hz, 250 Hz, 1 kHz, 4 kHz, 14 kHz; ±12 dB) com 6 presets: Plano, Bass Boost, Eletrônica/EDM, Realce Vocal, Rock, Acústico.
- **Visualizador de espectro** (32 barras, ~30 fps) e **tela "Tocando agora"** em tela cheia.
- **Letras sincronizadas** (LRCLIB, com fallback de texto do YouTube Music); clique na linha para pular.
- **Mini player** flutuante.
- **Retomada de sessão:** volume, mudo, repeat, shuffle e EQ persistem; fila, faixa e posição voltam pausadas (≤ 100 faixas).
- Curtir sincroniza com a conta (sessão por cookie); o histórico da conta é registrado pelo próprio YouTube.

### Navegação
- **Início** (recomendações reais + humores), **Explorar** (paradas, lançamentos e 8 gêneros), **Biblioteca**, **Músicas Curtidas**, **Busca** (debounce de 400 ms), **Detalhe de playlist/álbum**, **Configurações** (tema, Discord RPC [só preferência], bloqueio/privacidade, atualizações, sobre).
- **Downloads offline:** ainda não implementado (tela "em breve").

### Segurança e privacidade
- Sessão em cofre `vault.enc` (DPAPI), PIN com scrypt, auto-bloqueio (ociosidade, tela bloqueada, suspensão), purga de pânico, CSP, fuses, IPC validado, logs com redação. Sem telemetria.

### Atualização automática
- App instalado checa 10 s após abrir e a cada 4 h (GitHub Releases), baixa em segundo plano e instala ao fechar.

---

## 🔐 Login e sessão

| Fluxo | Dá acesso a |
|---|---|
| **"Entrar com o Google"** — janela segura isolada (principal) | tudo: biblioteca, curtidas, home pessoal |
| **Código no google.com/device** (link secundário) | busca e reprodução; **sem** biblioteca/curtidas |
| Cookie manual (só web/dev, "Opções avançadas") | igual ao principal |

```mermaid
sequenceDiagram
    actor U as Usuário
    participant R as React
    participant M as Main (Electron)
    participant W as Janela isolada (ytm_auth_secure)
    participant G as Google
    U->>R: Entrar com o Google
    R->>M: auth:google-sandbox-login
    M->>W: abre janela (sem preload, hosts Google/YouTube)
    U->>G: e-mail, senha, 2FA (direto no Google)
    G-->>W: redireciona a music.youtube.com
    M->>M: lê cookies, fecha a janela, sela no vault.enc (DPAPI)
    M->>M: valida via Innertube → perfil público
    M-->>R: só nome, avatar, contadores
```

> **Privacidade:** o app nunca vê sua senha. Cookies ficam só no processo principal, cifrados com DPAPI em `%APPDATA%\YiMusic\vault.enc`. **Aviso:** a janela de login usa User-Agent Firefox para evitar o bloqueio "navegador não seguro" do Google, o que contraria os termos do Google (ver [SECURITY.md](./SECURITY.md)). Detalhes: [docs/AUTH_AND_SECURITY.md](./docs/AUTH_AND_SECURITY.md).

---

## ⌨️ Atalhos de teclado

| Atalho | Ação |
| :--- | :--- |
| <kbd>Espaço</kbd> | Play / pause |
| <kbd>Ctrl</kbd> + <kbd>→</kbd> / <kbd>←</kbd> | Próxima / anterior |
| <kbd>M</kbd> | Mudo |
| <kbd>L</kbd> | Letras |
| <kbd>Esc</kbd> | Fecha modal / "Tocando agora" |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd> | Dev Error Log (só dev) |

Ignorados em campos de texto, sem login e com o app bloqueado.

---

## 🚀 Como executar

**Pré-requisitos:** Windows 10/11, Node.js atual (Vite 8 e Electron 44 exigem Node recente; use a versão LTS) e npm.

```bash
npm install
npm run dev          # Vite (5173) + abre o Electron automaticamente
```

| Modo | Comando |
|---|---|
| Dev unificado | `npm run dev` |
| Dois terminais | `npm run dev` + `npm run electron:dev` |
| Só navegador (sem Electron; sem login/reprodução) | `$env:NO_ELECTRON="1"; npm run dev` (PowerShell) |
| Produção local | `npm run build` e `npm run start:desktop` |
| Atalho de 1 clique | `Abrir YiMusic.bat` ou `Abrir YouTube Music.bat` (rodam `node_modules\electron\dist\electron.exe electron\main.cjs`) |
| Ver a janela do player (debug) | `YIMUSIC_SHOW_PLAYER=1` com o app em dev |

---

## 📁 Estrutura do projeto

```
Youtube-Music APP/
├─ electron/                  # Processo principal (CommonJS)
│  ├─ main.cjs                # Boot, janela principal, endurecimento da sessão, CSP
│  ├─ app-env.cjs             # Modo dev, origens confiáveis, UA, abertura de links externos
│  ├─ auth.cjs                # Perfil público, login (janela segura / código), revogação, purga
│  ├─ ipc-guard.cjs           # secureHandle: remetente confiável, bloqueio, limite de taxa
│  ├─ ipc-handlers.cjs        # Canais auth/ytm/player/security/janela
│  ├─ logging.cjs             # Dev Error Log (arquivo com redação, rotação)
│  ├─ preload.cjs             # contextBridge → window.electronAPI (congelado)
│  ├─ ytmusic.cjs             # Cliente Innertube: busca, home, biblioteca, playlists, letras, curtir
│  ├─ player.cjs              # Janela OCULTA de reprodução (partição ytm_player)
│  ├─ player-preload.cjs      # <video>, EQ/volume (Web Audio), espectro, fim de faixa
│  ├─ vault.cjs               # Cofre criptografado (safeStorage/DPAPI)
│  ├─ lock.cjs                # PIN (scrypt), auto-lock, preferências (security.enc)
│  ├─ security-utils.cjs      # Validação, redação, rate limiter, hosts, cookies (puro)
│  ├─ csp.cjs                 # Fonte única da CSP
│  └─ updater.cjs             # Auto-update (electron-updater)
├─ scripts/                   # security-check.mjs, release-hashes.mjs
├─ tests/                     # security-utils / lyrics-utils (node --test, 23 testes)
├─ src/
│  ├─ main.jsx, App.jsx, index.css
│  ├─ context/                # AudioPlayer (+ player/: hooks e stores), PlaylistPicker, Security, Theme, Toast, Update, DevError
│  ├─ utils/                  # account, time, shuffle, updateLabel
│  ├─ components/             # TitleBar, Sidebar, Header, PlayerBar, MiniPlayer, NowPlaying, QueueDrawer,
│  │                          # LyricsModal, EqualizerModal, VisualizerOverlay, AccountModal, GoogleLoginScreen,
│  │                          # CookieImportForm, LockScreen, SecurityPanel, Avatar, ThemeToggle, ToastHost
│  │  ├─ MainViews/           # Home, Explore, Library, Liked, Search, Downloads, PlaylistDetail, Settings, shared
│  │  └─ DevErrorLog/         # Toast, FloatingBadge, Modal, ErrorBoundary, devErrorLog.css
│  ├─ services/               # ytm.js, player.js, devLogger.js
│  ├─ hooks/                  # useYtm.js (cache 5 min), useModalA11y.js
│  ├─ data/mockData.js        # só MOOD_CATEGORIES e EQUALIZER_PRESETS
│  ├─ styles/                 # tokens, temas, layout, componentes, responsivo, a11y (24 arquivos)
│  └─ assets/
├─ public/ (favicon.svg, icons.svg)   build/icon.png   .github/dependabot.yml
├─ docs/                      # documentação detalhada
├─ CLAUDE.md  SECURITY.md  implementation.md  README.md
├─ Abrir YiMusic.bat  Abrir YouTube Music.bat
├─ index.html  vite.config.js  package.json  .npmrc  .oxlintrc.json
└─ dist/ (build)  release/ (instaladores)  logs/ (dev)   — gerados, não editar
```

---

## 📜 Scripts

| Comando | Descrição |
| :--- | :--- |
| `npm run dev` | Vite + Electron com HMR |
| `npm run build` | Build do React em `dist/` |
| `npm run preview` | Servidor local de `dist/` |
| `npm run lint` | `oxlint` |
| `npm run electron:dev` | Electron `--dev` (precisa do Vite) |
| `npm run start:desktop` | Electron em modo produção (`dist/`) |
| `npm run dist` | Build + instalador NSIS em `release/` (sem publicar) |
| `npm run release` | Build + publica em `Jubomit/YiMusic-releases` (exige `GH_TOKEN`) |
| `npm run prerelease` | `audit:prod` + `test:security` + `security:check --strict` (automático antes do release) |
| `npm run postrelease` | `sbom` + `hashes` (automático depois do release) |
| `npm run test:security` | 12 testes das funções puras de segurança |
| `npm run security:check` | Auditoria estática (`--strict` no release) |
| `npm run audit:prod` | `npm audit --omit=dev --audit-level=high` |
| `npm run sbom` / `npm run hashes` | `release/sbom.json` / `release/SHA512SUMS.txt` |

Não há testes de UI: verifique mudanças com `npm run lint`, `npm run build` e execução manual.

---

## 🎛️ Tecnologias

React 19 • Vite 8 • Electron 44 • `youtubei.js` 18 • `lucide-react` • `electron-updater` / `electron-builder` • fontes locais `@fontsource` (Plus Jakarta Sans, Outfit) • Web Audio API (na janela do player) • `oxlint` • CSS puro com tokens.

---

## 🛡️ Segurança (resumo)

`nodeIntegration:false`, `contextIsolation:true`, `sandbox:true`, `webSecurity:true`; CSP única (`electron/csp.cjs`); fuses do Electron; permissões e downloads negados; IPC com remetente confiável, bloqueio por PIN, limite de taxa e validação; cofre DPAPI; logs redigidos; instância única. Política completa: [SECURITY.md](./SECURITY.md) e [docs/SECURITY_MODEL.md](./docs/SECURITY_MODEL.md). Riscos conhecidos: UA Firefox no login, LRCLIB recebe título/artista (opt-out), instalador sem assinatura.

---

## 📚 Documentação

| Documento | Assunto |
| :--- | :--- |
| [CLAUDE.md](./CLAUDE.md) | Guia de infraestrutura e registro de funcionalidades |
| [docs/README.md](./docs/README.md) | Índice da documentação técnica |
| [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md) | Processos, módulos, Vite, camadas |
| [docs/IPC_REFERENCE.md](./docs/IPC_REFERENCE.md) | Todos os canais IPC |
| [docs/PLAYER_ENGINE.md](./docs/PLAYER_ENGINE.md) | Motor de reprodução |
| [docs/AUDIO_DSP_ENGINE.md](./docs/AUDIO_DSP_ENGINE.md) | EQ, presets, espectro |
| [docs/YTMUSIC_DATA.md](./docs/YTMUSIC_DATA.md) | Dados do YouTube Music e letras |
| [docs/AUTH_AND_SECURITY.md](./docs/AUTH_AND_SECURITY.md) | Fluxos de login e sessão |
| [docs/SECURITY_MODEL.md](./docs/SECURITY_MODEL.md) | Modelo de segurança |
| [docs/FRONTEND_REFERENCE.md](./docs/FRONTEND_REFERENCE.md) | Contextos, telas, textos |
| [docs/UI_UX_DESIGN_SYSTEM.md](./docs/UI_UX_DESIGN_SYSTEM.md) | Tokens, temas, CSS |
| [docs/DEV_ERROR_LOG.md](./docs/DEV_ERROR_LOG.md) | Dev Error Log |
| [docs/RELEASE_AND_UPDATES.md](./docs/RELEASE_AND_UPDATES.md) | Release e auto-update |
| [docs/GLOSSARY_AND_TROUBLESHOOTING.md](./docs/GLOSSARY_AND_TROUBLESHOOTING.md) | Glossário e problemas comuns |
| [implementation.md](./implementation.md) | Desenho inicial do login seguro (histórico) |

---

## ⚠️ Limitações conhecidas

Downloads offline não existem; Discord Rich Presence é só preferência; troca de faixa leva ~1–2 s (sem gapless); anúncios podem aparecer em contas sem Premium; login por código não acessa biblioteca; setas do Header e sino ainda sem função.

## 👨‍💻 Autor

Junior. Projeto pessoal; não há arquivo `LICENSE` no repositório.
