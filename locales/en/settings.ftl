# SnapToCursor: settings text. English is the source; see docs/translating.md.

## General

settings-language = Language
# The first choice: follow the computer's language. $name is that language's own name, like English or Deutsch.
settings-language-system = System ({ $name })

## Shared pieces. $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.

settings-scan-title = Scan with your phone's camera
settings-scan-open-from-home = Or open SnapToCursor from your phone's Home Screen.
settings-scan-add-to-home = Then add the page to your Home Screen to open it in one tap.
settings-pair-request-label = Pair a phone?
# Keep <b> and </b>: the question shows in bold. $device is the phone's kind, like "Android phone".
settings-pair-request = <b>Pair a phone?</b> { $device } is asking to send captures to this { $computer ->
        [mac] Mac
       *[pc] PC
    }. Allow it only if your phone shows this code:
settings-pairing-code = Pairing code
settings-pairing-qr = Pairing QR code
settings-allow = Allow
settings-deny = Deny
settings-agent-waiting-label = An agent is waiting
# $kind is what the agent asked for.
settings-agent-wants = An agent wants { $kind ->
        [photo] a photo
        [video] a video
       *[file] a file
    }
settings-not-checked = Not checked yet
settings-checked-just-now = Checked just now
settings-checked-minutes-ago = { $count ->
        [one] Checked { $count } minute ago
       *[other] Checked { $count } minutes ago
    }
settings-checked-hours-ago = { $count ->
        [one] Checked { $count } hour ago
       *[other] Checked { $count } hours ago
    }
settings-checked-days-ago = { $count ->
        [one] Checked { $count } day ago
       *[other] Checked { $count } days ago
    }

## Connect a phone window (and the Phone section of Settings)

# $error is the system's own error text, in English.
settings-error-read-status = Could not read status: { $error }
settings-loading = Loading…
settings-copied = Copied
settings-copy-link = Copy link
settings-no-network = No network address found. Connect this { $computer ->
        [mac] Mac
       *[pc] PC
    } to Wi-Fi.
settings-phone-connected = Phone connected
settings-no-phone-connected = No phone connected
settings-pasting-allowed = Pasting allowed
settings-allow-pasting = Allow pasting
settings-allow-pasting-detail = Turn on SnapToCursor under Accessibility, so photos paste where your cursor is.
# A button that opens System Settings.
settings-allow-ellipsis = Allow…

## Settings window

settings-group-update = Update
settings-group-phone = Phone
settings-group-saving = Saving
settings-group-screenshots = Screenshots
settings-group-recordings = Screen recordings
settings-group-agents = Agents
settings-group-permissions = Permissions
settings-group-general = General
settings-open-settings = Open Settings
settings-ask-again = Ask again
settings-warn-network-public = This Wi-Fi is set to Public, so Windows Firewall keeps phones out. Set it to Private.
settings-warn-keyboard-off = Keyboard access is off, so SnapToCursor can't paste into your apps.
settings-warn-accessibility-off = Accessibility is off, so SnapToCursor can't paste into your apps.
settings-warn-screen-recording-off = Screen Recording is off, so SnapToCursor can't take screenshots.
settings-warn-notifications-off = Notifications are off, so you won't be told when an agent asks for a capture.
settings-tray-missing = Your desktop can't show SnapToCursor's icon in the top bar. On GNOME, turn on the AppIndicator extension. Everything in the menu is also here.

# $version is a version number, like 0.5.0.
settings-version = Version { $version }
settings-checking = Checking…
settings-check-failed = Couldn't reach GitHub. Try again.
# $checked is one of the settings-checked-* or settings-not-checked messages.
settings-update-schedule = { $checked } · checks every 6 hours
settings-check-now = Check now
settings-downloading-update = Downloading update…
settings-update-available = SnapToCursor { $version } is available
settings-update-opens-download-page = Opens the download page.
settings-update-restarts = Installing restarts SnapToCursor.
settings-update-get = Get { $version }
settings-update-to = Update to { $version }
settings-footer-version = SnapToCursor { $version }

settings-hide = Hide
settings-show = Show
settings-name-on-phone = Name on phone
settings-name-on-phone-detail = Tells this { $computer ->
        [mac] Mac
       *[pc] PC
    } apart on your Home Screen. Short names fit best; re-add the icon to rename it.
