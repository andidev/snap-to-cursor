Runs: 1 (1). Memory: private bytes, MB.

| Scenario | Total | Main | Renderers | GPU | Browser | Utility | Crashpad | Webview processes |
|---|---|---|---|---|---|---|---|---|
| S1 idle | 315 | 16 | 93 | 146 | 38 | 19 | 3 | 9 |
| S2 settings | 347 | 17 | 124 | 145 | 38 | 19 | 3 | 10 |
| S3 picker | 421 | 27 | 97 | 238 | 38 | 18 | 3 | 9 |
| S4 screenshot editor | 402 | 16 | 129 | 197 | 38 | 18 | 3 | 10 |
| S5 recording | 515 | 186 | 103 | 167 | 38 | 18 | 3 | 9 |
| S6 video editor | 556 | 23 | 138 | 335 | 39 | 18 | 3 | 10 |
| **S7 idle again** | 529 | 23 | 103 | 344 | 38 | 18 | 3 | 9 |
| S8 after cycle 1 | 530 | 22 | 108 | 341 | 38 | 18 | 3 | 9 |
| S8 after cycle 2 | 541 | 23 | 111 | 347 | 38 | 18 | 3 | 9 |
| S8 after cycle 3 | 546 | 25 | 114 | 348 | 38 | 18 | 3 | 9 |
| S9 5 min later | 547 | 25 | 115 | 348 | 38 | 18 | 3 | 9 |

Working set (MB), total of all processes:

| Scenario | Total | Main |
|---|---|---|
| S1 idle | 524 | 44 |
| S2 settings | 615 | 47 |
| S3 picker | 588 | 65 |
| S4 screenshot editor | 671 | 54 |
| S5 recording | 708 | 174 |
| S6 video editor | 799 | 77 |
| **S7 idle again** | 708 | 69 |
| S8 after cycle 1 | 721 | 69 |
| S8 after cycle 2 | 730 | 69 |
| S8 after cycle 3 | 733 | 70 |
| S9 5 min later | 712 | 62 |

CPU (% of one core over 10 s):

| Scenario | Total | Main | Renderers | GPU | Browser | Utility | Crashpad |
|---|---|---|---|---|---|---|---|
| S1 idle | 3.7 | 0.0 | 3.1 | 0.0 | 0.6 | 0.0 | 0.0 |
| S2 settings | 1.2 | 0.2 | 0.0 | 0.0 | 0.9 | 0.2 | 0.0 |
| S3 picker | 0.2 | 0.0 | 0.0 | 0.0 | 0.2 | 0.0 | 0.0 |
| S4 screenshot editor | 0.2 | 0.0 | 0.0 | 0.0 | 0.2 | 0.0 | 0.0 |
| S5 recording | 71.0 | 69.6 | 1.1 | 0.2 | 0.2 | 0.0 | 0.0 |
| S6 video editor | 0.2 | 0.2 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| **S7 idle again** | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| S8 after cycle 1 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| S8 after cycle 2 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| S8 after cycle 3 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| S9 5 min later | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |

Per process (private bytes, MB, median of runs; – = not alive):

| Process | S1 | S3 | S4 | S5 | S6 | S7 | S8.1 | S8.2 | S8.3 | S9 |
|---|---|---|---|---|---|---|---|---|---|---|
| browser | 38 | 38 | 38 | 38 | 39 | 38 | 38 | 38 | 38 | 38 |
| crashpad | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 |
| gpu | 146 | 238 | 197 | 167 | 335 | 344 | 341 | 347 | 348 | 348 |
| main | 16 | 27 | 16 | 186 | 23 | 23 | 22 | 23 | 25 | 25 |
| renderer #5 (picker) | 22 | 25 | 23 | 25 | 25 | 25 | 28 | 30 | 30 | 31 |
| renderer #6 (recording ready) | 25 | 25 | 25 | 29 | 29 | 29 | 30 | 31 | 33 | 33 |
| renderer #7 (recording pill) | 25 | 25 | 25 | 27 | 28 | 28 | 28 | 28 | 28 | 28 |
| renderer #8 (recording outline) | 21 | 22 | 22 | 22 | 22 | 22 | 22 | 23 | 23 | 23 |
| renderer #9 | – | – | – | – | – | – | – | – | – | – |
| renderer #10 | – | – | 34 | – | – | – | – | – | – | – |
| renderer #12 | – | – | – | – | 35 | – | – | – | – | – |
| utility network.mojom.NetworkService | 11 | 11 | 11 | 11 | 11 | 11 | 11 | 11 | 11 | 11 |
| utility storage.mojom.StorageService | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 |

Picker timings over all picker opens (1 runs), ms:

- shortcut→overlay visible: median 93, 79–104 (n=8)
- shortcut→frozen ready: median 80, 72–90 (n=8)
