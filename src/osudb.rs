//! osu!.db and scores.db of osu!stable.
use anyhow::{Result, anyhow, bail};

pub struct Reader<'a> {
    b: &'a [u8],
    o: usize,
}
macro_rules! num {
    ($($n:ident $t:ty),*) => { $(pub fn $n(&mut self) -> Result<$t> { Ok(<$t>::from_le_bytes(self.take(size_of::<$t>())?.try_into()?)) })* };
}
impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, o: 0 }
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let s = self.o.checked_add(n).and_then(|e| self.b.get(self.o..e)).ok_or_else(|| anyhow!("unexpected end of file"))?;
        self.o += n;
        Ok(s)
    }
    num!(u8 u8, u16 u16, i32 i32, f32 f32, f64 f64);
    pub fn pos(&self) -> usize {
        self.o
    }
    pub fn bool(&mut self) -> Result<bool> {
        Ok(self.u8()? != 0)
    }
    pub fn count(&mut self, item: usize) -> Result<usize> {
        let n = self.i32()?.max(0) as usize;
        if n.saturating_mul(item) > self.b.len() - self.o {
            bail!("bad list length");
        }
        Ok(n)
    }
    fn raw_str(&mut self) -> Result<&'a [u8]> {
        match self.u8()? {
            0 => Ok(&[]),
            0x0b => {
                let (mut n, mut s) = (0usize, 0);
                loop {
                    let x = self.u8()?;
                    n |= ((x & 127) as usize) << s;
                    s += 7;
                    if x & 128 == 0 {
                        break;
                    }
                    if s > 28 {
                        bail!("bad string length");
                    }
                }
                self.take(n)
            }
            _ => bail!("bad string"),
        }
    }
    /// Windows ticks. Gives Unix time, 0 for no date.
    pub fn date(&mut self) -> Result<i64> {
        let t = i64::from_le_bytes(self.take(8)?.try_into()?);
        Ok((t.saturating_sub(621_355_968_000_000_000) / 10_000_000).max(0))
    }
    pub fn str(&mut self) -> Result<Box<str>> {
        Ok(String::from_utf8_lossy(self.raw_str()?).into())
    }
}

/// Only the fields we need: there can be 100,000 maps.
#[derive(Debug, Clone, Default)]
pub struct Map {
    pub id: i32,
    pub set: i32,
    pub md5: Box<str>,
    pub title: Box<str>,
    pub artist: Box<str>,
    pub creator: Box<str>,
    pub version: Box<str>,
    pub file: Box<str>,
    pub folder: Box<str>,
    pub status: u8,
    pub ar: f32,
    pub od: f32,
    pub cs: f32,
    pub hp: f32,
    pub circles: u16,
    pub sliders: u16,
    /// NM, HR, DT, HR and DT together.
    pub stars: [f32; 4],
    pub length: u32,
    pub bpm: f32,
    pub unplayed: bool,
    /// When it was last played, Unix time. 0: never.
    pub last: i64,
    /// Guessed from tags. Numbers as on the website.
    pub genre: u8,
    /// Source and tags in lower case. Difficulties of one set share the string.
    pub tags: std::sync::Arc<str>,
}
#[derive(Default)]
pub struct Db {
    pub player: String,
    pub supporter: bool,
    pub maps: Vec<Map>,
    pub folders: Vec<(i32, Box<str>)>,
}

/// The BPM that lasts longest.
fn main_bpm(red: &mut [(f64, f64)], total: f64) -> f32 {
    red.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut dur: Vec<(i64, f64)> = vec![];
    for i in 0..red.len() {
        let start = if i == 0 { 0. } else { red[i].0 };
        let end = red.get(i + 1).map_or(total.max(red[i].0), |n| n.0);
        let k = (red[i].1 * 1000.).round() as i64;
        match dur.iter_mut().find(|d| d.0 == k) {
            Some(d) => d.1 += (end - start).max(0.),
            None => dur.push((k, (end - start).max(0.))),
        }
    }
    dur.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0., |d| (60_000_000. / d.0 as f64).round() as f32)
}

