# Fixtures v1

Three real screen recordings of `fixture/index.html` (the made-up checkout page, one bug each),
frozen so every token test run reads the same recordings and the results stay comparable.

- **Recorded:** 2026-12-05, on macOS, by `record_fixtures.py` (the app's real pipeline:
  `MacRecorder` + `RecSession`, no GUI). Window 1920x1320, 30 fps.
- **Never re-record v1; make v2 instead.** Record into `out/captures/`, copy the result to
  `fixtures/v2/`, and run with `run.py --fixtures v2`. Results of different fixture versions are
  not comparable (`run.py compare` says so).
- `contact.jpg` and `record.json`'s `media.motion` were remade in place from the tap frames
  with `examples/regen_overview.rs` (not re-recorded), as the overview code changed. The video,
  take and tap frames are as recorded. If the overview code changes again, the staged copy
  (`out/staged/v1/`) is what gets remade, not these files.
- `record.json` holds `"path": "video.mp4"`, relative to its folder; `truth.json` holds folder
  names only. `run.py` copies the fixtures to `out/staged/v1/` and writes this machine's
  absolute paths into the copy, so the committed files carry none.

| Bug | Folder | Truth time | What happens |
|---|---|---|---|
| `jump` | `rec_2026-12-05_12-38-04_67f96w` | 2.33 s | The Delivery options panel stays at 0 for 300 ms after the click at 2.03 s, then jumps to 240 px in one frame. Video 8.4 s. |
| `double` | `rec_2026-12-05_12-40-06_e6ue3v` | 2.22 s | Two quick clicks on Place order place the order twice. Video 10.0 s. |
| `wrong` | `rec_2026-12-05_12-42-38_lsp68a` | 2.03 to 5.03 s | After Apply coupon, Total shows 139.00 for 3 s, then 129.00. Video 7.2 s. |

Each folder: `take.mov`, `video.mp4`, `record.json`, `events.json`, `contact.jpg`, `tap/`.
