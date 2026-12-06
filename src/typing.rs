//! What a click types. Takes a key or suggestion click and returns what to
//! send; knows nothing about Wayland, uinput or the screen, so it can be tested
//! against real XKB layouts.

use std::time::{Duration, Instant};

use crate::keymap::{self, SystemKeymap, Typed};
use crate::layout::{self, Key, Kind};
use crate::modifiers::Modifiers;

/// Something for the app to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    /// Type text: through the input method when a text field is focused,
    /// otherwise as key presses on the system layout.
    Text(String),
    /// Tap a key through uinput with these keys held.
    Key { code: u16, held: Vec<u16> },
    /// Replace `delete`, just typed, with `text`.
    Replace { delete: String, text: String },
    /// Remember a finished word for suggestions.
    Learn(String),
}

pub struct Typing {
    mods: Modifiers,
    caps: bool,
    /// The word being typed, for suggestions.
    word: String,
    /// A password or other sensitive field: learn nothing.
    pub sensitive: bool,
    double_tap: Duration,
    /// When Super was last left-clicked on its own (opening the launcher),
    /// so a quick second click can lock it instead.
    super_clicked: Option<Instant>,
}

impl Typing {
    pub fn new(double_tap: Duration) -> Self {
        Typing { mods: Modifiers::default(), caps: false, word: String::new(), sensitive: false, double_tap, super_clicked: None }
    }

    /// Set the word being typed, for previews (`--render-png`).
    pub fn set_word(&mut self, word: &str) {
        self.word = word.to_string();
    }

    pub fn word(&self) -> &str {
        &self.word
    }

    pub fn caps(&self) -> bool {
        self.caps
    }

    pub fn mods(&self) -> &Modifiers {
        &self.mods
    }

    /// A modifier other than Shift is on, so keys go out as shortcuts.
    pub fn command_active(&self) -> bool {
        self.mods.active().iter().any(|&m| !layout::is_shift(m))
    }

    pub fn shift_active(&self) -> bool {
        self.mods.active().iter().any(|&m| layout::is_shift(m))
    }

    /// Clear one-shot modifiers; locked ones stay.
    pub fn clear_mods(&mut self) {
        self.mods.clear_one_shot();
    }

    /// A left click on Super that isn't armed or locked: send it on its own,
    /// like tapping the physical key, so KDE opens the launcher right away. A
    /// second click within the double-click interval sends it again (KDE
    /// closes the launcher) and locks it.
    fn super_click(&mut self, now: Instant, last: Option<Instant>) -> Vec<Output> {
        let code = layout::MOD_SUPER_L;
        let quick = last.is_some_and(|at| now.duration_since(at) <= self.double_tap);
        if quick {
            self.mods.lock(code);
        } else {
            self.super_clicked = Some(now);
        }
        let held = self.mods.active().into_iter().filter(|&m| m != code).collect();
        let mut out = vec![Output::Key { code, held }];
        out.extend(self.end_word(false));
        out
    }

    /// End the current word, learning it if `learn` and it's worth learning.
    pub fn end_word(&mut self, learn: bool) -> Vec<Output> {
        let word = std::mem::take(&mut self.word);
        if learn && !self.sensitive && word.chars().count() > 1 {
            vec![Output::Learn(word)]
        } else {
            Vec::new()
        }
    }

