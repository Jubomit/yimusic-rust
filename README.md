<p align="center">
  <img src=".github/assets/banner.svg" alt="YiMusic, player de música para Windows" width="100%">
</p>

<p align="center">
  Suas músicas e o <strong>YouTube Music</strong> em um só player, em português.
</p>

<p align="center">
  <img src=".github/assets/badge-windows.svg" alt="Windows 10 e 11" height="30">
  <img src=".github/assets/badge-rust.svg" alt="Feito em Rust" height="30">
  <img src=".github/assets/badge-android.svg" alt="Android em desenvolvimento" height="30">
  <img src=".github/assets/badge-status.svg" alt="Em migração" height="30">
</p>

<p align="center">
  <a href="#recursos">Recursos</a> ·
  <a href="#como-abrir">Como abrir</a> ·
  <a href="#seus-dados">Seus dados</a> ·
  <a href="#para-desenvolvedores">Para desenvolvedores</a>
</p>

> [!IMPORTANT]
> Projeto não oficial e em testes. O login é opcional: sem ele, tocam as músicas do seu computador e os links do YouTube. **Baixar músicas novas e sincronizar na nuvem estão desativados.**

## Recursos

<table>
  <tr>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-ouvir.svg" alt="" width="44" height="44"><br>
      <strong>Tocar suas músicas</strong><br>
      MP3, FLAC, M4A, OGG, Opus, WebM e WAV. Sem pausa entre as faixas ou com crossfade.
    </td>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-offline.svg" alt="" width="44" height="44"><br>
      <strong>Usar sem internet</strong><br>
      Sua biblioteca toca sem conexão e sem conta. Os arquivos ficam onde estão.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-som.svg" alt="" width="44" height="44"><br>
      <strong>Ajustar o som</strong><br>
      Equalizador de 10 bandas, volume nivelado, velocidade sem mudar o tom e espectro.
    </td>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-organizar.svg" alt="" width="44" height="44"><br>
      <strong>Organizar</strong><br>
      Playlists, curtidas, histórico, fila, letras <code>.lrc</code> e timer de desligar. As cores do app seguem a capa da música.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-descobrir.svg" alt="" width="44" height="44"><br>
      <strong>Ouvir o YouTube Music</strong><br>
      Com a conta conectada: busca, recomendações, playlists e curtidas, na mesma fila das suas músicas. Sem conta, cole um link.
    </td>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-windows.svg" alt="" width="44" height="44"><br>
      <strong>Integração com o Windows</strong><br>
      Teclas de mídia, escolha da saída de áudio, bandeja, barra de tarefas e mini player.
    </td>
  </tr>
</table>

No YouTube Music, anúncios tocam para quem não tem Premium. Equalizador e volume nivelado funcionam; crossfade e troca sem pausa, só nas suas músicas. Links abertos sem conta usam o player oficial, que pausa quando a janela é minimizada.

## Como abrir

Ainda não há instalador publicado. Para usar o app no Windows, é preciso compilar:

**1. Prepare o ambiente**

