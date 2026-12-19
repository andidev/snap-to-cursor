# Changelog

All notable changes to SnapToCursor are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

- **Crop: a dragged corner snaps to borders near the pointer.** Dragging a corner, the frame no
  longer jumps to a border that only runs along the far end of a side.
- **Crop: drag a side anywhere along it** to resize, not only at its middle handle.
- **Crop: ⌫ resets the frame** to the whole image, shown in the menu next to Reset.
- **Crop: the size label says ⌘ drags freely** (Ctrl on Windows and Linux) while you drag with
  snapping on, until you've used it once.

### Fixed

- **Crop snaps to a window's main borders.** A border that ran to the edge of the screenshot, such
  as a sidebar's edge or the line under a toolbar, was never found, so in a captured window the
  frame missed most of the borders worth snapping to. A thin separator now also counts as one
  border instead of two a pixel apart.

## [0.8.0] - 2026-12-19

### Added

- **Crop in the screenshot editor.** Press C (or the crop button after Hide) to trim a screenshot
  to what matters: drag the frame's handles, move it, or draw a new one, then Enter or ✓ Crop.
  The frame snaps to the borders it finds in the screenshot (panels, cards, windows), shown as
  blue guides; hold ⌘ (Ctrl on Windows and Linux) to drag freely, or turn snapping off with the
  magnet. Cropping is one undo step and keeps the pixels, so you can widen it again until Done;
  the copy and the saved file are exactly the crop.
- **Spotlight, a fourth rectangle fill.** Pick Spotlight in a rectangle's menu (after No fill,
  Tint and Solid) to keep that part of the screenshot as it is and dim everything around it, so
  attention goes there while the rest stays as context. Several spotlights share one dim, and
  arrows, text and other marks are never dimmed. It is remembered like the other fills.

### Fixed

- **Screenshots on the Mac catch windows that hide when they lose focus.** Windows such as iTerm2's
  hotkey window showed up half gone, as SnapToCursor took the keyboard before grabbing the screen.
  It now grabs first, then takes the keyboard, so they are in the image whole. The picker still
  shows at once.

## [0.7.1] - 2026-12-17

### Fixed

- **One clipboard history entry per screenshot or recording.** A capture is still ready to paste
  the moment you pick it or press Stop, but that copy, and the ones the screenshot editor makes as
  you mark it up, are now marked transient, so clipboard history (Maccy, Raycast, Win+V, Klipper)
  keeps only the copy Done makes. On Windows a screenshot's Done copy now appears in Win+V, where
  before it left none. A discarded capture still leaves nothing there. GNOME's Clipboard
  Indicator ignores the transient marking, so on GNOME the editor no longer re-copies as you mark
  up, and Done with no marks copies the image exactly as picked: an unedited screenshot leaves one
  entry there, an edited one two. On GNOME, Esc and recordings still leave one extra entry.

## [0.7.0] - 2026-12-16

### Added

- **Updates install themselves.** A new version downloads in the background, with no notification,
  and SnapToCursor restarts into it at a quiet moment: right after you log in, before you've
  touched the keyboard or mouse; after 10 minutes with no input; or just after the computer wakes,
  before you touch anything. It never restarts while you record (including the countdown and
  pauses), with a screenshot or video editor or picker open, during an export, while an agent waits
  for a capture, while a phone is sending, or while a pairing request waits. With Settings or
  Connect a Phone open it waits for 10 idle minutes. The menu item reads **Restart to Update to X**
  meanwhile, for when you want it now. **Settings → Install updates automatically** turns this off
  (on by default); then you get a notification and the menu item, and it installs when you click.
  The Linux `.deb` still opens the download page. A Mac install SnapToCursor can't write to
  tells you about the update and you click to install, as before. Updating from 0.6.0 or
  earlier still needs one click on the menu item; after that, updates install themselves.
- **"Updated to X" notification** after an update. On the Mac, click it to read the release notes;
  on Windows and Linux the menu shows **What's New in X** until the next update.

### Changed

- **Stopping a recording is faster.** The pill says **Saving…** the moment you press Stop, and the
  editor opens sooner: the separate mic and computer-audio files are written after it opens (Mac).
  Their mute buttons appear a moment later, and the take's sound plays on meanwhile. **Done** waits
  for them only if you muted a source.
