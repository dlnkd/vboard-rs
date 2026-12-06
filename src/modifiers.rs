//! On-screen modifier state: tap once for one-shot, double-tap to lock.

use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Modifiers {
    /// Apply to the next key, then clear.
    one_shot: Vec<u16>,
    /// Stay on until tapped again.
    locked: Vec<u16>,
    last_tap: Option<(u16, Instant)>,
}

impl Modifiers {
    /// Handle a tap on modifier `code`:
    /// - off -> one-shot
    /// - one-shot, tapped again within `double_tap` -> locked
    /// - one-shot, tapped again later -> off
    /// - locked -> off
    pub fn tap(&mut self, code: u16, now: Instant, double_tap: Duration) {
        let quick = self
            .last_tap
            .is_some_and(|(last, at)| last == code && now.duration_since(at) <= double_tap);
        self.last_tap = Some((code, now));

        if let Some(pos) = self.locked.iter().position(|&m| m == code) {
            self.locked.remove(pos);
            self.last_tap = None;
        } else if let Some(pos) = self.one_shot.iter().position(|&m| m == code) {
            self.one_shot.remove(pos);
            if quick {
                self.locked.push(code);
                self.last_tap = None;
            }
        } else {
            self.one_shot.push(code);
        }
    }

    /// One-shot and locked modifiers together.
    pub fn active(&self) -> Vec<u16> {
        let mut active = self.locked.clone();
        active.extend(self.one_shot.iter().filter(|m| !self.locked.contains(m)));
        active
    }

    pub fn is_active(&self, code: u16) -> bool {
        self.one_shot.contains(&code) || self.locked.contains(&code)
    }

    pub fn is_locked(&self, code: u16) -> bool {
        self.locked.contains(&code)
    }

    /// Lock `code` directly (as a double tap would).
    pub fn lock(&mut self, code: u16) {
        self.one_shot.retain(|&m| m != code);
        if !self.locked.contains(&code) {
            self.locked.push(code);
        }
        self.last_tap = None;
    }

    /// After a key press: one-shot modifiers end, locked ones stay.
    pub fn clear_one_shot(&mut self) {
        self.one_shot.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIFT: u16 = 42;
    const CTRL: u16 = 29;
    const DT: Duration = Duration::from_millis(400);

    #[test]
    fn single_tap_is_one_shot() {
        let (mut m, t) = (Modifiers::default(), Instant::now());
        m.tap(SHIFT, t, DT);
        assert_eq!(m.active(), vec![SHIFT]);
        assert!(!m.is_locked(SHIFT));
        m.clear_one_shot(); // a key was pressed
        assert!(m.active().is_empty());
    }

    #[test]
    fn double_tap_locks_until_tapped_again() {
        let (mut m, t) = (Modifiers::default(), Instant::now());
        m.tap(CTRL, t, DT);
        m.tap(CTRL, t + Duration::from_millis(200), DT);
        assert!(m.is_locked(CTRL));
        for _ in 0..3 {
            m.clear_one_shot(); // several keys pressed
            assert_eq!(m.active(), vec![CTRL]);
        }
        m.tap(CTRL, t + Duration::from_secs(5), DT);
        assert!(m.active().is_empty());
    }

    #[test]
    fn slow_second_tap_cancels() {
        let (mut m, t) = (Modifiers::default(), Instant::now());
        m.tap(SHIFT, t, DT);
        m.tap(SHIFT, t + Duration::from_millis(900), DT);
        assert!(m.active().is_empty());
        assert!(!m.is_locked(SHIFT));
    }

    #[test]
    fn unlock_tap_does_not_count_toward_a_new_double_tap() {
        let (mut m, t) = (Modifiers::default(), Instant::now());
        m.tap(SHIFT, t, DT);
        m.tap(SHIFT, t + Duration::from_millis(100), DT); // locked
        m.tap(SHIFT, t + Duration::from_millis(200), DT); // unlocked
        m.tap(SHIFT, t + Duration::from_millis(300), DT); // one-shot, not locked
        assert_eq!(m.active(), vec![SHIFT]);
        assert!(!m.is_locked(SHIFT));
    }

    #[test]
    fn locked_and_one_shot_combine() {
        let (mut m, t) = (Modifiers::default(), Instant::now());
        m.tap(CTRL, t, DT);
        m.tap(CTRL, t + Duration::from_millis(100), DT); // Ctrl locked
        m.tap(SHIFT, t + Duration::from_millis(1000), DT); // Shift one-shot
        assert_eq!(m.active(), vec![CTRL, SHIFT]);
        m.clear_one_shot();
        assert_eq!(m.active(), vec![CTRL]);
    }

    #[test]
    fn tapping_a_different_modifier_does_not_double_tap() {
        let (mut m, t) = (Modifiers::default(), Instant::now());
        m.tap(SHIFT, t, DT);
        m.tap(CTRL, t + Duration::from_millis(100), DT);
        m.tap(SHIFT, t + Duration::from_millis(200), DT); // within 400 ms of first, but Ctrl came between
        assert!(!m.is_locked(SHIFT));
    }
}
