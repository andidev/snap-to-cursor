# SnapToCursor: settings text. English is the source; see docs/translating.md.

## Allmänt

settings-language = Språk
# The first choice: follow the computer's language. $name is that language's own name, like English or Deutsch.
settings-language-system = System ({ $name })

## Delade delar. $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.

settings-scan-title = Skanna med telefonens kamera
settings-scan-open-from-home = Eller öppna SnapToCursor från telefonens hemskärm.
settings-scan-add-to-home = Lägg sedan till sidan på hemskärmen så öppnar du den med ett tryck.
settings-pair-request-label = Parkoppla en telefon?
# Keep <b> and </b>: the question shows in bold. $device is the phone's kind, like "Android phone".
settings-pair-request = <b>Parkoppla en telefon?</b> { $device } vill skicka bilder och videor till { $computer ->
        [mac] den här Macen
       *[pc] den här datorn
    }. Tillåt det bara om telefonen visar den här koden:
settings-pairing-code = Parkopplingskod
settings-pairing-qr = QR-kod för parkoppling
settings-allow = Tillåt
settings-deny = Neka
settings-agent-waiting-label = En agent väntar
# $kind is what the agent asked for.
settings-agent-wants = En agent vill ha { $kind ->
        [photo] ett foto
        [video] en video
       *[file] en fil
    }
settings-not-checked = Inte kontrollerat än
settings-checked-just-now = Kontrollerat nyss
settings-checked-minutes-ago = { $count ->
        [one] Kontrollerat för { $count } minut sedan
       *[other] Kontrollerat för { $count } minuter sedan
    }
settings-checked-hours-ago = { $count ->
        [one] Kontrollerat för { $count } timme sedan
       *[other] Kontrollerat för { $count } timmar sedan
    }
settings-checked-days-ago = { $count ->
        [one] Kontrollerat för { $count } dag sedan
       *[other] Kontrollerat för { $count } dagar sedan
    }

## Fönstret Anslut en telefon (och avsnittet Telefon i Inställningar)

# $error is the system's own error text, in English.
settings-error-read-status = Det gick inte att läsa status: { $error }
settings-loading = Läser in…
settings-copied = Kopierad
settings-copy-link = Kopiera länk
settings-no-network = Ingen nätverksadress hittades. Anslut { $computer ->
        [mac] den här Macen
       *[pc] den här datorn
    } till wifi.
settings-phone-connected = Telefon ansluten
settings-no-phone-connected = Ingen telefon ansluten
settings-phone-off = Skicka foton och videor från telefonen till { $computer ->
        [mac] den här Macen
       *[pc] den här datorn
    }.
settings-connect-phone = Anslut en telefon…
settings-phone-firewall = Windows frågar om SnapToCursor får använda nätverket. Låt Privata nätverk vara markerat och klicka på Tillåt åtkomst.
settings-try-again = Försök igen
settings-pasting-allowed = Inklistring tillåten
settings-allow-pasting = Tillåt inklistring
settings-allow-pasting-detail = Slå på SnapToCursor under Hjälpmedel så klistras foton in där markören står.
# A button that opens System Settings.
settings-allow-ellipsis = Tillåt…

## Inställningsfönstret

settings-group-update = Uppdatering
settings-group-phone = Telefon
settings-tab-capture = Bild och video
settings-sections = Inställningarnas delar
settings-group-saving = Spara
settings-group-screenshots = Skärmbilder
settings-group-recordings = Skärminspelningar
settings-group-agents = Agenter
settings-group-permissions = Behörigheter
settings-group-general = Allmänt
settings-open-settings = Öppna Inställningar
settings-ask-again = Fråga igen
settings-warn-network-public = Det här wifi-nätverket är inställt som Offentligt, så Windows-brandväggen stänger ute telefoner. Ändra det till Privat.
settings-warn-keyboard-off = Tangentbordsåtkomst är av, så SnapToCursor kan inte klistra in i dina appar.
settings-warn-accessibility-off = Hjälpmedel är av, så SnapToCursor kan inte klistra in i dina appar.
settings-warn-screen-recording-off = Skärminspelning är av, så SnapToCursor kan inte ta skärmbilder.
settings-warn-notifications-off = Notiser är av, så du får inte veta när en agent ber om en bild eller video.
settings-tray-missing = Ditt skrivbord kan inte visa SnapToCursors symbol i den övre panelen. I GNOME slår du på tillägget AppIndicator. Allt som finns i menyn finns också här.

