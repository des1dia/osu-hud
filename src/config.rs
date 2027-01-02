//! Settings, window layout and tokens on disk.
use anyhow::Result;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::BTreeMap, fs, path::PathBuf};

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("HUD_DATA").map(PathBuf::from);
    base.unwrap_or_else(|| std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into()).join("osu-hud-rs"))
}
pub fn downloads_dir() -> Option<PathBuf> {
    crate::win::downloads()
}
pub fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    fs::read(data_dir().join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn write(name: &str, data: &[u8]) -> Result<()> {
    let dir = data_dir();
    fs::create_dir_all(&dir)?;
    // The launcher and the overlay may save the same file at the same moment.
    let tmp = dir.join(format!("{name}.{}-{:?}.tmp", std::process::id(), std::thread::current().id()));
    fs::write(&tmp, data)?;
    fs::rename(tmp, dir.join(name))?;
    Ok(())
}
pub fn save<T: Serialize>(name: &str, v: &T) {
    if let Err(e) = serde_json::to_vec(v).map_err(Into::into).and_then(|b| write(name, &b)) {
        log(&format!("{name}: {e}"));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Mode {
    /// Inside the game frame: visible in true fullscreen.
    #[default]
    Inject,
    /// A transparent window above the game.
    Desktop,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Get {
    #[default]
    Auto,
    Browser,
    Direct,
}
/// What the close button of the launcher does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Close {
    #[default]
    Ask,
    Exit,
    Tray,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub vk: u8,
    pub key: String,
}
impl Default for Hotkey {
    fn default() -> Self {
        Self { ctrl: false, shift: true, alt: false, vk: 9, key: "Tab".into() }
    }
}
impl Hotkey {
    pub fn text(&self) -> String {
        let mut p = vec![];
        for (on, n) in [(self.ctrl, "Ctrl"), (self.shift, "Shift"), (self.alt, "Alt")] {
            if on {
                p.push(n);
            }
        }
        p.push(&self.key);
        p.join(" + ")
    }
}
impl Default for Config {
    fn default() -> Self {
        Self { mode: Mode::Inject, get: Get::Auto, hotkey: Hotkey::default(), osu_dir: None, no_hud: false, user: None, slow_jump: false, hidden_players: vec![], autostart: false, ready: false, quit_after: false, size: 1., close: Close::Ask, tray_told: false, pings: true, news: true, later: (String::new(), 0), obs_told: false }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    pub get: Get,
    pub hotkey: Hotkey,
    pub osu_dir: Option<PathBuf>,
    pub no_hud: bool,
    pub user: Option<String>,
    pub slow_jump: bool,
    pub hidden_players: Vec<String>,
    pub autostart: bool,
    pub ready: bool,
    /// Do not open the launcher again when osu! closes.
    pub quit_after: bool,
    /// Interface size of the launcher.
    pub size: f32,
    pub close: Close,
    /// Private messages show a notification while the launcher is in the tray.
    pub pings: bool,
    /// The player has seen where the launcher hides.
    pub tray_told: bool,
    /// Show a window about a new version.
    pub news: bool,
    /// The version the player did not want, and the day. The window comes again the next day.
    pub later: (String, i32),
    /// The player has read how to record with OBS.
    pub obs_told: bool,
}
/// A window is stored as a share of the free space: after a resolution change it stays at its edge.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WinLayout {
    pub fx: f32,
    pub fy: f32,
    pub w: f32,
    pub h: f32,
    pub open: bool,
    pub pin: bool,
    #[serde(default)]
    pub calm: bool,
    pub rolled: bool,
    /// Own background opacity. None — the common one.
    #[serde(default)]
    pub bg: Option<f32>,
    /// Own text size, 1 is normal.
    #[serde(default = "one")]
    pub zoom: f32,
}
fn one() -> f32 {
    1.
}
/// What the pp counter shows besides the pp of the play.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counter {
    pub fc: bool,
    pub ss: bool,
    pub ur: bool,
    pub acc: bool,
    /// 100s and 50s.
    pub hits: bool,
    pub miss: bool,
    /// Before a map: pp for 95, 97, 99 and 100%.
    pub before: [bool; 4],
}
impl Default for Counter {
    fn default() -> Self {
        Self { fc: true, ss: true, ur: true, acc: true, hits: true, miss: true, before: [true, false, false, true] }
    }
}
impl Counter {
    /// The parts of a play, in the order of the switches.
    pub fn parts(&mut self) -> [(&'static str, &mut bool); 6] {
        [("FC", &mut self.fc), ("SS", &mut self.ss), ("UR", &mut self.ur), ("Accuracy", &mut self.acc), ("100s, 50s", &mut self.hits), ("Misses", &mut self.miss)]
    }
    pub const LEVELS: [(&'static str, [bool; 6]); 3] = [("Only pp", [false; 6]), ("Short", [true, false, false, true, false, true]), ("Full", [true; 6])];
    pub fn level(&mut self) -> Option<usize> {
        let now = self.parts().map(|p| *p.1);
        Self::LEVELS.iter().position(|l| l.1 == now)
    }
    pub fn set_level(&mut self, i: usize) {
        for ((_, v), on) in self.parts().into_iter().zip(Self::LEVELS[i].1) {
            *v = on;
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub opacity: f32,
    pub scale: f32,
    pub counter: Counter,
    pub wins: BTreeMap<String, WinLayout>,
}
impl Default for Layout {
    fn default() -> Self {
        Self { opacity: 1., scale: 1., counter: Counter::default(), wins: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Auth {
    pub client_id: String,
    pub client_secret: String,
    pub access: String,
    pub refresh: String,
    pub expires: u64,
    /// Rights the player gave. Empty: signed in with an old version.
    pub scope: String,
}
impl Auth {
    /// Encrypted by Windows (DPAPI): only this Windows user can read it.
    pub fn load() -> Self {
        #[cfg(feature = "demo")]
        if std::env::var_os("HUD_OSU").is_some() {
            return Self { client_id: "1".into(), client_secret: "x".into(), access: "t".into(), refresh: "r".into(), expires: u64::MAX, scope: std::env::var("HUD_SCOPE").unwrap_or("friends.read chat.read chat.write".into()) };
        }
        fs::read(data_dir().join("auth.bin")).ok().and_then(|b| crate::win::unprotect(&b)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) -> Result<()> {
        write("auth.bin", &crate::win::protect(&serde_json::to_vec(self)?)?)
    }
}

/// log.txt in the data folder. The overlay starts it anew.
pub fn log(t: &str) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(data_dir().join("log.txt")) {
        let _ = writeln!(f, "{t}");
    }
}
