# Troubleshooting

**Windows blocks inkpill.exe (Smart App Control / SmartScreen).** Downloaded unsigned binaries carry a Mark-of-the-Web. Right-click the file, Properties, tick *Unblock*, or run `Unblock-File .\inkpill.exe`. Building locally avoids the mark entirely.

**The island does not show over a game.** By design it hides while a fullscreen app is foreground (Settings > General > *Hide in games*). Exclusive-fullscreen games can also cover it. For a small line over borderless games, turn on *Thin line over games* in Settings > Closed island; if a game isn't recognised, add its program name to the list there.

**Discord controls say "Set up controls".** Follow the Discord guide in the README: create a Discord application, put its client id and secret in `%LOCALAPPDATA%\Inkpill\discord.json`, then press Connect and approve in Discord.

**Spotify volume / shuffle / like do nothing.** Connect Spotify in Settings > Integrations (needs your own dashboard app and Premium). After an update that adds scopes, press *Reconnect*.

**Every notification shows twice.** Inkpill can't switch Windows' own pop-ups off for you, because it could not put that back if it were removed. Open Settings > Alerts > *Windows' own pop-ups* and untick *Show notification banners* for the apps you want only on the island. Leave their notifications on, or Inkpill won't see them either.

**The Wi-Fi or Bluetooth switch does nothing.** Windows must allow it: Settings > Privacy & security > Radios > *Let apps control device radios*. The switches are missing when the PC has no such radio.

**Lyrics are out of sync.** Use the Sync -/+ buttons in the lyrics drawer (saved per song), or *Other version*. You can also drop your own file at `%LOCALAPPDATA%\Inkpill\lyrics\Artist - Title.lrc`.

**The open island feels slow, or uses too much processor time.** Settings > Appearance > Drawing > *Graphics card*. It needs about 100 MB more memory. `inkpill.exe --perf` writes the frame rate and frame times to the log every five seconds.

**Spotify's Recent list asks for a permission.** Links made before 0.1.80 lack it: press *Reconnect* once.

**A song shows no translation.** The free service has a daily limit per connection. Translations are saved with the lyrics, so a song is only sent once.

**Claude Code or Codex doesn't show on the island.** Hooks are read when a session starts, so start a new one. In Codex, type `/hooks` and trust the entries. If Settings > Integrations says *Needs a repair*, Inkpill was moved or renamed: press *Repair*. Claude Code's `disableAllHooks` setting switches hooks off.

**The agent asks in its own window instead of on the island.** That is what happens when the island is open or hidden, during Do not disturb, when the agent's window is already in front, and when *Time to answer* is Off.

**Something crashed.** Settings > About > *Logs* opens the log folder; `crash.log` is written on a panic. *Copy debug info* and *Report a problem* give a ready-to-paste report with no secrets.

**Reset everything.** Settings > About > *Reset settings* (tasks, shelf and links are kept), or delete `%LOCALAPPDATA%\Inkpill\config.json`.
