# SnapToCursor: desktop text. English is the source; see docs/translating.md.

# Settings > Language: the chosen language isn't one SnapToCursor offers.
error-unknown-language = SnapToCursor doesn't offer the language "{ $language }".

## Windows

window-settings = SnapToCursor Settings
window-connect-phone = Connect a Phone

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
