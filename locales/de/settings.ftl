# SnapToCursor: settings text. English is the source; see docs/translating.md.

## Allgemein

settings-language = Sprache
# The first choice: follow the computer's language. $name is that language's own name, like English or Deutsch.
settings-language-system = System ({ $name })

## Gemeinsame Teile. $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.

settings-scan-title = Scanne mit der Handykamera
settings-scan-open-from-home = Oder öffne SnapToCursor vom Home-Bildschirm deines Handys.
settings-scan-add-to-home = Leg die Seite dann auf deinen Home-Bildschirm, um sie mit einem Tippen zu öffnen.
settings-pair-request-label = Handy koppeln?
# Keep <b> and </b>: the question shows in bold. $device is the phone's kind, like "Android phone".
settings-pair-request = <b>Handy koppeln?</b> { $device } möchte Aufnahmen an diesen { $computer ->
        [mac] Mac
       *[pc] PC
    } senden. Erlaube es nur, wenn dein Handy diesen Code zeigt:
settings-pairing-code = Kopplungscode
settings-pairing-qr = Kopplungs-QR-Code
settings-allow = Erlauben
settings-deny = Ablehnen
settings-agent-waiting-label = Ein Agent wartet
# $kind is what the agent asked for.
settings-agent-wants = Ein Agent möchte { $kind ->
        [photo] ein Foto
        [video] ein Video
       *[file] eine Datei
    }
settings-not-checked = Noch nicht geprüft
settings-checked-just-now = Gerade geprüft
settings-checked-minutes-ago = { $count ->
        [one] Vor { $count } Minute geprüft
       *[other] Vor { $count } Minuten geprüft
    }
settings-checked-hours-ago = { $count ->
        [one] Vor { $count } Stunde geprüft
       *[other] Vor { $count } Stunden geprüft
    }
settings-checked-days-ago = { $count ->
        [one] Vor { $count } Tag geprüft
       *[other] Vor { $count } Tagen geprüft
    }

## Fenster „Handy verbinden“ (und der Bereich Handy in den Einstellungen)

# $error is the system's own error text, in English.
settings-error-read-status = Status konnte nicht gelesen werden: { $error }
settings-loading = Lädt…
settings-copied = Kopiert
settings-copy-link = Link kopieren
settings-no-network = Keine Netzwerkadresse gefunden. Verbinde diesen { $computer ->
        [mac] Mac
       *[pc] PC
    } mit dem WLAN.
settings-phone-connected = Handy verbunden
settings-no-phone-connected = Kein Handy verbunden
settings-phone-off = Sende Fotos und Videos von deinem Handy an diesen { $computer ->
        [mac] Mac
       *[pc] PC
    }.
settings-connect-phone = Handy verbinden…
settings-phone-firewall = Windows fragt, ob SnapToCursor dein Netzwerk nutzen darf. Lass „Private Netzwerke“ angehakt und klicke auf „Zugriff zulassen“.
settings-try-again = Erneut versuchen
settings-pasting-allowed = Einfügen erlaubt
settings-allow-pasting = Einfügen erlauben
settings-allow-pasting-detail = Aktiviere SnapToCursor unter „Bedienungshilfen“, damit Fotos dort eingefügt werden, wo dein Cursor ist.
# A button that opens System Settings.
settings-allow-ellipsis = Erlauben…

## Einstellungsfenster

settings-group-update = Update
settings-group-phone = Handy
settings-tab-capture = Aufnahme
settings-sections = Bereiche der Einstellungen
settings-group-saving = Speichern
settings-group-screenshots = Screenshots
settings-group-recordings = Aufzeichnungen
settings-group-agents = Agents
settings-group-permissions = Berechtigungen
settings-group-general = Allgemein
settings-open-settings = Einstellungen öffnen
settings-ask-again = Erneut fragen
settings-warn-network-public = Dieses WLAN ist auf „Öffentlich“ gestellt, daher sperrt die Windows-Firewall Handys aus. Stell es auf „Privat“.
settings-warn-keyboard-off = Tastaturzugriff ist aus, daher kann SnapToCursor nicht in deine Apps einfügen.
settings-warn-accessibility-off = Bedienungshilfen sind aus, daher kann SnapToCursor nicht in deine Apps einfügen.
settings-warn-screen-recording-off = Bildschirmaufnahme ist aus, daher kann SnapToCursor keine Screenshots machen.
settings-warn-notifications-off = Mitteilungen sind aus, daher erfährst du nicht, wenn ein Agent eine Aufnahme anfragt.
settings-tray-missing = Dein Desktop kann das SnapToCursor-Symbol nicht in der oberen Leiste zeigen. Aktiviere unter GNOME die Erweiterung AppIndicator. Alles aus dem Menü gibt es auch hier.

