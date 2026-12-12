# SnapToCursor: phone page text. English is the source; see docs/translating.md.
# $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.
# $keys is the paste shortcut on that computer, like ⌘V or Ctrl+V.

## Fel

phone-error-unreachable = Det går inte att nå { $computer ->
        [mac] din Mac
       *[pc] din dator
    }. Kontrollera att den är på samma wifi och att SnapToCursor körs.
phone-error-unpaired = Telefonen är inte parkopplad. Skanna QR-koden i SnapToCursors inställningar på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }.
phone-error-request-gone = Förfrågan finns inte längre – agenten kan ha slutat vänta.
phone-error-already-answered = Förfrågan har redan besvarats.
phone-error-too-big = Filen är för stor (max 1 GB).
phone-error-wrong-kind = Den här förfrågan gäller en annan sorts fil.
# $status is an HTTP status number.
phone-error-upload-failed = Uppladdningen misslyckades (fel { $status }). Försök igen.
phone-error-not-photo-or-video = Det är inte ett foto eller en video.
phone-error-pair-too-old = SnapToCursor på { $computer ->
        [mac] din Mac
       *[pc] din dator
    } är för gammal för att parkoppla så här. Uppdatera den, eller skanna QR-koden i dess inställningar.
phone-error-pair-busy = En annan telefon ber om att parkoppla just nu, eller så nekades den här nyss. Försök igen om ett par minuter, eller skanna QR-koden i SnapToCursors inställningar.
phone-error-pair-failed = { $computer ->
        [mac] Din Mac
       *[pc] Din dator
    } kunde inte ta emot förfrågan (fel { $status }). Försök igen.

## What happened to a capture on the computer. $app is an app's name, $folder a folder's.

phone-delivery-pasted-into = Inklistrad i { $app }
phone-delivery-pasted = Inklistrad i appen längst fram
phone-delivery-saved-and-copied = Sparad i { $folder } och kopierad
phone-delivery-copied = Kopierad på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }
phone-delivery-copied-not-trusted = Kopierad på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }. Tryck på { $keys } för att klistra in, eller tillåt Hjälpmedel på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }, klicka där den ska hamna och tryck på Klistra in igen.
phone-delivery-copied-locked = Kopierad på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }. Lås upp den och tryck på { $keys } för att klistra in.
phone-delivery-copied-elevated-app = Kopierad på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }. { $app } körs som administratör, så tryck på { $keys } där själv.
phone-delivery-copied-elevated = Kopierad på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }. Appen längst fram körs som administratör, så tryck på { $keys } där själv.
phone-delivery-copied-no-keyboard = Kopierad på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }. Tillåt tangentbordsåtkomst i SnapToCursors inställningar så klistras den in åt dig.
phone-delivery-copied-press-keys = Kopierad på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }. Tryck på { $keys } för att klistra in.
phone-delivery-saved-to = Sparad i { $folder }
phone-delivery-saved-to-your-folder = Sparad i din mapp
phone-delivery-failed = { $computer ->
        [mac] Din Mac
       *[pc] Din dator
    } kunde inte leverera den.

## Huvudskärm

phone-preview-alt = Förhandsvisning av din bild eller video
phone-other-tab = SnapToCursor är öppet i en annan flik. Du kan stänga den här.
phone-use-this-tab = Använd den här fliken
# $percent is a whole number.
phone-sending = Skickar… { $percent } %
# While sending waits for the computer to answer again. $pct is a whole number.
phone-sending-waiting = Väntar på nätverket…
phone-sending-waiting-detail = { $pct } % finns redan på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }. Skickandet fortsätter av sig självt.
# When the computer couldn't be reached for 10 minutes and the upload was dropped.
phone-sending-expired = Det gick inte att skicka klart
phone-sending-expired-detail = { $computer ->
        [mac] Din Mac
       *[pc] Din dator
    } gick inte att nå på mer än 10 minuter.
phone-send-again = Skicka igen
phone-paste-again = Klistra in igen
phone-ok = OK
# Above a request when several wait. $count is how many.
phone-request-position = 1 av { $count }
phone-idle-hint = Skicka ett foto, en video eller en fil till { $computer ->
        [mac] din Mac
       *[pc] din dator
    }. När en agent ber om något visas det här.
