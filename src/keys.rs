//! Keyboard state. The game sends no key-up when its window loses focus (Alt+Tab), so stuck keys are checked against the real keyboard.
use crate::config::Hotkey;
use std::collections::HashSet;

pub const SHIFT: u8 = 16;
pub const CTRL: u8 = 17;
pub const ALT: u8 = 18;

#[derive(Default)]
pub struct Keys(HashSet<u8>);
impl Keys {
    pub fn sync(&mut self, held: impl Fn(u8) -> bool) {
        self.0.retain(|k| held(*k));
    }
    pub fn event(&mut self, code: u8, on: bool) -> bool {
        if on { self.0.insert(code) } else { self.0.remove(&code) && false }
    }
    pub fn has(&self, code: u8) -> bool {
        self.0.contains(&code)
    }
}
pub fn matches(h: &Hotkey, code: u8, held: impl Fn(u8) -> bool) -> bool {
    code == h.vk && (held(CTRL), held(SHIFT), held(ALT)) == (h.ctrl, h.shift, h.alt)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alt_tab_does_not_stick() {
        let (mut k, h) = (Keys::default(), Hotkey::default());
        assert!(k.event(ALT, true) && k.event(9, true));
        let real = |v: u8| v == SHIFT;
        k.sync(real);
        k.event(SHIFT, true);
        assert!(k.event(9, true), "Tab counts as a new press");
        assert!(matches(&h, 9, real));
        assert!(!k.event(9, true), "auto-repeat does not count");
        k.event(9, false);
        assert!(k.event(9, true) && matches(&h, 9, real));
        assert!(!matches(&h, 9, |v| v == SHIFT || v == ALT));
    }
}
