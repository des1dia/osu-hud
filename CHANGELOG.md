# Changelog

## 8.8.3

### Fixed
- **The mouse in the overlay no longer disappears while OBS is open** (Fullscreen mode). Some capture methods of OBS take the pointer of Windows away from a fullscreen game. While OBS is open, the overlay draws the mouse itself, so it is on the screen and in the recording.

### Added
- **Recording with OBS**: Settings says which source shows osu! together with the HUD. The launcher shows it once when OBS is open.

## 8.8.2

### Added
- **pp of every replay** in the list of replays and on the page of a map. Counted in the background from the file of the map. Nothing is shown when the map is not installed, the play was not finished, or it had Relax, Autopilot or Autoplay.
- Replays: "Hardest" and "Best play" name their map. A click opens the replay, or the map if osu! no longer has the replay.
- Replays: a button that shows the file in its folder.

### Fixed
- **The numbers of a year count only your scores.** `scores.db` also has plays of other people, for example from replays that were opened in osu!, and their pp could become your "Best play". Your old names count as you. Nostalgia has the same fix.
- Plays with Relax, Autopilot, Autoplay, Cinema and Target Practice are not in these numbers.

## 8.8.1

### Fixed
- **The cursor moves smoothly**, in the viewer and in the video. A replay has about 60 cursor records a second, and the HUD joined them with straight lines. On a fast move the cursor went around corners: a circle on a spinner was a nonagon. Now it follows a curve through all records.
- Motion blur: the softness of notes no longer changes from frame to frame, and numbers stay sharp.
- Video files describe their colors completely, as the format asks.

### Added
- The Video tab says when a size is too heavy for many players: 1440p vertical, or 1440p with 120 frames.

## 8.8.0

### Fixed
- **Exported videos no longer jerk.** Frames with a fast cursor were up to a quarter of a frame late, so notes moved unevenly. Every size and frame rate had this.
- **No more faint prints of old notes.** The video encoder left out small differences, and a shadow of a note stayed where it had been. The same quality now gives a file up to 40% larger.

### Added
- **Look: `Ctrl + Z`** takes back any change, `Ctrl + Y` repeats it.
- **Look: pull a corner** to change the size of a counter, press `R` or the button to turn it by 90 degrees.
- **Result window** after the replay, 1 to 5 seconds, on the screen and in the video: grade, score, accuracy, combo, pp, hits and UR.
- **osu! HUD logo** with a link or a QR code on the picture. Off until you turn it on.
- **Retry: plays can be clicked.** The overlay opens the map in osu!, the launcher opens the page of the map.

### Changed
- **Home shows you**: rank, pp, skills, lost pp, plays close to an FC and progress, with friends who are online next to it.
- **The music player is one line on the Maps page**, with one volume for songs and previews. The list of songs opens with the button on its right.
- New look of Replays: days, covers, grade, mods. The numbers of a year are in one panel, and "All years" adds them up.
- The title bar of the launcher is dark.

## 8.7.0

### Added
- **You choose what is on a replay.** Tab **Look**: turn every counter on or off, drag it on the picture, change its size with the wheel. Three ready sets: All, Main, Nothing. The screen, the wide video and the vertical video each have their own set.
- **Clean picture.** `H` hides all counters at once. In full screen the controls and the mouse pointer go away by themselves.
- **Vertical video**, 9:16, for phones. Tab Video shows the picture exactly as it will be in the file.
- New on the picture: map and player, UR, health, trails of key presses, "Explain every mistake" (in the video too), numbers of your skin for accuracy, combo and pp.
- Mistakes: filters by kind and Practice on every mistake.

### Changed
- New look of the replay viewer: counters, keys, hit timing, time line, buttons, side panel. Mistakes have their own strip under the graph, and the flags A and B can be dragged.
- Sound settings have their own tab. A double click on a slider brings the usual value back.

## 8.6.1

### Fixed
- **Spinners in replays and autoplay use your skin.** Before, every skin got the same large circle with three lines. Both sets of pictures work, the old one (`spinner-circle`, `spinner-background`, `spinner-metre`) and the new one (`spinner-top`, `spinner-middle` and others), with the spin and clear signs. A skin without a spinner gets a smaller, plain one.