# $version is a version number, like 0.5.0.
settings-version = Version { $version }
settings-checking = Prüfe…
settings-check-failed = GitHub nicht erreichbar. Versuch es erneut.
# $checked is one of the settings-checked-* or settings-not-checked messages.
settings-update-schedule = { $checked } · prüft alle 6 Stunden
settings-check-now = Jetzt prüfen
settings-downloading-update = Update wird geladen…
settings-update-available = SnapToCursor { $version } ist verfügbar
settings-update-opens-download-page = Öffnet die Downloadseite.
settings-update-restarts = Beim Installieren startet SnapToCursor neu.
settings-update-get = { $version } laden
settings-update-to = Auf { $version } aktualisieren
settings-update-restart = Neu starten zum Aktualisieren
settings-update-auto = Updates automatisch installieren
settings-update-auto-help = Updates werden im Hintergrund geladen und installiert, wenn du nicht am Computer bist, nach der Anmeldung oder wenn er aufwacht.
settings-footer-version = SnapToCursor { $version }

settings-hide = Ausblenden
settings-show = Zeigen
settings-name-on-phone = Name auf Handy
settings-name-on-phone-detail = Unterscheidet diesen { $computer ->
        [mac] Mac
       *[pc] PC
    } auf deinem Home-Bildschirm. Kurze Namen passen am besten; füg das Symbol neu hinzu, um es umzubenennen.
settings-paste-at-cursor = Am Cursor einfügen
settings-paste-at-cursor-detail = Fügt auch das, was du vom Handy sendest, dort ein, wo dein Cursor ist.
settings-paste-at-cursor-detail-windows = Fügt auch das, was du vom Handy sendest, dort ein, wo dein Cursor ist. Apps, die als Administrator laufen, nehmen es nicht an: Drück dort selbst Ctrl+V.

settings-capture-card = Nach jeder Aufnahme eine Karte zeigen
settings-capture-card-detail = Statt einer Mitteilung. Klick darauf, um die Datei zu finden.

settings-save-folder = Speicherordner
settings-save-folder-detail = Screenshots, Aufzeichnungen und was du vom Handy sendest. Alles wird auch kopiert, bereit zum Einfügen.
# The default save folder's name, when no folder is chosen.
settings-downloads = Downloads
settings-show-in-finder = Im Finder zeigen
settings-show-in-explorer = Im Explorer zeigen
settings-show-in-file-manager = Im Dateimanager zeigen
settings-change-folder = Ändern…
settings-cleanup = Alte Aufnahmen löschen
settings-cleanup-detail = Nur die von SnapToCursor gespeicherten; sonst wird im Ordner nichts angerührt.
# <field></field> is where the number box goes. $count is the number in it.
settings-cleanup-after = { $count ->
        [one] nach <field></field> Tag
       *[other] nach <field></field> Tagen
    }
settings-cleanup-days-label = Tage, die Aufnahmen bleiben

