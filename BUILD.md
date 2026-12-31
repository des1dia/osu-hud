# Build

The released program is built on Linux with MinGW. You need Rust from [rustup](https://rustup.rs), mingw-w64, nasm, zip and Python 3.

```sh
sudo apt install mingw-w64 nasm zip python3
rustup target add x86_64-pc-windows-gnu
rustup component add rust-src
./xb.sh
```

The result is `target/x86_64-pc-windows-gnu/release/osu-hud.exe`. To run it, put it next to the files from `package`: it needs the `overlay` folder.

`cargo build --release` on Windows with MSVC should also work, but nobody has tested it.

# Release

1. The first time: write `owner/name` of the repository to `src/repo.txt`. The launcher looks for updates there. The repository must be public.
2. Change the version in `Cargo.toml` and add it to `CHANGELOG.md`.
3. Run `tools/release.sh <sign.key>`. It builds the program, collects the licenses, signs everything and makes `dist/osu-HUD.zip`.
4. On GitHub: Releases, Draft a new release. The tag is `v` and the version, for example `v8.2.0`. Attach `dist/osu-HUD.zip` with this very name and publish. Drafts and pre-releases are not offered as updates.

The launcher installs only archives signed with `sign.key` (`src/update.rs`). Keep the key private: whoever has it can make updates that every HUD trusts. If you lose it, `cargo run --example sign <folder> <new key file>` makes another one, but older versions will not accept archives signed with it.

A fork needs its own `src/repo.txt` and its own key.

# Checks

- `cargo test`. On Linux it needs the usual libraries for egui.
- Attaching to a game without osu!: `--features selftest` and `examples/fakegame`.
- Replays against real results: `HUD_PAIRS=<folder with .osr and .osu> cargo test real_pairs -- --nocapture`. Of 115 replays from open repositories 88 match exactly, 18 more differ by 1-2 notes.
- Autoplay, trainer, practice and picks on real maps: `HUD_MAPS=<folder with .osu> cargo test --release -- --nocapture`.
- A whole practice or trainer set: `HUD_OSZ=<map> HUD_OUT=<file> cargo test whole`.
- `--features demo`: `HUD_OSU`, `HUD_WS` and `HUD_GITHUB` replace the website addresses, `HUD_RELAY` replaces the relay for replays (`iroh-relay --dev`).

# Where things come from

- `src/judge.rs` (hits, stacking, spinners): the rules were learned from danser-go (GPL-3.0) and osu!lazer (MIT), the code is our own. It gives the same results as the old version on 2847 plays.
- `src/mem.rs`: byte signatures and offsets describe osu!.exe. They were checked against rosu-memory-lib (MIT) and tosu (LGPL-3.0).
- `src/nostalgia.rs`: dates of the last play come from osu!.db. The website counts plays but gives no dates, so the date of the newest score is asked for maps that are not installed.
- `vendor`: changed copies of three libraries, see `vendor/README.md`.
- `package/overlay`: DLL files from the npm package `@asdf-overlay/core` (MIT or Apache-2.0).
- H.264 and AAC are covered by patents. Check the terms before selling anything.