    /// A left click on `key` (`shifted_click` for a right click).
    pub fn key(&mut self, key: Key, shifted_click: bool, now: Instant, keymap: Option<&mut SystemKeymap>) -> Vec<Output> {
        let mut out = Vec::new();
        // Only a click right after the last Super click counts as its double click.
        let last_super_click = self.super_clicked.take();
        match key.kind {
            Kind::Resize => return out,
            // Left-clicking Super opens the launcher (see `super_click`); a
            // right click arms it for a shortcut, like the other modifiers.
            // Once armed or locked, a left click acts as on the others.
            Kind::Modifier(_) if key.code == layout::MOD_SUPER_L && !shifted_click && !self.mods.is_active(key.code) => {
                out = self.super_click(now, last_super_click);
            }
            Kind::Modifier(_) => {
                self.mods.tap(key.code, now, self.double_tap);
                return out;
            }
            Kind::Caps => {
                self.caps = !self.caps;
                if let Some(km) = keymap {
                    km.reset_compose();
                }
                return out;
            }
            Kind::Special(_) => {
                out.push(Output::Key { code: key.code, held: self.mods.active() });
                if key.code == layout::KEY_BACKSPACE && !self.command_active() {
                    match keymap {
                        Some(km) if km.compose_pending() => km.reset_compose(),
                        _ => {
                            self.word.pop();
                        }
                    }
                } else {
                    let learn = matches!(key.code, layout::KEY_ENTER | layout::KEY_TAB);
                    out.extend(self.end_word(learn));
                }
            }
            Kind::Space | Kind::Char => match keymap {
                Some(km) if !self.command_active() => {
                    let shift = shifted_click || self.shift_active();
                    if let Typed::Text(text) = km.press(key.code, shift, self.caps) {
                        let wordy = text.chars().all(|c| c.is_alphabetic() || c == '\'');
                        out.push(Output::Text(text.clone()));
                        if wordy {
                            self.word.push_str(&text);
                        } else {
                            out.extend(self.end_word(true));
                        }
                    }
                }
                _ => {
                    let mut held = self.mods.active();
                    if shifted_click && !self.shift_active() {
                        held.push(keymap::shift_code());
                    }
                    out.push(Output::Key { code: key.code, held });
                    out.extend(self.end_word(false));
                }
            },
        }
        self.clear_mods();
        out
    }

    /// A click on a suggestion: complete the word and add a space.
    pub fn accept(&mut self, suggestion: &str) -> Vec<Output> {
        let typed = std::mem::take(&mut self.word);
        let mut out = vec![match suggestion.strip_prefix(typed.as_str()) {
            Some(rest) => Output::Text(format!("{rest} ")),
            // e.g. "dont" -> "don't": replace the typed word.
            None => Output::Replace { delete: typed, text: format!("{suggestion} ") },
        }];
        self.word = suggestion.to_string();
        out.extend(self.end_word(true));
        self.clear_mods();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{KEY_BACKSPACE, KEY_ENTER, KEY_SPACE, MOD_ALT_R, MOD_CTRL_L, MOD_SHIFT_L, MOD_SHIFT_R, MOD_SUPER_L};

    const KEY_A: u16 = 30;
    const KEY_C: u16 = 46;
    const KEY_E: u16 = 18;
    const KEY_H: u16 = 35;
    const KEY_I: u16 = 23;
    const KEY_Q: u16 = 16;
    const KEY_1: u16 = 2;
    /// Left of 1: `^` (dead) on German.
    const KEY_GRAVE: u16 = 41;

    fn find(code: u16) -> Key {
        [false, true]
            .iter()
            .flat_map(|&iso| layout::rows(iso, true))
            .flatten()
            .find(|k| k.code == code)
            .unwrap_or_else(|| panic!("no key {code}"))
    }

    struct Test {
        typing: Typing,
        km: SystemKeymap,
        now: Instant,
    }

    impl Test {
        fn new(layout: &str) -> Self {
            Test {
                typing: Typing::new(Duration::from_millis(400)),
                km: keymap::for_layout(layout, ""),
                now: Instant::now(),
            }
        }

        /// Left-click `code`, a second after the last click.
        fn click(&mut self, code: u16) -> Vec<Output> {
            self.now += Duration::from_secs(1);
            self.typing.key(find(code), false, self.now, Some(&mut self.km))
        }

        fn right_click(&mut self, code: u16) -> Vec<Output> {
            self.now += Duration::from_secs(1);
            self.typing.key(find(code), true, self.now, Some(&mut self.km))
        }

        fn double_tap(&mut self, code: u16) {
            self.click(code);
            self.now += Duration::from_millis(100);
            self.typing.key(find(code), false, self.now, Some(&mut self.km));
        }

        /// Click keys and collect the text they type.
        fn type_keys(&mut self, codes: &[u16]) -> String {
            let mut text = String::new();
            for &code in codes {
                for o in self.click(code) {
                    if let Output::Text(t) = o {
                        text += &t;
                    }
                }
            }
            text
        }
    }

    fn text(s: &str) -> Output {
        Output::Text(s.into())
    }

    #[test]
    fn letters_type_and_build_the_word() {
        let mut t = Test::new("us");
        assert_eq!(t.click(KEY_H), [text("h")]);
        assert_eq!(t.click(KEY_I), [text("i")]);
        assert_eq!(t.typing.word(), "hi");
    }

    #[test]
    fn space_ends_the_word_and_learns_it() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        assert_eq!(t.click(KEY_SPACE), [text(" "), Output::Learn("hi".into())]);
        assert_eq!(t.typing.word(), "");
    }