settings-paste-at-cursor = Paste at cursor
settings-paste-at-cursor-detail = Also pastes what you send from the phone where your cursor is.
settings-paste-at-cursor-detail-windows = Also pastes what you send from the phone where your cursor is. Apps running as administrator don't take it: press Ctrl+V there yourself.

settings-save-folder = Save folder
settings-save-folder-detail = Screenshots, recordings and what you send from the phone. Each is also copied, ready to paste.
# The default save folder's name, when no folder is chosen.
settings-downloads = Downloads
settings-show-in-finder = Show in Finder
settings-show-in-explorer = Show in File Explorer
settings-show-in-file-manager = Show in your file manager
settings-change-folder = Change…
settings-cleanup = Delete old captures
settings-cleanup-detail = Only the ones SnapToCursor saved; nothing else in the folder is touched.
# <field></field> is where the number box goes. $count is the number in it.
settings-cleanup-after = { $count ->
        [one] after <field></field> day
       *[other] after <field></field> days
    }
settings-cleanup-days-label = Days to keep captures

settings-shortcut = Shortcut
settings-screenshots-need-macos-14 = Screenshots need macOS 14 Sonoma or later.
settings-screenshots-need-desktop = Screenshots need a desktop session.
settings-format = Format
settings-start-recording = Start recording
# "T" is the key that switches the choice in the area picker; keep it as T.
settings-start-recording-detail = Once the area is picked; T in the picker switches
settings-start-now = Right away
settings-start-countdown = After countdown
settings-start-key = On a key
settings-count-down-from = Count down from
# $seconds is a whole number.
settings-countdown-seconds = { $seconds } s
settings-computer-audio = Record computer audio
settings-computer-audio-detail = Sound from apps, not the microphone
settings-microphone = Microphone
settings-microphone-denied = Microphone access is off; recordings have no voice.
settings-off = Off
settings-default-microphone = Default microphone
settings-show-clicks = Show clicks
settings-show-clicks-detail = Draws a ring where you click into the video. Agents always get the clicks as text.
settings-recordings-need-windows = Screen recordings need Windows 10 version 2004 or later.
settings-recordings-need-macos-15 = Screen recordings need macOS 15 Sequoia or later.
# Package names in parentheses stay as they are.
settings-recordings-need-linux = Screen recordings need the ScreenCast portal and GStreamer's PipeWire and VP8 plugins (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).

# Claude Code is a product name: don't translate it.
settings-claude-code = Claude Code
settings-claude-code-detail = Adds SnapToCursor with one Terminal command
settings-copy-command = Copy command
# Cursor is a product name: don't translate it.
settings-other-apps = Cursor and other apps
settings-show-config = Show config ›
settings-hide-config = Hide config
settings-http-config = HTTP config
settings-copy-http-config = Copy HTTP config
settings-stdio-config = stdio config
settings-copy-stdio-config = Copy stdio config
settings-stdio-detail = Tools that only start a command use the stdio form; they launch SnapToCursor if it isn't running.

settings-keyboard-access = Keyboard access
settings-keyboard-refused = Your desktop didn't allow it. Ask again, or press Ctrl+V yourself after each capture.
settings-allowed = Allowed
settings-not-allowed = Not allowed
settings-not-asked = Not asked yet
settings-accessibility = Accessibility
settings-accessibility-after-update = After updating SnapToCursor you may need to allow it again.
settings-notifications = Notifications
settings-screen-recording = Screen Recording
# "Mic" is the microphone button in the recording controls.
settings-microphone-not-asked = Asked the first time you turn on Mic

settings-appearance = Appearance
settings-appearance-detail = Settings and the editors; toolbars stay black
settings-appearance-system = System
settings-appearance-light = Light
settings-appearance-dark = Dark
settings-open-at-login = Open at login
settings-unpair-confirm = Unpair phone? This makes a new code; the paired phone stops working.
settings-confirm = Confirm
settings-cancel = Cancel
settings-unpair = Unpair phone…
settings-report-issue = Report an issue
settings-request-feature = Request a feature
