//! A small zip: writing without compression (.osz) and reading an archive with a new version.
use anyhow::{Context, Result, bail, ensure};

fn crc(b: &[u8]) -> u32 {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 })));
    !b.iter().fold(!0u32, |c, x| t[(c as u8 ^ x) as usize] ^ (c >> 8))
}
pub fn write(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut dir) = (vec![], vec![]);
    for (name, b) in files {
        let at = out.len() as u32;
        let mut h = vec![];
        for v in [20u16, 0x800, 0, 0, 0x5a21] {
            h.extend(v.to_le_bytes());
        }
        h.extend(crc(b).to_le_bytes());
        h.extend((b.len() as u32).to_le_bytes());
        h.extend((b.len() as u32).to_le_bytes());
        h.extend((name.len() as u16).to_le_bytes());
        h.extend([0; 2]);
        out.extend(b"PK\x03\x04");
        out.extend(&h);
        out.extend(name.as_bytes());
        out.extend(b);
        dir.extend(b"PK\x01\x02\x14\x00");
        dir.extend(&h);
        dir.extend([0; 10]);
        dir.extend(at.to_le_bytes());
        dir.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend(&dir);
    out.extend(b"PK\x05\x06\0\0\0\0");
    for v in [files.len() as u16; 2] {
        out.extend(v.to_le_bytes());
    }
    out.extend((dir.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0; 2]);
    out
}
pub fn is_osz(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osz"))
}
/// Names of the files inside, without reading the whole archive.
pub fn names(p: &std::path::Path) -> Result<Vec<String>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p)?;
    let len = f.metadata()?.len();
    let mut part = |from: u64, n: u64| -> Result<Vec<u8>> {
        let mut b = vec![];
        f.seek(SeekFrom::Start(from))?;
        f.by_ref().take(n).read_to_end(&mut b)?;
        Ok(b)
    };
    let tail = part(len.saturating_sub(66_000), 66_000)?;
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06").context("not a zip archive")?;
    let u = |b: &[u8], o: usize, n: usize| b.get(o..o + n).map(|x| x.iter().rev().fold(0usize, |a, b| a << 8 | *b as usize)).context("damaged archive");
    let (size, at) = (u(&tail, end + 12, 4)?, u(&tail, end + 16, 4)?);
    ensure!(size < 16 << 20 && (at + size) as u64 <= len, "damaged archive");
    let d = part(at as u64, size as u64)?;
    let (mut out, mut o) = (vec![], 0);
    while d.get(o..o + 4) == Some(b"PK\x01\x02") {
        let (n, x, c) = (u(&d, o + 28, 2)?, u(&d, o + 30, 2)?, u(&d, o + 32, 2)?);
        out.push(String::from_utf8_lossy(d.get(o + 46..o + 46 + n).context("damaged archive")?).replace('\\', "/"));
        o += 46 + n + x + c;
    }
    Ok(out)
}
pub fn read(b: &[u8], want: impl Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>> {
    let u16_ = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize).context("damaged archive");
    let u32_ = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize).context("damaged archive");
    let from = b.len().saturating_sub(66_000);
    let end = b[from..].windows(4).rposition(|w| w == b"PK\x05\x06").context("not a zip archive")? + from;
    let (n, mut o) = (u16_(end + 10)?, u32_(end + 16)?);
    let (mut out, mut total) = (vec![], 0);
    for _ in 0..n {
        ensure!(b.get(o..o + 4) == Some(b"PK\x01\x02"), "damaged archive");
        let (how, sum, packed, size) = (u16_(o + 10)?, u32_(o + 16)?, u32_(o + 20)?, u32_(o + 24)?);
        let (nl, xl, cl, at) = (u16_(o + 28)?, u16_(o + 30)?, u16_(o + 32)?, u32_(o + 42)?);
        let name = String::from_utf8_lossy(b.get(o + 46..o + 46 + nl).context("damaged archive")?).replace('\\', "/");
        o += 46 + nl + xl + cl;
        if name.ends_with('/') || !want(&name) {
            continue;
        }
        total += size;
        ensure!(total <= 300 << 20, "the archive is too big");
        let d = at + 30 + u16_(at + 26)? + u16_(at + 28)?;
        let raw = b.get(d..d + packed).context("damaged archive")?;
        let v = match how {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, size).map_err(|e| anyhow::anyhow!("damaged archive: {e}"))?,
            _ => bail!("unknown compression"),
        };
        ensure!(v.len() == size && crc(&v) as usize == sum, "{name} is damaged");
        out.push((name, v));
    }
    Ok(out)
}

#[cfg(test)]
#[test]
fn there_and_back() {
    let l = vec![("a.txt".to_owned(), b"hello".to_vec()), ("папка/б.bin".to_owned(), vec![7; 70_000])];
    let z = write(&l);
    assert_eq!(read(&z, |_| true).unwrap(), l);
    assert_eq!(read(&z, |n| n == "a.txt").unwrap().len(), 1);
    assert!(read(&z[..z.len() / 2], |_| true).is_err());
    let mut bad = z.clone();
    bad[36] ^= 1;
    assert!(read(&bad, |_| true).is_err());
    let d = std::env::temp_dir().join(format!("hud-zip-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("x.zip"), &z).unwrap();
    assert_eq!(names(&d.join("x.zip")).unwrap(), ["a.txt", "папка/б.bin"]);
    std::fs::write(d.join("half.zip"), &z[..z.len() / 2]).unwrap();
    assert!(names(&d.join("half.zip")).is_err());
    if let Ok(o) = std::process::Command::new("unzip").arg("-t").arg(d.join("x.zip")).output() {
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        std::fs::write(d.join("t.txt"), "abc ".repeat(5000)).unwrap();
        let _ = std::process::Command::new("zip").current_dir(&d).args(["-q", "y.zip", "t.txt"]).status();
        let y = std::fs::read(d.join("y.zip")).unwrap();
        assert_eq!(read(&y, |_| true).unwrap()[0].1.len(), 20_000);
    }
    std::fs::remove_dir_all(d).unwrap();
}
