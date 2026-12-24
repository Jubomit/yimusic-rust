$env:CARGO_HOME = Join-Path $env:ProgramData 'yimusic-cargo'
New-Item -ItemType Directory -Force $env:CARGO_HOME | Out-Null
