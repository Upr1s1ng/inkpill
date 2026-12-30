"""Puts a release's version and hash into the Scoop and winget manifests.

    python packaging/fill_manifests.py 0.1.82 dist/SHA256SUMS.txt
    python packaging/fill_manifests.py --test

release.yml runs it on every v* tag and commits the result.
"""

import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).parent
SCOOP = HERE.parent / "bucket" / "inkpill.json"
WINGET = {k: HERE / "winget" / f"Upr1s1ng.Inkpill{k}.yaml" for k in ("", ".installer", ".locale.en-US")}
ZIP = "inkpill-portable-x64.zip"
EXE = "inkpill.exe"


def hash_of(sums: str, file: str) -> str:
    m = re.search(r"\b([0-9a-fA-F]{64})\s+\*?" + re.escape(file) + r"\s*$", sums, re.M)
    if not m:
        raise SystemExit(f"SHA256SUMS.txt has no line for {file}")
    return m.group(1).lower()


def swap(text: str, pattern: str, new: str, name: str) -> str:
    text, n = re.subn(pattern, lambda m: m.group(1) + new, text, flags=re.M)
    if n != 1:
        raise SystemExit(f"{name}: expected one match for {pattern}, found {n}")
    return text


def fill(scoop: str, winget: dict[str, str], version: str, sums: str) -> tuple[str, dict[str, str]]:
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise SystemExit(f"not a version: {version}")
    # The leading digit keeps Scoop's own "v$version" template out of it.
    url = r"(releases/download/v)\d[0-9.]*(?=/)"
    scoop = swap(scoop, r'^(\s*"version": ")[^"]*', version, "scoop version")
    scoop = swap(scoop, url, version, "scoop url")
    scoop = swap(scoop, r'^(\s*"hash": ")[^"]*', hash_of(sums, ZIP), "scoop hash")
    winget = {k: swap(t, r"^(PackageVersion: ).*?(?=\r?$)", version, f"winget{k} version") for k, t in winget.items()}
    inst, text = ".installer", ".locale.en-US"
    winget[inst] = swap(winget[inst], url, version, "winget url")
    winget[inst] = swap(winget[inst], r"^(\s*InstallerSha256: ).*?(?=\r?$)", hash_of(sums, EXE).upper(), "winget hash")
    winget[text] = swap(winget[text], r"(releases/tag/v)\d[0-9.]*", version, "winget notes")
    return scoop, winget


def read() -> tuple[str, dict[str, str]]:
    return SCOOP.read_text("utf-8"), {k: p.read_text("utf-8") for k, p in WINGET.items()}


def test() -> None:
    sums = "\ufeff" + "a" * 64 + f"  {EXE}\r\n" + "c" * 64 + "  islet.exe\r\n" + "B" * 64 + f"  {ZIP}\r\n"
    scoop, winget = fill(*read(), "9.8.7", sums)
    data = json.loads(scoop)
    x64 = data["architecture"]["64bit"]
    assert data["version"] == "9.8.7"
    assert x64["hash"] == "b" * 64
    assert x64["url"].endswith(f"/v9.8.7/{ZIP}")
    assert "/v$version/" in data["autoupdate"]["architecture"]["64bit"]["url"]
    assert all("PackageVersion: 9.8.7\n" in t for t in winget.values())
    assert "InstallerSha256: " + "A" * 64 + "\n" in winget[".installer"]
    assert f"/v9.8.7/{EXE}\n" in winget[".installer"]
    assert "/tag/v9.8.7\n" in winget[".locale.en-US"]
    print("ok")


def main() -> None:
    if sys.argv[1:] == ["--test"]:
        return test()
    version, sums = sys.argv[1], Path(sys.argv[2]).read_text("utf-8-sig")
    scoop, winget = fill(*read(), version, sums)
    SCOOP.write_text(scoop, "utf-8", newline="\n")
    for k, t in winget.items():
        WINGET[k].write_text(t, "utf-8", newline="\n")
    print(f"manifests point at v{version}")


if __name__ == "__main__":
    main()
