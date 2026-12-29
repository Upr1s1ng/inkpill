"""Cuts light-theme frames to match every screenshot the site shows, into src/shots/light.

    inkpill.exe --snapshot DARK
    INKPILL_SNAP_LIGHT=1 inkpill.exe --snapshot LIGHT
    python assets/light_shots.py DARK LIGHT        (in site/)

Each existing (dark) screenshot is found again in the dark run, which says where to cut the light one.
"""
import glob
import os
import sys

import numpy as np
from PIL import Image

NAMES = {  # screenshot -> state in the snapshot run
    "home": "tab_home", "music": "tab_music", "controls": "tab_controls", "discord": "tab_discord", "command-bar": "home_cmd_calc",
    "tasks": "tab_tasks", "water": "tab_water", "collapsed-lyrics": "edge_lyrics", "peek-screenshot": "peek_image", "settings": "settings_window_p0",
    "focus": "tab_timer_quickrun", "full-screen-lyrics": "big_lyrics", "home-cards": "home_reordered", "job": "edge_job",
    "notification": "peek_toast", "playlists": "tab_music_lists", "shelf": "tab_shelf", "search": "home_cmd_find", "calendar": "home_day", "volume": "hud_volume",
}


def runs(d):
    return {os.path.basename(p).split("_", 1)[1][:-4]: p for p in glob.glob(os.path.join(d, "*.png"))}


def pixels(p):
    return np.asarray(Image.open(p).convert("RGB")).astype(np.int16)


def place(small, big):
    """Where `small` was cut from `big`, and how far off it is (mean colour steps)."""
    h, w = small.shape[:2]
    if h > big.shape[0] or w > big.shape[1]:
        sys.exit(f"{w}x{h} doesn't fit in the snapshot; run the screenshots again")
    best = None
    for y in range(0, min(big.shape[0] - h, 40) + 1):
        for x in range(0, big.shape[1] - w + 1):
            e = np.abs(big[y:y + h:9, x:x + w:9] - small[::9, ::9]).mean()
            if best is None or e < best[0]:
                best = (e, x, y)
    return best


dark, light = runs(sys.argv[1]), runs(sys.argv[2])
os.makedirs("src/shots/light", exist_ok=True)
for p in sorted(glob.glob("../docs/screenshots/*.png") + glob.glob("src/shots/*.png")):
    name = os.path.basename(p)[:-4]
    small, state = pixels(p), NAMES[name]
    e, x, y = place(small, pixels(dark[state]))
    if e > 4:
        sys.exit(f"{name}.png is not {state} (off by {e:.1f})")
    h, w = small.shape[:2]
    Image.open(light[state]).convert("RGB").crop((x, y, x + w, y + h)).save(f"src/shots/light/{name}.png", optimize=True)
    print(f"{name:18} {state:24} at {x},{y}  off by {e:.2f}")
