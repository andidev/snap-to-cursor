# SnapToCursor: settings text. English is the source; see docs/translating.md.

## General

settings-language = 语言
# The first choice: follow the computer's language. $name is that language's own name, like English or Deutsch.
settings-language-system = 跟随系统（{ $name }）

## Shared pieces. $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.

settings-scan-title = 用手机相机扫描
settings-scan-open-from-home = 或从手机主屏幕打开 SnapToCursor。
settings-scan-add-to-home = 然后将该页面添加到主屏幕，轻点一下即可打开。
settings-pair-request-label = 配对手机？
# Keep <b> and </b>: the question shows in bold. $device is the phone's kind, like "Android phone".
settings-pair-request = <b>配对手机？</b>{ $device } 请求向这台{ $computer ->
        [mac] Mac
       *[pc] PC
    }发送捕获内容。仅当你的手机显示以下配对码时才允许：
settings-pairing-code = 配对码
settings-pairing-qr = 配对二维码
settings-allow = 允许
settings-deny = 拒绝
settings-agent-waiting-label = 有智能体在等待
# $kind is what the agent asked for.
settings-agent-wants = 有智能体想要{ $kind ->
        [photo] 一张照片
        [video] 一段视频
       *[file] 一个文件
    }
settings-not-checked = 尚未检查
settings-checked-just-now = 刚刚检查过
settings-checked-minutes-ago = { $count ->
        [one] { $count } 分钟前检查过
       *[other] { $count } 分钟前检查过
    }
settings-checked-hours-ago = { $count ->
        [one] { $count } 小时前检查过
       *[other] { $count } 小时前检查过
    }
settings-checked-days-ago = { $count ->
        [one] { $count } 天前检查过
       *[other] { $count } 天前检查过
    }

## Connect a phone window (and the Phone section of Settings)

# $error is the system's own error text, in English.
settings-error-read-status = 无法读取状态：{ $error }
settings-loading = 正在加载…
settings-copied = 已复制
settings-copy-link = 复制链接
settings-no-network = 未找到网络地址。请将这台{ $computer ->
        [mac] Mac
       *[pc] PC
    }连接到 Wi-Fi。
settings-phone-connected = 手机已连接
settings-no-phone-connected = 未连接手机
settings-phone-off = 从手机向这台{ $computer ->
        [mac] Mac
       *[pc] PC
    }发送照片和视频。
settings-connect-phone = 连接手机…
settings-phone-firewall = Windows 会询问是否允许 SnapToCursor 使用你的网络。保持勾选“专用网络”，然后点击“允许访问”。
settings-try-again = 重试
settings-pasting-allowed = 已允许粘贴
settings-allow-pasting = 允许粘贴
settings-allow-pasting-detail = 在“辅助功能”中打开 SnapToCursor，照片就会粘贴到光标所在位置。
# A button that opens System Settings.
settings-allow-ellipsis = 允许…

## Settings window

settings-group-update = 更新
settings-group-phone = 手机
settings-tab-capture = 捕获
settings-sections = 设置分区
settings-group-saving = 保存
settings-group-screenshots = 截图
settings-group-recordings = 录屏
settings-group-agents = 智能体
settings-group-permissions = 权限
settings-group-general = 通用
settings-open-settings = 打开设置
settings-ask-again = 再次请求
settings-warn-network-public = 此 Wi-Fi 被设为“公用”，Windows 防火墙会阻止手机连接。请将其设为“专用”。
settings-warn-keyboard-off = 键盘访问已关闭，SnapToCursor 无法粘贴到你的应用中。
settings-warn-accessibility-off = 辅助功能已关闭，SnapToCursor 无法粘贴到你的应用中。
settings-warn-screen-recording-off = 屏幕录制已关闭，SnapToCursor 无法截图。
settings-warn-notifications-off = 通知已关闭，智能体请求捕获内容时你不会收到提醒。
settings-tray-missing = 你的桌面无法在顶栏显示 SnapToCursor 的图标。在 GNOME 上，请打开 AppIndicator 扩展。菜单中的所有选项在这里也都有。

# $version is a version number, like 0.5.0.
settings-version = 版本 { $version }
settings-checking = 正在检查…
settings-check-failed = 无法连接 GitHub。请重试。
# $checked is one of the settings-checked-* or settings-not-checked messages.
settings-update-schedule = { $checked } · 每 6 小时检查一次
settings-check-now = 立即检查
settings-downloading-update = 正在下载更新…
settings-update-available = SnapToCursor { $version } 已推出
settings-update-opens-download-page = 将打开下载页面。
settings-update-restarts = 安装时会重启 SnapToCursor。
settings-update-get = 获取 { $version }
settings-update-to = 更新到 { $version }
settings-update-restart = 重新启动以更新
settings-update-auto = 自动安装更新
settings-update-auto-help = 更新会在后台下载，并在你离开电脑时、登录后或电脑唤醒时安装。
settings-footer-version = SnapToCursor { $version }

