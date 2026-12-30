# Packaging

- `../bucket/inkpill.json`: Scoop manifest (portable zip; `checkver` and `autoupdate` read `SHA256SUMS.txt`).
- `winget/`: the three winget files (version, installer, locale) for `microsoft/winget-pkgs`.
- `install.ps1`: installer for one user, shipped in the portable zip.
- `../msix/`: MSIX packaging script used by the release workflow.

`release.yml` runs `fill_manifests.py` on every `v*` tag, so these files carry the version and hashes of the latest release. Pull `main` after a release before sending them.

## For the owner to send

Nothing here is submitted automatically.

**Scoop.** This repository works as a bucket, no submission needed:

```powershell
scoop bucket add inkpill https://github.com/Upr1s1ng/inkpill
scoop install inkpill/inkpill
```

Scoop's own Extras bucket asks for about 100 stars or 50 forks first, so wait with that one.

**winget.** Check the files, then copy all three to `manifests/u/Upr1s1ng/Inkpill/<version>/` in a fork of `microsoft/winget-pkgs` and open one pull request:

```powershell
winget validate --manifest packaging\winget
```

**GitHub topics and website link:**

```powershell
gh repo edit Upr1s1ng/inkpill --homepage https://inkpill.pages.dev --add-topic windows-11,windows-10,notch,live-activities,lyrics,media-controls,clipboard-history,command-palette,pomodoro,claude-code,codex
```
