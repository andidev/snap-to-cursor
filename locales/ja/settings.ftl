# SnapToCursor: settings text. English is the source; see docs/translating.md.

## General

settings-language = 言語
# The first choice: follow the computer's language. $name is that language's own name, like English or Deutsch.
settings-language-system = システム（{ $name }）

## Shared pieces. $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.

settings-scan-title = スマートフォンのカメラでスキャン
settings-scan-open-from-home = または、スマートフォンのホーム画面からSnapToCursorを開きます。
settings-scan-add-to-home = 次に、ページをホーム画面に追加すると、ワンタップで開けます。
settings-pair-request-label = スマートフォンをペアリングしますか？
# Keep <b> and </b>: the question shows in bold. $device is the phone's kind, like "Android phone".
settings-pair-request = <b>スマートフォンをペアリングしますか？</b> { $device } がこの{ $computer ->
        [mac] Mac
       *[pc] PC
    }にキャプチャを送信しようとしています。スマートフォンに次のコードが表示されている場合のみ許可してください：
settings-pairing-code = ペアリングコード
settings-pairing-qr = ペアリング用QRコード
settings-allow = 許可
settings-deny = 拒否
settings-agent-waiting-label = エージェントが待機中
# $kind is what the agent asked for.
settings-agent-wants = エージェントが{ $kind ->
        [photo] 写真
        [video] ビデオ
       *[file] ファイル
    }をリクエストしています
settings-not-checked = 未確認
settings-checked-just-now = たった今確認
settings-checked-minutes-ago = { $count ->
        [one] { $count } 分前に確認
       *[other] { $count } 分前に確認
    }
settings-checked-hours-ago = { $count ->
        [one] { $count } 時間前に確認
       *[other] { $count } 時間前に確認
    }
settings-checked-days-ago = { $count ->
        [one] { $count } 日前に確認
       *[other] { $count } 日前に確認
    }

## Connect a phone window (and the Phone section of Settings)

# $error is the system's own error text, in English.
settings-error-read-status = 状態を読み込めませんでした：{ $error }
settings-loading = 読み込み中…
settings-copied = コピーしました
settings-copy-link = リンクをコピー
settings-no-network = ネットワークアドレスが見つかりません。この{ $computer ->
        [mac] Mac
       *[pc] PC
    }をWi-Fiに接続してください。
settings-phone-connected = スマートフォン接続済み
settings-no-phone-connected = スマートフォン未接続
settings-phone-off = スマートフォンからこの{ $computer ->
        [mac] Mac
       *[pc] PC
    }に写真やビデオを送信します。
settings-connect-phone = スマートフォンを接続…
settings-phone-firewall = SnapToCursor によるネットワークの使用を許可するか Windows が尋ねます。「プライベート ネットワーク」にチェックを入れたまま「アクセスを許可する」をクリックしてください。
settings-try-again = もう一度試す
settings-pasting-allowed = ペースト許可済み
settings-allow-pasting = ペーストを許可
settings-allow-pasting-detail = アクセシビリティでSnapToCursorをオンにすると、写真がカーソルの位置にペーストされます。
# A button that opens System Settings.
settings-allow-ellipsis = 許可…

## Settings window

settings-group-update = アップデート
settings-group-phone = スマートフォン
settings-tab-capture = キャプチャ
settings-sections = 設定のセクション
settings-group-saving = 保存
settings-group-screenshots = スクリーンショット
settings-group-recordings = 画面録画
settings-group-agents = エージェント
settings-group-permissions = 許可
settings-group-general = 一般
settings-open-settings = 設定を開く
settings-ask-again = もう一度確認
settings-warn-network-public = このWi-Fiはパブリックに設定されているため、Windows ファイアウォールがスマートフォンを遮断します。プライベートに設定してください。
settings-warn-keyboard-off = キーボードアクセスがオフのため、SnapToCursorはアプリにペーストできません。
settings-warn-accessibility-off = アクセシビリティがオフのため、SnapToCursorはアプリにペーストできません。
settings-warn-screen-recording-off = 画面収録がオフのため、SnapToCursorはスクリーンショットを撮れません。
settings-warn-notifications-off = 通知がオフのため、エージェントがキャプチャをリクエストしても知らされません。
settings-tray-missing = お使いのデスクトップでは、トップバーにSnapToCursorのアイコンを表示できません。GNOMEでは AppIndicator 拡張機能をオンにしてください。メニューの項目はすべてここにもあります。

