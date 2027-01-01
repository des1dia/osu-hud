//! A replay goes from one player to another. The code travels in a chat message and works in two ways.
//! First: the replay box (cloud.rs), a server that keeps an encrypted copy for two weeks.
//! Second, if the box does not answer: straight from HUD to HUD, while the sender's HUD runs.
//! Here both sides have no direct (IP) transport at all: they only talk to a relay, so nobody sees the address of the other.
//! The relay passes encrypted data and cannot read it.
use crate::{cloud, config, osr, win};
use anyhow::{Context, Result, anyhow, ensure};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey, endpoint::{ConnectionError, Incoming, presets}};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// The HUD looks for this in chat messages. The code comes right after it.
pub const TAG: &str = "#osu-hud/";
const ALPN: &[u8] = b"osu-hud/replay/1";
/// A replay of an hour is smaller than this.
pub const LIMIT: usize = 2 << 20;
pub const DAYS: u64 = 14;
/// Why the sender closes the connection: the code is unknown or too old.
const GONE: u32 = 2;

const ABC: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
fn encode(b: &[u8]) -> String {
    let (mut s, mut acc, mut n) = (String::new(), 0u32, 0);
    for x in b {
        acc = acc << 8 | *x as u32;
        n += 8;
        while n >= 5 {
            n -= 5;
            s.push(ABC[(acc >> n & 31) as usize] as char);
        }
    }
    if n > 0 {
        s.push(ABC[(acc << (5 - n) & 31) as usize] as char);
    }
    s
}
fn decode(s: &str) -> Option<Vec<u8>> {
    let (mut o, mut acc, mut n) = (vec![], 0u32, 0);
    for c in s.bytes() {
        acc = acc << 5 | ABC.iter().position(|x| *x == c.to_ascii_lowercase())? as u32;
        n += 5;
        if n >= 8 {
            n -= 8;
            o.push((acc >> n) as u8);
        }
    }
    Some(o)
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub fn unhex(s: &str) -> Option<[u8; 16]> {
    let b: Option<Vec<u8>> = (0..16).map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
    b.filter(|_| s.len() == 32)?.try_into().ok()
}

/// Whom to call, through which relay, and the password of one replay.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Code {
    relay: u8,
    id: [u8; 32],
    pass: [u8; 16],
}
impl Code {
    const LEN: usize = 82;
    fn sum(b: &[u8]) -> [u8; 2] {
        b.iter().fold(7u16, |a, x| a.wrapping_mul(31).wrapping_add(*x as u16)).to_le_bytes()
    }
    pub fn text(&self) -> String {
        let mut b = vec![self.relay];
        b.extend(self.id);
        b.extend(self.pass);
        b.extend(Self::sum(&b));
        encode(&b)
    }
    fn read(s: &str) -> Option<Self> {
        let b = decode(s).filter(|b| b.len() == 51)?;
        (Self::sum(&b[..49]) == b[49..]).then(|| Self { relay: b[0], id: b[1..33].try_into().unwrap(), pass: b[33..49].try_into().unwrap() })
    }
    /// The code in a chat message and the text before it.
    pub fn find(t: &str) -> Option<(&str, Self)> {
        let (before, after) = t.split_once(TAG)?;
        Some((before.trim(), Self::read(after.get(..Self::LEN)?)?))
    }
    /// The same for every copy of the message, and nobody can call us with it.
    pub fn key(&self) -> String {
        hex(&self.pass)
    }
}
/// The chat message. No links: the chat rules treat them as advertising.
pub fn message(title: &str, acc: f32, miss: u32, code: &Code) -> String {
    let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ").replace('#', "").chars().take(150).collect();
    let miss = match miss {
        0 => "no misses".to_owned(),
        1 => "1 miss".to_owned(),
        n => format!("{n} misses"),
    };
    format!("Replay: {title}, {acc:.2}%, {miss} {TAG}{}", code.text())
}