### Changed
- From the osu! settings file the HUD keeps only the lines it needs: Songs folder, volume, background dim, skin, cursor size and map hitsounds. Everything else, such as a saved login, is skipped at once.
- README: every address the HUD connects to, what it gets, and what the HUD reads and saves.

## 8.6.0

### Added
- **Send a replay and close the HUD.** An encrypted copy waits for your friend on a server for 14 days. The key is only in the chat message, so the server cannot read the replay. The code of the server is in the folder `server`.

### Changed
- If the server does not answer, replays go straight from HUD to HUD as before. The list of friends then asks you to keep your HUD on.
- "Stop sharing" also takes the copies off the server.
- The codes in the chat are the same: friends with 8.3.0 or newer can still download from you while your HUD runs.

## 8.5.0

### Added
- Pools can be renamed: the pencil next to the list. A new pool asks for its name at once. Its osu! collection gets the new name too, when osu! closes.
- Video export: 1440p, 30 and 120 frames a second, motion blur, Best or Small file, the whole map or only the A–B loop, and an estimate of the file size.
- Session: a click on a play opens its map in osu!.
- Search: ready filters for your level, short maps, long maps and 200+ BPM.
- Nostalgia: "Surprise me" opens one of the maps.

### Changed
- **Last play never opens by itself.** It is a tab of **Current map** now. A small dot shows that there is a new play. "Mistakes after each map" is gone from the settings.
- **Session is a widget of its own**, like Player. Progress moved to Player.
- New bar at the bottom: windows, widgets, **Customize** (it was called Panels), then Launcher and Close. "Stop HUD" is at the end of Customize and asks for a second click.
- New look of Session, Last play, Search and Current map. The line of Last play shows the whole map: point at a mistake to see its cause, click to watch it.
- All panels have the same buttons at the bottom, over the whole width.
- Search: "Filters" is next to the search field, and "Back" is in the same place.

### Fixed
- **Video: broken pixels.** The encoder saved bits on parts of the picture it took for background, and old blocks stayed on the screen. Every frame has the same quality now.
- **Video: uneven movement.** The cursor trail is an even line instead of separate dots, and motion blur fills the gaps between frames.
- **Only osu! replays can be sent.** Before, only the beginning of the file was checked, so other data could hide behind it, or the file could be replaced after sharing. Now the whole file is checked before it is sent and again before it is saved.
- Notes you did not press at all were missing from the statistics of mistakes. So Last play could name the wrong part of the map, and My mistakes counted too few misses. Your replays are counted again once.
- A damaged replay could unpack into gigabytes of memory. It is refused now.
- The scroll bar does not show on panels pinned to the game.

## 8.4.3

### Added
- **Chat messages reach you in any state of the launcher**: open, minimized or in the tray. While osu! is on the screen there is no card, because the game shows messages itself.
- **Close everything** in the menu of the tray icon and in the closing window. It also ends the overlay and the small process that "Start with osu!" keeps in the background. Before, that process stayed without a word.
- Autoplay of a map whose .osz file is in Downloads, with music, before you import it.

### Changed
- The Autoplay button is there only when the map **and** its song are on your computer. For other maps it is hidden.
- New maps work at once: the HUD reads them from the Songs folder and does not wait until osu! saves its list. They appear in the launcher, in search and in the music player right away. An open map page updates itself after the install.

### Fixed
- New maps got the check mark too early: osu! was still unpacking them, or the HUD took its own copy of the map, which has no song. So autoplay was silent. The check mark now means that the map and the song are in place.
- Practice and Trainer stopped with "cannot read the music" on a new map. They now look for the song in the archive too, and wait up to 20 seconds while osu! unpacks it.
- The program could stay in the background after closing. Every way out now ends the process at once. A launcher that hangs in the tray is closed by itself, and a new one opens.
- If "Start with osu!" is off, its old entry in Windows startup is removed.
- The overlay waited 10 minutes for an osu! that did not start. Now 3 minutes.
- The launcher and the overlay could renew the sign-in at the same moment, and you were signed out. An error page of a proxy could do the same.
- After you signed out in the launcher, a running overlay could bring the sign-in back.
- A download that has just begun counted as a downloaded map. A folder left after a deleted map counted as installed.
- "Video is ready" does not cover a map you play any more.

## 8.4.2

