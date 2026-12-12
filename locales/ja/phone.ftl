# SnapToCursor: phone page text. English is the source; see docs/translating.md.
# $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.
# $keys is the paste shortcut on that computer, like ⌘V or Ctrl+V.

## Errors

phone-error-unreachable = { $computer ->
        [mac] Mac
       *[pc] PC
    }に接続できません。同じWi-Fiにつながっていて、SnapToCursorが起動しているか確認してください。
phone-error-unpaired = このスマートフォンはペアリングされていません。{ $computer ->
        [mac] Mac
       *[pc] PC
    }のSnapToCursorの設定にあるQRコードをスキャンしてください。
phone-error-request-gone = このリクエストはなくなりました — エージェントが待つのをやめた可能性があります。
phone-error-already-answered = このリクエストにはすでに応答済みです。
phone-error-too-big = ファイルが大きすぎます（上限 1 GB）。
phone-error-wrong-kind = このリクエストには合わない種類のファイルです。
# $status is an HTTP status number.
phone-error-upload-failed = アップロードに失敗しました（エラー { $status }）。もう一度お試しください。
phone-error-not-photo-or-video = 写真またはビデオではありません。
phone-error-pair-too-old = { $computer ->
        [mac] Mac
       *[pc] PC
    }のSnapToCursorが古いため、この方法ではペアリングできません。アップデートするか、その設定にあるQRコードをスキャンしてください。
phone-error-pair-busy = 別のスマートフォンが現在ペアリングを求めているか、このスマートフォンが拒否されたところです。数分後にもう一度お試しいただくか、SnapToCursor の設定にある QR コードを読み取ってください。
phone-error-pair-failed = { $computer ->
        [mac] Mac
       *[pc] PC
    }がリクエストを受け付けられませんでした（エラー { $status }）。もう一度お試しください。

## What happened to a capture on the computer. $app is an app's name, $folder a folder's.

phone-delivery-pasted-into = { $app } にペーストしました
phone-delivery-pasted = 最前面のアプリにペーストしました
phone-delivery-saved-and-copied = { $folder } に保存してコピーしました
phone-delivery-copied = { $computer ->
        [mac] Mac
       *[pc] PC
    }にコピーしました
phone-delivery-copied-not-trusted = { $computer ->
        [mac] Mac
       *[pc] PC
    }にコピーしました。{ $keys } を押してペーストするか、{ $computer ->
        [mac] Mac
       *[pc] PC
    }でアクセシビリティを許可し、ペーストしたい場所をクリックしてから、もう一度「ペースト」をタップしてください。
phone-delivery-copied-locked = { $computer ->
        [mac] Mac
       *[pc] PC
    }にコピーしました。ロックを解除して { $keys } を押すとペーストできます。
phone-delivery-copied-elevated-app = { $computer ->
        [mac] Mac
       *[pc] PC
    }にコピーしました。{ $app } は管理者として実行されているため、そのアプリで自分で { $keys } を押してください。
phone-delivery-copied-elevated = { $computer ->
        [mac] Mac
       *[pc] PC
    }にコピーしました。最前面のアプリは管理者として実行されているため、そのアプリで自分で { $keys } を押してください。
phone-delivery-copied-no-keyboard = { $computer ->
        [mac] Mac
       *[pc] PC
    }にコピーしました。自動でペーストするには、SnapToCursorの設定でキーボードアクセスを許可してください。
phone-delivery-copied-press-keys = { $computer ->
        [mac] Mac
       *[pc] PC
    }にコピーしました。{ $keys } を押してペーストしてください。
phone-delivery-saved-to = { $folder } に保存しました
phone-delivery-saved-to-your-folder = フォルダに保存しました
phone-delivery-failed = { $computer ->
        [mac] Mac
       *[pc] PC
    }に届けられませんでした。

## Main screen

phone-preview-alt = キャプチャのプレビュー
phone-other-tab = SnapToCursorは別のタブで開いています。このタブは閉じてかまいません。
phone-use-this-tab = このタブを使う
# $percent is a whole number.
phone-sending = 送信中… { $percent }%
# While sending waits for the computer to answer again. $pct is a whole number.
phone-sending-waiting = ネットワークを待っています…
phone-sending-waiting-detail = { $pct }%はすでに{ $computer ->
        [mac] Mac
       *[pc] PC
    }に届いています。送信は自動的に続きます。
# When the computer couldn't be reached for 10 minutes and the upload was dropped.
phone-sending-expired = 送信を完了できませんでした
phone-sending-expired-detail = { $computer ->
        [mac] Mac
       *[pc] PC
    }に10分以上接続できませんでした。
