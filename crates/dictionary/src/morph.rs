//! Query normalization and English morphological lemmatization.
//!
//! Combines WordNet's irregular exception tables with Princeton WordNet's
//! inflectional detachment rules (plus doubled-consonant and possessive
//! handling) so inflected words found in prose resolve cleanly.

use crate::format::{Index, PartOfSpeech};

/// Maximum query length accepted from untrusted reader selections.
const MAX_QUERY_CHARS: usize = 64;
/// Maximum space-separated words in a dictionary lookup.
const MAX_QUERY_WORDS: usize = 4;

/// A candidate base lemma paired with an optional POS restriction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) lemma: String,
    pub(crate) pos: Option<PartOfSpeech>,
}

/// Cleans punctuation, smart apostrophes, whitespace and possessives from a
/// reader selection. Returns `None` if the query is empty or not a plausible
/// dictionary term.
pub(crate) fn normalize(raw: &str) -> Option<String> {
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
    let mut out = Vec::new();
    let mut push = |lemma: String, pos: Option<PartOfSpeech>| {
        if lemma == term || lemma.is_empty() {
            return;
        }
        if !out
            .iter()
            .any(|c: &Candidate| c.lemma == lemma && c.pos == pos)
        {
            out.push(Candidate { lemma, pos });
        }
    };

    // 1. Irregular exception tables (highest confidence).
    for (pos, base) in index.exceptions_for(term) {
        push(base.to_owned(), Some(pos));
    }

    // 2. Inflectional suffix rules, patterned after WordNet's `morph.c`.
    // Nouns
    for &(suffix, replacement) in &[
        ("s", ""),
        ("ses", "s"),
        ("xes", "x"),
        ("zes", "z"),
        ("ches", "ch"),
        ("shes", "sh"),
        ("men", "man"),
        ("ies", "y"),
        ("ves", "f"),
        ("ves", "fe"),
    ] {
        if let Some(base) = replace_suffix(term, suffix, replacement) {
            push(base, Some(PartOfSpeech::Noun));
        }
    }

    // Verbs
    for &(suffix, replacement) in &[
        ("s", ""),
        ("ies", "y"),
        ("es", "e"),
        ("es", ""),
        ("ed", "e"),
        ("ed", ""),
        ("ing", "e"),
        ("ing", ""),
    ] {
        if let Some(base) = replace_suffix(term, suffix, replacement) {
            push(base, Some(PartOfSpeech::Verb));
        }
    }
    // Doubled final consonant in verbs: stopped -> stop, running -> run.
    for suffix in ["ed", "ing"] {
        if let Some(stem) = term.strip_suffix(suffix)
            && let Some(undoubled) = undouble_final_consonant(stem)
        {
            push(undoubled, Some(PartOfSpeech::Verb));
        }
    }

    // Adjectives (comparatives & superlatives)
    for &(suffix, replacement) in &[
        ("er", ""),
        ("est", ""),
        ("er", "e"),
        ("est", "e"),
        ("ier", "y"),
        ("iest", "y"),
    ] {
        if let Some(base) = replace_suffix(term, suffix, replacement) {
            push(base, Some(PartOfSpeech::Adjective));
        }
    }
    for suffix in ["er", "est"] {
        if let Some(stem) = term.strip_suffix(suffix)
            && let Some(undoubled) = undouble_final_consonant(stem)
        {
            push(undoubled, Some(PartOfSpeech::Adjective));
        }
    }

    // Multi-word compounds: lemmatize the final word (e.g. "high schools" -> "high school")
    // or the first word (e.g. "passers by" -> "passer by", "mothers-in-law").
    if let Some((prefix, last)) = term.rsplit_once(' ') {
        for cand in morph_candidates(index, last) {
            push(format!("{prefix} {}", cand.lemma), cand.pos);
        }
    }
    if let Some((first, rest)) = term.split_once(' ') {
        for cand in morph_candidates(index, first) {
            push(format!("{} {rest}", cand.lemma), cand.pos);
        }
    }

    out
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
