# SnapToCursor: desktop text. English is the source; see docs/translating.md.

# Settings > Language: the chosen language isn't one SnapToCursor offers.
error-unknown-language = O SnapToCursor não oferece o idioma "{ $language }".

## Windows

window-settings = Ajustes do SnapToCursor
window-connect-phone = Conectar um celular
window-screenshot-editor = Captura de tela do SnapToCursor
window-photo-from-phone = Foto de { $device }
window-recording-editor = Gravação do SnapToCursor

## Tray menu

tray-phone-connected = Celular conectado
tray-no-phone = Nenhum celular conectado
tray-connect-phone = Conectar um celular…
tray-settings = Ajustes…
tray-check-updates = Buscar atualizações…
tray-checking-updates = Buscando atualizações…
tray-open-save-folder = Abrir pasta de salvamento
tray-send-test-request = Enviar pedido de teste
# The request the phone shows after "Send test request".
tray-test-request-text = Teste: tire qualquer foto
tray-report-issue = Relatar um problema…
tray-request-feature = Sugerir um recurso…
tray-quit = Sair
tray-take-screenshot = Fazer captura de tela
tray-show-screenshot-editor = Mostrar editor de capturas de tela
# A disabled line when the phone port is taken. $port is a number; settings.json is a file name.
tray-port-in-use = A porta { $port } está em uso — altere-a em settings.json
tray-agent-port-in-use = A porta de agente { $port } está em uso — altere-a em settings.json

## Updates

# Menu item. $version is like 0.6.0.
update-menu-install = Atualizar para { $version }… (reinicia o SnapToCursor)
update-menu-get = Baixar { $version }… (abre a página de download)
update-menu-downloading = Baixando atualização…
update-menu-restart = Reiniciar para atualizar para { $version }
update-available-title = O SnapToCursor { $version } está disponível
# Notification text. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-announce-install = Escolha “Atualizar para { $version }…” { $menu ->
        [linux] no menu do SnapToCursor
       *[menubar] no menu da barra de menus
    } para instalar.
update-announce-get = Escolha “Baixar { $version }…” { $menu ->
        [linux] no menu do SnapToCursor
       *[menubar] no menu da barra de menus
    } para baixar.
# Notification on the first launch after an update. $version is like 0.7.0.
update-updated-title = Atualizado para { $version }
# Notification text on macOS; clicking it opens the release notes.
update-updated-text-mac = Veja as novidades
# Notification text on Windows and Linux. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-updated-text-menu = Veja as novidades { $menu ->
        [linux] no menu do SnapToCursor
       *[menubar] no menu da barra de menus
    }.
# Menu item (Windows and Linux) after an update; opens the release notes.
update-whats-new = Novidades da { $version }
update-failed-title = Não foi possível atualizar o SnapToCursor
update-gone = A atualização não está mais disponível.
update-installed-title = O SnapToCursor { $version } está instalado
update-installed-text = Ele entra em uso na próxima vez que o SnapToCursor abrir.
update-check-timed-out = A busca por atualizações demorou demais.
update-download-timed-out = O download demorou demais.
update-not-checked = Nenhuma atualização foi verificada.
update-confirm-title = Atualizar o SnapToCursor
update-confirm-text = Um agente está esperando uma captura. Atualizar e reiniciar mesmo assim?
update-and-restart = Atualizar e reiniciar
# Dialog shown after "Check for Updates…". $current is the installed version.
update-found-install = Você tem a { $current }. Atualizar reinicia o SnapToCursor.
update-found-get = Você tem a { $current }. Isso abre a página de download.
update-get-version = Baixar { $version }
update-up-to-date-title = Você está atualizado
update-up-to-date-text = O SnapToCursor { $current } é a versão mais recente.
update-check-failed-title = Não foi possível buscar atualizações
update-checks-off-dev = A busca por atualizações fica desativada em builds de desenvolvimento.

## Dialog buttons

dialog-cancel = Cancelar
dialog-later = Mais tarde

## Tray menu: recording

