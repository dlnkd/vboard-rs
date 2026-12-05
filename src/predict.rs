//! Word suggestions ranked by frequency, boosted by words you use.
//!
//! Only words already in the dictionary are learned, so nothing you type
//! outside it (names, passwords, ...) is ever written to disk.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// A suggestion is shown only if clicking it saves at least this many clicks
/// over typing the rest of the word and a space. A suggestion click also
/// costs a trip to the strip and reading the choices, so saving one click
/// ("help" after "hel") is worth less than just clicking the next letter.
const MIN_CLICKS_SAVED: usize = 2;

struct Word {
    /// Lowercase, apostrophes removed: what typed prefixes are matched against.
    key: String,
    /// Display form, e.g. "don't", "I'm", "John".
    form: String,
    base: f32,
}

pub struct Predictor {
    words: Vec<Word>,
    learned: HashMap<String, u32>,
    learned_path: PathBuf,
    dirty: bool,
}

fn key_of(word: &str) -> String {
    word.chars().filter(|c| *c != '\'').flat_map(char::to_lowercase).collect()
}

impl Predictor {
    pub fn load(words_path: Option<PathBuf>, learned_path: PathBuf) -> Self {
        let mut words: Vec<Word> = words_path
            .and_then(|path| fs::read_to_string(path).ok())
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (form, count) = line.split_once(' ')?;
                let count: f32 = count.trim().parse().ok()?;
                Some(Word { key: key_of(form), form: form.to_string(), base: count.max(1.0).ln() })
            })
            .collect();
        words.sort_by(|a, b| a.key.cmp(&b.key));

        let learned = fs::read_to_string(&learned_path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (word, count) = line.split_once(' ')?;
                Some((word.to_string(), count.trim().parse().ok()?))
            })
            .collect();

        Predictor { words, learned, learned_path, dirty: false }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    fn score(&self, word: &Word) -> f32 {
        let used = self.learned.get(&word.form).copied().unwrap_or(0) as f32;
        word.base + 4.0 * (1.0 + used).ln()
    }

    /// Up to `limit` completions of `typed`, best first, matching its case.
    pub fn suggest(&self, typed: &str, limit: usize) -> Vec<String> {
        let key = key_of(typed);
        if key.is_empty() {
            return Vec::new();
        }
        let start = self.words.partition_point(|w| w.key.as_str() < key.as_str());
        let mut matches: Vec<(String, f32)> = self.words[start..]
            .iter()
            .take_while(|w| w.key.starts_with(&key))
            .map(|w| (match_case(typed, &w.form), self.score(w)))
            .filter(|(shown, _)| clicks_saved(typed, shown) >= MIN_CLICKS_SAVED)
            .collect();
        matches.sort_by(|a, b| b.1.total_cmp(&a.1));
        matches.truncate(limit);
        matches.into_iter().map(|(shown, _)| shown).collect()
    }

    /// Suggestions for `typed` in `previous.len()` fixed slots. A word already
    /// shown keeps its slot while it is still a suggestion, so a target the
    /// pointer is heading for doesn't move; freed slots take the best new
    /// words. Pass empty slots to start a new word.
    pub fn arrange(&self, typed: &str, previous: &[Option<String>]) -> Vec<Option<String>> {
        keep_slots(previous, self.suggest(typed, usize::MAX))
    }

    /// Note that `word` was used, if it is a dictionary word.
    pub fn learn(&mut self, word: &str) {
        let key = key_of(word);
        let start = self.words.partition_point(|w| w.key.as_str() < key.as_str());
        let found = self.words[start..]
            .iter()
            .take_while(|w| w.key == key)
            .find(|w| w.form.eq_ignore_ascii_case(word) || w.form == word);
        if let Some(found) = found {
            *self.learned.entry(found.form.clone()).or_insert(0) += 1;
            self.dirty = true;
        }
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        if let Some(dir) = self.learned_path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let mut rows: Vec<_> = self.learned.iter().collect();
        rows.sort();
        let text: String = rows.iter().map(|(w, c)| format!("{w} {c}\n")).collect();
        if crate::config::write_atomic(&self.learned_path, &text).is_ok() {
            self.dirty = false;
        }
    }
}

/// Put `ranked` (best first) into `previous.len()` slots, leaving each
/// previously shown word where it was if it is still in `ranked`. Matching
/// ignores case, so "hello" can become "HELLO" in place as the typed case changes.
fn keep_slots(previous: &[Option<String>], ranked: Vec<String>) -> Vec<Option<String>> {
    let mut ranked: Vec<Option<String>> = ranked.into_iter().map(Some).collect();
    let mut slots: Vec<Option<String>> = previous
        .iter()
        .map(|old| {
            let old = old.as_ref()?;
            let found = ranked.iter().position(|r| r.as_ref().is_some_and(|r| r.to_lowercase() == old.to_lowercase()))?;
            ranked[found].take()
        })
        .collect();
    let mut fresh = ranked.into_iter().flatten();
    for slot in slots.iter_mut().filter(|s| s.is_none()) {
        *slot = fresh.next();
    }
    slots
}

