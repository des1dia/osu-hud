osu! HUD 8

An overlay and a launcher for osu!stable on Windows. pp counter, session and player analysis,
map picks, pools, replays with mistakes, autoplay, a map trainer, friends and chat.
https://github.com/des1dia/osu-hud


START
  1. Unpack the archive into a normal folder, not into Program Files.
  2. Run osu-hud.exe. The first start asks for the osu! folder, sign-in and screen mode.
  3. Press Play. The launcher hides in the tray and comes back when you close osu!.
  4. Shift + Tab in the game opens and closes the overlay.

  Update: the launcher looks for a new version on GitHub and shows a window. "Update" downloads
          and installs it. Your settings stay. Only versions signed by the author are accepted.
          "Do not show this again" leaves only the small Update button on the left.
  Tray:   the close button asks if the launcher should hide in the tray or close. There is always
          one launcher: Trainer and Watch autoplay from the overlay open in it.
          Click the icon to open it, right click to close it. Settings, "Close button".
          "Close everything" also ends the overlay and the small process of "Start with osu!".
  Exit:   the HUD closes a few seconds after osu!. "Stop HUD" at the end of Customize does it at once.
          Settings, "When osu! closes": open the launcher again or close everything.


OVERLAY PANELS
  Title bar buttons:
    Aa    text size and background of this panel. Ctrl + mouse wheel over a panel also works.
          On the pp counter: what to show during a map and before it. Its text grows with the panel
    pin   when to show it: Overlay only, Hide in play, Always
  Buttons at the bottom: windows (Maps, Current map), widgets (pp counter, Player, Session),
  Customize, Launcher and Close.
  Customize: presets, when to show each panel, pp counter, background, size, theme, Stop HUD.
  Hold Alt while dragging a panel to turn off snapping.
  Lists scroll with the wheel, the bar on the right, arrows, PageUp and PageDown. Or hold the left
  button and drag, like on a phone.

  Player       strong and weak skills, lost pp
               Retry: plays close to an FC. Click one to open its map
               Progress: skills by week and check maps
  Session      your form today, after 3 maps, and all plays. Click one to open its map
               Multiplayer matches count too. No health left at the end is a fail
  Maps         For you: a list for one goal. Start opens the first map. "Filters" is below
               Search: your maps first, then the website
               Nostalgia: random maps you have not played for months or years
               Pools: Ctrl + PageDown and Ctrl + PageUp in song select switch maps
               The pencil renames a pool. Its osu! collection gets the new name too
  Current map  Map: what the map trains, pp for 95-100%, Autoplay, Trainer, Practice
               Last play: accuracy, UR and mistakes right after a map. "Send to friend"
               A dot on the tab means a new play. Nothing opens by itself
               After a fail, press F2 on the fail screen: osu! saves the replay, the HUD finds it

  Filters (Maps, "For you" and "Search"):
    Skills    one or more. Maps that train all of them come first. Nothing: the HUD chooses
    Mods      HD, HR, DT together or alone, or No mod. Nothing: the mods you play most
    Map       stars, length, BPM, AR, OD, CS, as you play them with the mods. Drag an end, or the
              middle to move both
    Where     all maps, installed, not installed
  Back, in the same place as Filters, leads to the maps. Above the list, grey is chosen by the HUD,
  colored is chosen by you. The cross removes a filter.

  Labels on maps come from the notes in the map file: Aim, Speed, Streams, Stamina, Accuracy (high
  OD, steady rhythm), Consistency (2:00-5:30 without spikes), High AR (10+), Low AR (up to 8.8),
  Tech, Alt, Precision (CS 5+), Mixed. Maps from the website are judged by numbers until the
  download.

  Skills: 100 means as good as your overall top 5. Aim, Speed, Stamina, High AR and Low AR compare
  your best 5 plays of that kind with it, Accuracy and Consistency show how little pp you lose to
  100s and to misses. A skill needs 3 plays of its kind in your top 100. The shape has one corner
  for each skill with enough plays, so 4 corners or 5 say nothing about how good you are.

  Pools also go to osu! collections, but only when osu! closes: the game keeps them in memory.
  "Restart osu! now" does it at once. Your own collections stay as they are.
  Backups: %APPDATA%\osu-hud-rs\backups