# $version is a version number, like 0.5.0.
settings-version = バージョン { $version }
settings-checking = 確認中…
settings-check-failed = GitHubに接続できませんでした。もう一度お試しください。
# $checked is one of the settings-checked-* or settings-not-checked messages.
settings-update-schedule = { $checked } · 6時間ごとに確認
settings-check-now = 今すぐ確認
settings-downloading-update = アップデートをダウンロード中…
settings-update-available = SnapToCursor { $version } が利用可能です
settings-update-opens-download-page = ダウンロードページが開きます。
settings-update-restarts = インストールするとSnapToCursorが再起動します。
settings-update-get = { $version } を入手
settings-update-to = { $version } にアップデート
settings-update-restart = 再起動してアップデート
settings-update-auto = アップデートを自動でインストール
settings-update-auto-help = アップデートはバックグラウンドでダウンロードされ、コンピュータから離れているとき、ログイン後、またはスリープ解除時にインストールされます。
settings-footer-version = SnapToCursor { $version }

settings-hide = 隠す
settings-show = 表示
settings-name-on-phone = スマートフォンでの名前
settings-name-on-phone-detail = ホーム画面でこの{ $computer ->
        [mac] Mac
       *[pc] PC
    }を見分けるための名前です。短い名前が最適です。名前を変更するにはアイコンを追加し直してください。
settings-paste-at-cursor = カーソル位置にペースト
settings-paste-at-cursor-detail = スマートフォンから送ったものもカーソルの位置にペーストします。
settings-paste-at-cursor-detail-windows = スマートフォンから送ったものもカーソルの位置にペーストします。管理者として実行中のアプリには届かないため、そのアプリでは自分で Ctrl+V を押してください。

settings-capture-card = キャプチャのたびにカードを表示
settings-capture-card-detail = 通知の代わりに表示します。クリックするとファイルが見つかります。

settings-save-folder = 保存フォルダ
settings-save-folder-detail = スクリーンショット、録画、スマートフォンから送ったもの。どれもコピーもされるので、すぐにペーストできます。
# The default save folder's name, when no folder is chosen.
settings-downloads = ダウンロード
settings-show-in-finder = Finderに表示
settings-show-in-explorer = エクスプローラーで表示
settings-show-in-file-manager = ファイルマネージャーで表示
settings-change-folder = 変更…
settings-cleanup = 古いキャプチャを削除
settings-cleanup-detail = SnapToCursorが保存したものだけが対象です。フォルダ内のほかのファイルには触れません。
# <field></field> is where the number box goes. $count is the number in it.
settings-cleanup-after = { $count ->
        [one] <field></field> 日後
       *[other] <field></field> 日後
    }
settings-cleanup-days-label = キャプチャを保持する日数

settings-shortcut = ショートカット
settings-screenshots-need-macos-14 = スクリーンショットには macOS 14 Sonoma 以降が必要です。
settings-screenshots-need-desktop = スクリーンショットにはデスクトップセッションが必要です。
settings-format = フォーマット
settings-start-recording = 録画の開始
# "T" is the key that switches the choice in the area picker; keep it as T.
settings-start-recording-detail = 範囲選択中は T で切り替え
settings-start-now = すぐに
settings-start-countdown-seconds = { $seconds } 秒のカウントダウン後
settings-start-key = キーを押したとき
settings-computer-audio = コンピュータの音声
settings-computer-audio-detail = マイクではなく、アプリからの音
settings-microphone = マイク
settings-microphone-denied = マイクへのアクセスがオフのため、録画に声は入りません。
settings-off = オフ
settings-default-microphone = デフォルトのマイク
settings-show-clicks = クリックを表示
settings-show-clicks-detail = クリックした場所にリングを描いてビデオに残します。エージェントには常にクリックがテキストで渡されます。
settings-recordings-need-windows = 画面録画には Windows 10 バージョン 2004 以降が必要です。
settings-recordings-need-macos-15 = 画面録画には macOS 15 Sequoia 以降が必要です。
# Package names in parentheses stay as they are.
settings-recordings-need-linux = 画面録画には ScreenCast ポータルと、GStreamer の PipeWire および VP8 プラグイン（gstreamer1.0-pipewire、gstreamer1.0-plugins-good）が必要です。

