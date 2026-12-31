//! Snapshots of the game, in the shape of tosu messages.
use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Num {
    pub number: i32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Conv {
    pub converted: f32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Game {
    pub focused: bool,
    pub paused: bool,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    pub name: String,
    pub pp: f32,
    pub global_rank: i32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Time {
    pub live: f32,
    pub first_object: f32,
    pub last_object: f32,
    #[serde(skip)]
    pub end: f32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Stars {
    pub total: f32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Bpm {
    pub common: f32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub stars: Stars,
    pub ar: Conv,
    pub od: Conv,
    pub cs: Conv,
    pub bpm: Bpm,
    #[serde(skip)]
    pub objects: u32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Beatmap {
    pub id: i32,
    pub set: i32,
    pub checksum: String,
    pub title: String,
    pub version: String,
    pub path: String,
    pub time: Time,
    pub stats: Stats,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Hits {
    #[serde(rename = "300")]
    pub n300: u32,
    #[serde(rename = "100")]
    pub n100: u32,
    #[serde(rename = "50")]
    pub n50: u32,
    #[serde(rename = "0")]
    pub miss: u32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Pp {
    pub current: f32,
    pub fc: f32,
    pub max_achievable: f32,
    #[serde(skip)]
    pub parts: [f32; 4],
    #[serde(skip)]
    pub full: [f32; 4],
    #[serde(skip)]
    pub full_pp: f32,
}
impl Pp {
    pub fn full_total(&self) -> f32 {
        if self.full_pp > 0. { self.full_pp } else { self.fc }
    }
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Play {
    pub failed: bool,
    pub player_name: String,
    pub score: f64,
    pub accuracy: f32,
    pub hits: Hits,
    pub pp: Pp,
    pub unstable_rate: f32,
    #[serde(skip)]
    pub mean: f32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Results {
    pub accuracy: f32,
    pub hits: Hits,
    pub pp: Pp,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AccPp {
    #[serde(rename = "95")]
    pub a95: f32,
    #[serde(rename = "97")]
    pub a97: f32,
    #[serde(rename = "99")]
    pub a99: f32,
    #[serde(rename = "100")]
    pub a100: f32,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Perf {
    pub accuracy: AccPp,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Data {
    pub state: Option<Num>,
    pub game: Game,
    pub profile: Profile,
    pub beatmap: Beatmap,
    pub play: Play,
    pub results_screen: Results,
    pub performance: Perf,
    #[serde(skip)]
    pub mods: Option<u32>,
    /// The results of a multiplayer match. They look like normal results here.
    #[serde(skip)]
    pub multi: bool,
}
pub const PLAY: i32 = 2;
pub const RESULT: i32 = 7;
/// Results of a match: everyone for themselves, tag co-op, teams.
pub const MATCH: [i32; 3] = [14, 17, 18];
