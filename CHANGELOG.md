# Changelog

Newest first. The latest section is shown in Settings > About.

## 0.1.89

- Fixed: Inkpill did not start on Windows 10 before version 1709 ("The procedure entry point UiaRaiseNotificationEvent could not be located")
- Inkpill no longer needs the Visual C++ runtime (`VCRUNTIME140.dll`), which some PCs lack

## 0.1.88

- Much less processor time while music plays: only the parts of the closed island that move are drawn again. With lyrics it went from 13.4 % to 2.8 % of one core in our test. The open island costs as much as before
- A short setup on the first run: how the island looks, what it shows, and which extras are on. Every step can be skipped, and Settings > About starts it again
- Quiet hours start and end when you like, and messages wait while a focus round runs
- Scripts can ask: `inkpill.exe --ask "Deploy?" --buttons Yes,No` waits for your click and prints the answer
- Tasks, Shelf and Controls are only as tall as what is in them, and empty lists say what to do. New Home, Tasks and Shelf icons
- The island goes back to its place after the PC wakes up and after Explorer restarts
- Fixed: a permission card from an AI agent stayed on the island after the agent had been stopped
- Copies installed with Scoop or winget say how to update instead of replacing themselves

## 0.1.87

- Connect your calendar: copy its private iCal link (Google, Outlook, iCloud) and press Paste link in Settings > Integrations. It is stored encrypted and read every 15 minutes
- Today's events on Home, a countdown on the closed island, and a Join button on the alert for Teams, Zoom, Meet and Webex
- Search finds installed apps, files, open windows, copied text, settings and commands in one list. Arrow keys choose, Enter opens, Ctrl+Enter shows a file in its folder, and ? at the start goes to the web
- Clipboard history: click to paste into the window you were in (Shift+click only copies), search it, drag text out, and list programs that are never recorded. Password managers are recognised by their program too
- Shelf files: zip, copy the path, share, move to the Recycle Bin; resize or convert pictures and copy the text in them. The original is never changed
- Send to phone (off by default): scan a code and your phone gets the files over your own Wi-Fi. A random address, one device, ten minutes, not encrypted; docs/SEND_TO_PHONE.md has the details

## 0.1.86

- Notifications show the app's own logo and up to two lines of text
- One-time codes: when a notification holds one, press Copy code. The code stays out of the clipboard history, here and in Windows, and is never written anywhere
- A bell in the open island lists what came in, grouped by app, until you clear it or close Inkpill. Click one to open it
- Quick controls in the Controls tab: Wi-Fi, Bluetooth, microphone mute, dark mode, and keeping the PC awake for a while. A cup on the closed island shows that it is kept awake
- Pick the sound output and the microphone in Controls
- New shortcut to mute the microphone (Ctrl+Alt+U, with Extra shortcuts on)
- Seeing notifications twice? Settings > Alerts opens the page where Windows' own pop-ups can be switched off

## 0.1.85

- Claude Code and Codex on the island (off until you press Connect in Settings > Integrations): a quiet dot while they work, a clear note when one needs you, is done or has failed. Click it to go to its window
- Allow or deny what an agent asks for, with the whole command or file in view. If you don't answer in time, it asks in its own window as usual
- Connecting shows every line that will be added, saves a copy of the file first, and Disconnect takes out only those lines
- Optional: how much of Claude Code's 5-hour and 7-day limits is used, in Settings or in a slot of the closed island

## 0.1.84

- Choose what the closed island shows on the left, in the centre and on the right: clock, date, battery, device battery, weather, next event, next task, processor, memory, network, water, focus or eyes (Settings > Closed island)
- Two things at once: the second one, such as a timer while music plays, sits in a small bubble beside the island. Click it to swap them
- Auto-hide: always, over maximised windows, or over apps you list. Point at the top edge to bring the island back; alerts still show
- Optional thin line over borderless games with the time, timer, battery, load and who is talking on Discord (off by default)
- Several displays: the island can follow the pointer
- Movement can be Springy, Quick or Calm (no bounce)
- Fixed: a running timer hid the music and calls

## 0.1.83

- Bluetooth alerts show how full the device's battery is, when the device says
- Controls lists connected headphones, mice, keyboards and controllers with their battery levels
- One warning at 20% per discharge, kept for later during Do not disturb
- Bluetooth Low Energy devices are noticed too

## 0.1.82

- Alerts that arrive while the island is open or hidden are kept: "3 while you were away"
- Do not disturb in Windows is respected without turning on quiet hours
- Shortcuts: click one in Settings to change it, and see when another app has taken it
- Shuffle and repeat work without linking Spotify, in any player that offers them
- The search box lists matching commands while you type
- Calendar: time zones, skipped dates, monthly and yearly events, and all-day events are right
- The island hangs below a taskbar at the top of the screen instead of covering it
- Fixed: a meeting alert could be lost, and a large calendar slowed Inkpill down

## 0.1.81

- The app has a new name: Inkpill
- Settings, tasks, linked accounts and "start with Windows" carry over
- Scripts that write to the island's pipe need its new address, `\\.\pipe\inkpill`
- Light theme: coloured text and icons are dark enough to read
- The Style setting that joins the island to the top edge is now called Edge

## 0.1.80

- Uses about 100 MB less memory, but more processor time while open (Appearance > Drawing switches back to the graphics card)
- Full-screen lyrics, optional translation under each line, word timing when the lyrics have it
- The music bars can follow the real sound (Music & Focus)
- Spotify drawer: recently played songs, and a device picker
- Podcasts and long mixes get -15 / +30 second buttons; browser titles lose "(Official Video)"
- The player you pick is remembered
- Clipboard: pin entries, and copied pictures are kept too
- Shelf: picture previews, and missing files are marked
- Command bar: `snip`, `pick` (colour from the screen) and `tr good night to german`
- About shows how much network data Inkpill has used
- Fixed: a damaged calendar file could close Inkpill

## 0.1.79

- Windows notifications can appear on the island, with Open and per-app mute (off by default)
- Live activities: call timer for meeting apps, browser downloads, progress from your scripts
- Alerts wait their turn instead of replacing each other; swipe up or right-click to dismiss
- Home: weather and system cards, and you choose the order
- Settings: search, restore defaults per page, display choice, font, see-through background, custom accent
- Full keyboard control of the open island and Settings, Narrator support, high contrast
- Click-to-open: hover for previous, play and next; drag along the bar to seek
- Fixed: opening the island right after it closed could shut it again
- Fixed: the update alert's Open button opened your last download instead

## 0.1.78

- The island steps aside for tabs and buttons underneath it
- Minimal bar no longer stretches with the lyrics
- Volume alerts are instant, GPU use in Controls, names on icon buttons
