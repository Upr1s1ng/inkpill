# How much it uses

Version 0.1.88 beside 0.1.87, running at the same moment on the same PC (Windows 11, one 1080p screen at 100 %), measured on 30 December 2026. Processor time is a share of **one** core. Memory is private memory, lowest to highest.

| | 0.1.87 | 0.1.88 | 0.1.88, *Graphics card* |
| --- | --- | --- | --- |
| Closed, nothing playing | 2.3 %, 15-18 MB | 1.4 %, 12-14 MB | 1.3 %, 19-20 MB |
| Closed, a song playing | 7.1 %, 24-35 MB | 1.4 %, 19 MB | 3.5 %, 47-171 MB |
| Closed, a song with lyrics | 13.4 %, 25-38 MB | 2.8 %, 18-20 MB | 6.8 %, 69-176 MB |
| Open on Home, a song playing | 62 %, 40-45 MB | 62 %, 32-40 MB | 17 %, 136 MB |

The island is drawn by the processor unless you choose **Appearance > Drawing > Graphics card**. That saves about 100 MB of graphics driver and is the cheaper way while the island is closed. A song that switches between one and two rows at every line (large lyric text) took 7.1 %, against 17.6 % before. An open island is costly to draw that way, so if you keep it pinned open, choose the graphics card.

How it was measured: copies running off-screen with an invented song, 60 seconds for each closed state and 40 seconds for the open one, after a pause to settle. The PC was busy with other work at the time, and figures move by a few points from run to run. Yours will differ.