# Claude Code is a product name: don't translate it.
settings-claude-code = Claude Code
settings-claude-code-detail = ターミナルのコマンド1つでSnapToCursorを追加します
settings-copy-command = コマンドをコピー
# Cursor is a product name: don't translate it.
settings-other-apps = Cursor とその他のアプリ
settings-show-config = 設定を表示 ›
settings-hide-config = 設定を隠す
settings-http-config = HTTP 設定
settings-copy-http-config = HTTP 設定をコピー
settings-stdio-config = stdio 設定
settings-copy-stdio-config = stdio 設定をコピー
settings-stdio-detail = コマンドを起動するだけのツールは stdio 形式を使います。SnapToCursorが起動していなければ起動します。

settings-keyboard-access = キーボードアクセス
settings-keyboard-refused = デスクトップで許可されませんでした。もう一度確認するか、キャプチャのたびに自分で Ctrl+V を押してください。
settings-allowed = 許可済み
settings-not-allowed = 未許可
settings-not-asked = 未確認
settings-accessibility = アクセシビリティ
settings-accessibility-after-update = SnapToCursorをアップデートした後、もう一度許可が必要になる場合があります。
settings-notifications = 通知
settings-screen-recording = 画面収録
# "Mic" is the microphone button in the recording controls.
settings-microphone-not-asked = 初めてマイクをオンにしたときに確認されます

settings-appearance = 外観
settings-appearance-detail = 設定とエディタ。ツールバーは常に黒です
settings-appearance-system = システム
settings-appearance-light = ライト
settings-appearance-dark = ダーク
settings-open-at-login = ログイン時に開く
settings-unpair-confirm = すべてのスマートフォンのペアリングを解除しますか？新しいコードが作成され、ペアリング済みのスマートフォンはすべて使えなくなります。
settings-confirm = 確認
settings-cancel = キャンセル
# $date is a short date like "12 Dec"; $when is "now" or "5 minutes ago".
settings-phones = スマートフォン
settings-phones-paired = { $count ->
    [one] { $count } 台のスマートフォンをペアリング済み
   *[other] { $count } 台のスマートフォンをペアリング済み
}
settings-connect-another-phone = 別のスマートフォンを接続…
settings-permissions-all-allowed = すべて許可済み
settings-show-all = すべて表示 ›
settings-show-less = 表示を減らす
settings-phone-paired = { $date }にペアリング
settings-phone-moved-over = { $date }に移行
settings-phone-seen = 最終確認：{ $when }
settings-phone-remove = 削除
# Spoken name of a phone's Remove button; $label is the phone.
settings-phone-remove-label = { $label }を削除
settings-remove-note = スマートフォンを削除すると、新しいQRコードが作成されます。ほかのスマートフォンはそのまま使えます。
settings-unpair-all = すべて解除…
settings-report-issue = 問題を報告
settings-request-feature = 機能をリクエスト

## Screenshot editor and picker. Key names (⌘, ⇧, Esc, Enter, Space, Tab) stay as they are.