- **The pill's mic and computer-audio buttons flip at once** while recording, and the timer no
  longer stalls during a mute.

### Fixed

- **Recording with the mic and computer audio on no longer quits SnapToCursor on the Mac** a few
  seconds into some takes. macOS now and then hands the mic's sound without saying its format;
  SnapToCursor now reads it as the mic's usual sound, so the mic's own lane keeps it too.
- **Mac notifications went missing** (an agent asking for a capture, a phone paired, a failed
  export, an update) once Settings or Connect a Phone had been opened.
- **Marks land under the cursor again** in the screenshot editor. Since 0.6.0, arrows, shapes,
  pencil lines and text were drawn about 35 points above where you drew them.
- **Typing text past the editor's edge** no longer shifts the caret, the mark's menu and the next
  marks away from the text you see.
- **The caret stays at the end of long text** in the screenshot editor; it used to drift past the
  last letter the longer the text got.

## [0.6.0] - 2026-12-15

### Added

- **SnapToCursor speaks Español, Português (Brasil), Deutsch, Français, 日本語, 简体中文 and Svenska.** The
  app follows your computer's language and the phone page your phone's; Settings → General →
  Language picks another. The translations are machine-made: report a line that reads wrong as a
  bug.
- **Request a feature…** in the SnapToCursor menu, and **Request a feature** at the bottom of
  Settings, open a feature request on GitHub. Ideas decide what gets built next.
- **Step tool (N)** in the screenshot editor: click to place numbered badges, 1, 2, 3…, or
  lettered ones, A, B, C… (its menu switches, and remembers it for the next screenshot).
- **Marker tool (M)**: a highlighter with its own remembered colour, painted under the other marks
  and blended with what's under it so text stays readable; ⇧ draws a straight line. Rectangles can
  be tinted with their colour, or filled solid.
- **Mute the mic or computer audio after recording**: the video editor shows a lane for each, and
  its mute silences that sound in the export.
- **Mute computer audio while recording**, from the pill, as the mic already could be.
- **Paired phones in Settings**: under the QR code, each phone with when it was paired and last
  seen, a Remove button for each, and Unpair all. A notification says when a new phone pairs.
- **Edit from the card**: the card after a screenshot has Edit, and so do phone photos and videos.
  Hold Alt (⌘ on the Mac) as you pick to skip the editor; Edit is still there on the card.
- **Turn the mic or computer audio on during a take**: a source that was off when the recording
  started can be turned on from the pill, or with **Turn On Microphone** in the menu bar or tray
  menu. While paused, it comes on with the resume. If it can't open, the pill says why.
- The video editor's bar has Mic and Computer audio buttons, which mute the same way as the
  buttons beside the sound lanes.

### Changed

- **The default shortcuts swapped: screenshots are ⌘⇧1 (Alt+Shift+1), screen recording ⌘⇧2
  (Alt+Shift+2).** A shortcut still on its old default moves to the new one once; one you chose
  yourself stays.
- **Each phone pairs for its own key**: scanning the QR code, opening an old link (old links and
  Home Screen icons keep working for a year and move over to their own key by themselves), or
  Ask to pair. Removing one phone no longer unpairs the others.
- Photos, videos and files from the phone go up in 4 MiB pieces that resume after a dropped
  connection ("Waiting for the network…").
- Mic and Computer audio are one toggle each, the same on every screen, and can be set before a
  take. Discard is a trash can that always asks first.
