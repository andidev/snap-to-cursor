# Windows and Linux baseline, 2026-12-06

`main` at `d0046b3` (includes PR #72, Linux recording), release builds (`cargo build --release
--features tauri/custom-protocol`, frontends built with `pnpm build`), each with its own
identifier (`dev.andidev.snaptocursor.wintest` / `.perftest`) so the readings start from a fresh
data folder: nothing paired, no capture history. Scenarios and timings are the Mac's
(`scripts/perf/mac-baseline.sh` on branch `claude/react-perf-optimization-timing-99fd91`): S1–S9,
3 runs each, every cell the median with the min–max spread in brackets.

Scripts (commit-identical for the "after" run):

- Windows: `scripts/perf/win-baseline.ps1 -Exe <snaptocursor.exe> -Run <n> -OutDir <dir>`
  drives the app with synthetic input (`win-input.ps1`: SendInput, keys only while SnapToCursor
  is in front) and takes readings with `win-readings.ps1`.
- Linux (GNOME): `scripts/perf/linux-baseline.sh <snaptocursor> <n> <dir>`, run inside the
  desktop session; input through Mutter's RemoteDesktop D-Bus API (`linux-input.py`), readings
  with `linux-readings.sh`.
- `node scripts/perf/summarize.mjs <dir>` makes the tables below from `groups.csv` and
  `procs.csv` (raw data in `docs/perf/data/`; `procs.csv` has one row per process per reading,
  with its full command line).

How a reading works on both: the app's process tree (Windows: `Win32_Process.ParentProcessId`
from `snaptocursor.exe`, so the `msedgewebview2.exe` browser and its renderer, GPU, utility and
crashpad children; Linux: `/proc/<pid>/task/*/children`, so every `WebKitWebProcess` and the
`WebKitNetworkProcess`). CPU is the processes' CPU time over 10 s, in % of ONE core (as Activity
Monitor shows it). Memory is taken at the end of those 10 s, as the Mac does: **Windows private
bytes** (`PrivateMemorySize64`, plus `WorkingSet64`), **Linux Pss** from
`/proc/<pid>/smaps_rollup` (plus Rss). Private bytes and Pss are the closest to the Mac's phys
footprint, but they are not the same measure: compare the shape across scenarios between
platforms, not the absolute numbers.

## Machines

**Windows:** HP Omen laptop, Intel Core Ultra 9 275HX (24 cores), 64 GB, Windows 11 Home
10.0.26300, NVIDIA GeForce RTX 5090 Laptop + Intel Graphics. One display, 2560×1600 at 150 %
(1707×1067 logical). WebView2 runtime 158.0.4370.61.

**Linux:** VirtualBox 7.2.22 VM on that same laptop (VirtualBox on Hyper-V, since WSL2 is on):
4 vCPUs, 8 GB, VMSVGA with 3D on. Ubuntu 24.04.5 LTS, kernel 7.0.0-44, **GNOME Shell 46.0 on
Wayland**, one display 1280×800 at scale 1. WebKitGTK 2.52.6 (libwebkit2gtk-4.1), GStreamer
1.24.2. Not bare metal: absolute CPU especially (software VP8 encoding on 4 vCPUs) will differ on
real hardware.

## What it shows

1. **Memory doesn't come back after use on Windows or Linux either, but it levels off.**
   Totals: Windows 439 MB at S1 → 595 MB at S7 → 634 / 644 / 648 MB after cycles 1–3 → 652 MB at
   S9. Linux 404 → 604 → 623 / 694 / 700 → 696 MB. Most of the growth arrives in the first
   screenshot + recording; later cycles add little (Windows +4–10 MB per cycle, Linux one more
   step of +70 MB in cycle 2, then flat). That looks like caches and high-water marks more than a
   leak per use. Five more idle minutes (S9) give nothing back on either platform.
2. **Where it stays differs per platform:**
   - Windows: the **WebView2 GPU process** (195 → 274 → ~298 MB; 897 MB with the video editor
     open, freed when it closes) and the **main process** (28 → ~92 MB; 400 MB while recording).
     The renderers are small (23–42 MB each) but two of them, `renderer #9` and `#10`, still
     creep up every cycle (30 → 42 and 27 → 41 MB by S9): the only steady climb seen.
   - Linux: the **main process** (72 → 153 → 235 MB Pss; it holds WebKitGTK's UI side and
     GStreamer) and four of the six long-lived **WebKitWebProcess**es, which each step up once
     on first use and then stay: two at the first picker (47 → 90, 71 → 94 MB) and two at the
     first recording (46 → 76, 46 → 66 MB).
   - Same as the Mac: the editors' own page processes go away when they close (a 7th renderer /
     web process exists only in S4 and S6).
3. **Idle CPU is near zero but not zero.** Windows: 1–2 % of one core at S7–S9 (the WebView2
   browser, main process and renderers each a few tenths), 3.9 % at S1 (30 s after start, still
   settling; one run 7.8 %). Linux: 0.6–0.9 % idle, mostly the main process and the web
   processes.
4. **Recording costs a core on Windows and a third of one in the VM**, in the main process:
   Windows 54 % (main 52 %), Linux 36 % (main 31 %). The Mac's 0.6 % is lower because macOS
   captures and encodes in its own processes, which aren't counted there.
5. **Webview processes:** Windows 11 `msedgewebview2.exe` at idle (browser, GPU, crashpad,
   2 utility, 6 renderers), 12 with an editor open. Linux 7 (6 `WebKitWebProcess`, 1
   `WebKitNetworkProcess`), 8 with an editor open. Windows' Settings window did not add a
   renderer (it shares one already running), Linux's didn't add a web process either.

## Not measured, or odd

- **Which renderer / web process belongs to which window is not mapped.** WebView2 renderers
  are named here by `--renderer-client-id` (creation order; stable across runs), WebKit web
  processes by their first argument; both are stable keys across runs, but not window names.
- **Windows S4's 10 rectangles were not seen on screen**: the computer-use grant was for the
  installed app's exe, so this build's windows were masked. The app's window list confirms the
  picker, then the Screenshot editor, then the Recording Controls and the Recording window were
  each open at their readings (`visible windows` in the run log), and the same steps drew all 10
  rectangles in the Linux VM (checked on a VM screenshot).
- **Linux: only GNOME Wayland.** GNOME on Xorg and Plasma (X11 / Wayland) were not measured:
  the input helper uses Mutter's RemoteDesktop API, which Plasma doesn't have.
- Each Linux input step opens and closes a short Mutter RemoteDesktop session, so GNOME shows its
  screen-sharing indicator during the runs; gnome-shell's own CPU and memory aren't counted.
- Linux closes Settings with Alt+F4 (it has no close key); checked on a VM screenshot that it
  closes and the app keeps running. Windows posts WM_CLOSE to the Settings window.
- Windows CPU at S1 varied most (3.1–7.8 %); everything else stayed within a few tenths.
- Rss / working set double-count shared pages between processes (WebKit's especially): use
  Pss / private bytes for comparisons.
- Frame times and time-to-first-draw were not measured (as on the Mac).

## Windows (WebView2), 3 runs

Runs: 3 (1, 2, 3). Memory: private bytes, MB.

| Scenario | Total | Main | Renderers | GPU | Browser | Utility | Crashpad | Webview processes |
|---|---|---|---|---|---|---|---|---|
| S1 idle | 439 (412–442) | 28 (27–28) | 150 (150–152) | 195 (170–196) | 42 (42–43) | 20 (20–21) | 4 (4–4) | 11 (11–11) |
| S2 settings | 405 (378–406) | 28 (27–28) | 152 (152–152) | 162 (136–163) | 40 (40–41) | 20 (19–21) | 3 (3–3) | 11 (11–11) |
| S3 picker | 479 (456–485) | 46 (46–46) | 156 (154–157) | 214 (192–222) | 40 (40–40) | 19 (19–20) | 3 (3–3) | 11 (11–11) |
| S4 screenshot editor | 503 (475–506) | 31 (31–32) | 192 (192–195) | 215 (189–216) | 41 (41–42) | 19 (19–20) | 3 (3–3) | 12 (12–12) |
| S5 recording | 883 (863–893) | 400 (392–402) | 164 (164–166) | 262 (235–262) | 41 (41–42) | 19 (19–20) | 3 (3–3) | 11 (11–11) |
| S6 video editor | 1265 (1209–1274) | 87 (87–89) | 210 (208–215) | 897 (851–913) | 42 (42–42) | 19 (19–20) | 3 (3–3) | 12 (12–12) |
| **S7 idle again** | 595 (568–607) | 89 (88–90) | 169 (168–172) | 274 (247–281) | 41 (41–42) | 19 (19–20) | 3 (3–3) | 11 (11–11) |
| S8 after cycle 1 | 634 (607–637) | 94 (92–94) | 177 (177–181) | 298 (272–299) | 42 (42–42) | 19 (19–20) | 3 (3–3) | 11 (11–11) |
| S8 after cycle 2 | 644 (621–650) | 92 (92–93) | 185 (184–187) | 299 (281–308) | 42 (42–43) | 19 (19–20) | 3 (3–3) | 11 (11–11) |
| S8 after cycle 3 | 648 (627–649) | 92 (90–92) | 193 (190–194) | 298 (282–300) | 42 (42–42) | 19 (19–20) | 3 (3–3) | 11 (11–11) |
| S9 5 min later | 652 (630–653) | 93 (92–94) | 196 (192–198) | 298 (282–300) | 41 (41–42) | 19 (19–20) | 3 (3–3) | 11 (11–11) |

Working set (MB), total of all processes:

| Scenario | Total | Main |
|---|---|---|
| S1 idle | 858 (832–863) | 59 (59–59) |
| S2 settings | 823 (798–827) | 59 (59–59) |
| S3 picker | 939 (915–943) | 92 (92–92) |
| S4 screenshot editor | 1007 (976–1012) | 63 (63–63) |
| S5 recording | 1338 (1312–1342) | 417 (408–417) |
| S6 video editor | 1811 (1758–1823) | 139 (139–140) |
| **S7 idle again** | 1086 (1057–1097) | 139 (139–140) |
| S8 after cycle 1 | 1141 (1114–1146) | 157 (157–159) |
| S8 after cycle 2 | 1155 (1132–1159) | 158 (157–160) |
| S8 after cycle 3 | 1140 (1138–1152) | 157 (145–158) |
| S9 5 min later | 1142 (1135–1157) | 158 (145–158) |

CPU (% of one core over 10 s):

| Scenario | Total | Main | Renderers | GPU | Browser | Utility | Crashpad |
|---|---|---|---|---|---|---|---|
| S1 idle | 3.9 (3.1–7.8) | 0.5 (0.5–0.6) | 3.1 (2.6–6.1) | 0.0 (0.0–0.0) | 0.3 (0.0–0.6) | 0.0 (0.0–0.5) | 0.0 (0.0–0.0) |
| S2 settings | 2.5 (1.6–2.6) | 0.8 (0.3–0.9) | 0.3 (0.0–0.3) | 0.0 (0.0–0.2) | 0.8 (0.8–0.9) | 0.2 (0.2–0.8) | 0.2 (0.0–0.2) |
| S3 picker | 0.3 (0.2–1.6) | 0.2 (0.0–0.8) | 0.2 (0.0–0.2) | 0.0 (0.0–0.0) | 0.2 (0.0–0.6) | 0.0 (0.0–0.0) | 0.0 (0.0–0.0) |
| S4 screenshot editor | 1.4 (1.2–2.0) | 0.5 (0.2–0.5) | 0.2 (0.0–0.3) | 0.0 (0.0–0.0) | 0.8 (0.8–1.1) | 0.2 (0.0–0.3) | 0.0 (0.0–0.0) |
| S5 recording | 54.5 (52.1–65.0) | 52.5 (50.9–62.9) | 1.1 (0.8–1.4) | 0.0 (0.0–0.0) | 0.5 (0.5–0.8) | 0.2 (0.0–0.2) | 0.0 (0.0–0.0) |
| S6 video editor | 1.1 (0.3–1.6) | 0.3 (0.2–0.6) | 0.2 (0.2–0.5) | 0.2 (0.0–0.2) | 0.2 (0.0–0.2) | 0.0 (0.0–0.5) | 0.0 (0.0–0.0) |
| **S7 idle again** | 1.9 (1.6–2.6) | 0.6 (0.5–0.9) | 0.3 (0.2–0.3) | 0.0 (0.0–0.2) | 0.6 (0.6–1.4) | 0.2 (0.0–0.3) | 0.0 (0.0–0.0) |
| S8 after cycle 1 | 1.7 (1.6–1.9) | 0.9 (0.9–1.2) | 0.3 (0.2–0.9) | 0.0 (0.0–0.2) | 0.2 (0.0–0.3) | 0.0 (0.0–0.0) | 0.0 (0.0–0.0) |
| S8 after cycle 2 | 2.0 (0.8–3.7) | 0.5 (0.5–0.9) | 0.5 (0.0–0.9) | 0.0 (0.0–0.0) | 0.9 (0.3–1.6) | 0.2 (0.0–0.3) | 0.0 (0.0–0.0) |
| S8 after cycle 3 | 2.0 (0.8–2.2) | 0.6 (0.5–0.9) | 0.5 (0.0–0.6) | 0.0 (0.0–0.0) | 0.5 (0.2–0.6) | 0.3 (0.0–0.3) | 0.0 (0.0–0.0) |
| S9 5 min later | 1.2 (0.6–1.6) | 0.5 (0.3–1.2) | 0.2 (0.0–0.8) | 0.0 (0.0–0.0) | 0.2 (0.0–0.2) | 0.0 (0.0–0.2) | 0.0 (0.0–0.0) |

Per process (private bytes, MB, median of runs; – = not alive):

| Process | S1 | S3 | S4 | S5 | S6 | S7 | S8.1 | S8.2 | S8.3 | S9 |
|---|---|---|---|---|---|---|---|---|---|---|
| browser | 42 | 40 | 41 | 41 | 42 | 41 | 42 | 42 | 42 | 41 |
| crashpad | 4 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 |
| gpu | 195 | 214 | 215 | 262 | 897 | 274 | 298 | 299 | 298 | 298 |
| main | 28 | 46 | 31 | 400 | 87 | 89 | 94 | 92 | 92 | 93 |
| renderer #5 | 23 | 26 | 27 | 26 | 26 | 26 | 28 | 28 | 30 | 30 |
| renderer #6 | 23 | 23 | 23 | 28 | 28 | 28 | 29 | 29 | 30 | 30 |
| renderer #7 | 23 | 23 | 23 | 25 | 25 | 25 | 26 | 26 | 26 | 27 |
| renderer #8 | 23 | 23 | 23 | 24 | 23 | 23 | 24 | 24 | 24 | 24 |
| renderer #9 | 30 | 30 | 31 | 32 | 33 | 33 | 35 | 38 | 41 | 42 |
| renderer #10 | 27 | 28 | 28 | 28 | 29 | 31 | 34 | 37 | 39 | 41 |
| renderer #11 | – | – | 35 | – | – | – | – | – | – | – |
| renderer #13 | – | – | – | – | 43 | – | – | – | – | – |
| utility network.mojom.NetworkService | 12 | 12 | 12 | 12 | 12 | 12 | 12 | 12 | 12 | 12 |
| utility storage.mojom.StorageService | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8 | 8 |

## Linux (WebKitGTK, GNOME Wayland VM), 3 runs

Runs: 3 (1, 2, 3). Memory: Pss, MB.

| Scenario | Total | Main | WebKitWebProcess | WebKitNetworkProcess | Webview processes |
|---|---|---|---|---|---|
| S1 idle | 404 (404–408) | 72 (71–73) | 320 (320–322) | 13 (13–13) | 7 (7–7) |
| S2 settings | 447 (446–447) | 89 (89–90) | 345 (345–345) | 13 (13–13) | 7 (7–7) |
| S3 picker | 501 (501–502) | 103 (103–103) | 386 (385–386) | 13 (13–13) | 7 (7–7) |
| S4 screenshot editor | 607 (606–607) | 109 (109–110) | 485 (484–485) | 13 (13–13) | 8 (8–8) |
| S5 recording | 631 (631–635) | 173 (172–180) | 444 (442–446) | 13 (13–13) | 7 (7–7) |
| S6 video editor | 775 (773–779) | 151 (147–158) | 613 (603–615) | 14 (14–14) | 8 (8–8) |
| **S7 idle again** | 604 (599–617) | 153 (149–160) | 436 (436–443) | 14 (14–14) | 7 (7–7) |
| S8 after cycle 1 | 623 (617–633) | 162 (160–166) | 443 (443–456) | 14 (14–14) | 7 (7–7) |
| S8 after cycle 2 | 694 (683–699) | 233 (225–235) | 447 (444–450) | 14 (14–14) | 7 (7–7) |
| S8 after cycle 3 | 700 (690–704) | 235 (225–237) | 452 (450–453) | 14 (14–14) | 7 (7–7) |
| S9 5 min later | 696 (689–699) | 235 (225–237) | 448 (447–450) | 14 (14–14) | 7 (7–7) |

Rss (MB), total of all processes:

| Scenario | Total | Main |
|---|---|---|
| S1 idle | 1277 (1274–1282) | 176 (176–177) |
| S2 settings | 1328 (1326–1331) | 201 (201–202) |
| S3 picker | 1395 (1394–1396) | 216 (215–216) |
| S4 screenshot editor | 1652 (1651–1655) | 222 (222–223) |
| S5 recording | 1559 (1558–1562) | 287 (285–293) |
| S6 video editor | 1857 (1855–1861) | 266 (262–273) |
| **S7 idle again** | 1533 (1528–1546) | 266 (262–273) |
| S8 after cycle 1 | 1552 (1546–1562) | 275 (273–278) |
| S8 after cycle 2 | 1623 (1612–1628) | 345 (337–348) |
| S8 after cycle 3 | 1629 (1619–1633) | 347 (338–350) |
| S9 5 min later | 1625 (1618–1628) | 347 (338–350) |

CPU (% of one core over 10 s):

| Scenario | Total | Main | WebKitWebProcess | WebKitNetworkProcess |
|---|---|---|---|---|
| S1 idle | 0.6 (0.3–1.9) | 0.5 (0.2–0.7) | 0.1 (0.1–1.3) | 0.0 (0.0–0.0) |
| S2 settings | 2.4 (1.9–5.1) | 1.2 (1.1–1.9) | 1.3 (0.9–3.1) | 0.0 (0.0–0.1) |
| S3 picker | 0.9 (0.3–1.1) | 0.4 (0.2–0.4) | 0.5 (0.1–0.7) | 0.0 (0.0–0.0) |
| S4 screenshot editor | 0.8 (0.4–1.1) | 0.3 (0.2–0.6) | 0.5 (0.2–0.5) | 0.0 (0.0–0.0) |
| S5 recording | 35.6 (32.9–47.4) | 30.8 (28.7–40.9) | 4.1 (3.6–5.7) | 0.7 (0.6–0.8) |
| S6 video editor | 3.7 (2.6–4.0) | 0.7 (0.7–0.8) | 3.0 (1.9–3.3) | 0.0 (0.0–0.0) |
| **S7 idle again** | 0.8 (0.6–1.1) | 0.3 (0.3–0.6) | 0.5 (0.3–0.6) | 0.0 (0.0–0.0) |
| S8 after cycle 1 | 1.6 (1.1–2.5) | 0.5 (0.5–0.6) | 1.2 (0.6–1.9) | 0.0 (0.0–0.0) |
| S8 after cycle 2 | 1.1 (1.1–1.5) | 0.5 (0.3–0.6) | 0.8 (0.6–1.0) | 0.0 (0.0–0.0) |
| S8 after cycle 3 | 0.9 (0.8–1.1) | 0.4 (0.3–0.5) | 0.5 (0.5–0.7) | 0.0 (0.0–0.0) |
| S9 5 min later | 0.8 (0.6–0.9) | 0.3 (0.3–0.4) | 0.5 (0.3–0.6) | 0.0 (0.0–0.0) |

Per process (Pss, MB, median of runs; – = not alive):

| Process | S1 | S3 | S4 | S5 | S6 | S7 | S8.1 | S8.2 | S8.3 | S9 |
|---|---|---|---|---|---|---|---|---|---|---|
| main | 72 | 103 | 109 | 173 | 151 | 153 | 162 | 233 | 235 | 235 |
| WebKitWebProcess 4 | 47 | 90 | 93 | 97 | 94 | 92 | 98 | 98 | 103 | 99 |
| WebKitWebProcess 6 | 71 | 94 | 91 | 92 | 90 | 92 | 92 | 92 | 92 | 92 |
| WebKitWebProcess 8 | 64 | 64 | 61 | 62 | 61 | 62 | 62 | 62 | 62 | 62 |
| WebKitWebProcess 10 | 46 | 46 | 44 | 76 | 73 | 75 | 75 | 78 | 79 | 78 |
| WebKitWebProcess 12 | 46 | 46 | 44 | 51 | 49 | 51 | 51 | 51 | 51 | 51 |
| WebKitWebProcess 14 | 46 | 46 | 44 | 66 | 64 | 66 | 66 | 66 | 66 | 66 |
| WebKitWebProcess 16 | – | – | 107 | – | – | – | – | – | – | – |
| WebKitWebProcess 18 | – | – | – | – | 182 | – | – | – | – | – |
| wk-network | 13 | 13 | 13 | 13 | 14 | 14 | 14 | 14 | 14 | 14 |
