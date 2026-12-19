# SnapToCursor: settings text. English is the source; see docs/translating.md.

## General

settings-language = Idioma
# The first choice: follow the computer's language. $name is that language's own name, like English or Deutsch.
settings-language-system = Sistema ({ $name })

## Shared pieces. $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.

settings-scan-title = Escaneie com a câmera do celular
settings-scan-open-from-home = Ou abra o SnapToCursor pela Tela de Início do celular.
settings-scan-add-to-home = Depois adicione a página à Tela de Início para abri-la com um toque.
settings-pair-request-label = Parear um celular?
# Keep <b> and </b>: the question shows in bold. $device is the phone's kind, like "Android phone".
settings-pair-request = <b>Parear um celular?</b> { $device } está pedindo para enviar capturas a este { $computer ->
        [mac] Mac
       *[pc] PC
    }. Permita apenas se o seu celular mostrar este código:
settings-pairing-code = Código de pareamento
settings-pairing-qr = QR code de pareamento
settings-allow = Permitir
settings-deny = Negar
settings-agent-waiting-label = Um agente está esperando
# $kind is what the agent asked for.
settings-agent-wants = Um agente quer { $kind ->
        [photo] uma foto
        [video] um vídeo
       *[file] um arquivo
    }
settings-not-checked = Ainda não verificado
settings-checked-just-now = Verificado agora mesmo
settings-checked-minutes-ago = { $count ->
        [one] Verificado há { $count } minuto
       *[other] Verificado há { $count } minutos
    }
settings-checked-hours-ago = { $count ->
        [one] Verificado há { $count } hora
       *[other] Verificado há { $count } horas
    }
settings-checked-days-ago = { $count ->
        [one] Verificado há { $count } dia
       *[other] Verificado há { $count } dias
    }

## Connect a phone window (and the Phone section of Settings)

# $error is the system's own error text, in English.
settings-error-read-status = Não foi possível ler o status: { $error }
settings-loading = Carregando…
settings-copied = Copiado
settings-copy-link = Copiar link
settings-no-network = Nenhum endereço de rede encontrado. Conecte este { $computer ->
        [mac] Mac
       *[pc] PC
    } ao Wi-Fi.
settings-phone-connected = Celular conectado
settings-no-phone-connected = Nenhum celular conectado
settings-phone-off = Envie fotos e vídeos do seu celular para este { $computer ->
        [mac] Mac
       *[pc] PC
    }.
settings-connect-phone = Conectar um celular…
settings-phone-firewall = O Windows vai pedir permissão para o SnapToCursor usar sua rede. Deixe Redes privadas marcado e clique em Permitir acesso.
settings-try-again = Tentar novamente
settings-pasting-allowed = Colar permitido
settings-allow-pasting = Permitir colar
settings-allow-pasting-detail = Ative o SnapToCursor em Acessibilidade para que as fotos sejam coladas onde está o cursor.
# A button that opens System Settings.
settings-allow-ellipsis = Permitir…

## Settings window

settings-group-update = Atualização
settings-group-phone = Celular
settings-tab-capture = Captura
settings-sections = Seções dos Ajustes
settings-group-saving = Salvamento
settings-group-screenshots = Capturas de tela
settings-group-recordings = Gravações de tela
settings-group-agents = Agentes
settings-group-permissions = Permissões
settings-group-general = Geral
settings-open-settings = Abrir Ajustes
settings-ask-again = Pedir de novo
settings-warn-network-public = Este Wi-Fi está definido como Pública, então o Firewall do Windows bloqueia os celulares. Defina-o como Privada.
settings-warn-keyboard-off = O acesso ao teclado está desativado, então o SnapToCursor não consegue colar nos seus apps.
settings-warn-accessibility-off = A Acessibilidade está desativada, então o SnapToCursor não consegue colar nos seus apps.
settings-warn-screen-recording-off = A Gravação de Tela está desativada, então o SnapToCursor não consegue fazer capturas de tela.
settings-warn-notifications-off = As notificações estão desativadas, então você não será avisado quando um agente pedir uma captura.
settings-tray-missing = Seu desktop não consegue mostrar o ícone do SnapToCursor na barra superior. No GNOME, ative a extensão AppIndicator. Tudo o que está no menu também está aqui.

