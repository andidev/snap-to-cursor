# Start a recording on a key press: design

Approved by the owner on 2026-12-09 (short design, a small change).

## Why

After picking the area, the owner wants to control when the recording starts, when they want
to: right away, after a countdown, or when they press a key.

## What

- One **Start** setting with three values: `now`, `countdown`, `key`. It replaces the
  countdown's on/off switch (`countdown: bool`); the countdown's length (`countdown_s`: 3, 5 or
  10) stays.
- Saved settings carry over: `countdown: false` loads as `now`, `countdown: true` as
  `countdown`. A file with neither loads as `countdown` (today's default).
- **Picker toolbar** (Video mode): the timer button always shows the timer icon and the label
  `Now`, `3 s` (the real length) or `On key`. A click or T cycles now → countdown → key.
- **Waiting screen**: the countdown screen, with a keyboard icon in the circle instead of the
  number, and "Any key starts · Esc cancels". Any key starts except Esc (cancels) and a modifier
  pressed alone (⌘, ⇧, ⌥, ⌃); a click on the circle starts too. Recording begins when the key is
  pressed, so the press isn't in the video.
- **Settings**: a "Start recording" row: Right away / After a countdown / When I press a key;
  "Count down from" shows only with the countdown.

## Non-goals

- Using other apps while it waits: the waiting screen stays dimmed and takes the keyboard, as
  the countdown does.
- Resizing the area or toggling Mic while it waits (the picker already did those).

## Approaches

1. **Reuse the countdown phase** with no end time while waiting for the key (picked). The
   countdown screen, its window, keyboard focus and cancel path already exist.
2. Bring back the old ready step (Record button, resize handles): more to show and explain; the
   owner preferred the countdown's look.
3. A new phase and window: duplicates what the countdown has.

## Left to the builder

- Whether the waiting state is a new `Phase` or the countdown phase with a flag in the state.
- The Settings and toolbar wording beyond the labels above.
