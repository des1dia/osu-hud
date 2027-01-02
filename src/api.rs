//! osu!api v2. The player signs in with the browser, where they are already logged in.
use crate::{analyzer::Score, config::Auth, mods};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const BASE: &str = "https://osu.ppy.sh";
fn base() -> String {
    #[cfg(feature = "demo")]
    if let Ok(u) = std::env::var("HUD_OSU") {
        return u;
    }
    BASE.into()
}
const OLD_SCOPE: &str = "public identify";
/// osu! gives chat rights only to an OAuth application that belongs to the player.
const SCOPE: &str = "public identify friends.read chat.read chat.write chat.write_manage";
pub const PORT: u16 = 24055;
pub const REDIRECT: &str = "http://localhost:24055/callback";

#[derive(Clone)]
pub struct Http(ureq::Agent);
impl Http {
    pub fn new() -> Self {
        Self::slow(15)
    }
    /// For transfers that may take longer.
    pub fn slow(secs: u64) -> Self {
        let b = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(secs))).http_status_as_error(false);
        #[cfg(windows)]
        let b = b.tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build());
        Self(b.build().new_agent())
    }
    pub fn bytes(&self, url: &str) -> Result<Vec<u8>> {
        let mut r = self.0.get(url).call()?;
        if !r.status().is_success() {
            bail!("the website returned {}", r.status().as_u16());
        }
        Ok(r.body_mut().with_config().limit(20 << 20).read_to_vec()?)
    }
    /// Any answer is fine, the caller looks at the status.
    pub fn ask(&self, how: &str, url: &str, head: &[(&str, &str)], body: Option<&[u8]>, limit: u64) -> Result<(u16, Vec<u8>)> {
        let mut r = match how {
            "PUT" => head.iter().fold(self.0.put(url), |r, h| r.header(h.0, h.1)).content_type("application/octet-stream").send(body.unwrap_or_default())?,
            "DELETE" => head.iter().fold(self.0.delete(url), |r, h| r.header(h.0, h.1)).call()?,
            _ => head.iter().fold(self.0.get(url), |r, h| r.header(h.0, h.1)).call()?,
        };
        Ok((r.status().as_u16(), r.body_mut().with_config().limit(limit).read_to_vec()?))
    }
    pub fn json(&self, url: &str) -> Result<Value> {
        let mut r = self.0.get(url).header("Accept", "application/json").call()?;
        if !r.status().is_success() {
            bail!("the website returned {}", r.status().as_u16());
        }
        Ok(r.body_mut().with_config().limit(20 << 20).read_json()?)
    }
    /// The answer as it is, with its status.
    pub fn page(&self, url: &str) -> Result<(u16, Value)> {
        let mut r = self.0.get(url).header("Accept", "application/json").call()?;
        Ok((r.status().as_u16(), r.body_mut().with_config().limit(20 << 20).read_json().unwrap_or(Value::Null)))
    }
    /// A big file. `on` gets the number of bytes that are already here.
    pub fn download(&self, url: &str, limit: u64, on: impl Fn(u64)) -> Result<Vec<u8>> {
        let mut r = self.0.get(url).config().timeout_global(Some(Duration::from_secs(1800))).timeout_connect(Some(Duration::from_secs(20))).build().call()?;
        if !r.status().is_success() {
            bail!("the website returned {}", r.status().as_u16());
        }
        let mut body = r.body_mut().as_reader();
        let (mut out, mut buf) = (vec![], vec![0; 128 << 10]);
        loop {
            let n = body.read(&mut buf).context("the download was interrupted")?;
            if n == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&buf[..n]);
            if out.len() as u64 > limit {
                bail!("the file is too big");
            }
            on(out.len() as u64);
        }
    }
    fn get(&self, url: &str, token: &str) -> Result<(u16, Value)> {
        let mut r = self.0.get(url).header("Authorization", format!("Bearer {token}")).header("Accept", "application/json").header("x-api-version", "20240529").call()?;
        Ok((r.status().as_u16(), r.body_mut().with_config().limit(20 << 20).read_json().unwrap_or(Value::Null)))
    }
    fn send(&self, method: &str, url: &str, token: &str, body: Value) -> Result<(u16, Value)> {
        let r = match method {
            "POST" => self.0.post(url),
            "PUT" => self.0.put(url),
            _ => {
                let mut r = self.0.delete(url).header("Authorization", format!("Bearer {token}")).header("Accept", "application/json").call()?;
                return Ok((r.status().as_u16(), r.body_mut().read_json().unwrap_or(Value::Null)));
            }
        };
        let mut r = r.header("Authorization", format!("Bearer {token}")).header("Accept", "application/json").header("x-api-version", "20240529").send_json(body)?;
        Ok((r.status().as_u16(), r.body_mut().with_config().limit(20 << 20).read_json().unwrap_or(Value::Null)))
    }
    fn post(&self, url: &str, body: Value) -> Result<(u16, Value)> {
        let mut r = self.0.post(url).header("Accept", "application/json").send_json(body)?;
        Ok((r.status().as_u16(), r.body_mut().read_json().unwrap_or(Value::Null)))
    }
}

