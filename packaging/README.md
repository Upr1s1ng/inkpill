# Packaging

- `scoop-inkpill.json` - Scoop manifest (portable zip, `checkver`/`autoupdate` read `SHA256SUMS.txt`). Host it in a bucket repo, then `scoop install <bucket>/inkpill`.
- `winget/Upr1s1ng.Inkpill.yaml` - winget singleton manifest template for a `microsoft/winget-pkgs` PR.
- `msix/` (repo root) - MSIX packaging script used by the release workflow.
- The release also publishes `inkpill-portable-x64.zip` (settings stay in `data\` next to the exe).

`release.yml` runs `fill_manifests.py` on every `v*` tag, so both manifests carry the version and hash of the latest release.
