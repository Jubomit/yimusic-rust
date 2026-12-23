# YiMusic

Um repositório, dois apps separados que usam o mesmo núcleo Rust.

| Parte | Pastas |
|---|---|
| Desktop (Tauri + Dioxus) | `src-tauri/`, `crates/yimusic-ui/` |
| Android (Kotlin + Compose) | `android/`, `crates/yimusic-android/` |
| Compartilhado | `crates/yimusic-core/`, `crates/yimusic-types/`, `crates/yimusic-player/src/preload.js` |

## Branches e merge

- `main` é a única branch permanente e vale para os dois apps. Todo merge vai para `main`.
- Crie cada branch a partir de `main` atualizado, com o app no nome: `feat/android-...`, `fix/desktop-...`, `fix/core-...`.
- Não crie branch permanente por app.
- Antes de dizer que uma branch já entrou ou falta entrar, confira com `git fetch` e `git cherry -v origin/main <branch>`.
- Depois do merge, a branch pode ser apagada. Peça confirmação antes de apagar.
- Merge em `main` e push só quando a pessoa pedir.

## Testes antes do merge

- Desktop ou núcleo: `scripts\verify.ps1` (o mesmo que o CI roda).
- Android: `scripts\android.ps1 testDebugUnitTest assembleDebug`.
- Mudou algo compartilhado: rode os dois. O `preload.js` roda nos dois players; confira o som em ambos.
- Desempenho no celular: `scripts\medir-celular.ps1`.
- Não rode `connectedDebugAndroidTest` no celular de uso diário sem avisar: ele pode desinstalar o app e apagar os dados.