# $keys is the shortcut, like ⌘⇧1.
editor-shortcut-label = ショートカット { $keys }
editor-type-shortcut = ショートカットを入力…
editor-done = 完了
editor-done-saves-to = コピーして { $folder } に保存します
# $status is an HTTP status number.
editor-load-failed = スクリーンショットを読み込めませんでした（{ $status }）。
# Keep <b> and </b> around the gestures: they show in bold.
editor-start-hint = <b>ドラッグ：</b>矢印 · <b>ダブルクリック：</b>テキスト
editor-esc-again = もう一度 <b>Esc</b> を押すと、このスクリーンショットとマークを破棄します
editor-drag-to-bend = ドラッグして曲げる
editor-color-red = 赤
editor-color-yellow = 黄
editor-color-blue = 青
editor-color-green = 緑
editor-color-black = 黒
editor-color-white = 白
editor-size-small = 小
editor-size-medium = 中
editor-size-large = 大
# $size is a size's name; $keys is the modifier keys, like ⌘⇧. > and < are keys too.
editor-size-hint = { $size }（{ $keys }> 大きく、{ $keys }< 小さく）
editor-hide-blur = ぼかし
editor-hide-blur-hint = ぼかし：下の内容を使わずに作った偽のぼかし文字なので、元に戻せません
editor-hide-erase = 消去
editor-hide-erase-hint = 消去：周囲の色で塗りつぶし、何もなかったように見せます
editor-hide-box = ボックス
editor-hide-box-hint = ボックス：塗りつぶしの四角形で、意図的に隠したことがわかります
editor-fill-none = 塗りなし
editor-fill-none-hint = 塗りなし：枠線だけです
editor-fill-tint = 薄塗り
editor-fill-tint-hint = 薄塗り：四角形の色を半透明で塗るので、下の内容も見えます
editor-fill-solid = 塗りつぶし
editor-fill-solid-hint = 塗りつぶし：四角形の色を不透明で塗るので、下の内容は隠れます
editor-fill-spotlight = スポットライト
editor-fill-spotlight-hint = スポットライト：四角形の外側をすべて暗くして、内側を目立たせます
editor-step-numbers = 数字: 1, 2, 3
editor-step-letters = 文字: A, B, C
editor-heads-end = 終点に矢印
editor-heads-both = 両端に矢印
editor-heads-none = 矢印なし（線）
editor-flip = 向きを反転
editor-mark = マーク
# $count is how many marks are selected (always 2 or more).
editor-marks = { $count } 個のマーク
editor-delete = 削除
editor-delete-all = すべて削除
editor-discard = 破棄
editor-discard-ask = 破棄しますか？
editor-undo = 取り消す
editor-redo = やり直す
editor-tool-arrow = 矢印
editor-tool-rectangle = 四角形
editor-tool-text = テキスト
editor-tool-step = ステップ
editor-tool-step-hint = ステップ: クリックするたびに次の番号を追加します。選択したステップで 1 か A を選べます
editor-tool-pencil = 鉛筆
editor-tool-marker = マーカー
editor-tool-marker-hint = マーカー：ドラッグで強調。⇧ を押しながらで直線
editor-tool-hide = 隠す
editor-tool-hide-hint = 隠す：完全に覆います。下の内容は残らないため、元に戻せません
editor-tool-crop = 切り抜き
editor-tool-crop-hint = 切り抜き：スクリーンショットを必要な部分だけにします。完了するまで何も失われないので、あとで広げ直せます
editor-crop-reset = リセット
editor-crop-cancel = キャンセル
editor-crop-apply = 切り抜く
editor-crop-snap = 境界にスナップ
editor-crop-snap-on-hint = 境界にスナップ：オン。{ $keys } を押しながらドラッグすると自由に動かせます
editor-crop-snap-off-hint = 境界にスナップ：オフ
editor-crop-snap-free = { $key } で自由に
editor-crop-size = { $w } × { $h }

## Area picker (screenshots and recordings)

# Next to the mouse. Keep <b> and </b> around the gestures. $target: "window" when over a window, else "screen".
# $then: "records" when the pick starts a recording, else "nothing".
picker-hint = <b>クリック：</b>{ $target ->
        [window] このウインドウ
       *[screen] 画面全体
    } · <b>ドラッグ：</b>範囲{ $then ->
        [records] {" "}· その後録画
       *[nothing] {""}
    }
