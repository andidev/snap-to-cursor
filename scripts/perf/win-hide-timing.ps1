<#
.SYNOPSIS
  Windows: with the late hide (src/hidden.rs: shrink to 1×1, hide 150 ms later), do keys typed
  right after a hide reach the app in front, and does the picker open normally again right after?

.DESCRIPTION
  ./win-hide-timing.ps1 -Exe <snaptocursor.exe> -OutDir <dir>

  The "app in front" is a throwaway text box window started here (perf-target), not a real app:
  keys typed into it only land in its own log. Three checks, 3 tries per delay:
  1. picker:  Alt+Shift+2, Esc, wait d (0/50/200 ms), type k: did the text box get it?
  2. record:  start a full-display recording from the text box, stop it with Alt+Shift+1, wait d,
              type k: which window is in front, and did the text box get it? (The video editor
              opens after a stop, so it is expected in front.)
  3. reopen:  Alt+Shift+2, Esc, wait d (0/50/100 ms), Alt+Shift+2 again: is the picker shown at
              full size and in front; after the next Esc, is everything hidden?
  k is a key the picker and recording controls ignore.
#>
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $OutDir
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'win-input.ps1')
Add-Type -Namespace PerfHide -Name W -MemberDefinition @'
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
public struct RECT { public int L, T, R, B; }
public delegate bool EnumProc(System.IntPtr h, System.IntPtr p);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, System.IntPtr p);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint pid);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr h, out RECT r);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr h);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, System.UIntPtr extra);
[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] public static extern int GetWindowText(System.IntPtr h, System.Text.StringBuilder s, int n);
public static string Title(System.IntPtr h) { var t = new System.Text.StringBuilder(256); GetWindowText(h, t, 256); return t.ToString(); }
public static string FrontTitle() { return Title(GetForegroundWindow()); }
public static string Visible(uint pid) {
  var sb = new System.Text.StringBuilder();
  EnumWindows((h, p) => {
    uint wp; GetWindowThreadProcessId(h, out wp);
    if (wp == pid && IsWindowVisible(h)) { RECT r; GetWindowRect(h, out r); sb.Append("[" + Title(h) + " " + (r.R - r.L) + "x" + (r.B - r.T) + "] "); }
    return true;
  }, System.IntPtr.Zero);
  return sb.ToString().Trim();
}
public static void Front(System.IntPtr h) { keybd_event(0x12, 0, 0, System.UIntPtr.Zero); keybd_event(0x12, 0, 2, System.UIntPtr.Zero); SetForegroundWindow(h); }
'@
New-Item -ItemType Directory -Force $OutDir | Out-Null
$others = Get-CimInstance Win32_Process -Filter "Name='snaptocursor.exe'" | Where-Object { $_.CommandLine -notmatch '--mcp-stdio' }
if ($others) { throw 'another SnapToCursor is running: quit it first' }

