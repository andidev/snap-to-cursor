<#
.SYNOPSIS
  Measures SnapToCursor's memory and CPU on Windows across scenarios S1â€“S9
  (docs/perf/README.md), with the same steps and timings as scripts/perf/mac-baseline.sh.

.DESCRIPTION
  ./win-baseline.ps1 -Exe <path to snaptocursor.exe> -Run <n> -OutDir <dir>

  Needs an unlocked PC with nobody using it for about 20 minutes per run, and no other
  SnapToCursor running (they would share the shortcuts). Starts the exe, drives it with
  synthetic input (scripts/perf/win-input.ps1), and appends readings
  (scripts/perf/win-readings.ps1) to <dir>/groups.csv and <dir>/procs.csv. Keys that would do
  harm in another app (Esc, Enter, letters) are sent only while SnapToCursor is in front;
  otherwise the run stops. Mac sizes in points are used as logical pixels here (x DPI scale).
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [int] $Run,
  [Parameter(Mandatory)] [string] $OutDir,
  # The app's stderr (its timings; with SNAPTOCURSOR_PERF_PIDS set, which renderer serves which
  # window) goes to <OutDir>/app-run<n>.log, and each reading's time to <OutDir>/marks.csv.
  [switch] $AppLog,
  # S4 without the mouse: F takes the whole display into the editor, and no marks are drawn. For
  # when a window of another app covers the screen (a system prompt), where drags must not go.
  [switch] $NoDrag
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'win-input.ps1')
$read = Join-Path $PSScriptRoot 'win-readings.ps1'
New-Item -ItemType Directory -Force $OutDir | Out-Null
$csv = Join-Path $OutDir 'groups.csv'; $pcsv = Join-Path $OutDir 'procs.csv'

function Log($m) { Write-Host "run ${Run}: $m" }
$marks = Join-Path $OutDir 'marks.csv'
if ($AppLog -and -not (Test-Path $marks)) { 'run,scenario,utc' | Set-Content $marks -Encoding utf8 }
function Sample($label) { if ($AppLog) { "$Run,$label,$([DateTime]::UtcNow.ToString('HH:mm:ss'))" | Add-Content $marks -Encoding utf8 }; & $read -Scenario $label -Run $Run -Csv $csv -ProcCsv $pcsv -ExePath $Exe 6>&1 | Select-String 'visible windows|webview processes|\ball\b' | ForEach-Object { Log "$label $_" } }
# Keys go only to SnapToCursor. If another app took the front (Superwhisper did, while the
# full-display editor waited), its window is brought back first; with -Optional, a key with no
# SnapToCursor window left to take it is skipped.
function KeyToApp($k, [switch]$Optional) {
  if ([PerfInput]::ForegroundPid() -ne $script:AppPid) {
    $was = [PerfInput]::ForegroundPid()
    if ([PerfInput]::ToFront([uint32]$script:AppPid)) { Log "brought SnapToCursor back to the front (pid $was had it)" }
    elseif ($Optional) { return }
    else { throw "front window is pid $was, not SnapToCursor ($script:AppPid): stopping" }
  }
  Send-Key $k
}
# Drags only onto SnapToCursor's own windows (the picker, the editor), checked at both ends with
# the window under the point: never onto another app's.
Add-Type -Namespace PerfBase -Name W -MemberDefinition @"
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
public struct POINT { public int X, Y; }
[System.Runtime.InteropServices.DllImport("user32.dll")] static extern System.IntPtr WindowFromPoint(POINT p);
[System.Runtime.InteropServices.DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint pid);
public static uint PidAt(int x, int y) { var p = new POINT(); p.X = x; p.Y = y; uint pid; GetWindowThreadProcessId(WindowFromPoint(p), out pid); return pid; }
"@
function DragInApp($x1, $y1, $x2, $y2) {
  foreach ($pt in @(@($x1, $y1), @($x2, $y2))) {
    $at = [PerfBase.W]::PidAt($pt[0], $pt[1])
    if ($at -ne $script:AppPid) { throw "window at ($($pt[0]), $($pt[1])) is pid $at, not SnapToCursor: stopping before a drag" }
  }
  Send-Drag $x1 $y1 $x2 $y2
}
function Shortcut($digit) { Send-Chord "Alt+Shift+$digit" }   # Windows' default shortcuts
$s = [PerfInput]::Scale()
function P([double]$v) { [int][math]::Round($v * $s) }        # logical -> physical pixels
$CX = [int]([PerfInput]::ScreenW() / 2); $CY = [int]([PerfInput]::ScreenH() / 2)

