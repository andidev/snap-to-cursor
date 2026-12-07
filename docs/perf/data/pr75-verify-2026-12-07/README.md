# PR 75 verification, 2026-12-07

Commit 5167240 (copy + d3d by default), Windows release build with `tauri/custom-protocol`,
`scripts/perf/win-rec-profile.ps1`, Linux VM off. App CPU, % of one core:

- Full display, pointer moving: `display-motion-1..3` 40.9 / 40.9 / 39.9 (experiment build: 39.1).
- Area 800×500, pointer moving: `area-motion` 26.1 (experiment: 25.9).
- Full display, still: `display-still` 21.5. The screen was truly still this time (~1 frame/s
  from capture, against ~27 in the morning runs), so it is compared with the experiment build
  under the same conditions: `exp-still-1,2` (copy,d3d) 20.8 / 20.6 vs `pr75-still-1,2` 22.3 / 21.3.
- Forced fallbacks (temporary patch, not in the PR): `SNAPTOCURSOR_TEST_NO_D3D` (d3d_manager
  errors) 69.8, `SNAPTOCURSOR_TEST_OPEN_FAIL` (the writer with a device fails to open) 67.3; both
  logs show the fallback line and both takes are 30.0 fps, 5.77 Mbit/s.

All takes: 30.0 fps, constant 33 ms frames, 5.77 Mbit/s. Colour chart vs a GDI screenshot: every
patch within 0–1 level, mean max |d| 0.7 (same as the d3d experiment; current main 0.9).
