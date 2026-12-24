param([ValidateSet('abertura', 'rolagem', 'tocando', 'consumo', 'trocas')][string[]]$Fase = @('abertura', 'rolagem', 'tocando'))
$destino = '/data/local/tmp/medir-celular.sh'
$local = New-TemporaryFile
try {
    [IO.File]::WriteAllText($local, ([IO.File]::ReadAllText("$PSScriptRoot\medir-celular.sh") -replace "`r", ''))
    adb push $local $destino | Out-Null
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    foreach ($f in $Fase) { "== $f"; adb shell sh $destino $f }
} finally {
    Remove-Item $local
    adb shell rm -f $destino
}
