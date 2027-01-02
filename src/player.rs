//! Music player and its settings.
use parking_lot::Mutex;
use crate::{
    audio::{Audio, Slot, Track},
    config,
};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub player: f32,
    pub muted: bool,
    pub master: f32,
    pub music: f32,
    pub effects: f32,
    pub shuffle: bool,
    pub repeat: bool,
    pub last: String,
    pub skin: String,
    pub cursor: f32,
    pub dim: f32,
    pub offset: f32,
    pub trail: bool,
    pub path: bool,
    pub look: crate::look::Look,
    pub map_colors: bool,
    pub no_map_sounds: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self { player: 1., muted: true, master: 0.3, music: 1., effects: 1., shuffle: false, repeat: false, last: String::new(), skin: String::new(), cursor: 1., dim: 0.8, offset: 0., trail: true, path: false, look: Default::default(), map_colors: true, no_map_sounds: false }
    }
}
impl Prefs {
    pub fn load() -> Self {
        let old: serde_json::Value = config::load("sound.json");
        let mut p: Self = config::load("sound.json");
        if old.is_object() && old.get("muted").is_none() && (p.master, p.music, p.effects) == (1., 1., 1.) {
            p.master = Self::default().master;
        }
        if old.is_object() && old.get("look").is_none() {
            let on = |k: &str| old[k].as_bool().unwrap_or(true);
            p.look.old(on("keys"), on("bar"));
        }
        p.look.fix();
        p
    }
    pub fn save(&self) {
        config::save("sound.json", self);
    }
    pub fn import(&mut self, dir: &Path) -> Vec<&'static str> {
        let c = crate::library::settings(dir);
        let n = |k: &str| c.get(k).and_then(|v| v.replace(',', ".").parse::<f32>().ok());
        let mut got = vec![];
        for (k, to, name) in [("VolumeUniversal", &mut self.master, "master volume"), ("VolumeMusic", &mut self.music, "music"), ("VolumeEffect", &mut self.effects, "effects")] {
            if let Some(v) = n(k) {
                *to = (v / 100.).clamp(0., 1.);
                got.push(name);
            }
        }
        if let Some(v) = n("DimLevel") {
            self.dim = (v / 100.).clamp(0., 1.);
            got.push("dim");
        }
        if let Some(v) = n("CursorSize") {
            self.cursor = v.clamp(0.3, 3.);
            got.push("cursor size");
        }
        if let Some(v) = n("IgnoreBeatmapSamples") {
            self.no_map_sounds = v != 0.;
            got.push("map hitsounds");
        }
        if let Some(s) = c.get("Skin").filter(|s| dir.join("Skins").join(s).is_dir()) {
            self.skin = s.clone();
            got.push("skin");
        }
        got
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub search: String,
    pub set: i32,
    pub osu: PathBuf,
    pub length: u32,
    pub genre: u8,
}
pub fn audio_file(osu: &Path) -> Option<PathBuf> {
    let b = std::fs::read(osu).ok()?;
    let t = String::from_utf8_lossy(&b);
    let n = t.lines().take(60).find_map(|l| l.strip_prefix("AudioFilename"))?.trim_start().strip_prefix(':')?.trim();
    crate::library::inside(osu.parent()?, n)
}

