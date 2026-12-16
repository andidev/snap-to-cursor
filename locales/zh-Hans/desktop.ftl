# SnapToCursor: desktop text. English is the source; see docs/translating.md.

# Settings > Language: the chosen language isn't one SnapToCursor offers.
error-unknown-language = SnapToCursor 不提供“{ $language }”语言。

## Windows

window-settings = SnapToCursor 设置
window-connect-phone = 连接手机
window-screenshot-editor = SnapToCursor 截图
window-photo-from-phone = 来自{ $device }的照片
window-recording-editor = SnapToCursor 录屏

## Tray menu

tray-phone-connected = 手机已连接
tray-no-phone = 未连接手机
tray-connect-phone = 连接手机…
tray-settings = 设置…
tray-check-updates = 检查更新…
tray-checking-updates = 正在检查更新…
tray-open-save-folder = 打开保存文件夹
tray-send-test-request = 发送测试请求
# The request the phone shows after "Send test request".
tray-test-request-text = 测试：随便拍一张照片
tray-report-issue = 报告问题…
tray-request-feature = 请求新功能…
tray-quit = 退出
tray-take-screenshot = 截图
tray-show-screenshot-editor = 显示截图编辑器
# A disabled line when the phone port is taken. $port is a number; settings.json is a file name.
tray-port-in-use = 端口 { $port } 已被占用 — 请在 settings.json 中更改
tray-agent-port-in-use = 智能体端口 { $port } 已被占用 — 请在 settings.json 中更改

## Updates

# Menu item. $version is like 0.6.0.
update-menu-install = 更新到 { $version }…（将重启 SnapToCursor）
update-menu-get = 获取 { $version }…（将打开下载页面）
update-menu-downloading = 正在下载更新…
update-menu-restart = 重新启动以更新到 { $version }
update-available-title = SnapToCursor { $version } 已推出
# Notification text. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-announce-install = 在{ $menu ->
        [linux] SnapToCursor 的菜单
       *[menubar] 菜单栏菜单
    }中选择“更新到 { $version }…”即可安装。
update-announce-get = 在{ $menu ->
        [linux] SnapToCursor 的菜单
       *[menubar] 菜单栏菜单
    }中选择“获取 { $version }…”即可下载。
# Notification on the first launch after an update. $version is like 0.7.0.
update-updated-title = 已更新到 { $version }
# Notification text on macOS; clicking it opens the release notes.
update-updated-text-mac = 查看新功能
# Notification text on Windows and Linux. $menu is "linux" (SnapToCursor's own menu) or "menubar".
update-updated-text-menu = 在{ $menu ->
        [linux] SnapToCursor 的菜单
       *[menubar] 菜单栏菜单
    }中查看新功能。
# Menu item (Windows and Linux) after an update; opens the release notes.
update-whats-new = { $version } 的新功能
update-failed-title = SnapToCursor 无法更新
update-gone = 该更新已不再可用。
update-installed-title = SnapToCursor { $version } 已安装
update-installed-text = 下次打开 SnapToCursor 时生效。
update-check-timed-out = 检查更新超时。
update-download-timed-out = 下载超时。
update-not-checked = 尚未检查更新。
update-confirm-title = 更新 SnapToCursor
update-confirm-text = 有智能体正在等待捕获内容。仍要更新并重启吗？
update-and-restart = 更新并重启
# Dialog shown after "Check for Updates…". $current is the installed version.
update-found-install = 你当前的版本是 { $current }。更新会重启 SnapToCursor。
update-found-get = 你当前的版本是 { $current }。这将打开下载页面。
update-get-version = 获取 { $version }
update-up-to-date-title = 已是最新版本
update-up-to-date-text = SnapToCursor { $current } 是最新版本。
update-check-failed-title = 无法检查更新
update-checks-off-dev = 开发版本中已关闭更新检查。

## Dialog buttons

dialog-cancel = 取消
dialog-later = 稍后

## Tray menu: recording

