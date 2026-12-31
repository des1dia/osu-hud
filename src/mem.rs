//! Reads osu!stable memory. Read only: the HUD never changes anything in it.
//! Signatures and offsets were checked against rosu-memory-lib (MIT) and tosu.
use anyhow::{Result, bail};

pub trait Memory {
    fn read(&self, addr: u32, buf: &mut [u8]) -> bool;
    fn regions(&self, code: bool) -> Vec<(u32, usize)>;
}

type Sig = Vec<Option<u8>>;
pub fn sig(s: &str) -> Sig {
    s.split(' ').map(|b| u8::from_str_radix(b, 16).ok()).collect()
}
const SIGS: [(&str, &str); 7] = [
    ("base", "F8 01 74 04 83 65"),
    ("status", "48 83 F8 04 73 1E"),
    ("time", "5E 5F 5D C3 A1 ?? ?? ?? ?? 89 ?? 04"),
    ("rulesets", "7D 15 A1 ?? ?? ?? ?? 85 C0"),
    ("mods", "C8 FF ?? ?? ?? ?? ?? 81 0D ?? ?? ?? ?? ?? 08 00 00"),
    ("profile", "FF 15 ?? ?? ?? ?? A1 ?? ?? ?? ?? 8B 48 54 33 D2"),
    ("replay", "55 8B EC 80 3D ?? ?? ?? ?? 00 75 26 80 3D"),
];
const BASE: usize = 0;
const STATUS: usize = 1;
const TIME: usize = 2;
const RULESETS: usize = 3;
const MODS: usize = 4;
const PROFILE: usize = 5;
const REPLAY: usize = 6;