settings-hide = 隐藏
settings-show = 显示
settings-name-on-phone = 手机上的名称
settings-name-on-phone-detail = 用于在主屏幕上区分这台{ $computer ->
        [mac] Mac
       *[pc] PC
    }。名称越短越合适；如需改名，请重新添加图标。
settings-paste-at-cursor = 粘贴到光标处
settings-paste-at-cursor-detail = 同时将手机发送的内容粘贴到光标所在位置。
settings-paste-at-cursor-detail-windows = 同时将手机发送的内容粘贴到光标所在位置。以管理员身份运行的应用不接受粘贴：请在其中自行按 Ctrl+V。

settings-capture-card = 每次截取后显示卡片
settings-capture-card-detail = 代替通知。点击即可找到文件。

settings-save-folder = 保存文件夹
settings-save-folder-detail = 截图、录屏以及从手机发送的内容。每一项也会被复制，可直接粘贴。
# The default save folder's name, when no folder is chosen.
settings-downloads = 下载
settings-show-in-finder = 在访达中显示
settings-show-in-explorer = 在文件资源管理器中显示
settings-show-in-file-manager = 在文件管理器中显示
settings-change-folder = 更改…
settings-cleanup = 删除旧的捕获内容
settings-cleanup-detail = 仅删除 SnapToCursor 保存的文件；文件夹中的其他内容不受影响。
# <field></field> is where the number box goes. $count is the number in it.
settings-cleanup-after = { $count ->
        [one] <field></field> 天后
       *[other] <field></field> 天后
    }
settings-cleanup-days-label = 捕获内容保留天数

settings-shortcut = 快捷键
settings-screenshots-need-macos-14 = 截图需要 macOS 14 Sonoma 或更高版本。
settings-screenshots-need-desktop = 截图需要桌面会话。
settings-format = 格式
settings-start-recording = 开始录制
# "T" is the key that switches the choice in the area picker; keep it as T.
settings-start-recording-detail = 在选择器中按 T 切换
settings-start-now = 立即
settings-start-countdown-seconds = 倒计时 { $seconds } 秒后
settings-start-key = 按键时
settings-computer-audio = 电脑音频
settings-computer-audio-detail = 应用发出的声音，不含麦克风
settings-microphone = 麦克风
settings-microphone-denied = 麦克风访问已关闭；录屏中不会有人声。
settings-off = 关闭
settings-default-microphone = 默认麦克风
settings-show-clicks = 显示点击
settings-show-clicks-detail = 在视频中你点击的位置画一个圆环。智能体始终会以文字形式收到点击信息。
settings-recordings-need-windows = 录屏需要 Windows 10 2004 版或更高版本。
settings-recordings-need-macos-15 = 录屏需要 macOS 15 Sequoia 或更高版本。
# Package names in parentheses stay as they are.
settings-recordings-need-linux = 录屏需要 ScreenCast 门户以及 GStreamer 的 PipeWire 和 VP8 插件（gstreamer1.0-pipewire、gstreamer1.0-plugins-good）。

# Claude Code is a product name: don't translate it.
settings-claude-code = Claude Code
settings-claude-code-detail = 用一条终端命令添加 SnapToCursor
settings-copy-command = 复制命令
# Cursor is a product name: don't translate it.
settings-other-apps = Cursor 及其他应用
settings-show-config = 显示配置 ›
settings-hide-config = 隐藏配置
settings-http-config = HTTP 配置
settings-copy-http-config = 复制 HTTP 配置
settings-stdio-config = stdio 配置
settings-copy-stdio-config = 复制 stdio 配置
settings-stdio-detail = 只能启动命令的工具请使用 stdio 形式；如果 SnapToCursor 未运行，它们会启动它。

settings-keyboard-access = 键盘访问
settings-keyboard-refused = 你的桌面未允许此操作。请再次请求，或在每次捕获后自行按 Ctrl+V。
settings-allowed = 已允许
settings-not-allowed = 未允许
settings-not-asked = 尚未请求
settings-accessibility = 辅助功能
settings-accessibility-after-update = 更新 SnapToCursor 后，你可能需要再次允许。
settings-notifications = 通知
settings-screen-recording = 屏幕录制
# "Mic" is the microphone button in the recording controls.
settings-microphone-not-asked = 首次打开“麦克风”时会请求

