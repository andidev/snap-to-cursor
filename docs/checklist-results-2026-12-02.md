# Manual checklist results, 2026-12-02

Run against the release install: `/Applications/SnapToCursor.app` 0.1.0 from main at 128217e (PR #10, the File button), built with `scripts/build-mac.sh` and signed with the Apple Development certificate of team JY279B9GCP. Phone: iPhone 15 Pro, Chrome.

The automated scenarios: `e2e/run.sh` passes 11/11 in Chrome (Safari not run this time). On the first run, freepaste, picker and unpair failed. A phone call was in progress, and the phone stayed on the camera's "Use Photo" screen, so the later scenarios never reached the page. On a rerun after the call, all three passed.

| # | Item | Result | Notes |
|---|------|--------|-------|
| 12.1 | File → screenshot from Photo Library | NOT REPORTED | |
| 12.2 | File → PDF, Goes to Paste | PASS (path) | In Cursor and in Claude Code the PDF arrives as its path text, not as an attachment, e.g. `"/Users/…/SnapToCursor/captures/2026-12-02_14-19-06_file_qkujx0_<name>.pdf"`. Claude Code turns the pasted path into an `@` file mention and reads the PDF from it. This is the planned fallback, so the app needs no change. |
| 12.3 | File → PDF, Goes to the save folder, sent twice | NOT REPORTED | |
| 12.4 | Progress ring on File | NOT REPORTED | |
