# Capture card: manual checklist results

Run in the dev app (`npx -y pnpm@12.26.0 dev`) on a Mac with a phone paired. The automated suite
(`pnpm test`), `cargo clippy --all-targets` and the scoped rustfmt check were run on the branch;
the items below need the owner and a phone.

| # | Check | Result | Notes |
|---|-------|--------|-------|
| 1 | Record a 10 s GIF and press Done. The editor closes, a progress card shows with Cancel, and the tray shows "GIF n%". | Not run yet | |
| 2 | Start a new recording at once. It works, and the tray shows "● m:ss". | Not run yet | |
| 3 | Close the card mid-export. When the export ends, one notification appears and no card. | Not run yet | |
| 4 | Take a screenshot while a card is showing. The card is not in the image. | Not run yet | |
| 5 | Screenshot alone: a "Screenshot copied" card with `{folder} · {file}`. Clicking it shows the file in Finder, and it fades after about 4 s. | Not run yet | |
| 6 | Send a photo from the phone while recording. It isn't pasted, a Held card appears, and Paste pastes it. | Not run yet | |
| 7 | Turn the setting off. Notifications are back and no card shows. | Not run yet | |
| 8 | Switch the language to Svenska and check the card copy against the spec. | Not run yet | |
