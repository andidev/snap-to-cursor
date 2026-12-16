# SnapToCursor: desktop text. English is the source; see docs/translating.md.

# Settings > Language: the chosen language isn't one SnapToCursor offers.
error-unknown-language = SnapToCursor bietet die Sprache „{ $language }“ nicht an.

## Fenster

window-settings = SnapToCursor-Einstellungen
window-connect-phone = Handy verbinden
window-screenshot-editor = SnapToCursor-Screenshot
window-photo-from-phone = Foto vom { $device }
window-recording-editor = SnapToCursor-Aufzeichnung

## Menü in der Menüleiste

tray-phone-connected = Handy verbunden
tray-no-phone = Kein Handy verbunden
tray-connect-phone = Handy verbinden…
tray-settings = Einstellungen…
tray-check-updates = Nach Updates suchen…
tray-checking-updates = Suche nach Updates…
tray-open-save-folder = Speicherordner öffnen
tray-send-test-request = Testanfrage senden
# The request the phone shows after "Send test request".
tray-test-request-text = Test: Mach ein beliebiges Foto
tray-report-issue = Problem melden…
tray-request-feature = Funktion vorschlagen…
tray-quit = Beenden
tray-take-screenshot = Screenshot machen
tray-show-screenshot-editor = Screenshot-Editor zeigen
# A disabled line when the phone port is taken. $port is a number; settings.json is a file name.
tray-port-in-use = Port { $port } ist belegt – ändere ihn in settings.json
tray-agent-port-in-use = Agent-Port { $port } ist belegt – ändere ihn in settings.json

## Updates

# Menu item. $version is like 0.6.0.
update-menu-install = Auf { $version } aktualisieren… (startet SnapToCursor neu)
update-menu-get = { $version } laden… (öffnet die Downloadseite)
update-menu-downloading = Update wird geladen…
update-menu-restart = Neu starten, um auf { $version } zu aktualisieren
update-available-title = SnapToCursor { $version } ist verfügbar
# Notification text. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-announce-install = Wähle „Auf { $version } aktualisieren…“ im { $menu ->
        [linux] SnapToCursor-Menü
       *[menubar] Menü in der Menüleiste
    }, um es zu installieren.
update-announce-get = Wähle „{ $version } laden…“ im { $menu ->
        [linux] SnapToCursor-Menü
       *[menubar] Menü in der Menüleiste
    }, um es zu laden.
# Notification on the first launch after an update. $version is like 0.7.0.
update-updated-title = Auf { $version } aktualisiert
# Notification text on macOS; clicking it opens the release notes.
update-updated-text-mac = Neuigkeiten ansehen
# Notification text on Windows and Linux. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-updated-text-menu = Die Neuigkeiten findest du im { $menu ->
        [linux] SnapToCursor-Menü
       *[menubar] Menü in der Menüleiste
    }.
# Menu item (Windows and Linux) after an update; opens the release notes.
update-whats-new = Neu in { $version }
update-failed-title = SnapToCursor konnte nicht aktualisieren
update-gone = Das Update ist nicht mehr verfügbar.
update-installed-title = SnapToCursor { $version } ist installiert
update-installed-text = Es startet beim nächsten Öffnen von SnapToCursor.
update-check-timed-out = Die Update-Suche hat zu lange gedauert.
update-download-timed-out = Der Download hat zu lange gedauert.
update-not-checked = Es wurde kein Update gesucht.
update-confirm-title = SnapToCursor aktualisieren
update-confirm-text = Ein Agent wartet auf eine Aufnahme. Trotzdem aktualisieren und neu starten?
update-and-restart = Aktualisieren & Neustart
# Dialog shown after "Check for Updates…". $current is the installed version.
update-found-install = Du hast { $current }. Beim Aktualisieren startet SnapToCursor neu.
update-found-get = Du hast { $current }. Das öffnet die Downloadseite.
update-get-version = { $version } laden
update-up-to-date-title = Du bist auf dem neuesten Stand
update-up-to-date-text = SnapToCursor { $current } ist die neueste Version.
update-check-failed-title = Suche nach Updates fehlgeschlagen
update-checks-off-dev = In Entwicklungsversionen ist die Update-Suche aus.

## Dialogtasten

dialog-cancel = Abbrechen
dialog-later = Später

## Menü in der Menüleiste: Aufzeichnung

rec-menu-record-screen = Bildschirm aufzeichnen
rec-menu-edit-last = Letzte Aufnahme bearbeiten
# After Record Screen, below macOS 15.
rec-menu-needs-macos-15 = Erfordert macOS 15
# Disabled header while recording. $elapsed is like 1:05.
rec-menu-recording = Aufzeichnung · { $elapsed }
rec-menu-stop = Aufzeichnung stoppen
rec-menu-pause = Pausieren
rec-menu-resume = Fortsetzen
rec-menu-mute = Mikrofon stummschalten
rec-menu-unmute = Mikrofon-Stummschaltung aufheben
rec-menu-mic-on = Mikrofon einschalten
rec-menu-restart = Neu starten
rec-menu-discard = Verwerfen
rec-menu-back = Zurück zum Bereich
# $format is GIF, MP4 or WEBM; $percent is a whole number.
rec-menu-making = { $format } wird erstellt · { $percent } %
rec-menu-cancel-export = Export abbrechen
rec-menu-save-failed = Aufzeichnung konnte nicht gespeichert werden
rec-menu-try-again = Erneut versuchen
rec-menu-open-in-editor = Im Editor öffnen