- **Clicking a window in the video picker records the area it covers**, which stays put if the
  window moves, so whatever comes up on top of it (a screenshot's picker and editor included) is
  in the video. ⇧-click records the window alone, as a click did before.
- A screenshot taken while recording shows in the video; the recording controls stay out of the
  screenshot on the Mac too, as on Windows.
- Mac: a take set to use a mic that isn't connected (say, AirPods used last time) starts without
  it, and the picker and the waiting screen say the mic isn't connected. Before, it recorded
  silence from it.
- The card fades out over a second, stays while the pointer is on it and a second after it
  leaves, and a new capture closes cards that are done.
- In the video editor, double-click the filmstrip to keep the whole clip; dragging a range is
  smoother.

- In the screenshot and video editors, hovering a button on the bar shows its name right away,
  under the bar, with its key where the button doesn't already show it. The bar sits higher, and
  the hint above it no longer covers the bottom of your screenshot.
- On the Mac, hold **⌘** instead of ⌥ when you let go of a pick to skip the editor: the same key
  as in the screenshot shortcut, as Alt already is on Windows and Linux.
- SnapToCursor opens no network port until you connect a phone, so Windows no longer asks about the firewall at first launch.
- On Windows and Linux, a portrait or upside-down video from the phone now offers Edit too, and
  its `<name> edited` copy plays the right way up. On Linux, Edit on a phone video needs
  GStreamer's H.264 decoder (`gstreamer1.0-libav` on Ubuntu).

### Fixed

- A file sent from the phone with a name like `. .zshrc` kept a leading dot in its saved name;
  leading dots and spaces are now all removed.
- Windows and Linux: after clicking a button in the video editor (a lane's mute, GIF), Enter
  clicked that button again instead of Done. The picker and the countdown had the same trap.
- When another app held the screen recording shortcut, Settings now says so, as it already did
  for the screenshot shortcut. Before, the shortcut silently did nothing.
- Windows: recording computer audio could corrupt memory and crash SnapToCursor.
- macOS: recording a window keeps every app's computer audio, and an MP4 exported after switching
  the source has one audio track.
- In the picker, a drag to the screen's edge reaches the edge.
- Pressing the screenshot shortcut while an editor is open takes the editor whole; on Windows it
  was caught fading out.
- Windows: pressing and letting go of Alt alone in the picker froze its hint until a click.
- Windows: the video editor opens clear of the taskbar, and on the right display when displays
  have different scales.
- Windows: with a save folder written with `/`, clicking the card opened the Desktop instead of
  selecting the file.
- The countdown's number sits in the middle of its circle.

### Security

- Everything between the phone and your computer is encrypted with the phone's own key
  (X25519 and XChaCha20-Poly1305), on top of the pairing check, so someone on the same network
  can't read or change what's sent. A page from before this version gets nothing until it pairs.
- Every SnapToCursor window on Windows has a Content-Security-Policy.

- A file sent from the phone is saved under a name a terminal reads as plain text: `$ ( ) ; | &`,
  backticks, `< >`, quotes, `! * ?` and brackets become `-` (so `Invoice (final).pdf` is saved as
  `Invoice -final-.pdf`). Letters in any script, accents, emoji and spaces are kept. Trailing
  dots and spaces are removed, and Windows device names such as `CON` or `NUL.txt` get a `_` in
  front.

## [0.5.0] - 2026-12-10

### Added

- In video mode the picker's Mic button shows how loud the microphone is: the mic icon fills
  from the bottom as you speak, so you can check the mic works before you pick. It shows only
  while Mic is on and allowed; the mic is never opened for it otherwise.
- While recording, the pill's Mic button shows the level too, and mutes the mic: click it to
  mute, again to unmute. Muted stretches are silent in the video. On a Mac each mute and unmute
  starts a new segment, as a pause does.

### Changed

- Screen recording starts as soon as you pick the window, area or screen: the step with the
  Record button is gone. In video mode the picker's toolbar has Mic (**M**), Show clicks
  (**C**) and when the recording starts (**T**): **Now**, after a countdown (**3 s** by
  default; any key during it cancels the recording), or **On key**, which waits on the
  countdown screen until you press any key (Esc cancels). Settings has the same choice under
  Start recording, and the countdown's length (3, 5 or 10 s).

### Fixed

- On a Mac, after a screenshot, SnapToCursor comes right after the app you switch to in ⌘Tab,
  as any app you just used does, instead of last. The video editor now shows SnapToCursor in
  the Dock and in ⌘Tab too, as the screenshot editor, Settings and Connect a Phone already did.
- macOS: after you answer a system prompt that came up over SnapToCursor (screen capture's
  Allow over the picker, Microphone over the recording's ready control), the window you were
  in has the keyboard again, so Esc and Enter work. Before, the keyboard went to the app you
  were in before, and the first click only brought SnapToCursor forward.
- macOS: ⌘Tab no longer takes the keyboard from the screenshot picker or the recording's ready
  control. Esc still cancels and Enter still starts the recording, as with macOS's own ⌘⇧4.
  Before, ⌘Tab switched to an app hidden behind the picker, which then got your keys until
  you clicked the picker.

## [0.4.1] - 2026-12-07

Check for updates whenever you like.

### Added

- **Check for Updates…** in the menu bar menu, and **Check now** in Settings, look for a new
  version right away and say what they found. Settings always shows the installed version and
  when it last checked.

### Changed

- The app checks for updates every 6 hours instead of once a day, and again when the computer
  wakes if the last check is over an hour old.

## [0.4.0] - 2026-12-07

Screen recording on the Mac, Windows and Linux, and screenshots with markup.

### Added

- Screen recording on the Mac: press ⌘⇧1 (or choose **Record Screen**) to pick a window, an area
  or a whole screen, then record with an optional microphone, computer audio, a ring drawn at each
  click and an optional 3 or 5 s countdown. A small pill (stop, pause, restart, discard) and the
  menu bar icon control it, and neither is in the video. The editor plays the clip, trims both ends
  on a filmstrip, and exports MP4 or GIF (up to 30 s) to the clipboard or a folder in the background;
  **Edit Last Capture** reopens it. Agents get a cheap overview from `get_latest_capture` (a contact
  sheet, the clicks and where the screen moved, as text) and can look closer with the new
  `get_recording_frames` tool. Needs macOS 15 and Screen Recording permission (Microphone, if you
  turn it on).
- Screen recording on Windows too: Alt+Shift+1, the same picker, controls, editor and agent
  tools. Windows.Graphics.Capture and Media Foundation record an MP4 at each display's own scale,
  WASAPI the mic and the system's sound; the controls are kept out of the video, and the tray
  icon's tooltip and a red dot show the time. The clipboard gets the file and its path. Needs
  Windows 10 version 2004 or later.
- Screen recording on Linux too: Alt+Shift+1 (a GNOME custom shortcut on GNOME, which also
  starts the app when it isn't running), the same picker, editor and agent tools, for an area or
  a whole screen, on GNOME (Wayland and Xorg) and KDE Plasma on Wayland (Plasma on X11 can't
  share the screen, and Settings says so). The xdg ScreenCast portal and GStreamer record VP8 and
  Opus in WebM (MP4 with plugins-bad and openh264 or a hardware H.264 encoder; its sound is AAC
  when GStreamer has an AAC encoder, else Opus); PipeWire's Pulse server gives the mic and
  computer audio. GNOME and Plasma ask once to share the screen and remember it. Wayland can't
  keep our windows out of the video, so the outline and the pill sit beside the area, and a whole
  screen has neither (the tray's red dot, GNOME's tray title and GNOME's Stop sharing still
  work). Clicks are shown on X11. The
  editor plays the take over a loopback address only it knows. Needs the ScreenCast portal and
  gstreamer1.0-pipewire and gstreamer1.0-plugins-good (Ubuntu's defaults).
- Screenshots on the Mac: press ⌘⇧2 to pick a window, an area or the whole screen, and mark it
  up with arrows, rectangles, multi-line text, pencil and blur in three sizes (keys A or L, R, T, P, B;
  ⇧, ⌥, ⌘D, ⌘⇧> / ⌘⇧< and the arrow keys work as in Figma; ⇧-click or ⌘A selects several marks to
  change, move or delete together). Going to the clipboard, it's there as soon as you pick,
  and Done replaces it with the marked-up image; going to a folder, Done saves it to your save
  folder. The editor's own toggle chooses. Agents get it from `get_latest_capture`. Needs
  macOS 14 and Screen Recording permission.
- Screenshots on Windows too: Alt+Shift+2 (Alt is where ⌘ is on a Mac keyboard), the same
  picker and editor (in the editor, Ctrl stands for ⌘).
  Every display at its own scale; windows are picked by their visible frame; the clipboard gets
  PNG and a bitmap, kept out of clipboard history so Esc leaves no trace. Opening a PNG or JPEG
  with SnapToCursor (Open with) edits it.
- Screenshots on Linux: Alt+Shift+2, the same picker and editor (Ctrl stands for ⌘). The screen
  is taken through the screenshot portal (GNOME asks once to allow it). On GNOME (Wayland and Xorg)
  the shortcut is a GNOME custom keyboard shortcut that SnapToCursor keeps up to date; on other
  X11 desktops it is a global shortcut. Wayland doesn't tell apps where windows are, so there a click takes the
  whole screen and a drag an area. Esc puts back what the clipboard held. SnapToCursor now runs
  in a systemd scope of its own, so GNOME knows it the same way however it was started: it asks
  once more for keyboard access after this update, and then never again per way of starting.
  Known issue: on GNOME with displays at different scales (and fractional scaling off), the
  picker on a display the pointer is not on can draw at the wrong size; the screenshot itself is right.
- While a screenshot is being edited, SnapToCursor shows in the Dock and in ⌘Tab, and the menu
  has Show Screenshot Editor, so an editor behind another window is easy to bring back.
- Connect a phone asks for Accessibility on a Mac before the first photo, with an Allow… button
  and a check once it's on, so the first photo is pasted rather than only copied.
- A photo the Mac could only copy because Accessibility was off has Paste again on the phone:
  allow it, click where the photo goes, and tap Paste again instead of taking it again.
- "Report an issue…" in the menu (and at the bottom of Settings) opens a bug report on GitHub
  with your SnapToCursor version and system already filled in.

### Fixed

- On a Mac, Settings and Connect a Phone no longer sink under every other window. While one
  is open, SnapToCursor shows in the Dock and in ⌘Tab, as it already did for the screenshot
  editor, so it can be brought back to the front.

## [0.3.0] - 2026-12-03

SnapToCursor for Linux.

### Added

- Linux (x86_64): pasting at the cursor, saving to a folder, videos, files and agent requests,
  as an AppImage (updates itself) or a `.deb` (its Get item opens the releases page). Tested on
  Ubuntu 24.04 with GNOME on Wayland and on Xorg, and with KDE Plasma 5.27 on Wayland and X11.
  On Wayland pasting uses the RemoteDesktop portal: GNOME asks once to allow keyboard access;
  KDE 5.27 doesn't remember it, so the first capture after each start pastes a moment late.

### Changed

- The phone page reloads itself when the computer serves a newer version of it, so a
  phone added to the Home Screen doesn't keep an old page after an update.
- The Mac download is now `SnapToCursor_X.Y.Z_macOS.zip` instead of a `.dmg`. macOS asks you to
  click "Open Anyway" once, for the app, instead of twice (for the `.dmg` and then the app).

## [0.2.0] - 2026-12-03

SnapToCursor for Windows.

### Added

- Windows 10 and 11 (x64): pasting at the cursor, saving to a folder, videos, files and agent
  requests, from a per-user installer that needs no administrator rights. The installer isn't
  code-signed: SmartScreen asks you to click "More info → Run anyway" once. Photos into
  Windows terminals are pasted with Alt+V, for Claude Code. Apps running as administrator
  can't be pasted into; the capture is copied and the phone says so.
- On Windows, a photo pasted into a text-only field (Notepad, a terminal) pastes its file path.

### Changed

- On the phone, a result that asks you to do something ("Copied… press Ctrl+V", "Unlock it",
  a note) stays until you tap OK or send again, instead of fading after 4 seconds.

### Fixed

- Updating while an agent waits for a capture asks once, not twice. It asks again only for a
  request that arrives during the download.

## [0.1.0] - 2026-12-03

The first public release, for macOS (Apple silicon and Intel).

### Added

- Take a photo, record a video or send any file from your phone, and it's pasted at the
  cursor on your Mac, or saved to Downloads or a folder you choose ("Goes to" on the phone).
- AI agents can ask you for a photo or video through MCP (`request_photo`, `request_video`,
  `wait_for_capture`, `get_latest_capture`). Any capture answers a request, and the agent is
  told when it got another kind. Videos come back as still frames plus the file.
- Pair a phone by scanning a QR code from the menu bar, or ask the Mac to pair from the phone.
  Pairing survives reboots and Wi-Fi reconnects.
- One phone can be paired with several Macs, each with its own name.
- Works in Safari and Chrome on iPhone, and Chrome on Android. Add the page to the Home Screen
  to open it like an app.
- Delete old captures automatically after a number of days.
- Updates: SnapToCursor tells you when a new version is out and installs it when you choose
  "Update" in the menu bar menu.
