<#
.SYNOPSIS
  Opens and closes SnapToCursor's picker N times on Windows: the picker's own timings
  (the "shortcut->overlay visible" and "shortcut->frozen ready" lines) and its window's size when shown and
  after Esc, per hide experiment (src/hide_experiment.rs).

.DESCRIPTION
  ./win-picker-check.ps1 -Exe <snaptocursor.exe> -OutDir <dir> [-Experiment shrink] [-Times 10]

  Same input rules as win-baseline.ps1: no other SnapToCursor running, nobody using the PC.
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $OutDir,
  [string] $Experiment = '',
  [int] $Times = 10
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'win-input.ps1')
Add-Type -Namespace PerfCheck -Name W -MemberDefinition @'
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
public struct RECT { public int L, T, R, B; }
public delegate bool EnumProc(System.IntPtr h, System.IntPtr p);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, System.IntPtr p);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint pid);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr h, out RECT r);
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] public static extern int GetWindowText(System.IntPtr h, System.Text.StringBuilder s, int n);
public static string Visible(uint pid) {
  var sb = new System.Text.StringBuilder();
  EnumWindows((h, p) => {
    uint wp; GetWindowThreadProcessId(h, out wp);
    if (wp == pid && IsWindowVisible(h)) {
      var t = new System.Text.StringBuilder(256); GetWindowText(h, t, 256); RECT r; GetWindowRect(h, out r);
      sb.Append("[" + t + " " + (r.R - r.L) + "x" + (r.B - r.T) + "] ");
    }
    return true;
  }, System.IntPtr.Zero);
  return sb.ToString().Trim();
}
'@
New-Item -ItemType Directory -Force $OutDir | Out-Null
$name = if ($Experiment) { $Experiment -replace ',', '+' } else { 'none' }
$log = Join-Path $OutDir "picker-$name.log"
$others = Get-CimInstance Win32_Process -Filter "Name='snaptocursor.exe'" | Where-Object { $_.CommandLine -notmatch '--mcp-stdio' }
if ($others) { throw 'another SnapToCursor is running: quit it first' }

$env:SNAPTOCURSOR_HIDE_EXPERIMENT = $Experiment
$p = Start-Process $Exe -PassThru -RedirectStandardError $log -RedirectStandardOutput "$log.out"
Start-Sleep 20
$CX = [int]([PerfInput]::ScreenW() / 2); $CY = [int]([PerfInput]::ScreenH() / 2)
$rows = foreach ($i in 1..$Times) {
  Move-Mouse $CX $CY; Send-Chord 'Alt+Shift+2'; Start-Sleep 3
  $shown = [PerfCheck.W]::Visible([uint32]$p.Id)
  if ([PerfInput]::ForegroundPid() -ne $p.Id) { Stop-Process -Id $p.Id -Force; throw "picker not in front after show $i" }
  Send-Key 'Escape'; Start-Sleep 0.5
  $after05 = [PerfCheck.W]::Visible([uint32]$p.Id)
  Start-Sleep 2.5
  [pscustomobject]@{ i = $i; shown = $shown; after_esc_500ms = $after05; front_after = [PerfInput]::ForegroundPid() }
}
Stop-Process -Id $p.Id -Force; Start-Sleep 2
$rows | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
$t = Select-String -Path $log -Pattern 'shortcut.{1,3}(overlay visible|frozen ready) (\d+) ms' | ForEach-Object { [pscustomobject]@{ what = $_.Matches[0].Groups[1].Value; ms = [int]$_.Matches[0].Groups[2].Value } }
foreach ($g in ($t | Group-Object what)) {
  $v = $g.Group.ms | Sort-Object; $m = $v[[int][math]::Floor(($v.Count - 1) / 2)]
  Write-Host "$name $($g.Name): median $m ms, min $($v[0]), max $($v[-1]) (n=$($v.Count))"
}
