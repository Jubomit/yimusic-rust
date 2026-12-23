<p align="center">
  <img src=".github/assets/banner.svg" alt="YiMusic, player de música para Windows" width="100%">
</p>

<p align="center">
  Player não oficial para o <strong>YouTube Music</strong>, em português.
</p>

<p align="center">
  <img src=".github/assets/badge-windows.svg" alt="Windows 10 e 11" height="30">
  <img src=".github/assets/badge-rust.svg" alt="Feito em Rust" height="30">
  <img src=".github/assets/badge-status.svg" alt="Em migração" height="30">
</p>

<p align="center">
  <a href="#recursos">Recursos</a> ·
  <a href="#como-abrir">Como abrir</a> ·
  <a href="#seus-dados">Seus dados</a> ·
  <a href="#para-desenvolvedores">Para desenvolvedores</a>
</p>

> [!IMPORTANT]
> **Nesta versão, login, reprodução, downloads e sincronização estão desativados** enquanto o app migra para as APIs oficiais. Por enquanto, ele abre o YouTube Music no navegador e permite apagar os dados guardados por versões anteriores.

## Recursos

Pausados durante a migração:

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
      Fila de reprodução, letras e mini player.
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
      Download de faixas para tocar sem internet.
    </td>
    <td width="50%" valign="top">
      <img src=".github/assets/icon-windows.svg" alt="" width="44" height="44"><br>
      <strong>Integração com o Windows</strong><br>
      Teclas de mídia, bandeja e barra de tarefas.
    </td>
  </tr>
</table>

## Como abrir

Ainda não há instalador publicado. Para usar o app, é preciso compilar:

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

## Seus dados

| Assunto | O que saber |
|---|---|
| **Onde ficam** | Em `%APPDATA%\YiMusic`, no seu computador. As faixas baixadas ficam na subpasta `downloads`. |
| **Sessão do Google** | Se uma versão anterior deixou uma sessão guardada, ela está criptografada pelo Windows e o app não a usa mais. |
| **Downloads antigos** | Continuam no disco, mas não tocam nesta versão. |
| **Como apagar** | Quando há sessão ou downloads guardados, a tela inicial mostra os botões para apagá-los. A ação não pode ser desfeita. |

> [!NOTE]
> Apagar a sessão no app não encerra o acesso no Google. Para isso, use a página de [dispositivos da sua conta](https://myaccount.google.com/device-activity).

## Para desenvolvedores

O app usa [Tauri 2](https://tauri.app) no backend e [Dioxus](https://dioxuslabs.com) (WASM) na interface. O ambiente é o mesmo de [Como abrir](#como-abrir).

<details>
<summary><strong>Comandos</strong></summary>

| Comando | O que faz |
|---|---|
| `scripts\dev.ps1` | Abre o app em modo de desenvolvimento, com dados separados |
| `cargo test --workspace` | Roda os testes |
| `scripts\verify.ps1` | Roda as verificações do CI (requer Node.js, `cargo-audit` e `cargo-deny`) |
| `scripts\build.ps1` | Verifica o código e gera o instalador em `target\release\bundle\nsis` |

</details>

<details>
<summary><strong>Estrutura do projeto</strong></summary>

| Pasta | Conteúdo |
|---|---|
| `crates/yimusic-ui` | Interface |
| `crates/yimusic-core` | Armazenamento, rede, downloads e migração |
| `crates/yimusic-player` | Script do player |
| `crates/yimusic-types` | Tipos compartilhados entre interface e backend |
| `src-tauri` | Janelas, comandos e instalador |
| `tests` | Testes de ponta a ponta, visuais e de desempenho |

</details>

## Problemas e sugestões

Abra uma [issue](https://github.com/Jubomit/yimusic-rust/issues). Nunca inclua senhas, cookies ou outros dados da sua conta.

---

<p align="center">
  <sub>
    Todos os direitos reservados ao autor. O código não tem licença de uso aberta.<br>
    Projeto independente, sem vínculo com Google ou YouTube. "YouTube" e "YouTube Music" são marcas de seus donos.
  </sub>
</p>
