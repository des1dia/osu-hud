//! Installed maps. osu! writes osu!.db only on exit, so new maps are looked up in the Songs folder.
use crate::osudb::{self, Db, LocalScore, Map};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    Installed,
    /// An .osz in Songs: osu! takes it on F5.
    InSongs,
    /// An .osz in Downloads.
    Downloaded,
    #[default]
    Missing,
}

#[derive(Default)]
pub struct Library {
    pub dir: PathBuf,
    pub songs: PathBuf,
    downloads: Option<PathBuf>,
    pub db: Db,
    db_time: Option<SystemTime>,
    dir_times: [Option<SystemTime>; 2],
    by_id: HashMap<i32, u32>,
    by_md5: HashMap<Box<str>, u32>,
    db_folders: HashMap<i32, Box<str>>,
    folders: HashMap<i32, Box<str>>,
    names: HashSet<Box<str>>,
    archives: HashMap<i32, (Status, PathBuf)>,
    pub error: Option<String>,
}

pub fn set_id(name: &str) -> Option<i32> {
    let n = name.bytes().take_while(u8::is_ascii_digit).count();
    name[..n].parse().ok().filter(|x| *x > 0)
}
fn mtime(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}
fn is_ext(name: &str, ext: &str) -> bool {
    name.len() > ext.len() && name.to_ascii_lowercase().ends_with(ext)
}

pub fn detect_dir() -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("osu!")).into_iter().collect();
    c.extend(["C:\\osu!", "D:\\osu!", "E:\\osu!", "C:\\Games\\osu!", "D:\\Games\\osu!"].map(PathBuf::from));
    c.into_iter().find(|d| d.join("osu!.db").exists() || d.join("osu!.exe").exists())
}
/// osu! settings: the newest osu!.<user>.cfg.
pub fn settings(dir: &Path) -> HashMap<String, String> {
    let mut cfg: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            n.starts_with("osu!.") && n.ends_with(".cfg") && n.len() > 9
        })
        .map(|e| e.path())
        .collect();
    cfg.sort_by_key(|p| std::cmp::Reverse(mtime(p)));
    let text = cfg.first().and_then(|p| fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned())).collect()
}
/// The Songs folder can be elsewhere: the path is in the settings.
pub fn detect_songs(dir: &Path) -> PathBuf {
    match settings(dir).get("BeatmapDirectory").filter(|v| !v.is_empty()) {
        Some(v) => dir.join(v),
        None => dir.join("Songs"),
    }
}

/// A file named by a beatmap or a skin. Strangers write those names: a network path would make Windows send the login to their server.
pub fn inside(dir: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim().trim_matches('"').replace('\\', "/");
    let ok = !name.is_empty() && !name.starts_with('/') && !name.contains([':', '\0']) && name.split('/').all(|p| p.trim() != "..");
    ok.then(|| dir.join(name))
}