pub fn parse_osu(buf: &[u8]) -> Result<Db> {
    let r = &mut Reader::new(buf);
    let version = r.i32()?;
    r.take(13)?;
    let player = r.str()?.into();
    let n = r.count(60)?;
    let mut db = Db { player, ..Default::default() };
    let bytes = version < 20140609;
    let new_pairs = version >= 20250107;
    let pair = if new_pairs { 10 } else { 14 };
    let mut red = vec![];
    for _ in 0..n {
        if version < 20191106 {
            r.i32()?;
        }
        let artist = r.str()?;
        r.raw_str()?;
        let title = r.str()?;
        r.raw_str()?;
        let creator = r.str()?;
        let diff = r.str()?;
        r.raw_str()?;
        let (md5, file, status) = (r.str()?, r.str()?, r.u8()?);
        let (circles, sliders) = (r.u16()?, r.u16()?);
        r.take(2 + 8)?;
        let mut d = [0f32; 4];
        for x in &mut d {
            *x = if bytes { r.u8()? as f32 } else { r.f32()? };
        }
        r.f64()?;
        let mut stars = [0f32; 4];
        if !bytes {
            for mode in 0..4 {
                let c = r.count(pair)?;
                if mode > 0 {
                    r.take(c * pair)?;
                    continue;
                }
                for _ in 0..c {
                    r.u8()?;
                    let mods = r.i32()?;
                    r.u8()?;
                    let s = if new_pairs { r.f32()? } else { r.f64()? as f32 };
                    if let Some(i) = [0, 16, 64, 80].iter().position(|m| *m == mods) {
                        stars[i] = s;
                    }
                }
            }
        }
        if stars[3] == 0. {
            stars[3] = stars[2] * 1.07;
        }
        r.i32()?;
        let total = r.i32()?.max(0);
        r.i32()?;
        red.clear();
        for _ in 0..r.count(17)? {
            let (beat, off, is_red) = (r.f64()?, r.f64()?, r.bool()?);
            if is_red && beat > 0. {
                red.push((off, beat));
            }
        }
        let (id, set) = (r.i32()?, r.i32()?);
        r.take(4 + 4 + 2 + 4)?;
        let mode = r.u8()?;
        let (source, tags) = (String::from_utf8_lossy(r.raw_str()?).into_owned(), String::from_utf8_lossy(r.raw_str()?).into_owned());
        r.u16()?;
        r.raw_str()?;
        let unplayed = r.bool()?;
        let last = r.date()?;
        r.bool()?;
        let folder: Box<str> = r.str()?.trim().into();
        r.take(8 + 5 + if bytes { 2 } else { 0 } + 4 + 1)?;
        if set > 0 && db.folders.last().is_none_or(|l| l.0 != set) {
            db.folders.push((set, folder.clone()));
        }
        if mode == 0 {
            let genre = crate::genre::guess(&title, &source, &tags);
            let words = format!("{source} {tags}").to_lowercase();
            let tags: std::sync::Arc<str> = match db.maps.last() {
                Some(l) if *l.tags == *words => l.tags.clone(),
                _ => words.into(),
            };
            db.maps.push(Map { genre, tags, id, set, md5, title, artist, creator, version: diff, file, folder, status, ar: d[0], cs: d[1], hp: d[2], od: d[3], circles, sliders, stars, length: (total / 1000) as u32, bpm: main_bpm(&mut red, total as f64), unplayed, last });
        }
    }
    db.supporter = r.i32().unwrap_or(0) & 4 != 0;
    Ok(db)
}