# $version is a version number, like 0.5.0.
settings-version = Versão { $version }
settings-checking = Verificando…
settings-check-failed = Não foi possível acessar o GitHub. Tente novamente.
# $checked is one of the settings-checked-* or settings-not-checked messages.
settings-update-schedule = { $checked } · verifica a cada 6 horas
settings-check-now = Verificar agora
settings-downloading-update = Baixando atualização…
settings-update-available = O SnapToCursor { $version } está disponível
settings-update-opens-download-page = Abre a página de download.
settings-update-restarts = Instalar reinicia o SnapToCursor.
settings-update-get = Baixar { $version }
settings-update-to = Atualizar para { $version }
settings-update-restart = Reiniciar para atualizar
settings-update-auto = Instalar atualizações automaticamente
settings-update-auto-help = As atualizações são baixadas em segundo plano e instaladas quando você se afasta do computador, depois de entrar ou quando ele sai do repouso.
settings-footer-version = SnapToCursor { $version }

settings-hide = Ocultar
settings-show = Mostrar
settings-name-on-phone = Nome no celular
settings-name-on-phone-detail = Distingue este { $computer ->
        [mac] Mac
       *[pc] PC
    } na sua Tela de Início. Nomes curtos cabem melhor; adicione o ícone de novo para renomeá-lo.
settings-paste-at-cursor = Colar no cursor
settings-paste-at-cursor-detail = Também cola o que você envia do celular onde está o cursor.
settings-paste-at-cursor-detail-windows = Também cola o que você envia do celular onde está o cursor. Apps executados como administrador não aceitam: pressione Ctrl+V neles você mesmo.

settings-capture-card = Mostrar um cartão após cada captura
settings-capture-card-detail = Em vez de uma notificação. Clique nele para encontrar o arquivo.

settings-save-folder = Pasta de salvamento
settings-save-folder-detail = Capturas de tela, gravações e o que você envia do celular. Tudo também é copiado, pronto para colar.
# The default save folder's name, when no folder is chosen.
settings-downloads = Downloads
settings-show-in-finder = Mostrar no Finder
settings-show-in-explorer = Mostrar no Explorador de Arquivos
settings-show-in-file-manager = Mostrar no gerenciador de arquivos
settings-change-folder = Alterar…
settings-cleanup = Apagar capturas antigas
settings-cleanup-detail = Só as que o SnapToCursor salvou; nada mais na pasta é tocado.
# <field></field> is where the number box goes. $count is the number in it.
settings-cleanup-after = { $count ->
        [one] após <field></field> dia
       *[other] após <field></field> dias
    }
settings-cleanup-days-label = Dias para manter as capturas

settings-shortcut = Atalho
settings-screenshots-need-macos-14 = Capturas de tela requerem o macOS 14 Sonoma ou posterior.
settings-screenshots-need-desktop = Capturas de tela requerem uma sessão de desktop.
settings-format = Formato
settings-start-recording = Iniciar gravação
# "T" is the key that switches the choice in the area picker; keep it as T.
settings-start-recording-detail = Pressione T no seletor para alternar
settings-start-now = Imediatamente
settings-start-countdown-seconds = Após contagem regressiva de { $seconds } s
settings-start-key = Ao pressionar uma tecla
settings-computer-audio = Áudio do computador
settings-computer-audio-detail = Som dos apps, não do microfone
settings-microphone = Microfone
settings-microphone-denied = O acesso ao microfone está desativado; as gravações ficam sem voz.
settings-off = Desativado
settings-default-microphone = Microfone padrão
settings-show-clicks = Mostrar cliques
settings-show-clicks-detail = Desenha um anel no vídeo onde você clica. Os agentes sempre recebem os cliques como texto.
settings-recordings-need-windows = Gravações de tela requerem o Windows 10 versão 2004 ou posterior.
settings-recordings-need-macos-15 = Gravações de tela requerem o macOS 15 Sequoia ou posterior.
# Package names in parentheses stay as they are.
settings-recordings-need-linux = Gravações de tela requerem o portal ScreenCast e os plugins PipeWire e VP8 do GStreamer (gstreamer1.0-pipewire, gstreamer1.0-plugins-good).

# Claude Code is a product name: don't translate it.
settings-claude-code = Claude Code
settings-claude-code-detail = Adiciona o SnapToCursor com um comando no Terminal
settings-copy-command = Copiar comando
# Cursor is a product name: don't translate it.
settings-other-apps = Cursor e outros apps
settings-show-config = Mostrar configuração ›
settings-hide-config = Ocultar configuração
settings-http-config = Configuração HTTP
settings-copy-http-config = Copiar configuração HTTP
settings-stdio-config = Configuração stdio
settings-copy-stdio-config = Copiar configuração stdio
settings-stdio-detail = Ferramentas que só iniciam um comando usam a forma stdio; elas abrem o SnapToCursor se ele não estiver em execução.

