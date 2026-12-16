# SnapToCursor: desktop text. English is the source; see docs/translating.md.

# Settings > Language: the chosen language isn't one SnapToCursor offers.
error-unknown-language = SnapToCursor finns inte på språket ”{ $language }”.

## Fönster

window-settings = SnapToCursor – inställningar
window-connect-phone = Anslut en telefon
window-screenshot-editor = SnapToCursor – skärmbild
window-photo-from-phone = Foto från { $device }
window-recording-editor = SnapToCursor – inspelning

## Menyn i menyraden

tray-phone-connected = Telefon ansluten
tray-no-phone = Ingen telefon ansluten
tray-connect-phone = Anslut en telefon…
tray-settings = Inställningar…
tray-check-updates = Sök efter uppdateringar…
tray-checking-updates = Söker efter uppdateringar…
tray-open-save-folder = Öppna mappen för sparade filer
tray-send-test-request = Skicka testförfrågan
# The request the phone shows after "Send test request".
tray-test-request-text = Test: ta ett valfritt foto
tray-report-issue = Rapportera ett problem…
tray-request-feature = Föreslå en funktion…
tray-quit = Avsluta
tray-take-screenshot = Ta skärmbild
tray-show-screenshot-editor = Visa skärmbildsredigeraren
# A disabled line when the phone port is taken. $port is a number; settings.json is a file name.
tray-port-in-use = Port { $port } används redan – ändra den i settings.json
tray-agent-port-in-use = Agentporten { $port } används redan – ändra den i settings.json

## Uppdateringar

# Menu item. $version is like 0.6.0.
update-menu-install = Uppdatera till { $version }… (startar om SnapToCursor)
update-menu-get = Hämta { $version }… (öppnar nedladdningssidan)
update-menu-downloading = Laddar ned uppdatering…
update-menu-restart = Starta om för att uppdatera till { $version }
update-available-title = SnapToCursor { $version } finns
# Notification text. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-announce-install = Välj ”Uppdatera till { $version }…” i { $menu ->
        [linux] SnapToCursors meny
       *[menubar] menyn i menyraden
    } för att installera den.
update-announce-get = Välj ”Hämta { $version }…” i { $menu ->
        [linux] SnapToCursors meny
       *[menubar] menyn i menyraden
    } för att ladda ned den.
# Notification on the first launch after an update. $version is like 0.7.0.
update-updated-title = Uppdaterad till { $version }
# Notification text on macOS; clicking it opens the release notes.
update-updated-text-mac = Se vad som är nytt
# Notification text on Windows and Linux. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-updated-text-menu = Se vad som är nytt i { $menu ->
        [linux] SnapToCursors meny
       *[menubar] menyn i menyraden
    }.
# Menu item (Windows and Linux) after an update; opens the release notes.
update-whats-new = Nytt i { $version }
update-failed-title = SnapToCursor kunde inte uppdateras
update-gone = Uppdateringen finns inte längre.
update-installed-title = SnapToCursor { $version } är installerad
update-installed-text = Den startar nästa gång du öppnar SnapToCursor.
update-check-timed-out = Sökningen efter uppdateringar tog för lång tid.
update-download-timed-out = Nedladdningen tog för lång tid.
update-not-checked = Ingen uppdatering har sökts.
update-confirm-title = Uppdatera SnapToCursor
update-confirm-text = En agent väntar på en bild eller video. Vill du uppdatera och starta om ändå?
update-and-restart = Uppdatera och starta om
# Dialog shown after "Check for Updates…". $current is the installed version.
update-found-install = Du har { $current }. SnapToCursor startar om när den uppdateras.
update-found-get = Du har { $current }. Nedladdningssidan öppnas.
update-get-version = Hämta { $version }
update-up-to-date-title = Du har den senaste versionen
update-up-to-date-text = SnapToCursor { $current } är den senaste versionen.
update-check-failed-title = Det gick inte att söka efter uppdateringar
update-checks-off-dev = Uppdateringssökning är av i utvecklingsversioner.

## Dialogknappar

dialog-cancel = Avbryt
dialog-later = Senare

## Menyn i menyraden: inspelning

