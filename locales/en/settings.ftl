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
settings-phone-off = Send photos and videos from your phone to this { $computer ->
        [mac] Mac
       *[pc] PC
    }.
settings-connect-phone = Connect a Phone…
settings-phone-firewall = Windows will ask to let SnapToCursor use your network. Leave Private networks ticked and click Allow.
settings-try-again = Try Again
settings-pasting-allowed = Pasting allowed
settings-allow-pasting = Allow pasting
settings-allow-pasting-detail = Turn on SnapToCursor under Accessibility, so photos paste where your cursor is.
# A button that opens System Settings.
settings-allow-ellipsis = Allow…

## Settings window

settings-group-update = Update
settings-group-phone = Phone
# The Settings window's sections, as tabs at its top (Phone, Agents and General reuse the group names).
settings-tab-capture = Capture
# Accessibility name of the row of tabs.
settings-sections = Settings sections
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
settings-update-restart = Restart to update
settings-update-auto = Install updates automatically
settings-update-auto-help = Updates download in the background and install when you're away from the computer, after you log in, or when it wakes.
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

settings-capture-card = Show a card after each capture
settings-capture-card-detail = Instead of a notification. Click it to find the file.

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
settings-start-recording-detail = Press T in the picker to switch
settings-start-now = Right away
# $seconds is 3, 5 or 10: one choice of the Start recording menu.
settings-start-countdown-seconds = After a { $seconds } s countdown
settings-start-key = On a key
settings-computer-audio = Computer audio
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
settings-unpair-confirm = Unpair all phones? This makes a new code; every paired phone stops working.
settings-confirm = Confirm
settings-cancel = Cancel
# $date is a short date like "12 Dec"; $when is "now" or "5 minutes ago".
settings-phones = Phones
# Shown instead of the QR code once a phone is paired; the button brings the code back.
settings-phones-paired = { $count ->
    [one] One phone paired
   *[other] { $count } phones paired
}
settings-connect-another-phone = Connect another phone…
# The Permissions group, folded when every permission is allowed; "Show all" opens the list.
settings-permissions-all-allowed = All allowed
settings-show-all = Show all ›
settings-show-less = Show less
settings-phone-paired = Paired { $date }
settings-phone-moved-over = moved over { $date }
settings-phone-seen = seen { $when }
settings-phone-remove = Remove
# Spoken name of a phone's Remove button; $label is the phone.
settings-phone-remove-label = Remove { $label }
settings-remove-note = Removing a phone makes a new QR code. Your other phones keep working.
settings-unpair-all = Unpair all…
settings-report-issue = Report an issue
settings-request-feature = Request a feature

## Screenshot editor and picker. Key names (⌘, ⇧, Esc, Enter, Space, Tab) stay as they are.

# $keys is the shortcut, like ⌘⇧1.
editor-shortcut-label = Shortcut { $keys }
editor-type-shortcut = Type a shortcut…
editor-done = Done
editor-done-saves-to = Copies it and saves it to { $folder }
# $status is an HTTP status number.
editor-load-failed = The screenshot didn't load ({ $status }).
# Keep <b> and </b> around the gestures: they show in bold.
editor-start-hint = <b>Drag:</b> an arrow · <b>Double-click:</b> text
editor-esc-again = Press <b>Esc</b> again to discard this screenshot and your marks
editor-drag-to-bend = Drag to bend
editor-color-red = Red
editor-color-yellow = Yellow
editor-color-blue = Blue
editor-color-green = Green
editor-color-black = Black
editor-color-white = White
editor-size-small = Small
editor-size-medium = Medium
editor-size-large = Large
# $size is a size's name; $keys is the modifier keys, like ⌘⇧. > and < are keys too.
editor-size-hint = { $size } ({ $keys }> bigger, { $keys }< smaller)
editor-hide-blur = Blur
editor-hide-blur-hint = Blur: fake blurred text, made from nothing under it, so it can't be unblurred
editor-hide-erase = Erase
editor-hide-erase-hint = Erase: filled with the colour around it, as if nothing was there
editor-hide-box = Box
editor-hide-box-hint = Box: a solid box, hidden on purpose
# The inside of a selected rectangle, in its menu: nothing, its colour seen through, or its colour covering what is under it.
editor-fill-none = No fill
editor-fill-none-hint = No fill: only the outline
editor-fill-tint = Tint
editor-fill-tint-hint = Tint: the rectangle's colour, see-through, so what is under it still shows
editor-fill-solid = Solid
editor-fill-solid-hint = Solid: the rectangle's colour, opaque, so it covers what is under it
editor-fill-spotlight = Spotlight
editor-fill-spotlight-hint = Spotlight: dims everything outside the rectangle, so what is inside stands out
editor-step-numbers = Numbers: 1, 2, 3
editor-step-letters = Letters: A, B, C
editor-heads-end = Arrowhead at the end
editor-heads-both = Arrowheads on both ends
editor-heads-none = No arrowheads (a line)
editor-flip = Flip direction
editor-mark = Mark
# $count is how many marks are selected (always 2 or more).
editor-marks = { $count } marks
editor-delete = Delete
editor-delete-all = Delete all
# The editor bar's first button: throws the screenshot and its marks away. With marks drawn, the
# first click asks (editor-discard-ask, on the button), the second discards.
editor-discard = Discard
editor-discard-ask = Discard?
editor-undo = Undo
editor-redo = Redo
editor-tool-arrow = Arrow
editor-tool-rectangle = Rectangle
editor-tool-text = Text
editor-tool-step = Step
editor-tool-step-hint = Step: each click adds the next number. Pick 1 or A on a selected step
editor-tool-pencil = Pencil
editor-tool-marker = Marker
editor-tool-marker-hint = Marker: drag to highlight. Hold ⇧ for a straight line
editor-tool-hide = Hide
editor-tool-hide-hint = Hide: covers it for good. Nothing under it is kept, so it can't be unblurred
editor-tool-crop = Crop
editor-tool-crop-hint = Crop: trim the screenshot to what matters. Nothing is lost until you finish, so you can widen it again
editor-crop-reset = Reset
editor-crop-cancel = Cancel
editor-crop-apply = Crop
editor-crop-snap = Snap to borders
# $keys is the modifier key that turns snapping off while held, like ⌘.
editor-crop-snap-on-hint = Snap to borders: on. Hold { $keys } to drag freely
editor-crop-snap-off-hint = Snap to borders: off
# While dragging with snapping on, after the size: the key that drags without snapping, until it has been used once.
editor-crop-snap-free = { $key } free
# The crop's size in image pixels: $w wide, $h high.
editor-crop-size = { $w } × { $h }

