# SnapToCursor: desktop text. English is the source; see docs/translating.md.

# Settings > Language: the chosen language isn't one SnapToCursor offers.
error-unknown-language = SnapToCursorは「{ $language }」という言語に対応していません。

## Windows

window-settings = SnapToCursor 設定
window-connect-phone = スマートフォンを接続
window-screenshot-editor = SnapToCursor スクリーンショット
window-photo-from-phone = { $device } の写真
window-recording-editor = SnapToCursor 録画

## Tray menu

tray-phone-connected = スマートフォン接続済み
tray-no-phone = スマートフォン未接続
tray-connect-phone = スマートフォンを接続…
tray-settings = 設定…
tray-check-updates = アップデートを確認…
tray-checking-updates = アップデートを確認中…
tray-open-save-folder = 保存フォルダを開く
tray-send-test-request = テストリクエストを送信
# The request the phone shows after "Send test request".
tray-test-request-text = テスト：好きな写真を撮ってください
tray-report-issue = 問題を報告…
tray-request-feature = 機能をリクエスト…
tray-quit = 終了
tray-take-screenshot = スクリーンショットを撮る
tray-show-screenshot-editor = スクリーンショットエディタを表示
# A disabled line when the phone port is taken. $port is a number; settings.json is a file name.
tray-port-in-use = ポート { $port } は使用中です — settings.json で変更してください
tray-agent-port-in-use = エージェントポート { $port } は使用中です — settings.json で変更してください

## Updates

# Menu item. $version is like 0.6.0.
update-menu-install = { $version } にアップデート…（SnapToCursorを再起動）
update-menu-get = { $version } を入手…（ダウンロードページを開く）
update-menu-downloading = アップデートをダウンロード中…
update-menu-restart = 再起動して { $version } にアップデート
update-available-title = SnapToCursor { $version } が利用可能です
# Notification text. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-announce-install = { $menu ->
        [linux] SnapToCursorのメニュー
       *[menubar] メニューバーのメニュー
    }で「{ $version } にアップデート…」を選ぶとインストールできます。
update-announce-get = { $menu ->
        [linux] SnapToCursorのメニュー
       *[menubar] メニューバーのメニュー
    }で「{ $version } を入手…」を選ぶとダウンロードできます。
# Notification on the first launch after an update. $version is like 0.7.0.
update-updated-title = { $version } にアップデートしました
# Notification text on macOS; clicking it opens the release notes.
update-updated-text-mac = 新機能を見る
# Notification text on Windows and Linux. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-updated-text-menu = { $menu ->
        [linux] SnapToCursorのメニュー
       *[menubar] メニューバーのメニュー
    }で新機能を確認できます。
# Menu item (Windows and Linux) after an update; opens the release notes.
update-whats-new = { $version } の新機能
update-failed-title = SnapToCursorをアップデートできませんでした
update-gone = このアップデートは利用できなくなりました。
update-installed-title = SnapToCursor { $version } がインストールされました
update-installed-text = 次回SnapToCursorを開いたときに適用されます。
update-check-timed-out = アップデートの確認がタイムアウトしました。
update-download-timed-out = ダウンロードがタイムアウトしました。
update-not-checked = アップデートは確認されませんでした。
update-confirm-title = SnapToCursorをアップデート
update-confirm-text = エージェントがキャプチャを待っています。それでもアップデートして再起動しますか？
update-and-restart = アップデートして再起動
# Dialog shown after "Check for Updates…". $current is the installed version.
update-found-install = 現在のバージョンは { $current } です。アップデートするとSnapToCursorが再起動します。
update-found-get = 現在のバージョンは { $current } です。ダウンロードページが開きます。
update-get-version = { $version } を入手
update-up-to-date-title = 最新の状態です
update-up-to-date-text = SnapToCursor { $current } は最新バージョンです。
update-check-failed-title = アップデートを確認できませんでした
update-checks-off-dev = 開発ビルドではアップデートの確認はオフです。

## Dialog buttons

dialog-cancel = キャンセル
dialog-later = 後で

## Tray menu: recording