settings-appearance = 外观
settings-appearance-detail = 设置和编辑器；工具栏始终为黑色
settings-appearance-system = 跟随系统
settings-appearance-light = 浅色
settings-appearance-dark = 深色
settings-open-at-login = 登录时打开
settings-unpair-confirm = 取消所有手机的配对？这会生成新的配对码，所有已配对的手机将无法再使用。
settings-confirm = 确认
settings-cancel = 取消
# $date is a short date like "12 Dec"; $when is "now" or "5 minutes ago".
settings-phones = 手机
settings-phones-paired = { $count ->
    [one] 已配对 { $count } 部手机
   *[other] 已配对 { $count } 部手机
}
settings-connect-another-phone = 连接另一部手机…
settings-permissions-all-allowed = 全部已允许
settings-show-all = 全部显示 ›
settings-show-less = 收起
settings-phone-paired = 配对于 { $date }
settings-phone-moved-over = 迁移于 { $date }
settings-phone-seen = 上次在线：{ $when }
settings-phone-remove = 移除
# Spoken name of a phone's Remove button; $label is the phone.
settings-phone-remove-label = 移除 { $label }
settings-remove-note = 移除手机会生成新的二维码。你的其他手机仍可继续使用。
settings-unpair-all = 全部取消配对…
settings-report-issue = 报告问题
settings-request-feature = 请求新功能

## Screenshot editor and picker. Key names (⌘, ⇧, Esc, Enter, Space, Tab) stay as they are.

# $keys is the shortcut, like ⌘⇧1.
editor-shortcut-label = 快捷键 { $keys }
editor-type-shortcut = 输入快捷键…
editor-done = 完成
editor-done-saves-to = 复制并保存到 { $folder }
# $status is an HTTP status number.
editor-load-failed = 截图未能加载（{ $status }）。
# Keep <b> and </b> around the gestures: they show in bold.
editor-start-hint = <b>拖动：</b>箭头 · <b>双击：</b>文字
editor-esc-again = 再按一次 <b>Esc</b> 将丢弃此截图及你的标注
editor-drag-to-bend = 拖动以弯曲
editor-color-red = 红色
editor-color-yellow = 黄色
editor-color-blue = 蓝色
editor-color-green = 绿色
editor-color-black = 黑色
editor-color-white = 白色
editor-size-small = 小
editor-size-medium = 中
editor-size-large = 大
# $size is a size's name; $keys is the modifier keys, like ⌘⇧. > and < are keys too.
editor-size-hint = { $size }（{ $keys }> 放大，{ $keys }< 缩小）
editor-hide-blur = 模糊
editor-hide-blur-hint = 模糊：用凭空生成的假模糊文字覆盖，因此无法被还原
editor-hide-erase = 擦除
editor-hide-erase-hint = 擦除：用周围的颜色填充，就像那里什么都没有
editor-hide-box = 色块
editor-hide-box-hint = 色块：一个实心方块，明确表示有意隐藏
editor-fill-none = 无填充
editor-fill-none-hint = 无填充：只有边框
editor-fill-tint = 淡色
editor-fill-tint-hint = 淡色：用矩形的颜色半透明填充，下面的内容仍然可见
editor-fill-solid = 实色
editor-fill-solid-hint = 实色：用矩形的颜色不透明填充，遮住下面的内容
editor-fill-spotlight = 聚光灯
editor-fill-spotlight-hint = 聚光灯：调暗矩形以外的所有内容，让矩形内的部分更突出
editor-step-numbers = 数字：1、2、3
editor-step-letters = 字母：A、B、C
editor-heads-end = 终点箭头
editor-heads-both = 两端箭头
editor-heads-none = 无箭头（直线）
editor-flip = 反转方向
editor-mark = 标注
# $count is how many marks are selected (always 2 or more).
editor-marks = { $count } 个标注
editor-delete = 删除
editor-delete-all = 全部删除
editor-discard = 丢弃
editor-discard-ask = 丢弃？
editor-undo = 撤销
editor-redo = 重做
editor-tool-arrow = 箭头
editor-tool-rectangle = 矩形
editor-tool-text = 文字
editor-tool-step = 步骤
editor-tool-step-hint = 步骤：每次点击添加下一个编号。选中步骤后可选择 1 或 A
editor-tool-pencil = 铅笔
editor-tool-marker = 荧光笔
editor-tool-marker-hint = 荧光笔：拖动以高亮。按住 ⇧ 画直线
editor-tool-hide = 隐藏
editor-tool-hide-hint = 隐藏：永久遮盖。下方内容不会保留，因此无法被还原
editor-tool-crop = 裁剪
editor-tool-crop-hint = 裁剪：只保留截图中重要的部分。完成之前不会丢失任何内容，因此可以再次放大范围
editor-crop-reset = 重置
editor-crop-cancel = 取消
editor-crop-apply = 裁剪
editor-crop-snap = 吸附到边界
editor-crop-snap-on-hint = 吸附到边界：开。按住 { $keys } 可自由拖动
editor-crop-snap-off-hint = 吸附到边界：关
editor-crop-snap-free = { $key } 自由拖动
editor-crop-size = { $w } × { $h }

