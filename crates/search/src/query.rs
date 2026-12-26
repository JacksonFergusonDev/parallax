//! Reading what someone typed. Everything is plain text: quotes make exact
//! phrases, and nothing can reach the index's own query language, as only the
//! letters and digits of each word are ever passed on.

use crate::words::{is_unspaced, words};

const MAX_QUERY: usize = 500;
const MAX_TERMS: usize = 32;
/// The shortest start of a word worth matching: fewer letters begin too many
/// words to tell anything, and take far longer to look up.
const MIN_PREFIX: usize = 3;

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
        let input = tidy(input);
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
            term.prefix = !term.quoted
                && word.chars().count() >= MIN_PREFIX
                && !word.chars().next().is_some_and(is_unspaced);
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

/// `input` without the invisible marks copied text carries, which the index
/// doesn't have, and no longer than [`MAX_QUERY`], cut between words.
fn tidy(input: &str) -> String {
    let mut text: String = input
        .chars()
        .filter(|c| !matches!(c, '\u{ad}' | '\u{200b}' | '\u{feff}'))
        .collect();
    let Some((end, next)) = text.char_indices().nth(MAX_QUERY) else {
        return text;
    };
    let whole = next.is_whitespace() || next.is_ascii_punctuation() || is_unspaced(next);
    text.truncate(end);
    if !whole && let Some(space) = text.rfind(char::is_whitespace) {
        text.truncate(space + 1);
    }
    text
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
    fn short_starts_of_words_are_taken_as_typed() {
        assert_eq!(Query::parse("of th").all(), r#""of" AND "th""#);
        assert_eq!(Query::parse("of the").all(), r#""of" AND "the"*"#);
    }

    #[test]
    fn invisible_hyphens_do_not_split_words() {
        assert_eq!(
            Query::parse("extra\u{ad}ordin\u{200b}ary ").all(),
            r#""extraordinary""#
        );
    }

    #[test]
    fn a_long_quotation_is_cut_between_words() {
        let line = format!("\"{}\"", "lighthouse ".repeat(60));
        let query = Query::parse(&line);
        assert!(query.terms[0].words.iter().all(|w| w == "lighthouse"));
        assert!(query.terms[0].words.len() > 40);
    }

    #[test]
    fn long_input_is_cut() {
        let query = Query::parse(&"word ".repeat(1_000));
        assert_eq!(query.terms.len(), MAX_TERMS);
    }
}
