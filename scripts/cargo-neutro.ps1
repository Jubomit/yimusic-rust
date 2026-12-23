# Uso: . scripts\cargo-neutro.ps1   (antes de compilar o que sera publicado)
# O Rust e o C das dependencias gravam no binario o caminho do proprio fonte. Com o CARGO_HOME
# padrao, isso publica C:\Users\<nome>; numa pasta sem nome de usuario, nao.
# As ferramentas (dx, cargo-tauri) continuam vindo do PATH.
$env:CARGO_HOME = Join-Path $env:ProgramData 'yimusic-cargo'
New-Item -ItemType Directory -Force $env:CARGO_HOME | Out-Null