    #[test]
    fn one_letter_words_and_password_fields_learn_nothing() {
        let mut t = Test::new("us");
        t.click(KEY_A);
        assert_eq!(t.click(KEY_SPACE), [text(" ")]);
        t.typing.sensitive = true;
        t.type_keys(&[KEY_H, KEY_I]);
        assert_eq!(t.click(KEY_ENTER), [Output::Key { code: KEY_ENTER, held: vec![] }]);
    }

    #[test]
    fn shift_applies_once_and_locks_on_double_tap() {
        let mut t = Test::new("us");
        t.click(MOD_SHIFT_L);
        assert_eq!(t.type_keys(&[KEY_H, KEY_I]), "Hi");
        t.double_tap(MOD_SHIFT_L);
        assert_eq!(t.type_keys(&[KEY_H, KEY_I, KEY_1]), "HI!");
        t.click(MOD_SHIFT_L);
        assert_eq!(t.type_keys(&[KEY_H]), "h");
    }

    const SUPER_ALONE: [Output; 1] = [Output::Key { code: MOD_SUPER_L, held: vec![] }];

    #[test]
    fn super_click_sends_super_alone_at_once() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        assert_eq!(t.click(MOD_SUPER_L), SUPER_ALONE);
        assert_eq!(t.typing.word(), "");
        // Nothing stays armed: the next key types normally.
        assert_eq!(t.click(KEY_E), [text("e")]);
        // Clicks far apart each open the launcher.
        assert_eq!(t.click(MOD_SUPER_L), SUPER_ALONE);
        assert_eq!(t.click(MOD_SUPER_L), SUPER_ALONE);
    }

    #[test]
    fn super_double_click_locks_it() {
        let mut t = Test::new("us");
        assert_eq!(t.click(MOD_SUPER_L), SUPER_ALONE); // launcher opens
        t.now += Duration::from_millis(100);
        let out = t.typing.key(find(MOD_SUPER_L), false, t.now, Some(&mut t.km));
        assert_eq!(out, SUPER_ALONE); // launcher closes
        assert!(t.typing.mods().is_locked(MOD_SUPER_L));
        assert_eq!(t.click(KEY_E), [Output::Key { code: KEY_E, held: vec![MOD_SUPER_L] }]);
        assert_eq!(t.click(KEY_E), [Output::Key { code: KEY_E, held: vec![MOD_SUPER_L] }]);
        assert!(t.click(MOD_SUPER_L).is_empty()); // unlock, no launcher
        assert_eq!(t.click(KEY_E), [text("e")]);
    }

    #[test]
    fn a_key_between_super_clicks_is_not_a_double_click() {
        let mut t = Test::new("us");
        t.click(MOD_SUPER_L);
        for code in [KEY_E, MOD_SUPER_L] {
            t.now += Duration::from_millis(100);
            t.typing.key(find(code), false, t.now, Some(&mut t.km));
        }
        assert!(!t.typing.mods().is_active(MOD_SUPER_L));
    }

    #[test]
    fn super_right_click_arms_it_for_a_shortcut() {
        let mut t = Test::new("us");
        assert!(t.right_click(MOD_SUPER_L).is_empty());
        assert_eq!(t.click(KEY_E), [Output::Key { code: KEY_E, held: vec![MOD_SUPER_L] }]);
        assert_eq!(t.click(KEY_E), [text("e")]);
        // Armed, a left click cancels it like any modifier.
        t.right_click(MOD_SUPER_L);
        assert!(t.click(MOD_SUPER_L).is_empty());
        assert_eq!(t.click(KEY_E), [text("e")]);
    }

    #[test]
    fn right_shift_works_like_left() {
        let mut t = Test::new("us");
        t.click(MOD_SHIFT_R);
        assert_eq!(t.type_keys(&[KEY_H, KEY_I]), "Hi");
        t.double_tap(MOD_SHIFT_R);
        assert_eq!(t.type_keys(&[KEY_H, KEY_1]), "H!");
    }

    #[test]
    fn caps_shifts_letters_but_not_digits() {
        let mut t = Test::new("us");
        t.click(layout::KEY_CAPSLOCK);
        assert!(t.typing.caps());
        assert_eq!(t.type_keys(&[KEY_H, KEY_I, KEY_1]), "HI1");
        t.click(layout::KEY_CAPSLOCK);
        assert_eq!(t.type_keys(&[KEY_H]), "h");
    }

    #[test]
    fn right_click_shifts_one_key_without_touching_modifiers() {
        let mut t = Test::new("us");
        assert_eq!(t.right_click(KEY_1), [text("!")]);
        assert!(!t.typing.shift_active());
        assert_eq!(t.type_keys(&[KEY_1]), "1");
    }

    #[test]
    fn ctrl_makes_a_shortcut_and_ends_the_word() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        t.click(MOD_CTRL_L);
        assert_eq!(t.click(KEY_C), [Output::Key { code: KEY_C, held: vec![MOD_CTRL_L] }]);
        assert_eq!(t.typing.word(), "");
        // One-shot: the next key types normally.
        assert_eq!(t.click(KEY_C), [text("c")]);
    }

    #[test]
    fn esc_takes_modifiers_like_any_key() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        t.click(MOD_CTRL_L);
        t.now += Duration::from_secs(1);
        let out = t.typing.key(layout::ESC, false, t.now, Some(&mut t.km));
        assert_eq!(out, [Output::Key { code: layout::KEY_ESC, held: vec![MOD_CTRL_L] }]);
        assert_eq!(t.typing.word(), "");
        // One-shot Ctrl was used up by Esc.
        assert_eq!(t.click(KEY_C), [text("c")]);
    }

    #[test]
    fn right_click_with_ctrl_adds_shift() {
        let mut t = Test::new("us");
        t.click(MOD_CTRL_L);
        let held = vec![MOD_CTRL_L, keymap::shift_code()];
        assert_eq!(t.right_click(KEY_C), [Output::Key { code: KEY_C, held }]);
    }

    #[test]
    fn altgr_goes_to_the_system_as_a_held_key() {
        // German AltGr+Q is @: sent as keys so the system layout makes it.
        let mut t = Test::new("de");
        t.click(MOD_ALT_R);
        assert_eq!(t.click(KEY_Q), [Output::Key { code: KEY_Q, held: vec![MOD_ALT_R] }]);
    }

    #[test]
    fn backspace_edits_the_word() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        assert_eq!(t.click(KEY_BACKSPACE), [Output::Key { code: KEY_BACKSPACE, held: vec![] }]);
        assert_eq!(t.typing.word(), "h");
        // Ctrl+Backspace deletes a whole word in most apps: drop ours.
        t.click(MOD_CTRL_L);
        t.click(KEY_BACKSPACE);
        assert_eq!(t.typing.word(), "");
    }

    #[test]
    fn dead_keys_compose_and_backspace_cancels_them() {
        let mut t = Test::new("de");
        assert_eq!(t.type_keys(&[KEY_GRAVE, KEY_E]), "ê");
        assert_eq!(t.typing.word(), "ê");
        t.click(KEY_GRAVE);
        t.click(KEY_BACKSPACE);
        // The pending accent is dropped, not a letter of the word.
        assert_eq!(t.typing.word(), "ê");
        assert_eq!(t.type_keys(&[KEY_E]), "e");
    }

    #[test]
    fn caps_cancels_a_pending_dead_key() {
        let mut t = Test::new("de");
        t.click(KEY_GRAVE);
        t.click(layout::KEY_CAPSLOCK);
        assert_eq!(t.type_keys(&[KEY_E]), "E");
    }

    #[test]
    fn suggestion_completes_the_word() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_E]);
        assert_eq!(t.typing.accept("hello"), [text("llo "), Output::Learn("hello".into())]);
        assert_eq!(t.typing.word(), "");
    }

    #[test]
    fn suggestion_that_changes_the_word_replaces_it() {
        let mut t = Test::new("us");
        t.typing.word = "dont".into();
        let out = t.typing.accept("don't");
        assert_eq!(out[0], Output::Replace { delete: "dont".into(), text: "don't ".into() });
    }

    #[test]
    fn suggestion_clears_one_shot_shift() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H]);
        t.click(MOD_SHIFT_L);
        t.typing.accept("hello");
        assert!(!t.typing.shift_active());
    }

    #[test]
    fn without_a_keymap_keys_go_out_as_keys() {
        let mut typing = Typing::new(Duration::from_millis(400));
        let out = typing.key(find(KEY_A), false, Instant::now(), None);
        assert_eq!(out, [Output::Key { code: KEY_A, held: vec![] }]);
    }
}