fn dir() -> PathBuf {
    config::data_dir().join("shares")
}
/// Replays from friends. The list in the launcher shows them too.
pub fn received() -> PathBuf {
    config::data_dir().join("received")
}
/// Replays that can still be downloaded: the password, the player it was sent to, the file.
fn active() -> Vec<(String, i64, PathBuf)> {
    let mut out = vec![];
    for e in fs::read_dir(dir()).into_iter().flatten().flatten() {
        let p = e.path();
        let Some((pass, to)) = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".osr")?.split_once('-')).map(|(a, b)| (a.to_owned(), b.parse().unwrap_or(0))) else { continue };
        let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > DAYS * 86400);
        if old {
            let _ = fs::remove_file(p);
        } else {
            out.push((pass, to, p));
        }
    }
    out
}
pub fn count() -> usize {
    active().len()
}
pub fn stop_all() {
    let l = active();
    l.iter().for_each(|x| _ = fs::remove_file(&x.2));
    take_back(l.into_iter().map(|x| x.0).collect());
}
fn take_back(l: Vec<String>) {
    match secret() {
        Ok(k) => cloud::take_back(l, k.to_bytes()),
        Err(e) => config::log(&format!("Sharing: {e:#}")),
    }
}

/// Players who have the HUD: we know it after the first replay.
pub fn known() -> Vec<i64> {
    config::load("hud-friends.json")
}
fn meet(id: i64) {
    let mut l = known();
    if id > 0 && !l.contains(&id) {
        l.push(id);
        config::save("hud-friends.json", &l);
    }
}

/// The address of this HUD for others. Encrypted by Windows, like the sign-in.
fn secret() -> Result<SecretKey> {
    let f = config::data_dir().join("share.key");
    let old = fs::read(&f).ok().and_then(|b| if cfg!(windows) { win::unprotect(&b) } else { Some(b) }).and_then(|b| <[u8; 32]>::try_from(b).ok());
    if let Some(k) = old {
        return Ok(SecretKey::from_bytes(&k));
    }
    let k = SecretKey::generate();
    let b = k.to_bytes().to_vec();
    fs::create_dir_all(config::data_dir())?;
    fs::write(&f, if cfg!(windows) { win::protect(&b)? } else { b })?;
    Ok(k)
}
fn mode() -> RelayMode {
    #[cfg(feature = "demo")]
    if let Some(u) = std::env::var("HUD_RELAY").ok().and_then(|u| u.parse::<RelayUrl>().ok()) {
        return RelayMode::custom([u]);
    }
    RelayMode::Default
}
/// The order is the same for everyone.
fn relays() -> Vec<RelayUrl> {
    let mut l: Vec<RelayUrl> = mode().relay_map().urls::<Vec<_>>();
    l.sort();
    l
}
async fn endpoint(key: SecretKey) -> Result<Endpoint> {
    let b = Endpoint::builder(presets::N0).relay_mode(mode()).secret_key(key);
    #[cfg(feature = "demo")]
    let b = if std::env::var_os("HUD_RELAY").is_some() { b.clear_address_lookup() } else { b };
    // The important line. Without IP transports there is no address to show, and nobody can connect directly.
    let e = b.clear_ip_transports().alpns(vec![ALPN.to_vec()]).bind().await.map_err(|e| anyhow!("{e:#}"))?;
    if tokio::time::timeout(Duration::from_secs(20), e.online()).await.is_err() {
        e.close().await;
        anyhow::bail!("the relay does not answer");
    }
    Ok(e)
}
fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread().enable_all().build()?)
}