phone-shutter-answer = Svara
phone-shutter-retake = Ta om
phone-shutter-photo = Foto
phone-shutter-video = Video
phone-shutter-file = Fil
# Screen reader label for the computer's name in the header. $name is the computer's name.
phone-computer-name-label = { $computer ->
        [mac] Mac
       *[pc] Dator
    }: { $name }
phone-try-again = Försök igen
# The default save folder's name, when no custom folder is set.
phone-downloads = Hämtade filer
phone-sends-to-agent = Skickas till agenten
phone-paste-at-cursor = Klistra in vid markören
phone-paste-on-hint = Klistras in där markören står på { $computer ->
        [mac] din Mac
       *[pc] din dator
    } och sparas i { $folder }
phone-paste-off-hint = Sparas i { $folder } på { $computer ->
        [mac] din Mac
       *[pc] din dator
    } och kopieras, klar att klistra in
phone-connected = Ansluten
phone-reconnecting = Ansluter igen…
phone-not-paired = Inte parkopplad
phone-take-photo = Ta foto
phone-record-video = Spela in video
phone-choose-file = Välj fil
phone-cancel = Avbryt

## Parkoppling

phone-something-went-wrong = Något gick fel. Försök igen.
# Keep <b> and </b> around the button's name: it shows in bold. "Allow" is the button on the computer.
phone-pair-confirm = Klicka på <b>Tillåt</b> på { $computer ->
        [mac] din Mac
       *[pc] din dator
    } om SnapToCursor visar den här koden:
phone-pairing-code = Parkopplingskod
phone-paired = Parkopplad
phone-unpaired-anymore = Telefonen är inte parkopplad längre.
phone-unpaired-yet = Telefonen är inte parkopplad än.
phone-pair-denied = { $computer ->
        [mac] Din Mac
       *[pc] Din dator
    } tillät inte den här telefonen.
phone-pair-expired = Ingen svarade på { $computer ->
        [mac] din Mac
       *[pc] din dator
    } i tid.
phone-ask-again = Fråga igen
phone-ask-to-pair = Be { $computer ->
        [mac] din Mac
       *[pc] din dator
    } om parkoppling
phone-or-scan = Eller skanna QR-koden i SnapToCursors inställningar på { $computer ->
        [mac] din Mac
       *[pc] din dator
    }.

## En förfrågan från en agent

phone-asks-photo = En agent ber om ett foto
phone-asks-video = En agent ber om en video
# $seconds is a whole number.
phone-asks-video-seconds = En agent ber om en video, cirka { $seconds } s
phone-sent-to-agent = Skickat till agenten
phone-declined = Avböjd
phone-dismiss = Stäng
phone-reason = Anledning (valfritt)
phone-decline = Avböj
phone-keep = Behåll

## The "Add to Home Screen" tip. Text in <key>, <share> and <add> is a button's name as the
## phone's browser shows it (Safari on iPhone, Chrome on Android): use the browser's own wording.

phone-install-title = Lägg till på hemskärmen
phone-install-how = Hur?
phone-install-how-label = Så lägger du till på hemskärmen
phone-install-hide = Dölj tipset
phone-done = Klar
phone-install-ios-1 = Tryck på <share>Dela</share> i Safari. Ser du den inte finns den under <key>···</key>
phone-install-ios-2 = Tryck på <add>Lägg till på hemskärmen</add>
phone-install-ios-3 = Tryck på <key>Lägg till</key> och öppna sedan SnapToCursor från den nya symbolen
phone-install-ios-note = Den öppnas i helskärm och förblir parkopplad.
phone-install-android-1 = Öppna webbläsarens meny <key>⋮</key>
phone-install-android-2 = Tryck på <add>Installera och skapa genväg</add>
phone-install-android-3 = Tryck på <key>Skapa genväg</key> och sedan på <key>Lägg till</key>
phone-install-android-4 = Om telefonen frågar trycker du på <key>Lägg till på startskärmen</key>
phone-install-android-note = Symbolen öppnar SnapToCursor i Chrome, fortfarande parkopplad.