impl Library {
    pub fn open(dir: PathBuf, downloads: Option<PathBuf>) -> Self {
        let mut l = Self { songs: detect_songs(&dir), dir, downloads, ..Default::default() };
        l.rescan();
        l
    }
    pub fn changed(&self) -> bool {
        !self.dir.as_os_str().is_empty() && (self.times() != self.dir_times || mtime(&self.dir.join("osu!.db")) != self.db_time)
    }
    fn times(&self) -> [Option<SystemTime>; 2] {
        [mtime(&self.songs), self.downloads.as_deref().and_then(mtime)]
    }
    pub fn rescan(&mut self) -> usize {
        self.error = None;
        self.dir_times = self.times();
        let (mut folders, mut names, mut archives) = (HashMap::new(), HashSet::new(), HashMap::new());
        match fs::read_dir(&self.songs) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    let id = set_id(&n);
                    if is_ext(&n, ".osz") {
                        if let Some(id) = id {
                            archives.insert(id, (Status::InSongs, e.path()));
                        }
                    } else if e.file_type().is_ok_and(|t| !t.is_file()) {
                        names.insert(n.to_lowercase().into_boxed_str());
                        if let Some(id) = id {
                            folders.entry(id).or_insert(n.into_boxed_str());
                        }
                    }
                }
            }
            Err(e) => self.error = Some(format!("Cannot read the Songs folder: {e}")),
        }
        for e in self.downloads.iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if let (true, Some(id)) = (is_ext(&n, ".osz"), set_id(&n)) {
                archives.entry(id).or_insert((Status::Downloaded, e.path()));
            }
        }
        let added = folders.keys().filter(|k| !self.folders.contains_key(k)).count();
        (self.folders, self.names, self.archives) = (folders, names, archives);

        let file = self.dir.join("osu!.db");
        let t = mtime(&file);
        if t != self.db_time || t.is_none() {
            match fs::read(&file).map_err(Into::into).and_then(|b| osudb::parse_osu(&b)) {
                Ok(db) => {
                    self.by_id = db.maps.iter().enumerate().filter(|(_, m)| m.id > 0).map(|(i, m)| (m.id, i as u32)).collect();
                    self.by_md5 = db.maps.iter().enumerate().map(|(i, m)| (m.md5.clone(), i as u32)).collect();
                    self.db_folders = db.folders.iter().cloned().collect();
                    self.db = db;
                    self.db.folders = vec![];
                }
                Err(e) => self.error = Some(format!("Cannot read osu!.db: {e}")),
            }
            self.db_time = t;
        }
        added
    }
    fn folder(&self, set: i32) -> Option<&str> {
        self.folders.get(&set).or_else(|| self.db_folders.get(&set).filter(|f| self.names.contains(f.to_lowercase().as_str()))).map(|s| &**s)
    }
    pub fn status(&self, set: i32) -> Status {
        if self.folder(set).is_some() { Status::Installed } else { self.archives.get(&set).map_or(Status::Missing, |a| a.0) }
    }
    pub fn known(&self) -> HashMap<i32, (Status, Option<PathBuf>)> {
        let mut m: HashMap<_, _> = self.archives.iter().map(|(k, (s, p))| (*k, (*s, Some(p.clone())))).collect();
        m.extend(self.folders.keys().chain(self.db_folders.keys()).filter(|k| self.folder(**k).is_some()).map(|k| (*k, (Status::Installed, None))));
        m
    }
    pub fn archive(&self, set: i32) -> Option<&Path> {
        self.archives.get(&set).map(|a| a.1.as_path())
    }
    pub fn check(&mut self, set: i32) -> Status {
        let ok = self.folder(set).is_some_and(|f| fs::read_dir(self.songs.join(f)).into_iter().flatten().flatten().any(|e| is_ext(&e.file_name().to_string_lossy(), ".osu")));
        if ok {
            return Status::Installed;
        }
        self.rescan();
        self.status(set)
    }
    pub fn by_md5(&self, md5: &str) -> Option<&Map> {
        self.by_md5.get(md5).map(|i| &self.db.maps[*i as usize])
    }
    pub fn osu_file(&self, id: i32, md5: &str) -> Option<PathBuf> {
        let m = self.by_md5(md5).or_else(|| self.by_id.get(&id).map(|i| &self.db.maps[*i as usize]))?;
        Some(self.songs.join(&*m.folder).join(&*m.file))
    }
    pub fn local_scores(&self, player: Option<&str>) -> Vec<LocalScore> {
        let all = fs::read(self.dir.join("scores.db")).ok().and_then(|b| osudb::parse_scores(&b).ok()).unwrap_or_default();
        all.into_iter().filter(|s| player.is_none_or(|p| s.player.to_lowercase() == p.to_lowercase())).collect()
    }
}

#[cfg(test)]
#[test]
fn names_stay_inside() {
    let d = Path::new("songs");
    for bad in ["", "..\\a.jpg", "sb/../../a.jpg", "\\\\1.2.3.4\\x\\a.jpg", "//1.2.3.4/x", "/etc/passwd", "C:\\a.jpg", "C:a.jpg", "a\0"] {
        assert_eq!(inside(d, bad), None, "{bad}");
    }
    assert_eq!(inside(d, "\"sb\\bg..1.jpg\""), Some(d.join("sb/bg..1.jpg")));
}