rec-menu-record-screen = 录制屏幕
rec-menu-edit-last = 编辑上次捕获内容
# After Record Screen, below macOS 15.
rec-menu-needs-macos-15 = 需要 macOS 15
# Disabled header while recording. $elapsed is like 1:05.
rec-menu-recording = 正在录制 · { $elapsed }
rec-menu-stop = 停止录制
rec-menu-pause = 暂停
rec-menu-resume = 继续
rec-menu-mute = 麦克风静音
rec-menu-unmute = 取消麦克风静音
rec-menu-mic-on = 打开麦克风
rec-menu-restart = 重新开始
rec-menu-discard = 丢弃
rec-menu-back = 返回区域选择
# $format is GIF, MP4 or WEBM; $percent is a whole number.
rec-menu-making = 正在生成 { $format } · { $percent }%
rec-menu-cancel-export = 取消导出
rec-menu-save-failed = 无法保存录屏
rec-menu-try-again = 重试
rec-menu-open-in-editor = 在编辑器中打开

## Settings: errors and problems. $error is the system's own error text (English).

error-shortcut-in-use = 该快捷键已被其他应用占用。
# $platform is "mac" or "other" (Windows, Linux).
error-shortcut-invalid = 无法使用该快捷键。{ $platform ->
        [mac] 请按住 ⌘、⌃ 或 ⌥ 再按一个键。
       *[other] 请按住 Ctrl 或 Alt 再按一个键。
    }
# In the menu and Settings when another app held the shortcut at launch. $shortcut is like ⌘⇧2.
problem-shortcut-in-use = 截图快捷键 { $shortcut } 已被其他应用占用
error-screenshots-need-macos-14 = 截图需要 macOS 14 Sonoma 或更高版本。
error-screenshots-unavailable = 此处无法截图。
error-save-shortcut = 无法保存快捷键：{ $error }
error-pair-request-closed = 该配对请求已失效。请在手机上重新发起。
error-save-name = 无法保存名称：{ $error }
error-read-status = 无法读取状态：{ $error }
error-new-pairing-code = 无法生成新的配对码：{ $error }
error-remove-phone = 无法移除手机：{ $error }
error-save-appearance = 无法保存外观：{ $error }
error-launch-at-login = 无法更改登录时启动：{ $error }
error-save-cleanup = 无法保存清理设置：{ $error }
error-save-delivery-mode = 无法保存传送方式：{ $error }
error-save-folder = 无法保存文件夹：{ $error }
error-use-folder = 无法使用该文件夹：{ $error }
error-choose-folder = 无法选择文件夹：{ $error }
# Settings > phone name. $max is a number.
error-name-too-long = 名称不能超过 { $max } 个字符

## Pairing requests: what asks to pair (a browser name may follow)

pair-device-android = Android 手机
pair-device-phone = 手机
pair-device-home-screen = 主屏幕

## Screenshots. $error is the system's own error text (English).

shot-permission-title = 需要屏幕录制权限
shot-permission-text = SnapToCursor 需要屏幕录制权限才能截图。
shot-denied-title = 截图已关闭
shot-denied-text = SnapToCursor 的截图权限被拒绝。请再截一次图并选择“允许”。
shot-open-failed-title = 无法打开图像
shot-nothing-to-edit-title = 没有可编辑的截图
shot-nothing-to-edit-text = 请先截图。
shot-markup-missing = 未收到标注后的截图。
shot-editor-did-not-open = 编辑器未能打开：{ $error }
shot-failed-title = 无法截图
shot-not-editing = 当前没有正在编辑的截图。
shot-markup-not-png = 标注后的截图不是 PNG。
shot-save-failed-because = 无法保存截图：{ $error }。
shot-save-failed = 无法保存截图。
shot-copy-and-save-failed = 无法复制截图（{ $copy_error }），也无法保存：{ $save_error }
shot-copied-not-saved = 截图已复制，未保存
shot-saved-not-copied = 截图已保存，未复制
shot-copy-failed-because = 无法复制：{ $error }
shot-copied-and-saved = 截图已复制并保存
shot-image-saved = 图像已保存
# $file is a file name, $folder a folder name.
shot-file-in-folder = { $file } 位于 { $folder }。
shot-saved-elsewhere = 无法保存到 { $name } 旁边，已改为保存到 { $folder }。
shot-copy-image-failed = 无法复制图像：{ $error }
error-something-went-wrong = 出了点问题。

## Screen recording. $error and $reason are the system's own error text (English).

