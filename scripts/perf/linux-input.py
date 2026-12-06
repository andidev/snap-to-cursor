#!/usr/bin/env python3
"""Synthetic input on GNOME (Wayland or Xorg) through Mutter's RemoteDesktop D-Bus API, for
driving the perf scenarios. Run inside the desktop session (DBUS_SESSION_BUS_ADDRESS set).

  linux-input.py key Return            one key (an X keysym name: Return, Escape, f, ...)
  linux-input.py chord Alt_L Shift_L 2 keys pressed in order, released in reverse
  linux-input.py drag X1 Y1 X2 Y2      left-button drag, in logical pixels of the desktop
  linux-input.py move X Y
  linux-input.py screen                prints the primary monitor's logical x y width height

Without a screencast stream, Mutter only takes relative pointer motion: the pointer is first
pushed to the top-left corner, then moved by (X, Y).
"""
import sys
import time

import dbus
import gi

gi.require_version("Gdk", "3.0")
from gi.repository import Gdk as G  # noqa: E402

BTN_LEFT = 0x110
if sys.argv[1:] == ["screen"]:
    # The primary monitor's logical geometry: x y width height.
    m = G.Display.get_default().get_primary_monitor() or G.Display.get_default().get_monitor(0)
    g = m.get_geometry()
    print(g.x, g.y, g.width, g.height)
    sys.exit(0)
bus = dbus.SessionBus()
rd = dbus.Interface(bus.get_object("org.gnome.Mutter.RemoteDesktop", "/org/gnome/Mutter/RemoteDesktop"),
                    "org.gnome.Mutter.RemoteDesktop")
path = rd.CreateSession()
s = dbus.Interface(bus.get_object("org.gnome.Mutter.RemoteDesktop", path), "org.gnome.Mutter.RemoteDesktop.Session")
s.Start()
time.sleep(0.3)


def ks(name):
    v = G.keyval_from_name(name)
    if not v:
        sys.exit(f"unknown keysym {name}")
    return dbus.UInt32(v)


def home():
    for _ in range(4):
        s.NotifyPointerMotionRelative(-5000.0, -5000.0)
        time.sleep(0.02)


def move_to(x, y):
    home()
    s.NotifyPointerMotionRelative(float(x), float(y))
    time.sleep(0.05)


try:
    cmd, args = sys.argv[1], sys.argv[2:]
    if cmd == "key":
        s.NotifyKeyboardKeysym(ks(args[0]), True)
        time.sleep(0.04)
        s.NotifyKeyboardKeysym(ks(args[0]), False)
    elif cmd == "chord":
        for k in args:
            s.NotifyKeyboardKeysym(ks(k), True)
            time.sleep(0.04)
        for k in reversed(args):
            s.NotifyKeyboardKeysym(ks(k), False)
            time.sleep(0.04)
    elif cmd == "move":
        move_to(*map(float, args))
    elif cmd == "drag":
        x1, y1, x2, y2 = map(float, args)
        move_to(x1, y1)
        time.sleep(0.08)
        s.NotifyPointerButton(BTN_LEFT, True)
        time.sleep(0.06)
        steps = 20
        for _ in range(steps):
            s.NotifyPointerMotionRelative((x2 - x1) / steps, (y2 - y1) / steps)
            time.sleep(0.012)
        time.sleep(0.06)
        s.NotifyPointerButton(BTN_LEFT, False)
        time.sleep(0.12)
    else:
        sys.exit(__doc__)
    time.sleep(0.1)
finally:
    s.Stop()
