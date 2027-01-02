# osu! HUD

An overlay and a launcher for **osu!stable** on Windows, written in Rust. pp counter, skill analysis, map picks, replays with your mistakes, autoplay and a map trainer in one program.

**[Download the latest version](../../releases/latest)** and take `osu-HUD.zip`. "Source code" is not the program.

**[Website](https://des1dia.github.io/osu-hud/)**: try the overlay in the browser.

![The overlay: skills, session, map picks and the pp counter](docs/overlay.png)

## Overlay: Shift + Tab in the game

- pp counter during a play, and pp for 95–100% before it. You choose what it shows
- Strong and weak skills, lost pp and plays worth a retry
- Map picks for one goal: training, weak spots, farm, warm-up or challenge. Filters: skills, mods, stars, length, BPM, AR, OD, CS
- Labels on every map: what it trains and why it was picked
- Map pools with your own names. Ctrl + PageDown and Ctrl + PageUp switch maps in song select
- Your form today and every play of the session, multiplayer too
- The last play: where you missed and why, one click to watch or practice that moment
- Panels you can move, resize and pin. Text size and background are set for each panel

## Launcher

| | |
| --- | --- |
| ![Maps](docs/maps.png) **Maps.** Search like `stars>5 bpm>180 length<2:00`, by artist, mapper, tag, genre and play style | ![Nostalgia](docs/nostalgia.png) **Nostalgia.** Random maps you have not played for months or years |
| ![Trainer](docs/trainer.png) **Trainer.** A copy of a map with another speed, AR, OD, CS and HP. **Practice** loops a hard part at 75, 90 and 100% speed | ![Replay viewer](docs/replay.png) **Replays.** Your skin, every mistake with its cause, slow motion, loops and MP4 export up to 1440p and 120 fps |

**Send a replay to a friend** in two clicks, right after a play. They get a code in the osu! chat, and their HUD turns it into a Download button, even if yours is already closed. Only real osu! replays can be sent and received.

Also: autoplay of a map before you play it, mistakes that repeat in many replays, a music player with your maps, friends and chat with notifications, 6 backgrounds and any accent color.

*The screenshots show made-up maps and players.*

## Install

1. Download `osu-HUD.zip` and unpack it into a normal folder, not into Program Files.
2. Run `osu-hud.exe` and follow the first setup.
3. Press Play. In the game, press Shift + Tab.

Sign-in is optional. It adds your top 100, search over all maps, friends and chat.

The launcher looks for a new version on GitHub and installs it in one click. It accepts only versions signed by the author.

While you play, the launcher waits in the tray. Trainer and Watch autoplay from the overlay open in it. "Start with osu!" keeps one small `osu-hud` process that waits for the game; "Close everything" in the tray menu ends it too.

## Good to know

- osu! has not approved this program. **Fullscreen** mode attaches to the game, like the Steam overlay does, so the risk is yours. **Borderless or windowed** mode is a separate transparent window.
- The HUD reads the memory of osu! and never changes it. While the overlay is open, it also reads the mouse wheel from Windows, for mice whose wheel the game does not pass on.
- To open a map, the HUD types its number into the song select search. It never types during a play. You can turn this off in Settings.
- Windows may show a SmartScreen warning, because the program has no paid code-signing certificate.
- Replays you send wait for your friend on a small [server](server/README.md) of this project at Cloudflare, encrypted, for 14 days. If it does not answer, they go from HUD to HUD through a relay of [iroh](https://github.com/n0-computer/iroh). Your friend does not see your IP address, Cloudflare and the relay do. Without sharing, the HUD talks only to osu! and GitHub.
- Maps made with Trainer and Practice are unranked.
- osu!lazer is not supported.
- Settings and logs are in `%APPDATA%\osu-hud-rs`.

The full guide is in [README.txt](package/README.txt). It is also in the archive.

## Build

See [BUILD.md](BUILD.md). Changes by version: [CHANGELOG.md](CHANGELOG.md).

## License

[MIT](LICENSE). The program also contains libraries with their own licenses. Their texts are in `overlay/THIRD-PARTY.txt` and `NOTICE-fdk-aac.txt` inside the archive, changed copies are listed in [vendor](vendor/README.md).

Thanks to [asdf-overlay](https://github.com/storycraft/asdf-overlay), [rosu-pp](https://github.com/MaxOhn/rosu-pp) and [egui](https://github.com/emilk/egui). [danser-go](https://github.com/Wieku/danser-go), [osu!lazer](https://github.com/ppy/osu), [tosu](https://github.com/tosuapp/tosu) and rosu-memory-lib helped to understand how the game works.

Not affiliated with ppy Pty Ltd.
