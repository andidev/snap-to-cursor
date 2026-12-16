# SnapToCursor: desktop text. English is the source; see docs/translating.md.

# Settings > Language: the chosen language isn't one SnapToCursor offers.
error-unknown-language = SnapToCursor doesn't offer the language "{ $language }".

## Windows

window-settings = SnapToCursor Settings
window-connect-phone = Connect a Phone
window-screenshot-editor = SnapToCursor Screenshot
# The photo editor's window title for a photo that came from the phone. $device is the paired phone, or card-device-fallback.
window-photo-from-phone = Photo from { $device }
window-recording-editor = SnapToCursor Recording

## Tray menu

tray-phone-connected = Phone connected
tray-no-phone = No phone connected
tray-connect-phone = Connect a phone…
tray-settings = Settings…
tray-check-updates = Check for Updates…
tray-checking-updates = Checking for Updates…
tray-open-save-folder = Open save folder
tray-send-test-request = Send test request
# The request the phone shows after "Send test request".
tray-test-request-text = Test: take any photo
tray-report-issue = Report an issue…
tray-request-feature = Request a feature…
tray-quit = Quit
tray-take-screenshot = Take Screenshot
tray-show-screenshot-editor = Show Screenshot Editor
# A disabled line when the phone port is taken. $port is a number; settings.json is a file name.
tray-port-in-use = Port { $port } is in use — change it in settings.json
tray-agent-port-in-use = Agent port { $port } is in use — change it in settings.json

## Updates

# Menu item. $version is like 0.6.0.
update-menu-install = Update to { $version }… (restarts SnapToCursor)
update-menu-get = Get { $version }… (opens the download page)
update-menu-downloading = Downloading update…
update-menu-restart = Restart to Update to { $version }
update-available-title = SnapToCursor { $version } is available
# Notification text. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-announce-install = Choose “Update to { $version }…” in { $menu ->
        [linux] SnapToCursor’s menu
       *[menubar] the menu bar menu
    } to install it.
update-announce-get = Choose “Get { $version }…” in { $menu ->
        [linux] SnapToCursor’s menu
       *[menubar] the menu bar menu
    } to download it.
# Notification on the first launch after an update. $version is like 0.7.0.
update-updated-title = Updated to { $version }
# Notification text on macOS; clicking it opens the release notes.
update-updated-text-mac = See what's new
# Notification text on Windows and Linux. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-updated-text-menu = See what's new from { $menu ->
        [linux] SnapToCursor’s menu
       *[menubar] the menu bar menu
    }.
# Menu item (Windows and Linux) after an update; opens the release notes.
update-whats-new = What's New in { $version }
update-failed-title = SnapToCursor couldn't update
update-gone = The update is no longer available.
update-installed-title = SnapToCursor { $version } is installed
update-installed-text = It starts the next time SnapToCursor opens.
update-check-timed-out = The update check timed out.
update-download-timed-out = The download timed out.
update-not-checked = No update was checked.
update-confirm-title = Update SnapToCursor
update-confirm-text = An agent is waiting for a capture. Update and restart anyway?
update-and-restart = Update and Restart
# Dialog shown after "Check for Updates…". $current is the installed version.
update-found-install = You have { $current }. Updating restarts SnapToCursor.
update-found-get = You have { $current }. This opens the download page.
update-get-version = Get { $version }
update-up-to-date-title = You’re up to date
update-up-to-date-text = SnapToCursor { $current } is the latest version.
update-check-failed-title = Couldn’t check for updates
update-checks-off-dev = Update checks are off in development builds.

## Dialog buttons

dialog-cancel = Cancel
dialog-later = Later

## Tray menu: recording

