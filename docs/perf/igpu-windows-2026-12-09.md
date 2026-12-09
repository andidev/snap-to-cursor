# PR 74 and PR 75 on a second Windows PC (NVIDIA only), 2026-12-09

The Windows checks of PR 74 ("hidden windows drop their memory") and PR 75 ("halve recording
CPU") repeated on a second PC, against main, built and run the same way. Meant as the
integrated-GPU-only machine, but **this PC runs with its Intel iGPU switched off in the BIOS**
(discrete graphics mode): Windows sees only the NVIDIA Quadro P2000, which drives the display
and encodes. So this is the "one GPU, display on the discrete GPU, NVENC" case, not the
iGPU-only one. The Intel Quick Sync path was covered on the laptop already.

## Machine

| | |
|---|---|
| PC | Lenovo ThinkPad P52 (20MAS2N40F) |
| CPU | Intel Core i7-8850H, 6 cores / 12 threads, 2.6 GHz (2018) |
| RAM | 16 GB |
| GPU | NVIDIA Quadro P2000 (driver 32.0.15.7322) only; the UHD 630 is not enumerated (BIOS: discrete) |
| Display | 1920×1080 at 60 Hz, 125 % |
| Windows | 11 Pro 26H2, build 26300.9974; WebView2 158.0.4370.61 |
| Toolchain | rustc 1.100.1, Node 24.23.0, pnpm 12.26.0, VS 2022 Build Tools |

The laptop of the earlier reports: HP Omen, 2560×1600 at 150 %, Intel iGPU + RTX 5090 Laptop,
encoder Intel Quick Sync.

## Builds

| Name | Commit | |
|---|---|---|
| main | `d0046b3` | the merge base of both PRs. `origin/main` (`3b4ae1c`) has 14 more commits, all update checks and releases (0.4.0, 0.4.1); the base keeps the comparison to the PR's own change, with no update check during a run |
| PR 75 | `c4fcd84` | pull/75/head |
| PR 74 | `f2df38f` | pull/74/head: Settings and Connect a Phone on demand (`ce53ed8`, `8713fc9`), the Mac fix, and the Windows shrink-then-hide (`46cdf5a`, `f2df38f`) |
| scripts | `c3bf216` | `claude/perf-win-recording-cpu`, with `SNAPTOCURSOR_PERF_REC` and `SNAPTOCURSOR_REC_EXPERIMENT` |

Each: `cargo build --release --features tauri/custom-protocol` with
`TAURI_CONFIG={"identifier":"dev.andidev.snaptocursor.wintest"}`, copied to
`C:\perf\exes\<name>-<hash>.exe`, run from one fixed path. One Windows Firewall prompt (the
first launch), answered by the owner; the rule is per path, so no prompt after that.

`cargo test` (debug): all pass on all three; PR 75 has one more unit test (524 vs 523).
`cargo clippy --all-targets`: PR 75 adds no warning. **PR 74 adds one**,
`clippy::blocks_in_conditions` at `src/app.rs:136` (a `match { perf_pids::building(label);
build(app) } { … }` scrutinee). main has 24 lib warnings, all present before these PRs.
Logs: `data/igpu-windows-2026-12-09/build/`.

## PR 75: recording CPU

`scripts/perf/win-rec-profile.ps1`, builds alternating, % of one core in `snaptocursor.exe`
(from `<label>-procs.csv`; the WebView2 processes add 2–3 together).

| Case | main | PR 75 | change | Laptop: main → PR 75 |
|---|---|---|---|---|
| Full display, pointer moving (3 runs each) | **100.9** (92.4–106.4) | **46.5** (44.0–46.7) | −54 | 79.5 (75.4–79.8) → 40.9 (39.9–40.9) |
| Full display, still | 83.1 | 27.1 | −56 | 69.7 → 21.5 ¹ |
| Area 800×500 (1000×622 px), pointer moving | 57.3 | 37.5 | −20 | 35.4 → 26.1 |

¹ The laptop's PR 75 still run was on a truly still screen (~1 frame/s); here the screen sent
~25 frames/s in both still runs (something on screen animates), as in the laptop's morning
runs (69.7).

Per thread: the threads started in `ntdll` (Media Foundation's work queues, where the software
colour conversion runs) take 47–61 % of one core on main and **2–5 %** on PR 75. The rest
(capture callback, writer, audio, tap, hooks) is 40–45 on both for the full display.

**No fallback.** None of PR 75's logs has "recording: writing without the GPU" or "no D3D11
device".

The relative saving is larger here (−54 %) than on the laptop (−49 %): the older CPU paid more
for the CPU colour conversion of a 1080p frame than the laptop's did for 2560×1600.

### Encoder chain (scripts build, `SNAPTOCURSOR_PERF_REC=1`)

| | `SNAPTOCURSOR_REC_EXPERIMENT=''` | `'copy,d3d'` (= PR 75) |
|---|---|---|
| App CPU, full display moving | 102.7 | 44.8 |
| Transform 0 | Video Processor MFT (category `302EA3FC…`), hardware false | same |
| Transform 1 | **NVIDIA H.264 Encoder MFT** (category `F79EAC7D…`), hardware true, no CLSID reported | same |
| `fit` (per frame) | 3.1–3.3 ms | 1.2 ms |
| readback / tap / mfbuffer | 0.9 / 1.2–1.4 / 1.6 ms | 0.9 / 1.3–1.7 / 1.7 ms |
| Frames/s from capture | 24.8–25.2 | 24.8–25.6 |

The laptop: same Video Processor MFT, then Intel Quick Sync (CLSID `4BE8D3C0-…`), hardware true.
Here Media Foundation picks NVENC instead; the Video Processor MFT reports hardware false in
both variants on both machines (it is a software MFT that uses the D3D11 device when it gets
one), and the CPU drop says it does: the ntdll threads go 58 → 5.

A hardware H.264 encoder is present and the D3D path works on this machine: **nothing for
case D**.

### Output

`scripts/perf/mp4info.mjs` on every take: **30.0 fps, constant 33 ms frames** in all 14 takes.

| Case | main | PR 75 |
|---|---|---|
| Full display, moving (Mbit/s) | 1.94 / 2.00 / 2.00 | 1.99 / 1.99 / 1.99 |
| Full display, still | 1.89 | 1.86 |
| Area, moving | 0.95 | 0.96 |
| Experiment none / copy,d3d | 1.99 | 1.98 |

Same bitrate between builds. (Lower than the laptop's 5.77: that was 2560×1600 with Quick
Sync; this is 1920×1080 with NVENC.)

**Colour** (`scripts/perf/win-colour-check.ps1`, new): a full-screen chart of the 18 patches
(6×3), the whole display recorded, a GDI screenshot 4 s in, the frame at 4 s decoded with
headless Edge (`win-colour-frame.html`), 30×30 averages at each patch centre:

| | max \|d\| vs screenshot | mean of per-patch max | white | worst patches |
|---|---|---|---|---|
| main | 2 | 0.94 | 255,255,253 | #00ffff, #f39c12, #c0c0c0, #ffffff (2) |
| PR 75 | **1** | **0.67** | 255,255,255 | — |
| Laptop main / PR 75 | 2 / 1 | 0.9 / 0.7 | 255,255,253 / 255,255,255 | |

The screenshot matched the expected colours exactly (0 on every patch). Same result as the
laptop, to the decimal.

## PR 74: memory S1–S9

`scripts/perf/win-baseline.ps1 -Run 1 -AppLog -NoDrag`, one run each, private bytes MB
(`summarize.mjs … windows-hide-2026-12-07/names.csv`; full tables in `mem/<build>-summary.md`).

| | main | PR 74 | change | Laptop `none` ² | Laptop `shrink` ² |
|---|---|---|---|---|---|
| S1 idle | 379 | **315** | −64 | 288 | 288 |
| S3 picker | 463 | 421 | −42 | 401 | 401 |
| S5 recording | 623 | 515 | −108 | 784 | 731 |
| S6 video editor | 729 | 556 | −173 | 1156 | 1039 |
| **S7 idle again** | 689 | **529** | **−160** | 489 | 401 |
| S8 after cycle 1 / 2 / 3 | 705 / 711 / 719 | 530 / 541 / 546 | −173 | 498 / 501 / 501 | 394 / 382 / 399 |
| **S9 5 min later** | 724 | **547** | **−177** | 499 | 399 |

² The laptop's `none` already had Settings on demand (`ce53ed8`); `shrink` is the experiment
that PR 74 makes the default. This PC's main has neither, so the PR's two parts show apart:

| At S9 | main | PR 74 | | Laptop none → shrink |
|---|---|---|---|---|
| GPU process | 433 | 348 | **−85** (shrink) | 243 → 171 (−72) |
| Main process | 43 | 25 | **−18** (shrink) | 86 → 56 (−30) |
| Renderers (all) | 186 | 115 | **−71** (Settings, Connect a Phone not built at launch) | 108 → 112 |
| Renderers #9, #10 (Settings, Connect a Phone, never shown) | 42 + 40, growing 30 → 42 and 27 → 40 over the run | gone | | gone in both |

- **The shrink saves about the same here** as on the laptop (GPU process −85 vs −72; main −18
  vs −30), and it holds over three more cycles (S8: 530 → 546, the renderers' own 1–4 MB each).
- **This GPU process is bigger**: 425–433 MB after use on main against the laptop's 241–243.
  NVIDIA's driver keeps more per surface; PR 74 takes it to 344–348, still well above the
  laptop's 171.
- S5 here is lower than on the laptop (fewer pixels: 1080p against 2560×1600).

Picker timing from the same runs' app logs (8 opens each, ms, median (min–max)):

| | main | PR 74 | Laptop none → shrink |
|---|---|---|---|
| shortcut→overlay visible | 93.5 (75–109) | 93 (79–104) | 46 → 54.5 |
| shortcut→frozen ready | 74.5 (62–90) | 80 (72–90) | 71.5 → 75 |

No measurable cost on show here; the slower absolute numbers are the older CPU and GPU.

## PR 74: focus and timing

`scripts/perf/win-hide-timing.ps1` and `win-picker-front.ps1`, PR 74 and main as reference:

| Check | PR 74 | main |
|---|---|---|
| Picker, Esc, wait 0/50/200 ms, type k: the app in front gets it | **9/9** | 9/9 |
| Esc, then the picker shortcut again after 0/50/100 ms: picker in front at full size (1920×1080) | **9/9** | 9/9 |
| …and after the next Esc, nothing visible but the two 18×18 helper windows | **9/9** | 9/9 |
| After a recording: a "SnapToCursor Picker" window still visible | **never** | never |
| Picker takes the foreground from another app (4 opens) | **4/4** | 4/4 |

After a recording stop the video editor ("SnapToCursor Recording", 1446×1019) opens and takes
the front, as designed, so k at 0–50 ms goes to the recording controls on both builds. At
200 ms, PR 74 had the editor in front and main had the text box; one try each, which is the
editor's own timing, not the hide path.

## What failed or differs from the plan

- **Not an iGPU-only machine** (see the top). Switching the BIOS to Hybrid would let the Intel
  UHD 630 drive the display and encode with Quick Sync, which mostly repeats the laptop's
  chain on an older Intel generation; not done.
- main is the merge base `d0046b3`, not today's `origin/main` (reason under Builds).
- One run per build for S1–S9 (as asked), so no spread there; the differences (−160 to −177 MB)
  are far beyond the laptop's run-to-run spread (at most 25 MB, S8 of `shrink`).
- The colour check needed two fixes before it worked: a take of 10 s or less is discarded by
  Esc in the video editor (`session.rs`), so the script records 15 s and sends no Esc; and Edge's
  stderr has to bypass PowerShell 5.1. The first two attempts made no take.

## Verdict

- **PR 75 works on an NVIDIA-only PC**: the D3D11 path is taken (no fallback), NVENC encodes,
  recording CPU halves (100.9 → 46.5 % of one core at 1080p, −20 for an area), and the output
  is the same: 30.0 fps, same bitrate, colours within 1 level of a screenshot (main: 2).
- **PR 74 holds here too**: −177 MB after use (−85 GPU process and −18 main from the shrink,
  −71 from Settings / Connect a Phone on demand), stable over cycles, no cost on picker show,
  and all focus/timing checks pass. One new clippy warning to fix.

Raw data: `docs/perf/data/igpu-windows-2026-12-09/` (`rec/`, `mem/`, `timing/`, `build/`).
