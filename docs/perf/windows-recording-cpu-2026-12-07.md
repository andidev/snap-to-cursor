# Windows recording CPU, 2026-12-07

Where the ~54–70 % of one core goes while SnapToCursor records on Windows, and two changes that
halve it. Branch `claude/perf-win-recording-cpu` (from `claude/perf-hidden-windows-win-linux`),
release build, same Omen laptop as the [baseline](baseline-2026-12-06-windows-linux.md)
(2560×1600 at 150 %, Intel iGPU + RTX 5090 Laptop), Linux VM off.

## Method

No admin rights on the PC, so no ETW/WPR stack sampling. Instead:

- **Per thread and per process CPU** over a 20 s window in the middle of a recording
  (`scripts/perf/win-rec-profile.ps1`): each thread's CPU time and the module its start address
  is in (`NtQueryInformationThread`), plus every process in the app's tree.
- **Stage timings in the app** with `SNAPTOCURSOR_PERF_REC=1`
  (`apps/desktop/src-tauri/src/recording/perf_rec.rs`): wall time per stage of the frame path,
  printed every 5 s, and the Media Foundation transforms the sink writer chose.
- Cases: the whole display or an 800×500 area; a still screen, or the pointer moving in a circle
  (`-Motion`, no clicks).
- Output checked with `scripts/perf/mp4info.mjs` (frames, fps, bitrate from the MP4 boxes) and by
  decoding frames in a browser: against each other, and against a GDI screenshot of a colour
  chart taken mid-recording (ground truth).

Raw data: `docs/perf/data/windows-rec-cpu-2026-12-07/` (`<case>-threads.csv`,
`<case>-procs.csv`, `<case>.log` with the `perf-rec:` lines).

## What it costs today

Full display, still screen: **70 % of one core** in `snaptocursor.exe`; the WebView2 processes
together under 2 %. A "still" screen still sends ~27 frames/s: anything that animates (a
spinner, a caret, a clock) makes Windows.Graphics.Capture send the whole display again. The pill
and outline are excluded from capture and don't animate while recording.

The frame path, per frame (2560×1600 BGRA = 16 MB):

1. **Readback** (capture thread): `CopyResource` to a staging texture, `Map`. 1.4 ms.
2. **`fit_frame`** (capture thread): a new 16 MB `Vec` (fresh pages: page faults), zero-filled,
   rows copied, then a per-pixel pass setting alpha to 255. **5.1 ms.**
3. **Tap** (capture thread, ≤15 fps): downscale to 960 px. 1 ms.
4. **`buffer_of`** (writer thread): a new 16 MB `MFCreateMemoryBuffer` and a copy into it.
   **4.1 ms.**
5. **Sink writer**: input RGB32 in system memory. The chain it builds is a **software Video
   Processor MFT** (RGB32→NV12 on the CPU) and then the **Intel Quick Sync H.264 encoder**
   (hardware, CLSID `4BE8D3C0-…`). The colour conversion runs on Media Foundation's work-queue
   threads.

Per thread, full display + still (% of one core): Media Foundation work queues (≈20 threads,
`ntdll` start) **33**, app threads **25** (writer copy 11, the rest a fixed base of ~13–17 that
an area recording has too: audio, tap, hooks, the poll), the capture callback thread **12**.

| Case | App CPU, % of one core |
|---|---|
| Full display, still | 69.7 |
| Full display, pointer moving | 79.5 (75.4–79.8, 3 runs) |
| Area 800×500, still | 29.8 |
| Area 800×500, pointer moving | 35.4 |

So most of it scales with pixels: the CPU colour conversion, and three full-frame copies.

## Experiments

From one build, picked with `SNAPTOCURSOR_REC_EXPERIMENT` (comma list):

- **`copy`**: `fit_frame_opaque` copies rows as they are (the capture's BGRA is opaque) and writes
  only the padding, into a buffer the writer hands back when it's done with it (a pool of 4).
  No zero-fill, no alpha pass, no fresh pages.
- **`d3d`**: the sink writer gets a D3D11 device manager (`MF_SINK_WRITER_D3D_MANAGER`, a
  hardware device with video support, multithread-protected). Same input; Media Foundation then
  converts colour on the GPU and hands the encoder GPU surfaces.

Full display, pointer moving (% of one core):

| Variant | App CPU | `fit_frame` | Frames/s |
|---|---|---|---|
| none | 79.5 (75.4–79.8) | 5.1 ms | 25–27 |
| copy | 70.8 | 1.7 ms | 26 |
| d3d | 49.6 | 5.1 ms | 26 |
| **copy+d3d** | **39.1 (38.2–42.4)** | 1.7 ms | 25–27 |

Other cases with copy+d3d: full display still **69.7 → 36.3**, area moving **35.4 → 25.9**.

Output:

- Frame rate and timing: unchanged. Every take is 30.0 fps in the file (constant 33 ms frames),
  5.77 Mbit/s, the same size; the same encoder (Quick Sync) in all variants.
- Colour, against a screenshot of a colour chart (18 patches: primaries, secondaries, flat UI
  colours, skin, greys): the current path is within 0–2 levels (white comes out 255,255,253),
  `d3d` within 0–1 (white 255,255,255). Decoded frames of `copy` and `none` match with no
  systematic shift.

## Proposal

1. **Make `copy` + `d3d` the default** (≈ −40 points of one core on a 2560×1600 display, −10 for
   a small area). Both are small: ~35 lines for the pool and `fit_frame_opaque`, ~35 for the
   device manager. The device manager falls back to today's path if it can't be made. Before
   shipping, check a machine with only one GPU and one without a hardware H.264 encoder (the
   software encoder with a D3D manager), and a display on the discrete GPU.
2. **Next, ~−20 more**: skip the CPU copies altogether. Hand the sink writer the captured texture
   (`MFCreateDXGISurfaceBuffer` on a copy in a small texture pool) instead of reading it back;
   only the tap (≤15 fps, 960 px) would still read back, downscaled on the GPU first. That
   removes readback, `fit_frame` and `buffer_of` (≈ 20 % of one core here), but touches the
   writer's frame type, the click rings (drawn on the CPU today) and the tests. A middle step is a
   zero-copy `IMFMediaBuffer` over the pooled `Vec` (−11, the `buffer_of` copy).
3. The fixed ~15 % that even an area recording has (audio mix every 20 ms, tap, hooks, the 20 ms
   tick) wasn't broken down further; it's the next thing to profile.
