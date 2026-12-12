# SnapToCursor: phone page text. English is the source; see docs/translating.md.
# $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.
# $keys is the paste shortcut on that computer, like ⌘V or Ctrl+V.

## Errors

phone-error-unreachable = Não foi possível acessar seu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Verifique se ele está no mesmo Wi-Fi e se o SnapToCursor está em execução.
phone-error-unpaired = Este celular não está pareado. Escaneie o QR code nos Ajustes do SnapToCursor no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }.
phone-error-request-gone = Este pedido não existe mais — o agente pode ter parado de esperar.
phone-error-already-answered = Este pedido já foi respondido.
phone-error-too-big = Esse arquivo é grande demais (limite de 1 GB).
phone-error-wrong-kind = Esse é o tipo errado de arquivo para este pedido.
# $status is an HTTP status number.
phone-error-upload-failed = O envio falhou (erro { $status }). Tente novamente.
phone-error-not-photo-or-video = Isso não é uma foto nem um vídeo.
phone-error-pair-too-old = O SnapToCursor do seu { $computer ->
        [mac] Mac
       *[pc] PC
    } é antigo demais para parear assim. Atualize-o ou escaneie o QR code nos Ajustes dele.
phone-error-pair-busy = Outro celular está pedindo para parear agora, ou este acabou de ser recusado. Tente novamente em alguns minutos ou escaneie o código QR nos Ajustes do SnapToCursor.
phone-error-pair-failed = Seu { $computer ->
        [mac] Mac
       *[pc] PC
    } não conseguiu receber o pedido (erro { $status }). Tente novamente.

## What happened to a capture on the computer. $app is an app's name, $folder a folder's.

phone-delivery-pasted-into = Colado em { $app }
phone-delivery-pasted = Colado no app em primeiro plano
phone-delivery-saved-and-copied = Salvo em { $folder } e copiado
phone-delivery-copied = Copiado no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }
phone-delivery-copied-not-trusted = Copiado no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Pressione { $keys } para colar ou permita a Acessibilidade no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }, clique onde deve ir e toque em Colar de novo.
phone-delivery-copied-locked = Copiado no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Desbloqueie-o e pressione { $keys } para colar.
phone-delivery-copied-elevated-app = Copiado no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }. { $app } é executado como administrador, então pressione { $keys } nele você mesmo.
phone-delivery-copied-elevated = Copiado no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }. O app em primeiro plano é executado como administrador, então pressione { $keys } nele você mesmo.
phone-delivery-copied-no-keyboard = Copiado no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Permita o acesso ao teclado nos Ajustes do SnapToCursor para que ele cole por você.
phone-delivery-copied-press-keys = Copiado no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Pressione { $keys } para colar.
phone-delivery-saved-to = Salvo em { $folder }
phone-delivery-saved-to-your-folder = Salvo na sua pasta
phone-delivery-failed = Seu { $computer ->
        [mac] Mac
       *[pc] PC
    } não conseguiu entregar.

## Main screen

phone-preview-alt = Prévia da sua captura
phone-other-tab = O SnapToCursor está aberto em outra aba. Você pode fechar esta.
phone-use-this-tab = Usar esta aba
# $percent is a whole number.
phone-sending = Enviando… { $percent }%
# While sending waits for the computer to answer again. $pct is a whole number.
phone-sending-waiting = Aguardando a rede…
phone-sending-waiting-detail = { $pct }% já está no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }. O envio continua sozinho.
# When the computer couldn't be reached for 10 minutes and the upload was dropped.
phone-sending-expired = Não foi possível terminar o envio
phone-sending-expired-detail = Seu { $computer ->
        [mac] Mac
       *[pc] PC
    } ficou inacessível por mais de 10 minutos.
phone-send-again = Enviar de novo
phone-paste-again = Colar de novo
phone-ok = OK
# Above a request when several wait. $count is how many.
phone-request-position = 1 de { $count }
phone-idle-hint = Envie uma foto, um vídeo ou um arquivo para o seu { $computer ->
        [mac] Mac
       *[pc] PC
    }. Quando um agente pedir um, ele aparece aqui.
