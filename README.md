# YiMusic

Player desktop (Windows) para YouTube Music: equalizador, letras sincronizadas, visualizador, mini player, bloqueio por PIN e login Google seguro.

Duas implementações no mesmo repositório:

| Pasta | O que é | Stack | Docs |
|---|---|---|---|
| [`react/`](react/) | App principal (v1.1.x) | Electron + React + Vite | [README](react/README.md), [CLAUDE.md](react/CLAUDE.md), [docs/](react/docs/) |
| [`rust/`](rust/) | Port nativo, em andamento | Rust (egui/eframe + WebView2) | [README](rust/README.md), [AGENTS.md](rust/AGENTS.md), [PORTING.md](rust/PORTING.md), [LACUNAS.md](rust/LACUNAS.md) |

## Começar

```bash
# Electron
cd react
npm install
npm run dev

# Rust
cd rust
cargo run -p yimusic --release
```

## Repositório

- `main`: código estável das duas versões. Mudanças entram por branch + pull request.
- `.github/workflows/ci.yml`: verificação automática.
- `.github/dependabot.yml`: atualização semanal de dependências (`/react` npm, `/rust` cargo).
- Segurança: veja [SECURITY.md](SECURITY.md).
