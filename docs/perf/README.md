# Performance measurements

Every performance change is judged against a measured baseline, taken with the same scenarios and
scripts before and after. A change that doesn't move the numbers beyond the run-to-run spread is
reverted.

## Scenarios

Each scenario waits 10 s idle first, then takes two readings 10 s apart: memory from the second,
CPU from the difference.

| | Scenario |
|---|---|
| S1 | Idle: app started 30 s ago, no window open (the hidden picker overlays and recording controls exist) |
| S2 | The Settings window open |
| S3 | The screenshot picker open over the frozen screen |
| S4 | The screenshot editor open with a capture and 10 rectangles drawn |
| S5 | Recording the main display (the reading covers seconds 3–13 of the take) |
| S6 | The video editor open on that take |
| S7 | 60 s after everything is closed again: does memory come back down? |
| S8 | S3–S6 three more times, closed again after each; a reading 60 s after each cycle. Climbing per cycle is a leak, level is a cache |
| S9 | 5 minutes after the last cycle: does garbage collection give anything back? |

Each scenario runs 3 times. Tables give the median and the min–max spread.

## Scripts

- macOS: `scripts/perf/mac-baseline.sh <SnapToCursor.app> <run>` drives the scenarios with
  synthetic input and writes one TSV line per process. `scripts/perf/mac-procs.c` reads the memory
  footprint (Activity Monitor's "Memory") and CPU time of every process macOS holds responsible to
  the app, which includes its WebKit helpers. The Mac must be unlocked and left alone for about 20
  minutes per run. Keys go to SnapToCursor only: the script stops if another app is in front.
- Windows and Linux: `scripts/perf/` (from the Windows and Linux baseline).

## Results

- [Mac baseline, 2026-12-06](baseline-2026-12-06-mac.md)
- [What the hidden windows hold, Mac, 2026-12-06](hidden-windows-2026-12-06-mac.md)
- [PR 74 and PR 75 on a second Windows PC (NVIDIA only), 2026-12-09](igpu-windows-2026-12-09.md)
