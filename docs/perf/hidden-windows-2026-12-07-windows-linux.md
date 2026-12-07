# Hidden windows on Windows and Linux, 2026-12-07

The follow-up to [the Mac's hidden-window findings](hidden-windows-2026-12-06-mac.md): which
process serves which window, and whether anything done at hide time gives memory back on
Windows (WebView2) and Linux (WebKitGTK). Base: `ce53ed8` (Settings and Connect a Phone built
on first open, not at launch), plus the experiments on this branch, all off by default.

## Method

Same scenarios, scripts and machines as the [baseline](baseline-2026-12-06-windows-linux.md)
(S1–S9, release builds with their own identifiers, readings every scenario). Differences:

- **Variants** come from one build, picked at launch with `SNAPTOCURSOR_HIDE_EXPERIMENT`
  (`apps/desktop/src-tauri/src/hide_experiment.rs`, comma list; used by the picker's and the
  recording windows' hide/show on Windows and Linux only, the Mac is untouched):
  - `none`: today's `window.hide()`.
  - `invisible` (Windows): `ICoreWebView2Controller.IsVisible = false` on hide, `true` before show.
    Tauri's `hide()` hides only the HWND; the webview itself stays "visible" to Chromium.
  - `lowmem` (Windows): `ICoreWebView2_19.MemoryUsageTargetLevel = Low` on hide, `Normal` before
    show.
  - `shrink`: resize to 1×1 (Windows `SetWindowPos`, no activation; Linux `unfullscreen` +
    `resize`), wait 150 ms for the compositor to drop the big surface, then hide. A show in
    between cancels the late hide; `place()` sets the real size again on show.
  - `trim`: 3 s after the last hide, return free heap to the OS (Linux `malloc_trim(0)`,
    Windows `HeapSetInformation(HeapOptimizeResources)`). Linux only was measured.
- **Process ↔ window maps**: `SNAPTOCURSOR_PERF_PIDS=1` logs each window's webview process.
  On Windows, `GetProcessExtendedInfos`/`AssociatedFrameInfos` crashed WebView2 158 inside
  EmbeddedBrowserWebView.dll, so the map is made by killing one renderer at a time and logging
  which window's `ProcessFailed` fires (`scripts/perf/win-map-renderers.ps1`). Linux does the
  same with `web-process-terminated` (`scripts/perf/linux-map-web-processes.sh`). The window
  names go in `names.csv`, and `summarize.mjs <dir> names.csv` labels the processes.
- **Windows S4 without the mouse** (`win-baseline.ps1 -NoDrag`): S4 is F (the whole display into
  the editor) instead of a drag and 10 marks. A system prompt (a Windows Firewall dialog that
  belongs to the PC's owner) covered the screen the whole time, and drags must not land on it.
  So S4–S6 are not comparable with the baseline's; S1, S7, S8, S9 are.
- **App logs**: the app's stderr per run (`app-run<n>.log`) gives the picker's own timings,
  "shortcut→overlay visible" and "shortcut→frozen ready", over every picker open of the run.

Runs: Windows `none` 3 (run 3 to S7 only, see "Interruptions"), `invisible+lowmem` 2,
`shrink` 2. Linux 3 each of `none`, `shrink`, `trim`.

## Which process is which window

**Windows** (renderers by `--renderer-client-id`, the order webviews are made in):

| Renderer | Window |
|---|---|
| #5 | picker |
| #6 | recording ready (the bar before recording) |
| #7 | recording pill |
| #8 | recording outline |
| #9 / #10 (before `ce53ed8`) | Settings / Connect a Phone |
| later ones | the editors, made per use and closed |

So the baseline's two renderers that crept while never shown were **Settings and Connect a
Phone**, built hidden at launch. `ce53ed8` removes both: S1 is 288 MB here against 439 in the
baseline. The four that stay are the picker and the three recording windows; they grow by
1–4 MB each over the cycles, with no variant making a difference.

**Linux** (`WebKitWebProcess` by its first argument): 4 picker, 6 recording ready, 8 recording
pill, 10 recording outline. The baseline's 12 and 14 were Settings and Connect a Phone, by build
order (they are gone after `ce53ed8`).

## Windows results

Private bytes, MB, median (min–max). Full tables in
`docs/perf/data/windows-hide-2026-12-07/<variant>/` (`node scripts/perf/summarize.mjs <dir>
docs/perf/data/windows-hide-2026-12-07/names.csv`).

| | none | invisible+lowmem | shrink |
|---|---|---|---|
| S1 idle | 288 (286–290) | 289 (287–292) | 288 (288–289) |
| **S7 idle again** | 489 (488–493) | 473 (471–476) | **401 (400–401)** |
| S8 after cycle 3 | 501 (497–504) | 496 (490–503) | **399 (387–412)** |
| S9 5 min later | 499 (498–499) | 497 (489–504) | **399 (389–409)** |
| GPU process at S9 | 243 | 246 | **171** |
| Main process at S9 | 86 | 87 | **56** |
| Renderers at S9 (all) | 108 | 102 | 112 |
| Picker: shortcut→overlay visible | 46 (38–62) | 46 (38–66) | 54.5 (47–61) |
| Picker: shortcut→frozen ready | 71.5 (58–78) | 73 (57–85) | 75 (59–89) |

- **shrink saves ~100 MB after use** (S7–S9), all of it in the GPU process (−72) and the main
  process (−30): the swap chains / composition surfaces of the full-display picker and recording
  windows, which a hidden window keeps at full size. It does not creep back over three more
  cycles. The cost is ~8 ms on "overlay visible" (the window is resized back before it shows),
  ~3 ms on "frozen ready", within the spread.
- **invisible+lowmem does nothing to private bytes.** It cuts the working set (at S7 total WS
  918 → 210 MB: the pages are trimmed, still committed) and comes back on the next show. Task
  Manager's "Memory" column would look better; the commit charge does not.
- The renderers still grow 1–4 MB each per three cycles under every variant: this is the
  pages' own heap, not something the hide path can give back.

**Keep: shrink on Windows.** Not invisible/lowmem.

## Linux results (GNOME Wayland, VM)

Pss, MB, median (min–max). Full tables in `docs/perf/data/linux-hide-2026-12-07/<variant>/`.

| | none | shrink | trim |
|---|---|---|---|
| S1 idle | 286 (285–288) | 291 (288–292) | 291 (289–294) |
| **S7 idle again** | 468 (464–472) | 472 (471–476) | **451 (363–451)** |
| S8 after cycle 3 | 604 (553–613) | 554 (550–610) | **526 (521–530)** |
| S9 5 min later | 604 (553–613) | 554 (550–610) | **525 (521–530)** |
| Main process at S9 | 273 (226–281) | 224 (218–274) | **192 (186–198)** |
| Main at S9, per run | 226, 273, 281 | 224, 274, 218 | 186, 198, 192 |
| Web processes at S9 (all) | 316 | 318 | 318 |
| Picker web process (4) at S9 | 104 | 106 | 105 |
| Picker: shortcut→overlay visible | 239 (217–470) | 309.5 (243–385) | 315.5 (243–592) |

- **shrink does nothing on Linux.** The web processes are the same to the MB. The picker's web
  process is ~59 MB anonymous heap plus ~35 MB libraries and has no `/dev/dri` mappings: there is
  no full-display buffer held by a hidden window to give back, unlike WebView2's GPU process.
  The main process's median looks lower only because its growth jumps between ~220 and ~275 MB
  from run to run (see the per-run line), for `none` as well.
- **trim lowers the main process by ~30–80 MB**: all three trim runs end below every `none` and
  `shrink` run (186–198 against 218–281). The total at S9 is 525 against 604.
- The picker timings are not comparable across variants: `none` ran on the build before the VM
  froze, `shrink` and `trim` on a rebuild after the restart (same code plus trim), and both are
  ~70 ms slower, shrink (which changes the show path) and trim (which doesn't) alike. A VM's
  timings move with its state; the Mac and Windows numbers are the ones to judge show speed by.
- trim run 1 has a low S5–S7 (the S5 reading came before the recording's buffers had grown);
  S8 and S9 of that run are in line with the other two.

### What the main process's growth is

`/proc/<pid>/smaps` of the main process after the cycles: `[heap]` 30 → 81 MB and anonymous
mappings 18 → 82 MB, the latter in 8–14 MB pieces at 64 MB-aligned addresses: glibc malloc
arenas, one per thread that allocated (the recording's GStreamer and encoder threads). The
memory is freed but not returned to the OS. `malloc_trim(0)` after the hide (the `trim`
variant, logged as `malloc_trim(0) = 1`, i.e. memory was released) gives part of it back; the
rest is fragmentation inside the arenas, or still live. Next steps if that matters: cap arenas
(`M_ARENA_MAX` via `mallopt`, or `MALLOC_ARENA_MAX=2` in the environment) and measure, or trim
after a recording ends rather than after each hide.

## Settings and Connect a Phone on demand: do they come to the front?

`ce53ed8` builds Settings on first open and destroys it 0.5 s after close, so every open is a
fresh window, which window managers may refuse to focus.

- **GNOME Wayland**: with Text Editor in front, Settings opened from the tray menu (3 of 3) and
  from a second launch (3 of 3) came to the front with keyboard focus (Alt+F4 closed Settings, and
  Text Editor stayed open). The web process count went 5 → 4 after each close, so it is really
  destroyed.
- **Windows**: with Notepad in front (a real click on its title bar), Settings opened by a second
  launch (3 of 3) and from the tray menu (3 of 3, through UI Automation) became the foreground
  window, so it has the keyboard. The page loaded 82–110 ms after each open.
  `scripts/perf/win-settings-focus.ps1`, result in
  `docs/perf/data/windows-hide-2026-12-07/settings-focus/`.

## Interruptions and gaps

- Windows: a Windows Firewall prompt for a test exe was open full-screen all session and is the
  owner's to answer; hence `-NoDrag`, and the Windows focus check ran only after it was
  answered. Late in the session another
  app on the PC stopped responding, and its DWM ghost window took the foreground; the runs
  stopped themselves (keys go only to SnapToCursor). That cut `none` run 3 after S7 and the third
  runs of the other two variants.
- Windows `trim` was built but not measured.
- Linux: the VM froze for ~4 h at 01:55 (the known VMSVGA stall); it was power-cycled and the
  shrink runs made again (their first data was lost while cleaning up after the freeze). At the
  restart a SnapToCursor started at login held the single-instance lock for one run, which was
  made again at the end.

## Recommendation

- **Windows: shrink.** ~100 MB less after use, stable over cycles, picker ~8 ms slower to show.
- **Linux: none of the hide variants; trim instead.** shrink changes nothing on WebKitGTK.
  `malloc_trim(0)` a few seconds after the windows hide takes ~30–80 MB off the main process
  after recording, at no visible cost. It is glibc-only (`cfg(target_os = "linux")`, with `libc`).
- **Settings on demand**: keep it. It comes to the front with focus on Windows and GNOME Wayland,
  6 of 6 each.
