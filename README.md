# 🎧 YouTube Music Desktop Pro

<div align="center">

![Versão](https://img.shields.io/badge/Versão-1.0.0-red?style=for-the-badge&logo=youtube-music&logoColor=white)
![React 19](https://img.shields.io/badge/React-19.2-61DAFB?style=for-the-badge&logo=react&logoColor=black)
![Vite 8](https://img.shields.io/badge/Vite-8.3-646CFF?style=for-the-badge&logo=vite&logoColor=white)
![Electron](https://img.shields.io/badge/Electron-44.5-47848F?style=for-the-badge&logo=electron&logoColor=white)
![Platform](https://img.shields.io/badge/Plataforma-Windows_11_%2F_Desktop-0078D4?style=for-the-badge&logo=windows-11&logoColor=white)
![Status](https://img.shields.io/badge/Status-Ativo-success?style=for-the-badge)

<p align="center">
  <b>Um aplicativo desktop moderno, imersivo e de alta fidelidade para YouTube Music.</b><br>
  Desenvolvido com <b>React 19</b>, <b>Vite</b> e <b>Electron</b>, apresentando interface <i>Dark Glassmorphism (Windows 11 Mica)</i>, processamento de áudio DSP com equalizador paramétrico de 5 bandas, letras sincronizadas estilo karaokê, modo Mini-Player flutuante, login real oficial da Google via Innertube e um sistema completo de diagnóstico de erros para desenvolvedores (Dev Error Log).
</p>

[Como Executar](#-como-executar-o-aplicativo) •
[Recursos](#-principais-recursos) •
[Autenticação Google](#-autenticação-oficial-com-a-conta-google) •
[Atalhos](#-atalhos-de-teclado) •
[📚 Docs Técnicos (Pasta docs/)](#-documentação-técnica-completa) •
[Estrutura do Projeto](#-estrutura-do-projeto) •
[Dev Error Log](#-sistema-dev-error-log-pro)

</div>

---

## 🌟 Visão Geral

O **YouTube Music Desktop Pro** foi concebido para entregar a melhor experiência de streaming de música no desktop. Combinando o poder do ecossistema moderno do **React 19** com a flexibilidade do **Electron**, ele transforma a web em um aplicativo nativo refinado, com baixa latência, integração com atalhos do sistema operacional e iluminação ambiente dinâmica que reage às cores do álbum em reprodução.

---

## ✨ Principais Recursos

### 🎨 Design & Experiência Visual
- **Windows 11 Mica & Dark Glassmorphism:** Superfícies translúcidas refinadas, bordas suaves, efeitos de reflexo de vidro e tipografia limpa.
- **Iluminação Ambiente Dinâmica (Ambient Glow):** O plano de fundo do aplicativo detecta a paleta de cores dominante e secundária da capa da música atual, gerando um efeito de luz suave e pulsante.
- **Barra de Título Customizada do Windows 11:** Barra superior integrada com busca rápida, botões nativos de controle de janela (Minimizar, Maximizar/Restaurar, Fechar) e arrasto suave.
- **Animações de Alta Resposta:** Transições fluidas entre abas, abertura de gavetas e modais com aceleração por hardware.

### 🔊 Engenharia de Áudio & Reprodução
- **Processamento DSP com Web Audio API:** Áudio roteado por um pipeline de processamento profissional através de `AudioContext` nativo do navegador.
- **Equalizador Paramétrico de 5 Bandas:** Ajuste fino de ganho (-12dB a +12dB) nas frequências essenciais:
  - `60 Hz` (Sub-Bass / Graves profundos)
  - `250 Hz` (Bass / Corpo)
  - `1 kHz` (Mid / Vocais e instrumentos médios)
  - `4 kHz` (Presence / Clareza e brilho)
  - `16 kHz` (Treble / Agudos cristalinos)
- **Presets de Equalização de Fábrica:** *Flat*, *Bass Boost*, *Vocal Boost*, *Eletrônica*, *Rock*, *Pop*, *Acústico* e *Treble Boost*.
- **Visualizador de Áudio em Tempo Real:** Tela de espectro sonoro com analisador de frequências via `AnalyserNode`.
- **Fila Inteligente de Reprodução (Queue Drawer):** Gerenciamento completo da fila, visualização da próxima música e reordenação instantânea.
- **Modo Mini-Player (Picture-in-Picture):** Player compacto e flutuante com capa, controles de reprodução e atalho para retorno à tela cheia.
- **Letras Sincronizadas (Modo Karaokê):** Letras roladas e destacadas linha por linha sincronizadas ao tempo da música.

### 📚 Navegação & Biblioteca
- **Início (Home):** Filtros rápidos por estado de espírito / atividade (*Energia*, *Relaxar*, *Foco*, *Treino*, *Viagem*, *Festa*) e carrosséis com recomendações personalizadas.
- **Explorar:** Descoberta de novos lançamentos, paradas de sucesso (*Charts*) e destaques globais.
- **Biblioteca:** Organização de playlists salvas, álbuns e artistas seguidos.
- **Músicas Curtidas:** Seção dedicada com persistência local de faixas marcadas com coração.
- **Busca em Tempo Real:** Pesquisa rápida integrada na barra de título com resultados instantâneos por títulos, artistas e gêneros.
- **Downloads Offline (Simulação):** Gerenciador de músicas disponíveis offline.

---

## 🔐 Autenticação Oficial com a Conta Google

O aplicativo possui uma camada segura de autenticação nativa do Google / YouTube Music utilizando a biblioteca **Innertube (`youtubei.js`)**:

```mermaid
sequenceDiagram
    autonumber
    actor Dev/User as Usuário
    participant React as Frontend (React 19)
    participant Electron as Processo Principal (Electron)
    participant Google as Servidores Google (OAuth / ServiceLogin)
    participant Innertube as Cliente Innertube (youtubei.js)

    Dev/User->>React: Clica em "Fazer Login com Google"
    React->>Electron: Invoca IPC 'google-login'
    Electron->>Google: Abre Janela Nativa Segura (User-Agent Chrome Oficial)
    Dev/User->>Google: Insere E-mail, Senha e 2FA diretamente no Google
    Google-->>Electron: Redireciona para music.youtube.com autenticado
    Electron->>Electron: Intercepta cookies de sessão (SID, SAPISID, etc.)
    Electron->>Electron: Salva sessão criptografada em %APPDATA%/ytm-session.json
    Electron->>Innertube: Inicializa Innertube.create({ cookie })
    Innertube-->>Electron: Retorna Nome, Avatar, Status Premium e Playlists
    Electron-->>React: Retorna dados do perfil autenticado
    React->>Dev/User: Libera acesso total à interface e reprodução
```

> [!IMPORTANT]
> **Privacidade Garantida:** O aplicativo **nunca** armazena ou tem acesso à sua senha. A digitação da senha ocorre diretamente nos servidores oficiais da Google (`accounts.google.com`) dentro de uma janela nativa isolada do Electron. Apenas os cookies de sessão de navegação (`SID`, `SAPISID`) são mantidos localmente na sua máquina (`%APPDATA%/youtube-music-app/ytm-session.json`).

---

## 🛠️ Sistema Dev Error Log Pro

O projeto conta com uma central de diagnóstico completa em tempo real para desenvolvedores, monitorando tanto o **Front-end (React)** quanto o **Back-end (Electron / Node.js)**.

```
┌─────────────────────────────────────────────────────────────┐
│                 DEV ERROR LOG ARCHITECTURE                  │
├───────────────────────────────┬─────────────────────────────┤
│      FRONT-END (Browser)      │      BACK-END (Node.js)     │
├───────────────────────────────┼─────────────────────────────┤
│ • Window unhandled errors     │ • process.uncaughtException │
│ • Unhandled Promise Rejection │ • unhandledRejection        │
│ • React ErrorBoundary         │ • IPC Error Handlers        │
│ • Interceptação console.error │ • Innertube / Auth Errors   │
└───────────────┬───────────────┴──────────────┬──────────────┘
                │                              │
                ▼                              ▼
     [devLogger.js (Singleton)]     [writeDevErrorLog (main.cjs)]
                │                              │
                ├───────── IPC Bridge ─────────┤
                ▼                              ▼
     [Toast + Floating Badge]        [logs/dev-errors.log]
     [Modal com Filtros & Stack]     [Terminal com cores ANSI]
```

### Recursos do Dev Error Log:
- **Badge Flutuante:** Contador dinâmico com cores por gravidade e atalho rápido no canto inferior da tela.
- **Notificação Toast com Alerta Sonoro:** Notificações em tempo real com som sintetizado via Web Audio API.
- **Modal de Diagnóstico Avançado:**
  - Filtro por origem: *Todos*, *Front-end* ou *Back-end*.
  - Busca textual em tempo real por mensagem ou caminho de arquivo.
  - Exibição de Stack Trace completo formatado com botão de cópia com 1 clique.
  - Botões para simular erros de teste (tanto no front quanto no backend).
  - Botão para abrir o arquivo de log diretamente no explorador do sistema (`logs/dev-errors.log`).
  - Limpeza rápida de histórico.

---

## ⌨️ Atalhos de Teclado

Controle suas músicas mesmo enquanto navega pelo aplicativo:

| Atalho | Ação |
| :--- | :--- |
| <kbd>Espaço</kbd> | Reproduzir / Pausar faixa |
| <kbd>Ctrl</kbd> + <kbd>→</kbd> | Próxima música da fila |
| <kbd>Ctrl</kbd> + <kbd>←</kbd> | Música anterior / Voltar ao início |
| <kbd>M</kbd> | Alternar Mudo / Desmutar áudio |
| <kbd>L</kbd> | Abrir / Fechar tela de Letras Sincronizadas (Karaokê) |

---

## 📚 Documentação Técnica Completa

Para detalhes aprofundados sobre a engenharia, consulte a pasta de documentação técnica [`docs/`](./docs/):

| Documento | Assunto & Escopo |
| :--- | :--- |
| 🏗️ [**docs/ARCHITECTURE.md**](./docs/ARCHITECTURE.md) | **Arquitetura do Sistema:** Processos Electron (Main x Renderer), ciclo de vida, canais IPC, Context API e integração de build. |
| 🎛️ [**docs/AUDIO_DSP_ENGINE.md**](./docs/AUDIO_DSP_ENGINE.md) | **Engenharia de Áudio & DSP:** Pipeline Web Audio API, equalizador de 5 bandas, tabela de presets e visualizador de ondas. |
| 🔐 [**docs/AUTH_AND_SECURITY.md**](./docs/AUTH_AND_SECURITY.md) | **Autenticação & Segurança:** Janela nativa Google, proteção contra bloqueios de User-Agent, cookies de sessão e Innertube (`youtubei.js`). |
| 🛠️ [**docs/DEV_ERROR_LOG.md**](./docs/DEV_ERROR_LOG.md) | **Central Dev Error Log:** Monitoramento unificado de erros (Front + Back), arquivo `logs/dev-errors.log`, alertas sonoros e UI. |
| 🎨 [**docs/UI_UX_DESIGN_SYSTEM.md**](./docs/UI_UX_DESIGN_SYSTEM.md) | **Design System & UI/UX:** Dark Glassmorphism, Windows 11 Mica, luz ambiente reativa aos álbuns e anatomia dos componentes. |

---

## 🚀 Como Executar o Aplicativo

### Pré-requisitos
- **Node.js** versão 18 ou superior instalada ([nodejs.org](https://nodejs.org/)).
- **npm** (incluso com o Node.js).
- Sistema Operacional: Windows 10/11 (recomendado para suporte a efeitos Mica/Fluent).

---

### Opção A: Inicialização em 1 Clique (Executável .BAT)
Basta dar um duplo clique no arquivo na raiz do projeto:
```
Abrir YouTube Music.bat
```
*O script localiza o executável do Electron e inicia o aplicativo desktop imediatamente.*

---

### Opção B: Modo Desenvolvimento Unificado (Terminal Único)
```bash
npm run dev
```
> 💡 O Vite compila a aplicação e o plugin embutido inicia automaticamente a janela do Electron com Hot Module Replacement (HMR).

---

### Opção C: Dois Terminais Separados (Controle Total)
Caso prefira gerenciar o servidor web e o Electron separadamente:
```bash
# Terminal 1: Iniciar o servidor Vite
npm run dev

# Terminal 2: Abrir a janela desktop do Electron
npm run electron:dev
```

---

### Opção D: Executar Apenas no Navegador Web
```bash
# Windows PowerShell:
$env:NO_ELECTRON="1"; npm run dev

# Windows CMD:
set NO_ELECTRON=1 && npm run dev
```
Acesse no seu navegador: `http://localhost:5173/`

---

### Opção E: Build e Execução de Produção

1. Gere o pacote otimizado e minificado:
   ```bash
   npm run build
   ```
2. Inicie a versão compilada no Electron:
   ```bash
   npm run start:desktop
   ```

---

## 📁 Estrutura do Projeto

```
Youtube-Music APP/
├── 📁 electron/                     # Código do processo principal do Electron (Backend)
│   ├── main.cjs                    # Ciclo de vida da janela, IPC, sessão Google e logs
│   └── preload.cjs                 # ContextBridge segura entre Electron e React
├── 📁 logs/                         # Registros físicos de erros do sistema
│   └── dev-errors.log              # Arquivo de log persistente do Dev Error Logger
├── 📁 public/                       # Arquivos estáticos e ícones
├── 📁 src/                          # Código fonte do Frontend (React 19)
│   ├── 📁 assets/                  # Ícones, SVGs e imagens estáticas
│   ├── 📁 components/              # Componentes de interface modulares
│   │   ├── 📁 DevErrorLog/         # Central do Dev Error Logger
│   │   │   ├── DevErrorFloatingBadge.jsx # Pílula flutuante com contador
│   │   │   ├── DevErrorModal.jsx        # Modal com visualizador de Stack Trace
│   │   │   ├── DevErrorToast.jsx        # Toasts de notificação de erros
│   │   │   ├── ErrorBoundary.jsx        # Captura de erros de renderização React
│   │   │   └── devErrorLog.css          # Estilos do sistema de logs
│   │   ├── 📁 MainViews/           # Telas e visualizações principais
│   │   │   ├── HomeView.jsx            # Início com humores e carrosséis
│   │   │   ├── ExploreView.jsx         # Descoberta de tendências e paradas
│   │   │   ├── LibraryView.jsx         # Biblioteca e playlists salvas
│   │   │   ├── LikedView.jsx           # Músicas favoritadas
│   │   │   ├── SearchView.jsx          # Tela de busca interativa
│   │   │   ├── DownloadsView.jsx       # Faixas salvas para modo offline
│   │   │   └── PlaylistDetailView.jsx  # Detalhes de álbum/playlist
│   │   ├── AccountModal.jsx        # Gerenciamento da conta Google conectada
│   │   ├── EqualizerModal.jsx      # Equalizador paramétrico de 5 bandas
│   │   ├── GoogleLoginScreen.jsx   # Tela inicial de autenticação Google
│   │   ├── Header.jsx              # Cabeçalho com filtros rápidos
│   │   ├── LyricsModal.jsx         # Letras sincronizadas estilo karaokê
│   │   ├── MiniPlayer.jsx          # Modo flutuante Picture-in-Picture
│   │   ├── PlayerBar.jsx           # Barra de reprodução persistente inferior
│   │   ├── QueueDrawer.jsx         # Gaveta lateral da fila de reprodução
│   │   ├── Sidebar.jsx             # Barra lateral com links e biblioteca
│   │   ├── TitleBar.jsx            # Barra de título Windows 11 com controles
│   │   └── VisualizerOverlay.jsx   # Visualizador de ondas e frequências
│   ├── 📁 context/                 # Contextos globais da aplicação
│   │   ├── AudioPlayerContext.jsx  # Player, DSP Web Audio, fila, volume e conta
│   │   └── DevErrorContext.jsx     # Contexto de erros e alertas para devs
│   ├── 📁 data/                    # Dados e mockups
│   │   └── mockData.js             # Músicas, playlists, artistas e presets de EQ
│   ├── 📁 services/                # Serviços utilitários
│   │   └── devLogger.js            # Capturador global de erros com emissão de som
│   ├── App.jsx                     # Componente raiz com roteamento e layout
│   ├── App.css                     # Estilos específicos do aplicativo
│   ├── index.css                   # Sistema de design tokens e Dark Glassmorphism
│   └── main.jsx                    # Ponto de entrada do React 19
├── Abrir YouTube Music.bat         # Inicializador rápido com 1 clique
├── package.json                    # Dependências e scripts do projeto
├── vite.config.js                  # Configurações do Vite e plugin do Electron
└── README.md                       # Documentação completa do projeto
```

---

## 📜 Scripts do `package.json`

| Comando | Descrição |
| :--- | :--- |
| `npm run dev` | Inicia o servidor Vite e abre automaticamente o aplicativo desktop via Electron com recarregamento a quente (HMR). |
| `npm run build` | Compila os arquivos do React para produção dentro da pasta `dist/`. |
| `npm run preview` | Executa um servidor local para inspecionar os arquivos da pasta `dist/`. |
| `npm run lint` | Executa o linter ultra-rápido **Oxlint** para análise estática de código. |
| `npm run electron:dev` | Inicia o Electron apontando para o servidor Vite de desenvolvimento. |
| `npm run start:desktop` | Inicia o Electron carregando diretamente o build de produção (`dist/index.html`). |

---

## 🎛️ Tecnologias Utilizadas

- **Interface & Estrutura:**
  - [React 19](https://react.dev/) — Biblioteca declarativa moderna para interfaces reativas.
  - [Vite 8](https://vite.dev/) — Ferramenta de build de nova geração com inicialização instantânea.
  - [Electron 44](https://www.electronjs.org/) — Plataforma para construção de aplicativos desktop nativos com tecnologias web.
  - [Lucide React](https://lucide.dev/) — Coleção completa de ícones vetoriais modernos e consistentes.
- **Processamento de Áudio & API:**
  - **Web Audio API (AudioContext & BiquadFilterNode):** Processamento de áudio digital no cliente para equalização de alta precisão.
  - [YouTubei.js (Innertube v18)](https://github.com/LuanRT/YouTube.js) — Cliente completo para interação direta com os serviços do YouTube / YouTube Music.
- **Qualidade de Código & Estilo:**
  - [Oxlint](https://oxc.rs/) — Linter de alta performance baseado em Rust.
  - **Vanilla CSS com Design Tokens:** Máxima velocidade de renderização, flexibilidade total e efeitos de translucidez *Glassmorphism*.

---

## 🛡️ Segurança & Boas Práticas

- **Isolamento de Contexto (`contextIsolation: true`):** A janela de renderização do React não possui acesso direto ao Node.js ou chamadas de sistema, comunicando-se estritamente através do `preload.cjs` via canais IPC seguros e controlados.
- **Prevenção de Ataques XSS e Adulteração de Sessão:** O estado de autenticação passa por validação estrita (`isAccountValid`) impedindo injeção de perfis falsos.
- **Contorno Seguro de Bloqueio da Google:** Utilização de `User-Agent` atualizado do Chrome nativo durante a autenticação para cumprir as políticas de navegadores seguros da Google.

---

## 👨‍💻 Desenvolvedor & Licença

Projeto desenvolvido para fins educacionais e de produtividade diária no desktop.

Distribuído sob a licença **MIT**. Consulte o arquivo de licença para mais detalhes.

<div align="center">
  <sub>Desenvolvido com 🎧 paixão por música e código limpo.</sub>
</div>
