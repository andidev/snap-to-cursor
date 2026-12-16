# SnapToCursor: desktop text. English is the source; see docs/translating.md.

# Settings > Language: the chosen language isn't one SnapToCursor offers.
error-unknown-language = SnapToCursor ne propose pas la langue « { $language } ».

## Fenêtres

window-settings = Réglages de SnapToCursor
window-connect-phone = Connecter un téléphone
window-screenshot-editor = SnapToCursor – Capture d’écran
window-photo-from-phone = Photo de { $device }
window-recording-editor = SnapToCursor – Enregistrement

## Menu de la barre des tâches

tray-phone-connected = Téléphone connecté
tray-no-phone = Aucun téléphone connecté
tray-connect-phone = Connecter un téléphone…
tray-settings = Réglages…
tray-check-updates = Rechercher des mises à jour…
tray-checking-updates = Recherche de mises à jour…
tray-open-save-folder = Ouvrir le dossier d’enregistrement
tray-send-test-request = Envoyer une demande de test
# The request the phone shows after "Send test request".
tray-test-request-text = Test : prenez une photo quelconque
tray-report-issue = Signaler un problème…
tray-request-feature = Suggérer une fonctionnalité…
tray-quit = Quitter
tray-take-screenshot = Prendre une capture d’écran
tray-show-screenshot-editor = Afficher l’éditeur de capture d’écran
# A disabled line when the phone port is taken. $port is a number; settings.json is a file name.
tray-port-in-use = Le port { $port } est utilisé — modifiez-le dans settings.json
tray-agent-port-in-use = Le port agent { $port } est utilisé — modifiez-le dans settings.json

## Mises à jour

# Menu item. $version is like 0.6.0.
update-menu-install = Mettre à jour vers { $version }… (redémarre SnapToCursor)
update-menu-get = Obtenir { $version }… (ouvre la page de téléchargement)
update-menu-downloading = Téléchargement de la mise à jour…
update-menu-restart = Redémarrer pour passer à { $version }
update-available-title = SnapToCursor { $version } est disponible
# Notification text. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-announce-install = Choisissez « Mettre à jour vers { $version }… » dans { $menu ->
        [linux] le menu de SnapToCursor
       *[menubar] le menu de la barre des menus
    } pour l’installer.
update-announce-get = Choisissez « Obtenir { $version }… » dans { $menu ->
        [linux] le menu de SnapToCursor
       *[menubar] le menu de la barre des menus
    } pour la télécharger.
# Notification on the first launch after an update. $version is like 0.7.0.
update-updated-title = Mis à jour vers { $version }
# Notification text on macOS; clicking it opens the release notes.
update-updated-text-mac = Découvrez les nouveautés
# Notification text on Windows and Linux. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-updated-text-menu = Découvrez les nouveautés dans { $menu ->
        [linux] le menu de SnapToCursor
       *[menubar] le menu de la barre des menus
    }.
# Menu item (Windows and Linux) after an update; opens the release notes.
update-whats-new = Nouveautés de { $version }
update-failed-title = SnapToCursor n’a pas pu se mettre à jour
update-gone = La mise à jour n’est plus disponible.
update-installed-title = SnapToCursor { $version } est installé
update-installed-text = Elle prendra effet à la prochaine ouverture de SnapToCursor.
update-check-timed-out = La recherche de mises à jour a expiré.
update-download-timed-out = Le téléchargement a expiré.
update-not-checked = Aucune mise à jour n’a été recherchée.
update-confirm-title = Mettre à jour SnapToCursor
update-confirm-text = Un agent attend une capture. Mettre à jour et redémarrer quand même ?
update-and-restart = Mettre à jour et redémarrer
# Dialog shown after "Check for Updates…". $current is the installed version.
update-found-install = Vous avez la version { $current }. La mise à jour redémarre SnapToCursor.
update-found-get = Vous avez la version { $current }. Ceci ouvre la page de téléchargement.
update-get-version = Obtenir { $version }
update-up-to-date-title = Vous êtes à jour
update-up-to-date-text = SnapToCursor { $current } est la dernière version.
update-check-failed-title = Impossible de rechercher des mises à jour
update-checks-off-dev = La recherche de mises à jour est désactivée dans les versions de développement.

## Boutons des dialogues

dialog-cancel = Annuler
dialog-later = Plus tard

## Menu de la barre des tâches : enregistrement

