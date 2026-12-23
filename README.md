# YiMusic

Player não oficial para o **YouTube Music**, com núcleo em Rust. São dois apps:

- **Windows 10/11**: backend [Tauri 2](https://tauri.app), interface [Dioxus](https://dioxuslabs.com) (WASM).
- **Android 8+** (em desenvolvimento): Kotlin e Jetpack Compose, em `android/`. Veja [Android](#android).

O app de Windows é o port do YiMusic antigo (Electron + React): mesmo visual e dados, sem Chromium embutido.

> Projeto independente, sem vínculo com Google ou YouTube. "YouTube" e "YouTube Music" são marcas de seus donos.

## Recursos (Windows)

- **Biblioteca**: início, explorar, busca (músicas, vídeos, artistas, playlists), páginas de artista e playlist, curtidas e histórico.
- **Player**: fila, letras, mini player, equalizador (Web Audio), visualizador de espectro, atalhos de teclado, controles de mídia do Windows (SMTC), bandeja e barra de tarefas.
- **Downloads**: baixar faixas para ouvir offline, "Baixar ao ouvir", exportar fila para `.m3u`.
- **Conta**: login com Google pelo navegador (ou importando o cookie); sessão guardada cifrada com DPAPI.
- **Privacidade**: logs com segredos redigidos, CSP restrita, capabilities mínimas.
- **Migração**: importa sessão, preferências, curtidas, histórico e downloads do app antigo (Electron).

## Requisitos

- Windows 10/11 com WebView2
- Rust 1.90+ (`rust-toolchain.toml` já fixa a versão)

```powershell
rustup target add wasm32-unknown-unknown
cargo install dioxus-cli --version 0.7.10 --locked
cargo install tauri-cli --version "~2.12" --locked
# só para release: auditoria e SBOM
cargo install --locked cargo-audit cargo-deny cargo-cyclonedx
```

## Início rápido

```powershell
git clone https://github.com/Jubomit/yimusic-rust.git
cd yimusic-rust
scripts\dev.ps1            # modo dev
```

Ou dê dois cliques em `Abrir YiMusic.bat`: compila na primeira vez e abre o app.

## Comandos

| Comando | Efeito |
|---|---|
| `scripts\dev.ps1` | app em dev (`cargo tauri dev`: `dx serve` na porta 1420 + janela) |
| `scripts\build.ps1` | gate (fmt, clippy, testes) + instalador NSIS |
| `scripts\release.ps1` | gate + `cargo audit`/`cargo deny` + `security-check -Strict` + instalador; `release\` com o `.exe` e `SHA512SUMS.txt`; SBOM CycloneDX em `target\sbom\` |
| `scripts\security-check.ps1 [-Strict] [-Installer x.exe]` | segredos e pastas pessoais no repositório/binários, CSP e capabilities |
| `cargo test --workspace` | testes unitários e de fixtures |
| `cargo tauri build --debug --no-bundle` | `target\debug\yimusic.exe` com a UI embutida (usado pelos E2E) |
| `node tests/e2e/<fase>.mjs <exe> <tmp> <pasta do app antigo>` | E2E via CDP do WebView2 (dados em pasta temporária) |
| `node tests/visual/compare.mjs <react> <exe> <saída> <fase>` + `python -I tests/visual/sidebyside.py <saída>` | mesmas telas no app antigo e no Rust, com a diferença por região |

## Arquitetura

```
crates/
├── yimusic-types    contrato backend ↔ UI (nativo + WASM)
├── yimusic-core     lógica nativa sem Tauri: armazenamento, cofre, Innertube, downloads, log, migração
├── yimusic-player   script da janela oculta do player (EQ/Web Audio, fim de faixa, MediaSession/SMTC); usado também no Android
├── yimusic-android  ponte UniFFI entre o core e o app Android
└── yimusic-ui       UI Dioxus; public/ é copiado como está (CSS, fontes)
android/             app Android (Kotlin + Compose)
src-tauri/           janelas, comandos, protocolo yimusic-media, bandeja/barra de tarefas, capabilities, instalador
tests/               fixtures, E2E (CDP), comparação visual, perf
scripts/             dev, build, release, checagem de segurança
```

Builds de release (instalador e Android) usam `%ProgramData%\yimusic-cargo` como `CARGO_HOME`, para o binário não levar `C:\Users\<nome>`; a primeira baixa as dependências de novo.

## Android

Precisa de JDK 17 (Microsoft), Android SDK com NDK 28.2.13676358 e [`cargo-ndk`](https://github.com/bbqsrc/cargo-ndk).

```powershell
rustup target add aarch64-linux-android
cargo install cargo-ndk --locked
scripts\android.ps1 testDebugUnitTest assembleDebug
```

O script compila o núcleo Rust, gera as ligações Kotlin e roda o Gradle. O padrão é `arm64-v8a`; `YIMUSIC_ABIS` muda a lista.
Para assinar o APK de release, crie a chave uma vez com `scripts\criar-chave.ps1` e rode `scripts\android.ps1 assembleRelease`.

## Comandos Tauri

Comando Tauri novo: `build.rs` (manifesto) + `capabilities/*.json`.

## Dados

| Build | Dados | Perfis WebView2 |
|---|---|---|
| release | `%APPDATA%\YiMusic` (mesma pasta do app Electron) | `%LOCALAPPDATA%\YiMusic-rust` |
| debug | `%APPDATA%\YiMusic-rust-dev` | `%LOCALAPPDATA%\YiMusic-rust-dev` |
| testes | `YIMUSIC_DATA_DIR` (só honrado no debug) | `<YIMUSIC_DATA_DIR>\local` |

Arquivos: `state.json` (preferências, curtidas, histórico; cifrado por DPAPI no release), `session.json` (fila e posição; cifrado no release),
`vault.rs.enc` (sessão, DPAPI), `security.rs.enc` (preferências de privacidade), `downloads\` (mesmo layout do app antigo),
`logs\dev-errors.log` (segredos redigidos, gira em 1 MB).

## Migração do app antigo (Electron)

Na primeira abertura do release (sem `state.json`), na mesma pasta `%APPDATA%\YiMusic`:

- sessão (`vault.enc`) e preferências de privacidade (`security.enc`) via DPAPI → arquivos `*.rs.enc` próprios;
- `localStorage` do Chromium (LevelDB, lido de uma cópia) → `state.json` (preferências, curtidas, histórico, tema, cota e "Baixar ao ouvir");
- `downloads\` e `index.json` reaproveitados como estão.

A importação lê os arquivos do app antigo sem alterá-los, com uma exceção: no release, depois de importar a sessão, o cofre antigo (`vault.enc`) e o `Local State` são apagados, e o app antigo pede login de novo. A pasta `downloads\` passa a ser usada pelo app novo. No debug a importação só acontece com `YIMUSIC_LEGACY_DIR`.
Se algo não vier (pasta de outro computador, DPAPI de outro usuário), basta entrar de novo; os downloads continuam.
"Iniciar com o Windows" usa outro item no registro: religue nas Configurações depois de migrar.

## Variáveis de diagnóstico (só debug)

| Variável | Efeito |
|---|---|
| `YIMUSIC_DATA_DIR` | pasta de dados alternativa |
| `YIMUSIC_LEGACY_DIR` | pasta do app antigo a importar |
| `YIMUSIC_SHOW_PLAYER` | mostra as janelas ocultas do player/downloads |
| `YIMUSIC_PLAYER_DEBUG_PORT` | porta CDP da janela do player |
| `YIMUSIC_TEST_NO_REVOKE` | sair sem revogar a sessão no Google |
| `YIMUSIC_SINGLE_INSTANCE` | liga a instância única (no debug fica desligada) |

## Segurança

`scripts\release.ps1` só gera o instalador depois de `cargo audit`, `cargo deny` e `security-check -Strict`, e cria o checksum SHA-512 e o SBOM CycloneDX. Os workflows em `.github/workflows` fazem o mesmo quando o GitHub Actions está ligado; neles, cada tag `vX.Y.Z` exige `release-notes/vX.Y.Z.md`, que vira a descrição do release. Achou uma falha? Abra uma issue sem expor credenciais.

## Licença

Sem licença definida (`UNLICENSED`): todos os direitos reservados ao autor.

As fontes têm licença própria (SIL Open Font License 1.1), com o texto incluído em cada app: Outfit e Plus Jakarta Sans em `crates/yimusic-ui/public/fonts/`, Host Grotesk em `android/app/src/main/assets/licenses/`.
