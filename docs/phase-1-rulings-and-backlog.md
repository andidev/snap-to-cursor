# Phase 1: decisions made during the build, and the backlog

The plan was executed subagent-driven. These are the calls the controller made on the owner's behalf, in order. Each one says what it costs if it was wrong.

## Rulings

- **R0.** Rust is reached through a per-command `PATH` export, because editing `~/.zshrc` was refused. *If wrong: none.*
- **R1.** Task 3 updated the temporary Task 2 capture page to send the token, so the owner's gate test kept working until Task 6 replaced the page. *If wrong: a trivial page edit.*
- **R2.** Task 2 set up vitest, jsdom and testing-library in apps/phone, and Task 3 added the first tests. *If wrong: the config moves one task.*
- **R3.** The MCP progress interval is injectable for tests instead of pausing the tokio clock, which deadlocks with real sockets. *If wrong: no effect on behaviour.*
- **R4.** Autostart is enabled only in release builds, because debug runs had registered a LaunchAgent pointing at `target/debug`. *If wrong: the owner toggles it in Settings.*
- **R5.** The Task 2 iPhone gate was run by the owner, not the implementer. *If wrong: none.*
- **R6.** The gate result went into the Task 3 commit body, with no history rewrite. *If wrong: none.*
- **R7.** Expiry is timer-driven (`Queue::run_expiry`) and broadcasts, so stale cards leave the phone. This overrides the plan's "swept lazily", because the spec rules out stale or hanging requests. *If wrong: one extra background task.*
- **R8.** The manual iPhone checks for Tasks 6 and 7 were moved to Task 9, once the QR code existed. This kept the token out of chat. *If wrong: a phone-page bug surfaces three tasks later.*
- **R9.** The `request_video` description says it blocks until the person sends, declines, or the wait ends. *If wrong: none.*
- **R10.** rmcp's 5 s grace period when a session closes is accepted. In that window an orphaned waiter could collect a capture. *If wrong: one lost capture, which the owner retakes.*
- **R11.** The stdio shim forwards cancellation and progress. Its tests use a no-launch env override. *If wrong: small.*
- **Task 8.** The not-running test splits by layer: wait 0 in the spawned-binary test, and the 1 s wait covered in-process. The not-running result has `is_error: true`. *If wrong: none.*
- **Task 9.**
  - The Unpair confirmation happens inside the window.
  - `stdio_command` is set to `current_exe`.
  - Every command was given a time limit.

  *If wrong: none.*
- **R12.** Task 10 waited for the owner's Task 9 checks. *If wrong: some idle time.*
- **R13.** Plan addendum, run before Task 10:
  - Task 11: liveness, and revoke ends streams.
  - Task 12: automated iPhone e2e.

  *If wrong: the Task 12 effort, if device automation proved flaky. It didn't.*
- **Task 11.**
  - Mac-side presence uses `TCP_RXT_CONNDROPTIME` set to 15 s on phone sockets (macOS).
  - The revoke-versus-subscribe race is closed by subscribing first, then re-checking the token.

  *If wrong: small.*
- **Task 12.**
  - Liveness is tested with a debug-only hook that pauses SSE writes, because the device tunnel runs over Wi-Fi.
  - Signing uses the Personal Team only.
  - Actions only the owner can do were handed back to the owner.

  *If wrong: none.*
- **R14.** One tap to send. The upload starts when the camera returns, with Cancel and Try again. iOS's Use Photo button stays. *If wrong: the owner loses a last look before sending.*
- **Task 13.**
  - The debug-only `/debug/capture-stall` hook is accepted.
  - Retake sits next to Try again.
  - A Cancel that lands after the Mac has saved the capture still delivers it, and the card says the request is gone.

  *If wrong: small.*
- **R15.** Task 10 was split: the implementer did the release config, the docs and the CLI timing; the owner does the desktop app and Cursor timings, approves the install, and runs the checklist. *If wrong: one more round trip.*
- **R16.** The final-review fix wave covered:
  - The release build always embeds a fresh phone page.
  - The video example in the tool description.
  - The shim reconnects and retries once.
  - The resolved deadline is extended.
  - fmt and clippy.
  - Debug builds use the `SnapToCursor-dev` data folder.

  *If wrong: small.*

## Still open from phase 1, to be tested in normal use

- Claude desktop app (stdio) and Cursor: timeouts and an end-to-end capture. See `client-timeouts.md`.
- Checklist item 2 (Mac IP change with the `.local` bookmark) and item 5 (reboot, then the app starts at login).

## Backlog

From the owner:
- Mask the pairing token in Settings. It appeared in a screenshot and a photo during testing. The QR code still carries it.
- Settings warns when notifications or a Focus mode block SnapToCursor, with buttons that open the right System Settings pane.
- A clearer message when a link is from an old pairing.
- Perhaps a regular Dock app instead of menu-bar only. Undecided.
- App icon and menu-bar template icon designs.

From reviews:
- Video frames are 360×480. This is iOS's quality for `<input capture>` video and the page can't raise it. Document the limit.
- Add a React error boundary to the phone page. A render crash otherwise shows a blank page.
- `get_status` runs on the main thread every 2 s and spawns `scutil`. Make it async or cache the hostname.
- The token is regenerated on any read error of the token file, which unpairs the phone without telling anyone.
- The shim's retry could duplicate a request if the loopback stream breaks mid-call while the app is alive. It's rare; add a code comment.
- The build.rs release guard accepts a placeholder that a debug build wrote, when someone runs `cargo build --release` directly. `cargo tauri build` is safe.
- Test gaps: Declined versus the SSE race, unmount-abort, Retake, re-picking after Cancel, the Origin check on non-POST requests, the full hold of the capture stall.
- e2e polish:
  - list Node, Xcode, rustup and perl as prerequisites
  - bound `lsof`
  - kill whole process groups on timeout
  - flush the last partial log line
  - redact Safari failure screenshots
- Copy: "Upload failed" shown for a failed decline. "Port in use" shown for any bind error.
- Smaller items: refactor the sidecar path to `Store::remove`; Mac-side settings nits (silent clipboard failure, duplicated `MCP_NAME`, commands↔app dependency).