rec-menu-record-screen = Gravar tela
rec-menu-edit-last = Editar última captura
# After Record Screen, below macOS 15.
rec-menu-needs-macos-15 = Requer macOS 15
# Disabled header while recording. $elapsed is like 1:05.
rec-menu-recording = Gravando · { $elapsed }
rec-menu-stop = Parar gravação
rec-menu-pause = Pausar
rec-menu-resume = Retomar
rec-menu-mute = Silenciar microfone
rec-menu-unmute = Ativar microfone
rec-menu-mic-on = Ativar microfone
rec-menu-restart = Recomeçar
rec-menu-discard = Descartar
rec-menu-back = Voltar à área
# $format is GIF, MP4 or WEBM; $percent is a whole number.
rec-menu-making = Criando { $format } · { $percent }%
rec-menu-cancel-export = Cancelar exportação
rec-menu-save-failed = Não foi possível salvar a gravação
rec-menu-try-again = Tentar novamente
rec-menu-open-in-editor = Abrir no editor

## Settings: errors and problems. $error is the system's own error text (English).

error-shortcut-in-use = Esse atalho já está em uso por outro app.
# $platform is "mac" or "other" (Windows, Linux).
error-shortcut-invalid = Esse atalho não pode ser usado. { $platform ->
        [mac] Segure ⌘, ⌃ ou ⌥ e pressione uma tecla.
       *[other] Segure Ctrl ou Alt e pressione uma tecla.
    }
# In the menu and Settings when another app held the shortcut at launch. $shortcut is like ⌘⇧2.
problem-shortcut-in-use = O atalho de captura de tela { $shortcut } está em uso por outro app
error-screenshots-need-macos-14 = Capturas de tela requerem o macOS 14 Sonoma ou posterior.
error-screenshots-unavailable = Capturas de tela não estão disponíveis aqui.
error-save-shortcut = Não foi possível salvar o atalho: { $error }
error-pair-request-closed = Esse pedido de pareamento não está mais aberto. Peça de novo pelo celular.
error-save-name = Não foi possível salvar o nome: { $error }
error-read-status = Não foi possível ler o status: { $error }
error-new-pairing-code = Não foi possível criar um novo código de pareamento: { $error }
error-remove-phone = Não foi possível remover o celular: { $error }
error-save-appearance = Não foi possível salvar a aparência: { $error }
error-launch-at-login = Não foi possível alterar a abertura ao iniciar sessão: { $error }
error-save-cleanup = Não foi possível salvar a configuração de limpeza: { $error }
error-save-delivery-mode = Não foi possível salvar o modo de entrega: { $error }
error-save-folder = Não foi possível salvar a pasta: { $error }
error-use-folder = Não foi possível usar essa pasta: { $error }
error-choose-folder = Não foi possível escolher uma pasta: { $error }
# Settings > phone name. $max is a number.
error-name-too-long = Use no máximo { $max } caracteres no nome

## Pairing requests: what asks to pair (a browser name may follow)

pair-device-android = Celular Android
pair-device-phone = Celular
pair-device-home-screen = Tela de Início

## Screenshots. $error is the system's own error text (English).

shot-permission-title = Permissão de Gravação de Tela necessária
shot-permission-text = O SnapToCursor precisa da permissão de Gravação de Tela para fazer capturas de tela.
shot-denied-title = As capturas de tela estão desativadas
shot-denied-text = As capturas de tela foram negadas ao SnapToCursor. Faça uma captura de tela de novo e escolha Permitir.
shot-open-failed-title = Não foi possível abrir a imagem
shot-nothing-to-edit-title = Nenhuma captura de tela para editar
shot-nothing-to-edit-text = Faça uma captura de tela primeiro.
shot-markup-missing = A captura de tela marcada não chegou.
shot-editor-did-not-open = o editor não abriu: { $error }
shot-failed-title = Não foi possível fazer a captura de tela
shot-not-editing = Nenhuma captura de tela está sendo editada.
shot-markup-not-png = A captura de tela marcada não é um PNG.
shot-save-failed-because = Não foi possível salvar a captura de tela: { $error }.
shot-save-failed = Não foi possível salvar a captura de tela.
shot-copy-and-save-failed = Não foi possível copiar a captura de tela ({ $copy_error }) nem salvá-la: { $save_error }
shot-copied-not-saved = Captura de tela copiada, não salva
shot-saved-not-copied = Captura de tela salva, não copiada
shot-copy-failed-because = Não foi possível copiá-la: { $error }
shot-copied-and-saved = Captura de tela copiada e salva
shot-image-saved = Imagem salva
# $file is a file name, $folder a folder name.
shot-file-in-folder = { $file } está em { $folder }.
shot-saved-elsewhere = Não foi possível salvar ao lado de { $name }; salva em { $folder }.
shot-copy-image-failed = Não foi possível copiar a imagem: { $error }
error-something-went-wrong = Algo deu errado.

