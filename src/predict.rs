//! Word suggestions ranked by frequency, boosted by words you use, and
//! next-word suggestions after a finished word, boosted by the pairs you type.
//!
//! Only words already in the dictionary are learned, so nothing you type
//! outside it (names, passwords, ...) is ever written to disk.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// A suggestion is shown only if clicking it saves at least this many clicks
/// over typing the rest of the word and a space. One shows every completion
/// ("help" after "hel" saves one: "p" and space); it hides only the word
/// already typed.
const MIN_CLICKS_SAVED: usize = 1;

struct Word {
    /// Lowercase, apostrophes removed: what typed prefixes are matched against.
    key: String,
    /// Display form, e.g. "don't", "I'm", "John".
    form: String,
    base: f32,
}

/// A word that often comes next, from `next.txt`.
struct Next {
    /// Index into `Predictor::words`.
    word: u32,
    base: f32,
}

/// Where the predictor's files are.
pub struct Paths {
    /// Dictionary with frequencies (`words.txt`).
    pub words: Option<PathBuf>,
    /// Common next words (`next.txt`).
    pub next: Option<PathBuf>,
    /// Words you used (`learned.txt`).
    pub learned: PathBuf,
    /// Word pairs you used (`learned_next.txt`).
    pub learned_next: PathBuf,
}

pub struct Predictor {
    words: Vec<Word>,
    /// Keyed by index into `words`, so each word is stored once.
    next: HashMap<u32, Vec<Next>>,
    learned: HashMap<String, u32>,
    /// Word -> words you typed after it -> count, in dictionary spelling.
    learned_next: HashMap<String, HashMap<String, u32>>,
    paths: Paths,
    dirty: bool,
}

fn key_of(word: &str) -> String {
    word.chars().filter(|c| *c != '\'').flat_map(char::to_lowercase).collect()
}