rec-menu-record-screen = 画面を録画
rec-menu-edit-last = 最後のキャプチャを編集
# After Record Screen, below macOS 15.
rec-menu-needs-macos-15 = macOS 15 が必要
# Disabled header while recording. $elapsed is like 1:05.
rec-menu-recording = 録画中 · { $elapsed }
rec-menu-stop = 録画を停止
rec-menu-pause = 一時停止
rec-menu-resume = 再開
rec-menu-mute = マイクをミュート
rec-menu-unmute = マイクのミュートを解除
rec-menu-mic-on = マイクをオンにする
rec-menu-restart = やり直す
rec-menu-discard = 破棄
rec-menu-back = 範囲選択に戻る
# $format is GIF, MP4 or WEBM; $percent is a whole number.
rec-menu-making = { $format } を作成中 · { $percent }%
rec-menu-cancel-export = 書き出しをキャンセル
rec-menu-save-failed = 録画を保存できませんでした
rec-menu-try-again = もう一度試す
rec-menu-open-in-editor = エディタで開く

## Settings: errors and problems. $error is the system's own error text (English).

error-shortcut-in-use = このショートカットは別のアプリで使用されています。
# $platform is "mac" or "other" (Windows, Linux).
error-shortcut-invalid = このショートカットは使用できません。{ $platform ->
        [mac] ⌘、⌃ または ⌥ を押しながらキーを押してください。
       *[other] Ctrl または Alt を押しながらキーを押してください。
    }
# In the menu and Settings when another app held the shortcut at launch. $shortcut is like ⌘⇧2.
problem-shortcut-in-use = スクリーンショットのショートカット { $shortcut } は別のアプリで使用されています
error-screenshots-need-macos-14 = スクリーンショットには macOS 14 Sonoma 以降が必要です。
error-screenshots-unavailable = この環境ではスクリーンショットを利用できません。
error-save-shortcut = ショートカットを保存できませんでした：{ $error }
error-pair-request-closed = このペアリングリクエストは終了しています。スマートフォンからもう一度リクエストしてください。
error-save-name = 名前を保存できませんでした：{ $error }
error-read-status = 状態を読み込めませんでした：{ $error }
error-new-pairing-code = 新しいペアリングコードを作成できませんでした：{ $error }
error-remove-phone = スマートフォンを削除できませんでした：{ $error }
error-save-appearance = 外観を保存できませんでした：{ $error }
error-launch-at-login = ログイン時に開く設定を変更できませんでした：{ $error }
error-save-cleanup = 自動削除の設定を保存できませんでした：{ $error }
error-save-delivery-mode = 送信方法を保存できませんでした：{ $error }
error-save-folder = フォルダを保存できませんでした：{ $error }
error-use-folder = そのフォルダは使用できませんでした：{ $error }
error-choose-folder = フォルダを選択できませんでした：{ $error }
# Settings > phone name. $max is a number.
error-name-too-long = 名前は { $max } 文字以内にしてください

## Pairing requests: what asks to pair (a browser name may follow)

pair-device-android = Androidスマートフォン
pair-device-phone = スマートフォン
pair-device-home-screen = ホーム画面

## Screenshots. $error is the system's own error text (English).

shot-permission-title = 画面収録の許可が必要です
shot-permission-text = スクリーンショットを撮るには、SnapToCursorに画面収録の許可が必要です。
shot-denied-title = スクリーンショットはオフです
shot-denied-text = SnapToCursorのスクリーンショットが拒否されました。もう一度スクリーンショットを撮り、「許可」を選んでください。
shot-open-failed-title = 画像を開けませんでした
shot-nothing-to-edit-title = 編集するスクリーンショットがありません
shot-nothing-to-edit-text = 先にスクリーンショットを撮ってください。
shot-markup-missing = マークアップしたスクリーンショットが届きませんでした。
shot-editor-did-not-open = エディタが開きませんでした：{ $error }
shot-failed-title = スクリーンショットを撮れませんでした
shot-not-editing = 編集中のスクリーンショットはありません。
shot-markup-not-png = マークアップしたスクリーンショットがPNGではありません。
shot-save-failed-because = スクリーンショットを保存できませんでした：{ $error }。
shot-save-failed = スクリーンショットを保存できませんでした。
shot-copy-and-save-failed = スクリーンショットをコピー（{ $copy_error }）も保存もできませんでした：{ $save_error }
shot-copied-not-saved = スクリーンショットをコピーしました（保存はされていません）
shot-saved-not-copied = スクリーンショットを保存しました（コピーはされていません）
shot-copy-failed-because = コピーできませんでした：{ $error }
shot-copied-and-saved = スクリーンショットをコピーして保存しました
shot-image-saved = 画像を保存しました
# $file is a file name, $folder a folder name.
shot-file-in-folder = { $file } は { $folder } にあります。
shot-saved-elsewhere = { $name } の隣に保存できなかったため、{ $folder } に保存しました。
shot-copy-image-failed = 画像をコピーできませんでした：{ $error }
error-something-went-wrong = 問題が発生しました。

