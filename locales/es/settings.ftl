# SnapToCursor: settings text. English is the source; see docs/translating.md.

## General

settings-language = Idioma
# The first choice: follow the computer's language. $name is that language's own name, like English or Deutsch.
settings-language-system = Sistema ({ $name })

## Piezas compartidas. $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.

settings-scan-title = Escanea con la cámara del teléfono
settings-scan-open-from-home = O abre SnapToCursor desde la pantalla de inicio del teléfono.
settings-scan-add-to-home = Luego agrega la página a tu pantalla de inicio para abrirla con un toque.
settings-pair-request-label = ¿Vincular un teléfono?
# Keep <b> and </b>: the question shows in bold. $device is the phone's kind, like "Android phone".
settings-pair-request = <b>¿Vincular un teléfono?</b> { $device } pide enviar capturas a esta { $computer ->
        [mac] Mac
       *[pc] PC
    }. Permítelo solo si tu teléfono muestra este código:
settings-pairing-code = Código de vinculación
settings-pairing-qr = Código QR de vinculación
settings-allow = Permitir
settings-deny = Denegar
settings-agent-waiting-label = Un agente está esperando
# $kind is what the agent asked for.
settings-agent-wants = Un agente quiere { $kind ->
        [photo] una foto
        [video] un video
       *[file] un archivo
    }
settings-not-checked = Aún no se ha buscado
settings-checked-just-now = Buscado hace un momento
settings-checked-minutes-ago = { $count ->
        [one] Buscado hace { $count } minuto
       *[other] Buscado hace { $count } minutos
    }
settings-checked-hours-ago = { $count ->
        [one] Buscado hace { $count } hora
       *[other] Buscado hace { $count } horas
    }
settings-checked-days-ago = { $count ->
        [one] Buscado hace { $count } día
       *[other] Buscado hace { $count } días
    }

## Ventana Conectar un teléfono (y la sección Teléfono de Configuración)

# $error is the system's own error text, in English.
settings-error-read-status = No se pudo leer el estado: { $error }
settings-loading = Cargando…
settings-copied = Copiado
settings-copy-link = Copiar enlace
settings-no-network = No se encontró ninguna dirección de red. Conecta esta { $computer ->
        [mac] Mac
       *[pc] PC
    } a una red Wi-Fi.
settings-phone-connected = Teléfono conectado
settings-no-phone-connected = Ningún teléfono conectado
settings-phone-off = Envía fotos y videos desde tu teléfono a esta { $computer ->
        [mac] Mac
       *[pc] PC
    }.
settings-connect-phone = Conectar un teléfono…
settings-phone-firewall = Windows te pedirá que SnapToCursor use tu red. Deja marcadas las redes privadas y haz clic en Permitir acceso.
settings-try-again = Intentar de nuevo
settings-pasting-allowed = Pegado permitido
settings-allow-pasting = Permitir pegar
settings-allow-pasting-detail = Activa SnapToCursor en Accesibilidad para que las fotos se peguen donde está tu cursor.
# A button that opens System Settings.
settings-allow-ellipsis = Permitir…

## Ventana de Configuración

settings-group-update = Actualización
settings-group-phone = Teléfono
settings-tab-capture = Captura
settings-sections = Secciones de Ajustes
settings-group-saving = Guardado
settings-group-screenshots = Capturas de pantalla
settings-group-recordings = Grabaciones de pantalla
settings-group-agents = Agentes
settings-group-permissions = Permisos
settings-group-general = General
settings-open-settings = Abrir Configuración
settings-ask-again = Volver a pedir
settings-warn-network-public = Esta red Wi-Fi está configurada como Pública, así que el Firewall de Windows bloquea los teléfonos. Configúrala como Privada.
settings-warn-keyboard-off = El acceso al teclado está desactivado, así que SnapToCursor no puede pegar en tus apps.
settings-warn-accessibility-off = Accesibilidad está desactivada, así que SnapToCursor no puede pegar en tus apps.
settings-warn-screen-recording-off = Grabación de pantalla está desactivada, así que SnapToCursor no puede tomar capturas de pantalla.
settings-warn-notifications-off = Las notificaciones están desactivadas, así que no se te avisará cuando un agente pida una captura.
settings-tray-missing = Tu escritorio no puede mostrar el icono de SnapToCursor en la barra superior. En GNOME, activa la extensión AppIndicator. Todo lo del menú también está aquí.

