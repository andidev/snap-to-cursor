<#
.SYNOPSIS
  Windows: does a recording keep colours? Shows a full-screen chart of 18 patches (6×3), records
  the whole display, takes a GDI screenshot mid-recording (ground truth), then decodes a frame of
  the take with headless Edge (scripts/perf/win-colour-frame.html) and compares 30×30 patch
  averages.

.DESCRIPTION
  ./win-colour-check.ps1 -Exe <snaptocursor.exe> -OutDir <dir> -Label <name>
  Writes <Label>-colour.csv (per patch: expected, screenshot, decoded, max |d|), <Label>.log,
  <Label>-screenshot.png, and prints the take's path. Same input rules as win-rec-profile.ps1.
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $OutDir,
  [Parameter(Mandatory)] [string] $Label,
  [string] $Edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'win-input.ps1')
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
function Log($m) { Write-Host "${Label}: $m" }
$others = Get-CimInstance Win32_Process -Filter "Name='snaptocursor.exe'" | Where-Object { $_.CommandLine -notmatch '--mcp-stdio' }
if ($others) { throw 'another SnapToCursor is running: quit it first' }

$colours = '#ff0000','#00ff00','#0000ff','#00ffff','#ff00ff','#ffff00','#c0392b','#27ae60','#2980b9','#8e44ad','#f39c12','#e0ac69','#000000','#404040','#808080','#c0c0c0','#ffffff','#1abc9c'

# The chart: a borderless DPI-aware window over the whole primary display, 6 columns × 3 rows.
$chart = Join-Path $OutDir 'colour-chart.ps1'
@"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Dpi -Name W -MemberDefinition '[System.Runtime.InteropServices.DllImport(\"user32.dll\")] public static extern bool SetProcessDPIAware();'
[Dpi.W]::SetProcessDPIAware() | Out-Null
`$c = '$($colours -join ',')'.Split(',')
`$b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
`$f = New-Object Windows.Forms.Form; `$f.Text = 'perf-colour-chart'; `$f.FormBorderStyle = 'None'; `$f.StartPosition = 'Manual'; `$f.Bounds = `$b
`$f.Add_Paint({ param(`$s, `$e) `$w = `$f.ClientSize.Width; `$h = `$f.ClientSize.Height
  for (`$i = 0; `$i -lt 18; `$i++) { `$x0 = [int](`$w * (`$i % 6) / 6); `$x1 = [int](`$w * (`$i % 6 + 1) / 6); `$y0 = [int](`$h * [math]::Floor(`$i / 6) / 3); `$y1 = [int](`$h * ([math]::Floor(`$i / 6) + 1) / 3)
    `$br = New-Object Drawing.SolidBrush ([Drawing.ColorTranslator]::FromHtml(`$c[`$i])); `$e.Graphics.FillRectangle(`$br, `$x0, `$y0, `$x1 - `$x0, `$y1 - `$y0); `$br.Dispose() } })
