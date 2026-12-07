<#
.SYNOPSIS
  Windows: where SnapToCursor's CPU goes while recording. Per thread (name, start module)
  and per process, over a 20 s window of a recording, plus the app's own stage timings
  (SNAPTOCURSOR_PERF_REC=1, printed as perf-rec lines).

.DESCRIPTION
  ./win-rec-profile.ps1 -Exe <snaptocursor.exe> -OutDir <dir> -Label <name> [-Area] [-Motion]

  -Area     records an 800×500 (logical) area in the middle instead of the whole display.
  -Motion   moves the pointer in a circle the whole time (no clicks), so every frame changes;
            without it the screen is still, as in the baseline's S5.
  Needs no other SnapToCursor running (shared shortcuts). Same input rules as win-baseline.ps1.
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $OutDir,
  [Parameter(Mandatory)] [string] $Label,
  [switch] $Area,
  [switch] $Motion,
  [int] $Window = 20
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'win-input.ps1')
if (-not ('PerfThreads' -as [type])) {
  Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class PerfThreads {
  [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr h, out IntPtr desc);
  [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr p);
  [DllImport("ntdll.dll")] static extern int NtQueryInformationThread(IntPtr h, int cls, out IntPtr info, int len, IntPtr ret);
  public static string Name(uint id) {
    IntPtr h = OpenThread(0x1000, false, id); if (h == IntPtr.Zero) return "";
    try { IntPtr d; if (GetThreadDescription(h, out d) < 0 || d == IntPtr.Zero) return ""; string s = Marshal.PtrToStringUni(d); LocalFree(d); return s; }
    finally { CloseHandle(h); }
  }
  public static long Start(uint id) {
    IntPtr h = OpenThread(0x0040, false, id); if (h == IntPtr.Zero) return 0;
    try { IntPtr a; return NtQueryInformationThread(h, 9, out a, IntPtr.Size, IntPtr.Zero) == 0 ? a.ToInt64() : 0; }
    finally { CloseHandle(h); }
  }
}
'@
}
New-Item -ItemType Directory -Force $OutDir | Out-Null
function Log($m) { Write-Host "${Label}: $m" }
$others = Get-CimInstance Win32_Process -Filter "Name='snaptocursor.exe'" | Where-Object { $_.CommandLine -notmatch '--mcp-stdio' }
if ($others) { throw 'another SnapToCursor is running: quit it first' }

$env:SNAPTOCURSOR_PERF_REC = '1'
$log = Join-Path $OutDir "$Label.log"
$p = Start-Process $Exe -PassThru -RedirectStandardError $log -RedirectStandardOutput (Join-Path $OutDir "$Label.out")
$script:AppPid = $p.Id
Start-Sleep 20

function KeyToApp($k) {
  if ([PerfInput]::ForegroundPid() -ne $script:AppPid -and -not [PerfInput]::ToFront([uint32]$script:AppPid)) { throw "front window is not SnapToCursor: stopping" }
  Send-Key $k
}
$s = [PerfInput]::Scale(); function P([double]$v) { [int][math]::Round($v * $s) }
$CX = [int]([PerfInput]::ScreenW() / 2); $CY = [int]([PerfInput]::ScreenH() / 2)

Move-Mouse $CX $CY; Send-Chord 'Alt+Shift+1'; Start-Sleep 4
if ($Area) {
  Send-Drag ($CX - (P 400)) ($CY - (P 250)) ($CX + (P 400)) ($CY + (P 250)); Start-Sleep 3
} else { KeyToApp 'F'; Start-Sleep 4 }
KeyToApp 'Enter'
Log 'recording'
Start-Sleep 6

function Modules {
  $m = @(); foreach ($x in (Get-Process -Id $script:AppPid).Modules) { $m += [pscustomobject]@{ Name = $x.ModuleName; Base = $x.BaseAddress.ToInt64(); End = $x.BaseAddress.ToInt64() + $x.ModuleMemorySize } }; $m
}
function Tree {
  $all = Get-CimInstance Win32_Process
  $ids = @($script:AppPid); $grow = $true
  while ($grow) { $grow = $false; foreach ($q in $all) { if ($ids -contains $q.ParentProcessId -and $ids -notcontains $q.ProcessId) { $ids += $q.ProcessId; $grow = $true } } }
  $ids
}
function Snap {
  $t = @{}
  foreach ($th in (Get-Process -Id $script:AppPid).Threads) { try { $t[$th.Id] = $th.TotalProcessorTime.TotalMilliseconds } catch {} }
  $procs = @{}
  foreach ($id in Tree) { $q = Get-Process -Id $id -EA SilentlyContinue; if ($q) { $procs[$id] = @{ ms = $q.TotalProcessorTime.TotalMilliseconds; name = $q.ProcessName } } }
  @{ at = [DateTime]::UtcNow; threads = $t; procs = $procs }
}
$mods = Modules
$a = Snap
$end = (Get-Date).AddSeconds($Window); $i = 0
while ((Get-Date) -lt $end) {
  if ($Motion) {
    $i++; $ang = $i * 0.08
    Move-Mouse ($CX + [int](300 * [math]::Cos($ang))) ($CY + [int](200 * [math]::Sin($ang)))
    Start-Sleep -Milliseconds 16
  } else { Start-Sleep -Milliseconds 500 }
}
$b = Snap
$secs = ($b.at - $a.at).TotalSeconds

$rows = foreach ($id in $b.threads.Keys) {
  $d = $b.threads[$id] - ($(if ($a.threads.ContainsKey($id)) { $a.threads[$id] } else { 0 }))
  if ($d -le 0) { continue }
  $start = [PerfThreads]::Start([uint32]$id)
  $mod = ($mods | Where-Object { $start -ge $_.Base -and $start -lt $_.End } | Select-Object -First 1).Name
  [pscustomobject]@{ label = $Label; tid = $id; name = [PerfThreads]::Name([uint32]$id); start_module = $mod; cpu_pct = [math]::Round($d / $secs / 10, 1) }
}
$rows = $rows | Sort-Object cpu_pct -Descending
$rows | Export-Csv (Join-Path $OutDir "$Label-threads.csv") -NoTypeInformation -Encoding utf8
$prows = foreach ($id in $b.procs.Keys) {
  if (-not $a.procs.ContainsKey($id)) { continue }
  [pscustomobject]@{ label = $Label; pid = $id; name = $b.procs[$id].name; cpu_pct = [math]::Round(($b.procs[$id].ms - $a.procs[$id].ms) / $secs / 10, 1) }
}
$prows = $prows | Sort-Object cpu_pct -Descending
$prows | Export-Csv (Join-Path $OutDir "$Label-procs.csv") -NoTypeInformation -Encoding utf8
$rows | Select-Object -First 15 | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
$prows | Format-Table -AutoSize | Out-String -Width 200 | Write-Host

Log 'stopping'
Send-Chord 'Alt+Shift+1'; Start-Sleep 8
if ([PerfInput]::ForegroundPid() -eq $script:AppPid) { Send-Key 'Escape'; Start-Sleep 2 }
Stop-Process -Id $script:AppPid -Force; Start-Sleep 2
Select-String -Path $log -Pattern 'perf-rec' | ForEach-Object { $_.Line } | Write-Host