#[derive(Debug, Clone)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub supporter: bool,
    pub pp: f32,
    pub rank: i32,
    pub avatar: String,
    /// Names that this player had before.
    pub past: Vec<String>,
}
/// The website has no such page.
#[derive(Debug)]
pub struct Missing(String);
impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Missing {}
pub struct Api {
    http: Http,
    pub auth: Auth,
    last: Option<Instant>,
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Api {
    pub fn new(http: Http, auth: Auth) -> Self {
        Self { http, auth, last: None }
    }
    pub fn logged_in(&self) -> bool {
        !self.auth.refresh.is_empty()
    }
    pub fn login(&mut self, cancel: impl Fn() -> bool) -> Result<User> {
        if self.auth.client_id.is_empty() || self.auth.client_secret.is_empty() {
            bail!("Fill in Client ID and Client Secret");
        }
        let l = TcpListener::bind(("127.0.0.1", PORT)).with_context(|| format!("Port {PORT} is in use"))?;
        let state: String = nonce()?;
        crate::win::open(format!("{BASE}/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&scope={}&state={state}", encode(&self.auth.client_id), encode(REDIRECT), encode(SCOPE)));
        let code = wait_code(&l, &state, Duration::from_secs(180), cancel)?;
        self.auth.scope = SCOPE.into();
        self.token(json!({"grant_type": "authorization_code", "code": code, "redirect_uri": REDIRECT}))?;
        self.me()
    }
    fn token(&mut self, mut body: Value) -> Result<()> {
        body["client_id"] = json!(self.auth.client_id.parse::<u64>().unwrap_or(0));
        body["client_secret"] = json!(self.auth.client_secret);
        let refresh = body["grant_type"] == "refresh_token";
        let _turn = crate::win::turn();
        if refresh {
            // The launcher and the overlay share one sign-in. If the other one has renewed the key, the old one no longer works.
            let disk = Auth::load();
            // The player has signed out in the launcher: the overlay must not bring the sign-in back.
            if cfg!(windows) && disk.refresh.is_empty() && !self.auth.refresh.is_empty() {
                (self.auth.access, self.auth.refresh) = Default::default();
                bail!("not signed in to osu!");
            }
            if disk.refresh != self.auth.refresh && !disk.refresh.is_empty() {
                self.auth = disk;
                if now() < self.auth.expires {
                    return Ok(());
                }
                body["refresh_token"] = json!(self.auth.refresh);
            }
        }
        let (st, v) = self.http.post(&format!("{}/oauth/token", base()), body)?;
        if st != 200 {
            // Only osu! itself can say that the key is bad. A proxy or a guard page is not a reason to sign out.
            if refresh && matches!(st, 400 | 401) && v["error"].is_string() {
                (self.auth.access, self.auth.refresh) = Default::default();
                let _ = self.auth.save();
            }
            if !refresh && v["error"].as_str().is_some_and(|e| e.contains("scope")) {
                bail!("osu! did not allow chat. The OAuth application must be created on the same account you sign in with");
            }
            bail!(if st == 401 { "osu! rejected the sign-in. Check Client ID and Secret".to_owned() } else { format!("Sign-in error: {st}") });
        }
        let s = |k: &str| v[k].as_str().map(str::to_owned).ok_or_else(|| anyhow!("Unexpected reply from osu!"));
        self.auth.access = s("access_token")?;
        self.auth.refresh = s("refresh_token")?;
        self.auth.expires = now() + v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60);
        self.auth.save()
    }
    pub fn social(&self) -> bool {
        self.logged_in() && ["friends.read", "chat.read", "chat.write"].iter().all(|s| self.auth.scope.contains(s))
    }
    pub fn get(&mut self, path: &str) -> Result<Value> {
        self.call("GET", path, Value::Null)
    }
    pub fn access(&mut self) -> Result<String> {
        if now() > self.auth.expires {
            self.get("me/osu")?;
        }
        Ok(self.auth.access.clone())
    }
    pub fn file(&mut self, path: &str) -> Result<Vec<u8>> {
        let t = self.access()?;
        let mut r = self.http.0.get(format!("{}/api/v2/{path}", base())).header("Authorization", format!("Bearer {t}")).call()?;
        if !r.status().is_success() {
            bail!("osu!api returned {}", r.status().as_u16());
        }
        Ok(r.body_mut().with_config().limit(20 << 20).read_to_vec()?)
    }
    pub fn call(&mut self, method: &str, path: &str, body: Value) -> Result<Value> {
        if !self.logged_in() {
            bail!("not signed in to osu!");
        }
        for retry in [true, false] {
            if now() > self.auth.expires {
                self.token(json!({"grant_type": "refresh_token", "refresh_token": self.auth.refresh, "scope": if self.auth.scope.is_empty() { OLD_SCOPE } else { &self.auth.scope }}))?;
            }
            if let Some(rest) = self.last.and_then(|l| Duration::from_millis(300).checked_sub(l.elapsed())) {
                std::thread::sleep(rest);
            }
            self.last = Some(Instant::now());
            let url = format!("{}/api/v2/{path}", base());
            let (st, v) = if method == "GET" { self.http.get(&url, &self.auth.access)? } else { self.http.send(method, &url, &self.auth.access, body.clone())? };
            match st {
                200..=299 => return Ok(v),
                401 if retry => self.auth.expires = 0,
                429 => bail!("osu! asks to wait: too many requests"),
                404 => return Err(Missing(v["error"].as_str().filter(|e| !e.is_empty()).unwrap_or("osu!api returned 404").into()).into()),
                _ => match v["error"].as_str().filter(|e| !e.is_empty()) {
                    Some(e) => bail!("{e}"),
                    None => bail!("osu!api returned {st}"),
                },
            }
        }
        bail!("osu!api rejected the token")
    }
    pub fn me(&mut self) -> Result<User> {
        let v = self.get("me/osu")?;
        let s = &v["statistics"];
        Ok(User { id: v["id"].as_i64().context("player ID is missing")?, name: v["username"].as_str().unwrap_or_default().into(), supporter: v["is_supporter"].as_bool().unwrap_or(false), pp: f(&s["pp"]), rank: s["global_rank"].as_i64().unwrap_or(0) as i32, avatar: crate::social::avatar(&v["avatar_url"]), past: v["previous_usernames"].as_array().into_iter().flatten().filter_map(|n| n.as_str()).map(str::to_owned).collect() })
    }
    pub fn best(&mut self, user: i64) -> Result<Vec<Score>> {
        let v = self.get(&format!("users/{user}/scores/best?mode=osu&limit=100"))?;
        let mut l: Vec<Score> = v.as_array().context("Unexpected reply from osu!")?.iter().map(score).filter(|s| s.pp > 0.).collect();
        l.sort_by(|a, b| b.pp.total_cmp(&a.pp));
        Ok(l)
    }
    pub fn find(&mut self, params: &str, cursor: Option<&str>) -> Result<Value> {
        let c = cursor.map(|c| format!("&cursor_string={}", encode(c))).unwrap_or_default();
        self.get(&format!("beatmapsets/search?{params}{c}"))
    }
    pub fn search(&mut self, q: &str, sort: &str) -> Result<Value> {
        self.get(&format!("beatmapsets/search?q={}&m=0&s=ranked&sort={sort}", encode(q)))
    }
}
fn nonce() -> Result<String> {
    // HashMap keys are seeded by the system: that is our source of randomness.
    use std::hash::{BuildHasher, Hasher};
    Ok((0..2).map(|_| format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish())).collect())
}
fn wait_code(l: &TcpListener, state: &str, limit: Duration, cancel: impl Fn() -> bool) -> Result<String> {
    l.set_nonblocking(true)?;
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if cancel() {
            bail!("Sign-in cancelled");
        }
        match l.accept() {
            Ok((s, _)) => {
                if let Some(r) = answer(s, state) {
                    return r;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(80)),
            Err(e) => return Err(e.into()),
        }
    }
    bail!("Sign-in timed out")
}
/// None: not our request, keep waiting.
fn answer(mut s: TcpStream, state: &str) -> Option<Result<String>> {
    s.set_nonblocking(false).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut buf = vec![];
    let mut chunk = [0; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 32768 {
        match s.read(&mut chunk) {
            Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
            _ => break,
        }
    }
    let line = String::from_utf8_lossy(&buf).lines().next().unwrap_or_default().to_owned();
    let query = line.split(' ').nth(1).and_then(|p| p.strip_prefix("/callback?")).unwrap_or_default().to_owned();
    let par = |k: &str| query.split('&').find_map(|p| p.strip_prefix(k)?.strip_prefix('=')).map(str::to_owned);
    let mine = par("state").as_deref() == Some(state);
    let code = par("code").filter(|_| mine).map(|c| percent_decode(&c));
    let (st, text) = if code.is_some() { ("200 OK", "Signed in. You can close this tab.") } else { ("400 Bad Request", "Sign-in failed.") };
    let body = format!(r##"<!doctype html><meta charset=utf-8><title>osu! HUD</title><body style='font:18px sans-serif;background:#17151f;color:#eee;display:grid;place-items:center;align-content:center;gap:20px;height:100vh;margin:0'><svg width=96 height=96 viewBox='0 0 64 64'><defs><linearGradient id=g x2=1 y2=1><stop stop-color='#ff7ab8'/><stop offset=1 stop-color='#8e5cff'/></linearGradient></defs><rect width=64 height=64 rx=15 fill='url(#g)'/><path d='M16.5 16.5v31M47.5 16.5v31' stroke=white stroke-width=11 stroke-linecap=round /><path d='M17 33h8.500l4-10.500 5 20 4-9.500H47' fill=none stroke=white stroke-width=5 stroke-linecap=round stroke-linejoin=round /></svg><div>{text}</div>"##);
    let _ = write!(s, "HTTP/1.1 {st}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    mine.then(|| code.ok_or_else(|| anyhow!("Sign-in cancelled")))
}
fn percent_decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}
pub fn f(v: &Value) -> f32 {
    v.as_f64().unwrap_or(0.) as f32
}
fn score(s: &Value) -> Score {
    let (b, st) = (&s["beatmap"], &s["statistics"]);
    let acr: Vec<&str> = s["mods"].as_array().into_iter().flatten().filter_map(|m| m.as_str().or(m["acronym"].as_str())).collect();
    let str = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    Score {
        id: b["id"].as_i64().unwrap_or(0) as i32,
        set: b["beatmapset_id"].as_i64().unwrap_or(0) as i32,
        md5: str(&b["checksum"]),
        title: str(&s["beatmapset"]["title"]),
        version: str(&b["version"]),
        mods: acr.iter().fold(0, |m, a| m | mods::from_acronym(a)),
        lazer: !s["build_id"].is_null() && !acr.contains(&"CL"),
        acc: f(&s["accuracy"]) * 100.,
        pp: f(&s["pp"]),
        combo: s["max_combo"].as_u64().unwrap_or(0) as u32,
        misses: st["miss"].as_u64().unwrap_or(0) as u32,
        hits: ["great", "ok", "meh", "miss"].map(|k| st[k].as_u64().unwrap_or(0) as u32),
        score: s["legacy_total_score"].as_u64().unwrap_or(0) as u32,
        stars: f(&b["difficulty_rating"]),
        ar: f(&b["ar"]),
        od: f(&b["accuracy"]),
        bpm: f(&b["bpm"]),
        length: b["total_length"].as_u64().unwrap_or(0) as u32,
        calc: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oauth_callback() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let t = std::thread::spawn(move || {
            let hit = |p: &str| {
                let mut s = TcpStream::connect(addr).unwrap();
                write!(s, "GET {p} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
                let mut r = String::new();
                s.read_to_string(&mut r).unwrap();
                r
            };
            assert!(hit("/favicon.ico").contains("400"));
            assert!(hit("/callback?code=evil&state=bad").contains("400"));
            assert!(hit("/callback?code=ab%2Bc&state=good").contains("200 OK"));
        });
        assert_eq!(wait_code(&l, "good", Duration::from_secs(5), || false).unwrap(), "ab+c");
        t.join().unwrap();
        assert!(wait_code(&l, "x", Duration::from_secs(5), || true).is_err());
    }
    #[test]
    fn scores() {
        let s = score(&json!({"accuracy": 0.98, "pp": 200.5, "mods": [{"acronym": "NC"}, {"acronym": "CL"}], "statistics": {"great": 500, "miss": 2}, "max_combo": 700, "build_id": null, "beatmap": {"id": 5, "beatmapset_id": 6, "difficulty_rating": 5.1, "accuracy": 9}, "beatmapset": {"title": "x"}}));
        assert_eq!((s.id, s.set, s.misses, s.lazer, s.mods), (5, 6, 2, false, mods::NC | mods::DT));
    }
}
