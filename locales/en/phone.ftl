# SnapToCursor: phone page text. English is the source; see docs/translating.md.
# $computer is "mac" or "pc": the computer SnapToCursor runs on, named Mac or PC.
# $keys is the paste shortcut on that computer, like ⌘V or Ctrl+V.

## Errors

phone-error-unreachable = Can't reach your { $computer ->
        [mac] Mac
       *[pc] PC
    }. Check that it's on the same Wi-Fi and SnapToCursor is running.
phone-error-unpaired = This phone isn't paired. Scan the QR code in SnapToCursor's settings on your { $computer ->
        [mac] Mac
       *[pc] PC
    }.
phone-error-request-gone = This request is gone — the agent may have stopped waiting.
phone-error-already-answered = This request was already answered.
phone-error-too-big = That file is too big (limit 1 GB).
phone-error-wrong-kind = That's the wrong kind of file for this request.
# $status is an HTTP status number.
phone-error-upload-failed = Upload failed (error { $status }). Try again.
phone-error-not-photo-or-video = That's not a photo or video.
phone-error-pair-too-old = Your { $computer ->
        [mac] Mac's
       *[pc] PC's
    } SnapToCursor is too old to pair this way. Update it, or scan the QR code in its Settings.
phone-error-pair-busy = Another phone is asking to pair right now, or this one was just turned down. Try again in a couple of minutes, or scan the QR code in SnapToCursor's Settings.
phone-error-pair-failed = Your { $computer ->
        [mac] Mac
       *[pc] PC
    } couldn't take the request (error { $status }). Try again.

## What happened to a capture on the computer. $app is an app's name, $folder a folder's.

phone-delivery-pasted-into = Pasted into { $app }
phone-delivery-pasted = Pasted into the front app
phone-delivery-saved-and-copied = Saved to { $folder } and copied
phone-delivery-copied = Copied on your { $computer ->
        [mac] Mac
       *[pc] PC
    }
phone-delivery-copied-not-trusted = Copied on your { $computer ->
        [mac] Mac
       *[pc] PC
    }. Press { $keys } to paste it, or allow Accessibility on your { $computer ->
        [mac] Mac
       *[pc] PC
    }, click where it goes, and tap Paste again.
phone-delivery-copied-locked = Copied on your { $computer ->
        [mac] Mac
       *[pc] PC
    }. Unlock it and press { $keys } to paste.
phone-delivery-copied-elevated-app = Copied on your { $computer ->
        [mac] Mac
       *[pc] PC
    }. { $app } runs as administrator, so press { $keys } there yourself.
phone-delivery-copied-elevated = Copied on your { $computer ->
        [mac] Mac
       *[pc] PC
    }. The app in front runs as administrator, so press { $keys } there yourself.
phone-delivery-copied-no-keyboard = Copied on your { $computer ->
        [mac] Mac
       *[pc] PC
    }. Allow keyboard access in SnapToCursor's Settings to paste for you.
phone-delivery-copied-press-keys = Copied on your { $computer ->
        [mac] Mac
       *[pc] PC
    }. Press { $keys } to paste.
phone-delivery-saved-to = Saved to { $folder }
phone-delivery-saved-to-your-folder = Saved to your folder
phone-delivery-failed = Your { $computer ->
        [mac] Mac
       *[pc] PC
    } couldn't deliver it.

## Main screen

phone-preview-alt = Preview of your capture
phone-other-tab = SnapToCursor is open in another tab. You can close this one.
phone-use-this-tab = Use this tab
# $percent is a whole number.
phone-sending = Sending… { $percent }%
# While sending waits for the computer to answer again. $pct is a whole number.
phone-sending-waiting = Waiting for the network…
phone-sending-waiting-detail = { $pct }% is already on your { $computer ->
        [mac] Mac
       *[pc] PC
    }. Sending continues on its own.
# When the computer couldn't be reached for 10 minutes and the upload was dropped.
phone-sending-expired = Couldn't finish sending
phone-sending-expired-detail = Your { $computer ->
        [mac] Mac
       *[pc] PC
    } was out of reach for more than 10 minutes.