settings-shortcut = Kürzel
settings-screenshots-need-macos-14 = Screenshots erfordern macOS 14 Sonoma oder neuer.
settings-screenshots-need-desktop = Screenshots erfordern eine Desktop-Sitzung.
settings-format = Format
settings-start-recording = Aufzeichnung starten
# "T" is the key that switches the choice in the area picker; keep it as T.
settings-start-recording-detail = T in der Auswahl wechselt
settings-start-now = Sofort
settings-start-countdown-seconds = Nach { $seconds } s Countdown
settings-start-key = Per Taste
settings-computer-audio = Computer-Audio
settings-computer-audio-detail = Ton aus Apps, nicht das Mikrofon
settings-microphone = Mikrofon
settings-microphone-denied = Mikrofonzugriff ist aus; Aufzeichnungen haben keine Stimme.
settings-off = Aus
settings-default-microphone = Standardmikrofon
settings-show-clicks = Klicks zeigen
settings-show-clicks-detail = Zeichnet einen Ring ins Video, wo du klickst. Agents bekommen die Klicks immer als Text.
settings-recordings-need-windows = Bildschirmaufzeichnungen erfordern Windows 10 Version 2004 oder neuer.
settings-recordings-need-macos-15 = Bildschirmaufzeichnungen erfordern macOS 15 Sequoia oder neuer.
# Package names in parentheses stay as they are.
settings-recordings-need-linux = Bildschirmaufzeichnungen erfordern das ScreenCast-Portal und die PipeWire- und VP8-Plugins von GStreamer (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).

# Claude Code is a product name: don't translate it.
settings-claude-code = Claude Code
settings-claude-code-detail = Fügt SnapToCursor mit einem Terminal-Befehl hinzu
settings-copy-command = Befehl kopieren
# Cursor is a product name: don't translate it.
settings-other-apps = Cursor und andere Apps
settings-show-config = Konfig zeigen ›
settings-hide-config = Konfig ausblenden
settings-http-config = HTTP-Konfig
settings-copy-http-config = HTTP-Konfig kopieren
settings-stdio-config = stdio-Konfig
settings-copy-stdio-config = stdio-Konfig kopieren
settings-stdio-detail = Tools, die nur einen Befehl starten, nutzen die stdio-Form; sie starten SnapToCursor, falls es nicht läuft.

settings-keyboard-access = Tastaturzugriff
settings-keyboard-refused = Dein Desktop hat es nicht erlaubt. Frag erneut oder drück nach jeder Aufnahme selbst Ctrl+V.
settings-allowed = Erlaubt
settings-not-allowed = Nicht erlaubt
settings-not-asked = Noch nicht gefragt
settings-accessibility = Bedienungshilfen
settings-accessibility-after-update = Nach einem Update von SnapToCursor musst du es eventuell erneut erlauben.
settings-notifications = Mitteilungen
settings-screen-recording = Bildschirmaufnahme
# "Mic" is the microphone button in the recording controls.
settings-microphone-not-asked = Wird beim ersten Einschalten von „Mikro“ gefragt

settings-appearance = Erscheinungsbild
settings-appearance-detail = Einstellungen und Editoren; Werkzeugleisten bleiben schwarz
settings-appearance-system = System
settings-appearance-light = Hell
settings-appearance-dark = Dunkel
settings-open-at-login = Bei Anmeldung öffnen
settings-unpair-confirm = Alle Handys entkoppeln? Das erzeugt einen neuen Code; alle gekoppelten Handys funktionieren nicht mehr.
settings-confirm = Bestätigen
settings-cancel = Abbrechen
# $date is a short date like "12 Dec"; $when is "now" or "5 minutes ago".
settings-phones = Handys
settings-phones-paired = { $count ->
    [one] Ein Handy gekoppelt
   *[other] { $count } Handys gekoppelt
}
settings-connect-another-phone = Weiteres Handy koppeln…
settings-permissions-all-allowed = Alles erlaubt
settings-show-all = Alle zeigen ›
settings-show-less = Weniger zeigen
settings-phone-paired = Gekoppelt { $date }
settings-phone-moved-over = übernommen { $date }
settings-phone-seen = zuletzt gesehen { $when }
settings-phone-remove = Entfernen
# Spoken name of a phone's Remove button; $label is the phone.
settings-phone-remove-label = { $label } entfernen
settings-remove-note = Wenn du ein Handy entfernst, entsteht ein neuer QR-Code. Deine anderen Handys funktionieren weiter.
settings-unpair-all = Alle entkoppeln…
settings-report-issue = Problem melden
settings-request-feature = Funktion vorschlagen

## Screenshot-Editor und Auswahl. Key names (⌘, ⇧, Esc, Enter, Space, Tab) stay as they are.