/// Clicks saved by accepting `suggestion` (one click) instead of typing it:
/// Backspace back to the common prefix, the rest of the word, and a space.
fn clicks_saved(typed: &str, suggestion: &str) -> usize {
    let common = typed.chars().zip(suggestion.chars()).take_while(|(a, b)| a == b).count();
    let by_hand = typed.chars().count() - common + suggestion.chars().count() - common + 1;
    by_hand.saturating_sub(1)
}

/// "Hel" + "hello" -> "Hello"; "HEL" + "hello" -> "HELLO"; keeps "I'm" as is.
fn match_case(typed: &str, form: &str) -> String {
    let mut typed_chars = typed.chars().filter(|c| c.is_alphabetic());
    let first_upper = typed_chars.next().is_some_and(char::is_uppercase);
    let rest: Vec<char> = typed_chars.collect();
    if first_upper && !rest.is_empty() && rest.iter().all(|c| c.is_uppercase()) {
        return form.to_uppercase();
    }
    if first_upper {
        let mut chars = form.chars();
        if let Some(first) = chars.next() {
            return first.to_uppercase().chain(chars).collect();
        }
    }
    form.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn predictor() -> Predictor {
        let words = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data/words.txt"));
        Predictor::load(Some(words), PathBuf::from("/nonexistent/learned.txt"))
    }

    #[test]
    fn ranks_by_frequency() {
        let p = predictor();
        assert_eq!(p.suggest("hel", 3)[0], "hello");
        assert_eq!(p.suggest("th", 1), vec!["that"]);
    }

    #[test]
    fn apostrophes_and_case() {
        let p = predictor();
        assert_eq!(p.suggest("dont", 1), vec!["don't"]);
        assert_eq!(p.suggest("Hel", 1), vec!["Hello"]);
        assert_eq!(p.suggest("HEL", 1), vec!["HELLO"]);
        assert_eq!(p.suggest("im", 1), vec!["I'm"]);
    }

    #[test]
    fn learning_boosts() {
        let mut p = predictor();
        let before = p.suggest("hel", 1);
        assert_eq!(before, vec!["hello"]);
        for _ in 0..3 {
            p.learn("helping");
        }
        assert_eq!(p.suggest("hel", 1), vec!["helping"]);
        p.learn("xqzzyv"); // not a dictionary word: never stored
        assert!(!p.learned.contains_key("xqzzyv"));
    }

    #[test]
    fn only_suggestions_that_save_two_clicks() {
        let p = predictor();
        // "help" after "hel" saves one click ("p", space) over typing it.
        assert!(!p.suggest("hel", 5).contains(&"help".to_string()));
        assert!(!p.suggest("th", 5).contains(&"the".to_string()));
        // Corrections still show: typing them by hand needs Backspace too.
        assert_eq!(p.suggest("dont", 5), vec!["don't"]);
        assert_eq!(clicks_saved("hel", "help"), 1);
        assert_eq!(clicks_saved("hel", "hello"), 2);
        assert_eq!(clicks_saved("dont", "don't"), 3);
        assert_eq!(clicks_saved("hello", "hello"), 0);
    }

    #[test]
    fn shown_words_keep_their_slots() {
        let s = |w: &str| Some(w.to_string());
        // "helped" and "helping" stay put; "help" left, so its slot takes the best new word.
        let previous = [s("hello"), s("help"), s("helping"), None];
        let ranked = vec!["helped".to_string(), "hello".to_string(), "helping".to_string(), "helix".to_string()];
        assert_eq!(keep_slots(&previous, ranked), [s("hello"), s("helped"), s("helping"), s("helix")]);
        // Case changes in place.
        assert_eq!(keep_slots(&[s("hello"), None], vec!["HELP".into(), "HELLO".into()]), [s("HELLO"), s("HELP")]);
        // Not enough words: slots stay empty.
        assert_eq!(keep_slots(&[None, None], vec!["hello".into()]), [s("hello"), None]);
    }

    #[test]
    fn typing_on_keeps_suggestions_in_place() {
        let p = predictor();
        let empty = vec![None; 5];
        let first = p.arrange("hel", &empty);
        let next = p.arrange("help", &first);
        for (a, b) in first.iter().zip(&next) {
            if let (Some(a), Some(b)) = (a, b)
                && b.starts_with("help")
                && a.starts_with("help")
            {
                assert_eq!(a, b, "a word that is still suggested moved");
            }
        }
        assert!(next.iter().flatten().all(|w| w.starts_with("help")));
    }
}