# $version is a version number, like 0.5.0.
settings-version = Versión { $version }
settings-checking = Buscando…
settings-check-failed = No se pudo conectar con GitHub. Inténtalo de nuevo.
# $checked is one of the settings-checked-* or settings-not-checked messages.
settings-update-schedule = { $checked } · busca cada 6 horas
settings-check-now = Buscar ahora
settings-downloading-update = Descargando actualización…
settings-update-available = SnapToCursor { $version } está disponible
settings-update-opens-download-page = Abre la página de descarga.
settings-update-restarts = Al instalar se reinicia SnapToCursor.
settings-update-get = Obtener { $version }
settings-update-to = Actualizar a { $version }
settings-update-restart = Reiniciar para actualizar
settings-update-auto = Instalar actualizaciones automáticamente
settings-update-auto-help = Las actualizaciones se descargan en segundo plano y se instalan cuando no estás usando la computadora, al iniciar sesión o cuando se reactiva.
settings-footer-version = SnapToCursor { $version }

settings-hide = Ocultar
settings-show = Mostrar
settings-name-on-phone = Nombre en el teléfono
settings-name-on-phone-detail = Distingue esta { $computer ->
        [mac] Mac
       *[pc] PC
    } en tu pantalla de inicio. Los nombres cortos caben mejor; vuelve a agregar el icono para cambiarle el nombre.
settings-paste-at-cursor = Pegar en el cursor
settings-paste-at-cursor-detail = También pega lo que envías desde el teléfono donde está tu cursor.
settings-paste-at-cursor-detail-windows = También pega lo que envías desde el teléfono donde está tu cursor. Las apps que se ejecutan como administrador no lo aceptan: pulsa Ctrl+V tú mismo allí.

settings-capture-card = Mostrar una tarjeta después de cada captura
settings-capture-card-detail = En lugar de una notificación. Haz clic en ella para encontrar el archivo.

settings-save-folder = Carpeta de guardado
settings-save-folder-detail = Capturas de pantalla, grabaciones y lo que envías desde el teléfono. Cada una también se copia, lista para pegar.
# The default save folder's name, when no folder is chosen.
settings-downloads = Descargas
settings-show-in-finder = Mostrar en Finder
settings-show-in-explorer = Mostrar en el Explorador de archivos
settings-show-in-file-manager = Mostrar en tu gestor de archivos
settings-change-folder = Cambiar…
settings-cleanup = Eliminar capturas antiguas
settings-cleanup-detail = Solo las que guardó SnapToCursor; no se toca nada más de la carpeta.
# <field></field> is where the number box goes. $count is the number in it.
settings-cleanup-after = { $count ->
        [one] después de <field></field> día
       *[other] después de <field></field> días
    }
settings-cleanup-days-label = Días que se guardan las capturas

