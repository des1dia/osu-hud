//! osu! collections. The game reads collection.db at start and writes it on exit, so pools wait in a queue until osu! is closed.
use crate::{config, osudb::Reader, win};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub name: String,
    pub maps: Vec<String>,
    /// Replace the maps instead of adding to them. Only "HUD Today" works this way.
    #[serde(default)]
    pub fresh: bool,
}
fn parse(b: &[u8]) -> Result<(i32, Vec<Collection>)> {
    let r = &mut Reader::new(b);
    let version = r.i32()?;
    let mut out = vec![];
    for _ in 0..r.count(5)? {
        let name = r.str()?.into();
        let n = r.count(1)?;
        out.push(Collection { name, maps: (0..n).map(|_| Ok(r.str()?.into())).collect::<Result<_>>()?, fresh: false });
    }
    ensure!(r.pos() == b.len(), "unknown data at the end of collection.db");
    Ok((version, out))
}
fn build(version: i32, l: &[Collection]) -> Vec<u8> {
    let mut b = version.to_le_bytes().to_vec();
    let s = |b: &mut Vec<u8>, t: &str| {
        b.push(11);
        let mut n = t.len();
        while n > 127 {
            b.push(n as u8 & 127 | 128);
            n >>= 7;
        }
        b.push(n as u8);
        b.extend(t.as_bytes());
    };
    b.extend((l.len() as i32).to_le_bytes());
    for c in l {
        s(&mut b, &c.name);
        b.extend((c.maps.len() as i32).to_le_bytes());
        c.maps.iter().for_each(|m| s(&mut b, m));
    }
    b
}
fn merge(all: &mut Vec<Collection>, new: &Collection) {
    let i = all.iter().position(|c| c.name == new.name).unwrap_or_else(|| {
        all.push(Collection { name: new.name.clone(), maps: vec![], fresh: false });
        all.len() - 1
    });
    if new.fresh {
        all[i].maps.clear();
    }
    for m in &new.maps {
        if !all[i].maps.contains(m) {
            all[i].maps.push(m.clone());
        }
    }
}
const QUEUE: &str = "collections.json";
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Queue {
    osu: PathBuf,
    list: Vec<Collection>,
    names: Vec<Rename>,
}
/// A pool with a new name. Its collection follows, if it holds nothing but the maps of the pool.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Rename {
    old: String,
    new: String,
    maps: Vec<String>,
}
impl Rename {
    fn apply(&self, all: &mut Vec<Collection>) {
        // A collection with the same name that the player made stays as it is.
        let ours = |c: &Collection| c.name == self.old && (c.name.starts_with("HUD") || c.maps.iter().all(|m| self.maps.contains(m)));
        let Some(i) = all.iter().position(ours) else { return };
        if all.iter().any(|c| c.name == self.new) {
            let c = all.remove(i);
            merge(all, &Collection { name: self.new.clone(), maps: c.maps, fresh: false });
        } else {
            all[i].name.clone_from(&self.new);
        }
    }
}
static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
pub fn queue(osu: &Path, c: Collection) {
    let _one = ONE.lock();
    let mut q: Queue = config::load(QUEUE);
    q.osu = osu.into();
    let fresh = c.fresh;
    merge(&mut q.list, &c);
    q.list.iter_mut().filter(|x| x.name == c.name).for_each(|x| x.fresh |= fresh);
    config::save(QUEUE, &q);
}
/// The collection of a pool gets the new name too. False: there is no such collection.
pub fn rename(osu: &Path, old: &str, new: &str, maps: Vec<String>) -> bool {
    let _one = ONE.lock();
    let mut q: Queue = config::load(QUEUE);
    q.osu = osu.into();
    let mut hit = false;
    for c in q.list.iter_mut().filter(|c| c.name == old) {
        (c.name, hit) = (new.into(), true);
    }
    if let Some(i) = q.names.iter().position(|r| r.new == old) {
        // Renamed twice: only the last name counts.
        (q.names[i].new, q.names[i].maps, hit) = (new.into(), maps, true);
        q.names.retain(|r| r.old != r.new);
    } else if fs::read(osu.join("collection.db")).ok().and_then(|b| parse(&b).ok()).is_some_and(|(_, l)| l.iter().any(|c| c.name == old)) {
        q.names.push(Rename { old: old.into(), new: new.into(), maps });
        hit = true;
    }
    if hit {
        config::save(QUEUE, &q);
    }
    hit && !(q.list.is_empty() && q.names.is_empty())
}
pub fn waits() -> bool {
    let q: Queue = config::load(QUEUE);
    !q.list.is_empty() || !q.names.is_empty()
}
pub fn flush() -> Result<usize> {
    let _one = ONE.lock();
    let q: Queue = config::load(QUEUE);
    if q.list.is_empty() && q.names.is_empty() || win::find_osu().is_some() {
        return Ok(0);
    }
    write(&q.osu, &q.list, &q.names)?;
    config::save(QUEUE, &Queue::default());
    Ok(q.list.len().max(q.names.len()))
}
fn write(osu: &Path, q: &[Collection], names: &[Rename]) -> Result<()> {
    let f = osu.join("collection.db");
    let (version, mut all) = match fs::read(&f) {
        Ok(b) => {
            let old = parse(&b).context("collection.db could not be read, so it was left untouched")?;
            // A backup in case something goes wrong. The last ten are kept.
            let dir = config::data_dir().join("backups");
            fs::create_dir_all(&dir)?;
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
            fs::write(dir.join(format!("collection-{now}.db")), &b)?;
            let mut l: Vec<_> = fs::read_dir(&dir)?.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("collection-"))).collect();
            l.sort();
            l.iter().rev().skip(10).for_each(|p| _ = fs::remove_file(p));
            old
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && osu.join("osu!.exe").exists() => (20250107, vec![]),
        Err(e) => return Err(e.into()),
    };
    names.iter().for_each(|r| r.apply(&mut all));
    q.iter().for_each(|c| merge(&mut all, c));
    let b = build(version, &all);
    ensure!(parse(&b)?.1 == all, "the new collection.db did not pass the check");
    let tmp = f.with_extension("hud-tmp");
    fs::write(&tmp, b)?;
    fs::rename(tmp, f)?;
    Ok(())
}

