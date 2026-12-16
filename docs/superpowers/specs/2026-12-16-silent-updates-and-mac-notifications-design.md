# Silent updates and Mac notifications

Date: 2026-12-16. Agreed with the owner in conversation; calls marked *(builder's call)* or
*(my call)* were not discussed and can be changed.

## Why

The owner ran 0.5.0 for a day after 0.6.0 was published and never got it. Two things went wrong:

1. **The update never installs by itself.** The app checks 10 s after launch and every 6 hours
   (`updates.rs`), announces a new version once, and installs only when the owner clicks the
   menu item. A computer restart re-checks and installs nothing.
2. **The announcement never showed.** On the Mac, macOS refused it. The system log at the
   check (2026-12-15 23:55:46) says `usernoted: Legacy client dev.andidev.snaptocursor
   connecting to modern client. You can't mix modern clients with legacy clients` and then
   `Denying message`. Notifications are sent with `tauri-plugin-notification`, which uses the
   old `NSUserNotificationCenter`. The permission check that Settings and Connect a Phone run on
   every status load (`notification_status`, `delivery/macos.rs`) uses the new
   `UNUserNotificationCenter`. Once the new API has been touched in a process, macOS drops every
   old-API notification from it, without an error reaching the app. Since `update-notified`
   already holds `0.6.0`, the app will not try again for that version.

The second bug is not limited to updates: agent-request, phone-paired, export-failed and every
other Mac notification is dropped once a SnapToCursor window has loaded its status in that run.
The 2026-12-01 checklist passed only because Settings had not been opened first. Unit tests use
`FakeNotifier`, and the plugin returns `Ok` for a denied post, so nothing could see it.

People expect a menu bar app to keep itself current without asking (Chrome, VS Code, Slack,
Rectangle, CleanShot all update silently). A menu bar app rarely quits, so "install on quit"
alone would leave people weeks behind.

## Goals

- Mac notifications are delivered, whatever window was opened first.
- Updates install by themselves, never interrupting anything, without the owner doing anything.
- A computer restart ends on the new version.
- The owner can see that it updated, once, and can turn automatic installs off.

## Non-goals

- Changing the update server, signing, release workflow or update check schedule (10 s after
  launch, every 6 h, on wake if the last check is over an hour old).
- Linux `.deb` installs updating themselves (the package manager owns them; they keep opening the
  release page).
- Staged rollouts, update channels, or forcing an update.
- Windows and Linux notifications: the plugin works there and stays.

## Anti-goals (a failure even if it works)

- An update that closes an editor with unsaved marks, cuts a recording or export, drops an
  agent's waiting request, or breaks a phone upload.
- A restart while the owner is using the computer and might press a shortcut.
- A dialog or prompt for an automatic update.
- Losing Accessibility or Screen Recording permission across an update (not a risk while the
  update is signed with the same `andidev` certificate, which the release workflow checks).

## Approaches considered

**Notifications.** One sensible way: a Mac notifier on `UNUserNotificationCenter`, the API the
permission check already uses. Moving the check to the old API builds on a deprecated API;
waiting for the plugin to switch has no date.

**Updates.**

- **A. Install on disk at once, restart at a quiet moment (chosen).** On the Mac and the
  AppImage, the updater already replaces the app on disk while the old one runs (today's
  "installed for next launch" path, `download_and_install`). So the update is put in place as
  soon as it is found, and the quiet moment only needs a ~2 s restart. A computer restart lands
  on the new version with nothing more to do. Windows can't replace a running app: its installer
  closes the app, so Windows downloads at once and runs the installer at the quiet moment, which
  reopens the app. Trade-off: two paths to build and test.
- B. Download only, install and restart at the quiet moment on every system. One path, but a
  computer restart starts the old version, which must check, download and restart again 10–30 s
  after login, and an app that quits before a quiet moment loses the download.

The owner chose A because it reuses what the Mac updater does today and a computer restart just
works.

## Design

### 1. Mac notifications on `UNUserNotificationCenter`

- A `MacNotifier` (implements `Notifier`) replaces `TauriNotifier` on macOS. Every call site
  keeps calling `Notifier::notify`; on Windows and Linux `TauriNotifier` stays.
  `tauri-plugin-notification` stays a dependency for those two *(builder's call: whether to drop
  it from the macOS build)*.
- The first post asks for permission (`requestAuthorizationWithOptions` for alert and sound),
  then posts with `addNotificationRequestWithCompletionHandler`. Later posts skip the request
  when the status is already authorized. A post made while the permission question is still open
  waits for the answer, then posts or is dropped.
- A refused or failed post (permission denied, error in the completion handler) is logged with
  its reason. It is not reported as sent.
- Guard like `notification_status`: in a binary without an `.app` bundle (tests, unbundled dev
  run) the notifier only logs, since `UNUserNotificationCenter` aborts there.
- A notification can carry an action for a click. For now the only one is the "updated"
  notification opening the release notes (below). Clicks are handled by a
  `UNUserNotificationCenterDelegate`; with no action, a click does nothing new.
- Settings' notification status now matches what sending does, since both use the same API.
- A `#[ignore]` Mac test (run by hand, as the other Mac tests are) loads the status first, the
  order that broke, then posts and checks that the request was accepted (no error in the
  completion handler, and it appears in `getDeliveredNotifications`).
- The manual checklist gains a row: open Settings, then trigger a notification (for example an
  agent request with no phone), and see the banner.

### 2. Silent updates

**Setting.** Settings → General gets **Install updates automatically**, on by default, saved
with the other settings. Off means today's behaviour exactly: a notification for a new version
(now delivered on the Mac), the menu item, Check now, install on click. On a Linux `.deb` install
the switch isn't shown (it can't update itself).

