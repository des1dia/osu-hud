//! Replay files, .osr.
use crate::osudb::Reader;
use anyhow::{Context, Result, bail, ensure};
use std::path::PathBuf;

pub const M1: u8 = 1;
pub const M2: u8 = 2;
pub const K1: u8 = 4;
pub const K2: u8 = 8;

#[derive(Debug, Clone, Default)]
pub struct Head {
    pub path: PathBuf,
    pub mode: u8,
    pub version: i32,
    pub md5: String,
    pub player: String,
    pub hits: [u32; 4],
    pub score: i32,
    pub combo: u32,
    pub perfect: bool,
    pub mods: u32,
    pub life: Vec<(f32, f32)>,
    pub date: i64,
    pub data: (usize, usize),
}
impl Head {
    pub fn acc(&self) -> f32 {
        accuracy(self.hits)
    }
    pub fn grade(&self) -> &'static str {
        let n = self.hits.iter().sum::<u32>().max(1) as f32;
        let p = self.hits[0] as f32 / n;
        let silver = self.mods & (crate::mods::HD | crate::mods::FL) != 0;
        match self.hits {
            [_, 0, 0, 0] => if silver { "XH" } else { "X" },
            [_, _, f, 0] if p > 0.9 && f as f32 / n <= 0.01 => if silver { "SH" } else { "S" },
            [_, _, _, m] if (p > 0.8 && m == 0) || p > 0.9 => "A",
            [_, _, _, m] if (p > 0.7 && m == 0) || p > 0.8 => "B",
            _ if p > 0.6 => "C",
            _ => "D",
        }
    }
}
pub fn accuracy(h: [u32; 4]) -> f32 {
    let n: u32 = h.iter().sum();
    if n == 0 { 100. } else { (300 * h[0] + 100 * h[1] + 50 * h[2]) as f32 / (3 * n) as f32 }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Frame {
    pub t: i64,
    pub x: f32,
    pub y: f32,
    pub keys: u8,
}

pub fn head(b: &[u8]) -> Result<Head> {
    let r = &mut Reader::new(b);
    let mut h = Head { mode: r.u8()?, version: r.i32()?, ..Default::default() };
    if h.mode > 3 || !(20070000..40000000).contains(&h.version) {
        bail!("not a replay file");
    }
    h.md5 = r.str()?.into();
    h.player = r.str()?.into();
    r.str()?;
    let [n300, n100, n50] = [r.u16()?, r.u16()?, r.u16()?];
    r.take(4)?;
    h.hits = [n300, n100, n50, r.u16()?].map(u32::from);
    h.score = r.i32()?;
    h.combo = r.u16()? as u32;
    h.perfect = r.bool()?;
    h.mods = r.i32()? as u32;
    h.life = r.str()?.split(',').filter_map(|p| p.split_once('|')).filter_map(|(t, v)| Some((t.trim().parse().ok()?, v.parse().ok()?))).collect();
    h.date = r.date()?;
    let n = r.i32()?;
    h.data = (r.pos(), n.max(0) as usize);
    Ok(h)
}
/// Reads only the start of the file: the list needs no frames.
pub fn peek(path: PathBuf) -> Result<Head> {
    use std::io::Read;
    let mut b = vec![];
    let n = std::fs::File::open(&path)?.take(16 << 10).read_to_end(&mut b)?;
    let h = head(&b).or_else(|e| if n == 16 << 10 { head(&std::fs::read(&path)?) } else { Err(e) })?;
    Ok(Head { path, ..h })
}
/// Cursor data after unpacking. An hour of play is about 8 MB. A few kilobytes of an evil file could unpack into gigabytes.
const RAW: usize = 32 << 20;
/// No pause in a replay is longer, in milliseconds.
const DAY: f64 = 86_400_000.;
/// No tablet sends the cursor further.
const FAR: f32 = 1e6;
fn unpack(mut d: &[u8]) -> Result<Vec<u8>> {
    struct Cap(Vec<u8>);
    impl std::io::Write for Cap {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            if self.0.len() + b.len() > RAW {
                return Err(std::io::Error::other("too long"));
            }
            self.0.extend(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let size = d.get(5..13).map(|b| u64::from_le_bytes(b.try_into().unwrap())).context("cursor data is damaged")?;
    ensure!(size == u64::MAX || size <= RAW as u64, "cursor data is too long");
    let mut out = Cap(vec![]);
    let how = lzma_rs::decompress::Options { memlimit: Some(RAW * 2), ..Default::default() };
    lzma_rs::lzma_decompress_with_options(&mut d, &mut out, &how).map_err(|e| anyhow::anyhow!("cursor data is damaged: {e}"))?;
    ensure!(d.len() <= 8, "there is something else in the cursor data");
    Ok(out.0)
}
/// For replays that go to other players or come from them. Every byte must have its place in a replay: nothing can hide between the fields,
/// inside the cursor data or after the end. Returns the file as it may be passed on.
pub fn strict(b: &[u8]) -> Result<Vec<u8>> {
    let h = head(b)?;
    ensure!(h.mode == 0, "only osu!standard replays");
    let mut r = Reader::new(b);
    r.take(5)?;
    let hex = |s: &str| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit());
    ensure!(hex(&r.str()?), "not a replay: no map");
    let name = r.str()?;
    ensure!(name.chars().count() <= 64 && !name.contains(|c: char| c.is_control() || c == '\u{fffd}'), "not a replay: bad player name");
    let sum = r.str()?;
    ensure!(sum.is_empty() || hex(&sum), "not a replay: bad checksum");
    r.take(12 + 4 + 2 + 1 + 4)?;
    let life = r.str()?;
    ensure!(life.len() <= 1 << 20 && life.split(',').all(|p| p.is_empty() || p.split_once('|').is_some_and(|(t, v)| number(t, DAY) && number(v, 1e3))), "not a replay: bad health data");
    let end = h.data.0 + h.data.1;
    let raw = unpack(b.get(h.data.0..end).context("the file is not complete")?)?;
    let text = std::str::from_utf8(&raw).ok().filter(|t| t.is_ascii()).context("not a replay: bad cursor data")?;
    let text = text.strip_suffix(',').unwrap_or(text);
    for p in text.split(',') {
        let mut i = p.split('|');
        let ok = [DAY, FAR as f64, FAR as f64, 1e10].into_iter().all(|most| i.next().is_some_and(|v| number(v, most)));
        ensure!(ok && i.next().is_none(), "not a replay: bad cursor data");
    }
    frames(b, &h)?;
    // After the cursor: the number of the score. lazer writes more, and nobody needs that here.
    let tail = &b[end..];
    let tail = if h.version >= 30_000_000 { &tail[..tail.len().min(8)] } else { tail };
    let more = if h.mods & 1 << 23 != 0 { 8 } else { 0 };
    ensure!([0, 4, 8, 8 + more].contains(&tail.len()), "there is something else after the replay");
    Ok([&b[..end], tail].concat())
}
fn number(s: &str, most: f64) -> bool {
    s.len() <= 32 && s.bytes().all(|c| c.is_ascii_digit() || b"+-.eE".contains(&c)) && s.parse::<f64>().is_ok_and(|v| v.abs() <= most)
}
pub fn frames(b: &[u8], h: &Head) -> Result<Vec<Frame>> {
    let d = b.get(h.data.0..h.data.0 + h.data.1).filter(|d| !d.is_empty()).context("the file has no cursor data")?;
    let raw = unpack(d)?;
    let text = String::from_utf8_lossy(&raw);
    let (mut t, mut out) = (0i64, Vec::<Frame>::new());
    for p in text.split(',') {
        let mut i = p.split('|');
        let (Some(w), Some(x), Some(y), Some(k)) = (i.next(), i.next(), i.next(), i.next()) else { continue };
        let (Ok(w), Ok(x), Ok(y), Ok(k)) = (w.parse::<f64>(), x.parse::<f32>(), y.parse::<f32>(), k.parse::<i64>()) else { continue };
        if w == -12345. {
            continue; // random seed, not a frame
        }
        if !(w.abs() <= DAY && x.abs() <= FAR && y.abs() <= FAR) {
            continue;
        }
        t += w as i64;
        // The first frames are stubs with the cursor far away.
        if y <= -400. && out.is_empty() {
            continue;
        }
        if out.last().is_some_and(|l| t < l.t) {
            continue;
        }
        out.push(Frame { t, x, y, keys: (k & 31) as u8 });
    }
    if out.len() < 2 {
        bail!("cursor data is empty");
    }
    Ok(out)
}
/// Where the cursor is. A replay has about 60 records a second. Straight lines between them make corners, and a fast
/// cursor then jerks from one to the next, so here it follows a smooth curve through all records.
pub fn cursor(f: &[Frame], t: f64) -> (egui::Pos2, u8) {
    let i = f.partition_point(|f| f.t as f64 <= t);
    let Some(a) = i.checked_sub(1).map(|i| f[i]) else { return (egui::pos2(f[0].x, f[0].y), 0) };
    let at = |f: &Frame| egui::pos2(f.x, f.y);
    let Some(b) = f.get(i).filter(|b| b.t > a.t) else { return (at(&a), a.keys) };
    let long = (b.t - a.t) as f32;
    let k = ((t - a.t as f64) / long as f64).clamp(0., 1.) as f32;
    let (p, q) = (at(&a), at(b));
    // The game stood still for a moment: nobody knows the way.
    if long > 100. {
        return (p + (q - p) * k, a.keys);
    }
    let v = (q - p) / long;
    // The speed in a record: over both its sides, but never so high that the curve would go past the next record.
    let speed = |far: Option<&Frame>, here: egui::Pos2, time: i64| {
        let Some(n) = far.filter(|n| (n.t - time).abs() <= 100) else { return v };
        let d = (time - n.t) as f32;
        let w = (here - at(n)) / d;
        let m = (w * d.abs() + v * long) / (d.abs() + long);
        let most = 3. * w.length().min(v.length());
        if m.length() > most { m * (most / m.length()) } else { m }
    };
    let m0 = speed(f[..i].iter().rev().find(|n| n.t < a.t), p, a.t) * long;
    let m1 = speed(f[i..].iter().find(|n| n.t > b.t), q, b.t) * long;
    let (k2, k3) = (k * k, k * k * k);
    let c = p.to_vec2() * (2. * k3 - 3. * k2 + 1.) + m0 * (k3 - 2. * k2 + k) + q.to_vec2() * (3. * k2 - 2. * k3) + m1 * (k3 - k2);
    (c.to_pos2(), a.keys)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    #[test]
    fn curve() {
        let of = |l: &[(i64, f32, f32)]| l.iter().map(|q| Frame { t: q.0, x: q.1, y: q.2, keys: 0 }).collect::<Vec<_>>();
        // A spinner: nine records a turn. The cursor stays on the circle and keeps its speed.
        let round: Vec<(i64, f32, f32)> = (0..40).map(|i| (i * 17, 256. + 100. * (i as f32 * 0.7).cos(), 192. + 100. * (i as f32 * 0.7).sin())).collect();
        let f = of(&round);
        let way: Vec<egui::Pos2> = (200..400).map(|t| cursor(&f, t as f64).0).collect();
        assert!(way.iter().all(|p| (p.distance(egui::pos2(256., 192.)) - 100.).abs() < 1.5), "straight lines miss it by 6");
        let turn = |w: &[egui::Pos2]| (w[1] - w[0]).normalized().dot((w[2] - w[1]).normalized());
        assert!(way.windows(3).all(|w| turn(w) > 0.995), "no corners");
        // Every record is hit exactly.
        assert!(round.iter().all(|q| cursor(&f, q.0 as f64).0.distance(egui::pos2(q.1, q.2)) < 1e-3));
        // A flick and a stop: the cursor does not fly past the note, and it does not go back before the start.
        let f = of(&[(0, 0., 0.), (16, 0., 0.), (33, 60., 0.), (50, 100., 0.), (51, 100., 0.), (67, 100., 0.), (84, 100., 0.)]);
        let x: Vec<f32> = (0..840).map(|t| cursor(&f, t as f64 / 10.).0.x).collect();
        assert!(x.windows(2).all(|w| w[1] >= w[0] - 1e-3) && x.iter().all(|x| (0. ..=100.001).contains(x)));
        // Two records at the same time and a long pause.
        let f = of(&[(0, 0., 0.), (16, 10., 0.), (16, 20., 0.), (500, 30., 0.)]);
        assert!((cursor(&f, 258.).0.x - 25.).abs() < 1e-3 && (0..500).all(|t| cursor(&f, t as f64).0.x.is_finite()));
    }
    pub fn build(h: &Head, f: &[Frame]) -> Vec<u8> {
        let mut b = vec![h.mode];
        let s = |b: &mut Vec<u8>, s: &str| {
            b.push(11);
            let mut n = s.len();
            while n > 127 {
                b.push((n & 127) as u8 | 128);
                n >>= 7;
            }
            b.push(n as u8);
            b.extend(s.as_bytes());
        };
        b.extend(h.version.to_le_bytes());
        s(&mut b, &h.md5);
        s(&mut b, &h.player);
        s(&mut b, "");
        for v in [h.hits[0], h.hits[1], h.hits[2], 0, 0, h.hits[3]] {
            b.extend((v as u16).to_le_bytes());
        }
        b.extend(h.score.to_le_bytes());
        b.extend((h.combo as u16).to_le_bytes());
        b.push(h.perfect as u8);
        b.extend(h.mods.to_le_bytes());
        s(&mut b, &h.life.iter().map(|(t, v)| format!("{t}|{v},")).collect::<String>());
        b.extend((h.date * 10_000_000 + 621_355_968_000_000_000).to_le_bytes());
        let mut t = 0;
        let mut text = "0|256|-500|0,-1|256|-500|0,".to_owned();
        t -= 1;
        for f in f {
            text += &format!("{}|{}|{}|{},", f.t - t, f.x, f.y, f.keys);
            t = f.t;
        }
        text += "-12345|0|0|777";
        let mut z = vec![];
        lzma_rs::lzma_compress_with_options(&mut text.as_bytes(), &mut z, &lzma_rs::compress::Options { unpacked_size: lzma_rs::compress::UnpackedSize::WriteToHeader(Some(text.len() as u64)) }).unwrap();
        b.extend((z.len() as i32).to_le_bytes());
        b.extend(z);
        b.extend([0; 8]);
        b
    }
    #[test]
    fn round_trip() {
        let h = Head { version: 20250101, md5: "abc".into(), player: "Игрок".into(), hits: [90, 8, 1, 1], combo: 55, mods: 72, life: vec![(100., 1.), (200., 0.5)], date: 1_790_000_000, score: 5, ..Default::default() };
        let f = [Frame { t: 10, x: 1., y: 2., keys: 0 }, Frame { t: 26, x: 5., y: 6., keys: 5 }, Frame { t: 26, x: 6., y: 6., keys: 0 }];
        let b = build(&h, &f);
        let g = head(&b).unwrap();
        assert_eq!((&*g.player, g.hits, g.mods, g.date, g.life.len(), g.grade()), ("Игрок", [90, 8, 1, 1], 72, 1_790_000_000, 2, "B"));
        assert_eq!(frames(&b, &g).unwrap(), f);
        assert_eq!(cursor(&f, 18.).0, egui::pos2(3., 4.));
        assert!(head(b"RIFFxxxxxxxxxxxxxxx").is_err());
        for n in 0..60 {
            assert!(head(&b[..n]).is_err());
        }
    }
    fn good() -> (Head, Vec<Frame>, Vec<u8>) {
        let h = Head { version: 20250101, md5: "0123456789abcdef0123456789ABCDEF".into(), player: "Игрок [1]".into(), hits: [9, 1, 0, 0], life: vec![(100., 1.), (200., 0.5)], date: 1_790_000_000, ..Default::default() };
        let f: Vec<Frame> = (0..50).map(|i| Frame { t: i * 16, x: i as f32 * 1.5, y: 9., keys: (i % 2) as u8 }).collect();
        let b = build(&h, &f);
        (h, f, b)
    }
    #[test]
    fn nothing_else_goes_through() {
        let (h, f, b) = good();
        assert_eq!(strict(&b).unwrap(), b);
        let no = |b: &[u8], why: &str| assert!(strict(b).is_err(), "{why}");
        // Another file, alone, before and after a replay.
        for x in [&b"MZ\x90\0\x03\0\0\0\x04\0"[..], b"PK\x03\x04", b"\x7fELF", b"<html>", b"", b"RIFF"] {
            no(x, "another file");
            if !x.is_empty() {
                no(&[x, &b[..]].concat(), "before");
                no(&[&b[..], x].concat(), "after");
            }
        }
        no(&b[..b.len() - 9], "cut");
        // Text in the fields.
        for h in [Head { md5: "../../evil.exe".into(), ..h.clone() }, Head { player: "a\nb".into(), ..h.clone() }, Head { player: "x".repeat(5000), ..h.clone() }, Head { mode: 3, ..h.clone() }] {
            no(&build(&h, &f), "fields");
        }
        // Text in the cursor data, packed as it should be.
        let pack = |t: &str| {
            let mut z = vec![];
            lzma_rs::lzma_compress_with_options(&mut t.as_bytes(), &mut z, &lzma_rs::compress::Options { unpacked_size: lzma_rs::compress::UnpackedSize::WriteToHeader(Some(t.len() as u64)) }).unwrap();
            let at = head(&b).unwrap().data.0;
            [&b[..at - 4], &(z.len() as i32).to_le_bytes(), &z, &[0; 8]].concat()
        };
        let text = "0|256|-500|0,16|1|2|0,16|3|4|1,-12345|0|0|7";
        assert!(strict(&pack(text)).is_ok() && strict(&pack(&format!("{text},"))).is_ok());
        for x in ["powershell -c evil", "16|1|2", "16|1|2|0|5", "16|nan|2|0", "16|inf|2|0", "1e300|1|2|0", "16|1e30|2|0", "", "16|1|2|0x5"] {
            no(&pack(&format!("{text},{x},16|1|1|0")), x);
        }
        // More bytes in the packed part than it unpacks.
        let d = head(&b).unwrap().data;
        let more = [&b[..d.0 - 4], &(d.1 as i32 + 100).to_le_bytes(), &b[d.0..d.0 + d.1], &[7; 100], &[0; 8]].concat();
        no(&more, "after the packed part");
        // A promise of a terabyte.
        let mut big = b.clone();
        big[d.0 + 5..d.0 + 13].copy_from_slice(&(1u64 << 40).to_le_bytes());
        no(&big, "too long");
        // lazer writes a part that the HUD does not need: it is cut off.
        let l = build(&Head { version: 30000016, ..h }, &f);
        assert_eq!(strict(&[&l[..], b"anything"].concat()).unwrap(), l);
    }
    /// Damaged files never break the program, and what passes is still a replay.
    #[test]
    fn damaged() {
        let (_, _, b) = good();
        let mut r = fastrand::Rng::with_seed(5);
        for _ in 0..4000 {
            let mut x = b.clone();
            for _ in 0..r.usize(1..6) {
                let i = r.usize(..x.len());
                x[i] = r.u8(..);
            }
            if r.bool() {
                x.truncate(r.usize(..x.len()));
            }
            if let Ok(h) = head(&x) {
                let _ = frames(&x, &h);
            }
            if let Ok(y) = strict(&x) {
                assert!(y.len() <= x.len() && frames(&y, &head(&y).unwrap()).is_ok());
            }
        }
    }
    /// HUD_OSRS: a folder with real replays.
    #[test]
    fn real_files() {
        fn walk(d: &std::path::Path, f: &mut dyn FnMut(PathBuf)) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if e.path().is_dir() { walk(&e.path(), f) } else if e.path().extension().is_some_and(|x| x == "osr") { f(e.path()) }
            }
        }
        let Some(d) = std::env::var_os("HUD_OSRS") else { return };
        walk(d.as_ref(), &mut |p| println!("{}: {:?}", p.display(), strict(&std::fs::read(&p).unwrap()).map(|b| b.len()).map_err(|e| e.to_string())));
    }
    #[test]
    fn real_file() {
        let Some(b) = std::env::var_os("HUD_OSR").and_then(|f| std::fs::read(f).ok()) else { return };
        let h = head(&b).unwrap();
        assert_eq!((&*h.player, h.combo, h.mods, h.hits), ("Cookiezi", 2368, 24, [1756, 23, 4, 0]));
        let f = frames(&b, &h).unwrap();
        assert!(f.len() > 18_000 && f.windows(2).all(|w| w[0].t <= w[1].t));
    }
}
