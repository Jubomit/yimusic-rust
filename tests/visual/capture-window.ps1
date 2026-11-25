# Abre um app, posiciona a janela principal em 1380x880 e captura com PrintWindow (inclui conteúdo do Chromium).
# Uso: capture-window.ps1 -Exe <caminho> -Out <png> [-Wait 10] [-Env "K=V;K2=V2"] [-Close]
param([string]$Exe, [string]$Out, [int]$Wait = 10, [string]$Env = "", [switch]$Close, [int]$W = 1380, [int]$H = 880)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint f);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  public struct RECT { public int L, T, R, B; }
}
"@
foreach ($pair in ($Env -split ";")) { if ($pair -match "^(.+?)=(.*)$") { [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2], "Process") } }
$p = Start-Process -FilePath $Exe -PassThru
$deadline = (Get-Date).AddSeconds(40)
$hwnd = [IntPtr]::Zero
while ((Get-Date) -lt $deadline) {
  Start-Sleep -Milliseconds 500
  $cand = Get-Process -Id $p.Id -ErrorAction SilentlyContinue
  if ($cand -and $cand.MainWindowHandle -ne [IntPtr]::Zero -and $cand.MainWindowTitle) { $hwnd = $cand.MainWindowHandle; break }
}
if ($hwnd -eq [IntPtr]::Zero) { "sem janela"; exit 1 }
[Win]::ShowWindow($hwnd, 9) | Out-Null
$dpi = [Win]::GetDpiForWindow($hwnd)
$scale = $dpi / 96.0
[Win]::SetWindowPos($hwnd, [IntPtr]::Zero, 40, 40, [int]($W * $scale), [int]($H * $scale), 0x0040) | Out-Null
Start-Sleep -Seconds $Wait
$r = New-Object Win+RECT
[Win]::GetWindowRect($hwnd, [ref]$r) | Out-Null
$bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $g.GetHdc()
[Win]::PrintWindow($hwnd, $hdc, 2) | Out-Null
$g.ReleaseHdc($hdc); $g.Dispose()
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
"capturado $Out dpi=$dpi tamanho=$($r.R - $r.L)x$($r.B - $r.T)"
if ($Close) {
  $proc = Get-Process -Id $p.Id -ErrorAction SilentlyContinue
  if ($proc) { $proc.CloseMainWindow() | Out-Null; Start-Sleep -Seconds 3 }
  $proc = Get-Process -Id $p.Id -ErrorAction SilentlyContinue
  if ($proc) { Stop-Process -Id $p.Id; "encerrado à força (estava na bandeja)" } else { "fechado" }
}