## Screen recording. $error and $reason are the system's own error text (English).

rec-save-failed-title = Não foi possível salvar a gravação
rec-save-failed-because = Não foi possível salvar a gravação: { $reason }.
rec-unsupported-macos = Gravações de tela requerem o macOS 15 Sequoia ou posterior.
rec-unsupported-windows = Gravações de tela requerem o Windows 10 versão 2004 ou posterior.
rec-unsupported-linux = Gravações de tela requerem o portal ScreenCast e os plugins PipeWire e VP8 do GStreamer (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).
rec-copied-and-saved = Gravação copiada e salva
# $folder is a folder name, $file a file name.
rec-copied-and-saved-text = Pronta para colar e salva em { $folder }: { $file }
rec-copied-not-saved = Gravação copiada, não salva
rec-save-it-failed = Não foi possível salvá-la: { $error }
rec-saved-not-copied = Gravação salva, não copiada
rec-saved-not-copied-text = Salva em { $folder }. Não foi possível copiá-la: { $error }
rec-reopen-failed-title = Não foi possível abrir a gravação
rec-cannot-record-title = Não é possível gravar a tela
rec-gif-only-screen = GIFs só podem ser feitos a partir de gravações de tela
rec-gif-too-long = GIFs ficam abaixo de 30 s; corte para ativar
error-save-microphone = Não foi possível salvar o microfone: { $error }
error-recording-open = Já há uma gravação aberta
error-recording-still-saving = Essa gravação ainda está sendo salva
error-recording-unavailable = A gravação de tela não está disponível
error-save-setting = Não foi possível salvar a configuração: { $error }
# Dialogs from the tray menu while recording. $time is like 0:42.
rec-menu-ask-discard = Descartar { $time }?
rec-menu-ask-restart = Recomeçar { $time }?
rec-menu-ask-back = Jogar fora { $time } e voltar à área?
rec-ask-go-back = Voltar

## Notifications

# When an agent asks for a capture and no phone is connected. The agent's prompt shows under it.
notify-agent-asks-photo = Um agente está pedindo uma foto
notify-agent-asks-video = Um agente está pedindo um vídeo
notify-agent-asks-file = Um agente está pedindo um arquivo
notify-agent-asks-screenshot = Um agente está pedindo uma captura de tela
notify-agent-asks-recording = Um agente está pedindo uma gravação de tela
notify-phone-paired-title = Novo celular pareado
notify-phone-paired-body = { $label } agora pode enviar para este { $computer ->
        [mac] Mac
       *[pc] PC
    }. Não foi você? Remova-o nos Ajustes.

## The card in the corner after a capture

# $fileManager is Finder, File Explorer or Files: product names, not translated.
card-show-in-folder = Clique para mostrar no { $fileManager }
# A saved file's folder and name, like "Pictures · Screenshot 2026-12-11.png".
card-place = { $folder } · { $file }
card-shot-copied = Captura de tela copiada
card-device-fallback = celular
card-photo-copied = Foto de { $device } copiada
card-video-copied = Vídeo de { $device } copiado
card-photo-copied-not-saved = Foto de { $device } copiada, não salva
card-video-copied-not-saved = Vídeo de { $device } copiado, não salvo
card-file-copied = Arquivo de { $device } copiado
card-photo-failed = Não foi possível copiar a foto de { $device }
card-video-failed = Não foi possível copiar o vídeo de { $device }
card-held = Não foi colado enquanto você grava. Está na área de transferência.
card-paste = Colar
card-edit = Editar
card-capture-gone = Esta captura não está mais disponível.
card-paste-not-trusted = O SnapToCursor precisa de acesso à Acessibilidade para colar.
card-paste-no-target = Nenhum app para colar. Está na área de transferência.
card-paste-locked = A tela está bloqueada. Está na área de transferência.
card-paste-elevated = O app em primeiro plano é executado como administrador. Está na área de transferência.
card-paste-no-keyboard = O acesso ao teclado para colar não foi concedido.
card-paste-not-pasted = Não foi colado. Está na área de transferência.
# A recording's export on its card. $format is GIF, MP4 or WEBM; $folder a folder name.
rec-card-making = Criando { $format }…
rec-card-then = Depois será copiado e salvo em { $folder }
rec-card-copied = { $format } copiado
rec-card-save-as-mp4 = Salvar como MP4