rec-menu-record-screen = Enregistrer l’écran
rec-menu-edit-last = Modifier la dernière capture
# After Record Screen, below macOS 15.
rec-menu-needs-macos-15 = Nécessite macOS 15
# Disabled header while recording. $elapsed is like 1:05.
rec-menu-recording = Enregistrement · { $elapsed }
rec-menu-stop = Arrêter l’enregistrement
rec-menu-pause = Pause
rec-menu-resume = Reprendre
rec-menu-mute = Couper le micro
rec-menu-unmute = Réactiver le micro
rec-menu-mic-on = Activer le micro
rec-menu-restart = Recommencer
rec-menu-discard = Supprimer
rec-menu-back = Revenir à la zone
# $format is GIF, MP4 or WEBM; $percent is a whole number.
rec-menu-making = Création du { $format } · { $percent } %
rec-menu-cancel-export = Annuler l’exportation
rec-menu-save-failed = Impossible de sauvegarder l’enregistrement
rec-menu-try-again = Réessayer
rec-menu-open-in-editor = Ouvrir dans l’éditeur

## Réglages : erreurs et problèmes. $error is the system's own error text (English).

error-shortcut-in-use = Ce raccourci est utilisé par une autre app.
# $platform is "mac" or "other" (Windows, Linux).
error-shortcut-invalid = Ce raccourci ne peut pas être utilisé. { $platform ->
        [mac] Maintenez ⌘, ⌃ ou ⌥ et appuyez sur une touche.
       *[other] Maintenez Ctrl ou Alt et appuyez sur une touche.
    }
# In the menu and Settings when another app held the shortcut at launch. $shortcut is like ⌘⇧2.
problem-shortcut-in-use = Le raccourci de capture d’écran { $shortcut } est utilisé par une autre app
error-screenshots-need-macos-14 = Les captures d’écran nécessitent macOS 14 Sonoma ou ultérieur.
error-screenshots-unavailable = Les captures d’écran ne sont pas disponibles ici.
error-save-shortcut = Impossible d’enregistrer le raccourci : { $error }
error-pair-request-closed = Cette demande de jumelage n’est plus ouverte. Relancez-la depuis le téléphone.
error-save-name = Impossible d’enregistrer le nom : { $error }
error-read-status = Impossible de lire l’état : { $error }
error-new-pairing-code = Impossible de créer un nouveau code de jumelage : { $error }
error-remove-phone = Impossible de retirer le téléphone : { $error }
error-save-appearance = Impossible d’enregistrer l’apparence : { $error }
error-launch-at-login = Impossible de modifier l’ouverture à la connexion : { $error }
error-save-cleanup = Impossible d’enregistrer le réglage de nettoyage : { $error }
error-save-delivery-mode = Impossible d’enregistrer le mode de livraison : { $error }
error-save-folder = Impossible d’enregistrer le dossier : { $error }
error-use-folder = Impossible d’utiliser ce dossier : { $error }
error-choose-folder = Impossible de choisir un dossier : { $error }
# Settings > phone name. $max is a number.
error-name-too-long = Le nom doit faire { $max } caractères au maximum

## Demandes de jumelage : ce qui demande à être jumelé (a browser name may follow)

pair-device-android = Téléphone Android
pair-device-phone = Téléphone
pair-device-home-screen = Écran d’accueil

## Captures d’écran. $error is the system's own error text (English).

shot-permission-title = Autorisation d’enregistrement de l’écran requise
shot-permission-text = SnapToCursor a besoin de l’autorisation Enregistrement de l’écran pour faire des captures d’écran.
shot-denied-title = Les captures d’écran sont désactivées
shot-denied-text = Les captures d’écran ont été refusées pour SnapToCursor. Refaites une capture d’écran et choisissez Autoriser.
shot-open-failed-title = Impossible d’ouvrir l’image
shot-nothing-to-edit-title = Aucune capture d’écran à modifier
shot-nothing-to-edit-text = Faites d’abord une capture d’écran.
shot-markup-missing = La capture d’écran annotée n’est pas arrivée.
shot-editor-did-not-open = l’éditeur ne s’est pas ouvert : { $error }
shot-failed-title = Impossible de faire la capture d’écran
shot-not-editing = Aucune capture d’écran n’est en cours de modification.
shot-markup-not-png = La capture d’écran annotée n’est pas un PNG.
shot-save-failed-because = Impossible d’enregistrer la capture d’écran : { $error }.
shot-save-failed = Impossible d’enregistrer la capture d’écran.
shot-copy-and-save-failed = Impossible de copier la capture d’écran ({ $copy_error }) ou de l’enregistrer : { $save_error }
shot-copied-not-saved = Capture d’écran copiée, non enregistrée
shot-saved-not-copied = Capture d’écran enregistrée, non copiée
shot-copy-failed-because = Impossible de la copier : { $error }
shot-copied-and-saved = Capture d’écran copiée et enregistrée
shot-image-saved = Image enregistrée
# $file is a file name, $folder a folder name.
shot-file-in-folder = { $file } se trouve dans { $folder }.
shot-saved-elsewhere = Impossible d’enregistrer à côté de { $name } ; enregistrée dans { $folder } à la place.
shot-copy-image-failed = Impossible de copier l’image : { $error }
error-something-went-wrong = Une erreur s’est produite.

