# Optional setup

Inkpill works fully out of the box. Discord and Spotify need a free developer app **of your own**, because Discord and Spotify only allow remote control through an app you own (a shared one would hit their per-app limits). Each guide below takes about five minutes, is done once, and keeps everything on your PC.

| I want... | Guide | You need |
| --- | --- | --- |
| Mute / deafen / leave, see who is in the call, per-person volume | [Link Discord](#link-discord) | Discord **desktop** app |
| Spotify's real in-app volume, shuffle, repeat, like, playlists | [Link Spotify](#link-spotify) | Spotify **Premium** |
| See when Claude Code or Codex needs you, and answer from the island | [Connect an AI agent](#connect-an-ai-agent) | Claude Code or Codex on this PC, one click |

> **Before you start:** open Inkpill's Settings window (click the gear icon, or right-click the tray icon > *Settings*) and go to the **Integrations** page. The *Connect* buttons are there.

## Link Discord

<img src="screenshots/discord.png" alt="Discord tab" width="560"/>

**What you get:** a **Discord** tab showing your voice channel and who is in it, with **Mute / Deafen / Leave**, your own **Mic** and **Speakers** sliders, and a volume slider (and mute) for **each person**. Optional avatars of whoever is talking appear beside the island.

### Part 1: create the Discord app (website)

1. Go to the [Discord Developer Portal](https://discord.com/developers/applications) and sign in.
2. Click **New Application** (top right).
3. Name it `Inkpill`, tick the terms box, click **Create**.
4. In the left menu click **OAuth2**.
5. Find the **Redirects** box. Click **Add Redirect** and type exactly:
   ```
   http://localhost
   ```
6. Click **Save Changes** at the bottom of the page.
7. On the same page, copy the **Client ID** (a long number) and keep it somewhere handy.
8. Click **Reset Secret**, confirm, and copy the **Client Secret**. Discord shows it only once.

### Part 2: give the two values to Inkpill

1. Make sure the **Discord desktop app** is running (the website version does not work).
2. In Inkpill: **Settings > Integrations > Discord > Connect**. Notepad opens with a file called `discord.json`.
3. Paste your values between the quotes:
   ```json
   {
     "client_id": "123456789012345678",
     "client_secret": "your-secret-here"
   }
   ```
4. Save the file (`Ctrl+S`) and close Notepad.
5. Within a few seconds Discord shows an **Authorize** window. Click **Authorize**.
6. Open Inkpill's **Discord** tab. In Settings the row now says **Linked**.

Join a voice channel and the tab fills in. To undo everything press **Unlink** in the same row.

**Only the owner of the Discord app can authorize it, which is you. You do not need to share anything with friends.**

<details>
<summary><b>Discord is not working?</b></summary>

| What you see | Fix |
| --- | --- |
| *Redirect mismatch* | In the portal, OAuth2 > Redirects must contain exactly `http://localhost`, and you must have pressed **Save Changes**. |
| *Invalid Client ID* | You pasted the secret, or an incomplete number. The Client ID is the long number at the top of the OAuth2 page. |
| No Authorize window | Use the Discord **desktop** app, keep it running, and wait ~10 seconds. If you closed the window by accident press **Unlink**, then **Connect** again. |
| *Not in a call* while you are in one | Leave and rejoin the channel once after linking. |
| Per-person sliders do nothing | They only change what *you* hear. If they still fail, press **Unlink** and link again so the voice permissions are re-granted. |

Your secret and token stay in `%LOCALAPPDATA%\Inkpill` (the token is encrypted with Windows DPAPI). The Home tab can also show a small mute/deafen card (**Settings > Integrations > Discord controls on Home**).

</details>

## Link Spotify

**What you get:** Spotify's **real in-app volume slider** on the Music and Home tabs (Windows alone can only move the mixer volume), plus **shuffle, repeat, like**, a **playlist drawer** (play, pin, add the current song), an **Up next** queue, and command-bar `sp <song>`, `queue <song>`, `play <playlist>`.

**Requirements:** a **Spotify Premium** account (Spotify only allows remote volume control for Premium, and developer apps need it too). Without linking, Inkpill still shows what is playing and moves Spotify's mixer volume.

### Part 1: create the Spotify app (website)

1. Go to the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard) and log in with the account you listen with.
2. Click **Create app**.
3. **App name:** `Inkpill`. **App description:** anything, e.g. `Inkpill volume control`.
4. **Redirect URIs:** paste exactly the line below and click **Add**:
   ```
   http://127.0.0.1:43821/callback
   ```
   (Inkpill also copies this line to your clipboard when you first press *Connect*, so you can simply paste it.)
5. Under *Which API/SDKs are you planning to use?* tick **Web API**.
6. Tick the terms box and click **Save**.
7. Open your new app, click **Settings**, and **copy the Client ID**. You do not need the secret.

### Part 2: link it in Inkpill

1. In Inkpill: **Settings > Integrations > Spotify > Connect**. (The first press opens the dashboard and copies the redirect line. If you already did Part 1, go straight on.)
2. With the **Client ID still on your clipboard**, press **Connect** again. Inkpill reads the ID from the clipboard.
3. Your browser opens a Spotify page. Click **Agree**.
4. Come back to Inkpill: the row says **Linked**.
5. Play something in Spotify and open the **Music** tab: the volume slider now moves Spotify's own slider.

**Linked before v0.1.16, or adding songs to playlists doesn't work?** Press **Connect** once more to grant the newer playlist permissions.

<details>
<summary><b>Spotify is not working?</b></summary>

| What you see | Fix |
| --- | --- |
| *Port 43821 is busy* | Another program is using that port. Close it (or restart your PC) and press **Connect** again. |
| *INVALID_CLIENT* or a redirect error in the browser | The Redirect URI in the dashboard must be exactly `http://127.0.0.1:43821/callback`: **127.0.0.1**, not `localhost`, no trailing slash. Save the app again. |
| *Connect* does nothing the second time | Your clipboard no longer holds the Client ID. Copy it again from the app's **Settings** page in the dashboard. |
| Slider does not move Spotify | Spotify must have an active device: press play once in the Spotify app. |
| Volume control is greyed out in Spotify | Some devices (phones, some speakers) refuse remote volume; Inkpill then falls back to the Windows mixer. |

**Unlink** removes the saved Client ID and tokens (`%LOCALAPPDATA%\Inkpill\spotify*.json`).

</details>

## Connect an AI agent

1. **Settings > Integrations > Claude Code (or Codex) > Connect.** Inkpill shows the exact lines it will add to that program's settings file and where it saves a copy of the file. Nothing is written until you press **Add it**.
2. Codex only: type `/hooks` in Codex once and trust the new entries.
3. Sessions you start from now on show on the island.

When an agent asks for permission, a card shows the whole command or file; scroll if it is long. **Allow** and **Deny** count for that one request, and rules in the agent's own settings still win. If you don't answer within 8 seconds (adjustable), put the card away, or Inkpill isn't running, the agent asks in its own window as always. With several requests, they come one after the other.

**Claude Code limits** (same page) shows how much of the 5-hour and 7-day limits is used. It stands in front of your status line, which goes on working. Claude Code only gives these numbers to subscribers, after the first answer.

**Disconnect** takes out only what Inkpill added.
