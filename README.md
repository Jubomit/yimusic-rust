<p align="center">
  <img src=".github/assets/banner.svg" alt="YiMusic, player de música para Windows" width="100%">
</p>

<p align="center">
  Player não oficial para o <strong>YouTube Music</strong>, em português.
</p>

<p align="center">
  <img src=".github/assets/badge-windows.svg" alt="Windows 10 e 11" height="30">
  <img src=".github/assets/badge-rust.svg" alt="Feito em Rust" height="30">
  <img src=".github/assets/badge-android.svg" alt="Android em desenvolvimento" height="30">
</p>

<p align="center">
  <a href="#recursos">Recursos</a> ·
  <a href="#como-abrir">Como abrir</a> ·
  <a href="#seus-dados">Seus dados</a> ·
  <a href="#para-desenvolvedores">Para desenvolvedores</a>
</p>

## Recursos

<table>
  <tr>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-descobrir.svg" alt="" width="44" height="44"><br>
      <strong>Descobrir</strong><br>
      Início, explorar e busca por músicas, vídeos, artistas e playlists.
    </td>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-ouvir.svg" alt="" width="44" height="44"><br>
      <strong>Ouvir</strong><br>
      Fila de reprodução, letras, mini player e atalhos de teclado.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-som.svg" alt="" width="44" height="44"><br>
      <strong>Ajustar o som</strong><br>
      Equalizador e visualizador de espectro.
    </td>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-organizar.svg" alt="" width="44" height="44"><br>
      <strong>Organizar</strong><br>
      Curtidas, histórico e playlists.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-offline.svg" alt="" width="44" height="44"><br>
      <strong>Ouvir offline</strong><br>
      Baixe faixas uma a uma ou automaticamente ao ouvir.
    </td>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-windows.svg" alt="" width="44" height="44"><br>
      <strong>Integração com o Windows</strong><br>
      Teclas de mídia, bandeja e barra de tarefas.
    </td>
  </tr>
</table>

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

**4. Entre na sua conta**

Use o login do Google pelo navegador.

## Seus dados

| Assunto | O que saber |
|---|---|
| **Onde ficam** | Em `%APPDATA%\YiMusic`, no seu computador. As faixas baixadas ficam na subpasta `downloads`. |
| **Sessão do Google** | Fica criptografada pelo Windows e só abre no seu usuário deste computador. |
| **Como sair** | Na janela da conta, clique em **Desconectar**. As faixas baixadas continuam no computador. |
| **Como apagar tudo** | Na janela da conta, clique em **Purga de pânico**. Ela apaga sessão, preferências, histórico e downloads, e não pode ser desfeita. |

### Vindo do app antigo

Na primeira abertura, o YiMusic importa sessão, preferências, curtidas, histórico e downloads da versão antiga (Electron).

> [!WARNING]
> Depois de importar a sessão, o YiMusic apaga a cópia do app antigo, que vai pedir login de novo. A pasta de downloads passa a ser usada pelo app novo.

Se a sessão não vier, basta entrar de novo. "Iniciar com o Windows" precisa ser religado nas Configurações.

## Para desenvolvedores

Os dois apps usam o mesmo núcleo em Rust. O de Windows é feito com [Tauri 2](https://tauri.app) e [Dioxus](https://dioxuslabs.com) (WASM), e o ambiente é o mesmo de [Como abrir](#como-abrir). O de Android é feito com Kotlin e Jetpack Compose.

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
| `crates/yimusic-core` | Armazenamento, rede, downloads e migração |
| `crates/yimusic-player` | Script do player, usado nos dois apps |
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
    As fontes Outfit, Plus Jakarta Sans e Host Grotesk usam a SIL Open Font License 1.1, incluída em cada app.<br>
    Projeto independente, sem vínculo com Google ou YouTube. "YouTube" e "YouTube Music" são marcas de seus donos.
  </sub>
</p>
