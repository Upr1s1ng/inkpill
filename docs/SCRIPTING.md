# Scripting

While Inkpill runs, other programs can show a peek on the island:

```powershell
inkpill.exe --notify "Build finished" "all tests green"
inkpill.exe --progress 40 "Exporting video"
inkpill.exe --status "Building"
inkpill.exe --clear
inkpill.exe --timer 5 "Tea"
```

**Ask a question.** `--ask` waits until you click a button on the island and prints its text:

```powershell
$answer = inkpill.exe --ask "Deploy to production?" --buttons Yes,No --wait 60
if ($answer -eq "Yes") { .\deploy.ps1 }
```

One to four buttons (*Yes* and *No* if you give none) and up to 240 letters of text. `--wait` is in seconds, 300 if you leave it out. The exit code is 0 for an answer, 1 when nobody answered or Inkpill isn't running, and 2 for wrong arguments. The question waits while the island is open, hidden or in Do not disturb. PowerShell only waits when the answer is used, as above; batch files always do.

These write one line to the local pipe `\\.\pipe\inkpill` (current user only, no remote clients), so any tool can do the same: `notify <title>|<subtitle>` or `progress <0-100> <label>`.