# $version is a version number, like 0.5.0.
settings-version = Version { $version }
settings-checking = Söker…
settings-check-failed = Det gick inte att nå GitHub. Försök igen.
# $checked is one of the settings-checked-* or settings-not-checked messages.
settings-update-schedule = { $checked } · söker var 6:e timme
settings-check-now = Sök nu
settings-downloading-update = Laddar ned uppdatering…
settings-update-available = SnapToCursor { $version } finns
settings-update-opens-download-page = Öppnar nedladdningssidan.
settings-update-restarts = SnapToCursor startar om vid installationen.
settings-update-get = Hämta { $version }
settings-update-to = Uppdatera till { $version }
settings-update-restart = Starta om för att uppdatera
settings-update-auto = Installera uppdateringar automatiskt
settings-update-auto-help = Uppdateringar laddas ner i bakgrunden och installeras när du inte är vid datorn, när du loggar in eller när den vaknar.
settings-footer-version = SnapToCursor { $version }

settings-hide = Dölj
settings-show = Visa
settings-name-on-phone = Namn på telefonen
settings-name-on-phone-detail = Skiljer { $computer ->
        [mac] den här Macen
       *[pc] den här datorn
    } från andra på hemskärmen. Korta namn passar bäst; lägg till symbolen igen för att byta namn.
settings-paste-at-cursor = Klistra in vid markören
settings-paste-at-cursor-detail = Det du skickar från telefonen klistras också in där markören står.
settings-paste-at-cursor-detail-windows = Det du skickar från telefonen klistras också in där markören står. Appar som körs som administratör tar inte emot det: tryck på Ctrl+V där själv.

settings-capture-card = Visa ett kort efter varje bild eller video
settings-capture-card-detail = I stället för en notis. Klicka på det för att hitta filen.

settings-save-folder = Mapp för sparade filer
settings-save-folder-detail = Skärmbilder, inspelningar och det du skickar från telefonen. Allt kopieras också, klart att klistra in.
# The default save folder's name, when no folder is chosen.
settings-downloads = Hämtade filer
settings-show-in-finder = Visa i Finder
settings-show-in-explorer = Visa i Utforskaren
settings-show-in-file-manager = Visa i filhanteraren
settings-change-folder = Ändra…
settings-cleanup = Radera gamla bilder och videor
settings-cleanup-detail = Bara de som SnapToCursor har sparat; inget annat i mappen rörs.
# <field></field> is where the number box goes. $count is the number in it.
settings-cleanup-after = { $count ->
        [one] efter <field></field> dag
       *[other] efter <field></field> dagar
    }
settings-cleanup-days-label = Antal dagar att spara bilder och videor

settings-shortcut = Kortkommando
settings-screenshots-need-macos-14 = Skärmbilder kräver macOS 14 Sonoma eller senare.
settings-screenshots-need-desktop = Skärmbilder kräver en skrivbordssession.
settings-format = Format
settings-start-recording = Starta inspelning
# "T" is the key that switches the choice in the area picker; keep it as T.
settings-start-recording-detail = T i väljaren växlar
settings-start-now = Direkt
settings-start-countdown-seconds = Efter { $seconds } s nedräkning
settings-start-key = Vid tangenttryck
settings-computer-audio = Datorljud
settings-computer-audio-detail = Ljud från appar, inte mikrofonen
settings-microphone = Mikrofon
settings-microphone-denied = Mikrofonåtkomst är av; inspelningarna saknar röst.
settings-off = Av
settings-default-microphone = Standardmikrofon
settings-show-clicks = Visa klick
settings-show-clicks-detail = Ritar en ring i videon där du klickar. Agenter får alltid klicken som text.
settings-recordings-need-windows = Skärminspelning kräver Windows 10 version 2004 eller senare.
settings-recordings-need-macos-15 = Skärminspelning kräver macOS 15 Sequoia eller senare.
# Package names in parentheses stay as they are.
settings-recordings-need-linux = Skärminspelning kräver ScreenCast-portalen och GStreamers PipeWire- och VP8-plugin (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).

