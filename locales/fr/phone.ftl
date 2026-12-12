# SnapToCursor: phone page text. English is the source; see docs/translating.md.
# $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.
# $keys is the paste shortcut on that computer, like ⌘V or Ctrl+V.

## Erreurs

phone-error-unreachable = Impossible de joindre votre { $computer ->
        [mac] Mac
       *[pc] PC
    }. Vérifiez qu’il est sur le même Wi-Fi et que SnapToCursor est ouvert.
phone-error-unpaired = Ce téléphone n’est pas jumelé. Scannez le code QR dans les réglages de SnapToCursor sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }.
phone-error-request-gone = Cette demande n’existe plus — l’agent a peut-être cessé d’attendre.
phone-error-already-answered = Cette demande a déjà reçu une réponse.
phone-error-too-big = Ce fichier est trop volumineux (limite : 1 Go).
phone-error-wrong-kind = Ce type de fichier ne convient pas à cette demande.
# $status is an HTTP status number.
phone-error-upload-failed = Échec de l’envoi (erreur { $status }). Réessayez.
phone-error-not-photo-or-video = Ce n’est ni une photo ni une vidéo.
phone-error-pair-too-old = Le SnapToCursor de votre { $computer ->
        [mac] Mac
       *[pc] PC
    } est trop ancien pour être jumelé de cette façon. Mettez-le à jour, ou scannez le code QR dans ses réglages.
phone-error-pair-busy = Un autre téléphone demande à être associé en ce moment, ou celui-ci vient d’être refusé. Réessayez dans quelques minutes, ou scannez le code QR dans les Réglages de SnapToCursor.
phone-error-pair-failed = Votre { $computer ->
        [mac] Mac
       *[pc] PC
    } n’a pas pu accepter la demande (erreur { $status }). Réessayez.

## Ce qu’il est advenu d’une capture sur l’ordinateur. $app is an app's name, $folder a folder's.

phone-delivery-pasted-into = Collé dans { $app }
phone-delivery-pasted = Collé dans l’app au premier plan
phone-delivery-saved-and-copied = Enregistré dans { $folder } et copié
phone-delivery-copied = Copié sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }
phone-delivery-copied-not-trusted = Copié sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }. Appuyez sur { $keys } pour le coller, ou autorisez Accessibilité sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }, cliquez à l’endroit voulu, puis touchez à nouveau Coller.
phone-delivery-copied-locked = Copié sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }. Déverrouillez-le et appuyez sur { $keys } pour coller.
phone-delivery-copied-elevated-app = Copié sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }. { $app } s’exécute en tant qu’administrateur : appuyez vous-même sur { $keys } dans cette app.
phone-delivery-copied-elevated = Copié sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }. L’app au premier plan s’exécute en tant qu’administrateur : appuyez vous-même sur { $keys } dans cette app.
phone-delivery-copied-no-keyboard = Copié sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }. Autorisez l’accès au clavier dans les réglages de SnapToCursor pour qu’il colle à votre place.
phone-delivery-copied-press-keys = Copié sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }. Appuyez sur { $keys } pour coller.
phone-delivery-saved-to = Enregistré dans { $folder }
phone-delivery-saved-to-your-folder = Enregistré dans votre dossier
phone-delivery-failed = Votre { $computer ->
        [mac] Mac
       *[pc] PC
    } n’a pas pu le livrer.

## Écran principal

phone-preview-alt = Aperçu de votre capture
phone-other-tab = SnapToCursor est ouvert dans un autre onglet. Vous pouvez fermer celui-ci.
phone-use-this-tab = Utiliser cet onglet
# $percent is a whole number.
phone-sending = Envoi… { $percent } %
# While sending waits for the computer to answer again. $pct is a whole number.
phone-sending-waiting = En attente du réseau…
phone-sending-waiting-detail = { $pct } % est déjà sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }. L’envoi reprendra tout seul.
# When the computer couldn't be reached for 10 minutes and the upload was dropped.
phone-sending-expired = Impossible de terminer l’envoi
phone-sending-expired-detail = Votre { $computer ->
        [mac] Mac
       *[pc] PC
    } est resté injoignable pendant plus de 10 minutes.