## Area picker (screenshots and recordings)

# Next to the mouse. Keep <b> and </b> around the gestures. $target: "window" when over a window, else "screen".
# $then: "records" when the pick starts a recording, else "nothing".
picker-hint = <b>点击：</b>{ $target ->
        [window] 此窗口
       *[screen] 全屏
    } · <b>拖动：</b>一个区域{ $then ->
        [records] {" "}· 然后开始录制
       *[nothing] {""}
    }
# Under the hint. $key is the skip-editor key as this OS writes it (⌘ on the Mac, Alt elsewhere). Keep <b> and </b> around it.
picker-skip-hint = <b>{ $key }：</b>跳过编辑器
picker-window-only-hint = <b>{ $key }+点击：</b>只录此窗口，不含上面的内容
picker-window-only-held = 点击即只录此窗口，不含上面的内容
# Shown instead while that key is down. $then: "records" when the pick starts a recording, else "nothing".
picker-skip-held = { $then ->
        [records] 松开开始录制，之后不打开编辑器
       *[nothing] 松开即复制，不打开编辑器
    }
picker-start-now = 立即
# $seconds is a whole number.
picker-start-countdown = { $seconds } 秒
picker-start-key = 按键时
picker-start-now-hint = 选好后立即录制（点击：先倒计时）
picker-start-countdown-hint = 录制前倒计时 { $seconds } 秒；按任意键取消（时长可在设置中更改；点击：按键时开始）
picker-start-key-hint = 选好后等待：按任意键开始，按 Esc 取消（点击：立即录制）
# $start is one of the picker-start-* labels.
picker-start-label = 开始：{ $start }
# A tooltip with its key. $text is the tooltip, $key the key, like M.
picker-with-key = { $text }（{ $key }）
picker-mic = 麦克风
picker-mic-denied = 麦克风未获允许：请在系统设置中允许 SnapToCursor，或关闭麦克风
picker-mic-missing = 麦克风未连接 · 将不录制麦克风
picker-mic-on = 麦克风已打开（点击关闭）
picker-mic-off = 麦克风已关闭（点击打开）
picker-computer-audio = 电脑音频
picker-computer-audio-on = 电脑音频已打开：录制应用的声音，例如通话中的其他人（点击关闭）
picker-computer-audio-off = 电脑音频已关闭：点击以录制应用的声音，例如通话中的其他人
picker-show-clicks = 显示点击
picker-show-clicks-hint = 显示点击：在视频中你点击的位置画一个圆环。智能体始终会以文字形式收到点击信息。
# $mode is Photo or Video as translated; $keys its shortcut. P and V are keys.
picker-mode-hint-keys = { $mode }（{ $keys }；按 P 或 V 切换）
picker-mode-hint = { $mode }（按 P 或 V 切换）
picker-take = 拍摄
picker-photo = 照片
picker-video = 视频
picker-full-screen = 全屏
picker-full-screen-hint = 截取全屏（F）
picker-cancel = 取消
picker-cancel-hint = 取消（Esc）

## Recording: the area before it starts, the pill while it records, and the video editor

rec-area-hint = · 拖动可移动，拖动角可调整大小
# A window with no title.
rec-window = 窗口
rec-whole-screen = 整个屏幕
rec-follows-window = · 跟随窗口
rec-follows-window-area = · 跟随窗口 · 拖动它或某个角可改为区域
rec-start-recording = 开始录制
rec-any-key-starts = 按任意键开始 · 按 Esc 取消
rec-keys-elsewhere = 按键正发送到其他应用 · 点击此处
# Short for microphone, on a small button.
rec-mic = 麦克风
rec-record = 录制
rec-record-hint = 录制（Enter）
# $error is the system's own error text, in English.
rec-start-failed = 无法开始录制：{ $error }
# Keep <b> and </b>. $platform is "mac" (System Settings) or "pc" (Settings).
rec-mic-denied = <b>SnapToCursor 的麦克风权限已关闭。</b>请在{ $platform ->
        [mac] 系统设置
       *[pc] 设置
    }中打开它以录制你的声音。没有它也能正常录屏。
