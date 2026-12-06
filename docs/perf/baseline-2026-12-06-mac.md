# Mac baseline, 2026-12-06

`main` at `9eaf6df` (after Linux recording, PR #72), release build signed with the andidev
certificate. Method and scenarios: [README](README.md).

**Machine:** MacBook Air (M1, 2020, `MacBookAir10,1`), 16 GB, macOS 27.2.1, one display
1680×1050 points.

## Memory (MB, median of 3, min–max in brackets)

| Scenario | Total | Main process | WebKit pages | WebKit GPU | Pages |
|---|---|---|---|---|---|
| S1 idle | 233 (229–240) | 35 (34–36) | 171 (168–173) | 15 (15–16) | 6 |
| S2 settings | 246 (245–252) | 37 (36–38) | 181 (180–182) | 16 (16–17) | 6 |
| S3 picker | 348 (345–352) | 70 (68–71) | 221 (220–222) | 45 (44–45) | 6 |
| S4 screenshot editor | 486 (485–488) | 102 (102–103) | 351 (351–352) | 19 (19–19) | 7 |
| S5 recording | 575 (570–598) | 114 (113–117) | 406 (405–435) | 38 (37–38) | 6 |
| S6 video editor | 766 (761–787) | 116 (114–119) | 556 (545–595) | 77 (65–87) | 7 |
| **S7 idle again** | **556 (533–584)** | 65 (58–116) | **431 (431–460)** | 25 (25–25) | 6 |

"Total" also counts the WebKit network process (7 MB) and two small system helpers (5–8 MB).

## CPU

Averaged over 10 s: 0.0 % in every scenario except recording, 0.6 %. The capture and encoding
run in macOS's own processes (ScreenCaptureKit), which these numbers don't include.

## What it shows

1. **Memory doesn't come back after use.** After one screenshot and one recording, with every
   window closed again, the app holds 556 MB, against 233 MB at start (+323 MB). The editors'
   own page processes do go away when they close. The growth stays in the long-lived hidden
   pages (run 2, per process):

   | Page process | S1 | S3 picker | S4 editor | S5 recording | S7 |
   |---|---|---|---|---|---|
   | largest | 71 | 105 | 163 | 193 | 193 |
   | second | 16 | 15 | 15 | 74 | 101 |
   | third | 16 | 15 | 16 | 77 | 76 |
   | fourth | 29 | 48 | 49 | 49 | 49 |

   Which window each process belongs to isn't mapped yet. The installed app, running for 25 hours
   before the measurement, held 855 MB in 10 processes, two of its pages at about 240 MB each:
   the same growth, continued over a day of use.
2. **Idle CPU is already zero.** There is no CPU work to win while the app sits in the menu bar.
3. **Startup memory is small per page.** Five of the six idle pages hold 15–29 MB each. Loading
   only each window's own code (one bundle of 345 KB is loaded by all of them today) can save at
   most a part of that.

## Not measured here

- S8 (repeat use) and S9 (late idle) were added after this run. They answer whether the S7
  growth keeps climbing with each use (a leak) or levels off (a cache), and are still to run.
- Frame times of the picker and the time until the editors first draw (the picker's frame log
  exists only in dev builds).
- Windows (WebView2) and Linux (WebKitGTK): measured separately on the HP Omen.
