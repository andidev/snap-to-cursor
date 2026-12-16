# SnapToCursor: desktop text. English is the source; see docs/translating.md.

# Settings > Language: the chosen language isn't one SnapToCursor offers.
error-unknown-language = SnapToCursor no ofrece el idioma "{ $language }".

## Ventanas

window-settings = Configuración de SnapToCursor
window-connect-phone = Conectar un teléfono
window-screenshot-editor = Captura de pantalla de SnapToCursor
window-photo-from-phone = Foto de { $device }
window-recording-editor = Grabación de SnapToCursor

## Menú de la bandeja

tray-phone-connected = Teléfono conectado
tray-no-phone = Ningún teléfono conectado
tray-connect-phone = Conectar un teléfono…
tray-settings = Configuración…
tray-check-updates = Buscar actualizaciones…
tray-checking-updates = Buscando actualizaciones…
tray-open-save-folder = Abrir carpeta de guardado
tray-send-test-request = Enviar solicitud de prueba
# The request the phone shows after "Send test request".
tray-test-request-text = Prueba: toma cualquier foto
tray-report-issue = Informar un problema…
tray-request-feature = Sugerir una función…
tray-quit = Salir
tray-take-screenshot = Tomar captura de pantalla
tray-show-screenshot-editor = Mostrar editor de capturas
# A disabled line when the phone port is taken. $port is a number; settings.json is a file name.
tray-port-in-use = El puerto { $port } está en uso: cámbialo en settings.json
tray-agent-port-in-use = El puerto de agentes { $port } está en uso: cámbialo en settings.json

## Actualizaciones

# Menu item. $version is like 0.6.0.
update-menu-install = Actualizar a { $version }… (reinicia SnapToCursor)
update-menu-get = Obtener { $version }… (abre la página de descarga)
update-menu-downloading = Descargando actualización…
update-menu-restart = Reiniciar para actualizar a { $version }
update-available-title = SnapToCursor { $version } está disponible
# Notification text. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-announce-install = Elige “Actualizar a { $version }…” en { $menu ->
        [linux] el menú de SnapToCursor
       *[menubar] el menú de la barra de menús
    } para instalarla.
update-announce-get = Elige “Obtener { $version }…” en { $menu ->
        [linux] el menú de SnapToCursor
       *[menubar] el menú de la barra de menús
    } para descargarla.
# Notification on the first launch after an update. $version is like 0.7.0.
update-updated-title = Actualizado a { $version }
# Notification text on macOS; clicking it opens the release notes.
update-updated-text-mac = Mira las novedades
# Notification text on Windows and Linux. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-updated-text-menu = Mira las novedades en { $menu ->
        [linux] el menú de SnapToCursor
       *[menubar] el menú de la barra de menús
    }.
# Menu item (Windows and Linux) after an update; opens the release notes.
update-whats-new = Novedades de { $version }
update-failed-title = SnapToCursor no pudo actualizarse
update-gone = La actualización ya no está disponible.
update-installed-title = SnapToCursor { $version } está instalado
update-installed-text = Se usará la próxima vez que abras SnapToCursor.
update-check-timed-out = Se agotó el tiempo al buscar actualizaciones.
update-download-timed-out = Se agotó el tiempo de la descarga.
update-not-checked = No se buscó ninguna actualización.
update-confirm-title = Actualizar SnapToCursor
update-confirm-text = Un agente está esperando una captura. ¿Actualizar y reiniciar de todos modos?
update-and-restart = Actualizar y reiniciar
# Dialog shown after "Check for Updates…". $current is the installed version.
update-found-install = Tienes la { $current }. Al actualizar se reinicia SnapToCursor.
update-found-get = Tienes la { $current }. Esto abre la página de descarga.
update-get-version = Obtener { $version }
update-up-to-date-title = Estás al día
update-up-to-date-text = SnapToCursor { $current } es la versión más reciente.
update-check-failed-title = No se pudo buscar actualizaciones
update-checks-off-dev = La búsqueda de actualizaciones está desactivada en las compilaciones de desarrollo.

## Botones de diálogo

dialog-cancel = Cancelar
dialog-later = Más tarde

## Menú de la bandeja: grabación