## Area picker (screenshots and recordings)

# Next to the mouse. Keep <b> and </b> around the gestures. $target: "window" when over a window, else "screen".
# $then: "records" when the pick starts a recording, else "nothing".
picker-hint = <b>Click:</b> { $target ->
        [window] this window
       *[screen] full screen
    } · <b>Drag:</b> an area{ $then ->
        [records] {" "}· then it records
       *[nothing] {""}
    }
# Under the hint. $key is the skip-editor key as this OS writes it (⌘ on the Mac, Alt elsewhere). Keep <b> and </b> around it.
picker-skip-hint = <b>{ $key }:</b> skip the editor
# Under the hint in Video mode, over a window: a click records the area the window covers,
# so what shows on top of it is in the video too. $key is the Shift key as this OS writes it
# (⇧ or Shift). Keep <b> and </b> around it.
picker-window-only-hint = <b>{ $key }-click:</b> just this window, nothing on top
# Shown instead while Shift is down.
picker-window-only-held = Click to record just this window, nothing on top
# Shown instead while that key is down. $then: "records" when the pick starts a recording, else "nothing".
picker-skip-held = { $then ->
        [records] Release to record, no editor after
       *[nothing] Release to copy, no editor
    }
picker-start-now = Right away
# $seconds is a whole number.
picker-start-countdown = { $seconds } s
picker-start-key = On a key
picker-start-now-hint = Records as soon as you pick (click: count down first)
picker-start-countdown-hint = Counts down { $seconds } s before recording; any key cancels (the length is in Settings; click: start on a key)
picker-start-key-hint = Waits after the pick: any key starts, Esc cancels (click: record right away)
# $start is one of the picker-start-* labels.
picker-start-label = Start: { $start }
# A tooltip with its key. $text is the tooltip, $key the key, like M.
picker-with-key = { $text } ({ $key })
picker-mic = Mic
picker-mic-denied = Microphone not allowed: allow SnapToCursor in System Settings, or turn Mic off
picker-mic-missing = Mic isn't connected · recording starts without it
picker-mic-on = Microphone on (click for off)
picker-mic-off = Microphone off (click to turn on)
picker-computer-audio = Computer audio
picker-computer-audio-on = Computer audio on: sound from apps, like the others in a call (click for off)
picker-computer-audio-off = Computer audio off: click to record sound from apps, like the others in a call
picker-show-clicks = Show clicks
picker-show-clicks-hint = Show clicks: draws a ring where you click into the video. Agents always get the clicks as text.
# $mode is Photo or Video as translated; $keys its shortcut. P and V are keys.
picker-mode-hint-keys = { $mode } ({ $keys }; P or V switches)
picker-mode-hint = { $mode } (P or V switches)
picker-take = Take
picker-photo = Photo
picker-video = Video
picker-full-screen = Full screen
picker-full-screen-hint = Take the full screen (F)
picker-cancel = Cancel
picker-cancel-hint = Cancel (Esc)

