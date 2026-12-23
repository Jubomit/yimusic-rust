# Mede desempenho no celular pelo adb: abertura, rolagem, CPU, quadros e memória.
# Uso: scripts\medir-celular.ps1 [abertura|rolagem|tocando|consumo|trocas]   (sem argumento: as três)
# "consumo" mede só a faixa atual em segundo plano, para comparar versões.
# "abertura" reinicia o app; "tocando" toca a fila salva sem som e devolve o volume no fim.
param([ValidateSet('abertura', 'rolagem', 'tocando', 'consumo', 'trocas')][string[]]$Fase = @('abertura', 'rolagem', 'tocando'))
$destino = '/data/local/tmp/medir-celular.sh'
$local = New-TemporaryFile
try {
    # O sh do Android não aceita CRLF.
    [IO.File]::WriteAllText($local, ([IO.File]::ReadAllText("$PSScriptRoot\medir-celular.sh") -replace "`r", ''))
    adb push $local $destino | Out-Null
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    foreach ($f in $Fase) { "== $f"; adb shell sh $destino $f }
} finally {
    Remove-Item $local
    adb shell rm -f $destino
}
