<#
.SYNOPSIS
  Maps SnapToCursor's WebView2 renderer processes to its windows, on Windows.

.DESCRIPTION
  ./win-map-renderers.ps1 -Exe <path to snaptocursor.exe> -OutDir <dir>

  WebView2 gives no per-window renderer pid that works here, so this starts the exe with
  SNAPTOCURSOR_PERF_PIDS=1 (src/perf_pids.rs logs `perf-pids failed <window>` when a window's
  renderer ends), waits 30 s like S1, then ends the renderers one at a time and reads which
  window reported it. Renderers are named by --renderer-client-id, as in summarize.mjs; it is
  given in creation order, which was the same in every run. Prints and writes
  <dir>/renderer-map.csv. The app's pages are dead afterwards: it quits the app at the end.
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $OutDir
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $OutDir | Out-Null
$log = Join-Path $OutDir 'map-app.log'
$others = Get-CimInstance Win32_Process -Filter "Name='snaptocursor.exe'" | Where-Object { $_.CommandLine -notmatch '--mcp-stdio' }
if ($others) { throw 'another SnapToCursor is running: quit it first' }

$env:SNAPTOCURSOR_PERF_PIDS = '1'
$p = Start-Process $Exe -PassThru -RedirectStandardError $log -RedirectStandardOutput (Join-Path $OutDir 'map-app.out')
Start-Sleep 30

function Children($id) { Get-CimInstance Win32_Process -Filter "ParentProcessId=$id" }
$browser = Children $p.Id | Where-Object Name -eq 'msedgewebview2.exe' | Select-Object -First 1
$renderers = Children $browser.ProcessId | Where-Object { $_.CommandLine -match '--type=renderer' -and $_.CommandLine -notmatch '--extension-process' } |
  Sort-Object { [int]([regex]::Match($_.CommandLine, '--renderer-client-id=(\d+)').Groups[1].Value) }

$rows = foreach ($r in $renderers) {
  $id = [regex]::Match($r.CommandLine, '--renderer-client-id=(\d+)').Groups[1].Value
  $before = @(Select-String -Path $log -Pattern '^perf-pids failed ').Count
  Stop-Process -Id $r.ProcessId -Force
  Start-Sleep 3
  $failed = @(Select-String -Path $log -Pattern '^perf-pids failed (\S+)' | Select-Object -Skip $before |
    ForEach-Object { $_.Matches[0].Groups[1].Value })
  [pscustomobject]@{ renderer = "renderer #$id"; pid = $r.ProcessId; windows = ($failed -join ' ') }
}
$rows | Format-Table -AutoSize | Out-String | Write-Host
$rows | Export-Csv (Join-Path $OutDir 'renderer-map.csv') -NoTypeInformation -Encoding utf8
Stop-Process -Id $p.Id -Force