LAUNCHER
  Home      your rank, pp and skills, plays close to an FC, and friends who are online
  Maps      All, Installed, Not installed. "Filters" has stars, genre and style
            The line at the bottom is the music player. Its right button opens the songs, by genre
  Replays   your replays by year, with pp. Click "Best play" to open it. "My mistakes" shows what
            goes wrong again and again
  Friends   who is online, chat and channels (sign-in needed). A private message shows a card on the
            desktop, whether the launcher is open, minimized or in the tray. While osu! is on the
            screen there is no card: the game shows messages itself. Settings, "Chat messages"
  Settings  folder, account, overlay, theme, size, version

  Search understands words and conditions:
    stars>5  ar>=9  od<9  cs=4  bpm>180  length<2:00  artist=camellia  creator=...  tag=...


REPLAYS FOR FRIENDS
  Send:     overlay, Current map, "Last play", "Send to friend". Or launcher, Replays, "Send".
  Receive:  the message in the osu! chat has a code: #osu-hud/... The launcher shows a window, and
            the chat on the Friends page shows "Download", then "Watch". You need the same map.
  Both need sign-in with chat. Those who do not have the HUD only see the text.
  "Copy file" is for Discord and others: paste it with Ctrl + V.
  Only osu! replays go through. Your HUD checks the whole file before it is sent, and the HUD of your
  friend checks it again before it is saved. Any other file gives an error.
  The HUD sends at most 5 replays a minute: the chat rules of osu! forbid flooding.
  The code works for 14 days, and your HUD can be off. An encrypted copy waits on a server of this
  project at Cloudflare. The key is only in the message, so the server cannot read the replay. Settings,
  "Shared now", "Stop sharing" takes everything back.
  If the server does not answer, the replay goes from HUD to HUD through a public relay of iroh
  (n0.computer), encrypted too. Then your HUD has to run until the download, the tray is enough.
  Some providers, for example in Russia, slow Cloudflare down: there this second way is the usual one.
  Friends do not see your IP address. Cloudflare and the relay do. Everyone who has the code can
  download the replay.


NOSTALGIA
  Launcher: Maps, "Nostalgia". Overlay: Maps, "Nostalgia".
  "Shuffle" or "Other maps" picks a new list.
  osu! itself writes down when you last played every installed map, and the HUD reads that date.
  With sign-in you also see maps you no longer have. The osu! website knows how many times you
  played them, but not when, so the date there is the date of your newest score.
  The first search takes about 20 seconds, then the list is kept for a week.


AUTOPLAY
  Watch a map before you play it: "Autoplay" on a cover or "Watch autoplay" on the map page.
  "Hard parts" lists the hardest places. Click one to loop it.
  The button is there when the map and its song are on your computer: the map is installed, or its
  .osz file is in Downloads.


TRAINER
  Map page, "Trainer". It makes a copy of the map with another speed (0.5-2.0x), AR, OD, CS and HP.
    AR and OD follow the speed   as they do with DT. Turn it off to keep the numbers of the map
    Change pitch                 off: the music only gets faster or slower
    I will play it with DT       osu! stops at AR 10 and OD 10. With DT they can go up to 11
    Music offset                 change it if the notes are early or late
  "Create and open in osu!" sends the new map to the game as a separate set. The original stays.
  These maps are unranked: no pp and no leaderboard. osu! must not offer "Update" for them.
  If it does, the map was made by version 8.0.0 or older: delete it and create it again.

  "Practice" cuts out a hard part, about 10 seconds, and loops it at 75, 90 and 100% speed.