settings-keyboard-access = Acesso ao teclado
settings-keyboard-refused = Seu desktop não permitiu. Peça de novo ou pressione Ctrl+V você mesmo após cada captura.
settings-allowed = Permitido
settings-not-allowed = Não permitido
settings-not-asked = Ainda não pedido
settings-accessibility = Acessibilidade
settings-accessibility-after-update = Depois de atualizar o SnapToCursor, talvez seja preciso permiti-lo de novo.
settings-notifications = Notificações
settings-screen-recording = Gravação de Tela
# "Mic" is the microphone button in the recording controls.
settings-microphone-not-asked = Pedido na primeira vez que você ativar o Mic

settings-appearance = Aparência
settings-appearance-detail = Ajustes e editores; as barras de ferramentas continuam pretas
settings-appearance-system = Sistema
settings-appearance-light = Clara
settings-appearance-dark = Escura
settings-open-at-login = Abrir ao iniciar sessão
settings-unpair-confirm = Desparear todos os celulares? Isso cria um novo código; todos os celulares pareados deixam de funcionar.
settings-confirm = Confirmar
settings-cancel = Cancelar
# $date is a short date like "12 Dec"; $when is "now" or "5 minutes ago".
settings-phones = Celulares
settings-phones-paired = { $count ->
    [one] Um celular pareado
   *[other] { $count } celulares pareados
}
settings-connect-another-phone = Parear outro celular…
settings-permissions-all-allowed = Tudo permitido
settings-show-all = Mostrar tudo ›
settings-show-less = Mostrar menos
settings-phone-paired = Pareado em { $date }
settings-phone-moved-over = migrado em { $date }
settings-phone-seen = visto { $when }
settings-phone-remove = Remover
# Spoken name of a phone's Remove button; $label is the phone.
settings-phone-remove-label = Remover { $label }
settings-remove-note = Remover um celular cria um novo QR code. Seus outros celulares continuam funcionando.
settings-unpair-all = Desparear todos…
settings-report-issue = Relatar um problema
settings-request-feature = Sugerir um recurso

## Screenshot editor and picker. Key names (⌘, ⇧, Esc, Enter, Space, Tab) stay as they are.

# $keys is the shortcut, like ⌘⇧1.
editor-shortcut-label = Atalho { $keys }
editor-type-shortcut = Digite um atalho…
editor-done = OK
editor-done-saves-to = Copia e salva em { $folder }
# $status is an HTTP status number.
editor-load-failed = A captura de tela não carregou ({ $status }).
# Keep <b> and </b> around the gestures: they show in bold.
editor-start-hint = <b>Arrastar:</b> uma seta · <b>Clique duplo:</b> texto
editor-esc-again = Pressione <b>Esc</b> de novo para descartar esta captura de tela e suas marcações
editor-drag-to-bend = Arraste para curvar
editor-color-red = Vermelho
editor-color-yellow = Amarelo
editor-color-blue = Azul
editor-color-green = Verde
editor-color-black = Preto
editor-color-white = Branco
editor-size-small = Pequeno
editor-size-medium = Médio
editor-size-large = Grande
# $size is a size's name; $keys is the modifier keys, like ⌘⇧. > and < are keys too.
editor-size-hint = { $size } ({ $keys }> maior, { $keys }< menor)
editor-hide-blur = Desfocar
editor-hide-blur-hint = Desfocar: texto desfocado falso, gerado sem nada do que está embaixo, então não pode ser revelado
editor-hide-erase = Apagar
editor-hide-erase-hint = Apagar: preenchido com a cor ao redor, como se nada estivesse ali
editor-hide-box = Caixa
editor-hide-box-hint = Caixa: uma caixa sólida, ocultação proposital
editor-fill-none = Sem preenchimento
editor-fill-none-hint = Sem preenchimento: só o contorno
editor-fill-tint = Tom
editor-fill-tint-hint = Tom: a cor do retângulo, translúcida, para que o que está embaixo continue visível
editor-fill-solid = Sólido
editor-fill-solid-hint = Sólido: a cor do retângulo, opaca, para que cubra o que está embaixo
editor-fill-spotlight = Destaque
editor-fill-spotlight-hint = Destaque: escurece tudo fora do retângulo, para que o que está dentro se destaque
editor-step-numbers = Números: 1, 2, 3
editor-step-letters = Letras: A, B, C
editor-heads-end = Ponta de seta no final
editor-heads-both = Pontas de seta nas duas extremidades
editor-heads-none = Sem pontas de seta (uma linha)
editor-flip = Inverter direção
editor-mark = Marcação
# $count is how many marks are selected (always 2 or more).
editor-marks = { $count } marcações
editor-delete = Excluir
editor-delete-all = Excluir tudo
editor-discard = Descartar
editor-discard-ask = Descartar?
editor-undo = Desfazer
editor-redo = Refazer
editor-tool-arrow = Seta
editor-tool-rectangle = Retângulo
editor-tool-text = Texto
editor-tool-step = Passo
editor-tool-step-hint = Passo: cada clique adiciona o próximo número. Escolha 1 ou A em um passo selecionado
editor-tool-pencil = Lápis
editor-tool-marker = Marca-texto
editor-tool-marker-hint = Marca-texto: arraste para destacar. Segure ⇧ para uma linha reta
editor-tool-hide = Ocultar
editor-tool-hide-hint = Ocultar: cobre de vez. Nada embaixo é mantido, então não pode ser revelado
editor-tool-crop = Recortar
editor-tool-crop-hint = Recortar: deixa a captura só com o que importa. Nada se perde até você concluir, então dá para ampliar de novo
editor-crop-reset = Redefinir
editor-crop-cancel = Cancelar
editor-crop-apply = Recortar
editor-crop-snap = Ajustar às bordas
editor-crop-snap-on-hint = Ajustar às bordas: ativado. Segure { $keys } para arrastar livremente
editor-crop-snap-off-hint = Ajustar às bordas: desativado
editor-crop-snap-free = { $key } livre
editor-crop-size = { $w } × { $h }

