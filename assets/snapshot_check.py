"""Checks the pictures `inkpill.exe --snapshot` wrote.

    snapshot_check.py DIR...                    every state was drawn, at the same set of names
    snapshot_check.py --compare OLD NEW --out D  writes old | new for each state that changed
"""
import os
import sys

from PIL import Image, ImageChops


def names(d):
    # "44_tab_music.png" -> "tab_music": the number shifts when a state is added.
    return {f.split("_", 1)[1]: os.path.join(d, f) for f in os.listdir(d) if f.endswith(".png")}


def check(dirs):
    want = None
    for d in dirs:
        got = names(d)
        if len(got) < 100:
            sys.exit(f"{d}: only {len(got)} pictures")
        if want is not None and set(got) != want:
            sys.exit(f"{d}: other states than {dirs[0]}: {sorted(set(got) ^ want)}")
        want = set(got)
        for name, path in got.items():
            colours = Image.open(path).convert("RGB").resize((160, 120)).getcolors(160 * 120)
            # The line auto-hide leaves is almost nothing by design.
            if len(colours) < 40 and name != "edge_line.png":
                sys.exit(f"{path}: looks blank")
        print(f"{d}: {len(got)} pictures ok")


def compare(old, new, out):
    a, b = names(old), names(new)
    changed = 0
    for name in sorted(b):
        after = Image.open(b[name]).convert("RGB")
        before = Image.open(a[name]).convert("RGB") if name in a else Image.new("RGB", after.size)
        if before.size == after.size:
            diff = ImageChops.difference(before, after).convert("L").point(lambda v: 255 if v > 24 else 0)
            # Clocks and running bars always move a little.
            if diff.histogram()[255] < after.width * after.height * 0.002:
                continue
        changed += 1
        os.makedirs(out, exist_ok=True)
        pair = Image.new("RGB", (before.width + after.width, max(before.height, after.height)))
        pair.paste(before, (0, 0))
        pair.paste(after, (before.width, 0))
        pair.save(os.path.join(out, name))
        print("changed:", name)
    print(f"{changed} of {len(b)} states changed; missing now: {sorted(set(a) - set(b))}")


if __name__ == "__main__":
    if sys.argv[1] == "--compare":
        compare(sys.argv[2], sys.argv[3], sys.argv[5])
    else:
        check(sys.argv[1:])