rec-menu-record-screen = Grabar pantalla
rec-menu-edit-last = Editar última captura
# After Record Screen, below macOS 15.
rec-menu-needs-macos-15 = Requiere macOS 15
# Disabled header while recording. $elapsed is like 1:05.
rec-menu-recording = Grabando · { $elapsed }
rec-menu-stop = Detener grabación
rec-menu-pause = Pausar
rec-menu-resume = Reanudar
rec-menu-mute = Silenciar micrófono
rec-menu-unmute = Activar micrófono
rec-menu-mic-on = Activar micrófono
rec-menu-restart = Reiniciar
rec-menu-discard = Descartar
rec-menu-back = Volver al área
# $format is GIF, MP4 or WEBM; $percent is a whole number.
rec-menu-making = Creando { $format } · { $percent }%
rec-menu-cancel-export = Cancelar exportación
rec-menu-save-failed = No se pudo guardar la grabación
rec-menu-try-again = Intentar de nuevo
rec-menu-open-in-editor = Abrir en el editor

## Configuración: errores y problemas. $error is the system's own error text (English).

error-shortcut-in-use = Otra app está usando ese atajo.
# $platform is "mac" or "other" (Windows, Linux).
error-shortcut-invalid = No se puede usar ese atajo. { $platform ->
        [mac] Mantén ⌘, ⌃ u ⌥ y pulsa una tecla.
       *[other] Mantén Ctrl o Alt y pulsa una tecla.
    }
# In the menu and Settings when another app held the shortcut at launch. $shortcut is like ⌘⇧2.
problem-shortcut-in-use = Otra app está usando el atajo de captura de pantalla { $shortcut }
error-screenshots-need-macos-14 = Las capturas de pantalla requieren macOS 14 Sonoma o posterior.
error-screenshots-unavailable = Las capturas de pantalla no están disponibles aquí.
error-save-shortcut = No se pudo guardar el atajo: { $error }
error-pair-request-closed = Esa solicitud de vinculación ya no está abierta. Vuelve a pedirla desde el teléfono.
error-save-name = No se pudo guardar el nombre: { $error }
error-read-status = No se pudo leer el estado: { $error }
error-new-pairing-code = No se pudo crear un nuevo código de vinculación: { $error }
error-remove-phone = No se pudo quitar el teléfono: { $error }
error-save-appearance = No se pudo guardar la apariencia: { $error }
error-launch-at-login = No se pudo cambiar el inicio al iniciar sesión: { $error }
error-save-cleanup = No se pudo guardar el ajuste de limpieza: { $error }
error-save-delivery-mode = No se pudo guardar el modo de entrega: { $error }
error-save-folder = No se pudo guardar la carpeta: { $error }
error-use-folder = No se pudo usar esa carpeta: { $error }
error-choose-folder = No se pudo elegir una carpeta: { $error }
# Settings > phone name. $max is a number.
error-name-too-long = Usa un nombre de { $max } caracteres o menos

## Solicitudes de vinculación: what asks to pair (a browser name may follow)

pair-device-android = Teléfono Android
pair-device-phone = Teléfono
pair-device-home-screen = Pantalla de inicio

## Capturas de pantalla. $error is the system's own error text (English).

shot-permission-title = Se necesita el permiso de Grabación de pantalla
shot-permission-text = SnapToCursor necesita el permiso de Grabación de pantalla para tomar capturas de pantalla.
shot-denied-title = Las capturas de pantalla están desactivadas
shot-denied-text = Se denegaron las capturas de pantalla para SnapToCursor. Toma una captura de nuevo y elige Permitir.
shot-open-failed-title = No se pudo abrir la imagen
shot-nothing-to-edit-title = No hay captura de pantalla para editar
shot-nothing-to-edit-text = Primero toma una captura de pantalla.
shot-markup-missing = La captura de pantalla con marcas no llegó.
shot-editor-did-not-open = el editor no se abrió: { $error }
shot-failed-title = No se pudo tomar la captura de pantalla
shot-not-editing = No se está editando ninguna captura de pantalla.
shot-markup-not-png = La captura de pantalla con marcas no es un PNG.
shot-save-failed-because = No se pudo guardar la captura de pantalla: { $error }.
shot-save-failed = No se pudo guardar la captura de pantalla.
shot-copy-and-save-failed = No se pudo copiar la captura de pantalla ({ $copy_error }) ni guardarla: { $save_error }
shot-copied-not-saved = Captura de pantalla copiada, no guardada
shot-saved-not-copied = Captura de pantalla guardada, no copiada
shot-copy-failed-because = No se pudo copiar: { $error }
shot-copied-and-saved = Captura de pantalla copiada y guardada
shot-image-saved = Imagen guardada
# $file is a file name, $folder a folder name.
shot-file-in-folder = { $file } está en { $folder }.
shot-saved-elsewhere = No se pudo guardar junto a { $name }; se guardó en { $folder }.
shot-copy-image-failed = No se pudo copiar la imagen: { $error }
error-something-went-wrong = Algo salió mal.

