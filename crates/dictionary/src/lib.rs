//! Bundled offline English dictionary built from Princeton WordNet 3.1.
//!
//! Data is embedded via `include_bytes!` and indexed lazily on first lookup
//! using `OnceLock`, keeping application startup cost at zero. Glosses remain
//! zstd-compressed in fixed chunks and are decoded on demand per lookup.

#![forbid(unsafe_code)]

mod format;
mod morph;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use serde::Serialize;

use format::Index;
pub use format::PartOfSpeech;
pub use morph::MAX_QUERY_BYTES;

const INDEX_ZST: &[u8] = include_bytes!("../data/index.zst");
const SHARDS: [&[u8]; 2] = [
    include_bytes!("../data/senses-0.zst"),
    include_bytes!("../data/senses-1.zst"),
];

/// Maximum synonyms shown per sense to keep reader popovers concise.
const MAX_SYNONYMS: usize = 6;
/// Maximum headwords returned for a single lookup (exact lemma plus key base forms).
const MAX_ENTRIES: usize = 3;

/// One meaning of a word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Sense {
    pub definition: String,
    pub examples: Vec<String>,
    pub synonyms: Vec<String>,
}

/// Senses grouped under one part of speech.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct PosGroup {
    pub part_of_speech: PartOfSpeech,
    pub senses: Vec<Sense>,
}

/// Dictionary entry for one resolved headword (lemma).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct DictionaryEntry {
    pub lemma: String,
    pub display_lemma: String,
    pub groups: Vec<PosGroup>,
}

/// Result returned for a lookup query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LookupResult {
    /// Original query string passed by the caller.
    pub query: String,
    /// Normalized term that was matched.
    pub matched: String,
    /// Matched entries, exact lemma first, followed by inflected base forms
    /// when irregular or contributing additional parts of speech.
    pub entries: Vec<DictionaryEntry>,
}

/// Summary counts of the embedded dictionary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DictionaryStats {
    pub lemmas: usize,
    pub synsets: usize,
    pub exceptions: usize,
}

/// Decodes an untrusted raw dictionary index and exercises lookups against it.
/// Exposed only for fuzz tests in `tests/fuzz.rs`.
#[doc(hidden)]
pub fn fuzz_decode_raw(raw: &[u8]) {
    if let Ok(idx) = Index::decode_raw(raw) {
        let mut cache = HashMap::new();
        if let Some(sids) = idx.synsets_for("cat") {
            let _ = idx.load_synsets(&[raw], sids, &mut cache);
        }
        let _ = idx.exceptions_for("running");
        let _ = idx.pos_of(0);
    }
}

static INDEX: OnceLock<Index> = OnceLock::new();

fn index() -> &'static Index {
    INDEX.get_or_init(|| {
        Index::decode(INDEX_ZST).expect("embedded WordNet dictionary index must be valid")
    })
}

/// Returns summary statistics for the embedded dictionary.
pub fn stats() -> DictionaryStats {
    let idx = index();
    DictionaryStats {
        lemmas: idx.lemma_count(),
        synsets: idx.synset_count(),
        exceptions: idx.exception_count(),
    }
}

/// Looks up an English word or short phrase (1 to 3 words) in the embedded
/// offline dictionary, applying morphological lemmatization for inflected forms.
pub fn lookup(query: &str) -> Option<LookupResult> {
    let matched = morph::normalize(query)?;
    let idx = index();

    let mut entries = Vec::new();
    let mut covered_pos = HashSet::new();
    let mut seen_lemmas = HashSet::new();
    let mut chunk_cache: HashMap<usize, String> = HashMap::new();

    // 1. Try exact spelling and hyphen/space variants.
    for variant in morph::spelling_variants(&matched) {
        if let Some(sids) = idx.synsets_for(&variant)
            && let Some(entry) = build_entry(idx, &variant, sids, None, &mut chunk_cache)
        {
            for group in &entry.groups {
                covered_pos.insert(group.part_of_speech);
            }
            seen_lemmas.insert(variant);
            entries.push(entry);
            break;
        }
    }

    // 2. Try morphological lemmatization (exception tables first, then suffix rules).
    // Irregular exception bases are always included even when the surface form
    // also exists as a separate lemma (for example "found" -> "find", "saw" ->
    // "see", "better" -> "good"/"well", "axes" -> "axis"). Regular plural noun
    // bases are also included for pluralia tantum like "arms" -> "arm" and
    // "glasses" -> "glass".
    let allow_plural_base = matched.ends_with('s')
        && !matched.ends_with("ss")
        && !matched.ends_with("us")
        && !matched.ends_with("is")
        && matched.len() >= 4;

    for variant in morph::spelling_variants(&matched) {
        for cand in morph::morph_candidates(idx, &variant) {
            if entries.len() >= MAX_ENTRIES {
                break;
            }
            let include_even_if_pos_covered = cand.from_exception
                || (cand.from_noun_plural && allow_plural_base && cand.lemma.len() >= 3);
            if let Some(pos) = cand.pos
                && !entries.is_empty()
                && covered_pos.contains(&pos)
                && !include_even_if_pos_covered
            {
                continue;
            }

            let found = morph::spelling_variants(&cand.lemma)
                .into_iter()
                .find_map(|form| {
                    if seen_lemmas.contains(&form) {
                        return None;
                    }
                    idx.synsets_for(&form).map(|sids| (form, sids))
                });
            let Some((resolved_lemma, sids)) = found else {
                continue;
            };

            let filter_pos = if entries.is_empty() || include_even_if_pos_covered {
                cand.pos
            } else {
                cand.pos.filter(|p| !covered_pos.contains(p))
            };
            if let Some(entry) =
                build_entry(idx, &resolved_lemma, sids, filter_pos, &mut chunk_cache)
            {
                for group in &entry.groups {
                    covered_pos.insert(group.part_of_speech);
                }
                seen_lemmas.insert(resolved_lemma);
                entries.push(entry);
            }
        }
        if entries.len() >= MAX_ENTRIES {
            break;
        }
    }

    if entries.is_empty() {
        return None;
    }

    Some(LookupResult {
        query: query.trim().to_owned(),
        matched,
        entries,
    })
}

