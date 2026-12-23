param([int]$ProcessId, [ValidateSet("minimize", "restore")][string]$Action)
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
  delegate bool Each(IntPtr handle, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr data);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle, out uint process);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr handle, StringBuilder text, int size);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr handle);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr handle, int command);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr handle);
  public static IntPtr Find(uint process) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((handle, data) => {
      uint owner; GetWindowThreadProcessId(handle, out owner);
      var text = new StringBuilder(64); GetWindowText(handle, text, 64);
      if (owner == process && IsWindowVisible(handle) && text.ToString() == "YiMusic") { found = handle; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
'@
$handle = [Win]::Find($ProcessId)
[Win]::ShowWindow($handle, $(if ($Action -eq "minimize") { 6 } else { 9 })) | Out-Null
Start-Sleep -Milliseconds 300
"$([Win]::IsIconic($handle)) main=$((Get-Process -Id $ProcessId).MainWindowHandle -eq $handle)"
