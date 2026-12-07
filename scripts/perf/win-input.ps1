<#
.SYNOPSIS
  Synthetic input for driving the perf scenarios on Windows (dot-source it).

.DESCRIPTION
  Send-Chord 'Alt+Shift+2'   global shortcut (RegisterHotKey sees injected keys)
  Send-Key 'Enter'           one key (Enter, Escape, Space, or a letter/digit)
  Send-Drag x1 y1 x2 y2      left-button drag in PHYSICAL pixels of the primary display
  Move-Mouse x y             physical pixels
  [PerfInput]::ForegroundPid(), ::Scale(), ::ScreenW()/ScreenH() (physical), ::CloseWindow(title)
  The process is made per-monitor DPI aware so coordinates are physical pixels.
#>
if (-not ('PerfInput' -as [type])) {
  Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class PerfInput {
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  public static void Aware() { SetProcessDpiAwarenessContext(new IntPtr(-4)); }
  public static void Down(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); }
  public static void Up(byte vk) { keybd_event(vk, 0, 2, UIntPtr.Zero); }
  public static void Move(int x, int y) { SetCursorPos(x, y); }
  [DllImport("user32.dll")] static extern uint GetDpiForSystem();
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
  public static double Scale() { return GetDpiForSystem() / 96.0; }
  public static int ScreenW() { return GetSystemMetrics(0); }
  public static int ScreenH() { return GetSystemMetrics(1); }
  public static uint ForegroundPid() { uint p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
  delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  // Brings a visible "SnapToCursor ..." window of process `pid` back to the front (an Alt tap
  // first, which Windows requires of a background process): another app had taken it.
  public static bool ToFront(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, p) => {
      uint wp; GetWindowThreadProcessId(h, out wp);
      if (wp != pid || !IsWindowVisible(h)) return true;
      var t = new System.Text.StringBuilder(256); GetWindowText(h, t, 256);
      if (!t.ToString().StartsWith("SnapToCursor ")) return true;
      found = h; return false;
    }, IntPtr.Zero);
    if (found == IntPtr.Zero) return false;
    keybd_event(0x12, 0, 0, UIntPtr.Zero); keybd_event(0x12, 0, 2, UIntPtr.Zero);
    SetForegroundWindow(found); Thread.Sleep(300);
    return ForegroundPid() == pid;
  }
  public static bool CloseWindow(string title) {
    IntPtr h = FindWindow(null, title); if (h == IntPtr.Zero) return false;
    return PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero);
  }
  public static void Drag(int x1, int y1, int x2, int y2, int steps) {
    SetCursorPos(x1, y1); Thread.Sleep(80);
    mouse_event(2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60);
    for (int i = 1; i <= steps; i++) {
      SetCursorPos(x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps); Thread.Sleep(12);
    }
    Thread.Sleep(60);
    mouse_event(4, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(120);
  }
}
'@
}
[PerfInput]::Aware()

$script:VK = @{ Alt = 0x12; Shift = 0x10; Ctrl = 0x11; Enter = 0x0D; Escape = 0x1B; Space = 0x20 }
function Get-Vk([string]$k) {
  if ($script:VK.ContainsKey($k)) { return [byte]$script:VK[$k] }
  [byte][char]$k.ToUpper()
}
function Send-Chord([string]$chord) {
  $keys = $chord -split '\+' | ForEach-Object { Get-Vk $_ }
  foreach ($k in $keys) { [PerfInput]::Down($k); Start-Sleep -Milliseconds 30 }
  [array]::Reverse($keys)
  foreach ($k in $keys) { [PerfInput]::Up($k); Start-Sleep -Milliseconds 30 }
}
function Send-Key([string]$k) { Send-Chord $k }
function Send-Drag([int]$x1, [int]$y1, [int]$x2, [int]$y2) { [PerfInput]::Drag($x1, $y1, $x2, $y2, 20) }
function Move-Mouse([int]$x, [int]$y) { [PerfInput]::Move($x, $y) }