/// Maps of a folder that osu!.db does not have yet, how many map files there are, and whether all their songs are in place.
pub fn folder(dir: &std::path::Path, name: &str, set: i32, skip: &dyn Fn(&str) -> bool) -> (Vec<Map>, usize, bool) {
    let (mut maps, mut files, mut ready) = (vec![], 0, true);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if !n.to_ascii_lowercase().ends_with(".osu") {
            continue;
        }
        files += 1;
        if skip(&n) {
            continue;
        }
        let Ok(raw) = std::fs::read(e.path()) else {
            ready = false;
            continue;
        };
        ready &= crate::song::beside(dir, &String::from_utf8_lossy(&raw)).is_some();
        maps.extend(read(&raw, name, &n, set));
    }
    (maps, files, ready && files > 0)
}
/// What osu! would write into osu!.db about this file. None: another game mode, or a broken map.
fn read(raw: &[u8], folder: &str, file: &str, set: i32) -> Option<Map> {
    let m = rosu_pp::Beatmap::from_bytes(raw).ok().filter(|m| m.mode == rosu_pp::model::mode::GameMode::Osu && !m.hit_objects.is_empty() && m.check_suspicion().is_ok())?;
    let text = String::from_utf8_lossy(raw);
    let get = |k: &str| crate::song::field(&text, k).unwrap_or_default();
    let stars = [0u32, 16, 64, 80].map(|k| rosu_pp::Difficulty::new().mods(k).lazer(false).calculate(&m).stars() as f32);
    let (title, source, tags) = (get("Title"), get("Source"), get("Tags"));
    let circles = m.hit_objects.iter().filter(|h| h.is_circle()).count();
    let sliders = m.hit_objects.iter().filter(|h| h.is_slider()).count();
    let num = |k: &str| get(k).parse::<i32>().ok().filter(|i| *i > 0);
    Some(Map {
        id: num("BeatmapID").unwrap_or(0),
        set: num("BeatmapSetID").unwrap_or(set),
        md5: format!("{:x}", md5::compute(raw)).into(),
        artist: get("Artist").into(),
        creator: get("Creator").into(),
        version: get("Version").into(),
        file: file.into(),
        folder: folder.into(),
        ar: m.ar,
        od: m.od,
        cs: m.cs,
        hp: m.hp,
        circles: circles.min(u16::MAX as usize) as u16,
        sliders: sliders.min(u16::MAX as usize) as u16,
        stars,
        length: (m.hit_objects.last()?.start_time / 1000.).max(0.) as u32,
        bpm: m.bpm().round() as f32,
        unplayed: true,
        genre: crate::genre::guess(title, source, tags),
        tags: format!("{source} {tags}").to_lowercase().into(),
        title: title.into(),
        ..Default::default()
    })
}

#[derive(Debug, Clone, Default)]
pub struct LocalScore {
    pub md5: Box<str>,
    pub player: Box<str>,
    pub n300: u16,
    pub n100: u16,
    pub n50: u16,
    pub misses: u16,
    pub score: u32,
    pub combo: u16,
    pub mods: u32,
    pub date: i64,
}
pub fn parse_scores(buf: &[u8]) -> Result<Vec<LocalScore>> {
    let r = &mut Reader::new(buf);
    r.i32()?;
    let mut out = vec![];
    for _ in 0..r.count(5)? {
        r.raw_str()?;
        for _ in 0..r.count(40)? {
            let mode = r.u8()?;
            r.i32()?;
            let (md5, player) = (r.str()?, r.str()?);
            r.raw_str()?;
            let (n300, n100, n50) = (r.u16()?, r.u16()?, r.u16()?);
            r.take(4)?;
            let misses = r.u16()?;
            let score = r.i32()?.max(0) as u32;
            let combo = r.u16()?;
            r.u8()?;
            let mods = r.i32()? as u32;
            r.raw_str()?;
            let date = r.date()?;
            r.take(4 + 8 + if mods & (1 << 23) != 0 { 8 } else { 0 })?;
            if mode == 0 {
                out.push(LocalScore { md5, player, n300, n100, n50, misses, score, combo, mods, date });
            }
        }
    }
    Ok(out)
}
