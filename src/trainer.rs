//! A copy of an installed map with another speed, AR, OD, CS and HP. It goes to osu! as a separate unranked set.
use crate::{audio, config, library, player, practice::{beat, rest, split}, win, zip};
use anyhow::{Context, Result, ensure};
use rosu_pp::osu::Osu;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const TAG: &str = "hudtrainer";
/// AR, OD, CS, HP.
pub const NAMES: [&str; 4] = ["AR", "OD", "CS", "HP"];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Want {
    /// In percent, so that a slider step is exact.
    pub speed: u32,
    /// Values the player asked for, times ten. None — follow the map.
    pub set: [Option<u32>; 4],
    /// AR and OD change with the speed, as they do with DT.
    pub scale: bool,
    pub pitch: bool,
    /// The map will be played with DT: the only way to get above AR 10.
    pub dt: bool,
}
impl Default for Want {
    fn default() -> Self {
        Self { speed: 100, set: [None; 4], scale: true, pitch: false, dt: false }
    }
}
/// What the map itself has.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Base {
    pub vals: [f32; 4],
    pub bpm: f32,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    pub stars: f32,
    pub length: f32,
    /// pp for an FC with 95, 97, 99 and 100%.
    pub pp: [f32; 4],
}
fn preempt(ar: f32) -> f32 {
    if ar <= 5. { 1800. - 120. * ar } else { 1950. - 150. * ar }
}
fn ar(ms: f32) -> f32 {
    if ms > 1200. { (1800. - ms) / 120. } else { (1950. - ms) / 150. }
}
/// AR or OD as it feels when the map runs `k` times faster.
fn faster(i: usize, v: f32, k: f32) -> f32 {
    if i == 0 { ar(preempt(v) / k) } else { (80. - (80. - 6. * v) / k) / 6. }
}
impl Want {
    pub fn rate(&self) -> f64 {
        self.speed as f64 / 100.
    }
    pub fn mods(&self) -> u32 {
        if self.dt { crate::mods::DT } else { 0 }
    }
    pub fn max(&self, i: usize) -> f32 {
        if self.dt && i < 2 { 11. } else { 10. }
    }
    /// What the player will see in game.
    pub fn shown(&self, b: &Base, i: usize) -> f32 {
        self.asked(b, i).clamp(0., self.max(i))
    }
    fn asked(&self, b: &Base, i: usize) -> f32 {
        let auto = if i < 2 && self.scale { faster(i, b.vals[i], self.speed as f32 / 100.) } else { b.vals[i] };
        self.set[i].map_or(auto, |v| v as f32 / 10.)
    }
    /// The value should be higher, but the game does not allow it.
    pub fn capped(&self, b: &Base, i: usize) -> bool {
        self.asked(b, i) > self.max(i) + 0.05
    }
    /// What goes into the file: DT will change it back.
    fn stored(&self, b: &Base, i: usize) -> f32 {
        let v = self.shown(b, i);
        if self.dt && i < 2 { faster(i, v, 1. / 1.5).clamp(0., 10.) } else { v }
    }
    fn file_rate(&self) -> f64 {
        if self.dt { self.rate() / 1.5 } else { self.rate() }
    }
    /// The name of the difficulty: only what differs.
    pub fn name(&self, version: &str, b: &Base) -> String {
        let mut n = version.to_owned();
        if self.speed != 100 {
            n += &format!(" {}x ({:.0}bpm)", self.rate(), b.bpm * self.speed as f32 / 100.);
        }
        for (i, k) in NAMES.iter().enumerate() {
            let v = (self.shown(b, i) * 10.).round() / 10.;
            if (v - b.vals[i]).abs() > 0.04 {
                n += &format!(" {k}{v}");
            }
        }
        if self.dt {
            n += " play with DT";
        }
        n
    }
    pub fn changes(&self, b: &Base) -> bool {
        self.speed != 100 || self.dt || (0..4).any(|i| (self.shown(b, i) - b.vals[i]).abs() > 0.04)
    }
}
pub fn base(raw: &[u8]) -> Option<Base> {
    let m = rosu_pp::Beatmap::from_bytes(raw).ok()?;
    Some(Base { vals: [m.ar, m.od, m.cs, m.hp], bpm: m.bpm() as f32 })
}
/// The new .osu file.
pub fn text(raw: &str, w: &Want, b: &Base, audio: &str) -> Result<String> {
    let o = split(raw);
    ensure!(o.objects.len() > 1, "the map has no notes");
    ensure!(!o.head.iter().flat_map(|h| &h.1).any(|l| l.strip_prefix("Mode:").is_some_and(|m| m.trim() != "0")), "only osu!standard maps can be changed");
    let k = w.file_rate();
    let at = |t: &str| t.trim().parse::<f64>().map(|t| format!("{:.0}", (t + o.late) / k - o.late)).unwrap_or_else(|_| t.to_owned());
    let mut out = format!("{}\n", o.format);
    for (sec, lines) in &o.head {
        out += &format!("\n{sec}\n");
        let mut seen = [false; 5];
        for l in lines {
            let (key, v) = l.split_once(':').map_or(("", ""), |(a, b)| (a.trim(), b.trim()));
            out += &match (*sec, key) {
                ("[General]", "AudioFilename") => format!("AudioFilename: {audio}"),
                ("[General]", "AudioLeadIn") => format!("AudioLeadIn: {}", at(v)),
                ("[General]", "PreviewTime") if !v.starts_with('-') => format!("PreviewTime: {}", at(v)),
                ("[Editor]", "Bookmarks") => format!("Bookmarks: {}", v.split(',').map(at).collect::<Vec<_>>().join(",")),
                ("[Metadata]", "Version") => format!("Version:{}", w.name(v, b)),
                ("[Metadata]", "Tags") => {
                    seen[4] = true;
                    format!("Tags:{v} {TAG}")
                }
                ("[Metadata]", "BeatmapID") => "BeatmapID:0".into(),
                ("[Metadata]", "BeatmapSetID") => "BeatmapSetID:-1".into(),
                ("[Difficulty]", "ApproachRate" | "OverallDifficulty" | "CircleSize" | "HPDrainRate") => {
                    let i = ["ApproachRate", "OverallDifficulty", "CircleSize", "HPDrainRate"].iter().position(|x| *x == key).unwrap();
                    seen[i] = true;
                    format!("{key}:{:.2}", w.stored(b, i))
                }
                // The storyboard and the video have their own clock, so only the background and breaks stay.
                ("[Events]", _) => {
                    let f: Vec<&str> = l.split(',').collect();
                    match f[..] {
                        ["0", ..] if l.contains('"') => (*l).to_owned(),
                        ["2" | "Break", from, to] => format!("2,{},{}", at(from), at(to)),
                        _ => continue,
                    }
                }
                _ => (*l).to_owned(),
            };
            out.push('\n');
        }
        if *sec == "[Difficulty]" && !seen[0] {
            // Old maps have no AR of their own: the game takes OD.
            out += &format!("ApproachRate:{:.2}\n", w.stored(b, 0));
        }
        if *sec == "[Metadata]" && !seen[4] {
            out += &format!("Tags:{TAG}\n");
        }
    }
    out += "\n[TimingPoints]\n";
    for (_, p) in &o.timing {
        let v = beat(p);
        let len = if v > 0. { format!("{}", v / k) } else { p.get(1).copied().unwrap_or("-100").to_owned() };
        out += &format!("{},{len}{}\n", at(p[0]), rest(p));
    }
    out += "\n[HitObjects]\n";
    for (_, f) in &o.objects {
        let mut f: Vec<String> = f.iter().map(|s| (*s).to_owned()).collect();
        f[2] = at(&f[2]);
        if f.get(3).and_then(|x| x.trim().parse::<i32>().ok()).unwrap_or(1) & 8 != 0 && f.len() > 5 {
            f[5] = at(&f[5]);
        }
        out += &f.join(",");
        out.push('\n');
    }
    Ok(out)
}
/// Stars and pp of the result.
pub fn look(raw: &str, w: &Want, b: &Base) -> Option<Look> {
    let t = text(raw, w, b, "a").ok()?;
    let m = rosu_pp::Beatmap::from_bytes(t.as_bytes()).ok()?;
    if m.check_suspicion().is_err() {
        return None;
    }
    let d = rosu_pp::Difficulty::new().mods(w.mods()).lazer(false).calculate_for_mode::<Osu>(&m).ok()?;
    let pp = [95., 97., 99., 100.].map(|a| crate::pp::play_pp(&d, w.mods(), false, a, &crate::pp::Hit { combo: d.max_combo, ..Default::default() }).map_or(0., |p| p.pp as f32));
    let len = m.hit_objects.last()?.start_time - m.hit_objects.first()?.start_time;
    Some(Look { stars: d.stars as f32, length: (len / 1000.) as f32 / crate::mods::rate(w.mods()), pp })
}
/// Files of the new set: the map, the music, the background and the map's own hitsounds. `ms` — how much later the music plays.
pub fn build(file: &Path, w: &Want, ms: f64) -> Result<Vec<(String, Vec<u8>)>> {
    let raw = std::fs::read(file).context("cannot read the map file")?;
    let b = base(&raw).context("cannot read the map file")?;
    let raw = String::from_utf8_lossy(&raw);
    let raw = raw.trim_start_matches('\u{feff}');
    let dir = file.parent().context("the map has no folder")?;
    let song = player::audio_file(file).context("the map has no music file")?;
    let bytes = std::fs::read(&song).context("cannot read the music")?;
    let k = w.file_rate();
    // Without a speed change the music is copied as it is: nothing to lose.
    let (audio, bytes) = if (k - 1.).abs() < 1e-6 {
        (format!("audio.{}", song.extension().map_or("mp3".into(), |e| e.to_string_lossy().to_lowercase())), bytes)
    } else {
        let (rate, mut pcm) = audio::pcm(bytes).context("cannot decode the music")?;
        let n = (ms / 1000. * k * rate as f64) as i64;
        if n > 0 {
            pcm.splice(0..0, std::iter::repeat_n([0.; 2], n as usize));
        } else {
            pcm.drain(..(-n as usize).min(pcm.len()));
        }
        ("audio.ogg".into(), audio::ogg(rate, &audio::retime(&pcm, k, w.pitch))?)
    };
    let t = text(raw, w, &b, &audio)?;
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim();
    let name = win::map_name(&format!("{} [{}]", get("Title:"), get("Version:")), &t);
    let mut out = vec![(name, t.into_bytes()), (audio, bytes)];
    if let Some(f) = crate::images::background(file)
        && let (Ok(b), Ok(n)) = (std::fs::read(&f), f.strip_prefix(dir)) {
            out.push((n.to_string_lossy().replace('\\', "/"), b));
        }
    let used = split(raw);
    let named = |n: &str| used.objects.iter().any(|o| o.1.last().and_then(|s| s.rsplit(':').next()).is_some_and(|s| s.eq_ignore_ascii_case(n)));
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = f.file_name().to_string_lossy().into_owned();
        let low = n.to_lowercase();
        let sound = [".wav", ".ogg", ".mp3"].iter().any(|e| low.ends_with(e)) && f.path() != song && (["normal-", "soft-", "drum-"].iter().any(|p| low.starts_with(p)) || named(&n));
        if sound && f.metadata().is_ok_and(|m| m.len() < 2 << 20) {
            out.push((n, std::fs::read(f.path())?));
        }
    }
    Ok(out)
}
/// Makes the map and hands it to osu!, which adds and opens it by itself.
pub fn send(osu: &Path, file: &Path, w: &Want, ms: f64) -> Result<String> {
    let files = build(file, w, ms)?;
    let t = String::from_utf8_lossy(&files[0].1).into_owned();
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_owned();
    let name = win::file_name(&format!("{} - {} ({})", get("Artist:"), get("Title:"), get("Version:")));
    import(osu, "trainer", &name, &files)?;
    Ok(format!("{} [{}]", get("Title:"), get("Version:")))
}
/// Packs a set and opens it in osu!. The previous one in this folder is already in the game.
pub fn import(osu: &Path, folder: &str, name: &str, files: &[(String, Vec<u8>)]) -> Result<()> {
    let dir: PathBuf = config::data_dir().join(folder);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    // osu! names the folder after the archive, and Windows limits the whole path.
    let mut name = name.to_owned();
    if name.chars().count() > 90 {
        name = format!("{} {}", name.chars().take(70).collect::<String>().trim_end(), &win::map_name("", &name)[6..14]);
    }
    let f = dir.join(format!("{name}.osz"));
    std::fs::write(&f, zip::write(files))?;
    ensure!(osu.join("osu!.exe").exists() || !cfg!(windows), "No osu!.exe in the osu! folder");
    win::osu(osu, Some(f.display().to_string()))
}
/// Unpacked copy for the viewer. Returns the map file.
pub fn preview(file: &Path, w: &Want, ms: f64) -> Result<PathBuf> {
    let dir = config::data_dir().join("trainer").join("preview");
    let _ = std::fs::remove_dir_all(&dir);
    let files = build(file, w, ms)?;
    for (n, b) in &files {
        let f = library::inside(&dir, n).context("bad file name")?;
        std::fs::create_dir_all(f.parent().unwrap())?;
        std::fs::write(f, b)?;
    }
    Ok(dir.join(&files[0].0))
}