fn build_entry(
    idx: &Index,
    lemma: &str,
    synset_ids: &[u32],
    only_pos: Option<PartOfSpeech>,
    chunk_cache: &mut HashMap<usize, String>,
) -> Option<DictionaryEntry> {
    let filtered: Vec<u32> = synset_ids
        .iter()
        .copied()
        .filter(|&sid| only_pos.is_none_or(|want| idx.pos_of(sid) == Some(want)))
        .collect();
    if filtered.is_empty() {
        return None;
    }

    let loaded = idx.load_synsets(&SHARDS, &filtered, chunk_cache);
    let mut by_pos: BTreeMap<PartOfSpeech, Vec<Sense>> = BTreeMap::new();
    let mut display_lemma: Option<String> = None;

    for sid in filtered {
        let Some(pos) = idx.pos_of(sid) else {
            continue;
        };
        let Some(raw) = loaded.get(&sid) else {
            continue;
        };

        let mut synonyms: Vec<String> = Vec::new();
        let mut synonym_keys: Vec<String> = Vec::new();
        for word in &raw.words {
            let word_lower = word.to_lowercase();
            if word_lower == lemma {
                if display_lemma.is_none() && word != lemma {
                    display_lemma = Some(word.clone());
                }
            } else if synonyms.len() < MAX_SYNONYMS && !synonym_keys.contains(&word_lower) {
                synonym_keys.push(word_lower);
                synonyms.push(word.clone());
            }
        }

        by_pos.entry(pos).or_default().push(Sense {
            definition: raw.definition.clone(),
            examples: raw.examples.clone(),
            synonyms,
        });
    }

    let groups: Vec<PosGroup> = by_pos
        .into_iter()
        .map(|(part_of_speech, senses)| PosGroup {
            part_of_speech,
            senses,
        })
        .collect();

    if groups.is_empty() {
        return None;
    }

    Some(DictionaryEntry {
        lemma: lemma.to_owned(),
        display_lemma: display_lemma.unwrap_or_else(|| lemma.to_owned()),
        groups,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lemmas_of(query: &str) -> Vec<String> {
        lookup(query)
            .unwrap_or_else(|| panic!("expected result for {query:?}"))
            .entries
            .into_iter()
            .map(|e| e.lemma)
            .collect()
    }

    #[test]
    fn embedded_dictionary_loads_full_wordnet() {
        let s = stats();
        assert!(s.lemmas > 140_000, "lemmas: {}", s.lemmas);
        assert!(s.synsets > 110_000, "synsets: {}", s.synsets);
        assert!(s.exceptions > 5_000, "exceptions: {}", s.exceptions);
    }

    #[test]
    fn looks_up_common_words_with_definitions_examples_and_synonyms() {
        let res = lookup("book").expect("book should exist");
        assert_eq!(res.entries[0].lemma, "book");
        let noun = res.entries[0]
            .groups
            .iter()
            .find(|g| g.part_of_speech == PartOfSpeech::Noun)
            .expect("book should have noun senses");
        assert!(!noun.senses.is_empty());
        assert!(!noun.senses[0].definition.is_empty());
        assert!(
            noun.senses.iter().any(|s| !s.examples.is_empty()),
            "expected at least one example sentence"
        );
        assert!(
            noun.senses.iter().any(|s| !s.synonyms.is_empty()),
            "expected at least one synonym"
        );
        assert!(
            res.entries[0]
                .groups
                .iter()
                .any(|g| g.part_of_speech == PartOfSpeech::Verb),
            "book should also have verb senses"
        );
    }

    #[test]
    fn resolves_irregular_inflections_even_when_surface_form_is_also_a_lemma() {
        assert_eq!(lemmas_of("children")[0], "child");
        assert_eq!(lemmas_of("went")[0], "go");
        assert_eq!(lemmas_of("mice")[0], "mouse");
        assert_eq!(lemmas_of("bought")[0], "buy");

        // High-frequency irregulars whose surface form is also an independent lemma.
        assert!(lemmas_of("found").contains(&"find".to_owned()));
        assert!(lemmas_of("saw").contains(&"see".to_owned()));
        assert!(lemmas_of("fell").contains(&"fall".to_owned()));
        assert!(lemmas_of("lay").contains(&"lie".to_owned()));
        let better = lemmas_of("better");
        assert!(better.contains(&"good".to_owned()), "better: {better:?}");
        assert!(better.contains(&"well".to_owned()), "better: {better:?}");
        assert!(lemmas_of("worse").contains(&"bad".to_owned()));
        assert!(lemmas_of("axes").contains(&"axis".to_owned()));
        assert!(lemmas_of("arms").contains(&"arm".to_owned()));
        assert!(lemmas_of("glasses").contains(&"glass".to_owned()));
    }

    #[test]
    fn resolves_regular_inflections_silent_e_and_doubled_consonants() {
        assert_eq!(lemmas_of("walked")[0], "walk");
        assert_eq!(lemmas_of("clapped")[0], "clap");
        assert!(lemmas_of("stopped").contains(&"stop".to_owned()));
        assert!(lemmas_of("making").contains(&"make".to_owned()));
        assert_eq!(lemmas_of("hoping")[0], "hope");
        assert!(
            lemmas_of("singing").contains(&"sing".to_owned()),
            "singing: {:?}",
            lemmas_of("singing")
        );
        assert_eq!(lemmas_of("carried")[0], "carry");
        assert_eq!(lemmas_of("boxes")[0], "box");
        assert_eq!(lemmas_of("wolves")[0], "wolf");
        assert_eq!(lemmas_of("happier")[0], "happy");
        assert_eq!(lemmas_of("hottest")[0], "hot");
    }

    #[test]
    fn running_includes_exact_and_base_verb() {
        let res = lookup("running").expect("running");
        assert_eq!(res.entries[0].lemma, "running");
        assert!(
            res.entries.iter().any(|e| {
                e.lemma == "run"
                    && e.groups
                        .iter()
                        .any(|g| g.part_of_speech == PartOfSpeech::Verb)
            }),
            "running should also surface verb senses of run"
        );
    }

    #[test]
    fn handles_punctuation_possessives_curly_apostrophes_and_compounds() {
        assert_eq!(lemmas_of("“riverbank,”")[0], "riverbank");
        assert_eq!(lemmas_of("captain's")[0], "captain");
        assert_eq!(lemmas_of("captain’s")[0], "captain");
        assert_eq!(lemmas_of("dogs’")[0], "dog");
        assert_eq!(lemmas_of("well-known")[0], "well-known");
        assert_eq!(lemmas_of("ice cream")[0], "ice cream");
        assert_eq!(lemmas_of("ice-cream")[0], "ice cream");
        assert!(
            lemmas_of("mothers-in-law").contains(&"mother-in-law".to_owned()),
            "mothers-in-law: {:?}",
            lemmas_of("mothers-in-law")
        );
        assert!(
            lemmas_of("passers-by").contains(&"passer-by".to_owned())
                || lemmas_of("passers-by").contains(&"passer by".to_owned()),
            "passers-by: {:?}",
            lemmas_of("passers-by")
        );
    }

    #[test]
    fn rejects_empty_unknown_and_overlong_queries() {
        assert!(lookup("").is_none());
        assert!(lookup("   ...  ").is_none());
        assert!(lookup("12345").is_none());
        assert!(lookup("xyzzyplughnotaword").is_none());
        assert!(lookup("one two three four five words").is_none());
        assert!(lookup(&"a".repeat(100)).is_none());
        assert!(lookup(&"a".repeat(MAX_QUERY_BYTES + 10)).is_none());
    }

    #[test]
    fn splits_glosses_cleanly() {
        let (def, ex) = format::split_gloss(
            r#"move fast; hurry along; "Don't run; you'll trip"; "The children ran home""#,
        );
        assert_eq!(def, "move fast; hurry along");
        assert_eq!(ex, vec!["Don't run; you'll trip", "The children ran home"]);
    }
}