settings-shortcut = Atajo
settings-screenshots-need-macos-14 = Las capturas de pantalla requieren macOS 14 Sonoma o posterior.
settings-screenshots-need-desktop = Las capturas de pantalla requieren una sesión de escritorio.
settings-format = Formato
settings-start-recording = Iniciar grabación
# "T" is the key that switches the choice in the area picker; keep it as T.
settings-start-recording-detail = Pulsa T en el selector para cambiar
settings-start-now = De inmediato
settings-start-countdown-seconds = Tras una cuenta atrás de { $seconds } s
settings-start-key = Con una tecla
settings-computer-audio = Audio de la computadora
settings-computer-audio-detail = Sonido de las apps, no del micrófono
settings-microphone = Micrófono
settings-microphone-denied = El acceso al micrófono está desactivado; las grabaciones no tienen voz.
settings-off = Desactivado
settings-default-microphone = Micrófono predeterminado
settings-show-clicks = Mostrar clics
settings-show-clicks-detail = Dibuja un anillo en el video donde haces clic. Los agentes siempre reciben los clics como texto.
settings-recordings-need-windows = Las grabaciones de pantalla requieren Windows 10 versión 2004 o posterior.
settings-recordings-need-macos-15 = Las grabaciones de pantalla requieren macOS 15 Sequoia o posterior.
# Package names in parentheses stay as they are.
settings-recordings-need-linux = Las grabaciones de pantalla requieren el portal ScreenCast y los complementos PipeWire y VP8 de GStreamer (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).

# Claude Code is a product name: don't translate it.
settings-claude-code = Claude Code
settings-claude-code-detail = Agrega SnapToCursor con un comando de Terminal
settings-copy-command = Copiar comando
# Cursor is a product name: don't translate it.
settings-other-apps = Cursor y otras apps
settings-show-config = Mostrar configuración ›
settings-hide-config = Ocultar configuración
settings-http-config = Configuración HTTP
settings-copy-http-config = Copiar configuración HTTP
settings-stdio-config = Configuración stdio
settings-copy-stdio-config = Copiar configuración stdio
settings-stdio-detail = Las herramientas que solo inician un comando usan la forma stdio; abren SnapToCursor si no se está ejecutando.

settings-keyboard-access = Acceso al teclado
settings-keyboard-refused = Tu escritorio no lo permitió. Vuelve a pedirlo, o pulsa Ctrl+V tú mismo después de cada captura.
settings-allowed = Permitido
settings-not-allowed = No permitido
settings-not-asked = Aún no se ha pedido
settings-accessibility = Accesibilidad
settings-accessibility-after-update = Después de actualizar SnapToCursor puede que tengas que permitirlo de nuevo.
settings-notifications = Notificaciones
settings-screen-recording = Grabación de pantalla
# "Mic" is the microphone button in the recording controls.
settings-microphone-not-asked = Se pide la primera vez que activas Mic

settings-appearance = Apariencia
settings-appearance-detail = Configuración y los editores; las barras de herramientas siguen negras
settings-appearance-system = Sistema
settings-appearance-light = Claro
settings-appearance-dark = Oscuro
settings-open-at-login = Abrir al iniciar sesión
settings-unpair-confirm = ¿Desvincular todos los teléfonos? Esto crea un código nuevo; todos los teléfonos vinculados dejan de funcionar.
settings-confirm = Confirmar
settings-cancel = Cancelar
# $date is a short date like "12 Dec"; $when is "now" or "5 minutes ago".
settings-phones = Teléfonos
settings-phones-paired = { $count ->
    [one] Un teléfono vinculado
   *[other] { $count } teléfonos vinculados
}
settings-connect-another-phone = Vincular otro teléfono…
settings-permissions-all-allowed = Todo permitido
settings-show-all = Mostrar todo ›
settings-show-less = Mostrar menos
settings-phone-paired = Vinculado { $date }
settings-phone-moved-over = migrado { $date }
settings-phone-seen = visto { $when }
settings-phone-remove = Quitar
# Spoken name of a phone's Remove button; $label is the phone.
settings-phone-remove-label = Quitar { $label }
settings-remove-note = Al quitar un teléfono se crea un código QR nuevo. Tus otros teléfonos siguen funcionando.
settings-unpair-all = Desvincular todos…
settings-report-issue = Informar un problema
settings-request-feature = Sugerir una función

## Editor de capturas de pantalla y selector. Key names (⌘, ⇧, Esc, Enter, Space, Tab) stay as they are.