/// Gives shared replays to friends while this program runs. The launcher and the overlay both call it, one of them does the work.
pub fn serve() {
    std::thread::spawn(|| {
        // What could not be taken back last time.
        if config::data_dir().join("share.key").exists() {
            take_back(vec![]);
        }
        loop {
            // Nothing is shared: no connection at all.
            if count() == 0 {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            let Some(_one) = win::only() else {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            };
            if let Err(e) = runtime().and_then(|r| r.block_on(host())) {
                config::log(&format!("Sharing: {e:#}"));
                std::thread::sleep(Duration::from_secs(10));
            }
        }
    });
}
async fn host() -> Result<()> {
    let e = endpoint(secret()?).await?;
    let (free, all) = (Arc::new(tokio::sync::Semaphore::new(4)), relays());
    let (mut on, mut at) = (None, None);
    loop {
        let now = e.addr().relay_urls().next().and_then(|r| all.iter().position(|x| x == r));
        if at != Some(now) {
            at = Some(now);
            config::save("share-relay.json", &now.map_or(255, |i| i as u8));
        }
        on.get_or_insert_with(win::share_on);
        tokio::select! {
            i = e.accept() => {
                let Some(i) = i else { break };
                // Too many at once: the friend tries again by itself.
                let Ok(p) = free.clone().try_acquire_owned() else { i.refuse(); continue };
                tokio::spawn(async move {
                    let _ = tokio::time::timeout(Duration::from_secs(60), give(i)).await;
                    drop(p);
                });
            }
            () = tokio::time::sleep(Duration::from_secs(5)) => {
                if count() == 0 {
                    break;
                }
            }
        }
    }
    drop(on);
    e.close().await;
    Ok(())
}
async fn give(i: Incoming) -> Result<()> {
    let c = i.await?;
    let (mut tx, mut rx) = c.accept_bi().await?;
    let mut pass = [0; 16];
    rx.read_exact(&mut pass).await?;
    let pass = hex(&pass);
    // The file was checked when it was shared. Somebody could have put another one in its place since.
    let Some((to, b)) = active().into_iter().find(|x| x.0 == pass).and_then(|x| Some((x.1, load(&x.2).ok()?))) else {
        c.close(GONE.into(), b"gone");
        return Ok(());
    };
    tx.write_all(&b).await?;
    tx.finish()?;
    // The other side closes the connection when it has everything.
    if matches!(c.closed().await, ConnectionError::ApplicationClosed(x) if x.error_code == 0u32.into()) {
        meet(to);
    }
    Ok(())
}

/// A replay that may go out. Any other file gives an error, whatever its name is.
pub fn load(file: &Path) -> Result<Vec<u8>> {
    let size = fs::metadata(file).context("the replay file cannot be read")?.len();
    ensure!(size <= LIMIT as u64, "this replay is too long to send");
    osr::strict(&fs::read(file).context("the replay file cannot be read")?).context("Only osu! replays can be sent")
}
/// A replay that a friend can download now.
#[derive(Debug, Clone)]
pub struct Offer {
    pub code: Code,
    /// It is on the server, so this HUD can be closed.
    pub kept: bool,
}
/// Makes a replay available for one player. Waits until one of the two ways is ready, so that the code works at once.
pub fn offer(file: &Path, to: i64) -> Result<Offer> {
    let b = load(file)?;
    let (key, pass) = (secret()?, SecretKey::generate().to_bytes());
    let pass: [u8; 16] = pass[..16].try_into().unwrap();
    fs::create_dir_all(dir())?;
    let f = dir().join(format!("{}-{to}.osr", hex(&pass)));
    let tmp = f.with_extension("tmp");
    fs::write(&tmp, &b)?;
    fs::rename(tmp, &f)?;
    let (tx, box_) = std::sync::mpsc::channel();
    if cloud::on() {
        let (own, f) = (key.to_bytes(), f.clone());
        std::thread::spawn(move || {
            let r = cloud::put(&own, &pass, &b);
            match &r {
                Ok(()) => cloud::note(&hex(&pass)),
                Err(e) => config::log(&format!("Replay box: {e:#}")),
            }
            // Taken back while it was on its way.
            if !f.exists() {
                take_back(vec![hex(&pass)]);
            }
            let _ = tx.send(r.is_ok());
        });
    } else {
        let _ = tx.send(false);
    }
    let mut kept = None;
    for i in 0..225 {
        kept = kept.or_else(|| box_.recv_timeout(Duration::from_millis(if kept.is_none() { 200 } else { 1 })).ok());
        let direct = win::share_is_on();
        // The server gets a few seconds more: with it the friend does not depend on this HUD.
        if kept == Some(true) || direct && (kept == Some(false) || i > 75) {
            let relay = fs::read(config::data_dir().join("share-relay.json")).ok().filter(|_| direct).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(255);
            return Ok(Offer { code: Code { relay, id: *key.public().as_bytes(), pass }, kept: kept == Some(true) });
        }
        if kept == Some(false) {
            if i > 125 {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    let _ = fs::remove_file(f);
    take_back(vec![hex(&pass)]);
    Err(anyhow!("No connection to the server. Copy the file and send it another way."))
}
/// Takes a replay back, for example when the message was not sent.
pub fn cancel(code: &Code) {
    let pass = code.key();
    active().iter().filter(|x| x.0 == pass).for_each(|x| _ = fs::remove_file(&x.2));
    take_back(vec![pass]);
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Asking the server and looking for the friend's HUD.
    Calling,
    Working,
    /// The server has nothing, and the friend's HUD is off. We try again from time to time.
    Waiting,
    Done(PathBuf),
    /// The friend has stopped sharing it, or it is too old.
    Gone,
    Failed(String),
}
type Job = Arc<(parking_lot::Mutex<State>, AtomicBool)>;
/// Downloads of this launcher.
#[derive(Default)]
pub struct Loads(HashMap<String, Job>);
fn place(key: &str) -> PathBuf {
    received().join(format!("{key}.osr"))
}
impl Loads {
    pub fn state(&mut self, c: &Code) -> Option<State> {
        let key = c.key();
        if let Some(j) = self.0.get(&key) {
            return Some(j.0.lock().clone());
        }
        // It was downloaded before. Remember it: the chat asks on every frame.
        let f = place(&key);
        if f.exists() {
            self.0.insert(key, Arc::new((parking_lot::Mutex::new(State::Done(f.clone())), AtomicBool::new(false))));
            return Some(State::Done(f));
        }
        None
    }
    pub fn stop(&mut self, c: &Code) {
        if let Some(j) = self.0.remove(&c.key()) {
            j.1.store(true, Ordering::Relaxed);
        }
    }
    pub fn start(&mut self, c: &Code, from: i64, wake: impl Fn() + Send + 'static) {
        self.stop(c);
        let job: Job = Arc::new((parking_lot::Mutex::new(State::Calling), AtomicBool::new(false)));
        self.0.insert(c.key(), job.clone());
        let c = c.clone();
        std::thread::spawn(move || {
            let set = |s| {
                *job.0.lock() = s;
                wake();
            };
            let off = || job.1.load(Ordering::Relaxed);
            let mut wait = 20;
            while !off() {
                let r = both(&c, &|| set(State::Working));
                match r {
                    Ok(b) => {
                        let f = place(&c.key());
                        let tmp = f.with_extension("tmp");
                        let r = fs::create_dir_all(received()).and_then(|_| fs::write(&tmp, b)).and_then(|_| fs::rename(tmp, &f));
                        meet(from);
                        return set(r.map_or_else(|e| State::Failed(format!("The replay was not saved: {e}")), |_| State::Done(f)));
                    }
                    Err(Miss::Away) => set(State::Waiting),
                    Err(Miss::Gone) => return set(State::Gone),
                    Err(Miss::Other(e)) => return set(State::Failed(format!("{e:#}"))),
                }
                for _ in 0..wait * 2 {
                    if off() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
                wait = (wait * 2).min(120);
            }
        });
    }
}
#[derive(Debug)]
enum Miss {
    Away,
    Gone,
    Other(anyhow::Error),
}
impl<E: Into<anyhow::Error>> From<E> for Miss {
    fn from(e: E) -> Self {
        Self::Other(e.into())
    }
}
/// First the server, and if it is silent or has nothing, the HUD of the friend.
fn both(c: &Code, found: &dyn Fn()) -> Result<Vec<u8>, Miss> {
    let (tx, rx) = std::sync::mpsc::channel();
    let pass = c.pass;
    std::thread::spawn(move || _ = tx.send(if cloud::on() { cloud::get(&pass) } else { Ok(None) }));
    let of = |r: Result<Option<Vec<u8>>>| r.unwrap_or_else(|e| {
        config::log(&format!("Replay box: {e:#}"));
        None
    });
    let first = rx.recv_timeout(Duration::from_secs(8));
    let late = first.is_err();
    if let Some(b) = first.ok().and_then(of) {
        return Ok(b);
    }
    let r = runtime().map_err(Miss::Other).and_then(|r| r.block_on(fetch(c, found)));
    // A slow connection: the server may still be sending.
    match r {
        Err(e) if late => rx.recv_timeout(Duration::from_secs(40)).ok().and_then(of).ok_or(e),
        r => r,
    }
}
async fn fetch(c: &Code, found: impl Fn()) -> Result<Vec<u8>, Miss> {
    // A new address every time: nothing connects one download with another.
    let e = endpoint(SecretKey::generate()).await?;
    let r = get(&e, c, found).await;
    e.close().await;
    r
}
async fn get(e: &Endpoint, c: &Code, found: impl Fn()) -> Result<Vec<u8>, Miss> {
    let (id, all) = (EndpointId::from_bytes(&c.id)?, relays());
    // First the relay from the code. The friend may be on another one by now, so then ask all of them.
    let one = all.get(c.relay as usize).map(|r| EndpointAddr::new(id).with_relay_url(r.clone()));
    let any = all.iter().fold(EndpointAddr::new(id), |a, r| a.with_relay_url(r.clone()));
    let mut conn = None;
    for (a, s) in one.into_iter().map(|a| (a, 8)).chain([(any, 10)]) {
        if let Ok(Ok(c)) = tokio::time::timeout(Duration::from_secs(s), e.connect(a, ALPN)).await {
            conn = Some(c);
            break;
        }
    }
    let conn = conn.ok_or(Miss::Away)?;
    found();
    let talk = async {
        let (mut tx, mut rx) = conn.open_bi().await?;
        tx.write_all(&c.pass).await?;
        tx.finish()?;
        anyhow::Ok(rx.read_to_end(LIMIT).await?)
    };
    let b = match tokio::time::timeout(Duration::from_secs(60), talk).await {
        Ok(Ok(b)) => b,
        _ if matches!(conn.close_reason(), Some(ConnectionError::ApplicationClosed(x)) if x.error_code == GONE.into()) => return Err(Miss::Gone),
        _ => return Err(Miss::Away),
    };
    conn.close(0u32.into(), b"done");
    // The other side can run any program it likes, so this check is the one that counts.
    Ok(osr::strict(&b).context("This is not a replay, so it was not saved")?)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn code() -> Code {
        Code { relay: 3, id: std::array::from_fn(|i| i as u8 * 7), pass: [0xa5; 16] }
    }
    #[test]
    fn codes() {
        let (c, t) = (code(), code().text());
        assert_eq!((t.len(), Code::read(&t).as_ref()), (Code::LEN, Some(&c)));
        let m = message("A  #1 song\n[Hard]", 98.7654, 1, &c);
        assert!(m.starts_with("Replay: A 1 song [Hard], 98.77%, 1 miss #osu-hud/am") && m.len() < 300, "{m}");
        assert_eq!(Code::find(&m), Some(("Replay: A 1 song [Hard], 98.77%, 1 miss", c.clone())));
        assert_eq!(Code::find(&format!("{TAG}{}", t.to_uppercase())), Some(("", c.clone())));
        assert!(message(&"я".repeat(600), 100., 0, &c).chars().count() < 400, "chat takes 450 characters");
        let bad = t.replacen(&t[20..21], if &t[20..21] == "a" { "b" } else { "a" }, 1);
        for x in [format!("{TAG}{bad}"), format!("{TAG}{}", &t[..81]), t.clone(), format!("{TAG}{}", "я".repeat(82)), TAG.into(), String::new()] {
            assert_eq!(Code::find(&x), None, "{x}");
        }
    }
    #[test]
    fn takes_only_replays() {
        let check = osr::strict;
        let h = osr::Head { version: 20250101, md5: "a".repeat(32), player: "Игрок".into(), ..Default::default() };
        let f = [osr::Frame { t: 10, x: 1., y: 2., keys: 0 }, osr::Frame { t: 26, x: 5., y: 6., keys: 5 }];
        let b = osr::tests::build(&h, &f);
        assert!(check(&b).is_ok());
        assert!(check(&osr::tests::build(&osr::Head { mode: 3, ..h.clone() }, &f)).is_err());
        assert!([&b[..b.len() / 2], b"MZ\x90\0\x03\0\0\0", b"", &b[..20]].iter().all(|b| check(b).is_err()));
    }
    /// Needs a relay: HUD_RELAY=http://localhost:3340. A real exchange, a file that was swapped after sharing, and a HUD that sends something else.
    #[cfg(feature = "demo")]
    #[test]
    fn exchange() {
        if std::env::var_os("HUD_RELAY").is_none() {
            return;
        }
        let h = osr::Head { version: 20250101, md5: "a".repeat(32), player: "x".into(), ..Default::default() };
        let f: Vec<_> = (0..900).map(|i| osr::Frame { t: i * 16, x: i as f32, y: 2., keys: 0 }).collect();
        let b = osr::tests::build(&h, &f);
        let file = config::data_dir().join("one.osr");
        fs::create_dir_all(config::data_dir()).unwrap();
        fs::write(&file, &b).unwrap();
        let ask = |c: &Code| runtime().unwrap().block_on(fetch(c, || ()));
        serve();
        let (o, t) = (offer(&file, 5).unwrap(), std::time::Instant::now());
        let c = o.code;
        assert_eq!(ask(&c).unwrap(), b);
        // The way of the program. A server that is down or hangs in the middle must not stop it.
        assert_eq!(both(&c, &|| ()).unwrap(), b);
        println!("kept {}, got it in {:.1} s", o.kept, t.elapsed().as_secs_f32());
        // The shared copy is swapped for a program.
        let (.., copy) = active().remove(0);
        fs::write(&copy, b"MZ not a replay").unwrap();
        assert!(matches!(ask(&c), Err(Miss::Gone)), "a swapped file does not go out");
        fs::remove_file(copy).unwrap();
        for x in [b"MZ not a replay".to_vec(), [&b[..], b"PK"].concat(), vec![7; LIMIT + 1]] {
            fs::write(&file, &x).unwrap();
            assert!(offer(&file, 5).is_err());
            // Another program that gives this to anybody who asks.
            let key = SecretKey::generate();
            let c = Code { relay: 0, id: *key.public().as_bytes(), pass: [1; 16] };
            let (ready, wait) = std::sync::mpsc::channel();
            let evil = std::thread::spawn(move || {
                runtime().unwrap().block_on(async {
                    let e = endpoint(key).await.unwrap();
                    ready.send(()).unwrap();
                    let c = e.accept().await.unwrap().await.unwrap();
                    let (mut tx, _rx) = c.accept_bi().await.unwrap();
                    let _ = tx.write_all(&x).await;
                    let _ = tx.finish();
                    let _ = tokio::time::timeout(Duration::from_secs(5), c.closed()).await;
                });
            });
            wait.recv().unwrap();
            let r = ask(&c);
            assert!(matches!(r, Err(Miss::Other(_) | Miss::Away)), "{r:?}");
            println!("refused: {r:?}");
            evil.join().unwrap();
        }
    }
    /// Needs the server: HUD_CLOUD=http://127.0.0.1:8788, and no relay. Everything works while the sender is off.
    #[cfg(feature = "demo")]
    #[test]
    fn through_the_box() {
        let Ok(u) = std::env::var("HUD_CLOUD") else { return };
        let h = osr::Head { version: 20250101, md5: "b".repeat(32), player: "x".into(), ..Default::default() };
        let f: Vec<_> = (0..900).map(|i| osr::Frame { t: i * 16, x: i as f32, y: 2., keys: 0 }).collect();
        let b = osr::tests::build(&h, &f);
        fs::create_dir_all(config::data_dir()).unwrap();
        let file = config::data_dir().join("two.osr");
        fs::write(&file, &b).unwrap();
        let (own, t) = (secret().unwrap().to_bytes(), std::time::Instant::now());
        // Nobody serves: only the box can answer.
        let o = offer(&file, 5).unwrap();
        assert!(o.kept && cloud::kept(&o.code.key()) && t.elapsed().as_secs() < 5);
        let found = Code::find(&message("A [B]", 99., 0, &o.code)).unwrap().1;
        assert_eq!(both(&found, &|| ()).unwrap(), b);
        // Another program puts something else there, encrypted the right way.
        for x in [[&b"MZ"[..], &[7; 99]].concat(), [&b[..], b"PK"].concat()] {
            let pass = [x.len() as u8; 16];
            cloud::put(&own, &pass, &x).unwrap();
            let e = cloud::get(&pass).unwrap_err();
            assert!(format!("{e:#}").contains("not a replay"), "{e:#}");
        }
        assert!(cloud::get(&[3; 16]).unwrap().is_none());
        // Taking back works, and only for the owner.
        let raw = api_get(&u, &o.code.pass);
        assert!(raw.len() == b.len() + 21 && !raw.windows(8).any(|w| w == &b[40..48]), "the server sees only noise");
        stop_all();
        for _ in 0..50 {
            if cloud::get(&o.code.pass).unwrap().is_none() {
                assert!(count() == 0 && !cloud::kept(&o.code.key()));
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("still there");
    }
    #[cfg(feature = "demo")]
    fn api_get(u: &str, pass: &[u8; 16]) -> Vec<u8> {
        crate::api::Http::new().ask("GET", &format!("{u}/r/{}", cloud::name(pass)), &[], None, 1 << 22).unwrap().1
    }
}
