//! Installed maps. osu! writes osu!.db only on exit, so new maps are read from the Songs folder.
use crate::{
    osudb::{self, Db, LocalScore, Map},
    song, zip,
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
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

/// A folder that osu!.db does not know yet, or that has changed since.
#[derive(Clone, Default)]
struct Fresh {
    time: Option<SystemTime>,
    maps: Vec<Map>,
    /// osu! has finished with the folder.
    done: bool,
    /// There are maps to play.
    ready: bool,
}
/// How long a folder may stay unfinished. After that it is taken as it is.
const UNPACK: u64 = 180;
/// Reading many new folders takes a while, so it is done in parts.
const PART: Duration = Duration::from_millis(400);
#[derive(Clone, PartialEq)]
struct Osz {
    status: Status,
    path: PathBuf,
    /// There are a map and a song inside.
    full: bool,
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
    archives: HashMap<i32, Osz>,
    /// Archives that were looked into: size, time, and what is inside. None: not an archive, or it is still being downloaded.
    opened: HashMap<PathBuf, (u64, Option<SystemTime>, Option<bool>)>,
    fresh: HashMap<Box<str>, Fresh>,
    /// How many maps are in the database itself. New ones come after them.
    base: usize,
    /// osu! is still unpacking something: when to look again.
    again: Option<Instant>,
    /// Grows when a scan has found something new.
    pub version: u32,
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
/// What the HUD takes from the settings of osu!. The file can also hold the saved login of the player: that and everything else is skipped.
const WANTED: [&str; 8] = ["BeatmapDirectory", "VolumeUniversal", "VolumeMusic", "VolumeEffect", "DimLevel", "CursorSize", "IgnoreBeatmapSamples", "Skin"];
/// osu! settings: the newest osu!.<user>.cfg.
pub fn settings(dir: &Path) -> HashMap<&'static str, String> {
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
    cfg.first().and_then(|p| fs::File::open(p).ok()).map(wanted).unwrap_or_default()
}
/// Goes through the file line by line, keeps the lines we need and stops after the last of them.
fn wanted(f: impl std::io::Read) -> HashMap<&'static str, String> {
    use std::io::BufRead;
    let (mut f, mut line, mut out) = (std::io::BufReader::with_capacity(256, f), vec![], HashMap::new());
    while out.len() < WANTED.len() && f.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        if let Some(i) = line.iter().position(|b| *b == b'=')
            && let Some(k) = WANTED.iter().find(|k| k.as_bytes() == line[..i].trim_ascii())
        {
            out.insert(*k, String::from_utf8_lossy(&line[i + 1..]).trim().to_owned());
        }
        line.fill(0);
        line.clear();
    }
    out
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
        !self.dir.as_os_str().is_empty() && (self.again.is_some_and(|t| t <= Instant::now()) || self.times() != self.dir_times || mtime(&self.dir.join("osu!.db")) != self.db_time)
    }
    /// osu! is unpacking a map right now.
    pub fn waits(&self) -> bool {
        self.again.is_some()
    }
    fn times(&self) -> [Option<SystemTime>; 2] {
        [mtime(&self.songs), self.downloads.as_deref().and_then(mtime)]
    }
    pub fn rescan(&mut self) -> usize {
        self.error = None;
        self.dir_times = self.times();
        let (mut folders, mut names, mut osz) = (HashMap::new(), HashSet::new(), vec![]);
        let mut times: HashMap<Box<str>, Option<SystemTime>> = HashMap::new();
        match fs::read_dir(&self.songs) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    let id = set_id(&n);
                    if is_ext(&n, ".osz") {
                        if let Some(id) = id {
                            osz.push((id, Status::InSongs, e));
                        }
                    } else if e.file_type().is_ok_and(|t| !t.is_file()) {
                        names.insert(n.to_lowercase().into_boxed_str());
                        if let Some(id) = id {
                            let n = n.into_boxed_str();
                            times.insert(n.clone(), e.metadata().and_then(|m| m.modified()).ok());
                            folders.entry(id).or_insert(n);
                        }
                    }
                }
            }
            Err(e) => self.error = Some(format!("Cannot read the Songs folder: {e}")),
        }
        for e in self.downloads.iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if let (true, Some(id)) = (is_ext(&n, ".osz"), set_id(&n)) {
                osz.push((id, Status::Downloaded, e));
            }
        }
        let mut archives: HashMap<i32, Osz> = HashMap::new();
        let mut opened = HashMap::new();
        for (id, status, e) in osz {
            let (path, m) = (e.path(), e.metadata().ok());
            let key = (m.as_ref().map_or(0, |m| m.len()), m.and_then(|m| m.modified().ok()));
            let full = match self.opened.remove(&path) {
                Some((a, b, full)) if (a, b) == key => full,
                _ => zip::names(&path).ok().map(|l| l.iter().any(|n| is_ext(n, ".osu")) && l.iter().any(|n| [".mp3", ".ogg", ".wav"].iter().any(|x| is_ext(n, x)))),
            };
            opened.insert(path.clone(), (key.0, key.1, full));
            if let Some(full) = full {
                // The one in Songs comes first.
                archives.entry(id).or_insert(Osz { status, path, full });
            }
        }
        self.opened = opened;
        let added = folders.keys().filter(|k| !self.folders.contains_key(k)).count();
        if folders != self.folders || names != self.names || archives != self.archives {
            self.version += 1;
        }
        (self.folders, self.names, self.archives) = (folders, names, archives);

        let file = self.dir.join("osu!.db");
        let t = mtime(&file);
        if t != self.db_time || t.is_none() {
            match fs::read(&file).map_err(Into::into).and_then(|b| osudb::parse_osu(&b)) {
                Ok(db) => {
                    self.db_folders = db.folders.iter().cloned().collect();
                    self.db = db;
                    self.db.folders = vec![];
                    self.base = self.db.maps.len();
                    self.fresh.clear();
                    self.index();
                    self.version += 1;
                }
                Err(e) => self.error = Some(format!("Cannot read osu!.db: {e}")),
            }
            self.db_time = t;
        }
        self.look(&times);
        added
    }
    fn index(&mut self) {
        self.by_id = self.db.maps.iter().enumerate().filter(|(_, m)| m.id > 0).map(|(i, m)| (m.id, i as u32)).collect();
        self.by_md5 = self.db.maps.iter().enumerate().map(|(i, m)| (m.md5.clone(), i as u32)).collect();
    }
    /// Reads folders that osu!.db does not know yet, and those that have changed since it was written.
    fn look(&mut self, times: &HashMap<Box<str>, Option<SystemTime>>) {
        let start = Instant::now();
        let known = |id: i32, n: &str| self.db_folders.get(&id).is_some_and(|f| f.to_lowercase() == n.to_lowercase());
        let mut new: Vec<(&Box<str>, i32, Option<SystemTime>, bool)> = self.folders.iter().filter_map(|(id, n)| {
            let (t, known) = (times.get(n).copied().flatten(), known(*id, n));
            (!known || t > self.db_time).then_some((n, *id, t, known))
        }).collect();
        new.sort_by_key(|n| std::cmp::Reverse(n.2));
        let mut old = std::mem::take(&mut self.fresh);
        let (mut fresh, mut again, mut same) = (HashMap::new(), false, true);
        for (n, id, time, known) in new {
            let was = old.remove(n);
            if let Some(f) = was.as_ref().filter(|f| f.done && f.time == time && time.is_some()) {
                fresh.insert(n.clone(), f.clone());
                continue;
            }
            let dir = self.songs.join(&**n);
            let late = !song::young(&dir, UNPACK);
            let f = if start.elapsed() > PART {
                // The rest waits for the next round.
                again = true;
                was.clone().unwrap_or(Fresh { time: None, maps: vec![], done: false, ready: known || late })
            } else {
                let low = n.to_lowercase();
                let have: HashSet<String> = self.db.maps[..self.base].iter().filter(|m| known && m.set == id && m.folder.to_lowercase() == low).map(|m| m.file.to_lowercase()).collect();
                let (maps, files, ready) = osudb::folder(&dir, n, id, &|file| have.contains(&file.to_lowercase()));
                // A map without a song, or a folder that osu! has left: nothing more will come.
                let done = ready || known || late;
                again |= !done;
                Fresh { time, maps: if done { maps } else { vec![] }, done, ready: done && files > 0 }
            };
            same &= was.is_some_and(|w| w.ready == f.ready && w.maps.len() == f.maps.len());
            fresh.insert(n.clone(), f);
        }
        self.again = again.then(|| Instant::now() + Duration::from_secs(1));
        self.fresh = fresh;
        if !same || !old.is_empty() || self.db.maps.len() != self.base + self.fresh.values().map(|f| f.maps.len()).sum::<usize>() {
            self.version += 1;
            self.db.maps.truncate(self.base);
            self.db.maps.extend(self.fresh.values().flat_map(|f| f.maps.iter().cloned()));
            self.index();
        }
    }
    fn folder(&self, set: i32) -> Option<&str> {
        self.folders.get(&set).or_else(|| self.db_folders.get(&set).filter(|f| self.names.contains(f.to_lowercase().as_str()))).map(|s| &**s)
    }
    pub fn status(&self, set: i32) -> Status {
        if self.ready(set) { Status::Installed } else { self.archives.get(&set).map_or(Status::Missing, |a| a.status) }
    }
    /// The folder is here, and osu! is done with it.
    fn ready(&self, set: i32) -> bool {
        self.folder(set).is_some_and(|f| self.fresh.get(f).is_none_or(|f| f.ready))
    }
    pub fn known(&self) -> HashMap<i32, (Status, Option<PathBuf>)> {
        let mut m: HashMap<_, _> = self.archives.iter().map(|(k, a)| (*k, (a.status, Some(a.path.clone())))).collect();
        m.extend(self.folders.keys().chain(self.db_folders.keys()).filter(|k| self.ready(**k)).map(|k| (*k, (Status::Installed, None))));
        m
    }
    pub fn archive(&self, set: i32) -> Option<&Path> {
        self.archives.get(&set).map(|a| a.path.as_path())
    }
    /// Sets that are not installed, but whose archive has everything for autoplay.
    pub fn full(&self) -> HashSet<i32> {
        self.archives.iter().filter(|a| a.1.full).map(|a| *a.0).collect()
    }
    /// Where autoplay can take this map from: its file, or the archive it is in. `auto_file` does the rest without the lock.
    pub fn source(&self, set: i32, id: i32, md5: &str) -> Option<PathBuf> {
        if self.ready(set) {
            return self.osu_file(id, md5);
        }
        self.archives.get(&set).filter(|a| a.full && id > 0).map(|a| a.path.clone())
    }
    pub fn check(&mut self, set: i32) -> Status {
        let ok = self.ready(set) && self.folder(set).is_some_and(|f| fs::read_dir(self.songs.join(f)).into_iter().flatten().flatten().any(|e| is_ext(&e.file_name().to_string_lossy(), ".osu")));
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
    /// Your scores on this computer. The same file has plays of other people too: of friends who played here, and of
    /// replays that were opened in osu!. `also`: one more name of yours.
    pub fn my_scores(&self, also: Option<&str>) -> Vec<LocalScore> {
        let all = fs::read(self.dir.join("scores.db")).ok().and_then(|b| osudb::parse_scores(&b).ok()).unwrap_or_default();
        let me: Vec<String> = crate::home::names().into_iter().chain([self.db.player.to_string()]).chain(also.map(str::to_owned)).collect();
        own(all, &me)
    }
}

