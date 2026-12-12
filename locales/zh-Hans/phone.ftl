# SnapToCursor: phone page text. English is the source; see docs/translating.md.
# $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.
# $keys is the paste shortcut on that computer, like ⌘V or Ctrl+V.

## Errors

phone-error-unreachable = 无法连接到你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }。请确认它与手机连接的是同一 Wi-Fi，并且 SnapToCursor 正在运行。
phone-error-unpaired = 此手机尚未配对。请扫描你{ $computer ->
        [mac] Mac
       *[pc] PC
    }上 SnapToCursor 设置中的二维码。
phone-error-request-gone = 此请求已不存在 — 智能体可能已不再等待。
phone-error-already-answered = 此请求已经回应过了。
phone-error-too-big = 文件太大（上限 1 GB）。
phone-error-wrong-kind = 此请求不接受这种类型的文件。
# $status is an HTTP status number.
phone-error-upload-failed = 上传失败（错误 { $status }）。请重试。
phone-error-not-photo-or-video = 这不是照片或视频。
phone-error-pair-too-old = 你{ $computer ->
        [mac] Mac
       *[pc] PC
    }上的 SnapToCursor 版本太旧，无法以这种方式配对。请更新它，或扫描其设置中的二维码。
phone-error-pair-busy = 另一部手机正在请求配对，或这部手机刚被拒绝。请过几分钟再试，或扫描 SnapToCursor 设置中的二维码。
phone-error-pair-failed = 你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }无法接受此请求（错误 { $status }）。请重试。

## What happened to a capture on the computer. $app is an app's name, $folder a folder's.

phone-delivery-pasted-into = 已粘贴到 { $app }
phone-delivery-pasted = 已粘贴到前台应用
phone-delivery-saved-and-copied = 已保存到 { $folder } 并已复制
phone-delivery-copied = 已在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上复制
phone-delivery-copied-not-trusted = 已在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上复制。按 { $keys } 粘贴，或在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上允许辅助功能，点击要粘贴的位置，然后轻点“再次粘贴”。
phone-delivery-copied-locked = 已在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上复制。请解锁后按 { $keys } 粘贴。
phone-delivery-copied-elevated-app = 已在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上复制。{ $app } 以管理员身份运行，请在其中自行按 { $keys }。
phone-delivery-copied-elevated = 已在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上复制。前台应用以管理员身份运行，请在其中自行按 { $keys }。
phone-delivery-copied-no-keyboard = 已在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上复制。在 SnapToCursor 的设置中允许键盘访问，即可自动粘贴。
phone-delivery-copied-press-keys = 已在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上复制。按 { $keys } 粘贴。
phone-delivery-saved-to = 已保存到 { $folder }
phone-delivery-saved-to-your-folder = 已保存到你的文件夹
phone-delivery-failed = 你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }无法接收。

## Main screen

phone-preview-alt = 捕获内容预览
phone-other-tab = SnapToCursor 已在另一个标签页中打开。你可以关闭此标签页。
phone-use-this-tab = 使用此标签页
# $percent is a whole number.
phone-sending = 正在发送… { $percent }%
# While sending waits for the computer to answer again. $pct is a whole number.
phone-sending-waiting = 正在等待网络…
phone-sending-waiting-detail = 已有 { $pct }% 在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上。发送会自动继续。
# When the computer couldn't be reached for 10 minutes and the upload was dropped.
phone-sending-expired = 未能完成发送
phone-sending-expired-detail = 你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }已超过 10 分钟无法连接。
phone-send-again = 重新发送
phone-paste-again = 再次粘贴
phone-ok = 好
# Above a request when several wait. $count is how many.
phone-request-position = 第 1 个，共 { $count } 个
phone-idle-hint = 向你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }发送照片、视频或文件。智能体请求时，请求会显示在这里。
phone-shutter-answer = 回应
phone-shutter-retake = 重拍
phone-shutter-photo = 照片
phone-shutter-video = 视频
phone-shutter-file = 文件
# Screen reader label for the computer's name in the header. $name is the computer's name.
phone-computer-name-label = { $computer ->
        [mac] Mac
       *[pc] PC
    }：{ $name }
phone-try-again = 重试
# The default save folder's name, when no custom folder is set.
phone-downloads = 下载
phone-sends-to-agent = 发送给智能体
phone-paste-at-cursor = 粘贴到光标处
phone-paste-on-hint = 粘贴到你{ $computer ->
        [mac] Mac
       *[pc] PC
    }上光标所在的位置，并保存到 { $folder }
phone-paste-off-hint = 保存到你{ $computer ->
        [mac] Mac
       *[pc] PC
    }上的 { $folder } 并复制，可直接粘贴
phone-connected = 已连接
phone-reconnecting = 正在重新连接…
phone-not-paired = 未配对
phone-take-photo = 拍照
phone-record-video = 录制视频
phone-choose-file = 选择文件
phone-cancel = 取消

## Pairing

phone-something-went-wrong = 出了点问题。请重试。
# Keep <b> and </b> around the button's name: it shows in bold. "Allow" is the button on the computer.
phone-pair-confirm = 如果 SnapToCursor 显示以下配对码，请在你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上点击<b>允许</b>：
phone-pairing-code = 配对码
phone-paired = 已配对
phone-unpaired-anymore = 此手机已不再配对。
phone-unpaired-yet = 此手机尚未配对。
phone-pair-denied = 你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }未允许此手机。
phone-pair-expired = 你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }上无人及时回应。
phone-ask-again = 再次请求
phone-ask-to-pair = 请求与你的{ $computer ->
        [mac] Mac
       *[pc] PC
    }配对
phone-or-scan = 或扫描你{ $computer ->
        [mac] Mac
       *[pc] PC
    }上 SnapToCursor 设置中的二维码。

## A request from an agent

phone-asks-photo = 有智能体请求一张照片
phone-asks-video = 有智能体请求一段视频
# $seconds is a whole number.
phone-asks-video-seconds = 有智能体请求一段约 { $seconds } 秒的视频
phone-sent-to-agent = 已发送给智能体
phone-declined = 已拒绝
phone-dismiss = 关闭
phone-reason = 原因（可选）
phone-decline = 拒绝
phone-keep = 保留

## The "Add to Home Screen" tip. Text in <key>, <share> and <add> is a button's name as the
## phone's browser shows it (Safari on iPhone, Chrome on Android): use the browser's own wording.

phone-install-title = 添加到主屏幕
phone-install-how = 方法
phone-install-how-label = 如何添加到主屏幕
phone-install-hide = 隐藏此提示
phone-done = 完成
phone-install-ios-1 = 在 Safari 中轻点<share>共享</share>。如果看不到，它在<key>···</key>下
phone-install-ios-2 = 轻点<add>添加到主屏幕</add>
phone-install-ios-3 = 轻点<key>添加</key>，然后从新图标打开 SnapToCursor
phone-install-ios-note = 它会全屏打开，并保持配对状态。
phone-install-android-1 = 打开浏览器菜单<key>⋮</key>
phone-install-android-2 = 轻点<add>安装并创建快捷方式</add>
phone-install-android-3 = 轻点<key>创建快捷方式</key>，然后轻点<key>添加</key>
phone-install-android-4 = 如果手机询问，请轻点<key>添加到主屏幕</key>
phone-install-android-note = 它的图标会在 Chrome 中打开 SnapToCursor，并保持配对状态。
