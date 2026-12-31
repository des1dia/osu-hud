//! Updates from GitHub Releases. The repository is in src/repo.txt.
//! Whatever the network gives us, only archives signed with our key are installed. See examples/sign.rs.
use crate::{api::Http, config, win, zip};
use anyhow::{Context, Result, bail, ensure};
use ed25519_compact::{PublicKey, Signature};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The file that players download from a release.
const ASSET: &str = "osu-HUD.zip";
const LIMIT: u64 = 100 << 20;

/// `owner/name`. None: this build has no repository and does not look for updates.
pub fn repo() -> Option<&'static str> {
    #[cfg(feature = "demo")]
    if std::env::var_os("HUD_GITHUB").is_some() {
        return Some("demo/hud");
    }
    valid(include_str!("repo.txt").trim())
}
fn valid(r: &str) -> Option<&str> {
    let (owner, name) = r.split_once('/')?;
    let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    (ok(owner) && ok(name)).then_some(r)
}
/// Where releases are described and where their files are.
fn hosts() -> (String, String) {
    #[cfg(feature = "demo")]
    if let Ok(u) = std::env::var("HUD_GITHUB") {
        return (u.clone(), u + "/");
    }
    ("https://api.github.com".into(), "https://github.com/".into())
}

#[derive(Debug, Clone, PartialEq)]
pub struct New {
    pub version: String,
    /// The page of the release.
    pub page: String,
    file: String,
    size: u64,
}
/// The release, if it is newer than `ours` and has our file.
fn newer(v: &Value, ours: &str, files: &str) -> Result<Option<New>> {
    let tag = v["tag_name"].as_str().context("unexpected reply from GitHub")?;
    let new = num(tag.trim_start_matches(['v', 'V'])).with_context(|| format!("the release has a strange tag: {tag}"))?;
    if new <= num(ours).context("version")? {
        return Ok(None);
    }
    let version = new.map(|n| n.to_string()).join(".");
    let a = v["assets"].as_array().into_iter().flatten().find(|a| a["name"] == ASSET && a["state"].as_str().is_none_or(|s| s == "uploaded"));
    let a = a.with_context(|| format!("release {version} has no {ASSET}"))?;
    let link = |s: &Value| s.as_str().filter(|u| u.starts_with(files)).map(str::to_owned);
    let size = a["size"].as_u64().unwrap_or(0);
    ensure!(size <= LIMIT, "release {version} is too big");
    Ok(Some(New { version, page: link(&v["html_url"]).unwrap_or_default(), file: link(&a["browser_download_url"]).context("the file is not on GitHub")?, size }))
}
fn check(http: &Http) -> Result<Option<New>> {
    let (api, files) = hosts();
    match http.page(&format!("{api}/repos/{}/releases/latest", repo().context("this build has no repository")?))? {
        (200, v) => newer(&v, VERSION, &files),
        (404, _) => bail!("there are no public releases yet"),
        (403 | 429, _) => bail!("GitHub asks to wait, try again in an hour"),
        (s, _) => bail!("GitHub returned {s}"),
    }
}

