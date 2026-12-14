# Windows: "lost audio" with a Bluetooth headset (2026-12-14)

**Finding: no audio is lost. The recorder writes exactly what Windows delivers. The exact-zero
stretches are real silence, and the headset only changes how often a take has any.**

## The report

On the PR #126 test pass (Windows 11, Sony WH-1000XM3 over Bluetooth), a 20 s take with the
default mic and computer audio had exact-zero audio in take.mp4 from about 2.0 s to 3.3–3.85 s,
plus later runs of 1–1.5 s. With the headset disconnected, the same headless test had none. The
hypothesis was that opening the headset's mic switches it from A2DP to hands-free (HFP), the
streams stall, and the Mixer zero-fills audio that arrives late (it keeps 150 ms ahead of the
take clock and at most 2 s queued).

## What was measured

Two temporary probes, not merged (the patch is kept with the session notes):

1. **Raw WASAPI trace**: process loopback plus the mic, read every 10 ms like the recorder
   does. Logged per packet: arrival time, frames, flags, device position and peak. Also logged
   every `IMMNotificationClient` event, gaps over 50 ms between packets, and reads that blocked
   for over 20 ms.
2. **Full-recorder take** (`WinRecorder`, main display, mic plus computer audio, 20 s). Logged:
   each time the Mixer was short of a source's frames, each pull that came out all zero,
   capture-loop stalls, late writer pulls, and per-source runs below one 16-bit step. The exact
   PCM handed to the writer was also dumped, to compare with the mp4.

Results with the headset connected (default output "Headphones (WH-1000XM3)"):

| Run | Mic | Result |
| --- | --- | --- |
| Raw trace, clip playing | Laptop "Microphone Array (Intel Smart Sound)", the default | Both streams 20.0 s of frames in 20.2 s. No packet gaps, no zero runs. |
| Raw trace, clip playing | "Headset (WH-1000XM3)", so A2DP → HFP | Opening the mic took **931 ms** (vs. ~200 ms). After that, no packet gaps or zero runs in either stream; computer audio went on. |
| Raw trace, clip started mid-trace | Laptop | One 170–180 ms read stall when playback started; the data arrived late, not lost. |
| Take, room quiet, clip paused | Laptop | The mix was all zero for almost the whole take. The mic stayed below one 16-bit step (peak −63 dBFS for 0.5 s, otherwise nothing). The Mixer was never short. |
| Take, continuous 440 Hz tone from another process, user counting aloud | Laptop | **No dropout of 5 ms or more** in the dump or in the mp4. The mic fell below one step only between words (≤ 0.3 s). |

In every take, the mp4's silences matched the dumped mix to the millisecond, so the Media
Foundation writer and the AAC encoder add nothing. The Mixer zero-filled only the first pull
after take time starts, plus occasional 1 ms shortfalls of loopback.

## Why it looked like loss, and why the headset matters

- The Intel Smart Sound mic array suppresses noise itself. In a quiet room it hands over
  samples below 1/32768, which become exact zeros when the mix goes to 16-bit. The no-headset
  baseline trace shows the same.
- Computer audio is exact zero whenever nothing plays, or in a quiet passage.
- **Without the headset**, computer audio comes out of the laptop speakers and the mic picks it
  up, so the mic is never fully silent and a take has no exact-zero stretches. **With the
  headset**, nothing reaches the mic, so a quiet moment in the room is digital silence in the
  take. (This part is inferred from the measurements above; it was not tested with the speakers
  on.)

## What this means for the recorder

- No fix to the Mixer, the capture thread or the writer: they lose nothing.
- Keeping late audio instead of zero-filling would not have changed these takes: nothing came
  in late.
- Waiting for the endpoint to settle is not needed for the laptop mic. With the headset's own
  mic as the input, the HFP switch makes opening the mic take about 1 s. `AudioCapture::start`
  opens the mic before take time starts, so this delays the start a little but loses nothing.
- To test mic audio, make a sound: a quiet room on this laptop records as exact zeros, with or
  without a headset.