/// Only plays by these names. Without a single name nobody can tell whose they are, so all stay.
fn own(all: Vec<LocalScore>, me: &[String]) -> Vec<LocalScore> {
    let me: Vec<String> = me.iter().map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()).collect();
    all.into_iter().filter(|s| me.is_empty() || me.contains(&s.player.trim().to_lowercase())).collect()
}
#[cfg(test)]
#[test]
fn whose_scores() {
    let s = |p: &str| LocalScore { player: p.into(), ..Default::default() };
    let all = || vec![s("des1dia"), s("PLOXARU"), s("Old Name"), s("DES1DIA")];
    let n = |me: &[&str]| own(all(), &me.iter().map(|m| m.to_string()).collect::<Vec<_>>()).len();
    assert_eq!([n(&["des1dia", ""]), n(&["des1dia", "old name "]), n(&["", ""]), n(&["nobody"])], [2, 3, 4, 0]);
}

/// Our own copy of a map file, for maps that are not installed.
pub fn cached(id: i32) -> PathBuf {
    crate::config::data_dir().join("maps").join(format!("{id}.osu"))
}
/// The map file for autoplay, if the map and its song are really here. A map from an archive gets a copy in our own folder.
pub fn auto_file(from: PathBuf, id: i32) -> Option<PathBuf> {
    if !zip::is_osz(&from) {
        return Some(from).filter(|f| playable(f));
    }
    let f = cached(id);
    if !f.exists() {
        let l = zip::read(&fs::read(&from).ok()?, |n| is_ext(n, ".osu")).ok()?;
        fs::create_dir_all(f.parent()?).ok()?;
        // All difficulties at once: the player can switch between them.
        for (_, b) in l {
            if let Some(id) = song::field(&String::from_utf8_lossy(&b), "BeatmapID").and_then(|i| i.parse().ok()).filter(|i| *i > 0) {
                let _ = fs::write(cached(id), &b);
            }
        }
    }
    f.exists().then_some(f)
}
/// Is everything for autoplay really here? For a copy of ours the song is in the archive.
pub fn playable(f: &Path) -> bool {
    if f.starts_with(crate::config::data_dir().join("maps")) { f.exists() } else { song::here(f).is_some() }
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
