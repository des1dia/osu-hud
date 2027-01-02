//! Friends and chat.
use crate::{
    api::{Api, Http, f},
    share::{Code, Loads, State},
    config::{self, Auth},
    images::{self, Images, Job},
    theme::*,
    ui::{cut, seg, spaced},
    win,
};
use eframe::egui::{self, Align2, Color32, FontId, Key, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, PartialEq)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub online: bool,
    pub last: Option<i64>,
    pub avatar: String,
    pub country: String,
    pub pp: f32,
    pub rank: i64,
}
#[derive(Debug, Clone, PartialEq)]
struct Msg {
    id: i64,
    from: i64,
    name: String,
    avatar: String,
    text: String,
    action: bool,
    at: i64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Room {
    Pm(i64),
    Ch(i64),
}
#[derive(Debug, Clone)]
struct Channel {
    id: i64,
    name: String,
    about: String,
    users: u64,
}
#[derive(Default)]
struct Chat {
    name: String,
    avatar: String,
    msgs: Vec<Msg>,
    unread: u32,
    draft: String,
    sending: bool,
    loaded: bool,
    error: Option<String>,
    limit: usize,
}
enum Cmd {
    Open(Room),
    Send(Room, String),
    Join(i64),
    Leave(i64),
    Refresh,
    Shut,
    Genres(Vec<(i32, i32)>),
    Replays,
    Lookup(String),
}
enum Ev {
    Me(i64),
    People(Vec<Person>),
    Channels(Vec<Channel>),
    Msgs(Room, Option<(String, String, usize)>, Vec<Msg>, bool),
    Sent(Room, Result<Msg, String>),
    Fail(Option<Room>, String),
    Live(bool),
    Genre(Vec<(i32, u8)>),
    Years(HashMap<i32, u32>),
    Got(usize, usize, bool),
    Found(Box<crate::web::Set>, i32),
    Note(String),
}

pub fn unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
pub fn time(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let day = crate::web::days(s.get(0..10)?)? as i64;
    Some(day * 86400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}
pub fn avatar(v: &Value) -> String {
    let u = text(v);
    let ok = ["https://a.ppy.sh/", "https://osu.ppy.sh/", "https://assets.ppy.sh/"].iter().any(|p| u.starts_with(p));
    if ok { u } else { String::new() }
}
fn person(v: &Value) -> Option<Person> {
    let s = &v["statistics"];
    Some(Person { id: v["id"].as_i64()?, name: text(&v["username"]), online: v["is_online"].as_bool().unwrap_or(false), last: v["last_visit"].as_str().and_then(time), avatar: avatar(&v["avatar_url"]), country: text(&v["country_code"]), pp: f(&s["pp"]), rank: s["global_rank"].as_i64().unwrap_or(0) })
}
fn msg(v: &Value, users: &[Value]) -> Option<Msg> {
    let from = v["sender_id"].as_i64()?;
    let u = if v["sender"].is_object() { &v["sender"] } else { users.iter().find(|u| u["id"].as_i64() == Some(from)).unwrap_or(&Value::Null) };
    Some(Msg { id: v["message_id"].as_i64()?, from, name: text(&u["username"]), avatar: avatar(&u["avatar_url"]), text: text(&v["content"]), action: v["is_action"].as_bool().unwrap_or(false), at: v["timestamp"].as_str().and_then(time).unwrap_or(0) })
}
fn msgs(v: &Value) -> Vec<Msg> {
    v.as_array().into_iter().flatten().filter_map(|m| msg(m, &[])).collect()
}

pub fn friends(api: &mut Api) -> anyhow::Result<Vec<Person>> {
    let v = api.get("friends")?;
    Ok(v.as_array().into_iter().flatten().filter_map(|x| person(if x["target"].is_object() { &x["target"] } else { x })).collect())
}

struct Net {
    api: Api,
    tx: mpsc::Sender<Ev>,
    wake: Box<dyn Fn() + Send>,
    me: i64,
    ids: HashMap<Room, i64>,
    open: Option<Room>,
    joined: Vec<i64>,
    seen: HashMap<i64, i64>,
}
impl Net {
    fn say(&self, e: Ev) {
        let _ = self.tx.send(e);
        (self.wake)();
    }
    fn people(&mut self) -> anyhow::Result<()> {
        let l = friends(&mut self.api)?;
        self.say(Ev::People(l));
        Ok(())
    }
    fn channels(&mut self) -> anyhow::Result<()> {
        let v = self.api.get("chat/channels")?;
        let mut l: Vec<Channel> = v.as_array().into_iter().flatten().filter_map(|c| Some(Channel { id: c["channel_id"].as_i64()?, name: text(&c["name"]), about: text(&c["description"]), users: c["active_user_count"].as_u64().unwrap_or(0) })).collect();
        l.sort_by(|a, b| b.users.cmp(&a.users).then(a.name.cmp(&b.name)));
        self.say(Ev::Channels(l));
        Ok(())
    }
    fn mine(&mut self) -> anyhow::Result<Vec<i64>> {
        if self.me == 0 {
            self.me = self.api.me()?.id;
        }
        let v = self.api.get(&format!("users/{}/scores/best?mode=osu&limit=100", self.me))?;
        let dir = crate::setup::own_replays();
        let has = |s: &Value| s["has_replay"].as_bool().or(s["replay"].as_bool()).unwrap_or(false);
        Ok(v.as_array().into_iter().flatten().filter(|s| has(s)).filter_map(|s| s["id"].as_i64()).filter(|i| !dir.join(format!("{i}.osr")).exists()).collect())
    }
    fn fetch(&mut self, id: i64) -> anyhow::Result<()> {
        let b = self.api.file(&format!("scores/{id}/download"))?;
        let b = crate::osr::strict(&b)?;
        let dir = crate::setup::own_replays();
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(format!("{id}.osr")), b)?;
        Ok(())
    }
    fn lookup(&mut self, md5: &str) -> anyhow::Result<()> {
        let b = self.api.get(&format!("beatmaps/lookup?checksum={}", crate::api::encode(md5)))?;
        let set = self.api.get(&format!("beatmapsets/{}", b["beatmapset_id"].as_i64().unwrap_or(0)))?;
        let s = crate::web::parse(&json!({"beatmapsets": [set]})).pop().ok_or_else(|| anyhow::anyhow!("not found"))?;
        self.say(Ev::Found(Box::new(s), b["id"].as_i64().unwrap_or(0) as i32));
        Ok(())
    }
    fn info(c: &Value) -> Option<(String, String, usize)> {
        Some((text(&c["name"]), avatar(&c["icon"]), c["message_length_limit"].as_u64().unwrap_or(450) as usize))
    }
    fn enter(&mut self, k: Room) -> anyhow::Result<()> {
        self.open = Some(k);
        let c = match k {
            Room::Pm(u) => self.api.call("POST", "chat/channels", json!({"type": "PM", "target_id": u}))?,
            Room::Ch(c) if self.joined.contains(&c) => Value::Null,
            Room::Ch(c) => {
                let v = self.api.call("PUT", &format!("chat/channels/{c}/users/{}", self.me), json!({}))?;
                self.joined.push(c);
                v
            }
        };
        let id = if let Room::Ch(c) = k { Some(c) } else { c["channel_id"].as_i64() };
        let Some(id) = id else {
            self.say(Ev::Msgs(k, Self::info(&c), vec![], false));
            return Ok(());
        };
        self.ids.insert(k, id);
        let l = msgs(&self.api.get(&format!("chat/channels/{id}/messages?limit=50"))?);
        self.note(id, &l);
        self.say(Ev::Msgs(k, c.is_object().then(|| Self::info(&c)).flatten(), l, false));
        self.read(id);
        Ok(())
    }
    fn note(&mut self, id: i64, l: &[Msg]) {
        let m = l.iter().map(|m| m.id).max().unwrap_or(0);
        let e = self.seen.entry(id).or_default();
        *e = (*e).max(m);
    }
    fn read(&mut self, id: i64) {
        if let Some(m) = self.seen.get(&id).copied().filter(|m| *m > 0) {
            let _ = self.api.call("PUT", &format!("chat/channels/{id}/mark-as-read/{m}"), json!({}));
        }
    }
    fn poll(&mut self) -> anyhow::Result<()> {
        let Some((k, id)) = self.open.and_then(|k| Some((k, *self.ids.get(&k)?))) else { return Ok(()) };
        let l = msgs(&self.api.get(&format!("chat/channels/{id}/messages?limit=50&since={}", self.seen.get(&id).copied().unwrap_or(0)))?);
        if !l.is_empty() {
            self.note(id, &l);
            self.say(Ev::Msgs(k, None, l, true));
            self.read(id);
        }
        Ok(())
    }
    /// Messages that came while the HUD was closed, from friends who have sent or taken replays before. For others osu! gives no list.
    fn missed(&mut self) -> anyhow::Result<()> {
        for u in crate::share::known().into_iter().rev().take(10) {
            let c = self.api.call("POST", "chat/channels", json!({"type": "PM", "target_id": u}))?;
            let Some(id) = c["channel_id"].as_i64() else { continue };
            let read = c["current_user_attributes"]["last_read_id"].as_i64().or(c["last_read_id"].as_i64()).unwrap_or(0);
            if c["last_message_id"].as_i64().unwrap_or(0) <= read {
                continue;
            }
            let l: Vec<Msg> = msgs(&self.api.get(&format!("chat/channels/{id}/messages?limit=50"))?).into_iter().filter(|m| m.id > read).collect();
            self.ids.insert(Room::Pm(u), id);
            self.note(id, &l);
            self.say(Ev::Msgs(Room::Pm(u), Self::info(&c), l, true));
        }
        Ok(())
    }
    fn post(&mut self, k: Room, t: &str) -> anyhow::Result<Msg> {
        let body = json!({"message": t, "is_action": false});
        let v = match (k, self.ids.get(&k)) {
            (_, Some(id)) => self.api.call("POST", &format!("chat/channels/{id}/messages"), body)?,
            (Room::Pm(u), None) => {
                let v = self.api.call("POST", "chat/new", json!({"target_id": u, "message": t, "is_action": false}))?;
                if let Some(id) = v["channel"]["channel_id"].as_i64() {
                    self.ids.insert(k, id);
                }
                v["message"].clone()
            }
            _ => anyhow::bail!("Open the channel first"),
        };
        msg(&v, &[]).ok_or_else(|| anyhow::anyhow!("Unexpected reply from osu!"))
    }
    fn incoming(&mut self, v: &Value) {
        let users: Vec<Value> = v["users"].as_array().cloned().unwrap_or_default();
        for m in v["messages"].as_array().into_iter().flatten() {
            let (Some(id), Some(x)) = (m["channel_id"].as_i64(), msg(m, &users)) else { continue };
            let known = self.ids.iter().find(|e| *e.1 == id).map(|e| *e.0);
            let (k, info) = match known {
                Some(k) => (k, None),
                None => {
                    let Ok(c) = self.api.get(&format!("chat/channels/{id}")) else { continue };
                    let c = &c["channel"];
                    let other = c["users"].as_array().into_iter().flatten().filter_map(Value::as_i64).find(|u| *u != self.me);
                    let k = match (c["type"].as_str(), other) {
                        (Some("PM"), Some(u)) => Room::Pm(u),
                        _ => Room::Ch(id),
                    };
                    self.ids.insert(k, id);
                    (k, Self::info(c))
                }
            };
            self.note(id, std::slice::from_ref(&x));
            self.say(Ev::Msgs(k, info, vec![x], true));
            if self.open == Some(k) {
                self.read(id);
            }
        }
    }
}
fn live(token: mpsc::Receiver<String>, ask: mpsc::Sender<()>, out: mpsc::Sender<Result<Value, bool>>, stop: Arc<AtomicBool>) {
    use tungstenite::{Message, client::IntoClientRequest, stream::MaybeTlsStream};
    let mut wait = 3;
    let url = || {
        #[cfg(feature = "demo")]
        if let Ok(u) = std::env::var("HUD_WS") {
            return u;
        }
        "wss://notify.ppy.sh".to_owned()
    };
    while !stop.load(Ordering::Relaxed) {
        let _ = ask.send(());
        let Ok(t) = token.recv() else { return };
        let r = (|| -> anyhow::Result<()> {
            let mut q = url().into_client_request()?;
            q.headers_mut().insert("Authorization", format!("Bearer {t}").parse()?);
            let (mut ws, _) = tungstenite::connect(q)?;
            let limit = Some(Duration::from_secs(20));
            match ws.get_ref() {
                MaybeTlsStream::Plain(s) => s.set_read_timeout(limit)?,
                #[cfg(windows)]
                MaybeTlsStream::NativeTls(s) => s.get_ref().set_read_timeout(limit)?,
                _ => {}
            }
            ws.send(Message::text(json!({"event": "chat.start"}).to_string()))?;
            let _ = out.send(Err(true));
            let mut quiet = 0;
            while !stop.load(Ordering::Relaxed) {
                match ws.read() {
                    Ok(m) => {
                        quiet = 0;
                        if let Some(v) = m.to_text().ok().and_then(|t| serde_json::from_str::<Value>(t).ok()) {
                            if v["event"] == "logout" {
                                anyhow::bail!("signed out");
                            }
                            let _ = out.send(Ok(v));
                        }
                    }
                    Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                        quiet += 1;
                        anyhow::ensure!(quiet < 4, "no reply");
                        ws.send(Message::Ping(Default::default()))?;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            Ok(())
        })();
        wait = if r.is_ok() { 3 } else { (wait * 2).min(60) };
        if out.send(Err(false)).is_err() {
            return;
        }
        for _ in 0..wait * 4 {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}
fn work(auth: Auth, rx: mpsc::Receiver<Cmd>, tx: mpsc::Sender<Ev>, wake: Box<dyn Fn() + Send>, stop: Arc<AtomicBool>) {
    let mut n = Net { api: Api::new(Http::new(), auth), tx, wake, me: 0, ids: HashMap::new(), open: None, joined: vec![], seen: HashMap::new() };
    let social = n.api.social();
    let mut ws: Option<(mpsc::Sender<String>, mpsc::Receiver<()>, mpsc::Receiver<Result<Value, bool>>)> = None;
    let (mut on, mut people, mut polled, mut ack, mut song): (bool, Option<Instant>, Instant, Instant, Instant) = (false, None, Instant::now(), Instant::now(), Instant::now());
    let mut genres: Vec<(i32, i32)> = vec![];
    let mut files: (VecDeque<i64>, usize, usize, Instant) = (VecDeque::new(), 0, 0, Instant::now());
    let mut greeted = false;
    let past = |t: Instant, s: f32| t.elapsed().as_secs_f32() > s;
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(c) => {
                let key = match &c {
                    Cmd::Open(k) | Cmd::Send(k, _) => Some(*k),
                    Cmd::Join(c) => Some(Room::Ch(*c)),
                    _ => None,
                };
                let r = match c {
                    Cmd::Open(k) => n.enter(k),
                    Cmd::Join(c) => n.enter(Room::Ch(c)),
                    Cmd::Send(k, t) => {
                        let r = n.post(k, &t).map_err(|e| e.to_string());
                        if let (Ok(m), Some(id)) = (&r, n.ids.get(&k).copied()) {
                            n.note(id, std::slice::from_ref(m));
                        }
                        n.say(Ev::Sent(k, r));
                        Ok(())
                    }
                    Cmd::Leave(c) => {
                        n.joined.retain(|x| *x != c);
                        n.open = n.open.filter(|k| *k != Room::Ch(c));
                        n.api.call("DELETE", &format!("chat/channels/{c}/users/{}", n.me), Value::Null).map(|_| ())
                    }
                    Cmd::Refresh => {
                        people = None;
                        Ok(())
                    }
                    Cmd::Shut => {
                        n.open = None;
                        Ok(())
                    }
                    Cmd::Replays => {
                        match n.mine() {
                            Ok(l) => {
                                files = (l.into(), 0, 0, Instant::now() - Duration::from_secs(9));
                                files.2 = files.0.len();
                                n.say(Ev::Got(0, files.2, files.2 == 0));
                            }
                            Err(e) => {
                                n.say(Ev::Got(0, 0, true));
                                n.say(Ev::Note(e.to_string()));
                            }
                        }
                        Ok(())
                    }
                    Cmd::Lookup(m) => {
                        if n.lookup(&m).is_err() {
                            n.say(Ev::Note("osu! no longer has this version of the map".into()));
                        }
                        Ok(())
                    }
                    Cmd::Genres(l) => {
                        genres = l;
                        Ok(())
                    }
                };
                if let Err(e) = r {
                    n.say(Ev::Fail(key, e.to_string()));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return,
        }
        // The website strictly limits replay downloads: one in seven seconds.
        if past(files.3, 7.)
            && let Some(id) = files.0.pop_front() {
                files.3 = Instant::now();
                match n.fetch(id) {
                    Ok(()) => files.1 += 1,
                    Err(e) if e.to_string().contains("429") => {
                        files.0.push_front(id);
                        files.3 = Instant::now() + Duration::from_secs(50);
                    }
                    Err(e) => config::log(&format!("Replay {id}: {e}")),
                }
                n.say(Ev::Got(files.1, files.2, files.0.is_empty()));
            }
        if n.open.is_none() && files.0.is_empty() && past(song, 1.5)
            && !genres.is_empty() {
                song = Instant::now();
                match crate::genre::fetch(&mut n.api, &genres) {
                    Ok(l) => {
                        genres.drain(..l.len());
                        n.say(Ev::Genre(l));
                    }
                    Err(_) => song = Instant::now() + Duration::from_secs(30),
                }
            }
        if !social {
            continue;
        }
        if people.is_none_or(|t| past(t, 60.)) {
            let first = !greeted;
            people = Some(Instant::now());
            let r = (|| {
                if first {
                    let v = n.api.get("me/osu")?;
                    n.me = v["id"].as_i64().unwrap_or(0);
                    n.say(Ev::Me(n.me));
                    let mut y: HashMap<i32, u32> = HashMap::new();
                    for m in v["monthly_playcounts"].as_array().into_iter().flatten() {
                        if let Some(k) = m["start_date"].as_str().and_then(|d| d.get(0..4)?.parse().ok()) {
                            *y.entry(k).or_default() += m["count"].as_u64().unwrap_or(0) as u32;
                        }
                    }
                    n.say(Ev::Years(y));
                }
                n.people()?;
                if first {
                    greeted = true;
                    n.channels()?;
                    if let Err(e) = n.missed() {
                        config::log(&format!("Missed messages: {e}"));
                    }
                }
                anyhow::Ok(())
            })();
            if let Err(e) = r {
                n.say(Ev::Fail(None, e.to_string()));
            }
        }
        if ws.is_none() && n.me != 0 {
            let ((a, b), (c, d), (e, g), s) = (mpsc::channel(), mpsc::channel(), mpsc::channel(), stop.clone());
            std::thread::spawn(move || live(b, c, e, s));
            ws = Some((a, d, g));
        }
        if let Some((token, ask, rx)) = &ws {
            if ask.try_recv().is_ok() {
                let _ = token.send(n.api.access().unwrap_or_default());
            }
            let got: Vec<_> = rx.try_iter().collect();
            for e in got {
                match e {
                    Ok(v) if v["event"] == "chat.message.new" => n.incoming(&v["data"]),
                    Ok(_) => {}
                    Err(l) => {
                        on = l;
                        n.say(Ev::Live(l));
                    }
                }
            }
        }
        if past(polled, if on { 30. } else { 4. }) {
            polled = Instant::now();
            let _ = n.poll();
        }
        if !n.joined.is_empty() && past(ack, 30.) {
            ack = Instant::now();
            let _ = n.api.call("POST", "chat/ack", json!({}));
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Friends,
    Channels,
}
#[derive(Default, Clone, PartialEq)]
struct Who {
    refresh: bool,
    scope: String,
}
pub struct Social {
    tx: Option<mpsc::Sender<Cmd>>,
    rx: Option<mpsc::Receiver<Ev>>,
    stop: Arc<AtomicBool>,
    who: Who,
    social: bool,
    me: i64,
    people: Option<Vec<Person>>,
    channels: Vec<Channel>,
    chats: HashMap<Room, Chat>,
    order: Vec<Room>,
    cur: Option<Room>,
    tab: Tab,
    find: String,
    live: bool,
    error: Option<String>,
    focus: bool,
    pub genres: HashMap<i32, u8>,
    asked: usize,
    pub years: HashMap<i32, u32>,
    pub got: Option<(usize, usize)>,
    pub found: Option<(crate::web::Set, i32)>,
    loads: Loads,
    /// Replays that friends have just sent. The launcher asks about them one by one.
    offers: VecDeque<Offer>,
    /// Messages that the player has not seen yet, for notifications.
    pub pings: Vec<Ping>,
    /// The last message that had a notification. After a restart nobody needs the same card again.
    told: i64,
    /// The player wants to watch this replay.
    pub watch: Option<std::path::PathBuf>,
}
/// A private message that came while nobody was looking.
pub struct Ping {
    pub room: Room,
    pub name: String,
    pub pic: String,
    pub text: String,
}
impl Ping {
    /// The next notification: the oldest message, and with it all from the same player.
    pub fn next(l: &mut Vec<Ping>) -> Option<Ping> {
        let room = l.first()?.room;
        let (mut out, rest): (Vec<Ping>, Vec<Ping>) = std::mem::take(l).into_iter().partition(|p| p.room == room);
        *l = rest;
        let text = out.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n");
        Some(Ping { text, ..out.pop()? })
    }
}
struct Offer {
    from: i64,
    name: String,
    what: String,
    code: Code,
}
/// Codes that the player has already been asked about.
const ASKED: &str = "replay-offers.json";
impl Social {
    pub fn new() -> Self {
        Self { tx: None, rx: None, stop: Default::default(), who: Who::default(), social: false, me: 0, people: None, channels: vec![], chats: HashMap::new(), order: vec![], cur: None, tab: Tab::Friends, find: String::new(), live: false, error: None, focus: false, genres: crate::genre::load(), asked: 0, years: HashMap::new(), got: None, found: None, loads: Loads::default(), offers: VecDeque::new(), pings: vec![], told: config::load("told.json"), watch: None }
    }
    /// Made-up friends for pictures of the pages.
    #[cfg(feature = "demo")]
    pub fn pretend(&mut self, n: usize) {
        let name = |i: usize| ["Mira", "kestrel_", "Nordlys", "Tobi", "paperboat", "Yuna", "Ostrich", "lowfreq", "Ash", "Quill"][i % 10].to_owned();
        self.people = Some((0..n).map(|i| Person { id: i as i64 + 1, name: name(i), online: i * 3 < n * 2, last: Some(unix() - 4000), avatar: String::new(), country: String::new(), pp: 7000., rank: 1800 * (i as i64 * 7 + 3) }).collect());
        self.social = true;
    }
    pub fn poll(&mut self, ctx: &egui::Context, auth: &Auth, visible: bool) -> Option<String> {
        let who = Who { refresh: !auth.refresh.is_empty(), scope: auth.scope.clone() };
        if who != self.who {
            self.stop.store(true, Ordering::Relaxed);
            let genres = std::mem::take(&mut self.genres);
            *self = Self { who: who.clone(), genres, ..Self::new() };
            if who.refresh {
                let ((tx, r), (t, rx), ctx, a, s) = (mpsc::channel(), mpsc::channel(), ctx.clone(), auth.clone(), self.stop.clone());
                self.social = Api::new(Http::new(), auth.clone()).social();
                std::thread::spawn(move || work(a, r, t, Box::new(move || ctx.request_repaint()), s));
                (self.tx, self.rx) = (Some(tx), Some(rx));
            }
        }
        if visible && let Some(c) = self.cur.and_then(|k| self.chats.get_mut(&k)) {
            c.unread = 0;
        }
        let mut note = None;
        let evs: Vec<Ev> = self.rx.iter().flat_map(|r| r.try_iter()).collect();
        for e in evs {
            match e {
                Ev::Me(i) => self.me = i,
                Ev::Years(y) => self.years = y,
                Ev::Note(t) => note = Some(t),
                Ev::Found(s, m) => self.found = Some((*s, m)),
                Ev::Got(n, all, end) => {
                    self.got = (!end).then_some((n, all));
                    if end {
                        note = Some(if all == 0 { "No new replays on osu!".into() } else { format!("Downloaded {n} of {all} replays") });
                    }
                }
                Ev::People(mut l) => {
                    l.sort_by(|a, b| b.online.cmp(&a.online).then(if a.online { std::cmp::Ordering::Equal } else { b.last.cmp(&a.last) }).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
                    (self.people, self.error) = (Some(l), None);
                }
                Ev::Channels(l) => self.channels = l,
                Ev::Msgs(k, info, l, now) => {
                    let mine = self.me;
                    let seen = visible && self.cur == Some(k);
                    let friend = |id: i64| self.people.iter().flatten().any(|p| p.id == id);
                    if let Room::Pm(u) = k && now && !seen && friend(u) {
                        let old: Vec<String> = config::load(ASKED);
                        for m in l.iter().filter(|m| m.from == u) {
                            if let Some((what, code)) = Code::find(&m.text) && !old.contains(&code.key()) && !self.offers.iter().any(|o| o.code == code) {
                                self.offers.push_back(Offer { from: u, name: m.name.clone(), what: what.trim_start_matches("Replay: ").to_owned(), code });
                            }
                        }
                    }
                    let (mut pings, mut told) = (vec![], 0);
                    let c = Self::chat_in(&mut self.order, &mut self.chats, k);
                    if let Some((n, a, lim)) = info {
                        (c.name, c.avatar, c.limit) = (n, a, lim);
                    }
                    (c.loaded, c.error) = (c.loaded || !now, None);
                    let mut last = None;
                    for m in l {
                        if !c.msgs.iter().any(|x| x.id == m.id) {
                            if now && !seen && m.from != mine && matches!(k, Room::Pm(_)) && m.id > self.told {
                                told = told.max(m.id);
                                let text = Code::find(&m.text).map_or_else(|| m.text.clone(), |(what, _)| format!("Sent you a replay: {}", what.trim_start_matches("Replay: ")));
                                pings.push(Ping { room: k, name: m.name.clone(), pic: String::new(), text });
                            }
                            last = Some(m.clone());
                            c.msgs.push(m);
                        }
                    }
                    c.msgs.sort_by_key(|m| m.id);
                    let extra = c.msgs.len().saturating_sub(300);
                    c.msgs.drain(..extra);
                    c.unread += last.is_some_and(|m| now && m.from != mine && !seen) as u32;
                    if told > 0 {
                        self.told = told;
                        config::save("told.json", &told);
                    }
                    for mut p in pings {
                        // The message itself comes without the picture.
                        let friend = self.people.iter().flatten().find(|f| k == Room::Pm(f.id)).map(|f| f.avatar.clone());
                        p.pic = friend.or_else(|| self.chats.get(&k).map(|c| c.avatar.clone())).unwrap_or_default();
                        self.pings.push(p);
                    }
                }
                Ev::Sent(k, r) => {
                    let c = self.chat(k);
                    c.sending = false;
                    match r {
                        Ok(m) => {
                            c.draft.clear();
                            c.error = None;
                            if !c.msgs.iter().any(|x| x.id == m.id) {
                                c.msgs.push(m);
                            }
                            self.focus = true;
                        }
                        Err(e) => c.error = Some(e),
                    }
                }
                Ev::Fail(Some(k), e) => {
                    let c = self.chat(k);
                    (c.error, c.loaded, c.sending) = (Some(e), true, false);
                }
                Ev::Fail(None, e) => self.error = Some(e),
                Ev::Live(l) => self.live = l,
                Ev::Genre(l) => {
                    self.genres.extend(l);
                    crate::genre::save(&self.genres);
                }
            }
        }
        note
    }
    pub fn want_genres(&mut self, sets: impl Iterator<Item = (i32, i32)>) {
        let l: Vec<(i32, i32)> = sets.filter(|s| s.0 > 0 && s.1 > 0 && !self.genres.contains_key(&s.0)).collect();
        if let Some(tx) = self.tx.as_ref().filter(|_| !l.is_empty() && self.asked != l.len()) {
            self.asked = l.len();
            let _ = tx.send(Cmd::Genres(l));
        }
    }
    pub fn online(&self) -> bool {
        self.tx.is_some()
    }
    pub fn fetch_replays(&mut self) {
        self.got = Some((0, 0));
        self.send(Cmd::Replays);
    }
    pub fn lookup(&self, md5: &str) {
        self.send(Cmd::Lookup(md5.to_owned()));
    }
    pub fn genre_count(&self) -> usize {
        self.genres.len()
    }
    pub fn unread(&self) -> u32 {
        self.chats.iter().filter(|c| matches!(c.0, Room::Pm(_))).map(|c| c.1.unread).sum()
    }
    fn chat(&mut self, k: Room) -> &mut Chat {
        Self::chat_in(&mut self.order, &mut self.chats, k)
    }
    fn chat_in<'a>(order: &mut Vec<Room>, chats: &'a mut HashMap<Room, Chat>, k: Room) -> &'a mut Chat {
        if !order.contains(&k) {
            order.push(k);
        }
        chats.entry(k).or_insert_with(|| Chat { limit: 450, ..Default::default() })
    }
    fn send(&self, c: Cmd) {
        if let Some(t) = &self.tx {
            let _ = t.send(c);
        }
    }
    fn pick(&mut self, k: Room, name: &str, pic: &str) {
        let c = self.chat(k);
        if c.name.is_empty() {
            (c.name, c.avatar) = (name.into(), pic.into());
        }
        c.unread = 0;
        self.cur = Some(k);
        self.focus = true;
        self.send(if let Room::Ch(c) = k { Cmd::Join(c) } else { Cmd::Open(k) });
    }
    /// Opens the chat with a player.
    pub fn open_chat(&mut self, k: Room, name: &str) {
        self.tab = Tab::Friends;
        self.pick(k, name, "");
    }
    pub fn leave(&mut self) {
        if self.cur.take().is_some() {
            self.send(Cmd::Shut);
        }
    }

    pub fn show(&mut self, ui: &mut Ui, images: &mut Images, set: &mut crate::setup::Setup) {
        ui.spacing_mut().interact_size.y = 32.;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Friends").font(bold(25.)));
            if self.social {
                ui.add_space(6.);
                let n = self.people.as_ref().map_or(0, |p| p.iter().filter(|p| p.online).count());
                ui.label(RichText::new(format!("{n} online")).color(if n > 0 { c::green() } else { c::dim() }));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(10.);
                    if ui.button("Refresh").clicked() {
                        self.send(Cmd::Refresh);
                    }
                    ui.label(RichText::new(if self.live { "Chat is live" } else { "Connecting to chat…" }).color(c::dim()));
                });
            }
        });
        if !self.social {
            ui.add_space(8.);
            let old = self.who.refresh;
            let t = if old { "Friends and chat need new permissions. Sign in again." } else { "Sign in to osu! on the Settings page to see friends and chat." };
            ui.scope(|ui| {
                ui.set_max_width(560.);
                ui.label(RichText::new(t).size(15.));
                ui.label(RichText::new("osu! gives chat only to an OAuth application of your own account, as in the guide in Settings.").color(c::dim()));
            });
            ui.add_space(6.);
            if set.signing() {
                ui.label(RichText::new("Waiting for confirmation in the browser…").color(c::dim()));
            } else if old && crate::ui::main_button(ui, "Sign in again", true) {
                set.renew(ui.ctx());
            }
            if let Some(e) = &set.error {
                ui.label(RichText::new(e).color(c::red()));
            }
            return;
        }
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).color(c::red()));
        }
        ui.add_space(4.);
        let area = ui.available_rect_before_wrap();
        let left = Rect::from_min_max(area.min, pos2(area.min.x + 296., area.max.y - 12.));
        let right = Rect::from_min_max(pos2(left.max.x + 16., area.min.y), pos2(area.max.x - 10., area.max.y - 12.));
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| self.list(ui, images));
        ui.painter().rect_filled(right, 10., c::panel());
        match self.cur {
            Some(k) => {
                ui.scope_builder(egui::UiBuilder::new().max_rect(right.shrink2(vec2(16., 12.))), |ui| self.talk(ui, images, k));
            }
            None => {
                ui.painter().text(right.center(), Align2::CENTER_CENTER, "Choose a friend or a channel", FontId::proportional(15.), c::dim());
            }
        }
    }
    fn list(&mut self, ui: &mut Ui, images: &mut Images) {
        ui.horizontal(|ui| seg(ui, &mut self.tab, &[(Tab::Friends, "Friends"), (Tab::Channels, "Channels")]));
        ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("Find").desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 6)));
        ui.add_space(4.);
        let q = self.find.trim().to_lowercase();
        let now = unix();
        let mut hit = None;
        crate::theme::finger(egui::ScrollArea::vertical()).auto_shrink(false).id_salt(self.tab as u8).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.;
            if self.tab == Tab::Channels {
                for c in self.channels.iter().filter(|c| c.name.to_lowercase().contains(&q)) {
                    let k = Room::Ch(c.id);
                    let r = row(ui, images, self.cur == Some(k), None, &c.name, "", &format!("{} people", spaced(c.users as i32)), c::dim(), self.chats.get(&k).map_or(0, |c| c.unread));
                    if r.on_hover_text(&c.about).clicked() {
                        hit = Some((k, c.name.clone(), String::new()));
                    }
                }
                return;
            }
            let l = self.people.as_deref();
            for k in &self.order {
                let (Room::Pm(u), Some(c)) = (k, self.chats.get(k)) else { continue };
                if l.is_some_and(|l| l.iter().all(|p| p.id != *u)) && c.name.to_lowercase().contains(&q) && row(ui, images, self.cur == Some(*k), None, &c.name, &c.avatar, "Not in your friends", c::dim(), c.unread).clicked() {
                    hit = Some((*k, c.name.clone(), c.avatar.clone()));
                }
            }
            let Some(l) = l else {
                ui.label(RichText::new("Loading…").color(c::dim()));
                return;
            };
            if l.is_empty() {
                ui.label(RichText::new("No friends yet. Add them on the osu! website.").color(c::dim()));
            }
            let mut v: Vec<(&Person, u32)> = l.iter().filter(|p| p.name.to_lowercase().contains(&q)).map(|p| (p, self.chats.get(&Room::Pm(p.id)).map_or(0, |c| c.unread))).collect();
            v.sort_by_key(|p| p.1 == 0);
            let mut part = None;
            for (p, unread) in v {
                let kind = if unread > 0 { 0 } else { 2 - p.online as u8 };
                if part.replace(kind) != Some(kind) {
                    ui.add_space(3.);
                    ui.label(RichText::new(["New messages", "Online", "Offline"][kind as usize]).font(bold(13.)).color(c::dim()));
                }
                let k = Room::Pm(p.id);
                let sub = if p.online { "Online".to_owned() } else { p.last.map_or("Offline".into(), |t| ago(now - t)) };
                if row(ui, images, self.cur == Some(k), Some(p.online), &p.name, &p.avatar, &sub, if p.online { c::green() } else { c::dim() }, unread).clicked() {
                    hit = Some((k, p.name.clone(), p.avatar.clone()));
                }
            }
        });
        if let Some((k, n, a)) = hit {
            self.pick(k, &n, &a);
        }
    }
    /// Friends who are online now, for the Home page. Returns true to open the Friends page, false to open Settings.
    pub fn now(&mut self, ui: &mut Ui, images: &mut Images) -> Option<bool> {
        let n = self.people.as_ref().map_or(0, |p| p.iter().filter(|p| p.online).count());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Friends online").font(bold(16.)));
            if self.people.is_some() {
                ui.label(RichText::new(n.to_string()).font(num(16.)).color(if n > 0 { c::green() } else { c::dim() }));
            }
        });
        ui.add_space(4.);
        let mut say = |t: &str, b: &str| {
            ui.label(RichText::new(t).color(c::dim()));
            ui.add_space(4.);
            !b.is_empty() && ui.button(b).clicked()
        };
        if !self.social {
            return say("Sign in to osu! to see your friends here.", "Set up sign-in").then_some(self.who.refresh);
        }
        let Some(l) = &self.people else {
            say(self.error.as_deref().unwrap_or("Loading…"), "");
            return None;
        };
        if n == 0 {
            return say("Nobody is online right now.", "All friends").then_some(true);
        }
        let mut hit = None;
        crate::theme::finger(egui::ScrollArea::vertical()).id_salt("now").auto_shrink(false).show(ui, |ui| {
            for p in l.iter().filter(|p| p.online) {
                let k = Room::Pm(p.id);
                let unread = self.chats.get(&k).map_or(0, |c| c.unread);
                let sub = if p.rank > 0 { format!("#{}", crate::ui::spaced(p.rank as i32)) } else { "Online".into() };
                if row(ui, images, false, Some(true), &p.name, &p.avatar, &sub, c::dim(), unread).on_hover_text("Open the chat").clicked() {
                    hit = Some((k, p.name.clone(), p.avatar.clone()));
                }
            }
        });
        if let Some((k, n, a)) = &hit {
            self.tab = Tab::Friends;
            self.pick(*k, n, a);
        }
        hit.map(|_| true)
    }
    /// A window about a replay from a friend. False: there is nothing to ask.
    pub fn offer(&mut self, ctx: &egui::Context, window: impl Fn(&str) -> egui::Modal) -> bool {
        let Some(o) = self.offers.front() else { return false };
        let mut close = false;
        let out = window("offer").show(ctx, |ui| {
            ui.set_width(400.);
            ui.label(RichText::new(format!("{} sent you a replay", o.name)).font(bold(19.)));
            ui.add_space(2.);
            ui.label(&o.what);
            ui.add_space(10.);
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 34.;
                if let Some(f) = buttons(ui, &mut self.loads, &o.code, o.from, true) {
                    (self.watch, close) = (Some(f), true);
                }
                if ui.button(if self.loads.state(&o.code).is_some() { "Close" } else { "Not now" }).clicked() {
                    close = true;
                }
            });
            ui.add_space(6.);
            ui.label(RichText::new("It also stays in your chat, on the Friends page.").size(12.5).color(c::dim()));
        });
        if close || out.should_close() {
            let mut l: Vec<String> = config::load(ASKED);
            l.push(o.code.key());
            let extra = l.len().saturating_sub(200);
            l.drain(..extra);
            config::save(ASKED, &l);
            self.offers.pop_front();
        }
        true
    }
    fn talk(&mut self, ui: &mut Ui, images: &mut Images, k: Room) {
        let me = self.me;
        let who = if let Room::Pm(u) = k { self.people.iter().flatten().find(|p| p.id == u).cloned() } else { None };
        let about = if let Room::Ch(c) = k { self.channels.iter().find(|x| x.id == c).map(|c| c.about.clone()) } else { None };
        let focus = std::mem::take(&mut self.focus);
        let mut cmd = None;
        let (loads, mut watch) = (&mut self.loads, None);
        let Some(c) = self.chats.get_mut(&k) else { return };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
        let mut x = r.min.x;
        if let Room::Pm(_) = k {
            face(ui, images, Rect::from_min_size(r.min, Vec2::splat(42.)), &c.name, &c.avatar);
            x += 54.;
        }
        cut(ui, &c.name, bold(18.), c::text(), pos2(x, r.min.y), r.width() - 230.);
        let sub = match (&who, about) {
            (Some(p), _) => {
                let mut t = vec![if p.online { "Online".to_owned() } else { p.last.map_or("Offline".into(), |t| ago(unix() - t)) }];
                if p.rank > 0 {
                    t.push(format!("#{}", spaced(p.rank as i32)));
                }
                if p.pp > 0. {
                    t.push(format!("{} pp", spaced(p.pp as i32)));
                }
                t.push(p.country.clone());
                t.join("   ")
            }
            (None, a) => a.unwrap_or_default(),
        };
        cut(ui, &sub, FontId::proportional(13.5), if who.as_ref().is_some_and(|p| p.online) { c::green() } else { c::dim() }, pos2(x, r.min.y + 24.), r.width() - 230.);
        let b = Rect::from_min_size(pos2(r.max.x - 80., r.min.y + 5.), vec2(80., 32.));
        match k {
            Room::Pm(u) => {
                if ui.put(b, egui::Button::new("Profile")).clicked() {
                    win::open(format!("https://osu.ppy.sh/users/{u}"));
                }
            }
            Room::Ch(i) => {
                if ui.put(b, egui::Button::new("Leave")).clicked() {
                    cmd = Some(Cmd::Leave(i));
                }
            }
        }
        ui.painter().hline(r.x_range(), r.max.y + 5., Stroke::new(1., c::line()));
        ui.add_space(8.);
        let low = if c.error.is_some() { 66. } else { 44. };
        let area = ui.available_rect_before_wrap();
        let list = Rect::from_min_max(area.min, pos2(area.max.x, area.max.y - low));
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            crate::theme::finger(egui::ScrollArea::vertical()).auto_shrink(false).stick_to_bottom(true).id_salt(("talk", k)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                if !c.loaded {
                    ui.label(RichText::new("Loading…").color(c::dim()));
                } else if c.msgs.is_empty() {
                    ui.label(RichText::new("No messages yet.").color(c::dim()));
                }
                let zone = win::zone();
                let mut last: Option<&Msg> = None;
                for m in &c.msgs {
                    let day = |t: i64| (t + zone).div_euclid(86400);
                    if last.is_none_or(|l| day(l.at) != day(m.at)) {
                        ui.add_space(6.);
                        ui.vertical_centered(|ui| ui.label(RichText::new(if day(m.at) == day(unix()) { "Today".into() } else { crate::launcher::date(m.at + zone) }).size(12.5).color(c::dim())));
                        last = None;
                    }
                    let first = last.is_none_or(|l| l.from != m.from || m.at - l.at > 300);
                    if first {
                        ui.add_space(6.);
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.), Sense::hover());
                        face(ui, images, Rect::from_min_size(r.min, Vec2::splat(32.)), &m.name, &m.avatar);
                        let w = cut(ui, &m.name, bold(14.), if m.from == me { c::accent() } else { c::blue() }, r.min + vec2(38., 0.), 260.);
                        let s = (m.at + zone).rem_euclid(86400);
                        ui.painter().text(r.min + vec2(46. + w, 2.), Align2::LEFT_TOP, format!("{}:{:02}", s / 3600, s / 60 % 60), num(12.), c::dim());
                    }
                    ui.horizontal_top(|ui| {
                        ui.add_space(38. - ui.spacing().item_spacing.x);
                        ui.vertical(|ui| match Code::find(&m.text) {
                            Some((what, code)) => watch = card(ui, loads, what, &code, m, m.from == me).or(watch.take()),
                            None => line(ui, m),
                        });
                    });
                    last = Some(m);
                }
                ui.add_space(4.);
            });
        });
        let b = Rect::from_min_max(pos2(area.min.x, area.max.y - 36.), pos2(area.max.x - 84., area.max.y));
        if let Some(e) = &c.error {
            cut(ui, e, FontId::proportional(13.), c::red(), pos2(area.min.x, area.max.y - 58.), area.width());
        }
        let e = ui.put(b, egui::TextEdit::singleline(&mut c.draft).hint_text(format!("Message {}", c.name)).char_limit(c.limit.max(1)).margin(egui::Margin::symmetric(10, 8)).interactive(!c.sending));
        if focus {
            e.request_focus();
        }
        let s = Rect::from_min_max(pos2(area.max.x - 76., area.max.y - 36.), area.max);
        let ready = !c.sending && !c.draft.trim().is_empty();
        let go = ui.add_enabled_ui(ready, |ui| ui.put(s, egui::Button::new(RichText::new(if c.sending { "…" } else { "Send" }).font(bold(14.)).color(c::on_accent())).fill(c::accent()))).inner.clicked();
        if ready && (go || (e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))) {
            c.sending = true;
            cmd = Some(Cmd::Send(k, c.draft.trim().to_owned()));
        }
        self.watch = watch.or(self.watch.take());
        if let Some(x) = cmd {
            if matches!(x, Cmd::Leave(_)) {
                self.cur = None;
                self.chats.remove(&k);
                self.order.retain(|o| *o != k);
            }
            self.send(x);
        }
    }
}
pub fn ago(s: i64) -> String {
    let n = |v: i64, w: &str| format!("Seen {v} {w}{} ago", if v == 1 { "" } else { "s" });
    match s.max(0) {
        s if s < 3600 => n((s / 60).max(1), "minute"),
        s if s < 86400 => n(s / 3600, "hour"),
        s => n(s / 86400, "day"),
    }
}
pub fn face(ui: &Ui, images: &mut Images, r: Rect, name: &str, url: &str) {
    let h = r.width() / 2.;
    ui.painter().circle_filled(r.center(), h, c::hover());
    let img = if url.is_empty() { None } else { images.get(&format!("face{url}"), || Job::avatar(url)) };
    match img {
        Some(t) => images::paint(ui, &t, r, h, Color32::WHITE),
        None => _ = ui.painter().text(r.center(), Align2::CENTER_CENTER, name.chars().find(|c| c.is_alphanumeric()).map_or("?".into(), |c| c.to_uppercase().to_string()), bold(h * 0.9), c::dim()),
    }
}
#[allow(clippy::too_many_arguments)]
fn row(ui: &mut Ui, images: &mut Images, on: bool, dot: Option<bool>, name: &str, pic: &str, sub: &str, col: Color32, unread: u32) -> egui::Response {
    let (r, e) = ui.allocate_exact_size(vec2(ui.available_width() - 8., 50.), Sense::click());
    if !ui.is_rect_visible(r) {
        return e;
    }
    ui.painter().rect_filled(r, 7., if on || e.hovered() { c::hover() } else { c::raise() });
    if on {
        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0., 9.), vec2(3., 32.)), 1.5, c::accent());
    }
    let mut x = r.min.x + 12.;
    if !name.starts_with('#') {
        let f = Rect::from_min_size(pos2(x, r.min.y + 7.), Vec2::splat(36.));
        face(ui, images, f, name, pic);
        if dot == Some(true) {
            ui.painter().circle(f.right_bottom() - vec2(5., 5.), 5.5, c::green(), Stroke::new(2., c::raise()));
        }
        x += 48.;
    }
    let w = r.max.x - x - if unread > 0 { 44. } else { 10. };
    cut(ui, name, bold(14.), c::text(), pos2(x, r.min.y + 7.), w);
    cut(ui, sub, FontId::proportional(12.5), col, pos2(x, r.min.y + 26.), w);
    if unread > 0 {
        let c = pos2(r.max.x - 20., r.center().y);
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(24., 20.)), 10., c::accent());
        ui.painter().text(c, Align2::CENTER_CENTER, if unread > 99 { "99+".into() } else { unread.to_string() }, bold(12.), c::on_accent());
    }
    e.on_hover_cursor(egui::CursorIcon::PointingHand)
}
#[derive(Debug, PartialEq)]
enum Bit {
    Text(String),
    Link(String, String),
}
fn bits(t: &str) -> Vec<Bit> {
    let web = |s: &str| s.starts_with("https://") || s.starts_with("http://");
    let mut out = vec![];
    let mut plain = String::new();
    let mut rest = t;
    while !rest.is_empty() {
        if let Some(b) = rest.strip_prefix('[').filter(|b| web(b))
            && let Some((url, name, tail)) = b.find(']').and_then(|e| b[..e].split_once(' ').map(|(u, n)| (u, n, &b[e + 1..]))) {
                if !plain.is_empty() {
                    out.push(Bit::Text(std::mem::take(&mut plain)));
                }
                out.push(Bit::Link(name.to_owned(), url.to_owned()));
                rest = tail;
                continue;
            }
        if web(rest) {
            let e = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let u = rest[..e].trim_end_matches([')', ']', ',', '.', '!', '?']);
            if !plain.is_empty() {
                out.push(Bit::Text(std::mem::take(&mut plain)));
            }
            out.push(Bit::Link(u.to_owned(), u.to_owned()));
            rest = &rest[u.len()..];
            continue;
        }
        let c = rest.chars().next().unwrap();
        plain.push(c);
        rest = &rest[c.len_utf8()..];
    }
    if !plain.is_empty() {
        out.push(Bit::Text(plain));
    }
    out
}
/// A message with the code of a replay.
fn card(ui: &mut Ui, loads: &mut Loads, what: &str, code: &Code, m: &Msg, mine: bool) -> Option<std::path::PathBuf> {
    let mut out = None;
    ui.add_space(3.);
    egui::Frame::new().fill(c::raise()).corner_radius(8.).inner_margin(egui::Margin::symmetric(12, 9)).show(ui, |ui| {
        ui.set_max_width(460.);
        // The card has the color of a normal button.
        ui.visuals_mut().widgets.inactive.weak_bg_fill = c::line();
        ui.label(RichText::new(if mine { "You sent a replay" } else { "Replay" }).font(bold(12.5)).color(c::accent()));
        let what = what.trim_start_matches("Replay: ");
        if !what.is_empty() {
            ui.label(what);
        }
        ui.add_space(3.);
        if mine {
            let left = crate::share::DAYS as i64 - (unix() - m.at) / 86400;
            let how = if crate::cloud::kept(&code.key()) { "" } else { " while your HUD runs" };
            let t = if left > 0 { format!("Your friend can download it{how}, {left} more day{}.", if left == 1 { "" } else { "s" }) } else { "It is no longer shared.".into() };
            ui.label(RichText::new(t).size(12.5).color(c::dim()));
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().interact_size.y = 30.;
                out = buttons(ui, loads, code, m.from, false);
            });
        }
    });
    ui.add_space(3.);
    out
}
/// Download, then watch. Gives the file to watch.
fn buttons(ui: &mut Ui, loads: &mut Loads, code: &Code, from: i64, big: bool) -> Option<std::path::PathBuf> {
    let go = |ui: &mut Ui, t: &str| if big { crate::ui::main_button(ui, t, true) } else { ui.add(egui::Button::new(RichText::new(t).font(bold(14.)).color(c::on_accent())).fill(c::accent())).clicked() };
    let mut start = false;
    match loads.state(code) {
        None => start = go(ui, "Download"),
        Some(s @ (State::Calling | State::Working)) => {
            ui.spinner();
            ui.label(RichText::new(if s == State::Working { "Downloading…" } else { "Looking for the replay…" }).color(c::dim()));
        }
        Some(State::Gone) => _ = ui.label(RichText::new("This replay is no longer shared").color(c::dim())),
        Some(State::Waiting) => {
            ui.label(RichText::new("Your friend's HUD is off. Waiting for it…").color(c::amber()));
            if ui.button("Stop").clicked() {
                loads.stop(code);
            }
        }
        Some(State::Done(f)) => {
            if go(ui, "Watch") {
                return Some(f);
            }
            if ui.button("Folder").clicked() {
                win::reveal(&f);
            }
        }
        Some(State::Failed(e)) => {
            ui.label(RichText::new(e).color(c::red()));
            start = ui.button("Try again").clicked();
        }
    }
    if start {
        let ctx = ui.ctx().clone();
        loads.start(code, from, move || ctx.request_repaint());
    }
    None
}
fn line(ui: &mut Ui, m: &Msg) {
    let col = if m.action { c::amber() } else { c::text() };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.spacing_mut().interact_size.y = 0.;
        if m.action {
            ui.label(RichText::new(format!("{} ", m.name)).color(col));
        }
        for b in bits(&m.text) {
            match b {
                Bit::Text(t) => _ = ui.label(RichText::new(t).color(col)),
                Bit::Link(n, u) => {
                    if ui.link(RichText::new(n).color(c::blue())).on_hover_text(&u).clicked() {
                        win::open(u);
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links() {
        let l = |n: &str, u: &str| Bit::Link(n.into(), u.into());
        let t = |s: &str| Bit::Text(s.into());
        assert_eq!(bits("is listening to [https://osu.ppy.sh/b/1 A - B [x]"), [t("is listening to "), l("A - B [x", "https://osu.ppy.sh/b/1")]);
        assert_eq!(bits("смотри https://osu.ppy.sh/s/5, ок"), [t("смотри "), l("https://osu.ppy.sh/s/5", "https://osu.ppy.sh/s/5"), t(", ок")]);
        assert_eq!(bits("[x] file:///c"), [t("[x] file:///c")], "other schemes are not links");
    }
    #[test]
    fn parse() {
        assert_eq!(time("2026-12-29T01:02:03+00:00"), Some(20816 * 86400 + 3723));
        let p = person(&json!({"id": 5, "username": "x", "is_online": true, "avatar_url": "https://evil.example/a.png", "statistics": {"pp": 10.5, "global_rank": 7}})).unwrap();
        assert_eq!((p.avatar.as_str(), p.rank, p.online, p.last), ("", 7, true, None));
        let m = msg(&json!({"message_id": 1, "sender_id": 5, "content": "hi", "timestamp": "2026-12-29T00:00:00Z"}), &[json!({"id": 5, "username": "x"})]).unwrap();
        assert_eq!((m.name.as_str(), m.at), ("x", 20816 * 86400));
    }
}
#[cfg(test)]
#[test]
fn notifications() {
    let p = |u: i64, t: &str| Ping { room: Room::Pm(u), name: format!("player {u}"), pic: String::new(), text: t.into() };
    let mut l = vec![p(2, "hi"), p(3, "one"), p(2, "are you there?")];
    let a = Ping::next(&mut l).unwrap();
    assert_eq!((a.room, a.name.as_str(), a.text.as_str()), (Room::Pm(2), "player 2", "hi\nare you there?"));
    assert_eq!(Ping::next(&mut l).map(|p| p.text), Some("one".into()));
    assert!(Ping::next(&mut l).is_none());
}