## Recording: the area before it starts, the pill while it records, and the video editor

rec-area-hint = · drag to move, a corner to resize
# A window with no title.
rec-window = Window
rec-whole-screen = Whole screen
rec-follows-window = · follows the window
rec-follows-window-area = · follows the window · drag it or a corner for an area
rec-start-recording = Start recording
rec-any-key-starts = Any key starts · Esc cancels
rec-keys-elsewhere = Keys go to another app · click here
# Short for microphone, on a small button.
rec-mic = Mic
rec-record = Record
rec-record-hint = Record (Enter)
# $error is the system's own error text, in English.
rec-start-failed = Couldn't start the recording: { $error }
# Keep <b> and </b>. $platform is "mac" (System Settings) or "pc" (Settings).
rec-mic-denied = <b>Microphone is off for SnapToCursor.</b> Turn it on in { $platform ->
        [mac] System Settings
       *[pc] Settings
    } to record your voice. The recording still works without it.
rec-mic-missing = <b>Your mic isn't connected.</b> Connect it, or pick another mic in Settings. The recording still works without it.
rec-open-system-settings = Open System Settings
rec-not-now = Not now
# $time is the recording's length, like 0:42.
rec-ask-discard = Discard { $time }?
rec-ask-restart = Restart { $time }?
rec-ask-back = Throw away { $time }?
rec-discard = Discard
rec-restart = Restart
rec-go-back = Go back
rec-keep-recording = Keep recording
# Keep <key> and </key> around the key's name.
rec-esc-goes-back = <key>Esc</key> back to picking the area
rec-stop = Stop
# The pill while a stopped take's file is finished, before the editor opens.
rec-saving = Saving…
rec-low-disk = Low disk
rec-low-disk-hint = Low disk space: stops on its own below 500 MB
rec-mute = Mute microphone
rec-unmute = Unmute microphone
rec-mute-computer-audio = Mute computer audio
rec-unmute-computer-audio = Unmute computer audio
# The video editor's bar: the group of the Mic and Computer audio buttons (read by screen readers).
rec-sound = Sound
# The pill's Mic button while the take has no mic; pressing it turns the mic on.
rec-mic-off = Mic off · click to turn on
rec-computer-audio-off = Computer audio off · click to turn on
# Shown for a few seconds when a recording starts with a source off.
rec-start-hint-mic = Mic off · click to turn on
rec-start-hint-computer-audio = Computer audio off · click to turn on
rec-start-hint-both = Mic and computer audio off
rec-mic-failed = Couldn't turn on the mic
rec-computer-audio-failed = Couldn't turn on computer audio
# $platform is "mac" (System Settings) or "pc" (Windows Settings).
rec-mic-denied-tip = Mic access is off in { $platform ->
        [mac] System Settings
       *[pc] Windows Settings
    }
rec-play = Play
rec-pause = Pause
rec-resume = Resume
# $error is the system's own error text, in English.
rec-save-failed = Couldn't save the recording: { $error }.
rec-esc-again = Press <b>Esc</b> again to discard this recording
rec-gif-limit = GIFs are kept under 30 s; trim to enable
rec-gif-unavailable = GIFs are made from screen recordings only
rec-gif-hint = GIF: plays everywhere, no sound
# $format is MP4 or WebM.
rec-video-hint = { $format }: small, with sound
# The file size estimate. $kb (under 1000), $mb (under 1000) and $gb are numbers.
rec-estimate-kb = ≈ { $kb } KB
rec-estimate-mb = ≈ { NUMBER($mb, minimumFractionDigits: 1, maximumFractionDigits: 1) } MB
rec-estimate-mb-whole = ≈ { $mb } MB
rec-estimate-gb = ≈ { NUMBER($gb, minimumFractionDigits: 1, maximumFractionDigits: 1) } GB
# The kept length: "15.5 s", "1 min 23.5 s", "1 h 23 min 1.3 s". $seconds has one decimal and
# is under 60; $minutes is under 60.
rec-kept-seconds = { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } s
rec-kept-minutes = { $minutes } min { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } s
rec-kept-hours = { $hours } h { $minutes } min { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } s
# $total is the whole recording's length, like 0:21.4.
rec-of-total = of { $total }
rec-trim-start = Trim start
rec-trim-end = Trim end
# I, S, O and E are keys.
rec-trim-start-hint = Drag to trim the start (I or S: at the play head)
rec-trim-end-hint = Drag to trim the end (O or E: at the play head)
rec-trim-hint = Drag the ends or select a range to trim
# Short forms of Small, Medium and Large, on small buttons: one or two letters.
editor-size-s = S
editor-size-m = M
editor-size-l = L
# A sample letter drawn at each text size: one capital letter of your script.
editor-size-sample = A

## The card in the corner after a capture

card-close = Close