rec-save-failed-title = 无法保存录屏
rec-save-failed-because = 无法保存录屏：{ $reason }。
rec-unsupported-macos = 录屏需要 macOS 15 Sequoia 或更高版本。
rec-unsupported-windows = 录屏需要 Windows 10 2004 版或更高版本。
rec-unsupported-linux = 录屏需要 ScreenCast 门户以及 GStreamer 的 PipeWire 和 VP8 插件（gstreamer1.0-pipewire、gstreamer1.0-plugins-good）。
rec-copied-and-saved = 录屏已复制并保存
# $folder is a folder name, $file a file name.
rec-copied-and-saved-text = 可直接粘贴，并已保存到 { $folder }：{ $file }
rec-copied-not-saved = 录屏已复制，未保存
rec-save-it-failed = 无法保存：{ $error }
rec-saved-not-copied = 录屏已保存，未复制
rec-saved-not-copied-text = 已保存到 { $folder }。无法复制：{ $error }
rec-reopen-failed-title = 无法打开录屏
rec-cannot-record-title = 无法录制屏幕
rec-gif-only-screen = GIF 只能由屏幕录制生成
rec-gif-too-long = GIF 需短于 30 秒；请裁剪后再启用
error-save-microphone = 无法保存麦克风设置：{ $error }
error-recording-open = 已有一个录屏处于打开状态
error-recording-still-saving = 该录屏仍在保存中
error-recording-unavailable = 无法使用录屏
error-save-setting = 无法保存设置：{ $error }
# Dialogs from the tray menu while recording. $time is like 0:42.
rec-menu-ask-discard = 丢弃 { $time } 的录屏？
rec-menu-ask-restart = 丢弃 { $time } 并重新开始？
rec-menu-ask-back = 丢弃 { $time } 并返回区域选择？
rec-ask-go-back = 返回

## Notifications

# When an agent asks for a capture and no phone is connected. The agent's prompt shows under it.
notify-agent-asks-photo = 有智能体在请求一张照片
notify-agent-asks-video = 有智能体在请求一段视频
notify-agent-asks-file = 有智能体在请求一个文件
notify-agent-asks-screenshot = 有智能体在请求一张截图
notify-agent-asks-recording = 有智能体在请求一段录屏
notify-phone-paired-title = 已配对新手机
notify-phone-paired-body = { $label } 现在可以向这台{ $computer ->
        [mac] Mac
       *[pc] PC
    }发送内容。不是你？请在设置中将其移除。

## The card in the corner after a capture

# $fileManager is Finder, File Explorer or Files: product names, not translated.
card-show-in-folder = 点击在 { $fileManager } 中显示
# A saved file's folder and name, like "Pictures · Screenshot 2026-12-11.png".
card-place = { $folder } · { $file }
card-shot-copied = 截图已复制
card-device-fallback = 手机
card-photo-copied = 已复制来自{ $device }的照片
card-video-copied = 已复制来自{ $device }的视频
card-photo-copied-not-saved = 已复制来自{ $device }的照片，未保存
card-video-copied-not-saved = 已复制来自{ $device }的视频，未保存
card-file-copied = 已复制来自{ $device }的文件
card-photo-failed = 无法复制来自{ $device }的照片
card-video-failed = 无法复制来自{ $device }的视频
card-held = 录制期间未粘贴，已在剪贴板中。
card-paste = 粘贴
card-edit = 编辑
card-capture-gone = 此捕获已不再可用。
card-paste-not-trusted = SnapToCursor 需要辅助功能权限才能粘贴。
card-paste-no-target = 没有可粘贴的应用，已在剪贴板中。
card-paste-locked = 屏幕已锁定，已在剪贴板中。
card-paste-elevated = 前台应用以管理员身份运行，已在剪贴板中。
card-paste-no-keyboard = 未授予用于粘贴的键盘访问权限。
card-paste-not-pasted = 未粘贴，已在剪贴板中。
# A recording's export on its card. $format is GIF, MP4 or WEBM; $folder a folder name.
rec-card-making = 正在生成 { $format }…
rec-card-then = 随后复制并保存到 { $folder }
rec-card-copied = 已复制 { $format }
rec-card-save-as-mp4 = 保存为 MP4