rec-menu-record-screen = Record Screen
rec-menu-edit-last = Edit Last Capture
# After Record Screen, below macOS 15.
rec-menu-needs-macos-15 = Needs macOS 15
# Disabled header while recording. $elapsed is like 1:05.
rec-menu-recording = Recording · { $elapsed }
rec-menu-stop = Stop Recording
rec-menu-pause = Pause
rec-menu-resume = Resume
rec-menu-mute = Mute Microphone
rec-menu-unmute = Unmute Microphone
rec-menu-mic-on = Turn On Microphone
rec-menu-restart = Restart
rec-menu-discard = Discard
rec-menu-back = Back to Area
# $format is GIF, MP4 or WEBM; $percent is a whole number.
rec-menu-making = Making { $format } · { $percent }%
rec-menu-cancel-export = Cancel Export
rec-menu-save-failed = Couldn't save the recording
rec-menu-try-again = Try again
rec-menu-open-in-editor = Open in editor

## Settings: errors and problems. $error is the system's own error text (English).

error-shortcut-in-use = That shortcut is in use by another app.
# $platform is "mac" or "other" (Windows, Linux).
error-shortcut-invalid = That shortcut can't be used. { $platform ->
        [mac] Hold ⌘, ⌃ or ⌥ and press a key.
       *[other] Hold Ctrl or Alt and press a key.
    }
# In the menu and Settings when another app held the shortcut at launch. $shortcut is like ⌘⇧2.
problem-shortcut-in-use = Screenshot shortcut { $shortcut } is in use by another app
error-screenshots-need-macos-14 = Screenshots need macOS 14 Sonoma or later.
error-screenshots-unavailable = Screenshots are not available here.
error-save-shortcut = Could not save the shortcut: { $error }
error-pair-request-closed = That pairing request is no longer open. Ask again from the phone.
error-save-name = Could not save the name: { $error }
error-read-status = Could not read status: { $error }
error-new-pairing-code = Could not create a new pairing code: { $error }
error-remove-phone = Could not remove the phone: { $error }
error-save-appearance = Could not save the appearance: { $error }
error-launch-at-login = Could not change launch at login: { $error }
error-save-cleanup = Could not save the cleanup setting: { $error }
error-save-delivery-mode = Could not save the delivery mode: { $error }
error-save-folder = Could not save the folder: { $error }
error-use-folder = Could not use that folder: { $error }
error-choose-folder = Could not choose a folder: { $error }
# Settings > phone name. $max is a number.
error-name-too-long = Keep the name to { $max } characters or fewer

## Pairing requests: what asks to pair (a browser name may follow)

pair-device-android = Android phone
pair-device-phone = Phone
# The label of a phone page running as a Home Screen app, after the device: "iPhone · Home Screen".
pair-device-home-screen = Home Screen

## Screenshots. $error is the system's own error text (English).

shot-permission-title = Screen Recording permission needed
shot-permission-text = SnapToCursor needs Screen Recording permission to take screenshots.
shot-denied-title = Screenshots are turned off
shot-denied-text = Screenshots were denied for SnapToCursor. Take a screenshot again and choose Allow.
shot-open-failed-title = Couldn't open the image
shot-nothing-to-edit-title = No screenshot to edit
shot-nothing-to-edit-text = Take a screenshot first.
shot-markup-missing = The marked-up screenshot didn't arrive.
shot-editor-did-not-open = the editor didn't open: { $error }
shot-failed-title = Couldn't take the screenshot
shot-not-editing = No screenshot is being edited.
shot-markup-not-png = The marked-up screenshot is not a PNG.
shot-save-failed-because = Couldn't save the screenshot: { $error }.
shot-save-failed = Couldn't save the screenshot.
shot-copy-and-save-failed = Couldn't copy the screenshot ({ $copy_error }) or save it: { $save_error }
shot-copied-not-saved = Screenshot copied, not saved
shot-saved-not-copied = Screenshot saved, not copied
shot-copy-failed-because = Couldn't copy it: { $error }
shot-copied-and-saved = Screenshot copied and saved
shot-image-saved = Image saved
# $file is a file name, $folder a folder name.
shot-file-in-folder = { $file } is in { $folder }.
shot-saved-elsewhere = Couldn't save next to { $name }; saved to { $folder } instead.
shot-copy-image-failed = Couldn't copy the image: { $error }
error-something-went-wrong = Something went wrong.

## Screen recording. $error and $reason are the system's own error text (English).

