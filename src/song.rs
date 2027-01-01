//! Files that belong to a map: its song and its background.
//! They are usually in the folder of the map. But osu! may still be unpacking a new map, and a map that is not installed has only its archive.
use crate::{
    config,
    library::{detect_songs, inside, set_id},
    zip,
};
use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().take(200).find_map(|l| l.trim_start().strip_prefix(key)?.trim_start().strip_prefix(':')).map(str::trim).filter(|v| !v.is_empty())
}
/// The song file, if it is here and osu! has finished writing it.
pub fn here(map: &Path) -> Option<PathBuf> {
    let b = fs::read(map).ok()?;
    beside(map.parent()?, &String::from_utf8_lossy(&b))
}
pub fn beside(dir: &Path, text: &str) -> Option<PathBuf> {
    // While a file is being written, Windows does not let others open it.
    inside(dir, field(text, "AudioFilename")?).filter(|f| fs::File::open(f).and_then(|f| f.metadata()).is_ok_and(|m| m.is_file() && m.len() > 0))
}
/// A folder that has changed a moment ago: osu! may still be writing there.
pub fn young(dir: &Path, secs: u64) -> bool {
    fs::metadata(dir).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().map_or(true, |e| e < Duration::from_secs(secs)))
}
/// The song of a map: the end of its name and the file. For a new map it waits until osu! has unpacked it.
pub fn song(map: &Path, osu: &Path, wait: Duration) -> Result<(String, Vec<u8>)> {
    let raw = fs::read(map).context("cannot read the map file")?;
    let text = String::from_utf8_lossy(&raw);
    let name = field(&text, "AudioFilename").context("the map has no music file")?;
    let dir = map.parent().unwrap_or(map);
    let (start, mut first) = (Instant::now(), true);
    loop {
        if let Some(b) = find(map, &text, osu, name, first) {
            return Ok((Path::new(name).extension().map_or("mp3".into(), |e| e.to_string_lossy().to_lowercase()), b));
        }
        let new = young(dir, 900) && !dir.starts_with(config::data_dir());
        if !new || start.elapsed() > wait {
            let l: Vec<String> = fs::read_dir(dir).into_iter().flatten().flatten().take(40).map(|e| format!("{:?} {}", e.file_name(), e.metadata().map_or(0, |m| m.len()))).collect();
            config::log(&format!("No song {name:?} in {}: {}", dir.display(), l.join(", ")));
            bail!(if new { "osu! has not unpacked the song of this map yet. Try again in a minute" } else { "the song file is not in the map folder" });
        }
        first = false;
        std::thread::sleep(Duration::from_millis(400));
    }
}
pub fn background(map: &Path, text: &str, osu: &Path, name: &str) -> Option<Vec<u8>> {
    find(map, text, osu, name, true)
}
/// `far`: look into archives and other folders of the same set too.
fn find(map: &Path, text: &str, osu: &Path, name: &str, far: bool) -> Option<Vec<u8>> {
    let read = |d: &Path| inside(d, name).and_then(|f| fs::read(f).ok()).filter(|b| !b.is_empty());
    let dir = map.parent()?;
    if let Some(b) = read(dir) {
        return Some(b);
    }
    if !far {
        return None;
    }
    let set = field(text, "BeatmapSetID").and_then(|s| s.parse().ok()).filter(|s| *s > 0).or_else(|| set_id(&dir.file_name()?.to_string_lossy()))?;
    let songs = detect_songs(osu);
    let of_set = |d: &Path| -> Vec<PathBuf> { fs::read_dir(d).into_iter().flatten().flatten().filter(|e| set_id(&e.file_name().to_string_lossy()) == Some(set)).map(|e| e.path()).collect() };
    let mut l = of_set(&songs);
    l.extend(config::downloads_dir().iter().flat_map(|d| of_set(d)));
    if let Some(b) = l.iter().filter(|p| p.as_path() != dir && p.is_dir()).find_map(|d| read(d)) {
        return Some(b);
    }
    let want = name.trim_matches('"').replace('\\', "/").to_lowercase();
    l.iter().filter(|p| zip::is_osz(p)).find_map(|p| {
        let all = zip::read(&fs::read(p).ok()?, |n| n.to_lowercase() == want).ok()?;
        all.into_iter().next().map(|f| f.1).filter(|b| !b.is_empty())
    })
}

#[cfg(test)]
#[test]
fn finds_the_song() {
    let d = std::env::temp_dir().join(format!("hud-song-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    let (map, other) = (d.join("Songs/77 A - S/a.osu"), d.join("maps/5.osu"));
    let text = "osu file format v14\n\n[General]\nAudioFilename: Audio.mp3\n\n[Metadata]\nBeatmapSetID:77\n";
    for f in [&map, &other] {
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, text).unwrap();
    }
    let get = |f: &Path, ms| song(f, &d, Duration::from_millis(ms)).map(|s| (s.0, s.1));
    // Nothing yet: say so, and do not wait for an old map.
    assert!(get(&map, 0).unwrap_err().to_string().contains("not unpacked"));
    // The archive is still there.
    fs::write(d.join("Songs/77 A - S.osz"), zip::write(&[("a.osu".into(), text.into()), ("audio.mp3".into(), vec![1, 2, 3])])).unwrap();
    assert_eq!(get(&map, 0).unwrap(), ("mp3".into(), vec![1, 2, 3]));
    assert_eq!(get(&other, 0).unwrap().1, [1, 2, 3]);
    fs::remove_file(d.join("Songs/77 A - S.osz")).unwrap();
    // osu! writes the song a second later.
    let late = d.join("Songs/77 A - S/Audio.mp3");
    let t = std::thread::spawn({
        let late = late.clone();
        move || {
            std::thread::sleep(Duration::from_millis(600));
            fs::write(late, [9]).unwrap();
        }
    });
    assert!(here(&map).is_none());
    assert_eq!(get(&map, 5000).unwrap().1, [9]);
    t.join().unwrap();
    assert_eq!(here(&map), Some(late));
    // Our own copy of the map file finds the folder of the set.
    assert_eq!(get(&other, 0).unwrap().1, [9]);
    fs::remove_dir_all(d).unwrap();
}