impl Predictor {
    pub fn load(paths: Paths) -> Self {
        let mut words: Vec<Word> = paths
            .words
            .as_ref()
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

        let learned = fs::read_to_string(&paths.learned)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (word, count) = line.split_once(' ')?;
                Some((word.to_string(), count.trim().parse().ok()?))
            })
            .collect();

        let mut learned_next: HashMap<String, HashMap<String, u32>> = HashMap::new();
        for line in fs::read_to_string(&paths.learned_next).unwrap_or_default().lines() {
            let mut fields = line.split(' ');
            if let (Some(a), Some(b), Some(count)) = (fields.next(), fields.next(), fields.next())
                && let Ok(count) = count.trim().parse()
            {
                learned_next.entry(a.to_string()).or_default().insert(b.to_string(), count);
            }
        }

        let mut predictor = Predictor { words, next: HashMap::new(), learned, learned_next, paths, dirty: false };
        predictor.load_next();
        predictor
    }

    /// Read `next.txt`: "how to:8957 many:4371 ...".
    fn load_next(&mut self) {
        let Some(text) = self.paths.next.as_ref().and_then(|path| fs::read_to_string(path).ok()) else { return };
        for line in text.lines() {
            let mut fields = line.split(' ');
            let Some(first) = fields.next().and_then(|w| self.find(w)) else { continue };
            let next: Vec<Next> = fields
                .filter_map(|field| {
                    let (word, count) = field.rsplit_once(':')?;
                    let count: f32 = count.parse().ok()?;
                    Some(Next { word: self.find(word)? as u32, base: count.max(1.0).ln() })
                })
                .collect();
            if !next.is_empty() {
                self.next.insert(first as u32, next);
            }
        }
    }

    /// The first dictionary entry spelled like `word` without apostrophes:
    /// "im" -> "I'm".
    fn find_key(&self, word: &str) -> Option<usize> {
        let key = key_of(word);
        let i = self.words.partition_point(|w| w.key.as_str() < key.as_str());
        (self.words.get(i)?.key == key).then_some(i)
    }

    /// The dictionary entry for `word`, ignoring case.
    fn find(&self, word: &str) -> Option<usize> {
        let key = key_of(word);
        let start = self.words.partition_point(|w| w.key.as_str() < key.as_str());
        self.words[start..]
            .iter()
            .take_while(|w| w.key == key)
            .position(|w| w.form == word || w.form.to_lowercase() == word.to_lowercase())
            .map(|i| start + i)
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

    /// Up to `limit` words to suggest after the finished word `previous`,
    /// best first: common next words, boosted by the ones you type after it.
    pub fn next_words(&self, previous: &str, limit: usize) -> Vec<String> {
        let Some(prev) = self.find(previous).or_else(|| self.find_key(previous)) else { return Vec::new() };
        let mut scores: HashMap<usize, f32> = HashMap::new();
        for next in self.next.get(&(prev as u32)).into_iter().flatten() {
            scores.insert(next.word as usize, next.base);
        }
        for (word, &count) in self.learned_next.get(&self.words[prev].form).into_iter().flatten() {
            if let Some(i) = self.find(word) {
                *scores.entry(i).or_insert(0.0) += 4.0 * (1.0 + count as f32).ln();
            }
        }
        let mut ranked: Vec<(usize, f32)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        ranked.into_iter().take(limit).map(|(i, _)| self.words[i].form.clone()).collect()
    }

    /// Note that `word` was used, if it is a dictionary word.
    pub fn learn(&mut self, word: &str) {
        if let Some(i) = self.find(word) {
            *self.learned.entry(self.words[i].form.clone()).or_insert(0) += 1;
            self.dirty = true;
        }
    }

    /// Note that `word` was typed right after `previous`, if both are
    /// dictionary words.
    pub fn learn_pair(&mut self, previous: &str, word: &str) {
        if let (Some(a), Some(b)) = (self.find(previous), self.find(word)) {
            let (a, b) = (self.words[a].form.clone(), self.words[b].form.clone());
            *self.learned_next.entry(a).or_default().entry(b).or_insert(0) += 1;
            self.dirty = true;
        }
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        if let Some(dir) = self.paths.learned.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let mut rows: Vec<_> = self.learned.iter().collect();
        rows.sort();
        let words: String = rows.iter().map(|(w, c)| format!("{w} {c}\n")).collect();
        let mut pairs: Vec<(&String, &String, &u32)> =
            self.learned_next.iter().flat_map(|(a, next)| next.iter().map(move |(b, c)| (a, b, c))).collect();
        pairs.sort();
        let pairs: String = pairs.iter().map(|(a, b, c)| format!("{a} {b} {c}\n")).collect();
        let saved = crate::config::write_atomic(&self.paths.learned, &words).is_ok()
            && crate::config::write_atomic(&self.paths.learned_next, &pairs).is_ok();
        if saved {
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
        let data = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/data"));
        Predictor::load(Paths {
            words: Some(data.join("words.txt")),
            next: Some(data.join("next.txt")),
            learned: PathBuf::from("/nonexistent/learned.txt"),
            learned_next: PathBuf::from("/nonexistent/learned_next.txt"),
        })
    }

    #[test]
    fn next_words_come_from_the_shipped_list() {
        let p = predictor();
        assert_eq!(p.next_words("how", 2), ["to", "many"]);
        assert_eq!(p.next_words("How", 1), ["to"]);
        assert_eq!(p.next_words("i", 1), ["don't"]);
        // Dictionary spelling: "im" finds "I'm".
        assert_eq!(p.next_words("im", 1), ["not"]);
        assert!(p.next_words("xqzzyv", 5).is_empty());
    }

    #[test]
    fn shipped_list_has_no_names() {
        let p = predictor();
        for word in ["see", "thank", "want", "tell", "ask", "with", "and"] {
            let next = p.next_words(word, 5);
            assert!(!next.iter().any(|w| ["Tom", "tom", "Mary", "Boston"].contains(&w.as_str())), "{word}: {next:?}");
        }
    }

    #[test]
    fn days_months_and_languages_are_kept() {
        let p = predictor();
        assert!(p.next_words("speak", 5).contains(&"English".to_string()));
        assert!(p.next_words("on", 5).len() == 5);
        assert!(!p.next_words("Monday", 5).is_empty());
        assert!(!p.next_words("December", 5).is_empty());
    }

    #[test]
    fn learned_pairs_boost_and_add_next_words() {
        let mut p = predictor();
        assert_ne!(p.next_words("how", 1), ["are"]);
        for _ in 0..30 {
            p.learn_pair("How", "are");
        }
        assert_eq!(p.next_words("how", 1), ["are"]);
        // A pair the shipped list doesn't have.
        for _ in 0..3 {
            p.learn_pair("speak", "English");
        }
        assert!(p.next_words("speak", 5).contains(&"English".to_string()));
        p.learn_pair("speak", "xqzzyv"); // not a dictionary word: never stored
        assert!(!p.learned_next["speak"].contains_key("xqzzyv"));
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

    #[test]
    fn suggestions_must_save_a_click() {
        let p = predictor();
        assert!(p.suggest("hel", 5).contains(&"help".to_string()));
        assert!(!p.suggest("hello", 5).contains(&"hello".to_string()));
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
        // Every word shown for "hel" that is still a suggestion for "help"
        // is in the same slot.
        for (i, word) in first.iter().enumerate() {
            if let Some(word) = word
                && next.contains(&Some(word.clone()))
            {
                assert_eq!(next[i].as_ref(), Some(word), "{word} moved");
            }
        }
        assert!(next.iter().flatten().all(|w| w.starts_with("help")));
    }
}
