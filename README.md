# osu! HUD

An overlay and a launcher for **osu!stable** on Windows, written in Rust. It counts pp, shows your strong and weak skills, picks maps for you and plays your replays with every mistake marked.

**[Download the latest version](../../releases/latest)** and take `osu-HUD.zip`. "Source code" is not the program.

**[Website](https://des1dia.github.io/osu-hud/)**: try the overlay in the browser.

![The overlay: skills, session, map picks and the pp counter](docs/overlay.png)

> [!NOTE]
> Your osu! sign-in keys go only to osu!, and the HUD never sees your password. There are no ads and no analytics. Every address the HUD connects to is listed in [Your data](#your-data).

- [Features](#features)
- [Install](#install)
- [Sign-in](#sign-in)
- [Your data](#your-data)
- [AI](#ai)
- [Risks](#risks)
- [Build](#build)

## Features

### Overlay: Shift + Tab in the game

| Panel | What it shows |
| --- | --- |
| **pp counter** | pp during a play, and pp for 95–100% before it. You choose what it shows |
| **Player** | Strong and weak skills, lost pp, progress by week, and plays worth a retry: one click opens the map |
| **Session** | Your form today and every play of the session, multiplayer too |
| **Maps** | Picks for one goal: training, weak spots, farm, warm-up or challenge. Also search, maps you have not played for a long time, and your own pools |
| **Current map** | What the map trains. After a play: where you missed and why, one click to watch or practice that moment |

- Filters for map picks: skills, mods, stars, length, BPM, AR, OD and CS. Every map says what it trains and why it was picked.
- Ctrl + PageDown and Ctrl + PageUp in song select switch the maps of a pool. Pools also become osu! collections.
- You can move, resize and pin every panel, and set its text size and background.

### Launcher

![Home: rank, pp, skills, plays close to an FC and friends who are online](docs/home.png)

**Home** shows your skills, the plays that were close to an FC, and who is online. Click a play to open its map.

| | |
| --- | --- |
| ![Maps](docs/maps.png) **Maps.** Search like `stars>5 bpm>180 length<2:00`, by artist, mapper, tag, genre and play style | ![Nostalgia](docs/nostalgia.png) **Nostalgia.** Random maps you have not played for months or years |
| ![Trainer](docs/trainer.png) **Trainer.** A copy of a map with another speed, AR, OD, CS and HP. **Practice** loops a hard part at 75, 90 and 100% speed | ![Replay viewer](docs/replay.png) **Replays.** Your skin, every mistake with its cause, slow motion, loops. You choose what is on the picture, with a result window at the end. MP4 export up to 1440p and 120 fps, wide or vertical |

- **Send a replay to a friend** in two clicks, right after a play. They get a code in the osu! chat, and their HUD turns it into a Download button.
- **Autoplay** shows a map before you play it, with a list of its hard parts.
- **My mistakes** finds what goes wrong again and again in many replays.
- A music player on the Maps page, friends and chat with notifications, 6 backgrounds and any accent color.

*The screenshots show made-up maps and players.*

### How the analysis works

It is plain math and fixed rules in the code, and it runs on your computer. There is [no AI](#ai) in it.

- **pp** is counted with [rosu-pp](https://github.com/MaxOhn/rosu-pp).
- **Skills** come from your top 100, or from the scores on your computer if you are not signed in. The HUD compares your best plays of each kind with your overall top 5: 100 means "just as good". Accuracy and Consistency show how little pp you lose to 100s and to misses. A skill needs 3 plays of its kind.
- **Mistakes** are measured. The HUD plays the replay again by the rules of osu!stable and compares every press with the note: "hit 45 ms early", "missed by 12 px". A single note may differ from the game.
- **Labels on maps**, such as Aim or Streams, come from the notes in the map file: distances, rhythm, length, AR, OD and CS. A map that is not downloaded is judged by its numbers only.
- **Map picks** are maps of your level that fit the goal and your filters, sorted by these labels.

## Install

You need Windows 10 or 11, 64-bit, and osu!stable. osu!lazer is not supported.

1. Download `osu-HUD.zip` and unpack it into a normal folder, not into Program Files.
2. Run `osu-hud.exe` and follow the first setup.
3. Press Play. In the game, press Shift + Tab.

While you play, the launcher waits in the tray. Trainer and Watch autoplay from the overlay open in it.

**Updates.** The launcher looks for a new version on GitHub and installs it when you press Update. It accepts only versions signed by the author.

**Start with osu!** is off until you turn it on. It adds one small `osu-hud` process to Windows startup, and that process waits for the game. "Close everything" in the tray menu ends it too.

## Sign-in

Sign-in is optional. It adds your top 100, search over all maps, genres, friends and chat. The overlay, replays, Trainer and autoplay work without it.

1. In the launcher open Settings and press Set up sign-in.
2. In your osu! settings create an OAuth application with any name. Paste the Callback URL that the launcher shows.
3. Copy Client ID and Client Secret into the launcher.
4. Press Sign in with browser and confirm on the osu! website.

Why your own application? osu! gives chat access only to an application that belongs to you. It also means that there is no shared key and no server between you and osu!.

## Your data

In short:

- **Your account is between you and osu!**. You sign in on osu.ppy.sh in your browser. The sign-in keys are on your computer and go only to osu!.
- **Your scores and statistics are counted on your computer.** They are not sent to the author or to anyone else.
- **Only a replay that you send to a friend goes to other servers**, and it is encrypted before that.
- **No analytics, no ads, no automatic crash reports.**

### Where the HUD connects

| Address | When | What it gets |
| --- | --- | --- |
| `osu.ppy.sh` | While the program runs | Requests for recent maps and map files. After sign-in also your keys, to load your profile, top 100, friends and chat |
| `notify.ppy.sh` | After sign-in with chat | Your access key. This is the chat server of osu! |
| `assets.ppy.sh`, `a.ppy.sh`, `b.ppy.sh` | When there is a picture or a preview to load | Requests for map covers, avatars and song previews. No keys |
| `api.github.com`, `github.com` | When the launcher starts, every 6 hours, and when you press Update | Requests for the newest version and its file. Nothing about your account |
| `osu-hud.des1dia.workers.dev` | When you send a replay, take it back, or download one from a friend | An encrypted replay. This server belongs to the author and runs at Cloudflare. No osu! keys |
| `*.relay.n0.iroh.link`, `dns.iroh.link` | While you have shared replays, and when a download is not on the server above | The spare way for replays: a relay of [iroh](https://github.com/n0-computer/iroh). It gets encrypted data and a random ID of your HUD. No osu! keys |
| `localhost:24055` | During sign-in, up to 3 minutes | The answer of osu! from your browser. This is your own computer, and other computers cannot reach it |

Like any website, each of these servers sees your IP address. A friend who gets your replay does not.

Links that you click, such as a map page, open in your browser.

### What the HUD may do in your osu! account

osu! shows these permissions when you sign in:

| Permission | What the HUD does with it |
| --- | --- |
| `public` | Searches maps, loads scores and replays |
| `identify` | Loads your name, rank and pp |
| `friends.read` | Shows your friends and who is online |
| `chat.read` | Shows messages |
| `chat.write` | Sends the messages you write and the codes of replays you send |
| `chat.write_manage` | Opens chats, joins and leaves channels |

They give no access to your password, and the HUD cannot change your profile, friends or scores with them.

### When you send a replay

- An osu! replay file contains your player name, the result, the date, and your cursor and keys during that play. The HUD adds nothing to it.
- The HUD encrypts the file on your computer. The key is only in the chat message, so the server and the relay cannot read the replay.
- The message goes through the osu! chat. Everyone who has the code can download the replay.
- The server deletes the replay after 14 days. Settings, Stop sharing takes everything back earlier.
- The server keeps no request logs: they are turned off.
- While a replay is shared and your HUD runs, it stays connected to the relay, so that the spare way works.

The code of the server is open: [server/worker.js](server/worker.js). You can also [run your own](server/README.md).

### What the HUD reads on your computer

- **The osu! folder**: maps, skins, replays, scores and collections.
- **The osu! settings file**, `osu!.<Windows user>.cfg`: the HUD looks for 8 settings by name and takes only them: Songs folder, three volumes, background dim, skin, cursor size and map hitsounds.
- **Your saved osu! login is not used.** If you let osu! remember you, the same file holds your user name and a [hashed password](https://osu.ppy.sh/wiki/en/Client/Program_files/User_configuration_file). The HUD skips these lines. It does not save them, write them to the log or send them anywhere. Do not share this file with anyone.
- **Downloads**: `.osz` files, to find maps that you have downloaded but not installed.
- **The memory of osu!**: the map, score and state of the game. The HUD only reads it and never changes it.
- **Keys**: in Fullscreen mode, key presses of the osu! window, to notice the shortcuts. In Borderless mode, only the shortcuts and what you type into the overlay. Key presses are not saved or sent.
- **The mouse wheel**, while the overlay is open, for mice whose wheel the game does not pass on.
- **Whether OBS is open**: only by the name of the program. Then the overlay draws the mouse itself, because a recorder can hide it in fullscreen.

### What the HUD saves

| Where | What |
| --- | --- |
| `%APPDATA%\osu-hud-rs` | Settings, pools, map covers, your name and old names, rank, pp and top 100, replays from friends and logs |
| `auth.bin` in the same folder | Client ID, Client Secret and sign-in keys, encrypted by Windows for your Windows user |
| The osu! folder | Your pools in `collection.db`, with a backup before every change. Replays that you save. Maps from Trainer and Practice, as separate sets |
| `Videos\osu! HUD` | Videos that you export |

Logs stay on your computer. If you attach `log.txt` to an issue, look through it first: paths in it can contain your Windows user name.

### Delete everything

1. In Settings press Stop sharing and Sign out, and turn off "Start with osu!".
2. Close the HUD with "Close everything" in the tray menu.
3. Delete the program folder and `%APPDATA%\osu-hud-rs`.
4. Delete the OAuth application in your osu! settings.

### Check it yourself

- All addresses are in the code: [api.rs](src/api.rs) and [social.rs](src/social.rs) for osu! and chat, [web.rs](src/web.rs), [pp.rs](src/pp.rs), [images.rs](src/images.rs) and [launcher.rs](src/launcher.rs) for maps, pictures and previews, [update.rs](src/update.rs) for GitHub, [cloud.rs](src/cloud.rs) and [share.rs](src/share.rs) for replays.
- Resource Monitor in Windows, tab Network, shows the connections of `osu-hud.exe` while it runs.
- You can [build](BUILD.md) the program from this code.

## AI

- **There is no AI in the program.** It runs no AI model and connects to no AI service. It does not collect your scores, replays or messages for AI, and does not send them to one. [How the analysis works](#how-the-analysis-works) is described above.
- **AI helped to make the program.** The code, the texts and the website were written with an AI assistant, Claude. The author decides what the HUD does and tests it in the game. The hit rules are also checked against real replays, see [BUILD.md](BUILD.md).

## Risks

- **osu! has not approved this program.** Fullscreen mode attaches to the game, like the Steam overlay does, so the risk is yours. Borderless or windowed mode is a separate transparent window.
- **The HUD types in song select.** To open a map, it types the map number into the search and clears it. It never types during a play. You can turn this off: Settings, "Open a map in osu!", "With a link".
- **SmartScreen may show a warning**, because the program has no paid code-signing certificate.
- **Maps made with Trainer and Practice are unranked.**

The full guide is in [README.txt](package/README.txt). It is also in the archive. Questions and bugs: [Issues](../../issues).

## Build

See [BUILD.md](BUILD.md). Changes by version: [CHANGELOG.md](CHANGELOG.md).

## License

[MIT](LICENSE). The program also contains libraries with their own licenses. Their texts are in `overlay/THIRD-PARTY.txt` and `NOTICE-fdk-aac.txt` inside the archive, changed copies are listed in [vendor](vendor/README.md).

Thanks to [asdf-overlay](https://github.com/storycraft/asdf-overlay), [rosu-pp](https://github.com/MaxOhn/rosu-pp) and [egui](https://github.com/emilk/egui). [danser-go](https://github.com/Wieku/danser-go), [osu!lazer](https://github.com/ppy/osu), [tosu](https://github.com/tosuapp/tosu) and rosu-memory-lib helped to understand how the game works.

Not affiliated with ppy Pty Ltd.
