//! Where typed output goes: the Wayland input method when a text field is
//! focused, uinput key presses otherwise. Hides which path is used, and the
//! workaround for clients that drop input-method text without saying so.

use wayland_protocols::wp::input_method::zv1::client::zwp_input_method_context_v1::{self, ZwpInputMethodContextV1};

use crate::keymap::{self, SystemKeymap};
use crate::layout;
use crate::typing::Output;
use crate::uinput::Uinput;

// zwp_text_input_v1 content purpose / hints
const PURPOSE_PASSWORD: u32 = 8;
const HINT_SENSITIVE: u32 = 0x40 | 0x80;

/// What the app needs to know after an input-method context event.
#[derive(Debug, PartialEq, Eq)]
pub enum Notice {
    Nothing,
    /// The field changed: forget the word being typed.
    WordReset,
    /// The field is (or isn't) a password or other sensitive field.
    Sensitive(bool),
}

/// Whether a focused client still accepts input-method text.
///
/// Focus can leave a client's text field while its input-method context stays
/// active: a reset, then a new content type (Kickoff after Tab, or a hover
/// over its categories). Such a client drops commits without a word, so keys,
/// which follow focus like a real keyboard, are typed until its text changes.
#[derive(Default)]
struct Focus {
    seen_reset: bool,
    content: Option<(u32, u32)>,
    text: Option<String>,
    /// Byte offset of the cursor in `text`.
    cursor: usize,
    use_keys: bool,
}

impl Focus {
    fn reset(&mut self) {
        self.seen_reset = true;
    }

    fn content_type(&mut self, hint: u32, purpose: u32) {
        if self.seen_reset && self.content.is_some_and(|c| c != (hint, purpose)) {
            self.use_keys = true;
        }
        self.content = Some((hint, purpose));
    }

    fn surrounding_text(&mut self, text: String, cursor: u32) {
        if self.text.as_ref().is_some_and(|t| *t != text) {
            // The text changed, so a text field has focus again.
            self.use_keys = false;
        }
        self.cursor = cursor as usize;
        self.text = Some(text);
    }

    /// Whether the client reported `s` right before the cursor. A client that
    /// keeps this up to date also carries out requests to delete text; one
    /// that doesn't (Konsole reports "" once) ignores them.
    fn before_cursor_ends_with(&self, s: &str) -> bool {
        self.text.as_deref().and_then(|t| t.get(..self.cursor)).is_some_and(|before| before.ends_with(s))
    }
}

pub struct Sink {
    uinput: Uinput,
    context: Option<ZwpInputMethodContextV1>,
    /// Commits before KWin's first commit_state serial are dropped.
    serial: Option<u32>,
    focus: Focus,
}

impl Sink {
    pub fn new(uinput: Uinput) -> Self {
        Sink { uinput, context: None, serial: None, focus: Focus::default() }
    }

    pub fn uinput_available(&self) -> bool {
        self.uinput.available()
    }

    /// A text field got focus.
    pub fn activate(&mut self, context: ZwpInputMethodContextV1) {
        self.context = Some(context);
        self.serial = None;
        self.focus = Focus::default();
    }

    /// A text field lost focus. Returns whether it was the active one.
    pub fn deactivate(&mut self, context: &ZwpInputMethodContextV1) -> bool {
        let active = self.context.as_ref() == Some(context);
        if active {
            self.context = None;
            self.serial = None;
            self.focus = Focus::default();
        }
        context.destroy();
        active
    }

    /// An event on an input-method context.
    pub fn context_event(&mut self, context: &ZwpInputMethodContextV1, event: zwp_input_method_context_v1::Event) -> Notice {
        if self.context.as_ref() != Some(context) {
            return Notice::Nothing;
        }
        match event {
            zwp_input_method_context_v1::Event::CommitState { serial } => self.serial = Some(serial),
            zwp_input_method_context_v1::Event::ContentType { hint, purpose } => {
                self.focus.content_type(hint, purpose);
                return Notice::Sensitive(purpose == PURPOSE_PASSWORD || hint & HINT_SENSITIVE != 0);
            }
            zwp_input_method_context_v1::Event::Reset => {
                self.focus.reset();
                return Notice::WordReset;
            }
            zwp_input_method_context_v1::Event::SurroundingText { text, cursor, .. } => self.focus.surrounding_text(text, cursor),
            _ => {}
        }
        Notice::Nothing
    }