## Area picker (screenshots and recordings)

# Next to the mouse. Keep <b> and </b> around the gestures. $target: "window" when over a window, else "screen".
# $then: "records" when the pick starts a recording, else "nothing".
picker-hint = <b>Clique:</b> { $target ->
        [window] esta janela
       *[screen] tela inteira
    } · <b>Arrastar:</b> uma área{ $then ->
        [records] {" "}· depois grava
       *[nothing] {""}
    }
# Under the hint. $key is the skip-editor key as this OS writes it (⌘ on the Mac, Alt elsewhere). Keep <b> and </b> around it.
picker-skip-hint = <b>{ $key }:</b> pular o editor
picker-window-only-hint = <b>{ $key }+clique:</b> só esta janela, sem o que estiver por cima
picker-window-only-held = Clique para gravar só esta janela, sem o que estiver por cima
# Shown instead while that key is down. $then: "records" when the pick starts a recording, else "nothing".
picker-skip-held = { $then ->
        [records] Solte para gravar, sem editor depois
       *[nothing] Solte para copiar, sem editor
    }
picker-start-now = Imediatamente
# $seconds is a whole number.
picker-start-countdown = { $seconds } s
picker-start-key = Ao pressionar uma tecla
picker-start-now-hint = Grava assim que você escolher (clique: contagem regressiva antes)
picker-start-countdown-hint = Faz contagem regressiva de { $seconds } s antes de gravar; qualquer tecla cancela (a duração fica nos Ajustes; clique: iniciar com uma tecla)
picker-start-key-hint = Espera após a escolha: qualquer tecla inicia, Esc cancela (clique: gravar imediatamente)
# $start is one of the picker-start-* labels.
picker-start-label = Início: { $start }
# A tooltip with its key. $text is the tooltip, $key the key, like M.
picker-with-key = { $text } ({ $key })
picker-mic = Mic
picker-mic-denied = Microfone não permitido: permita o SnapToCursor nos Ajustes do Sistema ou desative o Mic
picker-mic-missing = Microfone não conectado · a gravação começa sem ele
picker-mic-on = Microfone ativado (clique para desativar)
picker-mic-off = Microfone desativado (clique para ativar)
picker-computer-audio = Áudio do computador
picker-computer-audio-on = Áudio do computador ativado: o som dos apps, como as outras pessoas numa chamada (clique para desativar)
picker-computer-audio-off = Áudio do computador desativado: clique para gravar o som dos apps, como as outras pessoas numa chamada
picker-show-clicks = Mostrar cliques
picker-show-clicks-hint = Mostrar cliques: desenha um anel no vídeo onde você clica. Os agentes sempre recebem os cliques como texto.
# $mode is Photo or Video as translated; $keys its shortcut. P and V are keys.
picker-mode-hint-keys = { $mode } ({ $keys }; P ou V alterna)
picker-mode-hint = { $mode } (P ou V alterna)
picker-take = Capturar
picker-photo = Foto
picker-video = Vídeo
picker-full-screen = Tela inteira
picker-full-screen-hint = Capturar a tela inteira (F)
picker-cancel = Cancelar
picker-cancel-hint = Cancelar (Esc)

