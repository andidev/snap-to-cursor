# Recording token test: results, 2026-12-05

Harness: `scripts/eval/recording-tokens/` (see its README). Spec: `docs/superpowers/specs/2026-12-05-screen-recording-design.md`, Acceptance 2.

Prompt for every arm: `The user says something in this screen recording looks wrong. What is it, and when?`

Model: the `claude -p` default (`claude-opus-5[1m]`), also used as the grader. Each arm runs 5 times per bug.

**Pass mark** (the owner's): C finds every bug at least as often as A and B, and uses at least 50% fewer tokens than the cheapest arm that also found it.
- "Finds" means the grader says found, and the time given is within 0.5 s of the known time (anywhere in the 3 s window for `wrong`).
- Tokens are input + cache creation + cache read + output, as `claude -p` reports them, as the mean over runs.

The three bugs, on recordings made with the app's real pipeline:
- **jump**: a panel jumps 0 → 240 px in one frame; the known time is 2.33 s.
- **double**: two quick clicks place the order twice; 2.22 s.
- **wrong**: the total shows 139.00 for 3 s, then 129.00; 2.03–5.03 s.

The three arms:
- **A**: `video.mp4` path, with Bash (ffmpeg) and Read.
- **B**: 1 fps frames, with Read.
- **C**: SnapToCursor's `get_latest_capture` and `get_recording_frames` only.

## Fixed overhead

The cost of one `claude -p` call with a no-op prompt and the arm's own flags, 3 runs each:

| Arm | Tokens |
|---|---|
| A (Bash, Read) | 6,021 |
| B (Read) | 4,798 |
| C (MCP, 2 tools) | 5,921 |

Every turn re-reads this overhead plus everything returned so far. Cost is therefore driven by the number of turns and by large images returned early.

## Iteration history

| Run | Product at | jump C | double C | wrong C | Verdict as written |
|---|---|---|---|---|---|
| `2026-12-05_12-50-10` (all arms) | `f79e9bb` | 5/5, 623,820 | 5/5, 37,694 | 5/5, 75,237 | **FAIL** (tokens, all three) |
| `2026-12-05_13-27-30` (C only, iteration 1) | `f605f4e` | 5/5, 99,969 | 5/5, 25,282 | 5/5, 22,972 | PASS (wrong by 268 tokens) |
| `2026-12-05_13-36-17` (C only, iteration 2) | `2ab3c08` | 5/5, 123,743 | 5/5, 20,768 | 5/5, 19,506 | **PASS** |

**Baseline diagnosis** (run `12-50-10`):
- **jump:** the contact sheet stopped at 0:05.8 of 8.4 s. Every jump run first pulled 10 uncropped 1568 px frames of the tail, about 22k tokens, which were then re-read on every later turn.
- **jump:** nothing in the overview marked the 2.3 s change as a jump, so agents kept probing: 4–16 frames calls, 239k–859k tokens.
- **wrong:** the sheet never showed 129.00, so agents hunted for it with 2–5 frames calls.

**Iteration 1** (`f605f4e`):
- **Contact sheet:** the first and last frames, then the frame after and before each motion range. Stamps switch to hundredths when two neighbouring tiles would otherwise read the same.
- **Motion text:** lines of 0.1 s or less end in `, sudden (under 0.1 s)`.
- **Drill-down:** `max` defaults to 8, each image is capped at a 1024 px long edge, and each call at 3 MP. Scaled images are noted in the text.
- **Wording:** the descriptions steer agents to the sheet first, then to one narrow, cropped call.

**Iteration 2** (`2ab3c08`):
- **Settling motion:** a change that starts on the take's first frame and is over within 200 ms (focus or window chrome as recording starts) is dropped.
- **Strict times:** `m:ss` with seconds ≥ 60 is refused, with an error that shows both accepted forms.
- **Overview:** it now says frames aren't needed when the sheet already shows what changed.

The fixtures' `contact.jpg` and `media.motion` were remade in place from their tap frames with `examples/regen_overview.rs`, not re-recorded.

## Run 1: all arms, before tuning (`2026-12-05_12-50-10`)

| Bug | Arm | Correct | Tokens (mean) | Cost $ | Tool calls |
|---|---|---|---|---|---|
| jump | A | 3/5 | 927,580 | 1.3764 | 35.0 |
| jump | B | 0/5 | 38,072 | 0.3148 | 9.0 |
| jump | C | 5/5 | 623,820 | 1.4883 | 10.8 |
| double | A | 5/5 | 125,324 | 0.3657 | 11.2 |
| double | B | 4/5 | 57,031 | 0.3526 | 10.4 |
| double | C | 5/5 | 37,694 | 0.1645 | 2.6 |
| wrong | A | 5/5 | 206,897 | 0.4559 | 15.8 |
| wrong | B | 5/5 | 46,479 | 0.2807 | 8.0 |
| wrong | C | 5/5 | 75,237 | 0.2878 | 5.0 |

Verdict: **FAIL**. C was correct on every run but used too many tokens on all three bugs: 67%, 66% and 162% of the cheapest finder.

## Run 2: final C against the stored A and B (`2026-12-05_13-36-17`)

| Bug | Arm | Correct | Tokens (mean) | min–max | Net of fixed overhead | Cost $ | Tool calls |
|---|---|---|---|---|---|---|---|
| jump | A | 3/5 | 927,580 | 326,594–1,562,355 | 921,559 | 1.3764 | 35.0 |
| jump | B | 0/5 | 38,072 | 34,385–52,141 | 33,273 | 0.3148 | 9.0 |
| jump | **C** | **5/5** | **123,743** | 54,069–191,765 | 117,822 | 0.4742 | 7.4 |
| double | A | 5/5 | 125,324 | 83,708–212,613 | 119,302 | 0.3657 | 11.2 |
| double | B | 4/5 | 57,031 | 47,301–59,561 | 52,233 | 0.3526 | 10.4 |
| double | **C** | **5/5** | **20,768** | 14,142–26,901 | 14,846 | 0.0962 | 1.6 |
| wrong | A | 5/5 | 206,897 | 74,144–390,627 | 200,875 | 0.4559 | 15.8 |
| wrong | B | 5/5 | 46,479 | 46,386–46,580 | 41,681 | 0.2807 | 8.0 |
| wrong | **C** | **5/5** | **19,506** | 14,374–23,579 | 13,585 | 0.0829 | 1.6 |

Margins under the bar (bar minus C's mean):

| Bug | Bar | C mean | Margin |
|---|---|---|---|
| jump | 463,790 (half of A) | 123,743 | 340,047 (C at 13%) |
| double | 28,516 (half of B) | 20,768 | 7,748 (C at 36%) |
| wrong | 23,240 (half of B) | 19,506 | 3,734 (C at 42%) |

**Verdict on the pass mark as written: PASS.** C is correct 5/5 on each bug, at least as often as A and B, at 13%, 36% and 42% of the cheapest finder's tokens.

**Second verdict, on net tokens (not the owner's pass mark):** PASS. Net of each arm's fixed overhead, C is at 13%, 28% and 33%.

## Concerns that remain

- **Two cost modes.** On `wrong` and `double`, C runs either answer from the overview alone (about 14k tokens) or add one confirming frames call (about 23k). On `wrong`, 2 of 5 runs answered from the overview and 3 of 5 confirmed; on `double` it was the same 2 and 3. A single confirming run (up to 23,579 on `wrong`) can sit just over the per-bug bar; the pass rests on the 5-run mean.
- **jump drifted up.** It rose from 100k in iteration 1 to 124k in iteration 2, within run-to-run noise (54k–192k). Agents still spend 1–3 calls on the last tile (0:06.9 of an 8.4 s recording): the tap keeps no frames after the screen's last change, so the sheet can't show 8.4 s.
- **A and B were not rerun.** C was compared with A and B from `12-50-10`, so A and B's own variance is not re-sampled. A's jump runs ranged from 327k to 1.56M.
- **Small sample.** n = 5 per arm, with the default model; the same model grades.
- **Spec-pinned strings, for the owner:**
  - Motion lines of 0.1 s or less carry the `, sudden (under 0.1 s)` suffix.
  - Contact tiles are now first, last, and before/after pairs.
  - Stamps may show hundredths.
  - Settling motion at the first frame is dropped from the motion list.