    /// Send `output`. `Output::Learn` and `Output::LearnPair` are not for the sink and are ignored.
    pub fn send(&mut self, output: Output, keymap: Option<&mut SystemKeymap>) {
        match output {
            Output::Text(text) => self.type_text(&text, keymap),
            Output::Key { code, held } => self.uinput.tap(code, &held),
            Output::Replace { delete, text } => match self.target() {
                Some((context, serial)) if self.focus.before_cursor_ends_with(&delete) => {
                    context.delete_surrounding_text(-(delete.len() as i32), delete.len() as u32);
                    context.commit_string(serial, text);
                }
                // All as keys, so the Backspaces can't arrive after the text.
                _ => {
                    for _ in delete.chars() {
                        self.uinput.tap(layout::KEY_BACKSPACE, &[]);
                    }
                    self.type_keys(&text, keymap);
                }
            },
            Output::Learn(_) | Output::LearnPair(..) => {}
        }
    }

    /// The context to commit to, unless typing keys is safer.
    fn target(&self) -> Option<(ZwpInputMethodContextV1, u32)> {
        match (&self.context, self.serial) {
            (Some(context), Some(serial)) if !self.focus.use_keys => Some((context.clone(), serial)),
            _ => None,
        }
    }

    fn type_text(&mut self, text: &str, keymap: Option<&mut SystemKeymap>) {
        if let Some((context, serial)) = self.target() {
            context.commit_string(serial, text.to_string());
            return;
        }
        self.type_keys(text, keymap);
    }

    /// Type `text` as key presses on the system layout.
    fn type_keys(&mut self, text: &str, keymap: Option<&mut SystemKeymap>) {
        let Some(km) = keymap else { return };
        let level3 = km.level3_code();
        for ch in text.chars() {
            let Some((strokes, _)) = km.plan_char(ch, false) else { continue };
            for stroke in strokes {
                let mut held = Vec::new();
                if stroke.shift {
                    held.push(keymap::shift_code());
                }
                if stroke.level3 {
                    held.extend(level3);
                }
                self.uinput.tap(stroke.code, &held);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Focus;

    const TEXT: (u32, u32) = (0, 0);
    const OTHER: (u32, u32) = (0, 3);

    #[test]
    fn a_new_field_uses_the_input_method() {
        let mut f = Focus::default();
        f.content_type(TEXT.0, TEXT.1);
        f.surrounding_text("".into(), 0);
        assert!(!f.use_keys);
    }

    #[test]
    fn reset_then_new_content_type_switches_to_keys() {
        let mut f = Focus::default();
        f.content_type(TEXT.0, TEXT.1);
        f.reset();
        f.content_type(OTHER.0, OTHER.1);
        assert!(f.use_keys);
    }

    #[test]
    fn same_content_type_after_reset_keeps_the_input_method() {
        let mut f = Focus::default();
        f.content_type(TEXT.0, TEXT.1);
        f.reset();
        f.content_type(TEXT.0, TEXT.1);
        assert!(!f.use_keys);
    }

    #[test]
    fn deleting_needs_the_text_before_the_cursor() {
        let mut f = Focus::default();
        assert!(!f.before_cursor_ends_with(" "));
        f.surrounding_text("".into(), 0); // Konsole
        assert!(!f.before_cursor_ends_with(" "));
        f.surrounding_text("hello there".into(), 6);
        assert!(f.before_cursor_ends_with(" "));
        f.surrounding_text("hello there".into(), 5);
        assert!(!f.before_cursor_ends_with(" "));
        // A cursor past the end, or inside a character, is ignored.
        f.surrounding_text("é".into(), 1);
        assert!(!f.before_cursor_ends_with(" "));
    }

    #[test]
    fn changed_text_returns_to_the_input_method() {
        let mut f = Focus::default();
        f.content_type(TEXT.0, TEXT.1);
        f.surrounding_text("ab".into(), 2);
        f.reset();
        f.content_type(OTHER.0, OTHER.1);
        f.surrounding_text("ab".into(), 2); // unchanged: still keys
        assert!(f.use_keys);
        f.surrounding_text("abc".into(), 3);
        assert!(!f.use_keys);
    }
}