## Enregistrement d’écran. $error and $reason are the system's own error text (English).

rec-save-failed-title = Impossible de sauvegarder l’enregistrement
rec-save-failed-because = Impossible de sauvegarder l’enregistrement : { $reason }.
rec-unsupported-macos = Les enregistrements d’écran nécessitent macOS 15 Sequoia ou ultérieur.
rec-unsupported-windows = Les enregistrements d’écran nécessitent Windows 10 version 2004 ou ultérieure.
rec-unsupported-linux = Les enregistrements d’écran nécessitent le portail ScreenCast et les plugins PipeWire et VP8 de GStreamer (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).
rec-copied-and-saved = Enregistrement copié et sauvegardé
# $folder is a folder name, $file a file name.
rec-copied-and-saved-text = Prêt à coller, et sauvegardé dans { $folder } : { $file }
rec-copied-not-saved = Enregistrement copié, non sauvegardé
rec-save-it-failed = Impossible de le sauvegarder : { $error }
rec-saved-not-copied = Enregistrement sauvegardé, non copié
rec-saved-not-copied-text = Sauvegardé dans { $folder }. Impossible de le copier : { $error }
rec-reopen-failed-title = Impossible d’ouvrir l’enregistrement
rec-cannot-record-title = Impossible d’enregistrer l’écran
rec-gif-only-screen = Les GIF ne se créent qu’à partir d’enregistrements d’écran
rec-gif-too-long = Les GIF sont limités à 30 s ; raccourcissez pour activer
error-save-microphone = Impossible d’enregistrer le micro : { $error }
error-recording-open = Un enregistrement est déjà ouvert
error-recording-still-saving = Cet enregistrement est encore en cours de sauvegarde
error-recording-unavailable = L’enregistrement d’écran n’est pas disponible
error-save-setting = Impossible d’enregistrer le réglage : { $error }
# Dialogs from the tray menu while recording. $time is like 0:42.
rec-menu-ask-discard = Supprimer { $time } ?
rec-menu-ask-restart = Recommencer { $time } ?
rec-menu-ask-back = Jeter { $time } et revenir à la zone ?
rec-ask-go-back = Revenir

## Notifications

# When an agent asks for a capture and no phone is connected. The agent's prompt shows under it.
notify-agent-asks-photo = Un agent demande une photo
notify-agent-asks-video = Un agent demande une vidéo
notify-agent-asks-file = Un agent demande un fichier
notify-agent-asks-screenshot = Un agent demande une capture d’écran
notify-agent-asks-recording = Un agent demande un enregistrement d’écran
notify-phone-paired-title = Nouveau téléphone jumelé
notify-phone-paired-body = { $label } peut maintenant envoyer vers ce { $computer ->
        [mac] Mac
       *[pc] PC
    }. Ce n’est pas vous ? Supprimez-le dans les Réglages.

## The card in the corner after a capture

# $fileManager is Finder, File Explorer or Files: product names, not translated.
card-show-in-folder = Cliquez pour l’afficher dans { $fileManager }
# A saved file's folder and name, like "Pictures · Screenshot 2026-12-11.png".
card-place = { $folder } · { $file }
card-shot-copied = Capture d’écran copiée
card-device-fallback = téléphone
card-photo-copied = Photo de { $device } copiée
card-video-copied = Vidéo de { $device } copiée
card-photo-copied-not-saved = Photo de { $device } copiée, non enregistrée
card-video-copied-not-saved = Vidéo de { $device } copiée, non enregistrée
card-file-copied = Fichier de { $device } copié
card-photo-failed = Impossible de copier la photo de { $device }
card-video-failed = Impossible de copier la vidéo de { $device }
card-held = Pas collé pendant l’enregistrement. C’est dans le presse-papiers.
card-paste = Coller
card-edit = Modifier
card-capture-gone = Cette capture n’est plus disponible.
card-paste-not-trusted = SnapToCursor a besoin de l’autorisation Accessibilité pour coller.
card-paste-no-target = Aucune app où coller. C’est dans le presse-papiers.
card-paste-locked = L’écran est verrouillé. C’est dans le presse-papiers.
card-paste-elevated = L’app au premier plan s’exécute en tant qu’administrateur. C’est dans le presse-papiers.
card-paste-no-keyboard = L’accès au clavier pour coller n’est pas accordé.
card-paste-not-pasted = Pas collé. C’est dans le presse-papiers.
# A recording's export on its card. $format is GIF, MP4 or WEBM; $folder a folder name.
rec-card-making = Création du { $format }…
rec-card-then = Puis copié et enregistré dans { $folder }
rec-card-copied = { $format } copié
rec-card-save-as-mp4 = Enregistrer en MP4
