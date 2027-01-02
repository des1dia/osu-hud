# Changed copies of libraries

`Cargo.toml` uses these instead of the versions on crates.io.

| Folder | Original | License | What was changed |
| --- | --- | --- | --- |
| `rosu-pp` | [MaxOhn/rosu-pp](https://github.com/MaxOhn/rosu-pp), branch `pp-update`, commit f00466b | MIT | 2026-12-30: a note inside a break no longer hangs the calculation (`src/osu/legacy_score_simulator/gradual.rs`). Tests and test maps are left out |
| `asdf-overlay-client` | [storycraft/asdf-overlay](https://github.com/storycraft/asdf-overlay) 2.1.1 | MIT or Apache-2.0 | 2026-12-30: the address of `LoadLibraryW` comes from `GetProcAddress`, for builds with MinGW (`src/injector.rs`) |
| `openh264-sys2` | [ralfbiedert/openh264-rs](https://github.com/ralfbiedert/openh264-rs), `openh264-sys2` 0.9.10, with [Cisco OpenH264](https://github.com/cisco/openh264) inside | BSD-2-Clause, see `upstream/LICENSE` | 2027-01-02: notes that have faded out leave no ghosts. Blocks are skipped only if they are really the same, small differences are kept, almost finished blocks and key frames get a finer quality (`svc_base_layer_md.cpp`, `svc_encode_mb.cpp`, `svc_encode_slice.cpp`, `ratectl.cpp`, look for "osu! HUD"). A change in the sources starts a new build (`build.rs`). Tests are left out |
| `fdk-aac-sys` | [haileys/fdk-aac-rs](https://github.com/haileys/fdk-aac-rs), `fdk-aac-sys` 0.5.0 by Hailey Somerville | Rust part: MIT. `aac`: the FDK AAC license, see `aac/NOTICE` | 2026-12-30: builds with MinGW (`build.rs`, `aac/libFDK/include/common_fix.h`). Documentation and fuzzers are left out |

`fdk-aac-sys/aac` is a Third-Party Modified Version of the Fraunhofer FDK AAC Codec Library for Android.
