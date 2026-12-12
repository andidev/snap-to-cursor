# SnapToCursor: phone page text. English is the source; see docs/translating.md.
# $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.
# $keys is the paste shortcut on that computer, like ⌘V or Ctrl+V.

## Errores

phone-error-unreachable = No se puede conectar con tu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Comprueba que esté en la misma red Wi-Fi y que SnapToCursor se esté ejecutando.
phone-error-unpaired = Este teléfono no está vinculado. Escanea el código QR en la configuración de SnapToCursor en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }.
phone-error-request-gone = Esta solicitud ya no existe: puede que el agente haya dejado de esperar.
phone-error-already-answered = Esta solicitud ya se respondió.
phone-error-too-big = Ese archivo es demasiado grande (límite: 1 GB).
phone-error-wrong-kind = Ese tipo de archivo no sirve para esta solicitud.
# $status is an HTTP status number.
phone-error-upload-failed = Falló la subida (error { $status }). Inténtalo de nuevo.
phone-error-not-photo-or-video = Eso no es una foto ni un video.
phone-error-pair-too-old = El SnapToCursor de tu { $computer ->
        [mac] Mac
       *[pc] PC
    } es demasiado antiguo para vincular de esta forma. Actualízalo o escanea el código QR en su Configuración.
phone-error-pair-busy = Otro teléfono está pidiendo vincularse ahora mismo, o este acaba de ser rechazado. Inténtalo de nuevo en un par de minutos o escanea el código QR en los Ajustes de SnapToCursor.
phone-error-pair-failed = Tu { $computer ->
        [mac] Mac
       *[pc] PC
    } no pudo aceptar la solicitud (error { $status }). Inténtalo de nuevo.

## Qué pasó con una captura en la computadora. $app is an app's name, $folder a folder's.

phone-delivery-pasted-into = Pegado en { $app }
phone-delivery-pasted = Pegado en la app en primer plano
phone-delivery-saved-and-copied = Guardado en { $folder } y copiado
phone-delivery-copied = Copiado en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }
phone-delivery-copied-not-trusted = Copiado en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Pulsa { $keys } para pegarlo, o permite Accesibilidad en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }, haz clic donde va y toca Pegar de nuevo.
phone-delivery-copied-locked = Copiado en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Desbloquéala y pulsa { $keys } para pegar.
phone-delivery-copied-elevated-app = Copiado en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }. { $app } se ejecuta como administrador, así que pulsa { $keys } tú mismo allí.
phone-delivery-copied-elevated = Copiado en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }. La app en primer plano se ejecuta como administrador, así que pulsa { $keys } tú mismo allí.
phone-delivery-copied-no-keyboard = Copiado en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Permite el acceso al teclado en la Configuración de SnapToCursor para que pegue por ti.
phone-delivery-copied-press-keys = Copiado en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Pulsa { $keys } para pegar.
phone-delivery-saved-to = Guardado en { $folder }
phone-delivery-saved-to-your-folder = Guardado en tu carpeta
phone-delivery-failed = Tu { $computer ->
        [mac] Mac
       *[pc] PC
    } no pudo entregarlo.

## Pantalla principal

phone-preview-alt = Vista previa de tu captura
phone-other-tab = SnapToCursor está abierto en otra pestaña. Puedes cerrar esta.
phone-use-this-tab = Usar esta pestaña
# $percent is a whole number.
phone-sending = Enviando… { $percent }%
# While sending waits for the computer to answer again. $pct is a whole number.
phone-sending-waiting = Esperando la red…
phone-sending-waiting-detail = El { $pct }% ya está en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }. El envío seguirá por sí solo.
# When the computer couldn't be reached for 10 minutes and the upload was dropped.
phone-sending-expired = No se pudo terminar el envío
phone-sending-expired-detail = No se pudo conectar con tu { $computer ->
        [mac] Mac
       *[pc] PC
    } durante más de 10 minutos.
