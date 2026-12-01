# Manual checklist results, 2026-12-01

Run against the release install: `/Applications/SnapToCursor.app` 0.1.0, ad-hoc signed. Phone: iPhone 15 Pro, iOS 27.2.1, Chrome. The automated scenarios run with `e2e/run.sh` (7/7 in Chrome and Safari) and are not repeated here.

| # | Item | Result | Notes |
|---|------|--------|-------|
| 1 | Notification while the phone page is closed | PASS | The first try didn't show: macOS was still asking to allow notifications, and a Focus mode delayed delivery. The app posted the notification both times, as the system log shows. After allowing notifications, the "An agent is asking for a photo" banner appeared with the prompt as body. |
| 2 | Mac IP change with the `.local` bookmark | NOT RUN | Needs an admin password to renew the lease. Left to the owner. |
| 3 | Quit the app during a stdio session | PASS | `request_photo` returned the error "SnapToCursor isn't running. Open it from Applications, then try again." in under 1 s. The HTTP endpoint refused connections. A fresh stdio session started the app by itself and listed the tools in 0.5 s. |
| 4 | Second launch focuses Settings | PASS | The second process exits and one instance stays running. Settings opens when it was closed and comes to the front when it was behind other windows. The owner confirmed both by eye. |
| 5 | Reboot, then the app starts at login | NOT RUN | `~/Library/LaunchAgents/SnapToCursor.plist` is registered. The reboot itself is left to the owner. |
| 6 | Release install, end to end | PASS | Driven from Claude Code over HTTP. A photo was received and saved. A 5.6 s video returned 4 frames. A decline returned "The person declined: Any reason". Frames are 360×480 and blurry, so improving video quality is a follow-up. |
| 7 | Real Wi-Fi outage (iPhone Wi-Fi off, then on) | PASS | The phone badge showed Reconnecting… after about 10 s and was back to Connected shortly after Wi-Fi returned. Settings showed "No phone connected" during the outage. On the Mac, the live phone connection dropped about 13 s after Wi-Fi went off. An idle extra connection lingered about 65 s, which doesn't affect presence. |

Client timeouts: Claude Code CLI measured (see `client-timeouts.md`). The Claude desktop app and Cursor are left to the owner.

Findings for follow-up:
- Settings shows the full pairing URL, token included, so it ends up in screenshots and photos. Mask it.
- Settings should warn when notifications or a Focus mode block SnapToCursor, with buttons that open the right System Settings pane.
- A bookmark from an old pairing shows a generic not-paired message. Say it's an old link and to scan the new QR code. Note that the e2e unpair scenario invalidates the owner's bookmark.
- Video frames are low resolution (360×480).
