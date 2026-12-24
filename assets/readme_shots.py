"""Copies the README screenshots out of a `inkpill.exe --snapshot <dir>` run, cropped to the island.
Usage: python assets/readme_shots.py <snapshot dir>"""
import sys, glob, os
import numpy as np
from PIL import Image

src = sys.argv[1]
MAP = {  # output name -> snapshot name suffix
    "home": "tab_home", "music": "tab_music", "controls": "tab_controls", "discord": "tab_discord",
    "command-bar": "home_cmd_calc", "tasks": "tab_tasks", "water": "tab_water",
    "collapsed-lyrics": "edge_lyrics", "peek-screenshot": "peek_image", "settings": "settings_window_p0",
}
def find(name):
    for p in sorted(glob.glob(os.path.join(src, "*_" + name + ".png"))):
        if p.endswith("_" + name + ".png") and os.path.basename(p).split("_", 1)[1] == name + ".png":
            return p
for out, name in MAP.items():
    p = find(name)
    im = Image.open(p).convert("RGB")
    if out == "settings":
        im = im.crop((0, 0, 1140, 840))
    else:
        a = np.asarray(im).astype(int)
        ref = a[:, 2:3, :]                      # backdrop is constant per row
        diff = np.abs(a - ref).sum(axis=2) > 30
        ys, xs = np.where(diff)
        pad = 18
        im = im.crop((max(xs.min() - pad, 0), max(ys.min() - pad, 0), min(xs.max() + pad, a.shape[1]), min(ys.max() + pad, a.shape[0])))
    im.save(os.path.join("docs", "screenshots", out + ".png"), optimize=True)
    print(out, im.size)
