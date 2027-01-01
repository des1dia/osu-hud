//! The replay box: a small server (server/worker.js) that keeps encrypted replays for two weeks, so the HUD of the sender can be off.
//! Everything comes from the password in the chat code: the name of the file on the server and its key. The server gets only the name.
use crate::{api::Http, config, osr, share};
use anyhow::{Context, Result, bail, ensure};
use parking_lot::Mutex;
use ring::{aead, hmac};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const MARK: &[u8; 5] = b"OHUD\x01";

/// The address of the server. None: this build has no server, and replays go straight from HUD to HUD.
fn base() -> Option<String> {
    #[cfg(feature = "demo")]
    if let Ok(u) = std::env::var("HUD_CLOUD") {
        return Some(u);
    }
    let u = include_str!("cloud.txt").trim().trim_end_matches('/');
    (u.starts_with("https://") && !u[8..].contains(['/', '?', '#', '@'])).then(|| u.to_owned())
}
pub fn on() -> bool {
    base().is_some()
}
fn make(key: &[u8], what: &str) -> [u8; 32] {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), what.as_bytes()).as_ref().try_into().unwrap()
}
pub fn name(pass: &[u8; 16]) -> String {
    share::hex(&make(pass, "osu-hud/box/name")[..16])
}
fn key(pass: &[u8; 16]) -> aead::LessSafeKey {
    aead::LessSafeKey::new(aead::UnboundKey::new(&aead::CHACHA20_POLY1305, &make(pass, "osu-hud/box/key")).unwrap())
}
/// Every replay has its own password, so the key is used once, and the nonce can be zero.
fn zero() -> aead::Nonce {
    aead::Nonce::assume_unique_for_key([0; 12])
}
fn seal(pass: &[u8; 16], replay: &[u8]) -> Vec<u8> {
    let mut b = replay.to_vec();
    key(pass).seal_in_place_append_tag(zero(), aead::Aad::from(MARK), &mut b).unwrap();
    [MARK, &b[..]].concat()
}
fn open(pass: &[u8; 16], b: &[u8]) -> Result<Vec<u8>> {
    let mut b = b.strip_prefix(MARK).context("unknown data on the server")?.to_vec();
    let n = key(pass).open_in_place(zero(), aead::Aad::from(MARK), &mut b).ok().context("the data on the server is damaged")?.len();
    b.truncate(n);
    Ok(b)
}
/// What lets only this HUD take the replay back.
fn right(own: &[u8; 32], pass: &[u8; 16]) -> String {
    share::hex(&make(own, &format!("osu-hud/box/remove/{}", share::hex(pass))))
}

pub fn put(own: &[u8; 32], pass: &[u8; 16], replay: &[u8]) -> Result<()> {
    let u = base().context("no server")?;
    let (s, _) = Http::slow(45).ask("PUT", &format!("{u}/r/{}", name(pass)), &[("x-key", &right(own, pass))], Some(&seal(pass, replay)), 4096)?;
    ensure!(s == 201, "the server returned {s}");
    Ok(())
}
/// None: the server has nothing under this name. Only a real replay comes out of here.
pub fn get(pass: &[u8; 16]) -> Result<Option<Vec<u8>>> {
    let u = base().context("no server")?;
    let (s, b) = Http::slow(40).ask("GET", &format!("{u}/r/{}", name(pass)), &[], None, share::LIMIT as u64 + 64)?;
    match s {
        200 => Ok(Some(osr::strict(&open(pass, &b)?).context("This is not a replay, so it was not saved")?)),
        404 => Ok(None),
        s => bail!("the server returned {s}"),
    }
}
fn remove(own: &[u8; 32], pass: &[u8; 16]) -> Result<()> {
    let u = base().context("no server")?;
    let (s, _) = Http::slow(15).ask("DELETE", &format!("{u}/r/{}", name(pass)), &[("x-key", &right(own, pass))], None, 4096)?;
    ensure!(s == 200, "the server returned {s}");
    Ok(())
}

/// Replays of this HUD on the server: the password and the time.
const LIST: &str = "box.json";
/// Replays to take off the server. It may be out of reach right now.
const OFF: &str = "box-off.json";
static FILES: Mutex<()> = Mutex::new(());
fn list() -> HashMap<String, i64> {
    let now = crate::social::unix();
    let mut l: HashMap<String, i64> = config::load(LIST);
    l.retain(|_, t| now - *t < share::DAYS as i64 * 86400);
    l
}
pub fn note(pass: &str) {
    let _one = FILES.lock();
    let mut l = list();
    l.insert(pass.to_owned(), crate::social::unix());
    config::save(LIST, &l);
    *SEEN.lock() = None;
}
static SEEN: Mutex<Option<(Instant, HashMap<String, i64>)>> = Mutex::new(None);
/// The chat asks on every frame, and another process can change the list.
pub fn kept(pass: &str) -> bool {
    let mut s = SEEN.lock();
    if s.as_ref().is_none_or(|s| s.0.elapsed() > Duration::from_secs(2)) {
        *s = Some((Instant::now(), list()));
    }
    s.as_ref().is_some_and(|s| s.1.contains_key(pass))
}
/// Takes replays off the server. Those that fail are tried again at the next start, and after two weeks the server drops them itself.
pub fn take_back(new: Vec<String>, own: [u8; 32]) {
    if !on() {
        return;
    }
    {
        let _one = FILES.lock();
        let (mut off, mut l): (Vec<String>, _) = (config::load(OFF), list());
        for p in new {
            l.remove(&p);
            if !off.contains(&p) {
                off.push(p);
            }
        }
        config::save(OFF, &off);
        config::save(LIST, &l);
        *SEEN.lock() = None;
    }
    std::thread::spawn(move || {
        for p in config::load::<Vec<String>>(OFF) {
            let done = share::unhex(&p).is_none_or(|b| remove(&own, &b).map_err(|e| config::log(&format!("Replay box: {e:#}"))).is_ok());
            if done {
                let _one = FILES.lock();
                let mut off: Vec<String> = config::load(OFF);
                off.retain(|x| *x != p);
                config::save(OFF, &off);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sealed() {
        let (p, own) = ([7; 16], [9; 32]);
        let b = seal(&p, b"replay");
        assert!(b.starts_with(MARK) && b.len() == 5 + 6 + 16 && !b.windows(6).any(|w| w == b"replay"));
        assert_eq!(open(&p, &b).unwrap(), b"replay");
        assert!(open(&[8; 16], &b).is_err(), "another code");
        for i in 0..b.len() {
            let mut x = b.clone();
            x[i] ^= 1;
            assert!(open(&p, &x).is_err(), "byte {i}");
        }
        assert!(open(&p, b"").is_err() && open(&p, MARK).is_err());
        // The name must not give the password away, and every purpose has its own number.
        let n = name(&p);
        assert!(n.len() == 32 && n != share::hex(&p) && !right(&own, &p).contains(&n) && right(&own, &p) != right(&own, &[8; 16]));
    }
    #[test]
    fn address() {
        let t = include_str!("cloud.txt").trim();
        assert!(t.is_empty() || (t.starts_with("https://") && t.ends_with(".dev")), "{t}");
    }
}