# Claude Code is a product name: don't translate it.
settings-claude-code = Claude Code
settings-claude-code-detail = Lägger till SnapToCursor med ett kommando i Terminal
settings-copy-command = Kopiera kommando
# Cursor is a product name: don't translate it.
settings-other-apps = Cursor och andra appar
settings-show-config = Visa konfiguration ›
settings-hide-config = Dölj konfiguration
settings-http-config = HTTP-konfiguration
settings-copy-http-config = Kopiera HTTP-konfiguration
settings-stdio-config = stdio-konfiguration
settings-copy-stdio-config = Kopiera stdio-konfiguration
settings-stdio-detail = Verktyg som bara kan starta ett kommando använder stdio-varianten; de startar SnapToCursor om det inte redan körs.

settings-keyboard-access = Tangentbordsåtkomst
settings-keyboard-refused = Skrivbordet tillät det inte. Fråga igen, eller tryck själv på Ctrl+V efter varje bild eller video.
settings-allowed = Tillåten
settings-not-allowed = Inte tillåten
settings-not-asked = Inte tillfrågad än
settings-accessibility = Hjälpmedel
settings-accessibility-after-update = Efter en uppdatering av SnapToCursor kan du behöva tillåta det igen.
settings-notifications = Notiser
settings-screen-recording = Skärminspelning
# "Mic" is the microphone button in the recording controls.
settings-microphone-not-asked = Frågas första gången du slår på Mick

settings-appearance = Utseende
settings-appearance-detail = Inställningar och redigerarna; verktygsfälten förblir svarta
settings-appearance-system = System
settings-appearance-light = Ljust
settings-appearance-dark = Mörkt
settings-open-at-login = Öppna vid inloggning
settings-unpair-confirm = Ta bort alla parkopplingar? En ny kod skapas och alla parkopplade telefoner slutar fungera.
settings-confirm = Bekräfta
settings-cancel = Avbryt
# $date is a short date like "12 Dec"; $when is "now" or "5 minutes ago".
settings-phones = Telefoner
settings-phones-paired = { $count ->
    [one] En telefon parkopplad
   *[other] { $count } telefoner parkopplade
}
settings-connect-another-phone = Parkoppla en till telefon…
settings-permissions-all-allowed = Allt tillåtet
settings-show-all = Visa alla ›
settings-show-less = Visa färre
settings-phone-paired = Parkopplad { $date }
settings-phone-moved-over = flyttad hit { $date }
settings-phone-seen = sedd { $when }
settings-phone-remove = Ta bort
# Spoken name of a phone's Remove button; $label is the phone.
settings-phone-remove-label = Ta bort { $label }
settings-remove-note = Om du tar bort en telefon skapas en ny QR-kod. Dina andra telefoner fortsätter fungera.
settings-unpair-all = Ta bort alla parkopplingar…
settings-report-issue = Rapportera ett problem
settings-request-feature = Föreslå en funktion

## Skärmbildsredigerare och väljare. Key names (⌘, ⇧, Esc, Enter, Space, Tab) stay as they are.

