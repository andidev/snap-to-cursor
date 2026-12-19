# SnapToCursor: settings text. English is the source; see docs/translating.md.

## Général

settings-language = Langue
# The first choice: follow the computer's language. $name is that language's own name, like English or Deutsch.
settings-language-system = Système ({ $name })

## Éléments partagés. $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.

settings-scan-title = Scannez avec l’appareil photo de votre téléphone
settings-scan-open-from-home = Ou ouvrez SnapToCursor depuis l’écran d’accueil de votre téléphone.
settings-scan-add-to-home = Ajoutez ensuite la page à votre écran d’accueil pour l’ouvrir d’un seul geste.
settings-pair-request-label = Jumeler un téléphone ?
# Keep <b> and </b>: the question shows in bold. $device is the phone's kind, like "Android phone".
settings-pair-request = <b>Jumeler un téléphone ?</b> { $device } demande à envoyer des captures à ce { $computer ->
        [mac] Mac
       *[pc] PC
    }. N’autorisez que si votre téléphone affiche ce code :
settings-pairing-code = Code de jumelage
settings-pairing-qr = Code QR de jumelage
settings-allow = Autoriser
settings-deny = Refuser
settings-agent-waiting-label = Un agent attend
# $kind is what the agent asked for.
settings-agent-wants = Un agent demande { $kind ->
        [photo] une photo
        [video] une vidéo
       *[file] un fichier
    }
settings-not-checked = Pas encore vérifié
settings-checked-just-now = Vérifié à l’instant
settings-checked-minutes-ago = { $count ->
        [one] Vérifié il y a { $count } minute
       *[other] Vérifié il y a { $count } minutes
    }
settings-checked-hours-ago = { $count ->
        [one] Vérifié il y a { $count } heure
       *[other] Vérifié il y a { $count } heures
    }
settings-checked-days-ago = { $count ->
        [one] Vérifié il y a { $count } jour
       *[other] Vérifié il y a { $count } jours
    }

## Fenêtre Connecter un téléphone (and the Phone section of Settings)

# $error is the system's own error text, in English.
settings-error-read-status = Impossible de lire l’état : { $error }
settings-loading = Chargement…
settings-copied = Copié
settings-copy-link = Copier le lien
settings-no-network = Aucune adresse réseau trouvée. Connectez ce { $computer ->
        [mac] Mac
       *[pc] PC
    } au Wi-Fi.
settings-phone-connected = Téléphone connecté
settings-no-phone-connected = Aucun téléphone connecté
settings-phone-off = Envoyez des photos et des vidéos de votre téléphone à ce { $computer ->
        [mac] Mac
       *[pc] PC
    }.
settings-connect-phone = Connecter un téléphone…
settings-phone-firewall = Windows vous demandera d’autoriser SnapToCursor à utiliser votre réseau. Laissez Réseaux privés coché et cliquez sur Autoriser l’accès.
settings-try-again = Réessayer
settings-pasting-allowed = Collage autorisé
settings-allow-pasting = Autoriser le collage
settings-allow-pasting-detail = Activez SnapToCursor dans Accessibilité pour que les photos soient collées là où se trouve votre curseur.
# A button that opens System Settings.
settings-allow-ellipsis = Autoriser…

## Fenêtre Réglages

settings-group-update = Mise à jour
settings-group-phone = Téléphone
settings-tab-capture = Capture
settings-sections = Sections des réglages
settings-group-saving = Fichiers
settings-group-screenshots = Captures d’écran
settings-group-recordings = Enregistrements d’écran
settings-group-agents = Agents
settings-group-permissions = Autorisations
settings-group-general = Général
settings-open-settings = Ouvrir les réglages
settings-ask-again = Redemander
settings-warn-network-public = Ce Wi-Fi est défini sur Public, donc le Pare-feu Windows bloque les téléphones. Définissez-le sur Privé.
settings-warn-keyboard-off = L’accès au clavier est désactivé : SnapToCursor ne peut pas coller dans vos apps.
settings-warn-accessibility-off = L’autorisation Accessibilité est désactivée : SnapToCursor ne peut pas coller dans vos apps.
settings-warn-screen-recording-off = L’autorisation Enregistrement de l’écran est désactivée : SnapToCursor ne peut pas faire de captures d’écran.
settings-warn-notifications-off = Les notifications sont désactivées : vous ne serez pas averti quand un agent demande une capture.
settings-tray-missing = Votre bureau ne peut pas afficher l’icône de SnapToCursor dans la barre supérieure. Sous GNOME, activez l’extension AppIndicator. Tout ce qui se trouve dans le menu est aussi ici.

