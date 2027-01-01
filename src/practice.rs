//! A hard part as a separate map: a piece with music, repeated, at three speeds.
use crate::{audio, player, win};
use anyhow::{Context, Result, ensure};
use std::path::Path;

pub const MARK: &str = "(HUD practice)";
const SPEEDS: [u32; 3] = [75, 90, 100];
const LOOPS: usize = 4;
const LEAD: f64 = 1500.;

#[derive(Default)]
pub struct Osu<'a> {
    /// The first line. Old versions place notes a bit differently, so it must stay.
    pub format: &'a str,
    /// osu! plays maps older than v5 this many ms later than written.
    pub late: f64,
    pub head: Vec<(&'a str, Vec<&'a str>)>,
    pub timing: Vec<(f64, Vec<&'a str>)>,
    pub objects: Vec<(f64, Vec<&'a str>)>,
}
pub fn split(t: &str) -> Osu<'_> {
    let format = t.lines().map(str::trim).find(|l| l.starts_with("osu file format")).unwrap_or("osu file format v14");
    let v: i32 = format.rsplit('v').next().and_then(|v| v.parse().ok()).unwrap_or(14);
    let mut o = Osu { format, late: if v < 5 { 24. } else { 0. }, ..Default::default() };
    let mut sec = "";
    for l in t.lines().map(str::trim_end) {
        if l.starts_with('[') {
            sec = l;
            if !matches!(sec, "[TimingPoints]" | "[HitObjects]") {
                o.head.push((sec, vec![]));
            }
            continue;
        }
        if l.is_empty() {
            continue;
        }
        let f: Vec<&str> = l.split(',').collect();
        match sec {
            "[TimingPoints]" => o.timing.extend(f[0].trim().parse().ok().map(|t| (t, f))),
            "[HitObjects]" => o.objects.extend(f.get(2).and_then(|t| t.trim().parse().ok()).map(|t| (t, f))),
            _ => {
                if let Some(h) = o.head.last_mut() {
                    h.1.push(l);
                }
            }
        }
    }
    o
}
fn map(t: &str, from: f64, to: f64, speed: f64, part: f64, audio: &str, name: &str) -> Result<String> {
    let o = split(t);
    let inside: Vec<&(f64, Vec<&str>)> = o.objects.iter().filter(|x| x.0 >= from && x.0 <= to).collect();
    ensure!(inside.len() >= 3, "too few notes in this part");
    let mut out = format!("{}\n", o.format);
    for (sec, lines) in &o.head {
        if matches!(*sec, "[Editor]") {
            continue;
        }
        out += &format!("\n{sec}\n");
        for l in lines {
            let key = l.split(':').next().unwrap_or("").trim();
            let new = match (*sec, key) {
                ("[General]", "AudioFilename") => format!("AudioFilename: {audio}"),
                ("[General]", "AudioLeadIn") => "AudioLeadIn: 1000".into(),
                ("[General]", "PreviewTime") => "PreviewTime: 0".into(),
                ("[Metadata]", "Title" | "TitleUnicode") => format!("{l} {MARK}"),
                ("[Metadata]", "Version") => format!("Version:{name}"),
                ("[Metadata]", "BeatmapID") => "BeatmapID:0".into(),
                ("[Metadata]", "BeatmapSetID") => "BeatmapSetID:-1".into(),
                ("[Events]", _) if !(l.starts_with("0,") && l.contains('"')) => continue,
                _ => (*l).to_owned(),
            };
            out += &new;
            out.push('\n');
        }
    }
    let move_ = |x: f64, k: usize| k as f64 * part + LEAD + (x - from) / speed;
    let red = o.timing.iter().filter(|p| beat(&p.1) > 0.).rfind(|p| p.0 <= from + 1.).or(o.timing.iter().find(|p| beat(&p.1) > 0.)).context("the map has no timing")?;
    let green = o.timing.iter().filter(|p| beat(&p.1) < 0.).rfind(|p| p.0 <= from + 1. && p.0 >= red.0);
    out += "\n[TimingPoints]\n";
    for k in 0..LOOPS {
        let start = move_(from, k);
        // Beats are counted from the real line, but not before the start of the repeat.
        let len = beat(&red.1) / speed;
        let phase = ((red.0 - from) / speed).rem_euclid(len);
        let at = start + phase - (((LEAD.min(start) + phase) / len).floor().max(1.)) * len;
        let mut put = |t: f64, p: &[&str]| {
            let b = beat(p);
            out += &format!("{:.0},{}{}\n", t, if b > 0. { b / speed } else { b }, rest(p));
        };
        put(at, &red.1);
        if let Some(g) = green {
            put(at, &g.1);
        }
        for p in o.timing.iter().filter(|p| p.0 > from + 1. && p.0 <= to) {
            put(move_(p.0, k), &p.1);
        }
    }
    out += "\n[HitObjects]\n";
    for k in 0..LOOPS {
        for (i, (t, f)) in inside.iter().map(|x| (x.0, &x.1)).enumerate() {
            let mut f: Vec<String> = f.iter().map(|s| (*s).to_owned()).collect();
            f[2] = format!("{:.0}", move_(t, k));
            let kind: i32 = f.get(3).and_then(|x| x.trim().parse().ok()).unwrap_or(1);
            if i == 0 {
                f[3] = (kind | 4).to_string();
            }
            if kind & 8 != 0 {
                let e: f64 = f.get(5).and_then(|x| x.parse().ok()).unwrap_or(t);
                f[5] = format!("{:.0}", move_(e.min(to), k));
            }
            out += &f.join(",");
            out.push('\n');
        }
    }
    Ok(out)
}
/// How long to wait for the song of a new map.
pub const WAIT: std::time::Duration = std::time::Duration::from_secs(20);
/// Everything after the time and the beat length. Very old maps have nothing there.
pub fn rest(p: &[&str]) -> String {
    p.iter().skip(2).map(|x| format!(",{x}")).collect()
}
pub fn beat(p: &[&str]) -> f64 {
    p.get(1).and_then(|b| b.trim().parse().ok()).unwrap_or(0.)
}
pub fn hardest(raw: &[u8]) -> Option<f64> {
    let m = rosu_pp::Beatmap::from_bytes(raw).ok()?;
    let (a, b) = (m.hit_objects.first()?.start_time, m.hit_objects.last()?.start_time);
    let v = crate::auto::curve(raw, 0, a, b + 1., 200)?.both();
    // Average over neighbours: we want a hard part, not one note.
    let sum = |i: usize| v[i.saturating_sub(2)..(i + 3).min(v.len())].iter().sum::<f32>();
    let i = (0..v.len()).max_by(|x, y| sum(*x).total_cmp(&sum(*y)))?;
    Some(a + (b - a) * (i as f64 + 0.5) / v.len() as f64)
}
pub fn build(osu: &Path, file: &Path, at: f64, offset: f64) -> Result<(String, Vec<(String, Vec<u8>)>)> {
    let raw = std::fs::read(file).context("cannot read the map file")?;
    let text = String::from_utf8_lossy(&raw);
    let text = text.trim_start_matches('\u{feff}');
    let o = split(text);
    ensure!(o.objects.len() > 3, "the map has no notes");
    // Start on a new combo for a smooth entry.
    let mut from = o.objects.iter().rfind(|x| x.0 <= at - 4000. && x.1.get(3).and_then(|k| k.parse::<i32>().ok()).is_some_and(|k| k & 4 != 0)).filter(|x| x.0 >= at - 9000.).map(|x| x.0);
    if from.is_none() {
        from = o.objects.iter().find(|x| x.0 >= at - 6000.).map(|x| x.0);
    }
    let from = from.context("nothing to practise here")?;
    let to = at + 4000.;
    let get = |k: &str| o.head.iter().flat_map(|h| &h.1).find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_owned();
    let (rate, pcm) = audio::pcm(crate::song::song(file, osu, WAIT)?.1).context("cannot decode the music")?;
    let clock = |ms: f64| format!("{}:{:02}", (ms / 60000.) as u32, (ms / 1000.) as u32 % 60);
    let place = format!("{}-{}", clock(from), clock(to));
    // The last note may be a slider.
    let tail = 1200.;
    let mut files = vec![];
    for s in SPEEDS {
        let v = s as f64 / 100.;
        let one = {
            let a = from - LEAD * v + o.late * (1. - v) + offset;
            let cut: Vec<[f32; 2]> = (0..((to + tail - a) / 1000. * rate as f64) as i64).map(|i| { let i = i + (a / 1000. * rate as f64) as i64; if i < 0 { [0.; 2] } else { pcm.get(i as usize).copied().unwrap_or([0.; 2]) } }).collect();
            let mut x = audio::retime(&cut, v, false);
            // Fade the edges, or the joint clicks.
            let (n, f) = (x.len(), (rate as usize / 1000 * 150).min(x.len() / 2));
            for i in 0..f {
                let k = i as f32 / f as f32;
                x[i] = x[i].map(|s| s * k);
                x[n - 1 - i] = x[n - 1 - i].map(|s| s * k);
            }
            x
        };
        let part = one.len() as f64 / rate as f64 * 1000.;
        let sound = format!("{s}.ogg");
        let version = format!("{} {place} {s}%", get("Version:"));
        let t = map(text, from, to, v, part, &sound, &version)?;
        files.push((win::map_name(&format!("{} [{version}]", get("Title:")), &t), t.into_bytes()));
        files.push((sound, audio::ogg(rate, &one.repeat(LOOPS))?));
    }
    if let (Some(f), Some(d)) = (crate::images::background(file), file.parent())
        && let (Ok(b), Ok(n)) = (std::fs::read(&f), f.strip_prefix(d)) {
            files.push((n.to_string_lossy().replace('\\', "/"), b));
        }
    let name = win::file_name(&format!("{} - {} {}", get("Artist:"), get("Title:"), place.replace(':', ".")));
    Ok((name, files))
}
pub fn send(osu: &Path, file: &Path, at: Option<f64>) -> Result<String> {
    let at = match at {
        Some(t) => t,
        None => hardest(&std::fs::read(file).context("cannot read the map file")?).context("could not find the hard part")?,
    };
    let (name, files) = build(osu, file, at, player::Prefs::load().offset as f64)?;
    crate::trainer::import(osu, "practice", &format!("HUD practice {name}"), &files)?;
    Ok(name)
}