# $keys is the shortcut, like ⌘⇧1.
editor-shortcut-label = Atajo { $keys }
editor-type-shortcut = Escribe un atajo…
editor-done = Listo
editor-done-saves-to = La copia y la guarda en { $folder }
# $status is an HTTP status number.
editor-load-failed = La captura de pantalla no se cargó ({ $status }).
# Keep <b> and </b> around the gestures: they show in bold.
editor-start-hint = <b>Arrastrar:</b> una flecha · <b>Doble clic:</b> texto
editor-esc-again = Pulsa <b>Esc</b> otra vez para descartar esta captura de pantalla y tus marcas
editor-drag-to-bend = Arrastra para curvar
editor-color-red = Rojo
editor-color-yellow = Amarillo
editor-color-blue = Azul
editor-color-green = Verde
editor-color-black = Negro
editor-color-white = Blanco
editor-size-small = Pequeño
editor-size-medium = Mediano
editor-size-large = Grande
# $size is a size's name; $keys is the modifier keys, like ⌘⇧. > and < are keys too.
editor-size-hint = { $size } ({ $keys }> más grande, { $keys }< más pequeño)
editor-hide-blur = Desenfocar
editor-hide-blur-hint = Desenfocar: texto desenfocado falso, creado sin usar nada de lo que hay debajo, así que no se puede revertir
editor-hide-erase = Borrar
editor-hide-erase-hint = Borrar: se rellena con el color de alrededor, como si no hubiera nada
editor-hide-box = Recuadro
editor-hide-box-hint = Recuadro: un recuadro sólido, oculto a propósito
editor-fill-none = Sin relleno
editor-fill-none-hint = Sin relleno: solo el contorno
editor-fill-tint = Tinte
editor-fill-tint-hint = Tinte: el color del rectángulo, translúcido, para que lo de debajo se siga viendo
editor-fill-solid = Sólido
editor-fill-solid-hint = Sólido: el color del rectángulo, opaco, para que tape lo que hay debajo
editor-fill-spotlight = Foco
editor-fill-spotlight-hint = Foco: oscurece todo lo que queda fuera del rectángulo, para que lo de dentro destaque
editor-step-numbers = Números: 1, 2, 3
editor-step-letters = Letras: A, B, C
editor-heads-end = Punta de flecha al final
editor-heads-both = Puntas de flecha en ambos extremos
editor-heads-none = Sin puntas de flecha (una línea)
editor-flip = Invertir dirección
editor-mark = Marca
# $count is how many marks are selected (always 2 or more).
editor-marks = { $count } marcas
editor-delete = Eliminar
editor-delete-all = Eliminar todo
editor-discard = Descartar
editor-discard-ask = ¿Descartar?
editor-undo = Deshacer
editor-redo = Rehacer
editor-tool-arrow = Flecha
editor-tool-rectangle = Rectángulo
editor-tool-text = Texto
editor-tool-step = Paso
editor-tool-step-hint = Paso: cada clic añade el siguiente número. Elige 1 o A en un paso seleccionado
editor-tool-pencil = Lápiz
editor-tool-marker = Marcador
editor-tool-marker-hint = Marcador: arrastra para resaltar. Mantén ⇧ para una línea recta
editor-tool-hide = Ocultar
editor-tool-hide-hint = Ocultar: lo cubre para siempre. No se conserva nada debajo, así que no se puede revertir
editor-tool-crop = Recortar
editor-tool-crop-hint = Recortar: deja la captura en lo que importa. No se pierde nada hasta que terminas, así que puedes volver a ampliarla
editor-crop-reset = Restablecer
editor-crop-cancel = Cancelar
editor-crop-apply = Recortar
editor-crop-snap = Ajustar a los bordes
editor-crop-snap-on-hint = Ajustar a los bordes: activado. Mantén { $keys } para arrastrar libremente
editor-crop-snap-off-hint = Ajustar a los bordes: desactivado
editor-crop-snap-free = { $key } libre
editor-crop-size = { $w } × { $h }