#[cfg(test)]
#[test]
fn changes_a_map() {
    let raw = "osu file format v9\n\n[General]\nAudioFilename: a.mp3\nAudioLeadIn: 1200\nPreviewTime: 6000\nMode: 0\n\n[Editor]\nBookmarks: 1200,2400\n\n[Metadata]\nTitle:Song\nVersion:Hard\nBeatmapID:5\n\n[Difficulty]\nHPDrainRate:6\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[Events]\n//Background\n0,0,\"bg.jpg\",0,0\nVideo,0,\"v.mp4\"\n2,1200,3600\nSprite,Foreground,Centre,\"s.png\",320,240\n F,0,100,200,0,1\n\n[TimingPoints]\n120,300,4,2,1,50,1,0\n5000,-50,4,2,1,50,0,0\n\n[Colours]\nCombo1 : 1,2,3\n\n[HitObjects]\n10,20,1200,5,0,0:0:0:0:\n60,20,2400,2,0,L|100:20,1,40\n256,192,3600,12,0,4800,0:0:0:0:\n";
    let b = base(raw.as_bytes()).unwrap();
    assert_eq!(b, Base { vals: [9., 8., 4., 6.], bpm: 200. });
    let w = Want { speed: 120, ..Default::default() };
    let t = text(raw, &w, &b, "audio.ogg").unwrap();
    for has in ["AudioFilename: audio.ogg", "AudioLeadIn: 1000", "PreviewTime: 5000", "Bookmarks: 1000,2000", "Version:Hard 1.2x (240bpm) AR9.7 OD8.9\n", "Tags:hudtrainer", "BeatmapID:0", "2,1000,3000", "0,0,\"bg.jpg\"", "100,250,4,2,1,50,1,0", "4167,-50,4,", "Combo1 : 1,2,3", "10,20,1000,5,0,0:0:0:0:", "60,20,2000,2,0,L|100:20,1,40", "256,192,3000,12,0,4000,", "SliderMultiplier:1.4"] {
        assert!(t.contains(has), "{has}\n{t}");
    }
    assert!(!t.contains("v.mp4") && !t.contains("Sprite") && !t.contains(" F,0"));
    // AR 9 at 1.2x: 600 ms become 500 ms.
    assert!((w.shown(&b, 0) - 9.667).abs() < 0.01);
    assert!((Want { scale: false, ..w }.shown(&b, 0) - 9.).abs() < 0.01);
    assert_eq!(Want { speed: 150, ..w }.shown(&b, 0), 10., "the game stops at 10");
    // For DT the file is slower and easier, and the game brings it back.
    let dt = Want { speed: 150, dt: true, ..w };
    assert!((dt.shown(&b, 0) - 10.333).abs() < 0.01 && (dt.stored(&b, 0) - 9.).abs() < 0.01);
    assert_eq!(dt.file_rate(), 1.);
    let m = rosu_pp::Beatmap::from_bytes(text(raw, &dt, &b, "a").unwrap().as_bytes()).unwrap();
    let e = crate::mods::effective(m.ar, m.od, m.bpm() as f32, 100, crate::mods::DT);
    assert!((e.ar - 10.33).abs() < 0.02 && (e.od - 9.78).abs() < 0.02 && e.bpm == 300.);
    let fix = Want { set: [Some(85), None, Some(52), None], ..Default::default() };
    assert_eq!(fix.name("Hard", &b), "Hard AR8.5 CS5.2");
    assert!(fix.changes(&b) && !Want::default().changes(&b));
    assert!(text(&raw.replace("Mode: 0", "Mode: 3"), &w, &b, "a").is_err());
    let old = text(&raw.replace("ApproachRate:9\n", ""), &w, &Base { vals: [8., 8., 4., 6.], ..b }, "a").unwrap();
    assert!(old.contains("ApproachRate:8.83"), "{old}");
}
/// Real maps: HUD_MAPS=<folder>.
#[cfg(test)]
#[test]
fn real_maps() {
    let Ok(d) = std::env::var("HUD_MAPS") else { return };
    let (mut q, mut n) = (vec![PathBuf::from(d)], 0);
    while let Some(d) = q.pop() {
        for f in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            if f.is_dir() {
                q.push(f);
            } else if f.extension().is_some_and(|e| e == "osu") {
                let raw = std::fs::read(&f).unwrap();
                let Some(b) = base(&raw) else { continue };
                let t = String::from_utf8_lossy(&raw).into_owned();
                // The same speed must give the same stars, 1.5x must match DT.
                let old = rosu_pp::Beatmap::from_bytes(&raw).unwrap();
                if old.mode != rosu_pp::model::mode::GameMode::Osu || old.hit_objects.len() < 2 || old.check_suspicion().is_err() {
                    continue;
                }
                let stars = |m| rosu_pp::Difficulty::new().mods(m).lazer(false).calculate_for_mode::<Osu>(&old).unwrap().stars as f32;
                let one = look(&t, &Want::default(), &b).unwrap_or_else(|| panic!("{}", f.display()));
                let dt = look(&t, &Want { speed: 150, dt: true, ..Default::default() }, &b).unwrap();
                let near = |a: f32, b: f32| (a - b).abs() < 0.01 + b * 0.003;
                assert!(near(one.stars, stars(0)) && near(dt.stars, stars(crate::mods::DT)), "{}: {one:?} {} {dt:?} {}", f.display(), stars(0), stars(crate::mods::DT));
                n += 1;
            }
        }
    }
    println!("{n} maps");
}
/// A whole real set: HUD_OSZ=<map> HUD_OUT=<file>.
#[cfg(test)]
#[test]
fn whole() {
    let Ok(f) = std::env::var("HUD_OSZ") else { return };
    let t = std::time::Instant::now();
    let l = build(Path::new(&f), &Want { speed: 120, ..Default::default() }, 0.).unwrap();
    println!("{:?} in {:?}", l.iter().map(|x| (&x.0, x.1.len() / 1024)).collect::<Vec<_>>(), t.elapsed());
    std::fs::write(std::env::var("HUD_OUT").unwrap(), zip::write(&l)).unwrap();
}
