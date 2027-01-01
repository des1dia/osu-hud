//! Map pools inside the HUD. osu! collections are not needed to walk through them.
use crate::config;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: i32,
    pub set: i32,
    pub md5: String,
    pub title: String,
    pub version: String,
    pub stars: f32,
    pub mods: u32,
}
impl Entry {
    fn same(&self, o: &Self) -> bool {
        if self.id > 0 && o.id > 0 { self.id == o.id } else { self.md5 == o.md5 }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pool {
    pub name: String,
    pub maps: Vec<Entry>,
    pub at: Option<usize>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pools {
    pub list: Vec<Pool>,
    pub now: usize,
    #[serde(skip)]
    pub have: HashSet<i32>,
    #[serde(skip)]
    pub waiting: bool,
}
const FILE: &str = "pools.json";
/// The pool that the HUD makes new every day.
pub const TODAY: &str = "HUD Today";
/// The longest name of a pool.
pub const NAME: usize = 60;
impl Pools {
    pub fn load() -> Self {
        config::load(FILE)
    }
    pub fn save(&self) {
        config::save(FILE, self);
    }
    pub fn current(&self) -> Option<&Pool> {
        self.list.get(self.now)
    }
    pub fn add(&mut self, name: &str, maps: Vec<Entry>, fresh: bool) -> usize {
        self.now = self.list.iter().position(|p| p.name == name).unwrap_or_else(|| {
            self.list.push(Pool { name: name.into(), ..Default::default() });
            self.list.len() - 1
        });
        let p = &mut self.list[self.now];
        if fresh {
            p.maps.clear();
            p.at = None;
        }
        let was = p.maps.len();
        for m in maps {
            if !p.maps.iter().any(|x| x.same(&m)) {
                p.maps.push(m);
            }
        }
        p.maps.len() - was
    }
    pub fn create(&mut self) {
        let name = (1..).map(|i| format!("HUD Pool {i}")).find(|n| self.list.iter().all(|p| p.name != *n)).unwrap();
        self.add(&name, vec![], false);
    }
    /// Gives the chosen pool another name. Returns the old and the new one.
    pub fn rename(&mut self, name: &str) -> Result<Option<(String, String)>, String> {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(NAME).collect();
        let name = name.trim().to_owned();
        let Some(was) = self.current().map(|p| p.name.clone()) else { return Ok(None) };
        if name.is_empty() || name == was {
            return Ok(None);
        }
        if name.to_lowercase().starts_with(&TODAY.to_lowercase()) {
            return Err(format!("\"{TODAY}\" is replaced every day. Take another name."));
        }
        if self.list.iter().enumerate().any(|(i, p)| i != self.now && p.name.to_lowercase() == name.to_lowercase()) {
            return Err(format!("There is already a pool \"{name}\""));
        }
        self.list[self.now].name.clone_from(&name);
        Ok(Some((was, name)))
    }
    pub fn delete(&mut self) {
        if self.now < self.list.len() {
            self.list.remove(self.now);
        }
        self.now = self.now.min(self.list.len().saturating_sub(1));
    }
    pub fn remove(&mut self, i: usize) {
        let Some(p) = self.list.get_mut(self.now).filter(|p| i < p.maps.len()) else { return };
        p.maps.remove(i);
        p.at = match p.at {
            Some(a) if a > i => Some(a - 1),
            Some(a) if a == i => a.checked_sub(1),
            a => a,
        };
    }
    pub fn step(&mut self, d: i32) -> Option<(usize, Entry)> {
        let have = &self.have;
        let p = self.list.get_mut(self.now)?;
        let n = p.maps.len() as i32;
        let from = p.at.map_or(if d > 0 { -1 } else { 0 }, |a| a as i32);
        let i = (1..=n).map(|k| (from + d * k).rem_euclid(n) as usize).find(|i| have.contains(&p.maps[*i].set))?;
        p.at = Some(i);
        Some((i, p.maps[i].clone()))
    }
}

/// Ctrl + PageDown and Ctrl + PageUp in song select walk through the pool.
pub fn keys(hub: &crate::engine::Hub) {
    use crate::win::key_held;
    let mut was = 0;
    loop {
        let on = {
            let s = hub.state.lock();
            s.tick.select && s.focused && !s.menu && !s.pools.list.is_empty()
        };
        let step = if on && key_held(17) { key_held(34) as i32 - key_held(33) as i32 } else { 0 };
        if step != 0 && was == 0 {
            hub.io(crate::engine::Io::Step(step));
        }
        was = step;
        std::thread::sleep(std::time::Duration::from_millis(if on { 30 } else { 300 }));
    }
}

#[cfg(test)]
#[test]
fn names_stay_different() {
    let mut p = Pools::default();
    assert_eq!(p.rename("x"), Ok(None));
    p.create();
    p.create();
    assert_eq!(p.rename("  Evening \n aim "), Ok(Some(("HUD Pool 2".into(), "Evening aim".into()))));
    assert_eq!(p.rename("Evening aim"), Ok(None));
    assert_eq!(p.rename("evening AIM").map(|n| n.unwrap().1), Ok("evening AIM".into()));
    assert!(p.rename("hud pool 1").is_err() && p.rename("HUD today").is_err() && p.rename(" ") == Ok(None));
    assert_eq!(p.rename(&"я".repeat(200)).unwrap().unwrap().1.chars().count(), NAME);
    p.create();
    assert_eq!(p.current().unwrap().name, "HUD Pool 2");
}
#[cfg(test)]
#[test]
fn steps() {
    let e = |id: i32| Entry { id, set: id, ..Default::default() };
    let mut p = Pools::default();
    assert!(p.step(1).is_none());
    assert_eq!(p.add("a", vec![e(1), e(2), e(3), e(4), e(2)], false), 4);
    assert_eq!(p.add("a", vec![e(4), e(5)], false), 1);
    assert!(p.step(1).is_none(), "nothing is installed");
    p.have = [1, 2, 4, 5].into();
    let ids: Vec<_> = (0..5).map(|_| p.step(1).unwrap().1.id).collect();
    assert_eq!(ids, [1, 2, 4, 5, 1]);
    assert_eq!(p.step(-1).unwrap().1.id, 5);
    p.step(1);
    p.step(1);
    p.remove(1);
    assert_eq!(p.step(1).unwrap().1.id, 4);
    p.create();
    p.create();
    assert_eq!((p.list.len(), p.now, p.list[2].name.as_str()), (3, 2, "HUD Pool 2"));
    p.delete();
    p.delete();
    p.delete();
    p.delete();
    assert!(p.list.is_empty() && p.now == 0 && p.current().is_none());
}