# $keys is the shortcut, like ⌘⇧1.
editor-shortcut-label = Kürzel { $keys }
editor-type-shortcut = Kürzel drücken…
editor-done = Fertig
editor-done-saves-to = Kopiert es und speichert es in { $folder }
# $status is an HTTP status number.
editor-load-failed = Der Screenshot wurde nicht geladen ({ $status }).
# Keep <b> and </b> around the gestures: they show in bold.
editor-start-hint = <b>Ziehen:</b> ein Pfeil · <b>Doppelklick:</b> Text
editor-esc-again = Drück erneut <b>Esc</b>, um diesen Screenshot und deine Markierungen zu verwerfen
editor-drag-to-bend = Ziehen zum Biegen
editor-color-red = Rot
editor-color-yellow = Gelb
editor-color-blue = Blau
editor-color-green = Grün
editor-color-black = Schwarz
editor-color-white = Weiß
editor-size-small = Klein
editor-size-medium = Mittel
editor-size-large = Groß
# $size is a size's name; $keys is the modifier keys, like ⌘⇧. > and < are keys too.
editor-size-hint = { $size } ({ $keys }> größer, { $keys }< kleiner)
editor-hide-blur = Unschärfe
editor-hide-blur-hint = Unschärfe: unscharfer Schein-Text, aus nichts darunter erzeugt, daher nicht wiederherstellbar
editor-hide-erase = Radieren
editor-hide-erase-hint = Radieren: mit der umgebenden Farbe gefüllt, als wäre dort nichts
editor-hide-box = Kasten
editor-hide-box-hint = Kasten: ein fester Kasten, bewusst verdeckt
editor-fill-none = Keine Füllung
editor-fill-none-hint = Keine Füllung: nur der Rahmen
editor-fill-tint = Tönung
editor-fill-tint-hint = Tönung: die Farbe des Rechtecks, durchscheinend, damit man darunter noch alles sieht
editor-fill-solid = Deckend
editor-fill-solid-hint = Deckend: die Farbe des Rechtecks, undurchsichtig, sodass sie verdeckt, was darunter ist
editor-fill-spotlight = Spotlight
editor-fill-spotlight-hint = Spotlight: dunkelt alles außerhalb des Rechtecks ab, damit das Innere hervorsticht
editor-step-numbers = Zahlen: 1, 2, 3
editor-step-letters = Buchstaben: A, B, C
editor-heads-end = Pfeilspitze am Ende
editor-heads-both = Pfeilspitzen an beiden Enden
editor-heads-none = Keine Pfeilspitzen (eine Linie)
editor-flip = Richtung umkehren
editor-mark = Markierung
# $count is how many marks are selected (always 2 or more).
editor-marks = { $count } Markierungen
editor-delete = Löschen
editor-delete-all = Alle löschen
editor-discard = Verwerfen
editor-discard-ask = Verwerfen?
editor-undo = Widerrufen
editor-redo = Wiederholen
editor-tool-arrow = Pfeil
editor-tool-rectangle = Rechteck
editor-tool-text = Text
editor-tool-step = Schritt
editor-tool-step-hint = Schritt: Jeder Klick fügt die nächste Nummer hinzu. Bei einem markierten Schritt 1 oder A wählen
editor-tool-pencil = Stift
editor-tool-marker = Textmarker
editor-tool-marker-hint = Textmarker: Ziehen zum Markieren. ⇧ halten für eine gerade Linie
editor-tool-hide = Verdecken
editor-tool-hide-hint = Verdecken: deckt es dauerhaft ab. Darunter bleibt nichts erhalten, daher nicht wiederherstellbar
editor-tool-crop = Zuschneiden
editor-tool-crop-hint = Zuschneiden: den Screenshot auf das Wesentliche kürzen. Bis zum Fertigstellen geht nichts verloren, du kannst ihn wieder erweitern
editor-crop-reset = Zurücksetzen
editor-crop-cancel = Abbrechen
editor-crop-apply = Zuschneiden
editor-crop-snap = An Kanten einrasten
editor-crop-snap-on-hint = An Kanten einrasten: an. Halte { $keys } gedrückt, um frei zu ziehen
editor-crop-snap-off-hint = An Kanten einrasten: aus
editor-crop-snap-free = { $key } frei
editor-crop-size = { $w } × { $h }