# $keys is the shortcut, like ⌘⇧1.
editor-shortcut-label = Kortkommando { $keys }
editor-type-shortcut = Tryck på ett kortkommando…
editor-done = Klar
editor-done-saves-to = Kopierar den och sparar den i { $folder }
# $status is an HTTP status number.
editor-load-failed = Skärmbilden lästes inte in ({ $status }).
# Keep <b> and </b> around the gestures: they show in bold.
editor-start-hint = <b>Dra:</b> en pil · <b>Dubbelklicka:</b> text
editor-esc-again = Tryck på <b>Esc</b> igen för att slänga skärmbilden och dina markeringar
editor-drag-to-bend = Dra för att böja
editor-color-red = Röd
editor-color-yellow = Gul
editor-color-blue = Blå
editor-color-green = Grön
editor-color-black = Svart
editor-color-white = Vit
editor-size-small = Liten
editor-size-medium = Mellan
editor-size-large = Stor
# $size is a size's name; $keys is the modifier keys, like ⌘⇧. > and < are keys too.
editor-size-hint = { $size } ({ $keys }> större, { $keys }< mindre)
editor-hide-blur = Oskärpa
editor-hide-blur-hint = Oskärpa: låtsastext med oskärpa, skapad ur ingenting, så den kan inte göras skarp igen
editor-hide-erase = Sudda
editor-hide-erase-hint = Sudda: fylls med färgen runt omkring, som om inget fanns där
editor-hide-box = Ruta
editor-hide-box-hint = Ruta: en heltäckande ruta, synligt dold
editor-fill-none = Ingen fyllning
editor-fill-none-hint = Ingen fyllning: bara kanten
editor-fill-tint = Tonad
editor-fill-tint-hint = Tonad: rektangelns färg, genomskinlig, så att det under den fortfarande syns
editor-fill-solid = Heltäckande
editor-fill-solid-hint = Heltäckande: rektangelns färg, ogenomskinlig, så att den täcker det som är under
editor-fill-spotlight = Spotlight
editor-fill-spotlight-hint = Spotlight: tonar ner allt utanför rektangeln, så att det som är inuti framträder
editor-step-numbers = Siffror: 1, 2, 3
editor-step-letters = Bokstäver: A, B, C
editor-heads-end = Pilspets i slutet
editor-heads-both = Pilspetsar i båda ändar
editor-heads-none = Inga pilspetsar (en linje)
editor-flip = Vänd riktning
editor-mark = Markering
# $count is how many marks are selected (always 2 or more).
editor-marks = { $count } markeringar
editor-delete = Radera
editor-delete-all = Radera alla
editor-discard = Släng
editor-discard-ask = Släng?
editor-undo = Ångra
editor-redo = Gör om
editor-tool-arrow = Pil
editor-tool-rectangle = Rektangel
editor-tool-text = Text
editor-tool-step = Steg
editor-tool-step-hint = Steg: varje klick lägger till nästa nummer. Välj 1 eller A på ett markerat steg
editor-tool-pencil = Penna
editor-tool-marker = Överstrykningspenna
editor-tool-marker-hint = Överstrykningspenna: dra för att markera. Håll ned ⇧ för en rak linje
editor-tool-hide = Dölj
editor-tool-hide-hint = Dölj: täcker över för gott. Inget under sparas, så det kan inte göras skarpt igen
editor-tool-crop = Beskär
editor-tool-crop-hint = Beskär: korta skärmbilden till det som är viktigt. Inget försvinner förrän du är klar, så du kan vidga den igen
editor-crop-reset = Återställ
editor-crop-cancel = Avbryt
editor-crop-apply = Beskär
editor-crop-snap = Fäst mot kanter
editor-crop-snap-on-hint = Fäst mot kanter: på. Håll ned { $keys } för att dra fritt
editor-crop-snap-off-hint = Fäst mot kanter: av
editor-crop-snap-free = { $key } fritt
editor-crop-size = { $w } × { $h }

## Områdesväljare (skärmbilder och inspelningar)

# Next to the mouse. Keep <b> and </b> around the gestures. $target: "window" when over a window, else "screen".
# $then: "records" when the pick starts a recording, else "nothing".
picker-hint = <b>Klicka:</b> { $target ->
        [window] det här fönstret
       *[screen] hela skärmen
    } · <b>Dra:</b> ett område{ $then ->
        [records] {" "}· sedan spelas det in
       *[nothing] {""}
    }