#[cfg(test)]
#[test]
fn loops_a_part() {
    let mut t = "osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Editor]\nBookmarks: 1\n\n[Metadata]\nTitle:Song\nVersion:Hard\nBeatmapID:5\n\n[Difficulty]\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[Events]\n0,0,\"bg.jpg\",0,0\n2,1,2\n\n[TimingPoints]\n100,300,4,2,1,50,1,0\n5000,-50,4,2,1,50,0,0\n12000,-100,4,2,1,50,0,0\n\n[HitObjects]\n".to_owned();
    for i in 0..60 {
        t += &format!("{},{},{},{},0{}\n", 50 + i * 5, 100, 100 + i * 300, if i % 8 == 0 { 5 } else { 1 }, if i == 40 { "" } else { ",0:0:0:0:" });
    }
    let (from, to) = (9700., 14500.);
    for speed in [1., 0.75] {
        let part = LEAD + (to - from + 1200.) / speed;
        let m = map(&t, from, to, speed, part, "75.ogg", "x").unwrap();
        let p = rosu_pp::Beatmap::from_bytes(m.as_bytes()).unwrap();
        let n = t.lines().filter_map(|l| l.split(',').nth(2)?.parse::<f64>().ok().filter(|_| l.contains("0:0") || l.ends_with(",0"))).filter(|x| *x >= from && *x <= to).count();
        assert_eq!(p.hit_objects.len(), n * LOOPS);
        assert!(p.hit_objects.windows(2).all(|w| w[0].start_time < w[1].start_time));
        assert!((p.hit_objects[0].start_time - LEAD).abs() < 1.);
        let r = &p.timing_points[0];
        assert!((r.beat_len - 300. / speed).abs() < 0.01 && r.time <= p.hit_objects[0].start_time);
        let k = (p.hit_objects[0].start_time - r.time) / r.beat_len;
        assert!((k - k.round()).abs() < 0.01, "{k}");
        assert!(m.contains(MARK) && m.contains("AudioFilename: 75.ogg") && !m.contains("Bookmarks") && !m.contains("2,1,2"));
    }
}
#[cfg(test)]
#[test]
fn real_maps() {
    let Ok(d) = std::env::var("HUD_MAPS") else { return };
    let (mut q, mut n) = (vec![std::path::PathBuf::from(d)], 0);
    while let Some(d) = q.pop() {
        for f in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            if f.is_dir() {
                q.push(f);
            } else if f.extension().is_some_and(|e| e == "osu") {
                let raw = std::fs::read(&f).unwrap();
                let Some(at) = hardest(&raw) else { continue };
                let t = String::from_utf8_lossy(&raw).into_owned();
                let o = split(&t);
                let from = o.objects.iter().find(|x| x.0 >= at - 6000.).unwrap().0;
                match map(&t, from, at + 4000., 0.75, 20000., "a.wav", "x") {
                    Ok(m) => {
                        let p = rosu_pp::Beatmap::from_bytes(m.as_bytes()).unwrap();
                        assert!(!p.hit_objects.is_empty() && p.check_suspicion().is_ok(), "{}", f.display());
                        n += 1;
                    }
                    Err(e) => println!("{}: {e}", f.display()),
                }
            }
        }
    }
    println!("{n} made");
}
#[cfg(test)]
#[test]
fn whole() {
    let Ok(f) = std::env::var("HUD_OSZ") else { return };
    let f = std::path::PathBuf::from(f);
    let t = std::time::Instant::now();
    let (n, b) = build(Path::new(""), &f, hardest(&std::fs::read(&f).unwrap()).unwrap(), 0.).unwrap();
    let b = crate::zip::write(&b);
    println!("{n}: {} KB in {:?}", b.len() / 1024, t.elapsed());
    std::fs::write(std::env::var("HUD_OUT").unwrap(), b).unwrap();
}
