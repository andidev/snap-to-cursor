# SnapToCursor: phone page text. English is the source; see docs/translating.md.
# $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.
# $keys is the paste shortcut on that computer, like ⌘V or Ctrl+V.

## Fehler

phone-error-unreachable = Dein { $computer ->
        [mac] Mac
       *[pc] PC
    } ist nicht erreichbar. Prüfe, ob er im selben WLAN ist und SnapToCursor läuft.
phone-error-unpaired = Dieses Handy ist nicht gekoppelt. Scanne den QR-Code in den SnapToCursor-Einstellungen auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    }.
phone-error-request-gone = Diese Anfrage ist weg – der Agent wartet vielleicht nicht mehr.
phone-error-already-answered = Diese Anfrage wurde schon beantwortet.
phone-error-too-big = Die Datei ist zu groß (max. 1 GB).
phone-error-wrong-kind = Diese Dateiart passt nicht zu dieser Anfrage.
# $status is an HTTP status number.
phone-error-upload-failed = Upload fehlgeschlagen (Fehler { $status }). Versuch es erneut.
phone-error-not-photo-or-video = Das ist kein Foto und kein Video.
phone-error-pair-too-old = SnapToCursor auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } ist zu alt, um so zu koppeln. Aktualisiere es oder scanne den QR-Code in seinen Einstellungen.
phone-error-pair-busy = Gerade fragt ein anderes Telefon nach einer Kopplung, oder dieses wurde eben abgelehnt. Versuch es in ein paar Minuten erneut oder scanne den QR-Code in den Einstellungen von SnapToCursor.
phone-error-pair-failed = Dein { $computer ->
        [mac] Mac
       *[pc] PC
    } konnte die Anfrage nicht annehmen (Fehler { $status }). Versuch es erneut.

## Was mit einer Aufnahme auf dem Computer passiert ist. $app is an app's name, $folder a folder's.

phone-delivery-pasted-into = In { $app } eingefügt
phone-delivery-pasted = In die vordere App eingefügt
phone-delivery-saved-and-copied = In { $folder } gespeichert und kopiert
phone-delivery-copied = Auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } kopiert
phone-delivery-copied-not-trusted = Auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } kopiert. Drück { $keys } zum Einfügen oder erlaube Bedienungshilfen auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    }, klick an die Zielstelle und tippe auf „Erneut einfügen“.
phone-delivery-copied-locked = Auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } kopiert. Entsperre ihn und drück { $keys } zum Einfügen.
phone-delivery-copied-elevated-app = Auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } kopiert. { $app } läuft als Administrator, also drück dort selbst { $keys }.
phone-delivery-copied-elevated = Auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } kopiert. Die vordere App läuft als Administrator, also drück dort selbst { $keys }.
phone-delivery-copied-no-keyboard = Auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } kopiert. Erlaube Tastaturzugriff in den SnapToCursor-Einstellungen, damit es für dich einfügt.
phone-delivery-copied-press-keys = Auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } kopiert. Drück { $keys } zum Einfügen.
phone-delivery-saved-to = In { $folder } gespeichert
phone-delivery-saved-to-your-folder = In deinem Ordner gespeichert
phone-delivery-failed = Dein { $computer ->
        [mac] Mac
       *[pc] PC
    } konnte es nicht zustellen.

## Hauptbildschirm

phone-preview-alt = Vorschau deiner Aufnahme
phone-other-tab = SnapToCursor ist in einem anderen Tab offen. Du kannst diesen schließen.
phone-use-this-tab = Diesen Tab nutzen
# $percent is a whole number.
phone-sending = Sende… { $percent } %
# While sending waits for the computer to answer again. $pct is a whole number.
phone-sending-waiting = Warte auf das Netzwerk…
phone-sending-waiting-detail = { $pct } % sind schon auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    }. Das Senden geht von selbst weiter.
# When the computer couldn't be reached for 10 minutes and the upload was dropped.
phone-sending-expired = Senden konnte nicht abgeschlossen werden
phone-sending-expired-detail = Dein { $computer ->
        [mac] Mac
       *[pc] PC
    } war länger als 10 Minuten nicht erreichbar.
phone-send-again = Erneut senden
phone-paste-again = Erneut einfügen
phone-ok = OK
# Above a request when several wait. $count is how many.
phone-request-position = 1 von { $count }
phone-idle-hint = Sende ein Foto, Video oder eine Datei an deinen { $computer ->
        [mac] Mac
       *[pc] PC
    }. Wenn ein Agent danach fragt, erscheint es hier.