## Grabación de pantalla. $error and $reason are the system's own error text (English).

rec-save-failed-title = No se pudo guardar la grabación
rec-save-failed-because = No se pudo guardar la grabación: { $reason }.
rec-unsupported-macos = Las grabaciones de pantalla requieren macOS 15 Sequoia o posterior.
rec-unsupported-windows = Las grabaciones de pantalla requieren Windows 10 versión 2004 o posterior.
rec-unsupported-linux = Las grabaciones de pantalla requieren el portal ScreenCast y los complementos PipeWire y VP8 de GStreamer (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).
rec-copied-and-saved = Grabación copiada y guardada
# $folder is a folder name, $file a file name.
rec-copied-and-saved-text = Lista para pegar y guardada en { $folder }: { $file }
rec-copied-not-saved = Grabación copiada, no guardada
rec-save-it-failed = No se pudo guardar: { $error }
rec-saved-not-copied = Grabación guardada, no copiada
rec-saved-not-copied-text = Guardada en { $folder }. No se pudo copiar: { $error }
rec-reopen-failed-title = No se pudo abrir la grabación
rec-cannot-record-title = No se puede grabar la pantalla
rec-gif-only-screen = Los GIF solo se crean a partir de grabaciones de pantalla
rec-gif-too-long = Los GIF se limitan a menos de 30 s; recorta para activarlo
error-save-microphone = No se pudo guardar el micrófono: { $error }
error-recording-open = Ya hay una grabación abierta
error-recording-still-saving = Esa grabación aún se está guardando
error-recording-unavailable = La grabación de pantalla no está disponible
error-save-setting = No se pudo guardar el ajuste: { $error }
# Dialogs from the tray menu while recording. $time is like 0:42.
rec-menu-ask-discard = ¿Descartar { $time }?
rec-menu-ask-restart = ¿Reiniciar { $time }?
rec-menu-ask-back = ¿Desechar { $time } y volver al área?
rec-ask-go-back = Volver

## Notificaciones

# When an agent asks for a capture and no phone is connected. The agent's prompt shows under it.
notify-agent-asks-photo = Un agente pide una foto
notify-agent-asks-video = Un agente pide un video
notify-agent-asks-file = Un agente pide un archivo
notify-agent-asks-screenshot = Un agente pide una captura de pantalla
notify-agent-asks-recording = Un agente pide una grabación de pantalla
notify-phone-paired-title = Nuevo teléfono vinculado
notify-phone-paired-body = { $label } ya puede enviar a este { $computer ->
        [mac] Mac
       *[pc] PC
    }. ¿No has sido tú? Quítalo en Configuración.

## The card in the corner after a capture

# $fileManager is Finder, File Explorer or Files: product names, not translated.
card-show-in-folder = Haz clic para mostrarlo en { $fileManager }
# A saved file's folder and name, like "Pictures · Screenshot 2026-12-11.png".
card-place = { $folder } · { $file }
card-shot-copied = Captura copiada
card-device-fallback = teléfono
card-photo-copied = Foto de { $device } copiada
card-video-copied = Video de { $device } copiado
card-photo-copied-not-saved = Foto de { $device } copiada, no guardada
card-video-copied-not-saved = Video de { $device } copiado, no guardado
card-file-copied = Archivo de { $device } copiado
card-photo-failed = No se pudo copiar la foto de { $device }
card-video-failed = No se pudo copiar el video de { $device }
card-held = No se pegó mientras grabas. Está en el portapapeles.
card-paste = Pegar
card-edit = Editar
card-capture-gone = Esta captura ya no está disponible.
card-paste-not-trusted = SnapToCursor necesita acceso de Accesibilidad para pegar.
card-paste-no-target = No hay ninguna app donde pegar. Está en el portapapeles.
card-paste-locked = La pantalla está bloqueada. Está en el portapapeles.
card-paste-elevated = La app al frente se ejecuta como administrador. Está en el portapapeles.
card-paste-no-keyboard = No se concedió el acceso al teclado para pegar.
card-paste-not-pasted = No se pegó. Está en el portapapeles.
# A recording's export on its card. $format is GIF, MP4 or WEBM; $folder a folder name.
rec-card-making = Creando { $format }…
rec-card-then = Después se copiará y se guardará en { $folder }
rec-card-copied = { $format } copiado
rec-card-save-as-mp4 = Guardar como MP4