rec-mic-missing = <b>麦克风未连接。</b>请连接它，或在设置中选择其他麦克风。没有麦克风也可以录制。
rec-open-system-settings = 打开系统设置
rec-not-now = 以后再说
# $time is the recording's length, like 0:42.
rec-ask-discard = 丢弃 { $time } 的录屏？
rec-ask-restart = 丢弃 { $time } 并重新开始？
rec-ask-back = 丢弃 { $time }？
rec-discard = 丢弃
rec-restart = 重新开始
rec-go-back = 返回
rec-keep-recording = 继续录制
# Keep <key> and </key> around the key's name.
rec-esc-goes-back = 按 <key>Esc</key> 返回选择区域
rec-stop = 停止
rec-saving = 正在保存…
rec-low-disk = 空间不足
rec-low-disk-hint = 磁盘空间不足：低于 500 MB 时会自动停止
rec-mute = 麦克风静音
rec-unmute = 取消麦克风静音
rec-mute-computer-audio = 电脑音频静音
rec-unmute-computer-audio = 取消电脑音频静音
rec-sound = 声音
# The pill's Mic button while the take has no mic; pressing it turns the mic on.
rec-mic-off = 麦克风已关闭 · 点按即可打开
rec-computer-audio-off = 电脑音频已关闭 · 点按即可打开
# Shown for a few seconds when a recording starts with a source off.
rec-start-hint-mic = 麦克风已关闭 · 点按即可打开
rec-start-hint-computer-audio = 电脑音频已关闭 · 点按即可打开
rec-start-hint-both = 麦克风和电脑音频已关闭
rec-mic-failed = 无法打开麦克风
rec-computer-audio-failed = 无法打开电脑音频
# $platform is "mac" (System Settings) or "pc" (Windows Settings).
rec-mic-denied-tip = 麦克风访问权限已在以下位置关闭：{ $platform ->
        [mac] 系统设置
       *[pc] Windows 设置
    }
rec-play = 播放
rec-pause = 暂停
rec-resume = 继续
# $error is the system's own error text, in English.
rec-save-failed = 无法保存录屏：{ $error }。
rec-esc-again = 再按一次 <b>Esc</b> 将丢弃此录屏
rec-gif-limit = GIF 需短于 30 秒；请裁剪后再启用
rec-gif-unavailable = GIF 只能由屏幕录制生成
rec-gif-hint = GIF：随处可播放，无声音
# $format is MP4 or WebM.
rec-video-hint = { $format }：体积小，有声音
# The file size estimate. $kb (under 1000), $mb (under 1000) and $gb are numbers.
rec-estimate-kb = ≈ { $kb } KB
rec-estimate-mb = ≈ { NUMBER($mb, minimumFractionDigits: 1, maximumFractionDigits: 1) } MB
rec-estimate-mb-whole = ≈ { $mb } MB
rec-estimate-gb = ≈ { NUMBER($gb, minimumFractionDigits: 1, maximumFractionDigits: 1) } GB
# The kept length: "15.5 s", "1 min 23.5 s", "1 h 23 min 1.3 s". $seconds has one decimal and
# is under 60; $minutes is under 60.
rec-kept-seconds = { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } 秒
rec-kept-minutes = { $minutes } 分 { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } 秒
rec-kept-hours = { $hours } 小时 { $minutes } 分 { NUMBER($seconds, minimumFractionDigits: 1, maximumFractionDigits: 1) } 秒
# $total is the whole recording's length, like 0:21.4.
rec-of-total = 共 { $total }
rec-trim-start = 裁剪开头
rec-trim-end = 裁剪结尾
# I, S, O and E are keys.
rec-trim-start-hint = 拖动以裁剪开头（I 或 S：裁剪到播放头）
rec-trim-end-hint = 拖动以裁剪结尾（O 或 E：裁剪到播放头）
rec-trim-hint = 拖动两端或选择一段范围进行裁剪
# Short forms of Small, Medium and Large, on small buttons: one or two letters.
editor-size-s = 小
editor-size-m = 中
editor-size-l = 大
# A sample letter drawn at each text size: one capital letter of your script.
editor-size-sample = 字

## The card in the corner after a capture

card-close = 关闭