# $version is a version number, like 0.5.0.
settings-version = Version { $version }
settings-checking = Vérification…
settings-check-failed = Impossible de joindre GitHub. Réessayez.
# $checked is one of the settings-checked-* or settings-not-checked messages.
settings-update-schedule = { $checked } · vérification toutes les 6 heures
settings-check-now = Vérifier maintenant
settings-downloading-update = Téléchargement de la mise à jour…
settings-update-available = SnapToCursor { $version } est disponible
settings-update-opens-download-page = Ouvre la page de téléchargement.
settings-update-restarts = L’installation redémarre SnapToCursor.
settings-update-get = Obtenir { $version }
settings-update-to = Mettre à jour vers { $version }
settings-update-restart = Redémarrer pour mettre à jour
settings-update-auto = Installer les mises à jour automatiquement
settings-update-auto-help = Les mises à jour se téléchargent en arrière-plan et s’installent quand vous vous éloignez de l’ordinateur, après l’ouverture de session ou à sa sortie de veille.
settings-footer-version = SnapToCursor { $version }

settings-hide = Masquer
settings-show = Afficher
settings-name-on-phone = Nom sur le téléphone
settings-name-on-phone-detail = Distingue ce { $computer ->
        [mac] Mac
       *[pc] PC
    } sur votre écran d’accueil. Les noms courts s’affichent mieux ; ajoutez à nouveau l’icône pour la renommer.
settings-paste-at-cursor = Coller au curseur
settings-paste-at-cursor-detail = Colle aussi ce que vous envoyez depuis le téléphone là où se trouve votre curseur.
settings-paste-at-cursor-detail-windows = Colle aussi ce que vous envoyez depuis le téléphone là où se trouve votre curseur. Les apps exécutées en tant qu’administrateur ne l’acceptent pas : appuyez vous-même sur Ctrl+V.

settings-capture-card = Afficher une carte après chaque capture
settings-capture-card-detail = Au lieu d’une notification. Cliquez dessus pour trouver le fichier.

settings-save-folder = Dossier d’enregistrement
settings-save-folder-detail = Captures d’écran, enregistrements et ce que vous envoyez depuis le téléphone. Chaque élément est aussi copié, prêt à coller.
# The default save folder's name, when no folder is chosen.
settings-downloads = Téléchargements
settings-show-in-finder = Afficher dans le Finder
settings-show-in-explorer = Afficher dans l’Explorateur de fichiers
settings-show-in-file-manager = Afficher dans votre gestionnaire de fichiers
settings-change-folder = Modifier…
settings-cleanup = Supprimer les anciennes captures
settings-cleanup-detail = Seulement celles enregistrées par SnapToCursor ; rien d’autre dans le dossier n’est modifié.
# <field></field> is where the number box goes. $count is the number in it.
settings-cleanup-after = { $count ->
        [one] après <field></field> jour
       *[other] après <field></field> jours
    }
settings-cleanup-days-label = Jours de conservation des captures

settings-shortcut = Raccourci
settings-screenshots-need-macos-14 = Les captures d’écran nécessitent macOS 14 Sonoma ou ultérieur.
settings-screenshots-need-desktop = Les captures d’écran nécessitent une session de bureau.
settings-format = Format
settings-start-recording = Démarrer l’enregistrement
# "T" is the key that switches the choice in the area picker; keep it as T.
settings-start-recording-detail = T dans le sélecteur change le mode
settings-start-now = Immédiatement
settings-start-countdown-seconds = Après un compte à rebours de { $seconds } s
settings-start-key = Sur une touche
settings-computer-audio = Audio de l’ordinateur
settings-computer-audio-detail = Le son des apps, pas le micro
settings-microphone = Micro
settings-microphone-denied = L’accès au micro est désactivé ; les enregistrements n’ont pas de voix.
settings-off = Désactivé
settings-default-microphone = Micro par défaut
settings-show-clicks = Afficher les clics
settings-show-clicks-detail = Dessine un cercle dans la vidéo là où vous cliquez. Les agents reçoivent toujours les clics sous forme de texte.
settings-recordings-need-windows = Les enregistrements d’écran nécessitent Windows 10 version 2004 ou ultérieure.
settings-recordings-need-macos-15 = Les enregistrements d’écran nécessitent macOS 15 Sequoia ou ultérieur.
# Package names in parentheses stay as they are.
settings-recordings-need-linux = Les enregistrements d’écran nécessitent le portail ScreenCast et les plugins PipeWire et VP8 de GStreamer (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).

