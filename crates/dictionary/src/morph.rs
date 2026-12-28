//! Query normalization and English morphological lemmatization.
//!
//! Combines WordNet's irregular exception tables with Princeton WordNet's
//! inflectional detachment rules (plus doubled-consonant, silent-e, and
//! possessive handling) so inflected words found in prose resolve cleanly.

use crate::format::{Index, PartOfSpeech};

/// Cheap byte-length guard checked before normalization or thread dispatch.
pub const MAX_QUERY_BYTES: usize = 256;
/// Maximum character count accepted from untrusted reader selections.
const MAX_QUERY_CHARS: usize = 64;
/// Maximum space-separated words in a dictionary lookup.
const MAX_QUERY_WORDS: usize = 4;

/// A candidate base lemma paired with an optional POS restriction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) lemma: String,
    pub(crate) pos: Option<PartOfSpeech>,
    /// True when produced by WordNet's curated irregular exception tables.
    pub(crate) from_exception: bool,
    /// True when produced by English plural-noun detachment (e.g. `arms` -> `arm`).
    pub(crate) from_noun_plural: bool,
}

/// Cleans punctuation, smart apostrophes, whitespace and possessives from a
/// reader selection. Returns `None` if the query is empty or not a plausible
/// dictionary term.
pub(crate) fn normalize(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.len() > MAX_QUERY_BYTES {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_QUERY_CHARS {
        return None;
    }

    // Normalize curly apostrophes and dashes before stripping outer punctuation.
    let mut cleaned = String::with_capacity(trimmed.len());
    let mut last_space = false;
    for ch in trimmed.chars() {
        let mapped = match ch {
            '\u{2018}' | '\u{2019}' | '\u{02BC}' => '\'',
            '\u{2010}' | '\u{2011}' | '\u{2013}' | '\u{2014}' => '-',
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if mapped == ' ' {
            if !last_space {
                cleaned.push(' ');
                last_space = true;
            }
        } else {
            cleaned.push(mapped);
            last_space = false;
        }
    }

    let stripped = cleaned.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
    // Strip outer quotes/apostrophes, keeping trailing `s'` for plural possessives.
    let stripped = stripped.trim_start_matches('\'');
    let lower = stripped.to_lowercase();

    // Strip English possessives ("captain's" -> "captain", "dogs'" -> "dogs").
    let without_possessive = if let Some(stem) = lower.strip_suffix("'s") {
        stem
    } else if let Some(stem) = lower.strip_suffix('\'') {
        stem
    } else {
        lower.as_str()
    };

    let final_str = without_possessive
        .trim_matches(|c: char| !c.is_alphanumeric())
        .trim();
    if final_str.is_empty()
        || !final_str.chars().any(char::is_alphabetic)
        || final_str.split_whitespace().count() > MAX_QUERY_WORDS
    {
        return None;
    }

    Some(final_str.to_owned())
}

/// Generates exact and hyphen/space spelling variants for a normalized query.
pub(crate) fn spelling_variants(term: &str) -> Vec<String> {
    let mut variants = vec![term.to_owned()];
    if term.contains('-') {
        variants.push(term.replace('-', " "));
        variants.push(term.replace('-', ""));
    }
    if term.contains(' ') {
        variants.push(term.replace(' ', "-"));
    }
    variants
}

/// Generates morphological base-form candidates for `term` using WordNet's
/// exception tables first and then English inflectional suffix rules.
pub(crate) fn morph_candidates(index: &Index, term: &str) -> Vec<Candidate> {
    morph_candidates_inner(index, term, true)
}

fn morph_candidates_inner(index: &Index, term: &str, allow_compounds: bool) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut push =
        |lemma: String, pos: Option<PartOfSpeech>, from_exception: bool, from_noun_plural: bool| {
            if lemma == term || lemma.is_empty() {
                return;
            }
            if let Some(existing) = out
                .iter_mut()
                .find(|c: &&mut Candidate| c.lemma == lemma && c.pos == pos)
            {
                existing.from_exception |= from_exception;
                existing.from_noun_plural |= from_noun_plural;
                return;
            }
            out.push(Candidate {
                lemma,
                pos,
                from_exception,
                from_noun_plural,
            });
        };

    // 1. Irregular exception tables (highest confidence).
    for (pos, base) in index.exceptions_for(term) {
        push(base.to_owned(), Some(pos), true, false);
    }

    // 2. Inflectional suffix rules, patterned after WordNet's `morph.c`.
    // Nouns
    for &(suffix, replacement) in &[
        ("ses", "s"),
        ("xes", "x"),
        ("zes", "z"),
        ("ches", "ch"),
        ("shes", "sh"),
        ("men", "man"),
        ("ies", "y"),
        ("ves", "f"),
        ("ves", "fe"),
        ("s", ""),
    ] {
        // Avoid stripping the final 's' from words ending in "ss" ("glass" -> "glas").
        if suffix == "s" && term.ends_with("ss") {
            continue;
        }
        if let Some(base) = replace_suffix(term, suffix, replacement) {
            push(base, Some(PartOfSpeech::Noun), false, true);
        }
    }

    // Verbs: choose silent-e vs bare stem order based on stem orthography so
    // "singing" tries "sing" before "singe", while "hoping"/"making" try
    // "hope"/"make" before "hop"/"mak".
    for &(suffix, replacement) in &[("ies", "y"), ("s", "")] {
        if suffix == "s" && term.ends_with("ss") {
            continue;
        }
        if let Some(base) = replace_suffix(term, suffix, replacement) {
            push(base, Some(PartOfSpeech::Verb), false, false);
        }
    }
    for suffix in ["es", "ed", "ing"] {
        if let Some(stem) = term.strip_suffix(suffix) {
            let order = if prefers_silent_e(stem) {
                ["e", ""]
            } else {
                ["", "e"]
            };
            for replacement in order {
                if let Some(base) = replace_suffix(term, suffix, replacement) {
                    push(base, Some(PartOfSpeech::Verb), false, false);
                }
            }
        }
    }
    // Doubled final consonant in verbs: stopped -> stop, running -> run.
    for suffix in ["ed", "ing"] {
        if let Some(stem) = term.strip_suffix(suffix)
            && let Some(undoubled) = undouble_final_consonant(stem)
        {
            push(undoubled, Some(PartOfSpeech::Verb), false, false);
        }
    }

    // Adjectives (comparatives & superlatives)
    for &(suffix, replacement) in &[("ier", "y"), ("iest", "y")] {
        if let Some(base) = replace_suffix(term, suffix, replacement) {
            push(base, Some(PartOfSpeech::Adjective), false, false);
        }
    }
    for suffix in ["er", "est"] {
        if let Some(stem) = term.strip_suffix(suffix) {
            let order = if prefers_silent_e(stem) {
                ["e", ""]
            } else {
                ["", "e"]
            };
            for replacement in order {
                if let Some(base) = replace_suffix(term, suffix, replacement) {
                    push(base, Some(PartOfSpeech::Adjective), false, false);
                }
            }
            if let Some(undoubled) = undouble_final_consonant(stem) {
                push(undoubled, Some(PartOfSpeech::Adjective), false, false);
            }
        }
    }

    // 3. Multi-word and hyphenated compounds: lemmatize either the head (first)
    // word ("mothers-in-law" -> "mother-in-law", "passers-by" -> "passer-by")
    // or the final word ("high schools" -> "high school").
    if allow_compounds {
        for sep in [' ', '-'] {
            if let Some((prefix, last)) = term.rsplit_once(sep) {
                for cand in morph_candidates_inner(index, last, false) {
                    push(
                        format!("{prefix}{sep}{}", cand.lemma),
                        cand.pos,
                        cand.from_exception,
                        cand.from_noun_plural,
                    );
                }
            }
            if let Some((first, rest)) = term.split_once(sep) {
                for cand in morph_candidates_inner(index, first, false) {
                    push(
                        format!("{}{sep}{rest}", cand.lemma),
                        cand.pos,
                        cand.from_exception,
                        cand.from_noun_plural,
                    );
                }
            }
        }
    }

    out
}

/// Whether a bare stem before `-ing`/`-ed`/`-es`/`-er`/`-est` looks like it
/// dropped a silent final `e` (single vowel + single consonant, e.g. `mak` in
/// `making`, `hop` in `hoping`, `car` in `caring`) rather than a cluster like
/// `sing` in `singing` or a vowel digraph like `read` in `reading`.
fn prefers_silent_e(stem: &str) -> bool {
    let bytes = stem.as_bytes();
    let len = bytes.len();
    if len < 2 {
        return false;
    }
    let last = bytes[len - 1];
    let prev = bytes[len - 2];
    let is_vowel = |b: u8| matches!(b, b'a' | b'e' | b'i' | b'o' | b'u');
    if !last.is_ascii_alphabetic() || is_vowel(last) || matches!(last, b'w' | b'x' | b'y') {
        return false;
    }
    if !is_vowel(prev) {
        return false;
    }
    // Reject vowel digraphs ("read", "eat", "boat") where the bare stem is primary.
    if len >= 3 && is_vowel(bytes[len - 3]) {
        return false;
    }
    true
}

fn replace_suffix(word: &str, suffix: &str, replacement: &str) -> Option<String> {
    let stem = word.strip_suffix(suffix)?;
    if stem.len() + replacement.len() < 2 {
        return None;
    }
    let mut out = String::with_capacity(stem.len() + replacement.len());
    out.push_str(stem);
    out.push_str(replacement);
    Some(out)
}

fn undouble_final_consonant(stem: &str) -> Option<String> {
    let bytes = stem.as_bytes();
    if bytes.len() < 3 {
        return None;
    }
    let last = bytes[bytes.len() - 1];
    let prev = bytes[bytes.len() - 2];
    if last == prev
        && last.is_ascii_alphabetic()
        && !matches!(last, b'a' | b'e' | b'i' | b'o' | b'u')
    {
        return Some(stem[..stem.len() - 1].to_owned());
    }
    None
}