## Bereichsauswahl (Screenshots und Aufzeichnungen)

# Next to the mouse. Keep <b> and </b> around the gestures. $target: "window" when over a window, else "screen".
# $then: "records" when the pick starts a recording, else "nothing".
picker-hint = <b>Klick:</b> { $target ->
        [window] dieses Fenster
       *[screen] ganzer Bildschirm
    } · <b>Ziehen:</b> ein Bereich{ $then ->
        [records] {" "}· dann wird aufgezeichnet
       *[nothing] {""}
    }
# Under the hint. $key is the skip-editor key as this OS writes it (⌘ on the Mac, Alt elsewhere). Keep <b> and </b> around it.
picker-skip-hint = <b>{ $key }:</b> Editor überspringen
picker-window-only-hint = <b>{ $key }-Klick:</b> nur dieses Fenster, nichts darüber
picker-window-only-held = Klicken, um nur dieses Fenster aufzunehmen, nichts darüber
# Shown instead while that key is down. $then: "records" when the pick starts a recording, else "nothing".
picker-skip-held = { $then ->
        [records] Loslassen zum Aufnehmen, danach kein Editor
       *[nothing] Loslassen zum Kopieren, kein Editor
    }
picker-start-now = Sofort
# $seconds is a whole number.
picker-start-countdown = { $seconds } s
picker-start-key = Per Taste
picker-start-now-hint = Zeichnet nach der Auswahl sofort auf (Klick: erst Countdown)
picker-start-countdown-hint = Zählt { $seconds } s herunter vor der Aufzeichnung; jede Taste bricht ab (Länge in den Einstellungen; Klick: per Taste starten)
picker-start-key-hint = Wartet nach der Auswahl: jede Taste startet, Esc bricht ab (Klick: sofort aufzeichnen)
# $start is one of the picker-start-* labels.
picker-start-label = Start: { $start }
# A tooltip with its key. $text is the tooltip, $key the key, like M.
picker-with-key = { $text } ({ $key })
picker-mic = Mikro
picker-mic-denied = Mikrofon nicht erlaubt: erlaube SnapToCursor in den Systemeinstellungen oder schalte „Mikro“ aus
picker-mic-missing = Mikrofon nicht verbunden · Aufnahme startet ohne
picker-mic-on = Mikrofon an (Klick zum Ausschalten)
picker-mic-off = Mikrofon aus (Klick zum Einschalten)
picker-computer-audio = Computer-Audio
picker-computer-audio-on = Computer-Audio an: Ton aus Apps, etwa die anderen in einem Anruf (Klick zum Ausschalten)
picker-computer-audio-off = Computer-Audio aus: Klick, um Ton aus Apps aufzuzeichnen, etwa die anderen in einem Anruf
picker-show-clicks = Klicks zeigen
picker-show-clicks-hint = Klicks zeigen: zeichnet einen Ring ins Video, wo du klickst. Agents bekommen die Klicks immer als Text.
# $mode is Photo or Video as translated; $keys its shortcut. P and V are keys.
picker-mode-hint-keys = { $mode } ({ $keys }; P oder V wechselt)
picker-mode-hint = { $mode } (P oder V wechselt)
picker-take = Aufnehmen
picker-photo = Foto
picker-video = Video
picker-full-screen = Vollbild
picker-full-screen-hint = Ganzen Bildschirm aufnehmen (F)
picker-cancel = Abbrechen
picker-cancel-hint = Abbrechen (Esc)

## Aufzeichnung: the area before it starts, the pill while it records, and the video editor