## Einstellungen: Fehler und Probleme. $error is the system's own error text (English).

error-shortcut-in-use = Dieses Tastenkürzel nutzt schon eine andere App.
# $platform is "mac" or "other" (Windows, Linux).
error-shortcut-invalid = Dieses Tastenkürzel geht nicht. { $platform ->
        [mac] Halte ⌘, ⌃ oder ⌥ und drück eine Taste.
       *[other] Halte Ctrl oder Alt und drück eine Taste.
    }
# In the menu and Settings when another app held the shortcut at launch. $shortcut is like ⌘⇧2.
problem-shortcut-in-use = Screenshot-Kürzel { $shortcut } nutzt eine andere App
error-screenshots-need-macos-14 = Screenshots erfordern macOS 14 Sonoma oder neuer.
error-screenshots-unavailable = Screenshots sind hier nicht verfügbar.
error-save-shortcut = Tastenkürzel konnte nicht gespeichert werden: { $error }
error-pair-request-closed = Diese Kopplungsanfrage ist nicht mehr offen. Frag erneut vom Handy aus.
error-save-name = Name konnte nicht gespeichert werden: { $error }
error-read-status = Status konnte nicht gelesen werden: { $error }
error-new-pairing-code = Neuer Kopplungscode konnte nicht erstellt werden: { $error }
error-remove-phone = Handy konnte nicht entfernt werden: { $error }
error-save-appearance = Erscheinungsbild konnte nicht gespeichert werden: { $error }
error-launch-at-login = Start bei Anmeldung konnte nicht geändert werden: { $error }
error-save-cleanup = Aufräum-Einstellung konnte nicht gespeichert werden: { $error }
error-save-delivery-mode = Zustellart konnte nicht gespeichert werden: { $error }
error-save-folder = Ordner konnte nicht gespeichert werden: { $error }
error-use-folder = Dieser Ordner kann nicht genutzt werden: { $error }
error-choose-folder = Ordner konnte nicht gewählt werden: { $error }
# Settings > phone name. $max is a number.
error-name-too-long = Der Name darf höchstens { $max } Zeichen lang sein

## Kopplungsanfragen: what asks to pair (a browser name may follow)

pair-device-android = Android-Handy
pair-device-phone = Handy
pair-device-home-screen = Home-Bildschirm

## Screenshots. $error is the system's own error text (English).

shot-permission-title = Berechtigung „Bildschirmaufnahme“ nötig
shot-permission-text = SnapToCursor braucht die Berechtigung „Bildschirmaufnahme“, um Screenshots zu machen.
shot-denied-title = Screenshots sind ausgeschaltet
shot-denied-text = Screenshots wurden für SnapToCursor abgelehnt. Mach erneut einen Screenshot und wähle „Erlauben“.
shot-open-failed-title = Bild konnte nicht geöffnet werden
shot-nothing-to-edit-title = Kein Screenshot zum Bearbeiten
shot-nothing-to-edit-text = Mach zuerst einen Screenshot.
shot-markup-missing = Der markierte Screenshot ist nicht angekommen.
shot-editor-did-not-open = Der Editor hat sich nicht geöffnet: { $error }
shot-failed-title = Screenshot konnte nicht gemacht werden
shot-not-editing = Es wird kein Screenshot bearbeitet.
shot-markup-not-png = Der markierte Screenshot ist kein PNG.
shot-save-failed-because = Screenshot konnte nicht gespeichert werden: { $error }.
shot-save-failed = Screenshot konnte nicht gespeichert werden.
shot-copy-and-save-failed = Screenshot konnte weder kopiert ({ $copy_error }) noch gespeichert werden: { $save_error }
shot-copied-not-saved = Screenshot kopiert, nicht gespeichert
shot-saved-not-copied = Screenshot gespeichert, nicht kopiert
shot-copy-failed-because = Kopieren fehlgeschlagen: { $error }
shot-copied-and-saved = Screenshot kopiert und gespeichert
shot-image-saved = Bild gespeichert
# $file is a file name, $folder a folder name.
shot-file-in-folder = { $file } liegt in { $folder }.
shot-saved-elsewhere = Speichern neben { $name } ging nicht; stattdessen in { $folder } gespeichert.
shot-copy-image-failed = Bild konnte nicht kopiert werden: { $error }
error-something-went-wrong = Etwas ist schiefgelaufen.

## Bildschirmaufzeichnung. $error and $reason are the system's own error text (English).

