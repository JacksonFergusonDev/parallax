//! Cutting a passage down to the part that matched.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::query::Query;
use crate::words::words;

/// Characters of a passage shown around a match.
const BEFORE: usize = 70;
const LENGTH: usize = 220;

/// A run of a snippet; `hit` for the words that matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Part {
    pub text: String,
    pub hit: bool,
}

pub(crate) struct Excerpt {
    pub snippet: Vec<Part>,
    /// The snippet's own text, exactly as in the passage, so a reader can find
    /// it on the page.
    pub quote: String,
    /// How many characters of the passage come before the quote.
    pub before: usize,
}

/// Where each term of the query is in `text`, merged and in order.
fn hits(text: &str, query: &Query) -> Vec<Range<usize>> {
    let words = words(text);
    let mut hits: Vec<Range<usize>> = Vec::new();
    for term in &query.terms {
        let n = term.words.len();
        for window in words.windows(n) {
            let matched = window
                .iter()
                .zip(&term.words)
                .enumerate()
                .all(|(i, (word, wanted))| {
                    if term.prefix && i == n - 1 {
                        word.folded.starts_with(wanted.as_str())
                    } else {
                        word.folded == *wanted
                    }
                });
            if matched {
                hits.push(window[0].at.start..window[n - 1].at.end);
            }
        }
    }
    hits.sort_by_key(|h| (h.start, h.end));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for hit in hits {
        match merged.last_mut() {
            Some(last) if hit.start <= last.end => last.end = last.end.max(hit.end),
            _ => merged.push(hit),
        }
    }
    merged
}

/// The byte offset `count` characters before `at`.
fn back(text: &str, at: usize, count: usize) -> usize {
    text[..at]
        .char_indices()
        .rev()
        .nth(count.saturating_sub(1))
        .map_or(0, |(i, _)| i)
}

fn forward(text: &str, at: usize, count: usize) -> usize {
    text[at..]
        .char_indices()
        .nth(count)
        .map_or(text.len(), |(i, _)| at + i)
}

pub(crate) fn excerpt(text: &str, query: &Query) -> Excerpt {
    let hits = hits(text, query);
    // Start where the most hits fit in one snippet.
    let best = (0..hits.len().min(200))
        .max_by_key(|&i| {
            let end = forward(text, hits[i].start, LENGTH - BEFORE);
            let covered = hits[i..].iter().take_while(|h| h.end <= end).count();
            (covered, std::cmp::Reverse(i))
        })
        .map_or(0, |i| hits[i].start);
    let mut start = back(text, best, BEFORE);
    // Begin and end between words, where there are spaces to do it.
    if start > 0
        && let Some(space) = text[start..best].find(' ')
    {
        start += space + 1;
    }
    let mut end = forward(text, start, LENGTH);
    if end < text.len()
        && let Some(space) = text[start..end].rfind(' ')
        && start + space > best
    {
        end = start + space;
    }

    let mut snippet = Vec::new();
    let mut push = |range: Range<usize>, hit: bool| {
        if !range.is_empty() {
            snippet.push(Part {
                text: text[range].to_owned(),
                hit,
            });
        }
    };
    let mut at = start;
    for hit in hits.iter().filter(|h| h.end > start && h.start < end) {
        let from = hit.start.max(at);
        let to = hit.end.min(end);
        push(at..from, false);
        push(from..to, true);
        at = to.max(at);
    }
    push(at..end, false);
    let quote = text[start..end].to_owned();
    let ellipsis = Part {
        text: "…".to_owned(),
        hit: false,
    };
    if start > 0 {
        snippet.insert(0, ellipsis.clone());
    }
    if end < text.len() {
        snippet.push(ellipsis);
    }
    Excerpt {
        snippet,
        quote,
        before: text[..start].chars().count(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(parts: &[Part]) -> String {
        parts
            .iter()
            .map(|p| {
                if p.hit {
                    format!("[{}]", p.text)
                } else {
                    p.text.clone()
                }
            })
            .collect()
    }

    #[test]
    fn marks_matches_with_accents_and_prefixes() {
        let e = excerpt("A Crème brûlée, please.", &Query::parse("creme bru"));
        assert_eq!(shown(&e.snippet), "A [Crème] [brûlée], please.");
        assert_eq!(e.quote, "A Crème brûlée, please.");
    }

    #[test]
    fn a_long_passage_is_cut_around_the_match() {
        let text = format!(
            "{}the needle here {}",
            "hay ".repeat(100),
            "hay ".repeat(100)
        );
        let e = excerpt(&text, &Query::parse("needle"));
        let shown = shown(&e.snippet);
        assert!(shown.starts_with('…') && shown.ends_with('…'), "{shown}");
        assert!(shown.contains("[needle]"));
        assert!(e.quote.len() < 300);
        assert!(text.contains(&e.quote));
    }

    #[test]
    fn text_without_spaces_is_cut_on_characters() {
        let text = format!("{}海边看日出{}", "山".repeat(500), "水".repeat(500));
        let e = excerpt(&text, &Query::parse("海边"));
        assert!(shown(&e.snippet).contains("[海边]"));
        assert!(e.quote.chars().count() <= LENGTH);
    }
}
