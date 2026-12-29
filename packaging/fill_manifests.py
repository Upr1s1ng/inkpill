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
SCOOP = HERE / "scoop-inkpill.json"
WINGET = HERE / "winget" / "Upr1s1ng.Inkpill.yaml"
ZIP = "inkpill-portable-x64.zip"


def zip_hash(sums: str) -> str:
    m = re.search(r"\b([0-9a-fA-F]{64})\s+\*?" + re.escape(ZIP) + r"\s*$", sums, re.M)
    if not m:
        raise SystemExit(f"SHA256SUMS.txt has no line for {ZIP}")
    return m.group(1).lower()


def swap(text: str, pattern: str, new: str, name: str) -> str:
    text, n = re.subn(pattern, lambda m: m.group(1) + new, text, flags=re.M)
    if n != 1:
        raise SystemExit(f"{name}: expected one match for {pattern}, found {n}")
    return text


def fill(scoop: str, winget: str, version: str, sha: str) -> tuple[str, str]:
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise SystemExit(f"not a version: {version}")
    # The leading digit keeps Scoop's own "v$version" template out of it.
    url = r"releases/download/v)\d[0-9.]*(?=/)"
    scoop = swap(scoop, r'^(\s*"version": ")[^"]*', version, "scoop version")
    scoop = swap(scoop, r"(" + url, version, "scoop url")
    scoop = swap(scoop, r'^(\s*"hash": ")[^"]*', sha, "scoop hash")
    winget = swap(winget, r"^(PackageVersion: ).*?(?=\r?$)", version, "winget version")
    winget = swap(winget, r"(" + url, version, "winget url")
    winget = swap(winget, r"^(\s*InstallerSha256: ).*?(?=\r?$)", sha, "winget hash")
    return scoop, winget


def test() -> None:
    sums = "\ufeff" + "a" * 64 + "  inkpill.exe\r\n" + "B" * 64 + f"  {ZIP}\r\n"
    scoop, winget = fill(SCOOP.read_text("utf-8"), WINGET.read_text("utf-8"), "9.8.7", zip_hash(sums))
    data = json.loads(scoop)
    x64 = data["architecture"]["64bit"]
    assert data["version"] == "9.8.7"
    assert x64["hash"] == "b" * 64
    assert x64["url"].endswith(f"/v9.8.7/{ZIP}")
    assert "/v$version/" in data["autoupdate"]["architecture"]["64bit"]["url"]
    assert "PackageVersion: 9.8.7\n" in winget
    assert "InstallerSha256: " + "b" * 64 + "\n" in winget
    assert f"/v9.8.7/{ZIP}\n" in winget
    print("ok")


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        test()
    elif len(sys.argv) == 3:
        sha = zip_hash(Path(sys.argv[2]).read_text("utf-8-sig"))
        out = fill(SCOOP.read_text("utf-8"), WINGET.read_text("utf-8"), sys.argv[1], sha)
        for path, text in zip((SCOOP, WINGET), out):
            path.write_text(text, "utf-8", newline="\n")
        print(f"{sys.argv[1]} {sha}")
    else:
        raise SystemExit(__doc__)
