//! On-screen modifier state: long-press once for one-shot, again to lock.

#[derive(Default)]
pub struct Modifiers {
    /// Apply to the next key, then clear.
    one_shot: Vec<u16>,
    /// Stay on until turned off.
    locked: Vec<u16>,
}

impl Modifiers {
    /// Handle a long press on modifier `code`: off -> one-shot -> locked -> off.
    pub fn cycle(&mut self, code: u16) {
        if let Some(pos) = self.locked.iter().position(|&m| m == code) {
            self.locked.remove(pos);
        } else if let Some(pos) = self.one_shot.iter().position(|&m| m == code) {
            self.one_shot.remove(pos);
            self.locked.push(code);
        } else {
            self.one_shot.push(code);
        }
    }

    /// Turn `code` off, whether one-shot or locked.
    pub fn release(&mut self, code: u16) {
        self.one_shot.retain(|&m| m != code);
        self.locked.retain(|&m| m != code);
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

    #[test]
    fn first_cycle_is_one_shot() {
        let mut m = Modifiers::default();
        m.cycle(SHIFT);
        assert_eq!(m.active(), vec![SHIFT]);
        assert!(!m.is_locked(SHIFT));
        m.clear_one_shot(); // a key was pressed
        assert!(m.active().is_empty());
    }

    #[test]
    fn second_cycle_locks_and_third_turns_it_off() {
        let mut m = Modifiers::default();
        m.cycle(CTRL);
        m.cycle(CTRL);
        assert!(m.is_locked(CTRL));
        for _ in 0..3 {
            m.clear_one_shot(); // several keys pressed
            assert_eq!(m.active(), vec![CTRL]);
        }
        m.cycle(CTRL);
        assert!(m.active().is_empty());
    }

    #[test]
    fn release_turns_off_one_shot_and_locked() {
        let mut m = Modifiers::default();
        m.cycle(SHIFT);
        m.cycle(CTRL);
        m.cycle(CTRL);
        m.release(SHIFT);
        m.release(CTRL);
        assert!(m.active().is_empty());
    }

    #[test]
    fn locked_and_one_shot_combine() {
        let mut m = Modifiers::default();
        m.cycle(CTRL);
        m.cycle(CTRL); // Ctrl locked
        m.cycle(SHIFT); // Shift one-shot
        assert_eq!(m.active(), vec![CTRL, SHIFT]);
        m.clear_one_shot();
        assert_eq!(m.active(), vec![CTRL]);
    }
}