# Claude Code is a product name: don't translate it.
settings-claude-code = Claude Code
settings-claude-code-detail = Ajoute SnapToCursor avec une seule commande dans Terminal
settings-copy-command = Copier la commande
# Cursor is a product name: don't translate it.
settings-other-apps = Cursor et autres apps
settings-show-config = Afficher la config ›
settings-hide-config = Masquer la config
settings-http-config = Config HTTP
settings-copy-http-config = Copier la config HTTP
settings-stdio-config = Config stdio
settings-copy-stdio-config = Copier la config stdio
settings-stdio-detail = Les outils qui se contentent de lancer une commande utilisent la forme stdio ; ils démarrent SnapToCursor s’il n’est pas ouvert.

settings-keyboard-access = Accès au clavier
settings-keyboard-refused = Votre bureau ne l’a pas autorisé. Redemandez, ou appuyez vous-même sur Ctrl+V après chaque capture.
settings-allowed = Autorisé
settings-not-allowed = Non autorisé
settings-not-asked = Pas encore demandé
settings-accessibility = Accessibilité
settings-accessibility-after-update = Après une mise à jour de SnapToCursor, vous devrez peut-être l’autoriser à nouveau.
settings-notifications = Notifications
settings-screen-recording = Enregistrement de l’écran
# "Mic" is the microphone button in the recording controls.
settings-microphone-not-asked = Demandé la première fois que vous activez Micro

settings-appearance = Apparence
settings-appearance-detail = Réglages et éditeurs ; les barres d’outils restent noires
settings-appearance-system = Système
settings-appearance-light = Clair
settings-appearance-dark = Sombre
settings-open-at-login = Ouvrir à la connexion
settings-unpair-confirm = Annuler le jumelage de tous les téléphones ? Un nouveau code est créé ; tous les téléphones jumelés cessent de fonctionner.
settings-confirm = Confirmer
settings-cancel = Annuler
# $date is a short date like "12 Dec"; $when is "now" or "5 minutes ago".
settings-phones = Téléphones
settings-phones-paired = { $count ->
    [one] Un téléphone jumelé
   *[other] { $count } téléphones jumelés
}
settings-connect-another-phone = Jumeler un autre téléphone…
settings-permissions-all-allowed = Tout est autorisé
settings-show-all = Tout afficher ›
settings-show-less = Afficher moins
settings-phone-paired = Jumelé le { $date }
settings-phone-moved-over = transféré le { $date }
settings-phone-seen = vu { $when }
settings-phone-remove = Retirer
# Spoken name of a phone's Remove button; $label is the phone.
settings-phone-remove-label = Retirer { $label }
settings-remove-note = Retirer un téléphone crée un nouveau code QR. Vos autres téléphones continuent de fonctionner.
settings-unpair-all = Tout dé-jumeler…
settings-report-issue = Signaler un problème
settings-request-feature = Suggérer une fonctionnalité

## Éditeur et sélecteur de capture d’écran. Key names (⌘, ⇧, Esc, Enter, Space, Tab) stay as they are.