REPLAY KEYS
  Space          pause
  Left, Right    5 seconds back and forward, with Shift 1 second
  Up, Down       speed from 10% to 200%
  , and .        one frame back and forward
  N and M        previous and next mistake
  A and B        loop a part
  S              sound on or off. Replays start muted
  H              hide and show all counters
  F              full screen, or a double click. The controls go away by themselves
  Esc            close
  You can drop an .osr file onto the window.
  Hits are counted again from the map, so a single note may differ from the game.
  The result from the file is always on the "Stats" tab.


LOOK OF A REPLAY
  Replay window, "Look". Every counter can be turned on and off. Drag it on the picture to move it,
  pull a corner or turn the wheel over it to change its size, press R to turn it by 90 degrees, press
  Delete or the cross to hide it. Ctrl + Z takes back the last change, Ctrl + Y repeats it.
  "All", "Main" and "Nothing" are ready sets. The screen, the wide and the vertical video have their
  own sets.
    Trails of key presses        every press runs away from its key
    Explain every mistake        where you clicked and how late, in the video too
    Numbers of the skin          accuracy, combo and pp with the digits of your skin
    Result window                after the replay, 1 to 5 seconds: grade, score, accuracy, combo, pp
    osu! HUD logo and link       a small logo with the address of this project, or a QR code


VIDEO
  Replay window, "Video", "Export to MP4". The file goes to Videos\osu! HUD.
    Shape         wide, or vertical for phones
    Size          720p, 1080p or 1440p
    Frames        30, 60 or 120 a second. Most sites show at most 60
                  1440p vertical, or 1440p with 120 frames, is too heavy for many players:
                  they skip frames. 1080p and 60 frames are safe
    Quality       Best, or Small file for chats
    Part          the whole map or only the A-B loop
    Motion blur   makes fast movement look smooth at 30 and 60 frames
  The size of the file is an estimate. A detailed background makes it larger.


GOOD TO KNOW
  The HUD only reads the memory of osu! and never changes it. While the overlay is open, it also
  reads the mouse wheel from Windows, for mice whose wheel the game does not pass on.
  From the osu! settings file it takes only the Songs folder, volume, background dim, skin, cursor
  size and map hitsounds. A saved login in that file is skipped.
  To open a map, it types the map number into the song select search and clears it. It never types
  during a map. Turn it off: Settings, "Open a map in osu!", "With a link".
  "Fullscreen" mode attaches to osu!, like the Steam overlay does. osu! has not approved this,
  so the risk is yours. "Borderless or windowed" mode does not touch the game.
  Recording with OBS. Fullscreen: a Game Capture source with "Capture third-party overlays (such as
  steam)" turned on. Display and Window Capture can freeze there. Borderless or windowed: a Display
  Capture source. The HUD only looks whether OBS is open, to draw the mouse itself.
  "Start with osu!" adds a small process to Windows startup. It waits for osu! and stays in
  Task Manager until "Close everything" in the menu of the tray icon. Turn it off before you move
  or delete osu-hud.exe.
  osu! allows chat only to an OAuth application of your own account. The guide is in Settings.
  The HUD talks only to osu!, to GitHub for updates and, when you share or download a replay, to the
  server of this project at Cloudflare and to the relays and the address service of iroh.
  Data, log.txt and log-old.txt of the start before: %APPDATA%\osu-hud-rs


CREDITS
  asdf-overlay, iroh (MIT/Apache-2.0), egui, rosu-pp, rosu-map, lzma-rs, ed25519-compact (MIT),
  cpal (Apache-2.0), tungstenite (MIT/Apache-2.0), symphonia (MPL-2.0), vorbis_rs, libvorbis and
  libogg (BSD-3-Clause), openh264 (BSD-2-Clause), a Third-Party Modified Version of the Fraunhofer
  FDK AAC Codec Library for Android (own license, see NOTICE-fdk-aac.txt).
  Licenses of all libraries: overlay\THIRD-PARTY.txt. osu! HUD itself is under the MIT license.
  Memory addresses were checked against rosu-memory-lib (MIT) and tosu (LGPL-3.0). Hit rules were
  learned from danser-go (GPL-3.0) and osu!lazer (MIT), the code is written for this program.
  Not affiliated with ppy Pty Ltd.