# Under the hint. $key is the skip-editor key as this OS writes it (⌘ on the Mac, Alt elsewhere). Keep <b> and </b> around it.
picker-skip-hint = <b>{ $key }:</b> hoppa över redigeraren
picker-window-only-hint = <b>{ $key }-klick:</b> bara det här fönstret, inget ovanpå
picker-window-only-held = Klicka för att spela in bara det här fönstret, inget ovanpå
# Shown instead while that key is down. $then: "records" when the pick starts a recording, else "nothing".
picker-skip-held = { $then ->
        [records] Släpp för att spela in, ingen redigerare efteråt
       *[nothing] Släpp för att kopiera, ingen redigerare
    }
picker-start-now = Direkt
# $seconds is a whole number.
picker-start-countdown = { $seconds } s
picker-start-key = Vid tangenttryck
picker-start-now-hint = Spelar in så fort du har valt (klicka: räkna ned först)
picker-start-countdown-hint = Räknar ned { $seconds } s innan inspelningen; valfri tangent avbryter (längden ställer du in i Inställningar; klicka: starta med en tangent)
picker-start-key-hint = Väntar efter valet: valfri tangent startar, Esc avbryter (klicka: spela in direkt)
# $start is one of the picker-start-* labels.
picker-start-label = Start: { $start }
# A tooltip with its key. $text is the tooltip, $key the key, like M.
picker-with-key = { $text } ({ $key })
picker-mic = Mick
picker-mic-denied = Mikrofonen är inte tillåten: tillåt SnapToCursor i Systeminställningar, eller stäng av Mick
picker-mic-missing = Mikrofonen är inte ansluten · inspelningen startar utan den
picker-mic-on = Mikrofon på (klicka för av)
picker-mic-off = Mikrofon av (klicka för att slå på)
picker-computer-audio = Datorljud
picker-computer-audio-on = Datorljud på: ljud från appar, som de andra i ett samtal (klicka för Av)
picker-computer-audio-off = Datorljud av: klicka för att spela in ljud från appar, som de andra i ett samtal
picker-show-clicks = Visa klick
picker-show-clicks-hint = Visa klick: ritar en ring i videon där du klickar. Agenter får alltid klicken som text.
# $mode is Photo or Video as translated; $keys its shortcut. P and V are keys.
picker-mode-hint-keys = { $mode } ({ $keys }; P eller V växlar)
picker-mode-hint = { $mode } (P eller V växlar)
picker-take = Ta
picker-photo = Foto
picker-video = Video
picker-full-screen = Hela skärmen
picker-full-screen-hint = Ta hela skärmen (F)
picker-cancel = Avbryt
picker-cancel-hint = Avbryt (Esc)

## Inspelning: området innan den startar, pillret medan den spelar in, och videoredigeraren

rec-area-hint = · dra för att flytta, ett hörn för att ändra storlek
# A window with no title.
rec-window = Fönster
rec-whole-screen = Hela skärmen
rec-follows-window = · följer fönstret
rec-follows-window-area = · följer fönstret · dra det eller ett hörn för ett område
rec-start-recording = Starta inspelning
rec-any-key-starts = Valfri tangent startar · Esc avbryter
rec-keys-elsewhere = Tangenterna går till en annan app · klicka här
# Short for microphone, on a small button.
rec-mic = Mick
rec-record = Spela in
rec-record-hint = Spela in (Enter)
# $error is the system's own error text, in English.
rec-start-failed = Det gick inte att starta inspelningen: { $error }
# Keep <b> and </b>. $platform is "mac" (System Settings) or "pc" (Settings).
rec-mic-denied = <b>Mikrofonen är avstängd för SnapToCursor.</b> Slå på den i { $platform ->
        [mac] Systeminställningar
       *[pc] Inställningar
    } för att spela in din röst. Inspelningen fungerar ändå utan den.