# Under the hint. $key is the skip-editor key as this OS writes it (⌘ on the Mac, Alt elsewhere). Keep <b> and </b> around it.
picker-skip-hint = <b>{ $key }：</b>エディタを開かない
picker-window-only-hint = <b>{ $key }+クリック：</b>このウインドウだけ（上に重なるものは映らない）
picker-window-only-held = クリックでこのウインドウだけを録画（上に重なるものは映らない）
# Shown instead while that key is down. $then: "records" when the pick starts a recording, else "nothing".
picker-skip-held = { $then ->
        [records] 離すと録画、その後エディタなし
       *[nothing] 離すとコピー、エディタなし
    }
picker-start-now = すぐに
# $seconds is a whole number.
picker-start-countdown = { $seconds } 秒
picker-start-key = キーを押したとき
picker-start-now-hint = 選んだらすぐに録画します（クリック：先にカウントダウン）
picker-start-countdown-hint = 録画前に { $seconds } 秒カウントダウンします。どのキーでもキャンセル（長さは設定で変更。クリック：キーで開始）
picker-start-key-hint = 選んだ後に待機します。どのキーでも開始、Esc でキャンセル（クリック：すぐに録画）
# $start is one of the picker-start-* labels.
picker-start-label = 開始：{ $start }
# A tooltip with its key. $text is the tooltip, $key the key, like M.
picker-with-key = { $text }（{ $key }）
picker-mic = マイク
picker-mic-denied = マイクが許可されていません。システム設定でSnapToCursorを許可するか、マイクをオフにしてください
picker-mic-missing = マイクが接続されていません · マイクなしで録画します
picker-mic-on = マイク オン（クリックでオフ）
picker-mic-off = マイク オフ（クリックでオン）
picker-computer-audio = コンピュータの音声
picker-computer-audio-on = コンピュータの音声 オン：通話相手の声などアプリの音を録音（クリックでオフ）
picker-computer-audio-off = コンピュータの音声 オフ：クリックすると通話相手の声などアプリの音を録音
picker-show-clicks = クリックを表示
picker-show-clicks-hint = クリックを表示：クリックした場所にリングを描いてビデオに残します。エージェントには常にクリックがテキストで渡されます。
# $mode is Photo or Video as translated; $keys its shortcut. P and V are keys.
picker-mode-hint-keys = { $mode }（{ $keys }。P または V で切り替え）
picker-mode-hint = { $mode }（P または V で切り替え）
picker-take = 撮影
picker-photo = 写真
picker-video = ビデオ
picker-full-screen = 画面全体
picker-full-screen-hint = 画面全体を撮影（F）
picker-cancel = キャンセル
picker-cancel-hint = キャンセル（Esc）

## Recording: the area before it starts, the pill while it records, and the video editor

rec-area-hint = · ドラッグで移動、角でサイズ変更
# A window with no title.
rec-window = ウインドウ
rec-whole-screen = 画面全体
rec-follows-window = · ウインドウに追従
rec-follows-window-area = · ウインドウに追従 · ドラッグするか角を動かして範囲を指定
rec-start-recording = 録画を開始
rec-any-key-starts = どのキーでも開始 · Esc でキャンセル
rec-keys-elsewhere = キー入力が別のアプリに送られています · ここをクリック
# Short for microphone, on a small button.
rec-mic = マイク
rec-record = 録画
rec-record-hint = 録画（Enter）
# $error is the system's own error text, in English.
rec-start-failed = 録画を開始できませんでした：{ $error }
# Keep <b> and </b>. $platform is "mac" (System Settings) or "pc" (Settings).
rec-mic-denied = <b>SnapToCursorのマイクがオフです。</b>声を録音するには{ $platform ->
        [mac] システム設定
       *[pc] 設定
    }でオンにしてください。マイクがなくても録画はできます。