### Changed
- Filters in the overlay: a **Back** button is where "Filters" was. The same place opens the filters and leads back to the maps. A click on a goal or on the tab does it too. "Show maps" at the bottom is gone.
- After a change of filters the old list goes away at once, instead of staying until the new one is ready.

### Fixed
- The switches in the small window of the pp counter (Aa) did nothing. Only Panels could change them.
- With Windows fonts, numbers stood lower than the words next to them, and stars in labels were not in the middle.

## 8.4.1

### Added
- **The pp counter shows what you want.** During a map: Only pp, Short, Full, or your own choice of FC, SS, UR, accuracy, 100s and 50s, misses. Before a map: pp for 95, 97, 99 and 100%. The settings are behind the Aa button of the counter and in Panels. With less text the numbers are larger.

### Fixed
- Sliders with two ends in the filters: after moving one end, a press on the other moved the first one to the mouse. The end that a press will take is now larger.

## 8.4.0

### Added
- **Filters for map picks** instead of "Adjust": several skills at once, stars, length, BPM, AR, OD and CS. The filters in use are above the list, a cross removes one. Search has the same filters.
- **Mods**: HD, HR, DT and any combination of them, or no mod. If nothing is chosen, the HUD takes the mods you play most.
- **Skill labels** on every map card: Aim, Speed, Streams, Stamina, High AR, Low AR, Tech and others. Bright ones are the reason why the map is in the list. Hold the mouse over a label to see why it is there.
- **Current map** shows what the map trains and what is inside: jumps, fast notes, sliders.
- **Messages while the launcher is in the tray**: a private message in the osu! chat shows a card with the name and the text. A click opens the chat. It waits while you play a map. Settings, "Messages in the tray", turns it off.
- Arrows, PageUp, PageDown, Home and End scroll the list under the mouse in the overlay.

### Changed
- **New Maps panel**: larger cards with the cover, the difficulty next to the title, all numbers of the map and its labels. A bar shows how much of the training is done.
- The scroll bar stands out from the background.
- The style filter in the launcher takes several styles.
- The chat message with a replay has no link any more, and the HUD sends at most 5 replays a minute.

### Fixed
- In the game, lists in the overlay could ignore dragging and the mouse wheel. If the game does not pass the wheel on, the HUD reads it from Windows while the overlay is open.
- Messages in an open chat counted as read while the launcher was in the tray.

## 8.3.0