#[cfg(test)]
#[test]
fn keeps_what_was_there() {
    let c = |n: &str, m: &[&str]| Collection { name: n.into(), maps: m.iter().map(|x| x.to_string()).collect(), fresh: false };
    let long = "Моя коллекция ".repeat(20);
    let old = vec![c(&long, &["a", "b"]), c("HUD: Aim", &["x"]), c("", &[])];
    let b = build(20250107, &old);
    let (v, mut all) = parse(&b).unwrap();
    assert_eq!((v, &all), (20250107, &old));
    merge(&mut all, &c("HUD: Aim", &["x", "y"]));
    merge(&mut all, &c("HUD: Speed", &["z"]));
    assert_eq!(all, [c(&long, &["a", "b"]), c("HUD: Aim", &["x", "y"]), c("", &[]), c("HUD: Speed", &["z"])]);
    assert!(parse(&b[..b.len() - 1]).is_err() && parse(&[b.clone(), vec![1]].concat()).is_err(), "a damaged file stays untouched");
    let d = std::env::temp_dir().join(format!("hud-col-{}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    assert!(write(&d, &old, &[]).is_err(), "not an osu! folder");
    fs::write(d.join("osu!.exe"), "").unwrap();
    write(&d, &old[1..2], &[]).unwrap();
    assert_eq!(parse(&fs::read(d.join("collection.db")).unwrap()).unwrap().1, old[1..2]);
    // A pool with a new name takes its collection along. One that the player filled stays.
    let r = |a: &str, b: &str, m: &[&str]| Rename { old: a.into(), new: b.into(), maps: m.iter().map(|x| x.to_string()).collect() };
    write(&d, &[c("My maps", &["q", "w"]), c("Streams", &["s"])], &[r("HUD: Aim", "Jumps", &[])]).unwrap();
    write(&d, &[c("Evening", &["q"])], &[r("My maps", "Evening", &["q"]), r("Streams", "Fast", &["s", "t"]), r("Nothing", "New", &[])]).unwrap();
    assert_eq!(parse(&fs::read(d.join("collection.db")).unwrap()).unwrap().1, [c("Jumps", &["x"]), c("My maps", &["q", "w"]), c("Fast", &["s"]), c("Evening", &["q"])]);
    write(&d, &[], &[r("Fast", "Jumps", &["s"])]).unwrap();
    assert_eq!(parse(&fs::read(d.join("collection.db")).unwrap()).unwrap().1, [c("Jumps", &["x", "s"]), c("My maps", &["q", "w"]), c("Evening", &["q"])]);
    fs::write(d.join("collection.db"), "мусор").unwrap();
    assert!(write(&d, &old, &[]).is_err());
    assert_eq!(fs::read(d.join("collection.db")).unwrap(), "мусор".as_bytes());
    fs::remove_dir_all(d).unwrap();
}