phone-send-again = Renvoyer
phone-paste-again = Coller à nouveau
phone-ok = OK
# Above a request when several wait. $count is how many.
phone-request-position = 1 sur { $count }
phone-idle-hint = Envoyez une photo, une vidéo ou un fichier à votre { $computer ->
        [mac] Mac
       *[pc] PC
    }. Quand un agent en demande un, la demande s’affiche ici.
phone-shutter-answer = Répondre
phone-shutter-retake = Reprendre
phone-shutter-photo = Photo
phone-shutter-video = Vidéo
phone-shutter-file = Fichier
# Screen reader label for the computer's name in the header. $name is the computer's name.
phone-computer-name-label = { $computer ->
        [mac] Mac
       *[pc] PC
    } : { $name }
phone-try-again = Réessayer
# The default save folder's name, when no custom folder is set.
phone-downloads = Téléchargements
phone-sends-to-agent = Envoie à l’agent
phone-paste-at-cursor = Coller au curseur
phone-paste-on-hint = Collé là où se trouve le curseur de votre { $computer ->
        [mac] Mac
       *[pc] PC
    }, et enregistré dans { $folder }
phone-paste-off-hint = Enregistré dans { $folder } sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    } et copié, prêt à coller
phone-connected = Connecté
phone-reconnecting = Reconnexion…
phone-not-paired = Non jumelé
phone-take-photo = Prendre une photo
phone-record-video = Filmer une vidéo
phone-choose-file = Choisir un fichier
phone-cancel = Annuler

## Jumelage

phone-something-went-wrong = Une erreur s’est produite. Réessayez.
# Keep <b> and </b> around the button's name: it shows in bold. "Allow" is the button on the computer.
phone-pair-confirm = Sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }, cliquez sur <b>Autoriser</b> si SnapToCursor affiche ce code :
phone-pairing-code = Code de jumelage
phone-paired = Jumelé
phone-unpaired-anymore = Ce téléphone n’est plus jumelé.
phone-unpaired-yet = Ce téléphone n’est pas encore jumelé.
phone-pair-denied = Votre { $computer ->
        [mac] Mac
       *[pc] PC
    } n’a pas autorisé ce téléphone.
phone-pair-expired = Personne n’a répondu à temps sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }.
phone-ask-again = Redemander
phone-ask-to-pair = Demander le jumelage à votre { $computer ->
        [mac] Mac
       *[pc] PC
    }
phone-or-scan = Ou scannez le code QR dans les réglages de SnapToCursor sur votre { $computer ->
        [mac] Mac
       *[pc] PC
    }.

## Une demande d’un agent

phone-asks-photo = Un agent demande une photo
phone-asks-video = Un agent demande une vidéo
# $seconds is a whole number.
phone-asks-video-seconds = Un agent demande une vidéo d’environ { $seconds } s
phone-sent-to-agent = Envoyé à l’agent
phone-declined = Refusée
phone-dismiss = Ignorer
phone-reason = Motif (facultatif)
phone-decline = Refuser
phone-keep = Garder

## The "Add to Home Screen" tip. Text in <key>, <share> and <add> is a button's name as the
## phone's browser shows it (Safari on iPhone, Chrome on Android): use the browser's own wording.

phone-install-title = Ajouter à l’écran d’accueil
phone-install-how = Comment
phone-install-how-label = Comment ajouter à l’écran d’accueil
phone-install-hide = Masquer cette astuce
phone-done = OK
phone-install-ios-1 = Touchez <share>Partager</share> dans Safari. Si vous ne le voyez pas, il se trouve sous <key>···</key>
phone-install-ios-2 = Touchez <add>Sur l’écran d’accueil</add>
phone-install-ios-3 = Touchez <key>Ajouter</key>, puis ouvrez SnapToCursor depuis sa nouvelle icône
phone-install-ios-note = Elle s’ouvre en plein écran et reste jumelée.
phone-install-android-1 = Ouvrez le menu du navigateur <key>⋮</key>
phone-install-android-2 = Touchez <add>Installer et créer un raccourci</add>
phone-install-android-3 = Touchez <key>Créer un raccourci</key>, puis <key>Ajouter</key>
phone-install-android-4 = Si votre téléphone le demande, touchez <key>Ajouter à l’écran d’accueil</key>
phone-install-android-note = Son icône ouvre SnapToCursor dans Chrome, toujours jumelé.