phone-shutter-answer = Antworten
phone-shutter-retake = Neu
phone-shutter-photo = Foto
phone-shutter-video = Video
phone-shutter-file = Datei
# Screen reader label for the computer's name in the header. $name is the computer's name.
phone-computer-name-label = { $computer ->
        [mac] Mac
       *[pc] PC
    }: { $name }
phone-try-again = Erneut versuchen
# The default save folder's name, when no custom folder is set.
phone-downloads = Downloads
phone-sends-to-agent = Geht an den Agent
phone-paste-at-cursor = Am Cursor einfügen
phone-paste-on-hint = Dort eingefügt, wo der Cursor deines { $computer ->
        [mac] Macs
       *[pc] PCs
    } ist, und in { $folder } gespeichert
phone-paste-off-hint = In { $folder } auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } gespeichert und kopiert, bereit zum Einfügen
phone-connected = Verbunden
phone-reconnecting = Verbinde neu…
phone-not-paired = Nicht gekoppelt
phone-take-photo = Foto machen
phone-record-video = Video aufnehmen
phone-choose-file = Datei wählen
phone-cancel = Abbrechen

## Kopplung

phone-something-went-wrong = Etwas ist schiefgelaufen. Versuch es erneut.
# Keep <b> and </b> around the button's name: it shows in bold. "Allow" is the button on the computer.
phone-pair-confirm = Klick auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } auf <b>Erlauben</b>, wenn SnapToCursor diesen Code zeigt:
phone-pairing-code = Kopplungscode
phone-paired = Gekoppelt
phone-unpaired-anymore = Dieses Handy ist nicht mehr gekoppelt.
phone-unpaired-yet = Dieses Handy ist noch nicht gekoppelt.
phone-pair-denied = Dein { $computer ->
        [mac] Mac
       *[pc] PC
    } hat dieses Handy nicht erlaubt.
phone-pair-expired = Auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } hat niemand rechtzeitig geantwortet.
phone-ask-again = Erneut fragen
phone-ask-to-pair = Kopplung mit deinem { $computer ->
        [mac] Mac
       *[pc] PC
    } anfragen
phone-or-scan = Oder scanne den QR-Code in den SnapToCursor-Einstellungen auf deinem { $computer ->
        [mac] Mac
       *[pc] PC
    }.

## Eine Anfrage von einem Agent

phone-asks-photo = Ein Agent möchte ein Foto
phone-asks-video = Ein Agent möchte ein Video
# $seconds is a whole number.
phone-asks-video-seconds = Ein Agent möchte ein Video, etwa { $seconds } s
phone-sent-to-agent = An den Agent gesendet
phone-declined = Abgelehnt
phone-dismiss = Schließen
phone-reason = Grund (optional)
phone-decline = Ablehnen
phone-keep = Behalten

## The "Add to Home Screen" tip. Text in <key>, <share> and <add> is a button's name as the
## phone's browser shows it (Safari on iPhone, Chrome on Android): use the browser's own wording.

phone-install-title = Zum Home-Bildschirm
phone-install-how = Wie?
phone-install-how-label = So fügst du es zum Home-Bildschirm hinzu
phone-install-hide = Tipp ausblenden
phone-done = Fertig
phone-install-ios-1 = Tippe in Safari auf <share>Teilen</share>. Wenn du es nicht siehst, ist es unter <key>···</key>
phone-install-ios-2 = Tippe auf <add>Zum Home-Bildschirm</add>
phone-install-ios-3 = Tippe auf <key>Hinzufügen</key> und öffne SnapToCursor dann über das neue Symbol
phone-install-ios-note = Es öffnet im Vollbild und bleibt gekoppelt.
phone-install-android-1 = Öffne das Browsermenü <key>⋮</key>
phone-install-android-2 = Tippe auf <add>Installieren und Verknüpfung erstellen</add>
phone-install-android-3 = Tippe auf <key>Verknüpfung erstellen</key>, dann auf <key>Hinzufügen</key>
phone-install-android-4 = Wenn dein Handy fragt, tippe auf <key>Zum Startbildschirm hinzufügen</key>
phone-install-android-note = Das Symbol öffnet SnapToCursor in Chrome, weiterhin gekoppelt.