#[derive(Default)]
pub enum State {
    #[default]
    Unknown,
    Checking,
    Latest,
    Found(New),
    /// Downloading: how many bytes are here.
    Loading(New, Arc<AtomicU64>),
    /// Downloaded and checked.
    Ready(New, Vec<File>),
}
type File = (String, Vec<u8>);
enum Msg {
    Checked(Result<Option<New>>),
    Loaded(New, Result<Vec<File>>),
}
/// Looks for updates when the launcher starts and every few hours, and downloads one when the player asks.
#[derive(Default)]
pub struct Updater {
    pub state: State,
    pub error: Option<String>,
    rx: Option<mpsc::Receiver<Msg>>,
    at: Option<Instant>,
}
impl Updater {
    pub fn check(&mut self, wake: impl Fn() + Send + 'static) {
        if repo().is_none() || matches!(self.state, State::Checking | State::Loading(..)) {
            return;
        }
        (self.state, self.error, self.at) = (State::Checking, None, Some(Instant::now()));
        self.run(wake, || Msg::Checked(check(&Http::new())));
    }
    pub fn download(&mut self, wake: impl Fn() + Send + Clone + 'static) {
        let State::Found(n) = &self.state else { return };
        let (n, done) = (n.clone(), Arc::new(AtomicU64::new(0)));
        (self.state, self.error) = (State::Loading(n.clone(), done.clone()), None);
        let w = wake.clone();
        self.run(wake, move || {
            let r = load(&Http::new(), &n, |b| {
                done.store(b, Ordering::Relaxed);
                w();
            });
            Msg::Loaded(n, r)
        });
    }
    fn run(&mut self, wake: impl Fn() + Send + 'static, f: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(f());
            wake();
        });
    }
    pub fn poll(&mut self, wake: impl Fn() + Send + 'static) {
        match self.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            Some(Msg::Checked(Ok(n))) => self.state = n.map_or(State::Latest, State::Found),
            Some(Msg::Checked(Err(e))) => {
                config::log(&format!("Update check: {e:#}"));
                (self.state, self.error) = (State::Unknown, Some(format!("Could not check: {e:#}")));
            }
            Some(Msg::Loaded(n, Ok(l))) => self.state = State::Ready(n, l),
            Some(Msg::Loaded(n, Err(e))) => {
                config::log(&format!("Update to {}: {e:#}", n.version));
                (self.state, self.error) = (State::Found(n), Some(format!("Update failed: {e:#}")));
            }
            None => {}
        }
        let idle = matches!(self.state, State::Unknown | State::Latest);
        if idle && self.at.is_none_or(|t| t.elapsed() > Duration::from_secs(6 * 3600)) {
            self.check(wake);
        }
    }
    /// What the Update button says, and how much is downloaded, 0 to 1.
    pub fn button(&self) -> Option<(&str, Option<f32>)> {
        match &self.state {
            State::Found(n) => Some((&n.version, None)),
            State::Loading(n, b) => Some((&n.version, Some((b.load(Ordering::Relaxed) as f32 / n.size.max(1) as f32).min(1.)))),
            State::Ready(n, _) => Some((&n.version, Some(1.))),
            _ => None,
        }
    }
    /// Puts the downloaded version in place and starts it.
    pub fn install(&mut self) {
        let State::Ready(n, l) = std::mem::take(&mut self.state) else { return };
        if let Err(e) = replace(&n, &l) {
            (self.state, self.error) = (State::Found(n), Some(format!("Update failed: {e:#}")));
        }
    }
}
fn load(http: &Http, n: &New, on: impl Fn(u64)) -> Result<Vec<File>> {
    let l = files(&http.download(&n.file, LIMIT, on)?, &KEY)?;
    let v = l.iter().find(|x| x.0 == "version.txt").map(|x| String::from_utf8_lossy(&x.1).into_owned()).unwrap_or_default();
    // The signature of an old version is good too, so the number is checked as well.
    ensure!(num(&v) == num(&n.version), "the archive has version {} inside", v.trim());
    Ok(l)
}
fn num(v: &str) -> Option<[u32; 3]> {
    let mut p = v.trim().split('.');
    let out = [p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next().map_or(Some(0), |x| x.parse().ok())?];
    p.next().is_none().then_some(out)
}
fn inner(n: &str) -> Option<&str> {
    let r = n.strip_prefix("osu-HUD/")?;
    let plain = |s: &str| !s.is_empty() && !s.contains(['/', ':']) && s != ".." && s != ".";
    (matches!(r, "osu-hud.exe" | "README.txt" | "version.txt" | "NOTICE-fdk-aac.txt") || r.strip_prefix("overlay/").is_some_and(plain)).then_some(r)
}
include!("signed.rs");
const KEY: [u8; 32] = *include_bytes!("sign.pub");
/// Program files of an archive, if the signature is ours.
fn files(b: &[u8], key: &[u8; 32]) -> Result<Vec<File>> {
    let sign = zip::read(b, |n| n == "osu-HUD/signature")?;
    let s = Signature::from_slice(&sign.first().context("the archive is not signed")?.1).ok().context("the signature is damaged")?;
    let l: Vec<_> = zip::read(b, |n| inner(n).is_some())?.into_iter().map(|(n, b)| (inner(&n).unwrap().to_owned(), b)).collect();
    PublicKey::new(*key).verify(message(&l), &s).ok().context("the archive was changed by someone else")?;
    Ok(l)
}
/// Windows does not let us overwrite a running exe, but lets us rename it.
fn put(l: &[File], home: &Path) -> Result<()> {
    ensure!(l.iter().any(|x| x.0 == "osu-hud.exe" && x.1.starts_with(b"MZ")), "there is no osu-hud.exe in the archive");
    for (n, b) in l {
        let f = home.join(n);
        fs::create_dir_all(f.parent().context("folder")?)?;
        fs::write(add(&f, ".new"), b).with_context(|| format!("cannot write {n}"))?;
    }
    let mut done: Vec<PathBuf> = vec![];
    for (n, _) in l {
        let f = home.join(n);
        let r = (|| -> std::io::Result<()> {
            if f.exists() {
                let _ = fs::remove_file(add(&f, ".old"));
                fs::rename(&f, add(&f, ".old"))?;
            }
            fs::rename(add(&f, ".new"), &f)
        })();
        done.push(f.clone());
        if let Err(e) = r {
            for f in done {
                if add(&f, ".old").exists() {
                    let _ = fs::remove_file(&f);
                    let _ = fs::rename(add(&f, ".old"), &f);
                }
            }
            return Err(e).with_context(|| format!("cannot replace {n}"));
        }
    }
    Ok(())
}
fn add(f: &Path, s: &str) -> PathBuf {
    let mut n = f.as_os_str().to_owned();
    n.push(s);
    n.into()
}
pub fn sweep() {
    let Some(home) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_owned)) else { return };
    for d in [home.clone(), home.join("overlay")] {
        for f in fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
            if f.extension().is_some_and(|e| e == "old" || e == "new") {
                let _ = fs::remove_file(f);
            }
        }
    }
}
fn replace(n: &New, l: &[File]) -> Result<()> {
    let exe = std::env::current_exe()?;
    win::stop_overlay();
    put(l, exe.parent().context("program folder not found")?)?;
    config::log(&format!("Updated {VERSION} to {}", n.version));
    // The new version must not find this one and give its work to it.
    win::close_port();
    std::process::Command::new(exe).spawn()?;
    win::exit()
}

