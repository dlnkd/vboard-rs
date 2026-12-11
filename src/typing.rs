//! What a click types. Takes a key or suggestion click and returns what to
//! send; knows nothing about Wayland, uinput or the screen, so it can be tested
//! against real XKB layouts.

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
    /// Remember that the second word was typed right after the first.
    LearnPair(String, String),
}

#[derive(Default)]
pub struct Typing {
    mods: Modifiers,
    caps: bool,
    /// The word being typed, for suggestions.
    word: String,
    /// The last finished word, while only a space has come after it: next
    /// words are suggested for it, and the next word is learned as its pair.
    previous: Option<String>,
    /// A password or other sensitive field: learn nothing.
    pub sensitive: bool,
    /// The last thing typed was an accepted suggestion and the space after
    /// it, so punctuation typed next replaces that space ("hello ." -> "hello.").
    auto_space: bool,
}

/// Punctuation that goes right after a word, without a space before it.
fn attaches_to_word(text: &str) -> bool {
    matches!(text, "." | "," | "!" | "?" | ";" | ":")
}

impl Typing {
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the word being typed, for previews (`--render-png`).
    pub fn set_word(&mut self, word: &str) {
        self.word = word.to_string();
    }

    pub fn word(&self) -> &str {
        &self.word
    }

    /// The finished word to suggest next words for, if any.
    pub fn previous(&self) -> Option<&str> {
        self.previous.as_deref()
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

    /// A click on a modifier. One that's on (one-shot or locked) turns off;
    /// otherwise the key is sent on its own, like tapping the physical key
    /// (Super opens the launcher). Other modifiers are neither added nor used up.
    fn modifier_click(&mut self, code: u16) -> Vec<Output> {
        if self.mods.is_active(code) {
            self.mods.release(code);
            return Vec::new();
        }
        let mut out = vec![Output::Key { code, held: Vec::new() }];
        out.extend(self.end_word(false));
        out
    }

    /// A long press (or right click) on a modifier: off -> one key -> locked -> off.
    pub fn long_press(&mut self, code: u16) {
        self.mods.cycle(code);
    }

    /// End the current word, learning it if `learn` and it's worth learning.
    /// Anything but a space after it (see `finish_word`) means no next words.
    pub fn end_word(&mut self, learn: bool) -> Vec<Output> {
        self.finish_word(learn, false)
    }

    /// End the current word. `then_space`: a space followed it, so it stays
    /// as the previous word for next-word suggestions.
    fn finish_word(&mut self, learn: bool, then_space: bool) -> Vec<Output> {
        self.auto_space = false;
        let word = std::mem::take(&mut self.word);
        let previous = self.previous.take();
        let mut out = Vec::new();
        if !learn || self.sensitive || word.is_empty() {
            return out;
        }
        if let Some(previous) = previous {
            out.push(Output::LearnPair(previous, word.clone()));
        }
        // One-letter words are too short to suggest, but "I" and "a" still pair.
        if word.chars().count() > 1 {
            out.push(Output::Learn(word.clone()));
        }
        if then_space {
            self.previous = Some(word);
        }
        out
    }

    /// A click on `key`; `right_click` shifts a character key. A modifier
    /// gets the same click either way (see `modifier_click`).
    pub fn key(&mut self, key: Key, right_click: bool, keymap: Option<&mut SystemKeymap>) -> Vec<Output> {
        // Only the very next key can take back the space after a suggestion.
        let auto_space = std::mem::take(&mut self.auto_space);
        let mut out = Vec::new();
        match key.kind {
            Kind::Resize => return out,
            Kind::Modifier(_) => return self.modifier_click(key.code),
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
                            if self.word.pop().is_none() {
                                // The space after the previous word is gone.
                                self.previous = None;
                            }
                        }
                    }
                } else {
                    let learn = matches!(key.code, layout::KEY_ENTER | layout::KEY_TAB);
                    out.extend(self.end_word(learn));
                }
            }
            Kind::Space | Kind::Char => match keymap {
                Some(km) if !self.command_active() => {
                    let shift = right_click || self.shift_active();
                    if let Typed::Text(text) = km.press(key.code, shift, self.caps) {
                        let wordy = text.chars().all(|c| c.is_alphabetic() || c == '\'');
                        if auto_space && attaches_to_word(&text) {
                            out.push(Output::Replace { delete: " ".into(), text: text.clone() });
                        } else {
                            out.push(Output::Text(text.clone()));
                        }
                        if wordy {
                            self.word.push_str(&text);
                        } else {
                            out.extend(self.finish_word(true, text == " "));
                        }
                    }
                }
                _ => {
                    let mut held = self.mods.active();
                    if right_click && !self.shift_active() {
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
        out.extend(self.finish_word(true, true));
        self.auto_space = true;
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
    const KEY_M: u16 = 50;
    const KEY_Q: u16 = 16;
    const KEY_1: u16 = 2;
    const KEY_9: u16 = 10;
    const KEY_MINUS: u16 = 12;
    const KEY_SEMICOLON: u16 = 39;
    const KEY_COMMA: u16 = 51;
    const KEY_DOT: u16 = 52;
    const KEY_SLASH: u16 = 53;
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
    }

    impl Test {
        fn new(layout: &str) -> Self {
            Test { typing: Typing::new(), km: keymap::for_layout(layout, "") }
        }

        fn click(&mut self, code: u16) -> Vec<Output> {
            self.typing.key(find(code), false, Some(&mut self.km))
        }

        fn right_click(&mut self, code: u16) -> Vec<Output> {
            self.typing.key(find(code), true, Some(&mut self.km))
        }

        /// Long-press a modifier once: armed for one key.
        fn arm(&mut self, code: u16) {
            self.typing.long_press(code);
        }

        /// Long-press a modifier twice: locked.
        fn lock(&mut self, code: u16) {
            self.typing.long_press(code);
            self.typing.long_press(code);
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
    fn shift_long_press_arms_it_and_a_second_locks_it() {
        let mut t = Test::new("us");
        t.arm(MOD_SHIFT_L);
        assert_eq!(t.type_keys(&[KEY_H, KEY_I]), "Hi");
        t.lock(MOD_SHIFT_L);
        assert_eq!(t.type_keys(&[KEY_H, KEY_I, KEY_1]), "HI!");
        // A third long press turns it off.
        t.typing.long_press(MOD_SHIFT_L);
        assert_eq!(t.type_keys(&[KEY_H]), "h");
    }

    #[test]
    fn clicking_an_active_modifier_turns_it_off() {
        let mut t = Test::new("us");
        for code in [MOD_SHIFT_L, MOD_CTRL_L, MOD_SUPER_L] {
            t.arm(code);
            assert!(t.click(code).is_empty());
            assert!(!t.typing.mods().is_active(code));
            t.lock(code);
            assert!(t.click(code).is_empty());
            assert!(!t.typing.mods().is_active(code));
        }
        assert_eq!(t.type_keys(&[KEY_H]), "h");
    }

    const SUPER_ALONE: [Output; 1] = [Output::Key { code: MOD_SUPER_L, held: vec![] }];

    #[test]
    fn super_click_sends_super_alone() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        assert_eq!(t.click(MOD_SUPER_L), SUPER_ALONE);
        assert_eq!(t.typing.word(), "");
        // Nothing stays armed: the next key types normally, and every click
        // opens the launcher.
        assert_eq!(t.click(KEY_E), [text("e")]);
        assert_eq!(t.click(MOD_SUPER_L), SUPER_ALONE);
        assert_eq!(t.click(MOD_SUPER_L), SUPER_ALONE);
        assert!(!t.typing.mods().is_active(MOD_SUPER_L));
    }

    #[test]
    fn super_click_leaves_other_modifiers_out_and_untouched() {
        let mut t = Test::new("us");
        t.lock(MOD_CTRL_L);
        t.arm(MOD_SHIFT_L);
        assert_eq!(t.click(MOD_SUPER_L), SUPER_ALONE);
        assert_eq!(t.typing.mods().active(), vec![MOD_CTRL_L, MOD_SHIFT_L]);
    }

    #[test]
    fn super_long_press_arms_it_for_a_shortcut() {
        let mut t = Test::new("us");
        t.arm(MOD_SUPER_L);
        assert_eq!(t.click(KEY_E), [Output::Key { code: KEY_E, held: vec![MOD_SUPER_L] }]);
        assert_eq!(t.click(KEY_E), [text("e")]);
    }

    #[test]
    fn super_second_long_press_locks_it() {
        let mut t = Test::new("us");
        t.lock(MOD_SUPER_L);
        assert_eq!(t.click(KEY_E), [Output::Key { code: KEY_E, held: vec![MOD_SUPER_L] }]);
        assert_eq!(t.click(KEY_E), [Output::Key { code: KEY_E, held: vec![MOD_SUPER_L] }]);
        assert!(t.click(MOD_SUPER_L).is_empty()); // unlock, no launcher
        assert_eq!(t.click(KEY_E), [text("e")]);
    }

    #[test]
    fn right_shift_works_like_left() {
        let mut t = Test::new("us");
        t.arm(MOD_SHIFT_R);
        assert_eq!(t.type_keys(&[KEY_H, KEY_I]), "Hi");
        t.lock(MOD_SHIFT_R);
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
        t.arm(MOD_CTRL_L);
        assert_eq!(t.click(KEY_C), [Output::Key { code: KEY_C, held: vec![MOD_CTRL_L] }]);
        assert_eq!(t.typing.word(), "");
        // One-shot: the next key types normally.
        assert_eq!(t.click(KEY_C), [text("c")]);
    }

    #[test]
    fn esc_takes_modifiers_like_any_key() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        t.arm(MOD_CTRL_L);
        let out = t.typing.key(layout::ESC, false, Some(&mut t.km));
        assert_eq!(out, [Output::Key { code: layout::KEY_ESC, held: vec![MOD_CTRL_L] }]);
        assert_eq!(t.typing.word(), "");
        // One-shot Ctrl was used up by Esc.
        assert_eq!(t.click(KEY_C), [text("c")]);
    }

    #[test]
    fn right_click_with_ctrl_adds_shift() {
        let mut t = Test::new("us");
        t.arm(MOD_CTRL_L);
        let held = vec![MOD_CTRL_L, keymap::shift_code()];
        assert_eq!(t.right_click(KEY_C), [Output::Key { code: KEY_C, held }]);
    }

    #[test]
    fn altgr_goes_to_the_system_as_a_held_key() {
        // German AltGr+Q is @: sent as keys so the system layout makes it.
        let mut t = Test::new("de");
        t.arm(MOD_ALT_R);
        assert_eq!(t.click(KEY_Q), [Output::Key { code: KEY_Q, held: vec![MOD_ALT_R] }]);
    }

    #[test]
    fn backspace_edits_the_word() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        assert_eq!(t.click(KEY_BACKSPACE), [Output::Key { code: KEY_BACKSPACE, held: vec![] }]);
        assert_eq!(t.typing.word(), "h");
        // Ctrl+Backspace deletes a whole word in most apps: drop ours.
        t.arm(MOD_CTRL_L);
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
    fn punctuation_after_a_suggestion_takes_the_space() {
        for (code, shift, mark) in [(KEY_DOT, false, "."), (KEY_COMMA, false, ","), (KEY_1, true, "!"), (KEY_SLASH, true, "?"), (KEY_SEMICOLON, false, ";"), (KEY_SEMICOLON, true, ":")] {
            let mut t = Test::new("us");
            t.type_keys(&[KEY_H, KEY_E]);
            t.typing.accept("hello");
            let out = if shift { t.right_click(code) } else { t.click(code) };
            assert_eq!(out, [Output::Replace { delete: " ".into(), text: mark.into() }], "{mark}");
        }
    }

    #[test]
    fn only_the_next_key_takes_the_space() {
        let mut t = Test::new("us");
        t.typing.accept("hello");
        t.click(KEY_A);
        assert_eq!(t.click(KEY_DOT)[0], text("."));
        // A second mark after the first one stays as typed: "hello.."
        t.typing.accept("hello");
        t.click(KEY_DOT);
        assert_eq!(t.click(KEY_DOT), [text(".")]);
    }

    #[test]
    fn other_characters_keep_the_space() {
        let mut t = Test::new("us");
        t.typing.accept("hello");
        assert_eq!(t.right_click(KEY_9), [text("(")]);
        t.typing.accept("hello");
        assert_eq!(t.click(KEY_MINUS), [text("-")]);
    }

    #[test]
    fn a_reset_or_backspace_cancels_taking_the_space() {
        let mut t = Test::new("us");
        t.typing.accept("hello");
        t.typing.end_word(false);
        assert_eq!(t.click(KEY_DOT), [text(".")]);
        t.typing.accept("hello");
        t.click(KEY_BACKSPACE);
        assert_eq!(t.click(KEY_DOT), [text(".")]);
    }

    #[test]
    fn a_space_keeps_the_word_for_next_words() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        assert_eq!(t.typing.previous(), None);
        t.click(KEY_SPACE);
        assert_eq!(t.typing.previous(), Some("hi"));
        // Typing the next word keeps it until that word is finished.
        t.type_keys(&[KEY_A]);
        assert_eq!(t.typing.previous(), Some("hi"));
    }

    #[test]
    fn finishing_the_next_word_learns_the_pair() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_I, KEY_SPACE, KEY_A, KEY_M]);
        let out = t.click(KEY_SPACE);
        assert!(out.contains(&Output::LearnPair("i".into(), "am".into())), "{out:?}");
        assert!(out.contains(&Output::Learn("am".into())));
        assert_eq!(t.typing.previous(), Some("am"));
    }

    #[test]
    fn an_accepted_suggestion_pairs_and_chains() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I, KEY_SPACE]);
        let out = t.typing.accept("there");
        assert!(out.contains(&Output::LearnPair("hi".into(), "there".into())), "{out:?}");
        assert_eq!(t.typing.previous(), Some("there"));
    }

    #[test]
    fn punctuation_enter_and_resets_end_the_chain() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I]);
        t.click(KEY_DOT);
        assert_eq!(t.typing.previous(), None);
        t.type_keys(&[KEY_H, KEY_I, KEY_SPACE]);
        t.click(KEY_ENTER);
        assert_eq!(t.typing.previous(), None);
        t.type_keys(&[KEY_H, KEY_I, KEY_SPACE]);
        t.typing.end_word(false);
        assert_eq!(t.typing.previous(), None);
        // After punctuation, the next word doesn't pair with the one before it.
        t.type_keys(&[KEY_H, KEY_I, KEY_DOT, KEY_SPACE, KEY_A, KEY_M]);
        assert!(!t.click(KEY_SPACE).iter().any(|o| matches!(o, Output::LearnPair(..))));
    }

    #[test]
    fn backspacing_the_space_ends_the_chain() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H, KEY_I, KEY_SPACE]);
        t.click(KEY_BACKSPACE);
        assert_eq!(t.typing.previous(), None);
    }

    #[test]
    fn password_fields_keep_no_previous_word_and_learn_no_pairs() {
        let mut t = Test::new("us");
        t.typing.sensitive = true;
        t.type_keys(&[KEY_I, KEY_SPACE, KEY_A, KEY_M]);
        assert_eq!(t.typing.previous(), None);
        assert_eq!(t.click(KEY_SPACE), [text(" ")]);
    }

    #[test]
    fn suggestion_clears_one_shot_shift() {
        let mut t = Test::new("us");
        t.type_keys(&[KEY_H]);
        t.arm(MOD_SHIFT_L);
        t.typing.accept("hello");
        assert!(!t.typing.shift_active());
    }

    #[test]
    fn without_a_keymap_keys_go_out_as_keys() {
        let mut typing = Typing::new();
        let out = typing.key(find(KEY_A), false, None);
        assert_eq!(out, [Output::Key { code: KEY_A, held: vec![] }]);
    }
}
