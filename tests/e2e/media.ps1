param([string]$Title, [string]$Action = "")
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Runtime.WindowsRuntime
[Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType = WindowsRuntime] | Out-Null
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() |
  Where-Object { $_.Name -eq "AsTask" -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } |
  Select-Object -First 1
function Wait-Result($operation, $type) {
  $task = $asTask.MakeGenericMethod($type).Invoke($null, @($operation))
  $task.Wait(5000) | Out-Null
  $task.Result
}
$manager = Wait-Result ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager])
foreach ($session in $manager.GetSessions()) {
  $media = Wait-Result ($session.TryGetMediaPropertiesAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionMediaProperties])
  if ($media.Title -ne $Title) { continue }
  if ($Action -eq "pause") { Wait-Result ($session.TryPauseAsync()) ([bool]) | Out-Null }
  if ($Action -eq "next") { Wait-Result ($session.TrySkipNextAsync()) ([bool]) | Out-Null }
  $line = $session.GetTimelineProperties()
  @{ artist = $media.Artist; status = "$($session.GetPlaybackInfo().PlaybackStatus)"; seconds = $line.EndTime.TotalSeconds; cover = $null -ne $media.Thumbnail } | ConvertTo-Json -Compress
  exit 0
}
"null"