rec-save-failed-title = Couldn't save the recording
rec-save-failed-because = Couldn't save the recording: { $reason }.
rec-unsupported-macos = Screen recordings need macOS 15 Sequoia or later.
rec-unsupported-windows = Screen recordings need Windows 10 version 2004 or later.
rec-unsupported-linux = Screen recordings need the ScreenCast portal and GStreamer's PipeWire and VP8 plugins (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).
rec-copied-and-saved = Recording copied and saved
# $folder is a folder name, $file a file name.
rec-copied-and-saved-text = Ready to paste, and saved to { $folder }: { $file }
rec-copied-not-saved = Recording copied, not saved
rec-save-it-failed = Couldn't save it: { $error }
rec-saved-not-copied = Recording saved, not copied
rec-saved-not-copied-text = Saved to { $folder }. Couldn't copy it: { $error }
rec-reopen-failed-title = Couldn't open the recording
rec-cannot-record-title = Can't record the screen
# Done in the editor, refused: a GIF of a video opened from a file, or longer than 30 s.
rec-gif-only-screen = GIFs are made from screen recordings only
rec-gif-too-long = GIFs are kept under 30 s; trim to enable
error-save-microphone = Could not save the microphone: { $error }
error-recording-open = A recording is already open
error-recording-still-saving = That recording is still being saved
error-recording-unavailable = Screen recording isn't available
error-save-setting = Could not save the setting: { $error }
# Dialogs from the tray menu while recording. $time is like 0:42.
rec-menu-ask-discard = Discard { $time }?
rec-menu-ask-restart = Restart { $time }?
rec-menu-ask-back = Throw away { $time } and go back to the area?
rec-ask-go-back = Go back

## Notifications

# When an agent asks for a capture and no phone is connected. The agent's prompt shows under it.
notify-agent-asks-photo = An agent is asking for a photo
notify-agent-asks-video = An agent is asking for a video
notify-agent-asks-file = An agent is asking for a file
notify-agent-asks-screenshot = An agent is asking for a screenshot
notify-agent-asks-recording = An agent is asking for a screen recording
# When a phone pairs, by QR code, by asking or by moving over from an older version.
# $label is the phone, like "iPhone · Safari". $computer is "mac" or "pc", named Mac or PC.
notify-phone-paired-title = New phone paired
notify-phone-paired-body = { $label } can now send to this { $computer ->
        [mac] Mac
       *[pc] PC
    }. Not you? Remove it in Settings.

## The card in the corner after a capture

# $fileManager is Finder, File Explorer or Files: product names, not translated.
card-show-in-folder = Click to show in { $fileManager }
# A saved file's folder and name, like "Pictures · Screenshot 2026-12-11.png".
card-place = { $folder } · { $file }
card-shot-copied = Screenshot copied
# A phone capture on its card. $device is the paired phone, or card-device-fallback.
card-device-fallback = phone
card-photo-copied = Photo from { $device } copied
card-video-copied = Video from { $device } copied
card-photo-copied-not-saved = Photo from { $device } copied, not saved
card-video-copied-not-saved = Video from { $device } copied, not saved
card-file-copied = File from { $device } copied
card-photo-failed = Couldn't copy the photo from { $device }
card-video-failed = Couldn't copy the video from { $device }
card-held = Not pasted while you record. It's on the clipboard.
card-paste = Paste
# Button on a capture card that opens it in the editor.
card-edit = Edit
# A held phone capture's Paste, when the capture has gone from the store.
card-capture-gone = This capture is no longer available.
# Why a card's Paste didn't paste.
card-paste-not-trusted = SnapToCursor needs Accessibility access to paste.
card-paste-no-target = No app to paste into. It's on the clipboard.
card-paste-locked = The screen is locked. It's on the clipboard.
card-paste-elevated = The app in front runs as administrator. It's on the clipboard.
card-paste-no-keyboard = Keyboard access for pasting isn't granted.
card-paste-not-pasted = Not pasted. It's on the clipboard.
# A recording's export on its card. $format is GIF, MP4 or WEBM; $folder a folder name.
rec-card-making = Making { $format }…
rec-card-then = Then copied, and saved to { $folder }
rec-card-copied = { $format } copied
rec-card-save-as-mp4 = Save as MP4