## Selector de área (capturas de pantalla y grabaciones)

# Next to the mouse. Keep <b> and </b> around the gestures. $target: "window" when over a window, else "screen".
# $then: "records" when the pick starts a recording, else "nothing".
picker-hint = <b>Clic:</b> { $target ->
        [window] esta ventana
       *[screen] pantalla completa
    } · <b>Arrastrar:</b> un área{ $then ->
        [records] {" "}· luego graba
       *[nothing] {""}
    }
# Under the hint. $key is the skip-editor key as this OS writes it (⌘ on the Mac, Alt elsewhere). Keep <b> and </b> around it.
picker-skip-hint = <b>{ $key }:</b> omitir el editor
picker-window-only-hint = <b>{ $key }+clic:</b> solo esta ventana, sin lo que tenga encima
picker-window-only-held = Haz clic para grabar solo esta ventana, sin lo que tenga encima
# Shown instead while that key is down. $then: "records" when the pick starts a recording, else "nothing".
picker-skip-held = { $then ->
        [records] Suelta para grabar, sin editor después
       *[nothing] Suelta para copiar, sin editor
    }
picker-start-now = De inmediato
# $seconds is a whole number.
picker-start-countdown = { $seconds } s
picker-start-key = Con una tecla
picker-start-now-hint = Graba en cuanto eliges (clic: primero cuenta atrás)
picker-start-countdown-hint = Cuenta atrás de { $seconds } s antes de grabar; cualquier tecla cancela (la duración está en Configuración; clic: iniciar con una tecla)
picker-start-key-hint = Espera tras elegir: cualquier tecla inicia, Esc cancela (clic: grabar de inmediato)
# $start is one of the picker-start-* labels.
picker-start-label = Inicio: { $start }
# A tooltip with its key. $text is the tooltip, $key the key, like M.
picker-with-key = { $text } ({ $key })
picker-mic = Mic
picker-mic-denied = Micrófono no permitido: permite SnapToCursor en Configuración del Sistema, o desactiva Mic
picker-mic-missing = Micrófono no conectado · se graba sin él
picker-mic-on = Micrófono activado (clic para desactivar)
picker-mic-off = Micrófono desactivado (clic para activar)
picker-computer-audio = Audio de la computadora
picker-computer-audio-on = Audio de la computadora activado: el sonido de las apps, como los demás en una llamada (clic para desactivar)
picker-computer-audio-off = Audio de la computadora desactivado: clic para grabar el sonido de las apps, como los demás en una llamada
picker-show-clicks = Mostrar clics
picker-show-clicks-hint = Mostrar clics: dibuja un anillo en el video donde haces clic. Los agentes siempre reciben los clics como texto.
# $mode is Photo or Video as translated; $keys its shortcut. P and V are keys.
picker-mode-hint-keys = { $mode } ({ $keys }; P o V cambia)
picker-mode-hint = { $mode } (P o V cambia)
picker-take = Tomar
picker-photo = Foto
picker-video = Video
picker-full-screen = Pantalla completa
picker-full-screen-hint = Capturar la pantalla completa (F)
picker-cancel = Cancelar
picker-cancel-hint = Cancelar (Esc)

## Grabación: the area before it starts, the pill while it records, and the video editor

