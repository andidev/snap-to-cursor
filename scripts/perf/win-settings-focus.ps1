<#
.SYNOPSIS
  Windows: does Settings come to the front, with the keyboard, when another app is in front?
  Opens it 3 times by a second launch and 3 times from the tray menu, closing it in between.

.DESCRIPTION
  ./win-settings-focus.ps1 -Exe <snaptocursor.exe> -OutDir <dir>

  Notepad is the other app; it is put in front with a real click on its title bar (a window
  started from a script isn't allowed to take the front). The tray icon is found with UI
  Automation, in the taskbar or in its overflow. Same input rules as win-baseline.ps1.
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $OutDir
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'win-input.ps1')
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace PerfFocus -Name W -MemberDefinition @'
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
public struct RECT { public int L, T, R, B; }
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr h, out RECT r);
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] public static extern int GetWindowText(System.IntPtr h, System.Text.StringBuilder s, int n);
public static string FrontTitle() { var t = new System.Text.StringBuilder(256); GetWindowText(GetForegroundWindow(), t, 256); return t.ToString(); }
'@
New-Item -ItemType Directory -Force $OutDir | Out-Null
$others = Get-CimInstance Win32_Process -Filter "Name='snaptocursor.exe'" | Where-Object { $_.CommandLine -notmatch '--mcp-stdio' }
if ($others) { throw 'another SnapToCursor is running: quit it first' }
$env:SNAPTOCURSOR_PERF_PIDS = '1'
$app = Start-Process $Exe -PassThru -RedirectStandardError (Join-Path $OutDir 'focus-app.log') -RedirectStandardOutput (Join-Path $OutDir 'focus-app.out')
Start-Sleep 15
Start-Process notepad; Start-Sleep 3
# Windows 11's notepad.exe hands over to the Store app and exits: take the newest Notepad window.
$np = Get-Process notepad | Where-Object MainWindowHandle -ne 0 | Sort-Object StartTime | Select-Object -Last 1
$npWin = $np.MainWindowHandle

function Click([int]$x, [int]$y) { [PerfInput]::Drag($x, $y, $x, $y, 1) }   # press and release in place
function NotepadToFront {
  $r = New-Object PerfFocus.W+RECT; [PerfFocus.W]::GetWindowRect($npWin, [ref]$r) | Out-Null
  Click ([int](($r.L + $r.R) / 2)) ($r.T + 12); Start-Sleep 1
  [PerfFocus.W]::FrontTitle()
}
function Report($how, $i, $before) {
  Start-Sleep 3
  $fg = [PerfInput]::ForegroundPid()
  [pscustomobject]@{ route = $how; try = $i; front_before = $before; front_after = [PerfFocus.W]::FrontTitle(); settings_in_front = ($fg -eq $app.Id) }
  [PerfInput]::CloseWindow('SnapToCursor Settings') | Out-Null; Start-Sleep 2
}
function TrayIcon {
  $root = [System.Windows.Automation.AutomationElement]::RootElement
  $cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ClassNameProperty, 'Shell_TrayWnd')
  $tray = $root.FindFirst([System.Windows.Automation.TreeScope]::Children, $cond)
  $all = $tray.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($e in $all) { if ($e.Current.Name -match 'SnapToCursor') { return $e } }
  # The overflow: open it, then look in its window.
  foreach ($e in $all) {
    if ($e.Current.Name -match 'hidden icons|Show hidden') {
      $r = $e.Current.BoundingRectangle
      Click ([int]($r.X + $r.Width / 2)) ([int]($r.Y + $r.Height / 2)); Start-Sleep 1
      $all2 = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)))
      foreach ($b in $all2) { if ($b.Current.Name -match 'SnapToCursor') { return $b } }
    }
  }
  $null
}

$rows = @()
foreach ($i in 1..3) {
  $before = NotepadToFront
  Start-Process $Exe
  $rows += Report 'second launch' $i $before
}
foreach ($i in 1..3) {
  $before = NotepadToFront
  $icon = TrayIcon
  if (-not $icon) { $rows += [pscustomobject]@{ route = 'tray'; try = $i; front_before = $before; front_after = 'tray icon not found'; settings_in_front = $null }; continue }
  $r = $icon.Current.BoundingRectangle
  Click ([int]($r.X + $r.Width / 2)) ([int]($r.Y + $r.Height / 2)); Start-Sleep 1.5   # left click opens the menu
  $menu = $null
  $items = [System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::MenuItem)))
  foreach ($m in $items) { if ($m.Current.Name -match '^Settings') { $menu = $m; break } }
  if (-not $menu) {
    Send-Key 'Escape'
    $rows += [pscustomobject]@{ route = 'tray'; try = $i; front_before = $before; front_after = "no Settings item (items: $(($items | ForEach-Object { $_.Current.Name }) -join ' | '))"; settings_in_front = $null }
    continue
  }
  $mr = $menu.Current.BoundingRectangle
  Click ([int]($mr.X + $mr.Width / 2)) ([int]($mr.Y + $mr.Height / 2))
  $rows += Report 'tray menu' $i $before
}
Stop-Process -Id $app.Id -Force   # Notepad stays open: it may hold unsaved tabs
$rows | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
$rows | Export-Csv (Join-Path $OutDir 'settings-focus.csv') -NoTypeInformation -Encoding utf8
Select-String -Path (Join-Path $OutDir 'focus-app.log') -Pattern 'perf-open' | ForEach-Object { Write-Host $_.Line }
