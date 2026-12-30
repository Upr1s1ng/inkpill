# Every feature

With pictures: <https://inkpill.pages.dev/features/>

- **Collapsed island** shows what matters: the song title or the **current lyric line** (the island resizes to fit each line, in sync with the slide), timer countdowns, clock, battery, privacy dots when a mic or camera is in use.
- **Your slots:** at rest the island has a left, a centre and a right slot. Pick each one in **Settings > Closed island**: clock, date, battery, device battery, weather, next event, next task, processor, memory, network, water, focus, AI limit, eyes or nothing.
- **Two things at once:** the more important one takes the island, the other sits in a small bubble beside it. Click the bubble to swap them.
- **Auto-hide:** always, over maximised windows, or over apps you list. Point at the top edge to bring the island back; alerts still slide in.
- **Several displays:** pick one, or let the island follow the pointer.
- **Your own lyrics**: drop an `Artist - Title.lrc` file into `%LOCALAPPDATA%\Inkpill\lyrics` and it overrides every online source for that song.
- **Live lyrics** are fetched from [lrclib](https://lrclib.net) with fallbacks (fuzzy matching, then NetEase Music) and cached locally. Lyrics are opt-in (button on the Music tab) and the choice is remembered. A karaoke edge lights each word as it's sung. *Full screen* fills the display with them, and *Translate lyrics* (Settings > Music & Focus) adds your language under each line.
- **Peeks and HUDs:** volume, brightness, Caps Lock, keyboard layout, charger plugged/unplugged, low battery, audio device switched, finished downloads (with *Open*), copied screenshots (with *Save*), USB / Bluetooth / Wi-Fi / VPN changes, water and task reminders.
- **Bluetooth batteries:** the level in the connect alert, a list in Controls, and one warning at 20%. Devices that don't report a level show none.
- **AI agents (opt-in):** a dot while Claude Code or Codex works, a clear note when it needs you, is done or has failed, and a card to allow or deny what it asks for.
- **Notifications (opt-in):** Windows notifications on the island with the app's logo, *Open* and per-app mute. One-time codes get a *Copy code* button and stay out of the clipboard history. The bell lists what came in, in memory only. To stop Windows showing its own pop-ups as well, use **Settings > Alerts > Windows' own pop-ups**.
- **Quick controls:** Wi-Fi, Bluetooth, microphone mute, dark mode, keep the PC awake for a while (a cup on the island shows it), and which speakers and microphone Windows uses.
- **Live activities:** call timer for meeting apps, browser downloads, and progress sent by your own scripts. Alerts queue up; swipe up or right-click to dismiss. Meetings, notifications, downloads and low battery that arrive while the island is open or hidden are kept and shown together afterwards. Windows' *Do not disturb* is respected, quiet hours start and end when you like, and messages wait while a focus round runs.
- **Scripts can ask:** `inkpill.exe --ask "Deploy?" --buttons Yes,No` puts a question on the island, waits for your click and prints the answer ([how](SCRIPTING.md)).
- **Keyboard and Narrator:** Tab, arrows, Enter and Esc work in the open island and in Settings; Narrator reads alerts.
- **Search:** installed apps, files, open windows, copied text, settings and commands in one list. Arrow keys choose, `Enter` opens, `Ctrl+Enter` shows a file in its folder.
- **Calendar (opt-in):** copy your calendar's private iCal link and press *Paste link* in **Settings > Integrations**. Today's events on Home, a countdown on the closed island, and a *Join* button on the alert.
- **Tabs:** Home (weather and system cards, in the order you pick; search, now playing, week strip, gauges, quick launch), Music, Tasks (natural times like `Gym 7pm`), Focus (Pomodoro, timer, stopwatch with laps), Water, Shelf & Clipboard (drag files in and out), Controls, Settings.
- **Clipboard history:** click an entry to paste it into the window you were in, search it, drag text out, pin what should survive a restart, and list programs that are never recorded.
- **Shelf:** zip files, share them, resize or convert pictures, copy the text in a picture. The original is never changed. With *Send to phone* on (off by default), scan a code to get the files on your phone over your own Wi-Fi ([how it is protected](SEND_TO_PHONE.md)).
- **Light:** about 3 % of one processor core and 20 MB of memory while closed with a song playing. See [how much it uses](PERFORMANCE.md), including what it costs while open.
- **Gaming-safe:** hides over fullscreen apps, never steals focus, clicks outside the island pass through. Optional exclusion from screen capture (OBS, Zoom, Teams).
