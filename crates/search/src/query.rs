//! Reading what someone typed. Everything is plain text: quotes make exact
//! phrases, and nothing can reach the index's own query language, as only the
//! letters and digits of each word are ever passed on.

use crate::words::{is_unspaced, words};

const MAX_QUERY: usize = 500;
const MAX_TERMS: usize = 32;

/// Words that must appear together, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Term {
    pub words: Vec<String>,
    /// The last word may be only the start of one.
    pub prefix: bool,
    /// Typed in quotes.
    pub quoted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Query {
    pub terms: Vec<Term>,
}

impl Query {
    pub fn parse(input: &str) -> Self {
        let input: String = input.chars().take(MAX_QUERY).collect();
        let mut terms = Vec::new();
        let mut quoted = false;
        for segment in input.split(['"', '“', '”', '„']) {
            let pieces: Vec<&str> = if quoted {
                vec![segment]
            } else {
                segment.split_whitespace().collect()
            };
            for piece in pieces {
                let words: Vec<String> = words(piece).into_iter().map(|w| w.folded).collect();
                if !words.is_empty() && terms.len() < MAX_TERMS {
                    terms.push(Term {
                        words,
                        prefix: false,
                        quoted,
                    });
                }
            }
            quoted = !quoted;
        }
        // The word still being typed matches the start of a word.
        let typing = input.chars().next_back().is_some_and(char::is_alphanumeric);
        if typing
            && let Some(term) = terms.last_mut()
            && let Some(word) = term.words.last()
        {
            let mut chars = word.chars();
            let first = chars.next();
            term.prefix = !term.quoted && chars.next().is_some() && !first.is_some_and(is_unspaced);
        }
        Self { terms }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    fn term(term: &Term) -> String {
        let star = if term.prefix { "*" } else { "" };
        format!("\"{}\"{star}", term.words.join(" "))
    }

    /// Every term, anywhere in a passage.
    pub fn all(&self) -> String {
        self.terms
            .iter()
            .map(Self::term)
            .collect::<Vec<_>>()
            .join(" AND ")
    }

    /// Any term, for a line remembered only in part.
    pub fn any(&self) -> String {
        self.terms
            .iter()
            .map(Self::term)
            .collect::<Vec<_>>()
            .join(" OR ")
    }

    /// The whole query as one run of words, worth ranking first. `None` when
    /// it has one term, which already is.
    pub fn phrase(&self) -> Option<String> {
        if self.terms.len() < 2 {
            return None;
        }
        let words: Vec<&str> = self
            .terms
            .iter()
            .flat_map(|t| t.words.iter().map(String::as_str))
            .collect();
        let star = if self.terms.last().is_some_and(|t| t.prefix) {
            "*"
        } else {
            ""
        };
        Some(format!("\"{}\"{star}", words.join(" ")))
    }

    /// Whether a partial match is worth offering when nothing has every word.
    pub fn may_relax(&self) -> bool {
        self.terms.len() >= 3 && !self.terms.iter().any(|t| t.quoted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_all_required_and_the_last_is_a_prefix() {
        assert_eq!(Query::parse("Dark stor").all(), r#""dark" AND "stor"*"#);
        assert_eq!(Query::parse("dark storm ").all(), r#""dark" AND "storm""#);
        assert_eq!(Query::parse("a").all(), r#""a""#, "one letter is a word");
    }

    #[test]
    fn quotes_make_phrases() {
        let query = Query::parse("she said “it was dark” loudly");
        assert_eq!(
            query.all(),
            r#""she" AND "said" AND "it was dark" AND "loudly"*"#
        );
        assert!(!query.may_relax());
        assert_eq!(Query::parse(r#""dark sto"#).all(), r#""dark sto""#);
    }

    #[test]
    fn operators_are_only_words() {
        assert_eq!(
            Query::parse("NEAR(a) OR b* AND -c ^d:e").all(),
            r#""near a" AND "or" AND "b" AND "and" AND "c" AND "d e""#
        );
        assert!(Query::parse(r#""" ( * : ^ - "#).is_empty());
        assert!(Query::parse("").is_empty());
    }

    #[test]
    fn unspaced_scripts_match_in_runs() {
        assert_eq!(Query::parse("海边看").all(), r#""海 边 看""#);
    }

    #[test]
    fn long_input_is_cut() {
        let query = Query::parse(&"word ".repeat(1_000));
        assert_eq!(query.terms.len(), MAX_TERMS);
    }
}
