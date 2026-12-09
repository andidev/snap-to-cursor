Runs: 1 (1). Memory: private bytes, MB.

| Scenario | Total | Main | Renderers | GPU | Browser | Utility | Crashpad | Webview processes |
|---|---|---|---|---|---|---|---|---|
| S1 idle | 379 | 19 | 147 | 150 | 41 | 19 | 3 | 11 |
| S2 settings | 357 | 19 | 148 | 131 | 38 | 19 | 3 | 11 |
| S3 picker | 463 | 28 | 151 | 223 | 39 | 19 | 3 | 11 |
| S4 screenshot editor | 497 | 25 | 185 | 225 | 41 | 19 | 3 | 12 |
| S5 recording | 623 | 203 | 158 | 200 | 40 | 19 | 3 | 11 |
| S6 video editor | 729 | 41 | 193 | 432 | 41 | 19 | 3 | 12 |
| **S7 idle again** | 689 | 40 | 163 | 425 | 40 | 19 | 3 | 11 |
| S8 after cycle 1 | 705 | 41 | 172 | 429 | 41 | 19 | 3 | 11 |
| S8 after cycle 2 | 711 | 41 | 179 | 429 | 41 | 19 | 3 | 11 |
| S8 after cycle 3 | 719 | 42 | 182 | 433 | 41 | 19 | 3 | 11 |
| S9 5 min later | 724 | 43 | 186 | 433 | 41 | 19 | 3 | 11 |

Working set (MB), total of all processes:

| Scenario | Total | Main |
|---|---|---|
| S1 idle | 694 | 49 |
| S2 settings | 689 | 49 |
| S3 picker | 738 | 67 |
| S4 screenshot editor | 823 | 57 |
| S5 recording | 867 | 184 |
| S6 video editor | 958 | 88 |
| **S7 idle again** | 880 | 87 |
| S8 after cycle 1 | 893 | 88 |
| S8 after cycle 2 | 902 | 88 |
| S8 after cycle 3 | 905 | 89 |
| S9 5 min later | 881 | 65 |

CPU (% of one core over 10 s):

| Scenario | Total | Main | Renderers | GPU | Browser | Utility | Crashpad |
|---|---|---|---|---|---|---|---|
| S1 idle | 5.6 | 1.4 | 3.9 | 0.0 | 0.3 | 0.0 | 0.0 |
| S2 settings | 1.2 | 0.3 | 0.3 | 0.0 | 0.5 | 0.2 | 0.0 |
| S3 picker | 1.6 | 0.6 | 0.6 | 0.2 | 0.0 | 0.2 | 0.0 |
| S4 screenshot editor | 2.2 | 0.8 | 0.9 | 0.0 | 0.5 | 0.0 | 0.0 |
| S5 recording | 76.1 | 75.1 | 0.6 | 0.0 | 0.3 | 0.0 | 0.0 |
| S6 video editor | 1.4 | 0.6 | 0.2 | 0.2 | 0.5 | 0.0 | 0.0 |
| **S7 idle again** | 1.9 | 0.6 | 0.3 | 0.2 | 0.6 | 0.2 | 0.0 |
| S8 after cycle 1 | 2.0 | 1.1 | 0.5 | 0.0 | 0.5 | 0.0 | 0.0 |
| S8 after cycle 2 | 1.6 | 0.9 | 0.3 | 0.0 | 0.3 | 0.0 | 0.0 |
| S8 after cycle 3 | 1.4 | 0.8 | 0.3 | 0.0 | 0.2 | 0.2 | 0.0 |
| S9 5 min later | 1.7 | 1.1 | 0.3 | 0.0 | 0.2 | 0.2 | 0.0 |

Per process (private bytes, MB, median of runs; – = not alive):

| Process | S1 | S3 | S4 | S5 | S6 | S7 | S8.1 | S8.2 | S8.3 | S9 |
|---|---|---|---|---|---|---|---|---|---|---|
| browser | 41 | 39 | 41 | 40 | 41 | 40 | 41 | 41 | 41 | 41 |
| crashpad | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 |
| gpu | 150 | 223 | 225 | 200 | 432 | 425 | 429 | 429 | 433 | 433 |
| main | 19 | 28 | 25 | 203 | 41 | 40 | 41 | 41 | 42 | 43 |
| renderer #5 (picker) | 22 | 25 | 23 | 24 | 24 | 24 | 25 | 27 | 26 | 26 |
| renderer #6 (recording ready) | 25 | 25 | 25 | 29 | 30 | 30 | 31 | 31 | 31 | 31 |
| renderer #7 (recording pill) | 21 | 22 | 22 | 23 | 23 | 23 | 24 | 25 | 24 | 24 |
| renderer #8 (recording outline) | 22 | 23 | 23 | 23 | 23 | 23 | 23 | 23 | 23 | 24 |
| renderer #9 | 30 | 30 | 30 | 31 | 32 | 33 | 35 | 37 | 40 | 42 |
| renderer #10 | 27 | 27 | 28 | 28 | 29 | 31 | 34 | 37 | 38 | 40 |
| renderer #11 | – | – | 34 | – | – | – | – | – | – | – |
| renderer #13 | – | – | – | – | 33 | – | – | – | – | – |
| utility network.mojom.NetworkService | 12 | 11 | 11 | 11 | 11 | 11 | 12 | 12 | 11 | 11 |
| utility storage.mojom.StorageService | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 | 7 |

Picker timings over all picker opens (1 runs), ms:

- shortcut→frozen ready: median 74.5, 62–90 (n=8)
- shortcut→overlay visible: median 93.5, 75–109 (n=8)
