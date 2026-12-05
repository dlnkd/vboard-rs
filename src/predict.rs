//! Word suggestions ranked by frequency, boosted by words you use.
//!
//! Only words already in the dictionary are learned, so nothing you type
//! outside it (names, passwords, ...) is ever written to disk.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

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
        let mut matches: Vec<(&Word, f32)> = self.words[start..]
            .iter()
            .take_while(|w| w.key.starts_with(&key))
            .filter(|w| w.form != typed)
            .map(|w| (w, self.score(w)))
            .collect();
        matches.sort_by(|a, b| b.1.total_cmp(&a.1));
        matches.truncate(limit);
        matches.into_iter().map(|(w, _)| match_case(typed, &w.form)).collect()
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
        assert_eq!(p.suggest("hel", 3)[0], "help");
        assert!(p.suggest("hel", 5).contains(&"hello".to_string()));
        assert_eq!(p.suggest("th", 1), vec!["the"]);
    }

    #[test]
    fn apostrophes_and_case() {
        let p = predictor();
        assert_eq!(p.suggest("dont", 1), vec!["don't"]);
        assert_eq!(p.suggest("Hel", 1), vec!["Help"]);
        assert_eq!(p.suggest("HEL", 1), vec!["HELP"]);
        assert_eq!(p.suggest("im", 1), vec!["I'm"]);
    }

    #[test]
    fn learning_boosts() {
        let mut p = predictor();
        let before = p.suggest("hel", 1);
        assert_eq!(before, vec!["help"]);
        for _ in 0..3 {
            p.learn("hello");
        }
        assert_eq!(p.suggest("hel", 1), vec!["hello"]);
        p.learn("xqzzyv"); // not a dictionary word: never stored
        assert!(!p.learned.contains_key("xqzzyv"));
    }
}
