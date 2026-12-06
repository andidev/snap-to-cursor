# What the hidden windows hold, Mac, 2026-12-06

Follows the [Mac baseline](baseline-2026-12-06-mac.md): which window each WebKit page process
serves, and what kind of memory it keeps after use. Same machine and scenarios (S1–S7, one run),
this branch at `38dc0d2` (main after PR #73) plus the logger below. Totals matched the baseline:
236 MB at S1, 524 MB at S7.

## Method

- `SNAPTOCURSOR_PERF_PIDS=1` makes the app log `window label = page process pid` whenever that
  changes (`apps/desktop/src-tauri/src/perf_pids.rs`, off unless the variable is set).
- `PERF_DETAIL=<dir> scripts/perf/mac-baseline.sh …` launches the app with it, saves macOS's
  `footprint` (memory by category) of every page process at each reading, and stops after S7.

## Per window (footprint MB; graphics in brackets)

| Window | S1 idle | S3 picker | S4 editor | S5 recording | S7 idle again |
|---|---|---|---|---|---|
| picker overlay | 71 (55) | 106 (57) | 164 (113) | 164 (113) | **164 (113)** |
| recording ready | 16 (0.3) | 15 | 15 | 76 (55) | **76 (55)** |
| recording outline | 16 (0.3) | 15 | 15 | 74 (55) | **101 (83)** |
| recording pill | 16 (0.3) | 15 | 15 | 22 (0.9) | 21 (0.9) |
| settings (hidden) | 29 (9) | 48 (22) | 48 | 49 | 49 (22) |
| pair (hidden) | 21 (3) | 21 | 21 | 21 | 21 (3) |
| screenshot editor | | | 72 (40) | | gone |
| video editor | | | | | gone (136 at S6) |

"Graphics" is footprint's *Owned physical footprint (unmapped) (graphics)*: layer backing stores
and GPU surfaces the page owns. WebKit's own heap (*WebKit Malloc*, which holds the JS heap) stays
at 9–17 MB in every hidden page through the whole run.

## What it shows

1. **The retained memory is graphics, not JavaScript.** Of the +288 MB from S1 to S7, the
   picker, ready and outline pages gain 58 + 55 + 83 = 196 MB of graphics; their heaps barely move.
   The picker's code already drops the frozen image on hide (`setImage(null)`), so there is no JS
   reference to release: React changes (React Compiler, `<Activity>`, code-splitting) can't reach
   this memory.
2. **It's sized by the windows, not the content.** One display buffer at 3360×2100 px is 28 MB.
   The picker holds 2 at idle and 4 after use; ready holds 2 and outline 3 after recording, when
   both were made full-display. The pill, which stays small, holds under 1 MB.
3. **The picker pays 55 MB before it is ever used**, because it is built at full-display size.
4. **Settings keeps ~20 MB of graphics after it closes** (hidden, not destroyed).

## Fix to measure next

Shrink a full-display window when it hides (to its smallest size, or a 1×1 point frame), and
size it again when it shows. WebKit then drops the large backing stores. Checks:
- memory: S1 and S7 per window, against this table;
- show latency: the picker logs `shortcut→overlay visible` (21 ms now) and `shortcut→frozen ready`
  (225–230 ms); resizing on show must not add a visible delay or a flash of the old frame.

The other option, destroying the windows and rebuilding them on demand, gives back the page
processes too (~15 MB each) but costs a page load at every shortcut press.