Instale o [Rust](https://rustup.rs), com as ferramentas de C++ do Visual Studio que ele pede, e o [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), que já vem no Windows 11. Depois:

```powershell
cargo install dioxus-cli --version 0.7.10 --locked
cargo install tauri-cli --version "~2.12" --locked
```

**2. Baixe o projeto**

```powershell
git clone https://github.com/Jubomit/yimusic-rust.git
```

**3. Abra o app**

Na pasta `yimusic-rust`, dê dois cliques em `Abrir YiMusic.bat`. A primeira vez leva alguns minutos. Depois disso, o mesmo arquivo abre o app direto.

No **Início**, clique em **Adicionar pasta** e escolha onde estão suas músicas. Depois, elas ficam em **Biblioteca**.

Mini player, espectro e velocidade ficam no botão **…** da tela **Tocando agora**, que abre ao clicar na música da barra de baixo.

## Seus dados

| Assunto | O que saber |
|---|---|
| **Suas músicas** | O app só lê os arquivos. Tirar uma música da biblioteca não apaga o arquivo. |
| **Onde ficam os dados** | Preferências, playlists, curtidas e histórico em `%APPDATA%\YiMusic`. Lista de músicas e capas em `%LOCALAPPDATA%\YiMusic-rust\library`. |
| **Sessão do Google** | Fica neste computador, criptografada pelo Windows. **Desconectar** guarda a sessão para você voltar com um clique; **Sair e esquecer** apaga a sessão. Nos dois casos, o histórico e as curtidas da conta saem do app, e o que é das suas músicas fica. |
| **Downloads antigos** | Tocam em **Downloads**, sem internet e sem conta. |
| **Como apagar** | Em **Ajustes**, na parte **Privacidade**, clique em **Ver dados**. A ação não pode ser desfeita. |

> [!NOTE]
> Apagar a sessão no app não encerra o acesso no Google. Para isso, use a página de [dispositivos da sua conta](https://myaccount.google.com/device-activity).

## Para desenvolvedores

Os dois apps usam o mesmo núcleo em Rust. O de Windows é feito com [Tauri 2](https://tauri.app) e [Dioxus](https://dioxuslabs.com) (WASM), e o ambiente é o mesmo de [Como abrir](#como-abrir). O de Android é feito com Kotlin e Jetpack Compose, e continua com login, busca e downloads.

<details>
<summary><strong>Comandos do Windows</strong></summary>

| Comando | O que faz |
|---|---|
| `scripts\dev.ps1` | Abre o app em modo de desenvolvimento, com dados separados |
| `cargo test --workspace` | Roda os testes |
| `scripts\verify.ps1` | Roda as verificações do CI (requer Node.js, `cargo-audit` e `cargo-deny`) |
| `scripts\build.ps1` | Verifica o código e gera o instalador em `target\release\bundle\nsis` |

</details>

<details>
<summary><strong>Android (em desenvolvimento)</strong></summary>

Requer Android 8 ou mais recente no aparelho. Para compilar, instale o JDK 17 da Microsoft e o Android SDK com o NDK 28.2.13676358. Depois:

```powershell
rustup target add aarch64-linux-android
cargo install cargo-ndk --locked
scripts\android.ps1 testDebugUnitTest assembleDebug
```

Para gerar o APK de release, crie a chave uma vez com `scripts\criar-chave.ps1` e rode `scripts\android.ps1 assembleRelease`.

</details>

<details>
<summary><strong>Estrutura do projeto</strong></summary>

| Pasta | Conteúdo |
|---|---|
| `crates/yimusic-ui` | Interface do Windows |
| `crates/yimusic-core` | Biblioteca local, armazenamento, rede e migração |
| `crates/yimusic-audio` | Motor de áudio do Windows |
| `crates/yimusic-player` | Scripts das janelas que tocam o YouTube Music no Windows e no Android |
| `crates/yimusic-types` | Tipos compartilhados entre interface e backend |
| `crates/yimusic-android` | Ponte entre o núcleo e o app Android |
| `android` | App Android |
| `src-tauri` | Janelas, comandos e instalador do Windows |
| `tests` | Testes de ponta a ponta, visuais e de desempenho |

</details>

## Problemas e sugestões

Abra uma [issue](https://github.com/Jubomit/yimusic-rust/issues). Nunca inclua senhas, cookies ou outros dados da sua conta.

---

<p align="center">
  <sub>
    Todos os direitos reservados ao autor. O código não tem licença de uso aberta.<br>
    As fontes Mona Sans, Outfit, Plus Jakarta Sans e Host Grotesk usam a SIL Open Font License 1.1, incluída em cada app.<br>
    Projeto independente, sem vínculo com Google ou YouTube. "YouTube" e "YouTube Music" são marcas de seus donos.
  </sub>
</p>
