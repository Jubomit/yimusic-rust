<div align="center">

<img src="react/build/icon.png" alt="Logotipo do YiMusic" width="112" height="112">

# YiMusic

**Player desktop para YouTube Music, com foco em áudio, privacidade e segurança.**

Equalizador DSP, letras sincronizadas, downloads offline, mini player e sessão protegida por criptografia do sistema.

[![Versão](https://img.shields.io/badge/vers%C3%A3o-1.2.0-e11d48?style=flat-square)](react/package.json)
[![Plataforma](https://img.shields.io/badge/plataforma-Windows%2010%2F11-0078D4?style=flat-square)](#requisitos)
[![Electron](https://img.shields.io/badge/Electron-44-47848F?style=flat-square&logo=electron&logoColor=white)](https://www.electronjs.org/)
[![React](https://img.shields.io/badge/React-19-61DAFB?style=flat-square&logo=react&logoColor=black)](https://react.dev/)
[![Vite](https://img.shields.io/badge/Vite-8-646CFF?style=flat-square&logo=vite&logoColor=white)](https://vite.dev/)
[![Dependabot](https://img.shields.io/badge/Dependabot-ativo-025E8C?style=flat-square&logo=dependabot&logoColor=white)](.github/dependabot.yml)

[Recursos](#recursos) ·
[Início rápido](#início-rápido) ·
[Arquitetura](#arquitetura) ·
[Segurança](#segurança) ·
[Testes](#testes-e-qualidade) ·
[Documentação](#documentação)

</div>

---

## Sobre

O YiMusic é um aplicativo desktop para Windows que entrega o catálogo do YouTube Music em uma interface moderna, com controle fino sobre o áudio e uma postura de segurança rigorosa.

- **Dados reais da conta:** busca, início, biblioteca, curtidas, playlists, álbuns e artistas, obtidos via [`youtubei.js`](https://github.com/LuanRT/YouTube.js) no processo principal do Electron.
- **Reprodução fiel:** o áudio toca no player oficial do YouTube Music, em uma janela oculta. Isso dispensa o PO Token e permite processar o som com a Web Audio API (equalizador, normalização, espectro).
- **Renderer sem segredos:** a interface React nunca recebe cookies, tokens ou chaves. Só o perfil público da conta.
- **Sem telemetria:** nenhum analytics e nenhum auto-update remoto.

> **Aviso:** projeto independente, sem vínculo com Google ou YouTube. "YouTube" e "YouTube Music" são marcas de seus respectivos proprietários. O uso está sujeito aos Termos de Serviço do Google/YouTube e é de responsabilidade do usuário.

## Recursos

### Reprodução e áudio

| Recurso | Detalhe |
|---|---|
| **Equalizador DSP** | 5 bandas (60 Hz, 250 Hz, 1 kHz, 4 kHz, 14 kHz) + pré-amplificador de ±12 dB, 6 presets e presets personalizados |
| **Normalização de volume** | Alvo de −14 LKFS, aplicada só como atenuação (sem risco de clipping) |
| **Compressor e velocidade** | Compressor de áudio opcional e velocidade de 0,5× a 2× |
| **Troca de faixa rápida** | Pré-aquecimento da próxima faixa nos últimos ~22 s |
| **Fila completa** | Reordenação por arrastar, desfazer, rádio automático e salvar a fila como playlist |
| **Visualizador** | Espectro de 32 barras (~30 fps) e tela cheia "Tocando agora" |
| **Letras sincronizadas** | LRCLIB com fallback do YouTube Music, ajuste de tempo por faixa e exportação `.lrc`/`.txt` |
| **Mini player** | Janela flutuante compacta, sempre no topo |
| **Timer de sono** | Por tempo ou ao fim da faixa |

### Biblioteca e conteúdo

- **Downloads offline:** áudio, capa e letras salvos em disco, com reprodução sem internet mantendo EQ, normalização e espectro. Cota de espaço com remoção LRU e novas tentativas automáticas.
- **Gestão de playlists:** criar, renomear, editar descrição, excluir, adicionar com detecção de duplicata (inclusive de outra versão da mesma música), substituir na mesma posição e remover repetidas.
- **Busca:** músicas, vídeos, álbuns, playlists e artistas; abertura direta de links do YouTube.
- **Histórico local** com estatísticas, perfis de artista e importação/exportação de playlists em M3U/JSON.

### Integração com o Windows

Bandeja do sistema, botões de mídia na miniatura da barra de tarefas, progresso no ícone, teclas de mídia, notificação de faixa, iniciar com o Windows e fechar para a bandeja.

### Interface

Temas claro, escuro, automático, OLED e pôr do sol; luz ambiente derivada da capa; listas virtualizadas; atalhos de teclado (<kbd>?</kbd> abre a lista); foco visível, `prefers-reduced-motion`, modais com trap de foco e rótulos ARIA.

## Início rápido

### Requisitos

- Windows 10 ou 11
- [Node.js](https://nodejs.org/) LTS atual (Vite 8 e Electron 44 exigem Node recente)
- npm

### Executar em desenvolvimento

```bash
git clone https://github.com/Jubomit/YiMusic.git
cd YiMusic/react
npm ci
npm run dev
```

O comando sobe o Vite (porta 5173) e abre o Electron automaticamente com HMR. Na primeira execução, entre com sua conta Google.

Os mesmos comandos funcionam a partir da raiz do repositório (`npm run dev`, `npm run build`, `npm run lint`, ...); eles repassam para `react/`.

### Gerar o instalador

```bash
npm run dist
```

Gera o instalador NSIS em `react/release/`, sem publicar. O instalador **não é assinado** (o SmartScreen avisa). Veja [Release e atualizações](react/docs/RELEASE_AND_UPDATES.md).

### Scripts

| Comando | Descrição |
|---|---|
| `npm run dev` | Vite + Electron com HMR |
| `npm run build` | Build do React em `dist/` |
| `npm run start:desktop` | Electron em modo produção (usa `dist/`) |
| `npm run dist` | Build + instalador NSIS |
| `npm run lint` | Lint com `oxlint` |
| `npm run test:security` | Testes unitários (`node --test`) |
| `npm run test:e2e` | Testes E2E no Electron real (Playwright) |
| `npm run security:check` | Auditoria estática de segurança |
| `npm run audit:prod` | `npm audit` das dependências de produção |

Lista completa em [`react/package.json`](react/package.json).

## Arquitetura

```text
┌───────────────────────────── Electron ─────────────────────────────┐
│                                                                    │
│  Main (Node, CommonJS)          Preload             Renderer       │
│  ├─ ytmusic   (Innertube)  ──►  contextBridge  ──►  React 19       │
│  ├─ auth / vault (DPAPI)        window.electronAPI  (sem segredos) │
│  ├─ lock (PIN)                  (objeto congelado)                 │
│  ├─ ipc-guard (validação,                                          │
│  │   remetente, taxa)                                              │
│  └─ player ──► janela oculta do YouTube Music                      │
│                 └─ Web Audio: EQ → normalização → volume → espectro│
└────────────────────────────────────────────────────────────────────┘
```

| Camada | Tecnologia |
|---|---|
| Shell desktop | Electron 44 |
| Interface | React 19, Vite 8, CSS com design tokens, `lucide-react` |
| Dados | `youtubei.js` 18 (Innertube), LRCLIB (letras) |
| Áudio | Web Audio API na janela oculta do player |
| Empacotamento | `electron-builder` (NSIS), fuses do Electron, asar com verificação de integridade |
| Qualidade | `oxlint`, `node --test`, `playwright-core` |

```text
.
├─ react/
│  ├─ electron/     # processo principal, preload e motores (player, downloads, vault, lock)
│  ├─ src/          # interface React (componentes, contextos, hooks, estilos)
│  ├─ tests/        # testes unitários e E2E
│  ├─ scripts/      # auditoria de segurança, hashes de release
│  └─ docs/         # documentação técnica detalhada
├─ .github/         # Dependabot
├─ SECURITY.md      # política de segurança
└─ package.json     # atalhos que repassam comandos para react/
```

Detalhes em [Arquitetura](react/docs/ARCHITECTURE.md), [Motor do player](react/docs/PLAYER_ENGINE.md) e [Motor de áudio DSP](react/docs/AUDIO_DSP_ENGINE.md).

## Segurança

Segurança é requisito de projeto, não acabamento.

| Ameaça | Mitigação |
|---|---|
| Roubo da sessão Google | Cookies selados em `vault.enc` com `safeStorage` (DPAPI); nunca chegam ao renderer; purga com sobrescrita |
| Renderer comprometido (XSS) | `contextIsolation`, `sandbox`, `nodeIntegration: false`, CSP única, IPC validado, com remetente confiável e limite de taxa |
| Abuso do binário do Electron | Fuses (`RunAsNode`, `NODE_OPTIONS` e `--inspect` desligados), `OnlyLoadAppFromAsar`, integridade do asar |
| Acesso físico ao PC desbloqueado | Bloqueio por PIN (scrypt), auto-lock por ociosidade, bloqueio de tela e suspensão |
| Vazamento por logs | Redação de cookies, tokens e query strings; rotação; destruição na purga de pânico |

Há também um botão de **purga de pânico** que apaga cofre, sessões, cache e logs, e os riscos residuais estão documentados abertamente.

Para reportar uma vulnerabilidade, **não abra uma issue pública**: siga [SECURITY.md](SECURITY.md) (use *Security → Report a vulnerability*).

## Testes e qualidade

```bash
npm run lint            # oxlint
npm run test:security   # testes unitários das funções puras
npm run test:e2e        # smoke e endurecimento no Electron real (perfil descartável)
npm run security:check  # auditoria estática (webPreferences, fuses, CSP, segredos)
npm run audit:prod      # vulnerabilidades em dependências de produção
```

Os testes E2E com conta real (`test:e2e:account`, `test:e2e:playlist`) são opt-in e exigem login prévio. Detalhes em [Testes](react/docs/TESTING.md).

## Documentação

| Documento | Assunto |
|---|---|
| [Índice](react/docs/README.md) | Ponto de partida da documentação técnica |
| [Arquitetura](react/docs/ARCHITECTURE.md) | Processos, módulos e camadas |
| [Referência de IPC](react/docs/IPC_REFERENCE.md) | Todos os canais, limites e validações |
| [Motor do player](react/docs/PLAYER_ENGINE.md) | Reprodução, janela oculta, fim de faixa |
| [Motor de áudio DSP](react/docs/AUDIO_DSP_ENGINE.md) | EQ, normalização, espectro |
| [Dados do YouTube Music](react/docs/YTMUSIC_DATA.md) | Cliente Innertube e letras |
| [Autenticação e segurança](react/docs/AUTH_AND_SECURITY.md) | Fluxos de login e sessão |
| [Modelo de segurança](react/docs/SECURITY_MODEL.md) | Ameaças e controles |
| [Downloads offline](react/docs/DOWNLOADS_OFFLINE.md) | Motor, arquivos e remoção |
| [Design system](react/docs/UI_UX_DESIGN_SYSTEM.md) | Tokens, temas e CSS |
| [Release](react/docs/RELEASE_AND_UPDATES.md) | Build e instalador |
| [Solução de problemas](react/docs/GLOSSARY_AND_TROUBLESHOOTING.md) | Glossário e problemas comuns |

## Limitações conhecidas

- Suporta apenas Windows (o cofre depende do DPAPI).
- O login pela janela do Google usa um User-Agent de Firefox para evitar o bloqueio de "navegador não seguro". Isso contorna uma detecção do Google e contraria os termos de uso do serviço. O login por código (Device Code) é o fluxo oficial, mas não acessa biblioteca nem curtidas.
- Contas sem Premium podem receber anúncios no player.
- A troca manual ou aleatória de faixa leva ~1–2 s.
- O instalador não possui assinatura de código.

## Contribuição

O branch `main` é estável: mudanças entram por branch e pull request. Antes de abrir um PR, rode `npm run lint`, `npm run test:security` e `npm run build`. Regras de segurança para contribuir estão em [SECURITY.md](SECURITY.md#regras-para-contribuir).

## Autor e licença

Desenvolvido por **Junior** ([@Jubomit](https://github.com/Jubomit)).

Distribuído sob a [GNU Affero General Public License v3.0](LICENSE) (AGPL-3.0-only): você pode usar, estudar, modificar e redistribuir, desde que o código derivado permaneça aberto sob a mesma licença.