# $keys is the shortcut, like ⌘⇧1.
editor-shortcut-label = Raccourci { $keys }
editor-type-shortcut = Saisissez un raccourci…
editor-done = Terminé
editor-done-saves-to = La copie et l’enregistre dans { $folder }
# $status is an HTTP status number.
editor-load-failed = La capture d’écran ne s’est pas chargée ({ $status }).
# Keep <b> and </b> around the gestures: they show in bold.
editor-start-hint = <b>Glisser :</b> une flèche · <b>Double-clic :</b> du texte
editor-esc-again = Appuyez à nouveau sur <b>Esc</b> pour supprimer cette capture d’écran et vos annotations
editor-drag-to-bend = Faites glisser pour courber
editor-color-red = Rouge
editor-color-yellow = Jaune
editor-color-blue = Bleu
editor-color-green = Vert
editor-color-black = Noir
editor-color-white = Blanc
editor-size-small = Petit
editor-size-medium = Moyen
editor-size-large = Grand
# $size is a size's name; $keys is the modifier keys, like ⌘⇧. > and < are keys too.
editor-size-hint = { $size } ({ $keys }> plus grand, { $keys }< plus petit)
editor-hide-blur = Flou
editor-hide-blur-hint = Flou : faux texte flouté, créé à partir de rien de ce qui se trouve dessous, donc impossible à déflouter
editor-hide-erase = Effacer
editor-hide-erase-hint = Effacer : rempli avec la couleur environnante, comme s’il n’y avait rien
editor-hide-box = Cadre
editor-hide-box-hint = Cadre : un rectangle plein, masqué délibérément
editor-fill-none = Sans remplissage
editor-fill-none-hint = Sans remplissage : seulement le contour
editor-fill-tint = Teinte
editor-fill-tint-hint = Teinte : la couleur du rectangle, transparente, pour qu’on voie encore ce qu’il y a dessous
editor-fill-solid = Plein
editor-fill-solid-hint = Plein : la couleur du rectangle, opaque, pour qu’elle couvre ce qu’il y a dessous
editor-fill-spotlight = Projecteur
editor-fill-spotlight-hint = Projecteur : assombrit tout ce qui est en dehors du rectangle, pour faire ressortir l’intérieur
editor-step-numbers = Chiffres : 1, 2, 3
editor-step-letters = Lettres : A, B, C
editor-heads-end = Pointe à la fin
editor-heads-both = Pointes aux deux extrémités
editor-heads-none = Sans pointe (une ligne)
editor-flip = Inverser le sens
editor-mark = Annotation
# $count is how many marks are selected (always 2 or more).
editor-marks = { $count } annotations
editor-delete = Supprimer
editor-delete-all = Tout supprimer
editor-discard = Supprimer
editor-discard-ask = Supprimer ?
editor-undo = Annuler
editor-redo = Rétablir
editor-tool-arrow = Flèche
editor-tool-rectangle = Rectangle
editor-tool-text = Texte
editor-tool-step = Étape
editor-tool-step-hint = Étape : chaque clic ajoute le numéro suivant. Choisissez 1 ou A sur une étape sélectionnée
editor-tool-pencil = Crayon
editor-tool-marker = Surligneur
editor-tool-marker-hint = Surligneur : faites glisser pour surligner. Maintenez ⇧ pour une ligne droite
editor-tool-hide = Masquer
editor-tool-hide-hint = Masquer : le cache définitivement. Rien de ce qui est dessous n’est conservé, donc impossible à déflouter
editor-tool-crop = Recadrer
editor-tool-crop-hint = Recadrer : réduire la capture à l’essentiel. Rien n’est perdu avant de terminer, vous pouvez donc l’élargir à nouveau
editor-crop-reset = Réinitialiser
editor-crop-cancel = Annuler
editor-crop-apply = Recadrer
editor-crop-snap = Aimanter aux bords
editor-crop-snap-on-hint = Aimanter aux bords : activé. Maintenez { $keys } pour déplacer librement
editor-crop-snap-off-hint = Aimanter aux bords : désactivé
editor-crop-snap-free = { $key } libre
editor-crop-size = { $w } × { $h }

## Sélecteur de zone (captures d’écran et enregistrements)

# Next to the mouse. Keep <b> and </b> around the gestures. $target: "window" when over a window, else "screen".
# $then: "records" when the pick starts a recording, else "nothing".
picker-hint = <b>Clic :</b> { $target ->
        [window] cette fenêtre
       *[screen] plein écran
    } · <b>Glisser :</b> une zone{ $then ->
        [records] {" "}· puis l’enregistrement démarre
       *[nothing] {""}
    }