phone-send-again = Enviar de nuevo
phone-paste-again = Pegar de nuevo
phone-ok = OK
# Above a request when several wait. $count is how many.
phone-request-position = 1 de { $count }
phone-idle-hint = Envía una foto, un video o un archivo a tu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Cuando un agente pida uno, aparecerá aquí.
phone-shutter-answer = Responder
phone-shutter-retake = Repetir
phone-shutter-photo = Foto
phone-shutter-video = Video
phone-shutter-file = Archivo
# Screen reader label for the computer's name in the header. $name is the computer's name.
phone-computer-name-label = { $computer ->
        [mac] Mac
       *[pc] PC
    }: { $name }
phone-try-again = Intentar de nuevo
# The default save folder's name, when no custom folder is set.
phone-downloads = Descargas
phone-sends-to-agent = Se envía al agente
phone-paste-at-cursor = Pegar en el cursor
phone-paste-on-hint = Se pega donde está el cursor de tu { $computer ->
        [mac] Mac
       *[pc] PC
    } y se guarda en { $folder }
phone-paste-off-hint = Se guarda en { $folder } en tu { $computer ->
        [mac] Mac
       *[pc] PC
    } y se copia, listo para pegar
phone-connected = Conectado
phone-reconnecting = Reconectando…
phone-not-paired = No vinculado
phone-take-photo = Tomar foto
phone-record-video = Grabar video
phone-choose-file = Elegir archivo
phone-cancel = Cancelar

## Vinculación

phone-something-went-wrong = Algo salió mal. Inténtalo de nuevo.
# Keep <b> and </b> around the button's name: it shows in bold. "Allow" is the button on the computer.
phone-pair-confirm = En tu { $computer ->
        [mac] Mac
       *[pc] PC
    }, haz clic en <b>Permitir</b> si SnapToCursor muestra este código:
phone-pairing-code = Código de vinculación
phone-paired = Vinculado
phone-unpaired-anymore = Este teléfono ya no está vinculado.
phone-unpaired-yet = Este teléfono aún no está vinculado.
phone-pair-denied = Tu { $computer ->
        [mac] Mac
       *[pc] PC
    } no permitió este teléfono.
phone-pair-expired = Nadie respondió a tiempo en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }.
phone-ask-again = Volver a pedir
phone-ask-to-pair = Pedir a tu { $computer ->
        [mac] Mac
       *[pc] PC
    } que se vincule
phone-or-scan = O escanea el código QR en la Configuración de SnapToCursor en tu { $computer ->
        [mac] Mac
       *[pc] PC
    }.

## Una solicitud de un agente

phone-asks-photo = Un agente pide una foto
phone-asks-video = Un agente pide un video
# $seconds is a whole number.
phone-asks-video-seconds = Un agente pide un video de unos { $seconds } s
phone-sent-to-agent = Enviado al agente
phone-declined = Rechazado
phone-dismiss = Descartar
phone-reason = Motivo (opcional)
phone-decline = Rechazar
phone-keep = Conservar

## The "Add to Home Screen" tip. Text in <key>, <share> and <add> is a button's name as the
## phone's browser shows it (Safari on iPhone, Chrome on Android): use the browser's own wording.

phone-install-title = Agregar a la pantalla de inicio
phone-install-how = Cómo
phone-install-how-label = Cómo agregar a la pantalla de inicio
phone-install-hide = Ocultar este consejo
phone-done = Listo
phone-install-ios-1 = Toca <share>Compartir</share> en Safari. Si no lo ves, está en <key>···</key>
phone-install-ios-2 = Toca <add>Agregar a pantalla de inicio</add>
phone-install-ios-3 = Toca <key>Agregar</key> y luego abre SnapToCursor desde su nuevo icono
phone-install-ios-note = Se abre a pantalla completa y sigue vinculado.
phone-install-android-1 = Abre el menú del navegador <key>⋮</key>
phone-install-android-2 = Toca <add>Instalar y crear acceso directo</add>
phone-install-android-3 = Toca <key>Crear acceso directo</key> y luego <key>Agregar</key>
phone-install-android-4 = Si tu teléfono lo pide, toca <key>Agregar a la pantalla principal</key>
phone-install-android-note = Su icono abre SnapToCursor en Chrome, todavía vinculado.