#[derive(Default)]
struct State {
    songs: Arc<Vec<Song>>,
    cur: Option<usize>,
    past: Vec<usize>,
    track: Option<Arc<Track>>,
    shuffle: bool,
    repeat: bool,
    genre: Option<u8>,
    fails: u32,
}
#[derive(Clone)]
pub struct Player {
    pub audio: Audio,
    s: Arc<Mutex<State>>,
}
impl Player {
    pub fn new(audio: Audio, wake: impl Fn() + Send + 'static) -> Self {
        let p = Self { audio, s: Default::default() };
        let k = p.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(150));
                if k.tick() {
                    wake();
                }
            }
        });
        p
    }
    fn tick(&self) -> bool {
        let (over, repeat) = {
            let mut s = self.s.lock();
            let Some(t) = &s.track else { return false };
            let (len, done) = t.len();
            let bad = t.failed.load(Ordering::Acquire);
            if !self.audio.playing(Slot::Player) || !(bad || (done && self.audio.pos(Slot::Player) > len)) {
                return false;
            }
            s.fails = if bad { s.fails + 1 } else { 0 };
            (s.fails < 10, s.repeat && !bad)
        };
        if !over {
            self.audio.play(Slot::Player, false);
        } else if repeat {
            self.audio.seek(Slot::Player, 0.);
        } else {
            self.step(1);
        }
        true
    }
    pub fn set_songs(&self, l: Vec<Song>) {
        let mut s = self.s.lock();
        let cur = s.cur.and_then(|i| s.songs.get(i)).map(|c| c.osu.clone());
        s.cur = cur.and_then(|c| l.iter().position(|x| x.osu == c));
        s.past.clear();
        s.songs = Arc::new(l);
    }
    pub fn set_genres(&self, g: &std::collections::HashMap<i32, u8>) -> bool {
        let mut s = self.s.lock();
        let new = |x: &Song| g.get(&x.set).map(|g| crate::genre::known(*g)).filter(|g| *g != x.genre);
        if !s.songs.iter().any(|x| new(x).is_some()) {
            return false;
        }
        let mut l = (*s.songs).clone();
        l.iter_mut().for_each(|x| x.genre = new(x).unwrap_or(x.genre));
        s.songs = Arc::new(l);
        true
    }
    pub fn only(&self, g: Option<u8>) {
        self.s.lock().genre = g;
    }
    pub fn songs(&self) -> Arc<Vec<Song>> {
        self.s.lock().songs.clone()
    }
    pub fn current(&self) -> Option<(usize, Song)> {
        let s = self.s.lock();
        s.cur.and_then(|i| Some((i, s.songs.get(i)?.clone())))
    }
    pub fn mode(&self, shuffle: bool, repeat: bool) {
        let mut s = self.s.lock();
        (s.shuffle, s.repeat) = (shuffle, repeat);
    }
    /// Chooses a song without reading the file: that happens on Play.
    pub fn pick(&self, i: usize) {
        let mut s = self.s.lock();
        if i < s.songs.len() {
            (s.cur, s.track) = (Some(i), None);
        }
    }
    pub fn seek(&self, t: f64) {
        let lazy = Some(self.s.lock()).filter(|s| s.track.is_none()).and_then(|s| s.cur);
        if let Some(i) = lazy {
            self.open(i, false);
        }
        self.audio.seek(Slot::Player, t);
    }
    pub fn open(&self, i: usize, go: bool) {
        let mut s = self.s.lock();
        let Some(f) = s.songs.get(i).map(|x| audio_file(&x.osu)) else { return };
        if let Some(c) = s.cur.filter(|c| *c != i) {
            s.past.push(c);
        }
        let t = f.map(|f| Track::open(&f)).unwrap_or_else(|| Track::spawn(|| None));
        (s.cur, s.track) = (Some(i), Some(t.clone()));
        drop(s);
        self.audio.load(Slot::Player, Some(t));
        self.audio.play(Slot::Player, go);
    }
    pub fn step(&self, d: i32) {
        let next = {
            let mut s = self.s.lock();
            let n = s.songs.len();
            if n == 0 {
                return;
            }
            let c = s.cur.unwrap_or(0);
            let l: Vec<usize> = (1..=n).map(|i| (c + i) % n).filter(|i| s.genre.is_none_or(|g| s.songs[*i].genre == g)).collect();
            let near = if d < 0 { l.iter().rev().find(|i| **i != c) } else { l.first() };
            let Some(near) = near.or(l.first()).copied() else { return };
            if d < 0 {
                s.past.pop().unwrap_or(near)
            } else if s.shuffle && l.len() > 1 {
                l.iter().copied().filter(|i| *i != c).nth(fastrand::usize(0..l.iter().filter(|i| **i != c).count())).unwrap_or(near)
            } else {
                near
            }
        };
        self.open(next, true);
        if d < 0 {
            self.s.lock().past.pop();
        }
    }
    pub fn toggle(&self) {
        let (has, cur) = {
            let s = self.s.lock();
            (s.track.is_some(), s.cur)
        };
        match cur {
            _ if has => self.audio.play(Slot::Player, !self.audio.playing(Slot::Player)),
            Some(i) => self.open(i, true),
            None => self.step(1),
        }
    }
    pub fn time(&self) -> (f64, f64) {
        let s = self.s.lock();
        let about = s.cur.and_then(|i| s.songs.get(i)).map_or(0., |x| x.length as f64);
        let len = s.track.as_ref().map_or(about, |t| {
            let (l, done) = t.len();
            if done { l } else { l.max(about) }
        });
        (self.audio.pos(Slot::Player).clamp(0., len.max(0.)), len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queue_and_import() {
        let d = std::env::temp_dir().join(format!("hud-player-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Skins/Мой")).unwrap();
        let song = |i: usize| {
            let f = d.join(format!("{i}.osu"));
            std::fs::write(&f, format!("osu file format v14\n[General]\nAudioFilename: {i}.wav\n")).unwrap();
            std::fs::write(d.join(format!("{i}.wav")), crate::audio::tests::wav(8000, 0.3, |_| 0.1)).unwrap();
            Song { title: format!("s{i}"), artist: String::new(), search: String::new(), set: i as i32, osu: f, length: 1, genre: if i == 1 { 4 } else { 10 } }
        };
        let p = Player::new(Audio::new(), || {});
        p.set_songs((0..3).map(song).collect());
        p.open(0, true);
        let end = std::time::Instant::now() + Duration::from_secs(8);
        while p.current().unwrap().0 != 1 {
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
        }
        p.audio.play(Slot::Player, false);
        p.step(-1);
        assert_eq!(p.current().unwrap().0, 0);
        p.only(Some(10));
        p.step(1);
        assert_eq!(p.current().unwrap().0, 2);
        p.step(1);
        assert_eq!(p.current().unwrap().0, 0);
        p.audio.play(Slot::Player, false);
        p.only(None);
        assert!(p.set_genres(&[(0, 3)].into()) && !p.set_genres(&[(0, 3)].into()));
        assert_eq!(p.songs()[0].genre, 3);
        p.set_songs((0..3).rev().map(song).collect());
        assert_eq!(p.current().unwrap().0, 2, "the same song after a rescan");
        std::fs::write(d.join("osu!.me.cfg"), "VolumeUniversal = 50\nVolumeMusic = 30\nSkin = Мой\nCursorSize = 0.7\n").unwrap();
        let mut c = Prefs::default();
        assert_eq!((c.master, c.music, c.effects), (0.3, 1., 1.));
        assert!(c.muted, "replays start muted");
        assert_eq!(c.import(&d), ["master volume", "music", "cursor size", "skin"]);
        assert_eq!((c.master, c.music, c.effects, c.cursor, &*c.skin), (0.5, 0.3, 1., 0.7, "Мой"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