## Screen recording. $error and $reason are the system's own error text (English).

rec-save-failed-title = 録画を保存できませんでした
rec-save-failed-because = 録画を保存できませんでした：{ $reason }。
rec-unsupported-macos = 画面録画には macOS 15 Sequoia 以降が必要です。
rec-unsupported-windows = 画面録画には Windows 10 バージョン 2004 以降が必要です。
rec-unsupported-linux = 画面録画には ScreenCast ポータルと、GStreamer の PipeWire および VP8 プラグイン（gstreamer1.0-pipewire、gstreamer1.0-plugins-good）が必要です。
rec-copied-and-saved = 録画をコピーして保存しました
# $folder is a folder name, $file a file name.
rec-copied-and-saved-text = ペーストできます。{ $folder } にも保存しました：{ $file }
rec-copied-not-saved = 録画をコピーしました（保存はされていません）
rec-save-it-failed = 保存できませんでした：{ $error }
rec-saved-not-copied = 録画を保存しました（コピーはされていません）
rec-saved-not-copied-text = { $folder } に保存しました。コピーできませんでした：{ $error }
rec-reopen-failed-title = 録画を開けませんでした
rec-cannot-record-title = 画面を録画できません
rec-gif-only-screen = GIFは画面収録からのみ作成できます
rec-gif-too-long = GIFは30秒未満に限られます。トリミングすると選べます
error-save-microphone = マイクを保存できませんでした：{ $error }
error-recording-open = 録画がすでに開いています
error-recording-still-saving = その録画はまだ保存中です
error-recording-unavailable = 画面録画は利用できません
error-save-setting = 設定を保存できませんでした：{ $error }
# Dialogs from the tray menu while recording. $time is like 0:42.
rec-menu-ask-discard = { $time } を破棄しますか？
rec-menu-ask-restart = { $time } をやり直しますか？
rec-menu-ask-back = { $time } を破棄して範囲選択に戻りますか？
rec-ask-go-back = 戻る

## Notifications

# When an agent asks for a capture and no phone is connected. The agent's prompt shows under it.
notify-agent-asks-photo = エージェントが写真をリクエストしています
notify-agent-asks-video = エージェントがビデオをリクエストしています
notify-agent-asks-file = エージェントがファイルをリクエストしています
notify-agent-asks-screenshot = エージェントがスクリーンショットをリクエストしています
notify-agent-asks-recording = エージェントが画面録画をリクエストしています
notify-phone-paired-title = 新しいスマートフォンをペアリングしました
notify-phone-paired-body = { $label }からこの{ $computer ->
        [mac] Mac
       *[pc] PC
    }に送信できるようになりました。心当たりがない場合は、設定で削除してください。

## The card in the corner after a capture

# $fileManager is Finder, File Explorer or Files: product names, not translated.
card-show-in-folder = クリックして { $fileManager } で表示
# A saved file's folder and name, like "Pictures · Screenshot 2026-12-11.png".
card-place = { $folder } · { $file }
card-shot-copied = スクリーンショットをコピーしました
card-device-fallback = スマートフォン
card-photo-copied = { $device } の写真をコピーしました
card-video-copied = { $device } のビデオをコピーしました
card-photo-copied-not-saved = { $device } の写真をコピーしました（保存はされていません）
card-video-copied-not-saved = { $device } のビデオをコピーしました（保存はされていません）
card-file-copied = { $device } のファイルをコピーしました
card-photo-failed = { $device } の写真をコピーできませんでした
card-video-failed = { $device } のビデオをコピーできませんでした
card-held = 録画中のため貼り付けていません。クリップボードにあります。
card-paste = 貼り付け
card-edit = 編集
card-capture-gone = このキャプチャは利用できなくなりました。
card-paste-not-trusted = ペーストするには SnapToCursor にアクセシビリティのアクセス権が必要です。
card-paste-no-target = ペースト先のアプリがありません。クリップボードにあります。
card-paste-locked = 画面がロックされています。クリップボードにあります。
card-paste-elevated = 前面のアプリが管理者として実行されています。クリップボードにあります。
card-paste-no-keyboard = ペーストのためのキーボードアクセスが許可されていません。
card-paste-not-pasted = ペーストしていません。クリップボードにあります。
# A recording's export on its card. $format is GIF, MP4 or WEBM; $folder a folder name.
rec-card-making = { $format } を作成中…
rec-card-then = 完了後にコピーして { $folder } に保存します
rec-card-copied = { $format } をコピーしました
rec-card-save-as-mp4 = MP4 として保存