rec-area-hint = · arrastra para mover, una esquina para cambiar el tamaño
# A window with no title.
rec-window = Ventana
rec-whole-screen = Toda la pantalla
rec-follows-window = · sigue a la ventana
rec-follows-window-area = · sigue a la ventana · arrástrala o arrastra una esquina para elegir un área
rec-start-recording = Iniciar grabación
rec-any-key-starts = Cualquier tecla inicia · Esc cancela
rec-keys-elsewhere = Las teclas van a otra app · haz clic aquí
# Short for microphone, on a small button.
rec-mic = Mic
rec-record = Grabar
rec-record-hint = Grabar (Enter)
# $error is the system's own error text, in English.
rec-start-failed = No se pudo iniciar la grabación: { $error }
# Keep <b> and </b>. $platform is "mac" (System Settings) or "pc" (Settings).
rec-mic-denied = <b>El micrófono está desactivado para SnapToCursor.</b> Actívalo en { $platform ->
        [mac] Configuración del Sistema
       *[pc] Configuración
    } para grabar tu voz. La grabación funciona igual sin él.
rec-mic-missing = <b>Tu micrófono no está conectado.</b> Conéctalo o elige otro en Configuración. La grabación funciona igual sin él.
rec-open-system-settings = Abrir Configuración del Sistema
rec-not-now = Ahora no
# $time is the recording's length, like 0:42.
rec-ask-discard = ¿Descartar { $time }?
rec-ask-restart = ¿Reiniciar { $time }?
rec-ask-back = ¿Desechar { $time }?
rec-discard = Descartar
rec-restart = Reiniciar
rec-go-back = Volver
rec-keep-recording = Seguir grabando
# Keep <key> and </key> around the key's name.
rec-esc-goes-back = <key>Esc</key> vuelve a elegir el área
rec-stop = Detener
rec-saving = Guardando…
rec-low-disk = Poco espacio
rec-low-disk-hint = Poco espacio en disco: se detiene sola por debajo de 500 MB
rec-mute = Silenciar micrófono
rec-unmute = Activar micrófono
rec-mute-computer-audio = Silenciar audio de la computadora
rec-unmute-computer-audio = Activar audio de la computadora
rec-sound = Sonido
# The pill's Mic button while the take has no mic; pressing it turns the mic on.
rec-mic-off = Micrófono apagado · clic para activar
rec-computer-audio-off = Audio de la computadora apagado · clic para activar
# Shown for a few seconds when a recording starts with a source off.
rec-start-hint-mic = Micrófono apagado · clic para activar
rec-start-hint-computer-audio = Audio de la computadora apagado · clic para activar
rec-start-hint-both = Micrófono y audio de la computadora apagados
rec-mic-failed = No se pudo activar el micrófono
rec-computer-audio-failed = No se pudo activar el audio de la computadora
# $platform is "mac" (System Settings) or "pc" (Windows Settings).
rec-mic-denied-tip = El acceso al micrófono está desactivado en { $platform ->
        [mac] Configuración del Sistema
       *[pc] Configuración de Windows
    }
rec-play = Reproducir
rec-pause = Pausar
rec-resume = Reanudar
# $error is the system's own error text, in English.
rec-save-failed = No se pudo guardar la grabación: { $error }.
rec-esc-again = Pulsa <b>Esc</b> otra vez para descartar esta grabación
rec-gif-limit = Los GIF se limitan a menos de 30 s; recorta para activarlo
rec-gif-unavailable = Los GIF solo se crean a partir de grabaciones de pantalla
rec-gif-hint = GIF: se reproduce en todas partes, sin sonido
# $format is MP4 or WebM.
rec-video-hint = { $format }: pequeño, con sonido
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
rec-of-total = de { $total }
rec-trim-start = Recortar inicio
rec-trim-end = Recortar final
# I, S, O and E are keys.
rec-trim-start-hint = Arrastra para recortar el inicio (I o S: en el cabezal)
rec-trim-end-hint = Arrastra para recortar el final (O o E: en el cabezal)
rec-trim-hint = Arrastra los extremos o selecciona un rango para recortar
# Short forms of Small, Medium and Large, on small buttons: one or two letters.
editor-size-s = P
editor-size-m = M
editor-size-l = G
# A sample letter drawn at each text size: one capital letter of your script.
editor-size-sample = A

## The card in the corner after a capture

card-close = Cerrar