rec-menu-record-screen = Spela in skärmen
rec-menu-edit-last = Redigera senaste bild eller video
# After Record Screen, below macOS 15.
rec-menu-needs-macos-15 = Kräver macOS 15
# Disabled header while recording. $elapsed is like 1:05.
rec-menu-recording = Spelar in · { $elapsed }
rec-menu-stop = Stoppa inspelningen
rec-menu-pause = Pausa
rec-menu-resume = Fortsätt
rec-menu-mute = Stäng av mikrofonen
rec-menu-unmute = Slå på mikrofonen
rec-menu-mic-on = Slå på mikrofonen
rec-menu-restart = Börja om
rec-menu-discard = Släng
rec-menu-back = Tillbaka till området
# $format is GIF, MP4 or WEBM; $percent is a whole number.
rec-menu-making = Gör { $format } · { $percent } %
rec-menu-cancel-export = Avbryt export
rec-menu-save-failed = Det gick inte att spara inspelningen
rec-menu-try-again = Försök igen
rec-menu-open-in-editor = Öppna i redigeraren

## Inställningar: fel och problem. $error is the system's own error text (English).

error-shortcut-in-use = Kortkommandot används redan av en annan app.
# $platform is "mac" or "other" (Windows, Linux).
error-shortcut-invalid = Det kortkommandot går inte att använda. { $platform ->
        [mac] Håll ned ⌘, ⌃ eller ⌥ och tryck på en tangent.
       *[other] Håll ned Ctrl eller Alt och tryck på en tangent.
    }
# In the menu and Settings when another app held the shortcut at launch. $shortcut is like ⌘⇧2.
problem-shortcut-in-use = Kortkommandot för skärmbild, { $shortcut }, används av en annan app
error-screenshots-need-macos-14 = Skärmbilder kräver macOS 14 Sonoma eller senare.
error-screenshots-unavailable = Skärmbilder är inte tillgängliga här.
error-save-shortcut = Det gick inte att spara kortkommandot: { $error }
error-pair-request-closed = Den parkopplingsförfrågan är inte längre öppen. Fråga igen från telefonen.
error-save-name = Det gick inte att spara namnet: { $error }
error-read-status = Det gick inte att läsa status: { $error }
error-new-pairing-code = Det gick inte att skapa en ny parkopplingskod: { $error }
error-remove-phone = Det gick inte att ta bort telefonen: { $error }
error-save-appearance = Det gick inte att spara utseendet: { $error }
error-launch-at-login = Det gick inte att ändra start vid inloggning: { $error }
error-save-cleanup = Det gick inte att spara inställningen för rensning: { $error }
error-save-delivery-mode = Det gick inte att spara leveranssättet: { $error }
error-save-folder = Det gick inte att spara mappen: { $error }
error-use-folder = Det gick inte att använda den mappen: { $error }
error-choose-folder = Det gick inte att välja en mapp: { $error }
# Settings > phone name. $max is a number.
error-name-too-long = Namnet får vara högst { $max } tecken

## Parkopplingsförfrågningar: what asks to pair (a browser name may follow)

pair-device-android = Android-telefon
pair-device-phone = Telefon
pair-device-home-screen = Hemskärm

## Skärmbilder. $error is the system's own error text (English).

shot-permission-title = Behörighet för skärminspelning behövs
shot-permission-text = SnapToCursor behöver behörighet för Skärminspelning för att kunna ta skärmbilder.
shot-denied-title = Skärmbilder är avstängda
shot-denied-text = Skärmbilder nekades för SnapToCursor. Ta en skärmbild igen och välj Tillåt.
shot-open-failed-title = Det gick inte att öppna bilden
shot-nothing-to-edit-title = Ingen skärmbild att redigera
shot-nothing-to-edit-text = Ta en skärmbild först.
shot-markup-missing = Den markerade skärmbilden kom aldrig fram.
shot-editor-did-not-open = redigeraren öppnades inte: { $error }
shot-failed-title = Det gick inte att ta skärmbilden
shot-not-editing = Ingen skärmbild redigeras.
shot-markup-not-png = Den markerade skärmbilden är inte en PNG.
shot-save-failed-because = Det gick inte att spara skärmbilden: { $error }.
shot-save-failed = Det gick inte att spara skärmbilden.
shot-copy-and-save-failed = Det gick varken att kopiera skärmbilden ({ $copy_error }) eller spara den: { $save_error }
shot-copied-not-saved = Skärmbilden kopierades men sparades inte
shot-saved-not-copied = Skärmbilden sparades men kopierades inte
shot-copy-failed-because = Det gick inte att kopiera den: { $error }
shot-copied-and-saved = Skärmbilden kopierades och sparades
shot-image-saved = Bilden sparades
# $file is a file name, $folder a folder name.
shot-file-in-folder = { $file } ligger i { $folder }.
shot-saved-elsewhere = Det gick inte att spara bredvid { $name }; sparades i { $folder } i stället.
shot-copy-image-failed = Det gick inte att kopiera bilden: { $error }
error-something-went-wrong = Något gick fel.