Get-Process snaptocursor -EA SilentlyContinue | Where-Object Path -eq $Exe | Stop-Process -Force
$others = Get-CimInstance Win32_Process -Filter "Name='snaptocursor.exe'" | Where-Object { $_.CommandLine -notmatch '--mcp-stdio' }
if ($others) { throw 'another SnapToCursor is running: quit it first' }
Start-Sleep 3
Log "launching $Exe"
if ($AppLog) {
  Start-Process $Exe -RedirectStandardError (Join-Path $OutDir "app-run$Run.log") -RedirectStandardOutput (Join-Path $OutDir "app-run$Run.out")
} else { Start-Process $Exe }
Start-Sleep 2
$script:AppPid = (Get-Process snaptocursor | Where-Object Path -eq $Exe | Select-Object -First 1).Id
Start-Sleep 28
Sample S1_idle

Log 'S2: settings'
Start-Process $Exe            # a second instance shows Settings
Start-Sleep 10; Sample S2_settings
[PerfInput]::CloseWindow('SnapToCursor Settings') | Out-Null
Start-Sleep 10

function UseCycle([bool]$measure) {
  function MaybeSample($l) { if ($measure) { Sample $l } else { Start-Sleep 10 } }
  Log 'S3: picker'
  Move-Mouse $CX $CY; Shortcut 2; Start-Sleep 10; MaybeSample S3_picker

  Log 'S4: editor with 10 marks'
  if ($NoDrag) {
    KeyToApp 'F'; Start-Sleep 4
  } else {
    DragInApp ($CX - (P 400)) ($CY - (P 250)) ($CX + (P 400)) ($CY + (P 250)); Start-Sleep 4
    KeyToApp 'R'
    for ($i = 0; $i -le 9; $i++) {
      $x = $CX + (P (-300 + $i * 50)); $y = $CY + (P (-180 + ($i % 3) * 60))
      DragInApp $x $y ($x + (P 60)) ($y + (P 40))
    }
  }
  Start-Sleep 10; MaybeSample S4_editor
  KeyToApp 'Escape'; Start-Sleep 1; KeyToApp 'Escape' -Optional; Start-Sleep 1
  if ([PerfInput]::ForegroundPid() -eq $script:AppPid) { KeyToApp 'Escape' }
  Start-Sleep 10

  Log 'S5: recording the main display for 15 s+'
  Move-Mouse $CX $CY; Shortcut 1; Start-Sleep 4
  KeyToApp 'F'; Start-Sleep 4
  KeyToApp 'Enter'; Start-Sleep 3
  MaybeSample S5_recording
  Start-Sleep 2; Shortcut 1

  Log 'S6: video editor'
  Start-Sleep 10; MaybeSample S6_video_editor
  KeyToApp 'Escape'; Start-Sleep 2
  if ([PerfInput]::ForegroundPid() -eq $script:AppPid) { KeyToApp 'Escape' }
}

UseCycle $true

Log 'S7: back to idle'
Start-Sleep 60; Sample S7_idle_after

foreach ($c in 1..3) {
  Log "S8: cycle $c"
  UseCycle $false
  Start-Sleep 60; Sample "S8_after_cycle_$c"
}

Log 'S9: 5 minutes later'
Start-Sleep 300; Sample S9_late_idle

Log 'quitting'
Stop-Process -Id $script:AppPid -Force; Start-Sleep 3