rec-area-hint = · ziehen zum Verschieben, Ecke zum Skalieren
# A window with no title.
rec-window = Fenster
rec-whole-screen = Ganzer Bildschirm
rec-follows-window = · folgt dem Fenster
rec-follows-window-area = · folgt dem Fenster · zieh es oder eine Ecke für einen Bereich
rec-start-recording = Aufzeichnung starten
rec-any-key-starts = Jede Taste startet · Esc bricht ab
rec-keys-elsewhere = Tasten gehen an eine andere App · hier klicken
# Short for microphone, on a small button.
rec-mic = Mikro
rec-record = Aufzeichnen
rec-record-hint = Aufzeichnen (Enter)
# $error is the system's own error text, in English.
rec-start-failed = Aufzeichnung konnte nicht starten: { $error }
# Keep <b> and </b>. $platform is "mac" (System Settings) or "pc" (Settings).
rec-mic-denied = <b>Das Mikrofon ist für SnapToCursor aus.</b> Schalte es in den { $platform ->
        [mac] Systemeinstellungen
       *[pc] Einstellungen
    } ein, um deine Stimme aufzuzeichnen. Die Aufzeichnung funktioniert auch ohne.
rec-mic-missing = <b>Dein Mikrofon ist nicht verbunden.</b> Verbinde es oder wähle in den Einstellungen ein anderes. Die Aufnahme funktioniert auch ohne.
rec-open-system-settings = Systemeinstellungen öffnen
rec-not-now = Nicht jetzt
# $time is the recording's length, like 0:42.
rec-ask-discard = { $time } verwerfen?
rec-ask-restart = { $time } neu starten?
rec-ask-back = { $time } verwerfen?
rec-discard = Verwerfen
rec-restart = Neu starten
rec-go-back = Zurück
rec-keep-recording = Weiter aufzeichnen
# Keep <key> and </key> around the key's name.
rec-esc-goes-back = <key>Esc</key> zurück zur Bereichsauswahl
rec-stop = Stopp
rec-saving = Wird gesichert…
rec-low-disk = Wenig Speicher
rec-low-disk-hint = Wenig Speicherplatz: stoppt unter 500 MB von selbst
rec-mute = Mikrofon stummschalten
rec-unmute = Mikrofon einschalten
rec-mute-computer-audio = Computer-Audio stummschalten
rec-unmute-computer-audio = Computer-Audio einschalten
rec-sound = Ton
# The pill's Mic button while the take has no mic; pressing it turns the mic on.
rec-mic-off = Mikrofon aus · Klick zum Einschalten
rec-computer-audio-off = Computer-Audio aus · Klick zum Einschalten
# Shown for a few seconds when a recording starts with a source off.
rec-start-hint-mic = Mikrofon aus · Klick zum Einschalten
rec-start-hint-computer-audio = Computer-Audio aus · Klick zum Einschalten
rec-start-hint-both = Mikrofon und Computer-Audio aus
rec-mic-failed = Mikrofon ließ sich nicht einschalten
rec-computer-audio-failed = Computer-Audio ließ sich nicht einschalten
# $platform is "mac" (System Settings) or "pc" (Windows Settings).
rec-mic-denied-tip = Mikrofonzugriff ist in den { $platform ->
        [mac] Systemeinstellungen
       *[pc] Windows-Einstellungen
    } aus
rec-play = Abspielen
rec-pause = Pause
rec-resume = Fortsetzen
# $error is the system's own error text, in English.
rec-save-failed = Aufzeichnung konnte nicht gespeichert werden: { $error }.
rec-esc-again = Drück erneut <b>Esc</b>, um diese Aufzeichnung zu verwerfen
rec-gif-limit = GIFs bleiben unter 30 s; kürze, um es zu aktivieren
rec-gif-unavailable = GIFs entstehen nur aus Bildschirmaufnahmen
rec-gif-hint = GIF: läuft überall, ohne Ton
# $format is MP4 or WebM.
rec-video-hint = { $format }: klein, mit Ton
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
rec-of-total = von { $total }
rec-trim-start = Anfang kürzen
rec-trim-end = Ende kürzen
# I, S, O and E are keys.
rec-trim-start-hint = Ziehen, um den Anfang zu kürzen (I oder S: am Abspielkopf)
rec-trim-end-hint = Ziehen, um das Ende zu kürzen (O oder E: am Abspielkopf)
rec-trim-hint = Zieh die Enden oder wähle einen Bereich zum Kürzen
# Short forms of Small, Medium and Large, on small buttons: one or two letters.
editor-size-s = S
editor-size-m = M
editor-size-l = L
# A sample letter drawn at each text size: one capital letter of your script.
editor-size-sample = A

## The card in the corner after a capture

card-close = Schließen