## Skärminspelning. $error and $reason are the system's own error text (English).

rec-save-failed-title = Det gick inte att spara inspelningen
rec-save-failed-because = Det gick inte att spara inspelningen: { $reason }.
rec-unsupported-macos = Skärminspelning kräver macOS 15 Sequoia eller senare.
rec-unsupported-windows = Skärminspelning kräver Windows 10 version 2004 eller senare.
rec-unsupported-linux = Skärminspelning kräver ScreenCast-portalen och GStreamers PipeWire- och VP8-plugin (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).
rec-copied-and-saved = Inspelningen kopierades och sparades
# $folder is a folder name, $file a file name.
rec-copied-and-saved-text = Klar att klistra in, och sparad i { $folder }: { $file }
rec-copied-not-saved = Inspelningen kopierades men sparades inte
rec-save-it-failed = Det gick inte att spara den: { $error }
rec-saved-not-copied = Inspelningen sparades men kopierades inte
rec-saved-not-copied-text = Sparad i { $folder }. Det gick inte att kopiera den: { $error }
rec-reopen-failed-title = Det gick inte att öppna inspelningen
rec-cannot-record-title = Det går inte att spela in skärmen
rec-gif-only-screen = GIF:ar görs bara av skärminspelningar
rec-gif-too-long = GIF:ar hålls under 30 s; trimma för att aktivera
error-save-microphone = Det gick inte att spara mikrofonen: { $error }
error-recording-open = En inspelning är redan öppen
error-recording-still-saving = Den inspelningen sparas fortfarande
error-recording-unavailable = Skärminspelning är inte tillgänglig
error-save-setting = Det gick inte att spara inställningen: { $error }
# Dialogs from the tray menu while recording. $time is like 0:42.
rec-menu-ask-discard = Vill du slänga inspelningen på { $time }?
rec-menu-ask-restart = Vill du slänga inspelningen på { $time } och börja om?
rec-menu-ask-back = Vill du slänga inspelningen på { $time } och gå tillbaka till området?
rec-ask-go-back = Gå tillbaka

## Notiser

# When an agent asks for a capture and no phone is connected. The agent's prompt shows under it.
notify-agent-asks-photo = En agent ber om ett foto
notify-agent-asks-video = En agent ber om en video
notify-agent-asks-file = En agent ber om en fil
notify-agent-asks-screenshot = En agent ber om en skärmbild
notify-agent-asks-recording = En agent ber om en skärminspelning
notify-phone-paired-title = Ny telefon parkopplad
notify-phone-paired-body = { $label } kan nu skicka till { $computer ->
        [mac] den här Macen
       *[pc] den här datorn
    }. Inte du? Ta bort den i inställningarna.

## The card in the corner after a capture

# $fileManager is Finder, File Explorer or Files: product names, not translated.
card-show-in-folder = Klicka för att visa i { $fileManager }
# A saved file's folder and name, like "Pictures · Screenshot 2026-12-11.png".
card-place = { $folder } · { $file }
card-shot-copied = Skärmbild kopierad
card-device-fallback = telefon
card-photo-copied = Foto från { $device } kopierat
card-video-copied = Video från { $device } kopierad
card-photo-copied-not-saved = Foto från { $device } kopierat, inte sparat
card-video-copied-not-saved = Video från { $device } kopierad, inte sparad
card-file-copied = Fil från { $device } kopierad
card-photo-failed = Kunde inte kopiera fotot från { $device }
card-video-failed = Kunde inte kopiera videon från { $device }
card-held = Klistras inte in medan du spelar in. Den ligger i urklipp.
card-paste = Klistra in
card-edit = Redigera
card-capture-gone = Den här bilden eller videon finns inte längre.
card-paste-not-trusted = SnapToCursor behöver åtkomst till Hjälpmedel för att klistra in.
card-paste-no-target = Det finns ingen app att klistra in i. Den ligger i urklipp.
card-paste-locked = Skärmen är låst. Den ligger i urklipp.
card-paste-elevated = Appen längst fram körs som administratör. Den ligger i urklipp.
card-paste-no-keyboard = Tangentbordsåtkomst för att klistra in har inte beviljats.
card-paste-not-pasted = Inte inklistrad. Den ligger i urklipp.
# A recording's export on its card. $format is GIF, MP4 or WEBM; $folder a folder name.
rec-card-making = Gör { $format }…
rec-card-then = Kopieras sedan och sparas i { $folder }
rec-card-copied = { $format } kopierad
rec-card-save-as-mp4 = Spara som MP4