#[cfg(test)]
#[test]
fn releases() {
    use serde_json::json;
    let site = "https://github.com/";
    let rel = |tag: &str, name: &str, url: &str| json!({"tag_name": tag, "html_url": "https://github.com/a/b/releases/tag/x", "assets": [{"name": "osu-HUD-source.zip", "browser_download_url": "https://github.com/a/b/s.zip", "size": 1}, {"name": name, "state": "uploaded", "size": 5, "browser_download_url": url}]});
    let url = "https://github.com/a/b/releases/download/v9.1.0/osu-HUD.zip";
    let n = newer(&rel("v9.1.0", ASSET, url), "8.2.0", site).unwrap().unwrap();
    assert_eq!((&*n.version, &*n.file, n.size), ("9.1.0", url, 5));
    assert_eq!(newer(&rel("9.1", ASSET, url), "8.2.0", site).unwrap().unwrap().version, "9.1.0");
    for old in ["v8.2.0", "8.1.9", "v0.1"] {
        assert_eq!(newer(&rel(old, ASSET, url), "8.2.0", site).unwrap(), None);
    }
    assert!(newer(&rel("v9.1.0", "other.zip", url), "8.2.0", site).is_err(), "no archive in the release");
    assert!(newer(&rel("v9.1.0", ASSET, "https://evil.example/osu-HUD.zip"), "8.2.0", site).is_err(), "another website");
    assert!(newer(&rel("nightly", ASSET, url), "8.2.0", site).is_err());
    assert!(newer(&json!({"message": "x"}), "8.2.0", site).is_err());
    assert_eq!([valid("me/osu-hud"), valid(""), valid("me"), valid("me/a/b"), valid("me/a b"), valid("/x")], [Some("me/osu-hud"), None, None, None, None, None]);
}
#[cfg(test)]
#[test]
fn replaces_files() {
    let d = std::env::temp_dir().join(format!("hud-upd-{}", std::process::id()));
    let home = d.join("home");
    fs::create_dir_all(home.join("overlay")).unwrap();
    fs::write(home.join("osu-hud.exe"), "MZ old").unwrap();
    fs::write(home.join("mine.txt"), "keep").unwrap();
    let ours = ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new([7; 32]));
    let other = ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new([8; 32]));
    let pack = |exe: &str, k: &ed25519_compact::KeyPair, swap: bool| {
        let mut l: Vec<File> = vec![("version.txt".into(), b"99.1\r\n".to_vec()), ("osu-hud.exe".into(), exe.into()), ("overlay/a.dll".into(), b"dll".to_vec())];
        let s = k.sk.sign(message(&l), None).to_vec();
        if swap {
            l[1].1 = b"MZ evil".to_vec();
        }
        l.push(("signature".into(), s));
        l.extend([("../evil.txt".into(), b"x".to_vec()), ("overlay/../../evil.txt".into(), b"x".to_vec())]);
        zip::write(&l.into_iter().map(|(n, b)| (format!("osu-HUD/{n}"), b)).collect::<Vec<_>>())
    };
    for (why, b) in [("signed by someone else", pack("MZ evil", &other, false)), ("changed", pack("MZ new", &ours, true)), ("not signed", zip::write(&[("osu-HUD/version.txt".into(), b"99.5".to_vec()), ("osu-HUD/osu-hud.exe".into(), b"MZ".to_vec())])), ("not a zip", b"junk".to_vec())] {
        assert!(files(&b, &ours.pk).is_err(), "{why}");
    }
    put(&files(&pack("MZ new", &ours, false), &ours.pk).unwrap(), &home).unwrap();
    assert_eq!(fs::read_to_string(home.join("osu-hud.exe")).unwrap(), "MZ new");
    assert_eq!(fs::read_to_string(home.join("mine.txt")).unwrap(), "keep");
    assert!(home.join("overlay/a.dll").exists() && !d.join("evil.txt").exists() && !home.join("evil.txt").exists());
    assert!(put(&files(&pack("not a program", &ours, false), &ours.pk).unwrap(), &home).is_err());
    assert_eq!(fs::read_to_string(home.join("osu-hud.exe")).unwrap(), "MZ new");
    fs::remove_dir_all(d).unwrap();
}
/// Before publishing: HUD_ZIP=<osu-HUD.zip>.
#[cfg(test)]
#[test]
fn release_is_signed() {
    let Ok(f) = std::env::var("HUD_ZIP") else { return };
    let l = files(&fs::read(f).unwrap(), &KEY).unwrap();
    let v = l.iter().find(|x| x.0 == "version.txt").unwrap();
    assert_eq!(num(&String::from_utf8_lossy(&v.1)), num(VERSION));
    println!("release {VERSION} is fine");
}
