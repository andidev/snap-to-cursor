# Per-source sound files after the editor opens (macOS)

Date: 2026-12-16 · Status: proposed

## Why

Stop feels slow. Timings from the dev build (`recording timing:` log lines):

| Take | Stop | of which per-source files |
|---|---|---|
| 15 s, one piece | ≈ 520 ms | 19 ms |
| 23 s, 6 pieces (mutes, a pause) | ≈ 1150 ms | 764 ms |

The per-source files (`mic.m4a`, `computer.m4a` beside the take) are a re-encode of each source over
the whole take, so their cost grows with the take's length and its pieces; on a long take with mutes it
is seconds. Closing the take's own file (0.35–0.9 s) stays: the owner said a short wait behind the
pill's "Saving…" is fine.

## Goal

Stop no longer waits for the per-source files. The editor opens as soon as the take itself is ready;
the per-source files are written in the background and the editor picks them up when they are there.

## Non-goals

- Opening the editor before the take's own file is closed.
- Making the per-source files cheaper to write (approach C below; a later spike if Stop still feels slow).
- Windows and Linux recorders: unchanged.

## Anti-goals

- An export that silently ignores a mute the owner set (a muted source must never end up in the file).
- A take that fails, or loses its sound, because the per-source files failed: they stay optional, as today.

## Approaches

- **A. Background after the editor opens (chosen).** Removes the growing cost from Stop whatever the
  take's length. Costs a few new rules (below).
- B. Write them on the first mute press in the editor. Simplest, but the press itself would wait
  seconds on a long take, and the sound lanes wouldn't show per source. Dropped.
- C. Join the pieces without re-encoding. Possibly near free, but silent stretches without a re-encode
  may not play in sync in the editor's player; needs a throwaway test. Kept as a later option.

The owner picked A.

## Design

**Stop.** The Mac recorder's stop closes and joins the take as today, and still joins a *window's*
computer audio into the take before returning (that one goes into the video, so it can't wait). It no
longer writes `mic.m4a` / `computer.m4a`: it hands back the work to do (the pieces' sound files and
their lengths), and leaves those pieces' sound files on disk.

**Background job.** Right after the stop, the session starts that work on its own thread for the take's
folder. It writes the two files as today (`.part`, then renamed), removes the pieces' sound files, and
then tells the app the take's per-source files are ready (or failed, which just means no per-source
mutes, as today).

**Editor.** It opens without the per-source mute buttons and lanes while the job runs, and plays the
take's own sound, as it already does for a take without these files. When the app says the files are
ready, the editor gets their URLs (without re-reading the rest of its state: trim, mutes and format
stay as they are) and the buttons and lanes appear.

**Done.** An export that needs a per-source file (a source muted) waits for the job to end, then exports;
if the job failed, the export fails with a clear reason, as a missing file does today. Any other export
doesn't wait. A take sent straight to export (picked with ⌥) still gets its files in the background,
for a later Edit from its card.

**Esc, discard, restart.** The job is told to stop; it stops at its next step and removes what it wrote.
The take's folder is removed only after the job has let go of it. None of this makes Esc wait.

**Quit or crash mid-job.** On the next launch, leftover pieces' sound files and `.part` files in a
finished take's folder are removed; that take simply has no per-source mutes.

**Logs.** The `recording timing:` lines show the job's own time apart from Stop's.

## Left to the builder

- How the job's handle and stop flag live in the session, and how Done waits on it.
- The name and payload of the "files ready" event and the editor's small command to fetch the URLs.
- Tests: session tests with a fake recorder whose background work waits on a gate (Stop returns before
  it; Done with a mute waits; Esc during it doesn't wait and leaves no files); an editor test where the
  mute buttons appear on the event; a recorder rules test that stop no longer writes the files.
