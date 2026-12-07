<#
.SYNOPSIS
  Windows: does the picker take the foreground every time it opens, when another app had it?
  A throwaway text box window (perf-target) is in front; the picker opens and closes N times.

.DESCRIPTION
  ./win-picker-front.ps1 -Exe <snaptocursor.exe> -OutDir <dir> -Label <name> [-Times 4] [-Gap 2000]
  Set SNAPTOCURSOR_HIDE_EXPERIMENT before for the experiment build.
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $OutDir,
  [Parameter(Mandatory)] [string] $Label,
  [int] $Times = 4,
  [int] $Gap = 2000
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'win-input.ps1')
Add-Type -Namespace PerfFront -Name W -MemberDefinition @'
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
public struct RECT { public int L, T, R, B; }
public delegate bool EnumProc(System.IntPtr h, System.IntPtr p);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, System.IntPtr p);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint pid);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr h, out RECT r);
public static string Visible(uint pid) {
  var sb = new System.Text.StringBuilder();
  EnumWindows((h, p) => { uint wp; GetWindowThreadProcessId(h, out wp); if (wp == pid && IsWindowVisible(h)) { RECT r; GetWindowRect(h, out r); sb.Append((r.R - r.L) + "x" + (r.B - r.T) + " "); } return true; }, System.IntPtr.Zero);
  return sb.ToString().Trim();
}
'@
New-Item -ItemType Directory -Force $OutDir | Out-Null
$form = Join-Path $OutDir 'front-target.ps1'
@"
Add-Type -AssemblyName System.Windows.Forms
`$f = New-Object Windows.Forms.Form; `$f.Text = 'perf-target'; `$f.Width = 500; `$f.Height = 300; `$f.StartPosition = 'Manual'; `$f.Left = 100; `$f.Top = 100
`$t = New-Object Windows.Forms.TextBox; `$t.Multiline = `$true; `$t.Dock = 'Fill'; `$f.Controls.Add(`$t)
[Windows.Forms.Application]::Run(`$f)
"@ | Set-Content $form -Encoding utf8
$app = Start-Process $Exe -PassThru -RedirectStandardError (Join-Path $OutDir "$Label.log") -RedirectStandardOutput (Join-Path $OutDir "$Label.out")
Start-Sleep 18
$target = Start-Process powershell -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $form -PassThru; Start-Sleep 3
$CX = [int]([PerfInput]::ScreenW() / 2); $CY = [int]([PerfInput]::ScreenH() / 2)
$rows = @()
try {
  foreach ($i in 1..$Times) {
    $before = [PerfInput]::ForegroundPid()
    Move-Mouse $CX $CY; Send-Chord 'Alt+Shift+2'; Start-Sleep -Milliseconds 1500
    $front = [PerfInput]::ForegroundPid(); $vis = [PerfFront.W]::Visible([uint32]$app.Id)
    $who = if ($front -eq $app.Id) { 'picker' } elseif ($front -eq $target.Id) { 'perf-target' } else { "pid $front" }
    $rows += [pscustomobject]@{ label = $Label; open = $i; front_before = $(if ($before -eq $target.Id) { 'perf-target' } elseif ($before -eq $app.Id) { 'app' } else { "pid $before" }); front_after_1500ms = $who; picker_windows = $vis }
    if ($front -eq $app.Id) { Send-Key 'Escape' }
    elseif ([PerfInput]::ToFront([uint32]$app.Id)) { Send-Key 'Escape' }
    Start-Sleep -Milliseconds $Gap
  }
} finally { Stop-Process -Id $app.Id, $target.Id -Force -EA SilentlyContinue }
$rows | Export-Csv (Join-Path $OutDir "$Label.csv") -NoTypeInformation -Encoding utf8
$rows | Format-Table -AutoSize | Out-String -Width 200