**When a new version is found** (scheduled check, wake check or launch check) and the setting is
on:

- No "new version" notification.
- **Mac and AppImage:** download and put it in place on disk at once
  (`download_and_install`), then wait for a quiet moment to restart.
- **Windows:** download at once and keep the bytes in memory (`Update::download`), then run the
  installer (`Update::install`) at a quiet moment. If the app quits first, the next launch checks
  and downloads again.
- While waiting, the menu's update item reads **Restart to Update to X** and restarts (or runs
  the installer) when clicked, with today's confirmation if an agent is waiting *(my call: lets
  the owner take it early)*.
- A failed download is logged and retried at the next check; it shows nothing *(my call)*.
- A newer version found while one is waiting replaces it.
- **A Mac install the app can't write to** (for example a standard user with the app in an
  `/Applications` they don't own) would make the updater ask for an administrator password.
  Before taking the automatic path, the app checks that it can write to its own `.app` and the
  folder holding it. If it can't, it falls back to today's click-to-install for that version,
  with the "new version" notification, so the owner still hears about it *(my call)*. Windows
  installs per user (`installMode: currentUser`), so it never asks for an administrator.

**Quiet moment.** The restart (or Windows installer) runs only at one of these moments, and only
if the app isn't busy:

1. **Launch**, which covers login after a computer restart: once the update is ready (Windows:
   downloaded; on the Mac a computer restart has already started the new version, so this only
   matters for a launch that found the update itself). It counts as quiet only if there has been
   no keyboard or mouse input since the app started (the same idle reading as below, compared
   with the app's start time). If the owner has already started working, the launch moment is
   skipped and the update waits for the next idle or wake moment *(owner's decision: a restart
   20–60 s after login must not cut in on someone already typing)*.
2. **Idle**: no keyboard or mouse input for 10 minutes, read from the system (Mac
   `CGEventSourceSecondsSinceLastEventType`, Windows `GetLastInputInfo`, Linux the session's idle
   time where the desktop offers it, such as `org.gnome.Mutter.IdleMonitor` or
   `org.freedesktop.ScreenSaver.GetSessionIdleTime`; where none is available, idle never fires
   and launch and wake still do) *(builder's call: the Linux source)*.
3. **Wake** from sleep, before any input since waking.

The idle check runs on the existing 10-minute tick or a shorter one *(builder's call)*.

**Busy** means any of:

- a recording, including its countdown, the wait for a start key, and while paused;
- the screenshot or video picker is open;
- the screenshot or video editor is open;
- an export is running;
- an agent is waiting for a capture (`queue.pending()` not empty);
- a photo, video or file is being received from a phone;
- a pairing request is waiting for an answer;
- the Settings or Connect a Phone window is open, except at the idle moment: after 10 minutes
  with no input, closing it loses nothing, since Settings saves each change as it is made *(my
  call)*.

A busy app skips that moment and waits for the next one. The check is made immediately before
restarting, so a shortcut pressed a second earlier wins.

**Never at shutdown.** On quit or logout the app does nothing extra. On the Mac the new version
is already on disk, so the next launch is the new version. On Windows the next launch checks and
downloads again.

**After updating.** The first launch on a version newer than the one it last ran shows one
notification: **Updated to X**, with the text "See what's new". Clicking it opens the release
notes page for that version on GitHub. It shows however the update got there (automatic restart,
a click on the menu item, a computer restart, or a download by hand), and not on a first install,
when there is no last version *(my call: one rule, a `last-version` file beside
`update-notified`, written at every launch)*. On Windows and Linux, where the plugin
has no click action, the text says the notes are in the menu, and the menu shows **What's New in
X** until the next update *(builder's call whether this item stays for every version)*.

### 3. Rollout

- 0.5.0 and 0.6.0 install only on click. The version that ships this is installed by clicking
  the menu item once; after that, updates install themselves. The changelog says so.
- The README's "How do I update?" FAQ, "Stays up to date" feature, and the site describe the new
  behaviour and the setting.

## Constraints

- Release builds only: debug and e2e builds never check (`should_check`), and never restart.
- The confirmation when an agent is waiting stays for clicks; the automatic path never asks, it
  waits (an agent waiting counts as busy).
- `restart` must still discard an open editor's state as today (`discard_on_exit`), though an
  open editor means busy, so an automatic restart never meets one.
- All new strings go through Fluent with the eight shipped languages (machine translation, as
  today).
- Tests for the rules (busy, quiet moment, which notification, Windows vs Mac path) are unit
  tests with fakes, like `install_with` today; the Mac notifier has the hand-run test above.

## Left to the builder

- Where the busy signals come from (recording session state, picker and editor windows, export
  jobs, `queue`, phone upload state, `pair_requests`, window visibility) and how they're gathered
  into one check.
- How the wake moment is detected. *(As built: from the time the computer has spent asleep — a
  sleep-inclusive minus a sleep-exclusive monotonic clock — never the wall clock, so a clock change
  or a stalled timer can't look like a wake.)*
- Whether the Windows installer runs in passive mode (today's default) or quiet mode; quiet is
  preferred if the app reopens by itself after it.