### Added
- **Send a replay to a friend.** Overlay: Session, "Last play", "Send to friend". Launcher: Replays, "Send". Your friend gets a message in the osu! chat with a code that starts with `#osu-hud/`. Their HUD turns it into a Download button, then Watch.
- The replay goes from your computer to theirs through a relay ([iroh](https://github.com/n0-computer/iroh)), encrypted. Friends do not see your IP address, the relay does. Nothing is connected while you share nothing.
- A code works for 14 days while your HUD runs, the tray is enough. If your HUD is off, the friend's HUD waits and tries again. Settings, "Shared now" stops sharing.
- "Copy file" in the same list: paste the replay into Discord with Ctrl + V.
- **Replays of failed plays** in "Last play": press F2 on the fail screen of osu!, and the HUD finds the file.

### Fixed
- In a replay of a failed play, the notes after the end were counted as misses.

## 8.2.0

### Added
- **The launcher can stay in the tray.** The close button asks: hide in tray or close. "Do not ask again" remembers the answer, Settings change it.
- **A window about a new version** with Update, What is new and a cross. "Do not show this again" leaves only the Update button.

### Changed
- **There is only one launcher.** Trainer, Watch autoplay and replays from the overlay open in the launcher that is already running or waits in the tray, not in a new copy.
- Play hides the launcher in the tray instead of closing it. In the tray it draws nothing and does not read files. To close it as before, choose Settings, "Close button", "Close".
- **Updates come from GitHub.** The launcher looks for a new version when it starts, shows **Update**, downloads and installs it in one click. Before, you had to put the archive into Downloads.
- Settings: "Check for updates", "What is new" and a link to GitHub.

## 8.1.0

### Added
- **Nostalgia**: random maps you have not played for 6 months to 5 years. In the launcher and in the overlay.
- Lists scroll when you hold the left mouse button and drag, like on a phone.

### Fixed
- Multiplayer matches were not counted as passed. Last play and the final pp also work after a match now.
- The mouse wheel did not work in overlay panels with a changed text size.
- Lists on different pages shared one scroll position.

## 8.0.1

### Added
- Settings: what to do when osu! closes, open the launcher or close the HUD.

### Changed
- The code that judges replays, stacks notes and turns spinners was written anew.
- Alt + F4 closes osu! even when the overlay is open.

### Fixed
- The HUD process could stay after osu! was closed.
- osu! offered "Update" for maps made with Trainer and Practice and replaced them with another map. Delete maps made by older versions and create them again.
- A combo break on a short slider was not shown.

## 8.0.0

### Added
- **Trainer** on the map page: speed 0.5–2.0x, AR, OD, CS and HP, with live stars and pp. The new map goes to osu! as a separate unranked set. With DT, AR and OD can go up to 11.
- **Autoplay on every map**, also from the overlay. A map that is not installed plays without music.
- **Themes**: 6 backgrounds, 7 colors and a custom color.
- **Text size for each panel**: the Aa button, or Ctrl + mouse wheel over a panel.
- Launcher size: 90–125%.
- Update archives are signed. The launcher accepts only signed ones.

### Changed
- Simpler interface: Mistakes moved into Replays, map filters are behind one button, settings are short rows.
- Shorter texts in the program. The README is in English.
- Practice maps use OGG instead of WAV. Drum hits stay in time with the notes at 75 and 90%.
- Big map lists draw about 5 times faster.
- The launcher uses about a third less memory after start.
- The sound device closes when nothing plays.

### Fixed
- A map or a skin could point to a file on a network server, and Windows would send login data there.
- Any archive named `osu-HUD*.zip` in Downloads was offered as an update.
- A damaged file could close the whole program.
- The skill diary could lose plays that ended during a map search.
- Search still showed "Download" after a map was installed.
- With two copies of osu!, the HUD could read the wrong folder.

### Removed
- The Keys panel: KPS and cursor distance.

## 7.0.0

### Added
- **Practice**: a hard part as a short looped map at 75, 90 and 100% speed.
- **Skill diary** with weekly progress and check maps.
- First setup in three steps.
- Update with one click from an archive in Downloads.
- Panel presets.

### Changed
- One Maps panel with three tabs: For you, Search and Pools.
- Training lists have an order: warm up, work, check.
- Genres and play styles load much faster, and progress is saved.

## 6.2.0

### Added
- Pools inside the HUD. They work at once, without restarting osu!.
- Ctrl + PageDown and Ctrl + PageUp switch pool maps in song select.

### Fixed
- Last play did not work on short maps.

## 6.1.0

### Added
- Search by tag, genre, play style and conditions such as `bpm>180`.
- Instant switch to a map in song select.
- Background opacity for each panel, 0–100%.
- Saving map picks to osu! collections.
- Difficulty slider for map picks.
- "Start with osu!".
- Volume control on the Maps page.
- Replays: save to the osu! folder, open the map page, hide other players in Mistakes.
- Keys panel with KPS and cursor distance.

### Fixed
- Weak spots picked maps that did not train the skill.

## 6.0.0

### Added
- Autoplay with a list of difficulty spikes.
- Friends and chat.
- Music by genre in the player.
- Replays by year, and replay downloads from osu!.
- Option to ignore map hitsounds.
- Logo.

### Changed
- Maps and My maps became one page: All, Installed, Not installed.
- Mistakes: cards can be skipped, and each one shows the exact moment.

### Fixed
- Jumpy sliders.

## 5.0.0

### Added
- Panels can be pinned: Overlay only, Hide in play, Always.
- Replay export to MP4.
- Form today after 6 maps, and a warm-up pool based on it.
- Mistakes page.

### Changed
- The interface is in English.
- Replays start muted.
- New look of the map list.

### Fixed
- pp in the counter did not match the game after the pp update.

## 4.0.0

First version in this list, written in Rust.

- Overlay in fullscreen, borderless and windowed modes.
- pp counter, player analysis, session stats and map picks.
- Movable panels.
- Launcher with a map library, map pages, a music player and a replay viewer.
- Map downloads through the browser or osu!direct.
- Reads osu! memory directly. No other programs are needed.