# Under the hint. $key is the skip-editor key as this OS writes it (⌘ on the Mac, Alt elsewhere). Keep <b> and </b> around it.
picker-skip-hint = <b>{ $key } :</b> passer l’éditeur
picker-window-only-hint = <b>{ $key }-clic :</b> cette fenêtre seule, sans ce qui la recouvre
picker-window-only-held = Cliquez pour n’enregistrer que cette fenêtre, sans ce qui la recouvre
# Shown instead while that key is down. $then: "records" when the pick starts a recording, else "nothing".
picker-skip-held = { $then ->
        [records] Relâchez pour enregistrer, sans éditeur ensuite
       *[nothing] Relâchez pour copier, sans éditeur
    }
picker-start-now = Immédiatement
# $seconds is a whole number.
picker-start-countdown = { $seconds } s
picker-start-key = Sur une touche
picker-start-now-hint = Enregistre dès la sélection (clic : compte à rebours d’abord)
picker-start-countdown-hint = Compte { $seconds } s avant l’enregistrement ; toute touche annule (la durée se règle dans Réglages ; clic : démarrer sur une touche)
picker-start-key-hint = Attend après la sélection : toute touche démarre, Esc annule (clic : enregistrer immédiatement)
# $start is one of the picker-start-* labels.
picker-start-label = Démarrage : { $start }
# A tooltip with its key. $text is the tooltip, $key the key, like M.
picker-with-key = { $text } ({ $key })
picker-mic = Micro
picker-mic-denied = Micro non autorisé : autorisez SnapToCursor dans Réglages Système, ou désactivez Micro
picker-mic-missing = Micro non connecté · l'enregistrement démarre sans
picker-mic-on = Micro activé (cliquez pour désactiver)
picker-mic-off = Micro désactivé (cliquez pour activer)
picker-computer-audio = Audio de l’ordinateur
picker-computer-audio-on = Audio de l’ordinateur activé : le son des apps, comme les autres dans un appel (cliquez pour désactiver)
picker-computer-audio-off = Audio de l’ordinateur désactivé : cliquez pour enregistrer le son des apps, comme les autres dans un appel
picker-show-clicks = Afficher les clics
picker-show-clicks-hint = Afficher les clics : dessine un cercle dans la vidéo là où vous cliquez. Les agents reçoivent toujours les clics sous forme de texte.
# $mode is Photo or Video as translated; $keys its shortcut. P and V are keys.
picker-mode-hint-keys = { $mode } ({ $keys } ; P ou V pour changer)
picker-mode-hint = { $mode } (P ou V pour changer)
picker-take = Prendre
picker-photo = Photo
picker-video = Vidéo
picker-full-screen = Plein écran
picker-full-screen-hint = Capturer tout l’écran (F)
picker-cancel = Annuler
picker-cancel-hint = Annuler (Esc)

## Enregistrement : la zone avant le début, la pastille pendant l’enregistrement, et l’éditeur vidéo

rec-area-hint = · glissez pour déplacer, un coin pour redimensionner
# A window with no title.
rec-window = Fenêtre
rec-whole-screen = Écran entier
rec-follows-window = · suit la fenêtre
rec-follows-window-area = · suit la fenêtre · glissez-la ou un coin pour une zone
rec-start-recording = Démarrer l’enregistrement
rec-any-key-starts = Toute touche démarre · Esc annule
rec-keys-elsewhere = Les touches vont à une autre app · cliquez ici
# Short for microphone, on a small button.
rec-mic = Micro
rec-record = Enregistrer
rec-record-hint = Enregistrer (Enter)
# $error is the system's own error text, in English.
rec-start-failed = Impossible de démarrer l’enregistrement : { $error }
# Keep <b> and </b>. $platform is "mac" (System Settings) or "pc" (Settings).
rec-mic-denied = <b>Le micro est désactivé pour SnapToCursor.</b> Activez-le dans { $platform ->
        [mac] Réglages Système
       *[pc] Paramètres
    } pour enregistrer votre voix. L’enregistrement fonctionne quand même sans.