fn find(buf: &[u8], s: &Sig) -> Option<usize> {
    let first = s[0].expect("signature starts with a byte");
    let end = buf.len().checked_sub(s.len())?;
    let mut i = 0;
    while i <= end {
        i += buf[i..=end].iter().position(|b| *b == first)?;
        if s.iter().zip(&buf[i..]).all(|(p, b)| p.is_none_or(|p| p == *b)) {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Map {
    pub md5: String,
    pub id: i32,
    pub set: i32,
    pub title: String,
    pub version: String,
    pub folder: String,
    pub file: String,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Play {
    pub player: String,
    pub mods: u32,
    pub mode: i32,
    pub score: i32,
    pub hits: [u32; 4],
    pub max_combo: u32,
    pub failed: bool,
}
impl Play {
    pub fn total(&self) -> u32 {
        self.hits.iter().sum()
    }
    pub fn acc(&self) -> f32 {
        let h = self.hits;
        if self.total() == 0 { 100. } else { 100. * (300 * h[0] + 100 * h[1] + 50 * h[2]) as f32 / (300 * self.total()) as f32 }
    }
}
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub name: String,
    pub pp: i32,
    pub rank: i32,
}

pub struct Game<M> {
    pub m: M,
    at: [Option<u32>; 7],
    tries: u32,
    map: Map,
}
impl<M: Memory> Game<M> {
    pub fn new(m: M) -> Self {
        Self { m, at: [None; 7], tries: 0, map: Map::default() }
    }
    /// The game creates part of its code as it runs, so the search is repeated.
    pub fn scan(&mut self) -> Vec<&'static str> {
        let mut need: Vec<(usize, Sig)> = (0..7).filter(|i| self.at[*i].is_none()).map(|i| (i, sig(SIGS[i].1))).collect();
        self.tries += 1;
        let code = !self.tries.is_multiple_of(4); // sometimes look at normal memory too
        let mut buf = vec![];
        for (addr, len) in self.m.regions(code) {
            if need.is_empty() {
                break;
            }
            // Large regions are read in pieces that overlap by the length of a signature.
            let mut off = 0;
            while off < len {
                let n = (len - off).min(4 << 20);
                buf.resize(n, 0);
                if self.m.read(addr.wrapping_add(off as u32), &mut buf) {
                    need.retain(|(i, s)| match find(&buf, s) {
                        Some(p) => {
                            self.at[*i] = Some(addr + (off + p) as u32);
                            false
                        }
                        None => true,
                    });
                }
                if off + n >= len {
                    break;
                }
                off += n - 64;
            }
        }
        need.iter().map(|(i, _)| SIGS[*i].0).collect()
    }
    pub fn ready(&self) -> bool {
        [BASE, STATUS].iter().all(|i| self.at[*i].is_some())
    }

    fn b<const N: usize>(&self, a: u32) -> Result<[u8; N]> {
        let mut b = [0; N];
        if a < 0x1000 || !self.m.read(a, &mut b) {
            bail!("no memory at {a:#x}");
        }
        Ok(b)
    }
    fn i32(&self, a: u32) -> Result<i32> {
        Ok(i32::from_le_bytes(self.b(a)?))
    }
    fn u16(&self, a: u32) -> Result<u32> {
        Ok(u16::from_le_bytes(self.b(a)?) as u32)
    }
    fn f64(&self, a: u32) -> Result<f64> {
        Ok(f64::from_le_bytes(self.b(a)?))
    }
    fn ptr(&self, a: u32) -> Result<u32> {
        match self.i32(a)? as u32 {
            0 => bail!("null pointer"),
            p => Ok(p),
        }
    }
    fn at(&self, i: usize) -> Result<u32> {
        self.at[i].ok_or_else(|| anyhow::anyhow!("signature not found: {}", SIGS[i].0))
    }
    /// A .NET string: length and UTF-16. `a` holds the link to it.
    fn str(&self, a: u32) -> Result<String> {
        let p = self.i32(a)? as u32;
        if p == 0 {
            return Ok(String::new());
        }
        let n = self.i32(p + 4)?;
        if !(0..=4096).contains(&n) {
            bail!("bad string");
        }
        let mut b = vec![0; n as usize * 2];
        if n > 0 && !self.m.read(p + 8, &mut b) {
            bail!("bad string");
        }
        Ok(String::from_utf16_lossy(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
    }

    pub fn status(&self) -> Result<i32> {
        self.i32(self.ptr(self.at(STATUS)? - 4)?)
    }
    pub fn time(&self) -> Result<i32> {
        self.i32(self.ptr(self.at(TIME)? + 5)?)
    }
    pub fn menu_mods(&self) -> Result<u32> {
        Ok(self.i32(self.ptr(self.at(MODS)? + 9)?)? as u32)
    }
    pub fn watching_replay(&self) -> bool {
        self.at(REPLAY).and_then(|a| self.b::<1>(self.ptr(a + 0x46)?)).is_ok_and(|b| b[0] == 1)
    }
    /// Strings are read again only when the checksum changes.
    pub fn map(&mut self) -> Result<&Map> {
        let b = self.ptr(self.ptr(self.at(BASE)? - 0xc)?)?;
        let md5 = self.str(b + 0x6c)?;
        if md5 != self.map.md5 {
            let file = self.str(b + 0x90)?;
            if !file.ends_with(".osu") {
                bail!("the map is not loaded yet");
            }
            self.map = Map { md5, id: self.i32(b + 0xc8)?, set: self.i32(b + 0xcc)?, title: self.str(b + 0x24)?, version: self.str(b + 0xac)?, folder: self.str(b + 0x78)?, file };
        }
        Ok(&self.map)
    }
    pub fn profile(&self) -> Result<Profile> {
        let p = self.ptr(self.ptr(self.at(PROFILE)? + 7)?)?;
        Ok(Profile { name: self.str(p + 0x30)?, rank: self.i32(p + 0x84)?, pp: self.i32(p + 0x88)? })
    }
    fn ruleset(&self) -> Result<u32> {
        self.ptr(self.ptr(self.at(RULESETS)? - 0xb)? + 4)
    }
    fn score(&self, s: u32) -> Result<Play> {
        let m = self.ptr(s + 0x1c)?;
        Ok(Play {
            player: self.str(s + 0x28)?,
            mods: (self.i32(m + 0xc)? ^ self.i32(m + 8)?) as u32,
            mode: self.i32(s + 0x64)?,
            score: self.i32(s + 0x78)?,
            hits: [self.u16(s + 0x8a)?, self.u16(s + 0x88)?, self.u16(s + 0x8c)?, self.u16(s + 0x92)?],
            max_combo: self.u16(s + 0x68)?,
            failed: false,
        })
    }
    pub fn play(&self) -> Result<Play> {
        let g = self.ptr(self.ruleset()? + 0x64)?;
        let mut p = self.score(self.ptr(g + 0x38)?)?;
        p.failed = self.f64(self.ptr(g + 0x40)? + 0x1c)? <= 0.;
        Ok(p)
    }
    pub fn result(&self) -> Result<Play> {
        self.score(self.ptr(self.ruleset()? + 0x38)?)
    }
    pub fn hit_errors(&self, out: &mut Vec<i32>) -> Result<()> {
        let s = self.ptr(self.ptr(self.ruleset()? + 0x64)? + 0x38)?;
        let l = self.ptr(s + 0x38)?;
        let (items, n) = (self.ptr(l + 4)?, self.i32(l + 0xc)?.clamp(0, 50_000) as usize);
        if n < out.len() {
            out.clear();
        }
        let mut b = vec![0; (n - out.len()) * 4];
        if !b.is_empty() && self.m.read(items + 8 + 4 * out.len() as u32, &mut b) {
            out.extend(b.chunks(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).take_while(|e| e.abs() < 10_000));
        }
        Ok(())
    }
}
pub fn unstable_rate(e: &[i32]) -> f32 {
    if e.is_empty() {
        return 0.;
    }
    let n = e.len() as f64;
    let m = e.iter().map(|x| *x as f64).sum::<f64>() / n;
    ((e.iter().map(|x| (*x as f64 - m).powi(2)).sum::<f64>() / n).sqrt() * 10.) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    #[derive(Default)]
    struct Fake(RefCell<Vec<u8>>);
    const START: u32 = 0x10000;
    impl Memory for Fake {
        fn read(&self, a: u32, b: &mut [u8]) -> bool {
            let m = self.0.borrow();
            let Some(s) = (a as usize).checked_sub(START as usize).and_then(|o| m.get(o..o + b.len())) else { return false };
            b.copy_from_slice(s);
            true
        }
        fn regions(&self, _: bool) -> Vec<(u32, usize)> {
            vec![(START, self.0.borrow().len())]
        }
    }
    impl Fake {
        fn alloc(&self, n: usize) -> u32 {
            let mut m = self.0.borrow_mut();
            let a = START + m.len() as u32;
            m.resize(a as usize - START as usize + n, 0);
            a
        }
        fn w(&self, a: u32, b: &[u8]) {
            let o = (a - START) as usize;
            self.0.borrow_mut()[o..o + b.len()].copy_from_slice(b);
        }
        fn p(&self, a: u32, v: u32) {
            self.w(a, &v.to_le_bytes());
        }
        fn s(&self, at: u32, t: &str) {
            let u: Vec<u16> = t.encode_utf16().collect();
            let a = self.alloc(8 + u.len() * 2);
            self.p(a + 4, u.len() as u32);
            self.w(a + 8, &u.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<_>>());
            self.p(at, a);
        }
        fn code(&self, name: &str) -> u32 {
            let s = sig(SIGS.iter().find(|x| x.0 == name).unwrap().1);
            let a = self.alloc(0x100) + 0x40;
            self.w(a, &s.iter().map(|b| b.unwrap_or(0x11)).collect::<Vec<_>>());
            a
        }
    }
    #[test]
    fn layout() {
        let f = Fake::default();
        f.alloc(0x40);
        let (base, status, time, rul, mods, prof) = (f.code("base"), f.code("status"), f.code("time"), f.code("rulesets"), f.code("mods"), f.code("profile"));
        let cell = |at: u32, v: u32| {
            let c = f.alloc(4);
            f.p(c, v);
            f.p(at, c);
        };
        cell(status - 4, 5);
        cell(time + 5, 1234);
        cell(mods + 9, 72);
        let bm = f.alloc(0x140);
        cell(base - 0xc, bm);
        for (o, t) in [(0x6c, "abc"), (0x90, "Песня.osu"), (0x24, "Название"), (0xac, "Hard"), (0x78, "1 A - B")] {
            f.s(bm + o, t);
        }
        f.p(bm + 0xc8, 77);
        f.p(bm + 0xcc, 1);
        let u = f.alloc(0x100);
        cell(prof + 7, u);
        f.s(u + 0x30, "Tester");
        f.p(u + 0x88, 4321);
        let mut g = Game::new(f);
        assert_eq!(g.scan(), ["replay"]);
        assert!(g.ready());
        assert_eq!((g.status().unwrap(), g.time().unwrap(), g.menu_mods().unwrap()), (5, 1234, 72));
        let m = g.map().unwrap();
        assert_eq!((m.id, m.set, &*m.title, &*m.folder), (77, 1, "Название", "1 A - B"));
        let p = g.profile().unwrap();
        assert_eq!((&*p.name, p.pp), ("Tester", 4321));
        assert!(g.play().is_err(), "no score outside a play");
        let f = &g.m;
        let (r, gp, s, hp, m, l, items) = (f.alloc(0x100), f.alloc(0x80), f.alloc(0xb0), f.alloc(0x30), f.alloc(0x10), f.alloc(0x10), f.alloc(0x20));
        let rs = f.alloc(8);
        f.p(rs + 4, r);
        f.p(rul - 0xb, rs);
        f.p(r + 0x64, gp);
        f.p(gp + 0x38, s);
        f.p(gp + 0x40, hp);
        f.w(hp + 0x1c, &120f64.to_le_bytes());
        f.p(s + 0x1c, m);
        f.p(m + 8, 0x55);
        f.p(m + 0xc, 0x55 ^ 24);
        f.s(s + 0x28, "Tester");
        for (o, v) in [(0x8a, 90u16), (0x88, 8), (0x8c, 1), (0x92, 1), (0x68, 55)] {
            f.w(s + o, &v.to_le_bytes());
        }
        f.p(s + 0x38, l);
        f.p(l + 4, items);
        f.p(l + 0xc, 4);
        for (i, e) in [10i32, -10, 10, -10].iter().enumerate() {
            f.w(items + 8 + 4 * i as u32, &e.to_le_bytes());
        }
        let p = g.play().unwrap();
        assert_eq!((p.mods, p.hits, p.max_combo, p.failed), (24, [90, 8, 1, 1], 55, false));
        assert!((p.acc() - 92.833).abs() < 0.01);
        let mut e = vec![10];
        g.hit_errors(&mut e).unwrap();
        assert_eq!(e, [10, -10, 10, -10]);
        assert_eq!(unstable_rate(&e), 100.);

        // The same play in a match: the results screen of a match has its own number and no result in memory.
        use crate::{feed, game::Watcher, session::{End, Session}};
        let st = g.ptr(status - 4).unwrap();
        for (screen, health, map, end) in [(14, 120f64, "abc", End::Pass), (17, 120., "abc", End::Pass), (18, 120., "abc", End::Pass), (14, 0., "abc", End::Fail), (12, 120., "abc", End::Quit), (18, 120., "next", End::Pass)] {
            let (mut w, mut s) = (Watcher::new("/none".into()), Session::new(0.));
            g.m.p(st, 2);
            g.m.s(bm + 0x6c, "abc");
            g.m.w(hp + 0x1c, &health.to_le_bytes());
            assert!(!s.feed(&w.snapshot(&mut g).unwrap(), 1.));
            g.m.p(st, screen);
            // The host may have picked the next map already.
            g.m.s(bm + 0x6c, map);
            let d = w.snapshot(&mut g).unwrap();
            assert_eq!(d.state.as_ref().unwrap().number, if screen == 12 || map != "abc" { screen as i32 } else { feed::RESULT });
            assert!(s.feed(&d, 60.), "{screen}");
            assert_eq!((s.plays[0].end, s.plays[0].hits, s.passes().count()), (end, 100, (end == End::Pass) as usize), "{screen} {map}");
        }
    }
    impl Memory for std::rc::Rc<Fake> {
        fn read(&self, a: u32, b: &mut [u8]) -> bool {
            (**self).read(a, b)
        }
        fn regions(&self, c: bool) -> Vec<(u32, usize)> {
            (**self).regions(c)
        }
    }
    struct Menu {
        f: std::rc::Rc<Fake>,
        status: u32,
        bm: u32,
        text: String,
        keys: usize,
        play_after: usize,
    }
    impl crate::jump::Hands for Menu {
        fn focus(&mut self) -> bool {
            true
        }
        fn tap(&mut self, vk: u8) {
            self.keys += 1;
            if vk == crate::jump::BACK { _ = self.text.pop() } else { self.text.push(vk as char) }
            if self.text == "900" {
                self.f.s(self.bm + 0x6c, "другая");
                self.f.p(self.bm + 0xc8, 900);
            }
            if self.keys == self.play_after {
                self.f.p(self.status, 2);
            }
        }
        fn wait(&mut self, _: u64) {}
        fn digit(&self, c: u8) -> u8 {
            c
        }
    }
    #[test]
    fn quick_switch() {
        use crate::jump::{Jump, go};
        let start = |play_after: usize, state: u32| {
            let f = std::rc::Rc::new(Fake::default());
            f.alloc(0x40);
            let (base, status) = (f.code("base"), f.code("status"));
            let st = f.alloc(4);
            f.p(st, state);
            f.p(status - 4, st);
            let (c, bm) = (f.alloc(4), f.alloc(0x140));
            f.p(c, bm);
            f.p(base - 0xc, c);
            for (o, t) in [(0x6c, "abc"), (0x90, "a.osu"), (0x24, "T"), (0xac, "V"), (0x78, "F")] {
                f.s(bm + o, t);
            }
            f.p(bm + 0xc8, 77);
            let mut g = Game::new(f.clone());
            g.scan();
            (g, Menu { f, status: st, bm, text: "старый запрос".into(), keys: 0, play_after })
        };
        let (mut g, mut m) = start(0, 5);
        assert_eq!(go(&mut g, &mut m, 900), Jump::Done);
        assert_eq!(m.text, "", "the search is cleared");
        let n = m.keys;
        assert_eq!(go(&mut g, &mut m, 900), Jump::Done);
        assert_eq!(m.keys, n, "already selected: no keys pressed");
        assert_eq!(go(&mut g, &mut m, 555), Jump::NotFound);
        assert_eq!(m.text, "");
        let (mut g, mut m) = start(0, 2);
        assert_eq!((go(&mut g, &mut m, 900), m.keys), (Jump::Elsewhere, 0));
        let (mut g, mut m) = start(33, 5);
        assert_eq!((go(&mut g, &mut m, 900), m.keys), (Jump::Elsewhere, 33));
    }
}
