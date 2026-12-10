# Recording token test

Does an agent find a UI bug in a screen recording more cheaply through SnapToCursor's MCP
overview than through the raw video or 1 fps frames? Recording doesn't ship unless it does.

## The pieces

| File | What it is |
|---|---|
| `fixture/index.html` | A made-up checkout page with three switchable bugs: `#jump` (the Delivery options panel sits at 0 for 300 ms of its 600 ms slide, then jumps to 240 px in one frame), `#double` (two quick clicks on Place order place it twice), `#wrong` (after Apply coupon, Total shows 139.00 for 3 s, then 129.00). It looks the same for every bug. |
| `record_fixtures.py` | Records the three fixtures with the app's real pipeline (`examples/record_fixture.rs`: `MacRecorder` + `RecSession`, no GUI) into real store folders under `out/captures/rec_*`, and writes `out/captures/truth.json`. |
| `windows.swift` | Finds the fixture window's id and bounds for `record_fixtures.py`. |
| `frames_1fps.py` | Arm B's frames: `examples/frames_1fps.rs`, the app's own `frames_between` and `to_agent_jpeg`. No ffmpeg. |
| `run.py` | Runs the arms, grades the answers and writes the table with PASS or FAIL. |
| `fixtures/v1/` | The three recordings and `truth.json`, frozen and committed (15 MB; see its README). Never re-record v1; make v2. |
| `history/` | One small JSON summary per run (`<stamp>.json`, written by `run.py` at the end of each run; numbers only, no raw output). |
| `out/` | Scratch, git-ignored: results with raw output, new recordings (`out/captures/`), and `out/staged/<version>/`, the copy of the fixtures the arms read (see below). |

`examples/mcp_eval_stdio.rs` is arm C's MCP server: the app's own `SnapServer` over stdio,
serving `out/staged/v1` with one recording set as latest (its `captured_at` moved to now in
memory, so `get_latest_capture`'s default 15-minute window finds it).

## The arms

Every run is `claude -p` with the same prompt, `The user says something in this screen
recording looks wrong. What is it, and when?`, in an empty temp folder, with
`--setting-sources project --disable-slash-commands --strict-mcp-config`, so neither the repo's nor the user's
settings, plugins or MCP servers load.

- **A**: the prompt plus the path of a copy of `video.mp4`, alone in `out/video/<bug>/` (its
  only `--add-dir`), so the contact sheet, tap frames and events beside it in the recording
  folder are out of reach. Tools: Bash (ffmpeg is installed) and Read. (The stored A
  results, run `2026-12-05_12-50-10`, predate this: A's folder was the recording folder.)
- **B**: the prompt plus the 1 fps frame paths (file names carry the time). Tool: Read.
- **C**: the prompt only, with the SnapToCursor MCP server. Tools: `get_latest_capture` and
  `get_recording_frames` only (no built-in tools).

`run.py` uses `--output-format stream-json --verbose` (its last line is the same object as
`--output-format json`) so it can also count the tool calls.

## Grading and the pass mark

A grader `claude -p` reads each answer and says whether it found the bug and what time it
gives. The time is on time when it lands within 0.5 s of the bug's known time; for `#wrong`
the wrong total is on screen for 3 s, so anywhere in that stretch counts. Ranges count when
they touch the window and are no wider than it plus 1 s.

Known times are measured on the video: the first click is found as the first 30 fps frame
whose JPEG size jumps (cursor and click ring appear), then `#jump` adds 0.3 s, `#double`
adds the gap to the second click, and `#wrong` spans 3 s from the click. The click times in
`record.json` are when the click happened, on the video's clock; the click ring shows in
the video up to about 2 frames later, and the page reacts to what is on screen, so the
video time is used (`truth.json` keeps both, as `clicks_s` and `video_click_s`).

PASS when, for every bug, C is correct (found and on time) at least as often as A and as B,
and its mean tokens (input + cache creation + cache read + output) are at most half those
of the cheapest arm that was correct at least once.

## Running it

```sh
# Record the fixtures (Screen Recording and Accessibility for the terminal; a throwaway
# Chrome window opens at 80,80 and gets clicked, so leave the Mac alone for ~6 minutes).
perl -e 'alarm 900; exec @ARGV' python3 scripts/eval/recording-tokens/record_fixtures.py

# The fixtures are already committed (fixtures/v1). Only record to make a new version: record
# into out/captures, copy it to fixtures/v2, and pass --fixtures v2.

# The plan: 3 recordings x 3 arms x 5 runs = 45.
python3 scripts/eval/recording-tokens/run.py --dry-run

# The eval, in the background.
perl -e 'alarm 3600; exec @ARGV' python3 scripts/eval/recording-tokens/run.py --jobs 3

# Grade an earlier run again.
python3 scripts/eval/recording-tokens/run.py --regrade scripts/eval/recording-tokens/out/results/<stamp>
```

Results land in `out/results/<stamp>/`: `raw/` (each run's stream, parsed numbers, command
and grade), `results.json` and `results.md`. At the end `run.py` also writes
`history/<stamp>.json` (commit, model, fixtures version, arms, per bug and arm: found, on time,
correct, mean/min/max tokens, cost, time, tool calls, baseline and net tokens; the verdicts and a
note from `--note "..."`). Commit it with the change it measured. `--no-history` skips it for
scratch runs.

`run.py` runs on `fixtures/v1` unless `--fixtures v2` (or a folder path) says otherwise. It
copies the fixtures to `out/staged/<version>/` first and writes this machine's absolute paths
into the copy's `record.json` and `truth.json`; the committed files hold relative paths only, so
nothing personal is in git and nothing in `fixtures/` is ever written to.

## Comparing runs

```sh
python3 scripts/eval/recording-tokens/run.py compare             # latest vs the previous comparable run
python3 scripts/eval/recording-tokens/run.py compare 14-02-22    # that run vs its predecessor
python3 scripts/eval/recording-tokens/run.py compare 13-36-17 14-37-28   # A (old) then B (new)
```

Per bug and arm it prints correct (old > new), mean tokens (old > new), the delta (absolute and
%), the pass mark's bar (half the cheapest A or B that found the bug) and PASS or FAIL for C. It
flags it when the model or fixtures differ between the two runs (then the numbers are not
comparable), and when a run reused arms from an earlier one. "Comparable" for the default
means same model and fixtures, and arm C run. Judge a change by C's tokens and correct count
against the run before it, not against the pass mark alone: the run-to-run spread is large
(`jump` C ranged 54k to 192k across 5 runs of one arm), so read a delta against the min–max in
the history file, not as a point value.

## When to rerun

Rerun arm C after any change to:
- the overview text;
- the MCP tool descriptions or schemas;
- the contact sheet;
- motion detection or events;
- frame and drill-down defaults.

```sh
perl -e 'alarm 3600; exec @ARGV' python3 scripts/eval/recording-tokens/run.py --arms C \
  --reuse scripts/eval/recording-tokens/out/results/<latest full run> --note "what changed"
```

About 20 minutes and $5. `--reuse` needs the latest full run's folder in `out/results/`; if it
is gone, rerun all arms. Rerun all arms (about $20) when the default model changes, and every
few months, because A and B baselines drift with models. Always finish with
`run.py compare`.
