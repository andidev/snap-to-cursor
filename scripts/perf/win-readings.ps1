<#
.SYNOPSIS
  One memory + CPU reading of every SnapToCursor process on Windows (perf baseline method).

.DESCRIPTION
  Finds snaptocursor.exe (optionally only the one at -ExePath), walks its process tree with
  Win32_Process.ParentProcessId (the msedgewebview2.exe browser is a child of the app; its
  renderer, GPU and utility processes are children of that browser), and records:

  - memory, taken at the END of the CPU window (as the Mac script does): PrivateMemorySize64
    (private bytes) and WorkingSet64, summed per process group (a process gone by then: 0);
  - CPU over -Seconds (default 10): TotalProcessorTime delta / wall time, in percent of ONE
    logical core (100 = one core busy, as Activity Monitor and top show it). A process that
    exits during the window counts up to its last sample; one that starts during it is ignored.

  Groups: main (snaptocursor.exe), wv-browser, wv-renderer, wv-gpu, wv-utility (network,
  storage, audio...), wv-crashpad, other; plus "all". The WebView2 group comes from the
  process's --type= argument (none = the browser process).

  Prints a table and the app's visible top-level windows, appends one CSV row per group to
  -Csv and one row per process (pid, group, memory, CPU, full command line) to -ProcCsv.

.EXAMPLE
  ./win-readings.ps1 -Scenario S1 -Run 1 -Csv out.csv
#>
param(
  [Parameter(Mandatory)] [string] $Scenario,
  [int] $Run = 1,
  [int] $Seconds = 10,
  [string] $Csv,
  [string] $ProcCsv,
  [string] $ExePath
)

$ErrorActionPreference = 'Stop'

function Get-AppTree {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, ExecutablePath, CommandLine
  $roots = $all | Where-Object { $_.Name -eq 'snaptocursor.exe' }
  if ($ExePath) { $roots = $roots | Where-Object { $_.ExecutablePath -eq $ExePath } }
  # The --mcp-stdio shim is a separate snaptocursor.exe started by an MCP client: not the app.
  $roots = @($roots | Where-Object { $_.CommandLine -notmatch '--mcp-stdio' })
  if ($roots.Count -ne 1) { throw "expected 1 running app process, found $($roots.Count)" }
  $byParent = $all | Group-Object ParentProcessId -AsHashTable -AsString
  $out = New-Object System.Collections.Generic.List[object]
  $queue = New-Object System.Collections.Queue
  $queue.Enqueue($roots[0])
  while ($queue.Count) {
    $p = $queue.Dequeue()
    $out.Add($p)
    $kids = $byParent["$($p.ProcessId)"]
    if ($kids) { foreach ($k in $kids) { if ($k.ProcessId -ne $p.ProcessId) { $queue.Enqueue($k) } } }
  }
  $out
}

function Get-Group($p) {
  if ($p.Name -eq 'snaptocursor.exe') { return 'main' }
  if ($p.Name -ne 'msedgewebview2.exe') { return 'other' }
  if ($p.CommandLine -match '--type=([\w-]+)') {
    switch ($Matches[1]) {
      'renderer' { return 'wv-renderer' }
      'gpu-process' { return 'wv-gpu' }
      'utility' { return 'wv-utility' }
      'crashpad-handler' { return 'wv-crashpad' }
      default { return "wv-$($Matches[1])" }
    }
  }
  'wv-browser'
}

$tree = Get-AppTree
$procs = @{}
foreach ($p in $tree) {
  try { $procs[$p.ProcessId] = [pscustomobject]@{ Info = $p; Proc = (Get-Process -Id $p.ProcessId); Group = (Get-Group $p) } } catch {}
}

# The CPU start sample; memory and the CPU end sample come after the window (as on the Mac).
$sw = [Diagnostics.Stopwatch]::StartNew()
foreach ($e in $procs.Values) {
  $e.Proc.Refresh()
  $e | Add-Member Cpu0 $e.Proc.TotalProcessorTime.TotalMilliseconds
  $e | Add-Member Cpu1 $e.Cpu0
  $e | Add-Member Private 0
  $e | Add-Member WS 0
}
Start-Sleep -Seconds $Seconds
foreach ($e in $procs.Values) {
  try {
    $e.Proc.Refresh()
    if (-not $e.Proc.HasExited) {
      $e.Cpu1 = $e.Proc.TotalProcessorTime.TotalMilliseconds
      $e.Private = $e.Proc.PrivateMemorySize64
      $e.WS = $e.Proc.WorkingSet64
    }
  } catch {}
}
$wallMs = $sw.Elapsed.TotalMilliseconds

$stamp = (Get-Date).ToString('s')
$rows = foreach ($g in ($procs.Values | Group-Object Group) + [pscustomobject]@{ Name = 'all'; Group = $procs.Values }) {
  [pscustomobject]@{
    time       = $stamp
    scenario   = $Scenario
    run        = $Run
    group      = $g.Name
    procs      = @($g.Group).Count
    private_mb = [math]::Round((($g.Group | Measure-Object Private -Sum).Sum) / 1MB, 1)
    ws_mb      = [math]::Round((($g.Group | Measure-Object WS -Sum).Sum) / 1MB, 1)
    cpu_pct    = [math]::Round(((($g.Group | ForEach-Object { $_.Cpu1 - $_.Cpu0 }) | Measure-Object -Sum).Sum) / $wallMs * 100, 2)
  }
}
$webviews = @($procs.Values | Where-Object { $_.Info.Name -eq 'msedgewebview2.exe' }).Count
$rows | Format-Table -AutoSize | Out-String | Write-Host
Write-Host "webview processes: $webviews"
if ($Csv) {
  $rows | Add-Member -PassThru webview_procs $webviews | Export-Csv -Path $Csv -Append -NoTypeInformation
}
# One row per process, with its command line, so a renderer can be told apart across readings.
if ($ProcCsv) {
  $procs.Values | Sort-Object { $_.Info.ProcessId } | ForEach-Object {
    [pscustomobject]@{
      time       = $stamp
      scenario   = $Scenario
      run        = $Run
      pid        = $_.Info.ProcessId
      ppid       = $_.Info.ParentProcessId
      name       = $_.Info.Name
      group      = $_.Group
      private_mb = [math]::Round($_.Private / 1MB, 1)
      ws_mb      = [math]::Round($_.WS / 1MB, 1)
      cpu_pct    = [math]::Round(($_.Cpu1 - $_.Cpu0) / $wallMs * 100, 2)
      cmdline    = $_.Info.CommandLine
    }
  } | Export-Csv -Path $ProcCsv -Append -NoTypeInformation
}
# Visible top-level windows of the app process (what is on screen), for the log.
if (-not ('PerfWin' -as [type])) {
  Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class PerfWin {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  public static List<string> Visible(uint pid) {
    var r = new List<string>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && IsWindowVisible(h)) { var t = new StringBuilder(256); var c = new StringBuilder(256);
        GetWindowText(h, t, 256); GetClassName(h, c, 256); r.Add(c + " '" + t + "'"); }
      return true; }, IntPtr.Zero);
    return r;
  }
}
'@
}
$main = ($procs.Values | Where-Object Group -eq 'main' | Select-Object -First 1).Info.ProcessId
Write-Host ("visible windows: " + (([PerfWin]::Visible([uint32]$main)) -join '; '))