phone-shutter-answer = Responder
phone-shutter-retake = Refazer
phone-shutter-photo = Foto
phone-shutter-video = Vídeo
phone-shutter-file = Arquivo
# Screen reader label for the computer's name in the header. $name is the computer's name.
phone-computer-name-label = { $computer ->
        [mac] Mac
       *[pc] PC
    }: { $name }
phone-try-again = Tentar novamente
# The default save folder's name, when no custom folder is set.
phone-downloads = Downloads
phone-sends-to-agent = Envia para o agente
phone-paste-at-cursor = Colar no cursor
phone-paste-on-hint = Colado onde está o cursor do seu { $computer ->
        [mac] Mac
       *[pc] PC
    } e salvo em { $folder }
phone-paste-off-hint = Salvo em { $folder } no seu { $computer ->
        [mac] Mac
       *[pc] PC
    } e copiado, pronto para colar
phone-connected = Conectado
phone-reconnecting = Reconectando…
phone-not-paired = Não pareado
phone-take-photo = Tirar foto
phone-record-video = Gravar vídeo
phone-choose-file = Escolher arquivo
phone-cancel = Cancelar

## Pairing

phone-something-went-wrong = Algo deu errado. Tente novamente.
# Keep <b> and </b> around the button's name: it shows in bold. "Allow" is the button on the computer.
phone-pair-confirm = No seu { $computer ->
        [mac] Mac
       *[pc] PC
    }, clique em <b>Permitir</b> se o SnapToCursor mostrar este código:
phone-pairing-code = Código de pareamento
phone-paired = Pareado
phone-unpaired-anymore = Este celular não está mais pareado.
phone-unpaired-yet = Este celular ainda não está pareado.
phone-pair-denied = Seu { $computer ->
        [mac] Mac
       *[pc] PC
    } não permitiu este celular.
phone-pair-expired = Ninguém respondeu a tempo no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }.
phone-ask-again = Pedir de novo
phone-ask-to-pair = Pedir ao seu { $computer ->
        [mac] Mac
       *[pc] PC
    } para parear
phone-or-scan = Ou escaneie o QR code nos Ajustes do SnapToCursor no seu { $computer ->
        [mac] Mac
       *[pc] PC
    }.

## A request from an agent

phone-asks-photo = Um agente pede uma foto
phone-asks-video = Um agente pede um vídeo
# $seconds is a whole number.
phone-asks-video-seconds = Um agente pede um vídeo de cerca de { $seconds } s
phone-sent-to-agent = Enviado ao agente
phone-declined = Recusado
phone-dismiss = Dispensar
phone-reason = Motivo (opcional)
phone-decline = Recusar
phone-keep = Manter

## The "Add to Home Screen" tip. Text in <key>, <share> and <add> is a button's name as the
## phone's browser shows it (Safari on iPhone, Chrome on Android): use the browser's own wording.

phone-install-title = Adicionar à Tela de Início
phone-install-how = Como
phone-install-how-label = Como adicionar à Tela de Início
phone-install-hide = Ocultar esta dica
phone-done = OK
phone-install-ios-1 = Toque em <share>Compartilhar</share> no Safari. Se não aparecer, está em <key>···</key>
phone-install-ios-2 = Toque em <add>Adicionar à Tela de Início</add>
phone-install-ios-3 = Toque em <key>Adicionar</key> e abra o SnapToCursor pelo novo ícone
phone-install-ios-note = Ele abre em tela cheia e continua pareado.
phone-install-android-1 = Abra o menu do navegador <key>⋮</key>
phone-install-android-2 = Toque em <add>Instalar e criar atalho</add>
phone-install-android-3 = Toque em <key>Criar atalho</key> e depois em <key>Adicionar</key>
phone-install-android-4 = Se o celular pedir, toque em <key>Adicionar à tela inicial</key>
phone-install-android-note = O ícone abre o SnapToCursor no Chrome, ainda pareado.