phone-send-again = もう一度送信
phone-paste-again = もう一度ペースト
phone-ok = OK
# Above a request when several wait. $count is how many.
phone-request-position = 1 / { $count }
phone-idle-hint = 写真、ビデオ、ファイルを{ $computer ->
        [mac] Mac
       *[pc] PC
    }に送信できます。エージェントからリクエストがあると、ここに表示されます。
phone-shutter-answer = 応答
phone-shutter-retake = 撮り直す
phone-shutter-photo = 写真
phone-shutter-video = ビデオ
phone-shutter-file = ファイル
# Screen reader label for the computer's name in the header. $name is the computer's name.
phone-computer-name-label = { $computer ->
        [mac] Mac
       *[pc] PC
    }：{ $name }
phone-try-again = もう一度試す
# The default save folder's name, when no custom folder is set.
phone-downloads = ダウンロード
phone-sends-to-agent = エージェントに送信
phone-paste-at-cursor = カーソル位置にペースト
phone-paste-on-hint = { $computer ->
        [mac] Mac
       *[pc] PC
    }のカーソルの位置にペーストし、{ $folder } に保存します
phone-paste-off-hint = { $computer ->
        [mac] Mac
       *[pc] PC
    }の { $folder } に保存してコピーするので、すぐにペーストできます
phone-connected = 接続済み
phone-reconnecting = 再接続中…
phone-not-paired = 未ペアリング
phone-take-photo = 写真を撮る
phone-record-video = ビデオを録画
phone-choose-file = ファイルを選択
phone-cancel = キャンセル

## Pairing

phone-something-went-wrong = 問題が発生しました。もう一度お試しください。
# Keep <b> and </b> around the button's name: it shows in bold. "Allow" is the button on the computer.
phone-pair-confirm = SnapToCursorにこのコードが表示されている場合は、{ $computer ->
        [mac] Mac
       *[pc] PC
    }で<b>許可</b>をクリックしてください：
phone-pairing-code = ペアリングコード
phone-paired = ペアリング済み
phone-unpaired-anymore = このスマートフォンのペアリングは解除されています。
phone-unpaired-yet = このスマートフォンはまだペアリングされていません。
phone-pair-denied = { $computer ->
        [mac] Mac
       *[pc] PC
    }がこのスマートフォンを許可しませんでした。
phone-pair-expired = 時間内に{ $computer ->
        [mac] Mac
       *[pc] PC
    }で応答がありませんでした。
phone-ask-again = もう一度リクエスト
phone-ask-to-pair = { $computer ->
        [mac] Mac
       *[pc] PC
    }にペアリングをリクエスト
phone-or-scan = または、{ $computer ->
        [mac] Mac
       *[pc] PC
    }のSnapToCursorの設定にあるQRコードをスキャンしてください。

## A request from an agent

phone-asks-photo = エージェントが写真をリクエストしています
phone-asks-video = エージェントがビデオをリクエストしています
# $seconds is a whole number.
phone-asks-video-seconds = エージェントが約 { $seconds } 秒のビデオをリクエストしています
phone-sent-to-agent = エージェントに送信しました
phone-declined = 辞退しました
phone-dismiss = 閉じる
phone-reason = 理由（任意）
phone-decline = 辞退
phone-keep = 残す

## The "Add to Home Screen" tip. Text in <key>, <share> and <add> is a button's name as the
## phone's browser shows it (Safari on iPhone, Chrome on Android): use the browser's own wording.

phone-install-title = ホーム画面に追加
phone-install-how = 方法
phone-install-how-label = ホーム画面に追加する方法
phone-install-hide = このヒントを隠す
phone-done = 完了
phone-install-ios-1 = Safariで<share>共有</share>をタップします。見つからない場合は<key>···</key>の中にあります
phone-install-ios-2 = <add>ホーム画面に追加</add>をタップします
phone-install-ios-3 = <key>追加</key>をタップし、新しいアイコンからSnapToCursorを開きます
phone-install-ios-note = フルスクリーンで開き、ペアリングも維持されます。
phone-install-android-1 = ブラウザのメニュー<key>⋮</key>を開きます
phone-install-android-2 = <add>インストールしてショートカットを作成</add>をタップします
phone-install-android-3 = <key>ショートカットを作成</key>をタップし、次に<key>追加</key>をタップします
phone-install-android-4 = 確認が表示されたら、<key>ホーム画面に追加</key>をタップします
phone-install-android-note = アイコンからChromeでSnapToCursorが開き、ペアリングも維持されます。