rec-mic-missing = <b>Ton micro n'est pas connecté.</b> Connecte-le ou choisis-en un autre dans les Réglages. L'enregistrement fonctionne aussi sans.
rec-open-system-settings = Ouvrir Réglages Système
rec-not-now = Pas maintenant
# $time is the recording's length, like 0:42.
rec-ask-discard = Supprimer { $time } ?
rec-ask-restart = Recommencer { $time } ?
rec-ask-back = Jeter { $time } ?
rec-discard = Supprimer
rec-restart = Recommencer
rec-go-back = Revenir
rec-keep-recording = Continuer l’enregistrement
# Keep <key> and </key> around the key's name.
rec-esc-goes-back = <key>Esc</key> pour rechoisir la zone
rec-stop = Arrêter
rec-saving = Sauvegarde…
rec-low-disk = Peu d’espace
rec-low-disk-hint = Espace disque faible : s’arrête de lui-même sous 500 Mo
rec-mute = Couper le micro
rec-unmute = Réactiver le micro
rec-mute-computer-audio = Couper l’audio de l’ordinateur
rec-unmute-computer-audio = Réactiver l’audio de l’ordinateur
rec-sound = Son
# The pill's Mic button while the take has no mic; pressing it turns the mic on.
rec-mic-off = Micro désactivé · cliquez pour l’activer
rec-computer-audio-off = Audio de l’ordinateur désactivé · cliquez pour l’activer
# Shown for a few seconds when a recording starts with a source off.
rec-start-hint-mic = Micro désactivé · cliquez pour l’activer
rec-start-hint-computer-audio = Audio de l’ordinateur désactivé · cliquez pour l’activer
rec-start-hint-both = Micro et audio de l’ordinateur désactivés
rec-mic-failed = Impossible d’activer le micro
rec-computer-audio-failed = Impossible d’activer l’audio de l’ordinateur
# $platform is "mac" (System Settings) or "pc" (Windows Settings).
rec-mic-denied-tip = L’accès au micro est désactivé dans { $platform ->
        [mac] Réglages Système
       *[pc] Paramètres Windows
    }
rec-play = Lire
rec-pause = Pause
rec-resume = Reprendre
# $error is the system's own error text, in English.
rec-save-failed = Impossible de sauvegarder l’enregistrement : { $error }.
rec-esc-again = Appuyez à nouveau sur <b>Esc</b> pour supprimer cet enregistrement
rec-gif-limit = Les GIF sont limités à 30 s ; raccourcissez pour activer
rec-gif-unavailable = Les GIF ne se créent qu’à partir d’enregistrements d’écran
rec-gif-hint = GIF : lisible partout, sans son
# $format is MP4 or WebM.
rec-video-hint = { $format } : léger, avec le son
# The file size estimate. $kb (under 1000), $mb (under 1000) and $gb are numbers.
rec-estimate-kb = ≈ { $kb } Ko
rec-estimate-mb = ≈ { NUMBER($mb, minimumFractionDigits: 1, maximumFractionDigits: 1) } Mo
rec-estimate-mb-whole = ≈ { $mb } Mo
rec-estimate-gb = ≈ { NUMBER($gb, minimumFractionDigits: 1, maximumFractionDigits: 1) } Go
# The kept length: "15.5 s", "1 min 23.5 s", "1 h 23 min 1.3 s". $seconds has one decimal and
# is under 60; $minutes is under 60.
rec-kept-seconds = { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } s
rec-kept-minutes = { $minutes } min { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } s
rec-kept-hours = { $hours } h { $minutes } min { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } s
# $total is the whole recording's length, like 0:21.4.
rec-of-total = sur { $total }
rec-trim-start = Raccourcir le début
rec-trim-end = Raccourcir la fin
# I, S, O and E are keys.
rec-trim-start-hint = Glissez pour raccourcir le début (I ou S : à la tête de lecture)
rec-trim-end-hint = Glissez pour raccourcir la fin (O ou E : à la tête de lecture)
rec-trim-hint = Glissez les extrémités ou sélectionnez une plage pour raccourcir
# Short forms of Small, Medium and Large, on small buttons: one or two letters.
editor-size-s = P
editor-size-m = M
editor-size-l = G
# A sample letter drawn at each text size: one capital letter of your script.
editor-size-sample = A

## The card in the corner after a capture

card-close = Fermer
