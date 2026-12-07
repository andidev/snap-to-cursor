# PR 74 verification, 2026-12-07

Commit 46cdf5a (`src/hidden.rs`: Windows shrink + late hide, Linux malloc_trim), release builds
with `tauri/custom-protocol`, `.wintest` identifier on Windows, the Ubuntu 24.04 VM on Linux.
Baseline for comparison: ce53ed8.

- `windows-front/`: `scripts/perf/win-picker-front.ps1`, picker foreground on 4 opens.
- `windows-timing/` (46cdf5a) and `windows-timing-ce53ed8/`: `scripts/perf/win-hide-timing.ps1`.
  Keys after Esc, keys after a recording stop, the picker shortcut again 0/50/100 ms after Esc.
  46cdf5a leaves "SnapToCursor Picker 1x1" visible after a recording (global show counter;
  fixed per window in f2df38f).
- `windows-s1-s9/`, `linux-s1-s9/`: one S1–S9 run each
  (`node scripts/perf/summarize.mjs <dir> <names.csv>`).
  Windows S9 412 MB (shrink runs 389–409), Linux S9 494 MB (trim runs ~525).

Runs made with a binary rebuilt by `cargo test --release` (no custom-protocol) are not included.