rec-save-failed-title = Aufzeichnung konnte nicht gespeichert werden
rec-save-failed-because = Aufzeichnung konnte nicht gespeichert werden: { $reason }.
rec-unsupported-macos = Bildschirmaufzeichnungen erfordern macOS 15 Sequoia oder neuer.
rec-unsupported-windows = Bildschirmaufzeichnungen erfordern Windows 10 Version 2004 oder neuer.
rec-unsupported-linux = Bildschirmaufzeichnungen erfordern das ScreenCast-Portal und die PipeWire- und VP8-Plugins von GStreamer (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).
rec-copied-and-saved = Aufzeichnung kopiert und gespeichert
# $folder is a folder name, $file a file name.
rec-copied-and-saved-text = Bereit zum Einfügen und in { $folder } gespeichert: { $file }
rec-copied-not-saved = Aufzeichnung kopiert, nicht gespeichert
rec-save-it-failed = Speichern fehlgeschlagen: { $error }
rec-saved-not-copied = Aufzeichnung gespeichert, nicht kopiert
rec-saved-not-copied-text = In { $folder } gespeichert. Kopieren fehlgeschlagen: { $error }
rec-reopen-failed-title = Aufzeichnung konnte nicht geöffnet werden
rec-cannot-record-title = Bildschirm kann nicht aufgezeichnet werden
rec-gif-only-screen = GIFs entstehen nur aus Bildschirmaufnahmen
rec-gif-too-long = GIFs bleiben unter 30 s; kürze, um es zu aktivieren
error-save-microphone = Mikrofon konnte nicht gespeichert werden: { $error }
error-recording-open = Es ist schon eine Aufzeichnung offen
error-recording-still-saving = Diese Aufzeichnung wird noch gespeichert
error-recording-unavailable = Bildschirmaufzeichnung ist nicht verfügbar
error-save-setting = Einstellung konnte nicht gespeichert werden: { $error }
# Dialogs from the tray menu while recording. $time is like 0:42.
rec-menu-ask-discard = { $time } verwerfen?
rec-menu-ask-restart = { $time } neu starten?
rec-menu-ask-back = { $time } verwerfen und zurück zum Bereich?
rec-ask-go-back = Zurück

## Mitteilungen

# When an agent asks for a capture and no phone is connected. The agent's prompt shows under it.
notify-agent-asks-photo = Ein Agent möchte ein Foto
notify-agent-asks-video = Ein Agent möchte ein Video
notify-agent-asks-file = Ein Agent möchte eine Datei
notify-agent-asks-screenshot = Ein Agent möchte einen Screenshot
notify-agent-asks-recording = Ein Agent möchte eine Bildschirmaufzeichnung
notify-phone-paired-title = Neues Handy gekoppelt
notify-phone-paired-body = { $label } kann jetzt an diesen { $computer ->
        [mac] Mac
       *[pc] PC
    } senden. Nicht du? Entferne es in den Einstellungen.

## The card in the corner after a capture

# $fileManager is Finder, File Explorer or Files: product names, not translated.
card-show-in-folder = Klick, um es im { $fileManager } zu zeigen
# A saved file's folder and name, like "Pictures · Screenshot 2026-12-11.png".
card-place = { $folder } · { $file }
card-shot-copied = Screenshot kopiert
card-device-fallback = Handy
card-photo-copied = Foto von { $device } kopiert
card-video-copied = Video von { $device } kopiert
card-photo-copied-not-saved = Foto von { $device } kopiert, nicht gespeichert
card-video-copied-not-saved = Video von { $device } kopiert, nicht gespeichert
card-file-copied = Datei von { $device } kopiert
card-photo-failed = Foto von { $device } konnte nicht kopiert werden
card-video-failed = Video von { $device } konnte nicht kopiert werden
card-held = Während der Aufnahme nicht eingefügt. Es liegt in der Zwischenablage.
card-paste = Einfügen
card-edit = Bearbeiten
card-capture-gone = Diese Aufnahme ist nicht mehr verfügbar.
card-paste-not-trusted = SnapToCursor braucht Zugriff auf die Bedienungshilfen, um einzufügen.
card-paste-no-target = Keine App zum Einfügen. Es liegt in der Zwischenablage.
card-paste-locked = Der Bildschirm ist gesperrt. Es liegt in der Zwischenablage.
card-paste-elevated = Die App im Vordergrund läuft als Administrator. Es liegt in der Zwischenablage.
card-paste-no-keyboard = Der Tastaturzugriff zum Einfügen ist nicht erteilt.
card-paste-not-pasted = Nicht eingefügt. Es liegt in der Zwischenablage.
# A recording's export on its card. $format is GIF, MP4 or WEBM; $folder a folder name.
rec-card-making = { $format } wird erstellt …
rec-card-then = Danach kopiert und in { $folder } gespeichert
rec-card-copied = { $format } kopiert
rec-card-save-as-mp4 = Als MP4 speichern
