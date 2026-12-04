param(
  [Parameter(Mandatory = $true)][string]$DataDir,
  [int]$IntervalMs = 1500,
  [int]$Minutes = 20
)
# Silencia o áudio dos E2E: mute por sessão (WebView2) dos processos que usam a
# pasta de dados da suíte. O volume das preferências e o mixer do usuário ficam
# intactos; a sessão nasce muda e o mute morre junto com o app.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumeratorComObject { }

[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDeviceEnumerator {
  int NotImpl1();
  int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice ppDevice);
}

[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDevice {
  int Activate(ref Guid iid, int dwClsCtx, IntPtr pActivationParams, [MarshalAs(UnmanagedType.IUnknown)] out object ppInterface);
  int OpenPropertyStore(int stgmAccess, out IntPtr ppProperties);
  int GetId([MarshalAs(UnmanagedType.LPWStr)] out string ppstrId);
  int GetState(out int pdwState);
}

[ComImport, Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionManager2 {
  int NotImpl1();
  int NotImpl2();
  int GetSessionEnumerator(out IAudioSessionEnumerator SessionEnum);
}

[ComImport, Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionEnumerator {
  int GetCount(out int SessionCount);
  int GetSession(int SessionCount, out IAudioSessionControl Session);
}

[ComImport, Guid("F4B1A599-7266-4319-A8CA-E70ACB11E8CD"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionControl {
  int GetState(out int pRetVal);
  int GetDisplayName([MarshalAs(UnmanagedType.LPWStr)] out string pRetVal);
  int SetDisplayName([MarshalAs(UnmanagedType.LPWStr)] string Value, ref Guid EventContext);
  int GetIconPath([MarshalAs(UnmanagedType.LPWStr)] out string pRetVal);
  int SetIconPath([MarshalAs(UnmanagedType.LPWStr)] string Value, ref Guid EventContext);
  int GetGroupingParam(out Guid pRetVal);
  int SetGroupingParam(ref Guid Override, ref Guid EventContext);
  int RegisterAudioSessionNotification(IntPtr NewNotifications);
  int UnregisterAudioSessionNotification(IntPtr NewNotifications);
}

[ComImport, Guid("BFB7FF88-7239-4FC9-8FA2-07C950BE9C6D"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionControl2 {
  int NotImpl0();
  int NotImpl1();
  int NotImpl2();
  int NotImpl3();
  int NotImpl4();
  int NotImpl5();
  int NotImpl6();
  int NotImpl7();
  int NotImpl8();
  int GetSessionIdentifier([MarshalAs(UnmanagedType.LPWStr)] out string pRetVal);
  int GetSessionInstanceIdentifier([MarshalAs(UnmanagedType.LPWStr)] out string pRetVal);
  int GetProcessId(out uint pRetVal);
  int IsSystemSoundsSession();
  int SetDuckingPreference(bool optOut);
}

[ComImport, Guid("87CE5498-68D6-44E5-9215-6DA47EF883D8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ISimpleAudioVolume {
  int SetMasterVolume(float fLevel, ref Guid EventContext);
  int GetMasterVolume(out float pfLevel);
  int SetMute(bool bMute, ref Guid EventContext);
  int GetMute(out bool pbMute);
}

public class Mixer {
  public static List<string> MutePids(uint[] pids) {
    var done = new List<string>();
    var en = (IMMDeviceEnumerator)new MMDeviceEnumeratorComObject();
    IMMDevice dev;
    en.GetDefaultAudioEndpoint(0, 1, out dev);
    var iid = typeof(IAudioSessionManager2).GUID;
    object mgrObj;
    dev.Activate(ref iid, 1, IntPtr.Zero, out mgrObj);
    IAudioSessionEnumerator e;
    ((IAudioSessionManager2)mgrObj).GetSessionEnumerator(out e);
    int n; e.GetCount(out n);
    for (int i = 0; i < n; i++) {
      IAudioSessionControl ctl;
      if (e.GetSession(i, out ctl) != 0 || ctl == null) continue;
      var c2 = ctl as IAudioSessionControl2;
      var vol = ctl as ISimpleAudioVolume;
      if (c2 == null || vol == null) continue;
      uint pid; c2.GetProcessId(out pid);
      if (Array.IndexOf(pids, pid) < 0) continue;
      var g = Guid.Empty;
      vol.SetMasterVolume(0f, ref g);
      vol.SetMute(true, ref g);
      done.Add("pid=" + pid);
    }
    return done;
  }
}
'@

$deadline = (Get-Date).AddMinutes($Minutes)
$reported = @{}
while ((Get-Date) -lt $deadline) {
  # O filtro pela pasta de dados acha os processos do navegador; a sessão de
  # áudio é o serviço de áudio do WebView2, neto deles, e a linha de comando
  # dele não traz a pasta. Por isso a lista cresce pelos descendentes.
  $parent = @{}
  $pids = New-Object 'System.Collections.Generic.HashSet[uint32]'
  try {
    Get-CimInstance Win32_Process -ErrorAction Stop | ForEach-Object {
      $parent[[uint32]$_.ProcessId] = [uint32]$_.ParentProcessId
      if ($_.CommandLine -like ('*' + $DataDir + '*')) { [void]$pids.Add([uint32]$_.ProcessId) }
    }
  } catch {}
  $grew = $true
  while ($grew) {
    $grew = $false
    foreach ($k in @($parent.Keys)) {
      if ($pids.Contains([uint32]$parent[$k]) -and -not $pids.Contains([uint32]$k)) {
        [void]$pids.Add([uint32]$k); $grew = $true
      }
    }
  }
  if ($pids.Count -gt 0) {
    foreach ($m in [Mixer]::MutePids(@($pids))) {
      if (-not $reported.ContainsKey($m)) { $reported[$m] = 1; Write-Output "mute $m" }
    }
  }
  Start-Sleep -Milliseconds $IntervalMs
}
