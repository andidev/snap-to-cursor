# Android checklist results, 2026-12-02

The release build ran from `apps/desktop/src-tauri/target/release/bundle/macos/SnapToCursor.app`, built with `scripts/build-mac.sh` from branch `claude/android-web-app-support-ed067d` at 95d1be8. It was not copied into `/Applications`, and the installed copy there was left alone. Phone: moto g(60), Android 12, Chrome 158.0.8127.42 (its UI in Spanish), on the same Wi-Fi as the Mac. Plain HTTP only: no HTTPS, no share sheet (see `docs/superpowers/specs/2026-12-02-android-design.md`).

The automated scenarios: `E2E_PHONE=android e2e/run.sh` passes 11/11 (pair, photo, decline, cancel, video, liveness, freefolder, latest, freepaste, picker, unpair). The page is driven over USB through Chrome's DevTools protocol (`e2e/android/`). No pairing token appears in the logs.

| # | Item | Result | Notes |
|---|------|--------|-------|
| 1 | Pair from the `.local` URL (the QR code's URL) | PASS | `http://anderss-macbook-air-3.local:47800/?t=…` → Connected. Android resolves `.local` to the Mac's IPv6 link-local address first. Before 7d8920f the Mac only listened on IPv4, so this was refused. |
| 2 | Pair from the IP URL | PASS | `http://192.168.86.42:47800/?t=…` → Connected. |
| 3 | Photo with the real camera, free send to the folder | PASS | `SnapToCursor 2026-12-02 at 15.49.15.jpg`, 4000×3000, 4.28 MB, in `~/Downloads`. |
| 4 | Video with the real camera, ~3 s | PASS | `SnapToCursor 2026-12-02 at 15.51.20.mp4`, 1080×1920, 2.4 s, 6.1 MB. The camera's own review screen (Delete / Play / ✓) comes before the send. |
| 5 | File: a PDF from Files, a screenshot from Photos | PASS | File opens Android's chooser: Camera, Camcorder, Media picker. Media picker is the system file picker (Recent, Images, Documents, Drive…). The PDF arrived as `android-check.pdf` (812 B, its own name). The screenshot arrived as `SnapToCursor 2026-12-02 at 15.53.29.png`. |
| 6 | Paste mode into Cursor: a photo and a PDF | PASS | Done by the owner, with Goes to = Paste and Cursor in front. Cursor's prompt shows the photo as an attached image. The video (`2026-12-02_16-19-00_video_2ca2zq.mp4`) and the PDF (`2026-12-02_16-19-12_file_7gh77f_android-check.pdf`) arrive as file links. The PDF behaves the same as from the iPhone (checklist item 12.2). |
| 7 | Menu ⋮ → Install and create shortcut → Create shortcut → icon | PASS | Over HTTP, the sheet's Install is greyed out ("This app can't be installed"), and Create shortcut works ("Shortcuts open in Chrome"). Next comes Chrome's "Create shortcut" dialog (Cancel / **Add**), then the Moto App Launcher's own confirmation (Cancel / **Add to Home screen**). The icon is named after the Mac ("MacBook Air (2)"). It opens the page in a Chrome tab, still paired, not full screen. The extra launcher step became the 4th Android step in 29ff2b6. |
| 8 | Install hint pill and its steps | PASS | The pill shows "Add to Home Screen · How". How lists the Android steps and the note "Its icon opens SnapToCursor in Chrome, still paired." |

The anti-goal, that the iPhone still passes: **PASS**. `e2e/run.sh` (iPhone 15 Pro, Chrome) passes 11/11. This includes 48ae82d, the IPv6 filter. On the full run, photo failed once: a system alert from SpringBoard covered the camera. It passed on a rerun right after (`e2e/run.sh photo`: 1 JPEG 1176×1568). The other 10 passed on the first try.
