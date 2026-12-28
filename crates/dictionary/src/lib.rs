//! Bundled offline English dictionary built from Princeton WordNet 3.1.
//!
//! Data is embedded via `include_bytes!` and indexed lazily on first lookup
//! using `OnceLock`, keeping application startup cost at zero. Glosses remain
//! zstd-compressed in fixed chunks and are decoded on demand per lookup.

#![forbid(unsafe_code)]

mod format;
mod morph;

use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

use serde::Serialize;

use format::Index;
pub use format::PartOfSpeech;

const INDEX_ZST: &[u8] = include_bytes!("../data/index.zst");
const SHARDS: [&[u8]; 2] = [
    include_bytes!("../data/senses-0.zst"),
    include_bytes!("../data/senses-1.zst"),
];

/// Maximum synonyms shown per sense to keep reader popovers concise.
const MAX_SYNONYMS: usize = 6;

/// One meaning of a word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sense {
    pub definition: String,
    pub examples: Vec<String>,
    pub synonyms: Vec<String>,
}

/// Senses grouped under one part of speech.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PosGroup {
    pub part_of_speech: PartOfSpeech,
    pub senses: Vec<Sense>,
}

/// Dictionary entry for one resolved headword (lemma).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryEntry {
    pub lemma: String,
    pub display_lemma: String,
    pub groups: Vec<PosGroup>,
}

/// Result returned for a lookup query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupResult {
    /// Original query string passed by the caller.
    pub query: String,
    /// Normalized term that was matched.
    pub matched: String,
    /// Matched entries, exact lemma first, followed by an inflected base form
    /// when it contributes additional parts of speech.
    pub entries: Vec<DictionaryEntry>,
}

