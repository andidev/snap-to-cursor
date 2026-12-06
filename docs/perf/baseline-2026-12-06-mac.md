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

## Repeat use: a plateau, not a leak (S8, S9)

A second set of 3 runs added three more screenshot-and-recording cycles after S7, and a reading
5 minutes after the last. Memory once everything is closed (MB, median of 3, min–max):

| Reading | Total | Main process | WebKit pages |
|---|---|---|---|
| S1 idle at start | 237 (234–239) | 36 (36–36) | 171 (169–173) |
| S7 after cycle 1 | 556 (510–633) | 58 (41–107) | 460 (431–488) |
| S8 after cycle 2 | 607 (599–632) | 90 (71–95) | 498 (472–498) |
| S8 after cycle 3 | 620 (533–629) | 90 (56–109) | 473 (439–500) |
| S8 after cycle 4 | 599 (587–668) | 89 (69–99) | 480 (472–530) |
| S9 5 minutes later | 580 (558–641) | 62 (49–72) | 480 (471–531) |

The pages grow on the first use and then hold: no climb per cycle over four cycles. Per process
(run 2), the largest page goes 71 → 193 after the first cycle and stays at 197–201; two others go
16 → 101–103 and 16 → 76–106, and stay. Waiting 5 minutes gives nothing back. The main process
moves between 50 and 110 MB from reading to reading.

So the cost is a one-time ~250–300 MB, held for as long as the app runs, by the hidden pages. The
installed app's 855 MB after 25 hours is more than four cycles reach here: either slower growth
over many more uses, or larger captures than these.

## Not measured here

- Frame times of the picker and the time until the editors first draw (the picker's frame log
  exists only in dev builds).
- Windows (WebView2) and Linux (WebKitGTK): measured separately on the HP Omen.
- Which window each page serves: see [what the hidden windows hold](hidden-windows-2026-12-06-mac.md).