rec-mic-missing = <b>Din mikrofon är inte ansluten.</b> Anslut den eller välj en annan i Inställningar. Inspelningen fungerar ändå utan den.
rec-open-system-settings = Öppna Systeminställningar
rec-not-now = Inte nu
# $time is the recording's length, like 0:42.
rec-ask-discard = Vill du slänga inspelningen på { $time }?
rec-ask-restart = Vill du slänga inspelningen på { $time } och börja om?
rec-ask-back = Vill du slänga inspelningen på { $time }?
rec-discard = Släng
rec-restart = Börja om
rec-go-back = Gå tillbaka
rec-keep-recording = Fortsätt spela in
# Keep <key> and </key> around the key's name.
rec-esc-goes-back = <key>Esc</key> tillbaka till att välja området
rec-stop = Stoppa
rec-saving = Sparar…
rec-low-disk = Lite utrymme
rec-low-disk-hint = Lite ledigt utrymme: stoppar av sig själv under 500 MB
rec-mute = Stäng av mikrofonen
rec-unmute = Slå på mikrofonen
rec-mute-computer-audio = Stäng av datorljudet
rec-unmute-computer-audio = Slå på datorljudet
rec-sound = Ljud
# The pill's Mic button while the take has no mic; pressing it turns the mic on.
rec-mic-off = Mikrofon av · klicka för att slå på
rec-computer-audio-off = Datorljud av · klicka för att slå på
# Shown for a few seconds when a recording starts with a source off.
rec-start-hint-mic = Mikrofon av · klicka för att slå på
rec-start-hint-computer-audio = Datorljud av · klicka för att slå på
rec-start-hint-both = Mikrofon och datorljud av
rec-mic-failed = Det gick inte att slå på mikrofonen
rec-computer-audio-failed = Det gick inte att slå på datorljudet
# $platform is "mac" (System Settings) or "pc" (Windows Settings).
rec-mic-denied-tip = Mikrofonåtkomst är av i { $platform ->
        [mac] Systeminställningar
       *[pc] Windows-inställningar
    }
rec-play = Spela upp
rec-pause = Pausa
rec-resume = Fortsätt
# $error is the system's own error text, in English.
rec-save-failed = Det gick inte att spara inspelningen: { $error }.
rec-esc-again = Tryck på <b>Esc</b> igen för att slänga inspelningen
rec-gif-limit = GIF:ar hålls under 30 s; trimma för att aktivera
rec-gif-unavailable = GIF:ar görs bara av skärminspelningar
rec-gif-hint = GIF: spelas överallt, utan ljud
# $format is MP4 or WebM.
rec-video-hint = { $format }: liten, med ljud
# The file size estimate. $kb (under 1000), $mb (under 1000) and $gb are numbers.
rec-estimate-kb = ≈ { $kb } kB
rec-estimate-mb = ≈ { NUMBER($mb, minimumFractionDigits: 1, maximumFractionDigits: 1) } MB
rec-estimate-mb-whole = ≈ { $mb } MB
rec-estimate-gb = ≈ { NUMBER($gb, minimumFractionDigits: 1, maximumFractionDigits: 1) } GB
# The kept length: "15.5 s", "1 min 23.5 s", "1 h 23 min 1.3 s". $seconds has one decimal and
# is under 60; $minutes is under 60.
rec-kept-seconds = { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } s
rec-kept-minutes = { $minutes } min { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } s
rec-kept-hours = { $hours } h { $minutes } min { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } s
# $total is the whole recording's length, like 0:21.4.
rec-of-total = av { $total }
rec-trim-start = Trimma början
rec-trim-end = Trimma slutet
# I, S, O and E are keys.
rec-trim-start-hint = Dra för att trimma början (I eller S: vid uppspelningshuvudet)
rec-trim-end-hint = Dra för att trimma slutet (O eller E: vid uppspelningshuvudet)
rec-trim-hint = Dra i ändarna eller markera ett intervall för att trimma
# Short forms of Small, Medium and Large, on small buttons: one or two letters.
editor-size-s = S
editor-size-m = M
editor-size-l = L
# A sample letter drawn at each text size: one capital letter of your script.
editor-size-sample = A

## The card in the corner after a capture

card-close = Stäng