/// Summary counts of the embedded dictionary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DictionaryStats {
    pub lemmas: usize,
    pub synsets: usize,
    pub exceptions: usize,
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

    // 1. Try exact spelling and hyphen/space variants.
    for variant in morph::spelling_variants(&matched) {
        if let Some(sids) = idx.synsets_for(&variant)
            && let Some(entry) = build_entry(idx, &variant, sids, None)
        {
            for group in &entry.groups {
                covered_pos.insert(group.part_of_speech);
            }
            seen_lemmas.insert(variant);
            entries.push(entry);
            break;
        }
    }

    // 2. Try morphological lemmatization (exception tables + suffix rules).
    // If an exact match already exists, only add an inflected base form when it
    // provides a part of speech the exact lemma did not cover (for example,
    // "running" has noun/adj entries directly and verb entries under "run").
    for variant in morph::spelling_variants(&matched) {
        for cand in morph::morph_candidates(idx, &variant) {
            if seen_lemmas.contains(&cand.lemma) {
                continue;
            }
            if let Some(pos) = cand.pos
                && !entries.is_empty()
                && covered_pos.contains(&pos)
            {
                continue;
            }
            let Some(sids) = idx.synsets_for(&cand.lemma) else {
                continue;
            };
            // Filter to the candidate's POS when restricted, or accept all if no
            // exact match was found.
            let filter_pos = if entries.is_empty() {
                cand.pos
            } else {
                cand.pos.filter(|p| !covered_pos.contains(p))
            };
            if let Some(entry) = build_entry(idx, &cand.lemma, sids, filter_pos) {
                for group in &entry.groups {
                    covered_pos.insert(group.part_of_speech);
                }
                seen_lemmas.insert(cand.lemma);
                entries.push(entry);
                if entries.len() >= 2 {
                    break;
                }
            }
        }
        if !entries.is_empty() && entries.len() >= 2 {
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
) -> Option<DictionaryEntry> {
    let filtered: Vec<u32> = synset_ids
        .iter()
        .copied()
        .filter(|&sid| only_pos.is_none_or(|want| idx.pos_of(sid) == Some(want)))
        .collect();
    if filtered.is_empty() {
        return None;
    }

    let loaded = idx.load_synsets(&SHARDS, &filtered);
    let mut by_pos: BTreeMap<PartOfSpeech, Vec<Sense>> = BTreeMap::new();
    let mut display_lemma: Option<String> = None;

    for sid in filtered {
        let Some(pos) = idx.pos_of(sid) else {
            continue;
        };
        let Some(raw) = loaded.get(&sid) else {
            continue;
        };

        let mut synonyms = Vec::new();
        for word in &raw.words {
            if word.eq_ignore_ascii_case(lemma) {
                if display_lemma.is_none() && word != lemma {
                    display_lemma = Some(word.clone());
                }
            } else if synonyms.len() < MAX_SYNONYMS
                && !synonyms
                    .iter()
                    .any(|s: &String| s.eq_ignore_ascii_case(word))
            {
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
    fn resolves_irregular_inflections_from_exception_tables() {
        let children = lookup("children").expect("children");
        assert_eq!(children.entries[0].lemma, "child");

        let went = lookup("went").expect("went");
        assert_eq!(went.entries[0].lemma, "go");

        let mice = lookup("mice").expect("mice");
        assert_eq!(mice.entries[0].lemma, "mouse");

        let bought = lookup("bought").expect("bought");
        assert_eq!(bought.entries[0].lemma, "buy");
    }

    #[test]
    fn resolves_regular_inflections_and_doubled_consonants() {
        let walked = lookup("walked").expect("walked");
        assert_eq!(walked.entries[0].lemma, "walk");

        let clapped = lookup("clapped").expect("clapped");
        assert_eq!(clapped.entries[0].lemma, "clap");

        let stopped = lookup("stopped").expect("stopped");
        assert!(stopped.entries.iter().any(|e| e.lemma == "stop"));

        let making = lookup("making").expect("making");
        assert!(making.entries.iter().any(|e| e.lemma == "make"));

        let carried = lookup("carried").expect("carried");
        assert_eq!(carried.entries[0].lemma, "carry");

        let boxes = lookup("boxes").expect("boxes");
        assert_eq!(boxes.entries[0].lemma, "box");

        let wolves = lookup("wolves").expect("wolves");
        assert_eq!(wolves.entries[0].lemma, "wolf");

        let happier = lookup("happier").expect("happier");
        assert_eq!(happier.entries[0].lemma, "happy");

        let hottest = lookup("hottest").expect("hottest");
        assert_eq!(hottest.entries[0].lemma, "hot");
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
        let punctuated = lookup("“riverbank,”").expect("riverbank");
        assert_eq!(punctuated.entries[0].lemma, "riverbank");

        let possessive_straight = lookup("captain's").expect("captain's");
        assert_eq!(possessive_straight.entries[0].lemma, "captain");

        let possessive_curly = lookup("captain’s").expect("captain’s");
        assert_eq!(possessive_curly.entries[0].lemma, "captain");

        let plural_possessive = lookup("dogs’").expect("dogs’");
        assert_eq!(plural_possessive.entries[0].lemma, "dog");

        let compound_hyphen = lookup("well-known").expect("well-known");
        assert_eq!(compound_hyphen.entries[0].lemma, "well-known");

        let compound_space = lookup("ice cream").expect("ice cream");
        assert_eq!(compound_space.entries[0].lemma, "ice cream");

        let compound_hyphen_variant = lookup("ice-cream").expect("ice-cream");
        assert_eq!(compound_hyphen_variant.entries[0].lemma, "ice cream");
    }

    #[test]
    fn rejects_empty_unknown_and_overlong_queries() {
        assert!(lookup("").is_none());
        assert!(lookup("   ...  ").is_none());
        assert!(lookup("12345").is_none());
        assert!(lookup("xyzzyplughnotaword").is_none());
        assert!(lookup("one two three four five words").is_none());
        assert!(lookup(&"a".repeat(100)).is_none());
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