## Recording: the area before it starts, the pill while it records, and the video editor

rec-area-hint = · arraste para mover, um canto para redimensionar
# A window with no title.
rec-window = Janela
rec-whole-screen = Tela inteira
rec-follows-window = · acompanha a janela
rec-follows-window-area = · acompanha a janela · arraste-a ou um canto para uma área
rec-start-recording = Iniciar gravação
rec-any-key-starts = Qualquer tecla inicia · Esc cancela
rec-keys-elsewhere = As teclas vão para outro app · clique aqui
# Short for microphone, on a small button.
rec-mic = Mic
rec-record = Gravar
rec-record-hint = Gravar (Enter)
# $error is the system's own error text, in English.
rec-start-failed = Não foi possível iniciar a gravação: { $error }
# Keep <b> and </b>. $platform is "mac" (System Settings) or "pc" (Settings).
rec-mic-denied = <b>O microfone está desativado para o SnapToCursor.</b> Ative-o { $platform ->
        [mac] nos Ajustes do Sistema
       *[pc] nas Configurações
    } para gravar sua voz. A gravação funciona mesmo sem ele.
rec-mic-missing = <b>Seu microfone não está conectado.</b> Conecte-o ou escolha outro nos Ajustes. A gravação funciona mesmo sem ele.
rec-open-system-settings = Abrir Ajustes do Sistema
rec-not-now = Agora não
# $time is the recording's length, like 0:42.
rec-ask-discard = Descartar { $time }?
rec-ask-restart = Recomeçar { $time }?
rec-ask-back = Jogar fora { $time }?
rec-discard = Descartar
rec-restart = Recomeçar
rec-go-back = Voltar
rec-keep-recording = Continuar gravando
# Keep <key> and </key> around the key's name.
rec-esc-goes-back = <key>Esc</key> volta para escolher a área
rec-stop = Parar
rec-saving = Salvando…
rec-low-disk = Pouco espaço
rec-low-disk-hint = Pouco espaço em disco: para sozinho abaixo de 500 MB
rec-mute = Silenciar microfone
rec-unmute = Ativar microfone
rec-mute-computer-audio = Silenciar áudio do computador
rec-unmute-computer-audio = Ativar áudio do computador
rec-sound = Som
# The pill's Mic button while the take has no mic; pressing it turns the mic on.
rec-mic-off = Microfone desativado · clique para ativar
rec-computer-audio-off = Áudio do computador desativado · clique para ativar
# Shown for a few seconds when a recording starts with a source off.
rec-start-hint-mic = Microfone desativado · clique para ativar
rec-start-hint-computer-audio = Áudio do computador desativado · clique para ativar
rec-start-hint-both = Microfone e áudio do computador desativados
rec-mic-failed = Não foi possível ativar o microfone
rec-computer-audio-failed = Não foi possível ativar o áudio do computador
# $platform is "mac" (System Settings) or "pc" (Windows Settings).
rec-mic-denied-tip = O acesso ao microfone está desativado em { $platform ->
        [mac] Ajustes do Sistema
       *[pc] Configurações do Windows
    }
rec-play = Reproduzir
rec-pause = Pausar
rec-resume = Retomar
# $error is the system's own error text, in English.
rec-save-failed = Não foi possível salvar a gravação: { $error }.
rec-esc-again = Pressione <b>Esc</b> de novo para descartar esta gravação
rec-gif-limit = GIFs ficam abaixo de 30 s; corte para ativar
rec-gif-unavailable = GIFs só podem ser feitos a partir de gravações de tela
rec-gif-hint = GIF: reproduz em qualquer lugar, sem som
# $format is MP4 or WebM.
rec-video-hint = { $format }: pequeno, com som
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
rec-trim-start = Cortar início
rec-trim-end = Cortar fim
# I, S, O and E are keys.
rec-trim-start-hint = Arraste para cortar o início (I ou S: na posição de reprodução)
rec-trim-end-hint = Arraste para cortar o fim (O ou E: na posição de reprodução)
rec-trim-hint = Arraste as pontas ou selecione um trecho para cortar
# Short forms of Small, Medium and Large, on small buttons: one or two letters.
editor-size-s = P
editor-size-m = M
editor-size-l = G
# A sample letter drawn at each text size: one capital letter of your script.
editor-size-sample = A

## The card in the corner after a capture

card-close = Fechar
