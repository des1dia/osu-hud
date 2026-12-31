//! Replay files, .osr.
use crate::osudb::Reader;
use anyhow::{Context, Result, bail};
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
pub fn frames(b: &[u8], h: &Head) -> Result<Vec<Frame>> {
    let d = b.get(h.data.0..h.data.0 + h.data.1).filter(|d| !d.is_empty()).context("the file has no cursor data")?;
    let mut raw = vec![];
    lzma_rs::lzma_decompress(&mut &*d, &mut raw).map_err(|e| anyhow::anyhow!("cursor data is damaged: {e}"))?;
    let text = String::from_utf8_lossy(&raw);
    let (mut t, mut out) = (0i64, Vec::<Frame>::new());
    for p in text.split(',') {
        let mut i = p.split('|');
        let (Some(w), Some(x), Some(y), Some(k)) = (i.next(), i.next(), i.next(), i.next()) else { continue };
        let (Ok(w), Ok(x), Ok(y), Ok(k)) = (w.parse::<f64>(), x.parse::<f32>(), y.parse::<f32>(), k.parse::<i64>()) else { continue };
        if w == -12345. {
            continue; // random seed, not a frame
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
pub fn cursor(f: &[Frame], t: f64) -> (egui::Pos2, u8) {
    let i = f.partition_point(|f| f.t as f64 <= t);
    let Some(a) = i.checked_sub(1).map(|i| f[i]) else { return (egui::pos2(f[0].x, f[0].y), 0) };
    let p = egui::pos2(a.x, a.y);
    match f.get(i) {
        Some(b) if b.t > a.t => (p + (egui::pos2(b.x, b.y) - p) * ((t - a.t as f64) / (b.t - a.t) as f64).clamp(0., 1.) as f32, a.keys),
        _ => (p, a.keys),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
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
        s(&mut b, "x");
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
    #[test]
    fn real_file() {
        let Some(b) = std::env::var_os("HUD_OSR").and_then(|f| std::fs::read(f).ok()) else { return };
        let h = head(&b).unwrap();
        assert_eq!((&*h.player, h.combo, h.mods, h.hits), ("Cookiezi", 2368, 24, [1756, 23, 4, 0]));
        let f = frames(&b, &h).unwrap();
        assert!(f.len() > 18_000 && f.windows(2).all(|w| w[0].t <= w[1].t));
    }
}
