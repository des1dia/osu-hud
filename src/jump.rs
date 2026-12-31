//! Switches osu! to a map at once. The song select search understands map numbers: type the number, wait until the game switches (seen in memory), erase it. Never touches keys during a map.
use crate::{
    mem::{Game, Memory},
    win,
};
use std::time::{Duration, Instant};

const SELECT: [i32; 2] = [5, 13];
#[derive(Debug, PartialEq)]
pub enum Jump {
    Done,
    Elsewhere,
    NotFound,
}
pub trait Hands {
    fn focus(&mut self) -> bool;
    fn tap(&mut self, vk: u8);
    fn wait(&mut self, ms: u64);
    fn digit(&self, c: u8) -> u8;
}
pub const BACK: u8 = 8;
pub fn go<M: Memory>(g: &mut Game<M>, h: &mut impl Hands, id: i32) -> Jump {
    let here = |g: &Game<M>| g.status().is_ok_and(|s| SELECT.contains(&s));
    if id <= 0 || !here(g) {
        return Jump::Elsewhere;
    }
    if !h.focus() {
        return Jump::Elsewhere;
    }
    if g.map().is_ok_and(|m| m.id == id) {
        return Jump::Done;
    }
    // Text already in the search would get in the way. Extra Backspaces do nothing.
    for _ in 0..32 {
        h.tap(BACK);
    }
    let text = id.to_string();
    for c in text.bytes() {
        // The menu may close at any moment.
        if !here(g) {
            return Jump::Elsewhere;
        }
        let k = h.digit(c);
        h.tap(k);
    }
    let mut found = false;
    for _ in 0..40 {
        h.wait(50);
        if !here(g) {
            return Jump::Elsewhere;
        }
        if g.map().is_ok_and(|m| m.id == id) {
            found = true;
            break;
        }
    }
    // The list must settle on the map first, or the selection jumps back after the search is cleared.
    h.wait(if found { 120 } else { 0 });
    for _ in 0..text.len() {
        if here(g) {
            h.tap(BACK);
        }
    }
    if found { Jump::Done } else { Jump::NotFound }
}

pub struct Real(pub u32);
impl Hands for Real {
    fn focus(&mut self) -> bool {
        win::raise(self.0);
        let end = Instant::now() + Duration::from_millis(1500);
        // Wait for the window and for released keys: Shift from the overlay shortcut would spoil the input.
        while Instant::now() < end {
            if win::foreground() == self.0 && [16u8, 17, 18].iter().all(|k| !win::key_held(*k)) {
                std::thread::sleep(Duration::from_millis(150));
                return win::foreground() == self.0;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }
    fn tap(&mut self, vk: u8) {
        if win::foreground() == self.0 {
            win::tap(vk);
        }
    }
    fn wait(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    fn digit(&self, c: u8) -> u8 {
        win::digit(c)
    }
}

/// Memory reader for the launcher: finds addresses in advance, so that a click works at once.
pub struct Jumper {
    tx: std::sync::mpsc::Sender<i32>,
    pub rx: std::sync::mpsc::Receiver<(i32, Jump)>,
}
impl Jumper {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let ((tx, jobs), (done, rx)) = (std::sync::mpsc::channel::<i32>(), std::sync::mpsc::channel());
        std::thread::spawn(move || {
            let mut game: Option<(u32, Game<win::Process>)> = None;
            // A scan of the whole game memory is not free: if nothing is found, look less and less often.
            let mut pause = 3;
            loop {
                let job = jobs.recv_timeout(Duration::from_secs(pause));
                if matches!(job, Err(std::sync::mpsc::RecvTimeoutError::Disconnected)) {
                    return;
                }
                if game.as_ref().is_some_and(|g| !g.1.m.alive()) {
                    game = None;
                }
                if game.is_none() {
                    game = win::find_osu().and_then(|p| Some((p, Game::new(win::Process::open(p).ok()?))));
                    pause = 3;
                }
                if let Some((_, g)) = game.as_mut().filter(|g| !g.1.ready()) {
                    g.scan();
                    pause = if g.ready() { 3 } else { (pause * 2).min(60) };
                }
                if let Ok(id) = job {
                    let r = match &mut game {
                        Some((p, g)) if g.ready() => go(g, &mut Real(*p), id),
                        _ => Jump::Elsewhere,
                    };
                    let _ = done.send((id, r));
                    wake();
                }
            }
        });
        Self { tx, rx }
    }
    pub fn go(&self, id: i32) {
        let _ = self.tx.send(id);
    }
}
