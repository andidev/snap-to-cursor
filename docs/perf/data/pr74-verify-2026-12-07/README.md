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

## f2df38f (per-window show counter)

- `windows-timing-f2df38f/`: no picker left visible after a recording (3/3); keys after Esc 9/9;
  the picker shortcut again 0/50/100 ms after Esc 9/9 shown full size and in front.
- `windows-s1-s9-f2df38f/`: S7 378, S8.3 394, S9 396 MB, GPU at S9 163, main 55: inside the
  shrink runs' range (S9 389–409, GPU 160–182).