# The target: a text box that writes what it holds to a file every 100 ms.
$typed = Join-Path $OutDir 'typed.txt'; Set-Content $typed '' -Encoding ascii
$form = Join-Path $OutDir 'target.ps1'
@"
Add-Type -AssemblyName System.Windows.Forms
`$f = New-Object Windows.Forms.Form; `$f.Text = 'perf-target'; `$f.Width = 500; `$f.Height = 300; `$f.StartPosition = 'Manual'; `$f.Left = 100; `$f.Top = 100
`$t = New-Object Windows.Forms.TextBox; `$t.Multiline = `$true; `$t.Dock = 'Fill'; `$f.Controls.Add(`$t)
`$tm = New-Object Windows.Forms.Timer; `$tm.Interval = 100; `$tm.Add_Tick({ [IO.File]::WriteAllText('$typed', `$t.Text) }); `$tm.Start()
[Windows.Forms.Application]::Run(`$f)
"@ | Set-Content $form -Encoding utf8
$target = Start-Process powershell -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $form -PassThru -WindowStyle Normal
Start-Sleep 3
$targetWin = (Get-Process -Id $target.Id).MainWindowHandle
function TargetFront { [PerfHide.W]::Front($targetWin); Start-Sleep -Milliseconds 400; if ([PerfHide.W]::FrontTitle() -ne 'perf-target') { throw "perf-target not in front: $([PerfHide.W]::FrontTitle())" } }
function Typed { Start-Sleep -Milliseconds 400; (Get-Content $typed -Raw) }

$app = Start-Process $Exe -PassThru -RedirectStandardError (Join-Path $OutDir 'app.log') -RedirectStandardOutput (Join-Path $OutDir 'app.out')
Start-Sleep 20
$CX = [int]([PerfInput]::ScreenW() / 2); $CY = [int]([PerfInput]::ScreenH() / 2)
function AppFront($what) { if ([PerfInput]::ForegroundPid() -ne $app.Id) { throw "$what is not in front" } }
$rows = @()

foreach ($d in 0, 50, 200) { foreach ($i in 1..3) {
  TargetFront; $before = Typed
  Move-Mouse $CX $CY; Send-Chord 'Alt+Shift+2'; Start-Sleep 2.5; AppFront 'picker'
  Send-Key 'Escape'; if ($d) { Start-Sleep -Milliseconds $d }
  $front = [PerfHide.W]::FrontTitle(); Send-Key 'K'
  $got = (Typed).Length - $before.Length
  $rows += [pscustomobject]@{ check = 'picker Esc, then k'; delay_ms = $d; try = $i; front_when_typed = $front; target_got_k = ($got -eq 1); visible_after = [PerfHide.W]::Visible([uint32]$app.Id) }
} }

foreach ($d in 0, 50, 200) {
  TargetFront; $before = Typed
  Move-Mouse $CX $CY; Send-Chord 'Alt+Shift+1'; Start-Sleep 4; AppFront 'record overlay'
  Send-Key 'F'; Start-Sleep 4; AppFront 'record bar'; Send-Key 'Enter'; Start-Sleep 5
  $during = [PerfHide.W]::FrontTitle()
  Send-Chord 'Alt+Shift+1'; if ($d) { Start-Sleep -Milliseconds $d }
  $front = [PerfHide.W]::FrontTitle(); Send-Key 'K'
  $got = (Typed).Length - $before.Length
  Start-Sleep 6
  $rows += [pscustomobject]@{ check = "record stop, then k (front while recording: $during)"; delay_ms = $d; try = 1; front_when_typed = $front; target_got_k = ($got -ge 1); visible_after = [PerfHide.W]::Visible([uint32]$app.Id) }
  # Close the video editor.
  if ([PerfInput]::ForegroundPid() -eq $app.Id) { Send-Key 'Escape'; Start-Sleep 2 }
  if ([PerfInput]::ForegroundPid() -eq $app.Id) { Send-Key 'Escape'; Start-Sleep 2 }
}

foreach ($d in 0, 50, 100) { foreach ($i in 1..3) {
  TargetFront
  Move-Mouse $CX $CY; Send-Chord 'Alt+Shift+2'; Start-Sleep 2.5; AppFront 'picker'
  Send-Key 'Escape'; if ($d) { Start-Sleep -Milliseconds $d }
  Send-Chord 'Alt+Shift+2'; Start-Sleep 1.5
  $shown = [PerfHide.W]::Visible([uint32]$app.Id); $infront = [PerfInput]::ForegroundPid() -eq $app.Id
  Send-Key 'Escape'; Start-Sleep 1
  $rows += [pscustomobject]@{ check = 'Esc, then the picker shortcut again'; delay_ms = $d; try = $i; front_when_typed = "picker in front: $infront; shown: $shown"; target_got_k = $null; visible_after = [PerfHide.W]::Visible([uint32]$app.Id) }
} }

Stop-Process -Id $app.Id -Force; Stop-Process -Id $target.Id -Force
$rows | Format-Table -AutoSize -Wrap | Out-String -Width 260 | Write-Host
$rows | Export-Csv (Join-Path $OutDir 'hide-timing.csv') -NoTypeInformation -Encoding utf8
Write-Host "typed into perf-target: '$(Get-Content $typed -Raw)'"
