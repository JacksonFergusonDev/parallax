//! How text becomes the words the index holds, the same way for a book and for
//! what someone types: no case, no accents, and one word per character in
//! scripts written without spaces.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    /// As indexed.
    pub folded: String,
    /// Where it is in the text it came from.
    pub at: Range<usize>,
}

/// Chinese, Japanese and Korean, and the South-East Asian scripts, are matched
/// character by character, so any run of them can be found.
pub(crate) fn is_unspaced(c: char) -> bool {
    matches!(c,
        '\u{0e00}'..='\u{0eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}'
        | '\u{2e80}'..='\u{2fff}' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}'
        | '\u{ff66}'..='\u{ff9f}' | '\u{20000}'..='\u{3ffff}')
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || is_combining_mark(c) || matches!(c, '\u{e000}'..='\u{f8ff}')
}

/// Accents on Latin, Greek and Cyrillic letters, and the optional points of
/// Hebrew and Arabic. Marks that carry meaning, such as Japanese voicing or
/// Indic vowels, stay.
fn is_accent(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036f}' | '\u{0591}'..='\u{05c7}' | '\u{064b}'..='\u{065f}')
}

fn fold(text: &str) -> String {
    text.nfkd()
        .filter(|&c| is_word(c) && !is_accent(c))
        .flat_map(char::to_lowercase)
        .fold(String::new(), |mut out, c| {
            match c {
                // A final sigma and a sharp s are typed both ways, and a
                // dotless i is often typed with its dot.
                'ς' => out.push('σ'),
                'ß' => out.push_str("ss"),
                'ı' => out.push('i'),
                c => out.push(c),
            }
            out
        })
}

pub(crate) fn words(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut start = None;
    let mut unspaced = false;
    let mut finish = |from: usize, to: usize| {
        let folded = fold(&text[from..to]);
        if !folded.is_empty() {
            out.push(Word {
                folded,
                at: from..to,
            });
        }
    };
    for (i, c) in text.char_indices() {
        if !is_word(c) {
            if let Some(from) = start.take() {
                finish(from, i);
            }
        } else if let Some(from) = start {
            // Marks stay with the character they're on.
            if !is_combining_mark(c) && (unspaced || is_unspaced(c)) {
                finish(from, i);
                start = Some(i);
                unspaced = is_unspaced(c);
            }
        } else {
            start = Some(i);
            unspaced = is_unspaced(c);
        }
    }
    if let Some(from) = start {
        finish(from, text.len());
    }
    out
}

/// The words of `text`, as the index stores them.
pub(crate) fn indexed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in words(text) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&word.folded);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_case_and_accents() {
        assert_eq!(indexed("Crème BRÛLÉE, naïve!"), "creme brulee naive");
        assert_eq!(indexed("Cre\u{300}me"), "creme");
        assert_eq!(indexed("don’t — don't"), "don t don t");
        assert_eq!(indexed("ﬁn ①"), "fin 1");
    }

    #[test]
    fn letters_written_two_ways_match() {
        assert_eq!(indexed("ὈΔΟΣ ὁδός"), "οδοσ οδοσ", "final sigma");
        assert_eq!(indexed("Straße STRASSE ẞ"), "strasse strasse ss");
        assert_eq!(indexed("kapı KAPI"), "kapi kapi");
    }

    #[test]
    fn splits_scripts_written_without_spaces() {
        assert_eq!(indexed("我们abc看"), "我 们 abc 看");
        assert_eq!(words("が").len(), 1);
        assert_eq!(indexed("か"), "か");
        assert_ne!(indexed("が"), indexed("か"), "voicing is not an accent");
        assert_eq!(indexed("की"), "की", "Indic vowels stay");
    }

    #[test]
    fn words_point_back_into_the_text() {
        let text = "A café.";
        let at: Vec<_> = words(text).into_iter().map(|w| &text[w.at]).collect();
        assert_eq!(at, ["A", "café"]);
    }
}