[Windows.Forms.Application]::Run(`$f)
"@ | Set-Content $chart -Encoding utf8

Add-Type -AssemblyName System.Drawing
Add-Type -Namespace PerfCol -Name W -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
'@
[PerfCol.W]::SetProcessDPIAware() | Out-Null
$W = [PerfCol.W]::GetSystemMetrics(0); $H = [PerfCol.W]::GetSystemMetrics(1)

function PatchAverages([Drawing.Bitmap]$bmp) {
  $w = $bmp.Width; $h = $bmp.Height
  for ($i = 0; $i -lt 18; $i++) {
    $cx = [int]($w * (($i % 6) + 0.5) / 6); $cy = [int]($h * ([math]::Floor($i / 6) + 0.5) / 3)
    $r = 0; $g = 0; $b = 0
    for ($y = $cy - 15; $y -lt $cy + 15; $y++) { for ($x = $cx - 15; $x -lt $cx + 15; $x++) { $p = $bmp.GetPixel($x, $y); $r += $p.R; $g += $p.G; $b += $p.B } }
    ,@([math]::Round($r / 900, 1), [math]::Round($g / 900, 1), [math]::Round($b / 900, 1))
  }
}

$capDir = Join-Path $env:LOCALAPPDATA 'dev.andidev.snaptocursor\captures'
$before = @(Get-ChildItem $capDir -Directory -Filter 'rec_*' -EA SilentlyContinue | ForEach-Object Name)
$log = Join-Path $OutDir "$Label.log"
$env:SNAPTOCURSOR_PERF_REC = '1'
$p = Start-Process $Exe -PassThru -RedirectStandardError $log -RedirectStandardOutput (Join-Path $OutDir "$Label.out")
$script:AppPid = $p.Id
Start-Sleep 20
$form = Start-Process powershell -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $chart -PassThru; Start-Sleep 3
function KeyToApp($k) {
  if ([PerfInput]::ForegroundPid() -ne $script:AppPid -and -not [PerfInput]::ToFront([uint32]$script:AppPid)) { throw "front window is not SnapToCursor: stopping" }
  Send-Key $k
}
try {
  # The pointer waits in the middle (a patch border, not a patch centre), as in win-rec-profile.ps1.
  $CX = [int]([PerfInput]::ScreenW() / 2); $CY = [int]([PerfInput]::ScreenH() / 2)
  Move-Mouse $CX $CY
  Send-Chord 'Alt+Shift+1'; Start-Sleep 4
  Log "after Alt+Shift+1: front pid $([PerfInput]::ForegroundPid()) (app $script:AppPid, chart $($form.Id))"
  KeyToApp 'F'; Start-Sleep 4
  Log "after F: front pid $([PerfInput]::ForegroundPid())"
  KeyToApp 'Enter'; Start-Sleep 1
  $capNow = @(Get-ChildItem $capDir -Directory -Filter 'rec_*' -EA SilentlyContinue | Where-Object { $before -notcontains $_.Name })
  Log "recording (new take folders: $($capNow.Count))"
  Start-Sleep 4
  $shot = New-Object Drawing.Bitmap $W, $H
  $gr = [Drawing.Graphics]::FromImage($shot); $gr.CopyFromScreen(0, 0, 0, 0, $shot.Size); $gr.Dispose()
  $shot.Save((Join-Path $OutDir "$Label-screenshot.png"), [Drawing.Imaging.ImageFormat]::Png)
  # Over 10 s, and no Esc in the video editor: a take of 10 s or less is discarded by Esc there.
  Start-Sleep 10
  Log 'stopping'
  Send-Chord 'Alt+Shift+1'; Start-Sleep 8
} finally {
  Stop-Process -Id $script:AppPid -Force -EA SilentlyContinue
  Stop-Process -Id $form.Id -Force -EA SilentlyContinue
}
Start-Sleep 2
$new = Get-ChildItem $capDir -Directory -Filter 'rec_*' | Where-Object { $before -notcontains $_.Name } | Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $new) { throw 'no new take found' }
$take = Join-Path $new.FullName 'take.mp4'
Log "take $take"

# Decode the frame 4 s in (the screenshot was at ~5 s after Enter) with headless Edge.
$page = Join-Path $PSScriptRoot 'win-colour-frame.html'
Copy-Item $take (Join-Path $OutDir "$Label-take.mp4") -Force
$url = 'file:///' + ((Join-Path $OutDir 'colour-frame.html') -replace '\\', '/')
Copy-Item $page (Join-Path $OutDir 'colour-frame.html') -Force
$url = $url + "?v=$Label-take.mp4&t=4"
$prof = Join-Path $env:TEMP "perf-edge-$PID"
# Through cmd: Edge writes harmless errors to stderr, which PowerShell 5.1 would turn into a stop.
$dom = cmd /c "`"$Edge`" --headless=new --disable-extensions --no-first-run `"--user-data-dir=$prof`" --allow-file-access-from-files --virtual-time-budget=20000 --dump-dom `"$url`" 2>nul" | Out-String
Remove-Item $prof -Recurse -Force -EA SilentlyContinue
Remove-Item (Join-Path $OutDir "$Label-take.mp4") -Force
if ($dom -notmatch '<pre id="out">([^<]*)</pre>') { throw "Edge did not decode the frame: $dom" }
$dec = $Matches[1].Trim() | ConvertFrom-Json
if ($dec.error) { throw "decode error: $($dec.error)" }
$sc = @(PatchAverages $shot)
$rows = for ($i = 0; $i -lt 18; $i++) {
  $exp = [Drawing.ColorTranslator]::FromHtml($colours[$i]); $d = $dec.patches[$i]; $s = $sc[$i]
  $dmax = [math]::Max([math]::Max([math]::Abs($d[0] - $s[0]), [math]::Abs($d[1] - $s[1])), [math]::Abs($d[2] - $s[2]))
  [pscustomobject]@{ label = $Label; patch = $colours[$i]; screenshot = ($s -join ','); decoded = ($d -join ','); max_abs_d = [math]::Round($dmax, 1); screenshot_vs_expected = [math]::Max([math]::Max([math]::Abs($s[0] - $exp.R), [math]::Abs($s[1] - $exp.G)), [math]::Abs($s[2] - $exp.B)) }
}
$rows | Export-Csv (Join-Path $OutDir "$Label-colour.csv") -NoTypeInformation -Encoding utf8
$rows | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
Log ("frame {0}x{1} at {2}s; max |d| {3}, mean of per-patch max {4}" -f $dec.w, $dec.h, $dec.t, ($rows | Measure-Object max_abs_d -Maximum).Maximum, [math]::Round(($rows | Measure-Object max_abs_d -Average).Average, 2))
