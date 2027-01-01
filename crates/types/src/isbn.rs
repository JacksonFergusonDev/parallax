use std::fmt;

/// An ISBN-10 or ISBN-13 without hyphens or spaces, so that one book's ISBN is
/// the same however it was written. The check digit isn't checked, as real
/// books get it wrong.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Isbn(String);

impl Isbn {
    /// Reads an ISBN as books write them: perhaps labelled (`urn:isbn:`,
    /// `ISBN-13:`, `eISBN`) or followed by a remark such as `(pbk)`. `None`
    /// for anything that isn't one.
    pub fn parse(text: &str) -> Option<Self> {
        let mut text = text.trim();
        for label in ["urn:", "e", "isbn", "-13:", "-10:"] {
            if let Some((start, rest)) = text.split_at_checked(label.len())
                && start.eq_ignore_ascii_case(label)
            {
                text = rest;
            }
        }
        let remark = text
            .find(|c: char| c == '(' || c.is_ascii_alphabetic() && !c.eq_ignore_ascii_case(&'x'));
        if let Some(at) = remark {
            // Letters run on from the digits make it some other code.
            if text[..at].ends_with(|c: char| c.is_ascii_alphanumeric())
                && !text[at..].starts_with('(')
            {
                return None;
            }
            text = &text[..at];
        }
        let key: String = text
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        let valid = match key.len() {
            10 => digits(&key[..9]) && (digits(&key[9..]) || key.ends_with('X')),
            13 => (key.starts_with("978") || key.starts_with("979")) && digits(&key),
            _ => false,
        };
        valid.then_some(Self(key))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// As an ISBN-10, or `None` for an ISBN-13 outside the 978 range, which
    /// has none.
    pub fn to_isbn10(&self) -> Option<String> {
        if self.0.len() == 10 {
            return Some(self.0.clone());
        }
        let core = self.0.strip_prefix("978")?.get(..9)?;
        let sum: u32 = core
            .chars()
            .zip((2..=10).rev())
            .map(|(c, weight)| c.to_digit(10).unwrap_or(0) * weight)
            .sum();
        let check = match (11 - sum % 11) % 11 {
            10 => 'X',
            digit => char::from_digit(digit, 10)?,
        };
        Some(format!("{core}{check}"))
    }
}

impl fmt::Display for Isbn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.0)
    }
}

/// The number printed on a book, which two copies of it share. Comics often
/// have only a barcode where a book has its ISBN.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BookCode {
    Isbn(Isbn),
    /// A UPC or EAN, with any supplement after it, as digits alone.
    Barcode(String),
}

impl BookCode {
    /// `None` for anything that is neither.
    pub fn parse(text: &str) -> Option<Self> {
        if let Some(isbn) = Isbn::parse(text) {
            return Some(Self::Isbn(isbn));
        }
        let digits: String = text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect();
        ((12..=18).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
            .then_some(Self::Barcode(digits))
    }
}

impl fmt::Display for BookCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Isbn(isbn) => isbn.fmt(f),
            Self::Barcode(digits) => f.pad(digits),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(written: &str) -> Option<String> {
        Isbn::parse(written).map(|isbn| isbn.to_string())
    }

    #[test]
    fn one_isbn_is_the_same_however_its_written() {
        for written in [
            "9780765311788",
            "978-0-7653-1178-8",
            " 978 0 7653 1178 8 ",
            "isbn:9780765311788",
            "urn:isbn:978-0-7653-1178-8",
            "URN:ISBN:9780765311788",
            "ISBN 9780765311788",
            "ISBN-13: 978-0-7653-1178-8",
            "eISBN: 9780765311788",
            "9780765311788 (pbk)",
            "978-0-7653-1178-8 (ebook)",
            "9780765311788 pbk.",
            "=\"9780765311788\"",
        ] {
            assert_eq!(text(written).as_deref(), Some("9780765311788"), "{written}");
        }
        assert_eq!(text("0-8044-2957-x").as_deref(), Some("080442957X"));
    }

    #[test]
    fn other_text_is_not_an_isbn() {
        for written in [
            "",
            "1",
            "not an isbn",
            "0123456789012",
            "978076531178X",
            "X123456789",
            "9780765311788PBK",
            "ISBN",
            // A comic's barcode.
            "76194134182700111",
        ] {
            assert_eq!(text(written), None, "{written}");
        }
    }

    #[test]
    fn a_comics_barcode_identifies_it_where_it_has_no_isbn() {
        let code = |text| BookCode::parse(text).map(|code| code.to_string());
        assert_eq!(
            code("7 61941 34182 7 00111").as_deref(),
            Some("76194134182700111")
        );
        assert_eq!(
            BookCode::parse("978-0-7653-1178-8 (pbk)"),
            Isbn::parse("9780765311788").map(BookCode::Isbn)
        );
        for other in ["", "unknown", "12345", "76194134182X"] {
            assert_eq!(code(other), None, "{other}");
        }
    }

    #[test]
    fn isbn_13s_in_the_978_range_have_an_isbn_10() {
        let ten = |written| Isbn::parse(written).and_then(|isbn| isbn.to_isbn10());
        assert_eq!(ten("978-0-441-17271-9").as_deref(), Some("0441172717"));
        assert_eq!(ten("9780306406157").as_deref(), Some("0306406152"));
        assert_eq!(ten("9781234567897").as_deref(), Some("123456789X"));
        assert_eq!(ten("0-441-17271-7").as_deref(), Some("0441172717"));
        assert_eq!(ten("979-10-90636-07-1"), None);
    }
}