rec-mic-missing = <b>マイクが接続されていません。</b>接続するか、設定で別のマイクを選んでください。マイクなしでも録画できます。
rec-open-system-settings = システム設定を開く
rec-not-now = 今はしない
# $time is the recording's length, like 0:42.
rec-ask-discard = { $time } を破棄しますか？
rec-ask-restart = { $time } をやり直しますか？
rec-ask-back = { $time } を破棄しますか？
rec-discard = 破棄
rec-restart = やり直す
rec-go-back = 戻る
rec-keep-recording = 録画を続ける
# Keep <key> and </key> around the key's name.
rec-esc-goes-back = <key>Esc</key> で範囲の選択に戻る
rec-stop = 停止
rec-saving = 保存中…
rec-low-disk = 容量不足
rec-low-disk-hint = ディスクの空き容量が不足しています：500 MB を下回ると自動的に停止します
rec-mute = マイクをミュート
rec-unmute = マイクのミュートを解除
rec-mute-computer-audio = コンピュータの音声をミュート
rec-unmute-computer-audio = コンピュータの音声のミュートを解除
rec-sound = 音声
# The pill's Mic button while the take has no mic; pressing it turns the mic on.
rec-mic-off = マイクはオフ · クリックでオン
rec-computer-audio-off = コンピュータの音声はオフ · クリックでオン
# Shown for a few seconds when a recording starts with a source off.
rec-start-hint-mic = マイクはオフ · クリックでオン
rec-start-hint-computer-audio = コンピュータの音声はオフ · クリックでオン
rec-start-hint-both = マイクとコンピュータの音声はオフ
rec-mic-failed = マイクをオンにできませんでした
rec-computer-audio-failed = コンピュータの音声をオンにできませんでした
# $platform is "mac" (System Settings) or "pc" (Windows Settings).
rec-mic-denied-tip = マイクへのアクセスがオフです：{ $platform ->
        [mac] システム設定
       *[pc] Windowsの設定
    }
rec-play = 再生
rec-pause = 一時停止
rec-resume = 再開
# $error is the system's own error text, in English.
rec-save-failed = 録画を保存できませんでした：{ $error }。
rec-esc-again = もう一度 <b>Esc</b> を押すと、この録画を破棄します
rec-gif-limit = GIFは30秒未満に限られます。トリミングすると選べます
rec-gif-unavailable = GIFは画面収録からのみ作成できます
rec-gif-hint = GIF：どこでも再生でき、音声なし
# $format is MP4 or WebM.
rec-video-hint = { $format }：小さく、音声あり
# The file size estimate. $kb (under 1000), $mb (under 1000) and $gb are numbers.
rec-estimate-kb = ≈ { $kb } KB
rec-estimate-mb = ≈ { NUMBER($mb, minimumFractionDigits: 1, maximumFractionDigits: 1) } MB
rec-estimate-mb-whole = ≈ { $mb } MB
rec-estimate-gb = ≈ { NUMBER($gb, minimumFractionDigits: 1, maximumFractionDigits: 1) } GB
# The kept length: "15.5 s", "1 min 23.5 s", "1 h 23 min 1.3 s". $seconds has one decimal and
# is under 60; $minutes is under 60.
rec-kept-seconds = { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } 秒
rec-kept-minutes = { $minutes } 分 { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } 秒
rec-kept-hours = { $hours } 時間 { $minutes } 分 { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } 秒
# $total is the whole recording's length, like 0:21.4.
rec-of-total = / { $total }
rec-trim-start = 開始点をトリミング
rec-trim-end = 終了点をトリミング
# I, S, O and E are keys.
rec-trim-start-hint = ドラッグして開始点をトリミング（I または S：再生ヘッドの位置で）
rec-trim-end-hint = ドラッグして終了点をトリミング（O または E：再生ヘッドの位置で）
rec-trim-hint = 両端をドラッグするか、範囲を選択してトリミング
# Short forms of Small, Medium and Large, on small buttons: one or two letters.
editor-size-s = 小
editor-size-m = 中
editor-size-l = 大
# A sample letter drawn at each text size: one capital letter of your script.
editor-size-sample = あ

## The card in the corner after a capture

card-close = 閉じる
