//! Words that the host adds for a match.

use crate::dict::SHORTEST_WORD;
use serde::Serialize;
use std::collections::HashSet;

/// The longest list that can be pasted, in characters. It's kept in memory for as long as the room is open.
pub const MAX_TEXT: usize = 20_000;
/// No game has the tiles for much more, and the page has no space for it.
const LONGEST_WORD: usize = 24;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AddedWords {
    /// In lower case, each of them once.
    words: Vec<String>,
    /// What was pasted but can't be a word in this game, as it was written.
    left_out: Vec<String>,
}

impl AddedWords {
    /// Reads a list with spaces, commas, semicolons or new lines between the words. Hyphens and other
    /// marks don't count, so T-Rex is TREX. Numbers by themselves are skipped, as in a numbered list.
    /// Nothing if the text is longer than `MAX_TEXT`.
    pub fn parse(text: &str) -> Option<Self> {
        if text.chars().count() > MAX_TEXT {
            return None;
        }
        let mut added = Self::default();
        let mut seen = HashSet::new();
        for written in text.split(|c: char| c.is_whitespace() || ",;".contains(c)) {
            let word: String = written.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
            if !word.contains(char::is_alphabetic) || !seen.insert(word.clone()) {
                continue;
            }
            if (SHORTEST_WORD..=LONGEST_WORD).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase()) {
                added.words.push(word);
            } else {
                added.left_out.push(written.to_string());
            }
        }
        Some(added)
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.words.iter().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lists_however_they_are_written() {
        let added = AddedWords::parse("1. Yeet\n2. T-Rex, don't;yeet \u{2022} \"rizz\"\r\n\n- ab café mp3 ").unwrap();
        assert_eq!(added.iter().collect::<Vec<_>>(), ["yeet", "trex", "dont", "rizz"]);
        assert_eq!(added.left_out, ["ab", "café", "mp3"]);
        assert_eq!(AddedWords::parse(" ,\n"), Some(AddedWords::default()));
        assert_eq!(AddedWords::parse(&"a".repeat(MAX_TEXT + 1)), None);
    }

    #[test]
    fn words_have_a_longest_length() {
        let (fits, too_long) = ("a".repeat(LONGEST_WORD), "a".repeat(LONGEST_WORD + 1));
        let added = AddedWords::parse(&format!("{fits} {too_long}")).unwrap();
        assert_eq!((added.words, added.left_out), (vec![fits], vec![too_long]));
    }
}