phone-send-again = Send again
phone-paste-again = Paste again
phone-ok = OK
# Above a request when several wait. $count is how many.
phone-request-position = 1 of { $count }
phone-idle-hint = Send a photo, video or file to your { $computer ->
        [mac] Mac
       *[pc] PC
    }. When an agent asks for one, it shows up here.
phone-shutter-answer = Answer
phone-shutter-retake = Retake
phone-shutter-photo = Photo
phone-shutter-video = Video
phone-shutter-file = File
# Screen reader label for the computer's name in the header. $name is the computer's name.
phone-computer-name-label = { $computer ->
        [mac] Mac
       *[pc] PC
    }: { $name }
phone-try-again = Try again
# The default save folder's name, when no custom folder is set.
phone-downloads = Downloads
phone-sends-to-agent = Sends to the agent
phone-paste-at-cursor = Paste at cursor
phone-paste-on-hint = Pasted where your { $computer ->
        [mac] Mac's
       *[pc] PC's
    } cursor is, and saved to { $folder }
phone-paste-off-hint = Saved to { $folder } on your { $computer ->
        [mac] Mac
       *[pc] PC
    } and copied, ready to paste
phone-connected = Connected
phone-reconnecting = Reconnecting…
phone-not-paired = Not paired
phone-take-photo = Take photo
phone-record-video = Record video
phone-choose-file = Choose file
phone-cancel = Cancel

## Pairing

phone-something-went-wrong = Something went wrong. Try again.
# Keep <b> and </b> around the button's name: it shows in bold. "Allow" is the button on the computer.
phone-pair-confirm = On your { $computer ->
        [mac] Mac
       *[pc] PC
    }, click <b>Allow</b> if SnapToCursor shows this code:
phone-pairing-code = Pairing code
phone-paired = Paired
phone-unpaired-anymore = This phone isn't paired anymore.
phone-unpaired-yet = This phone isn't paired yet.
phone-pair-denied = Your { $computer ->
        [mac] Mac
       *[pc] PC
    } didn't allow this phone.
phone-pair-expired = Nobody answered on your { $computer ->
        [mac] Mac
       *[pc] PC
    } in time.
phone-ask-again = Ask again
phone-ask-to-pair = Ask your { $computer ->
        [mac] Mac
       *[pc] PC
    } to pair
phone-or-scan = Or scan the QR code in SnapToCursor's Settings on your { $computer ->
        [mac] Mac
       *[pc] PC
    }.

## A request from an agent

phone-asks-photo = An agent asks for a photo
phone-asks-video = An agent asks for a video
# $seconds is a whole number.
phone-asks-video-seconds = An agent asks for a video, about { $seconds } s
phone-sent-to-agent = Sent to the agent
phone-declined = Declined
phone-dismiss = Dismiss
phone-reason = Reason (optional)
phone-decline = Decline
phone-keep = Keep

## The "Add to Home Screen" tip. Text in <key>, <share> and <add> is a button's name as the
## phone's browser shows it (Safari on iPhone, Chrome on Android): use the browser's own wording.

phone-install-title = Add to Home Screen
phone-install-how = How
phone-install-how-label = How to add to Home Screen
phone-install-hide = Hide this tip
phone-done = Done
phone-install-ios-1 = Tap <share>Share</share> in Safari. If you don't see it, it's under <key>···</key>
phone-install-ios-2 = Tap <add>Add to Home Screen</add>
phone-install-ios-3 = Tap <key>Add</key>, then open SnapToCursor from its new icon
phone-install-ios-note = It opens full screen and stays paired.
phone-install-android-1 = Open the browser menu <key>⋮</key>
phone-install-android-2 = Tap <add>Install and create shortcut</add>
phone-install-android-3 = Tap <key>Create shortcut</key>, then <key>Add</key>
phone-install-android-4 = If your phone asks, tap <key>Add to Home screen</key>
phone-install-android-note = Its icon opens SnapToCursor in Chrome, still paired.
