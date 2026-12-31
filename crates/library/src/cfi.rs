//! Just enough of EPUB CFI to compare where two highlights are: the reader
//! and Parallax's reading of a Kobo both write `epubcfi(…)` ranges against
//! the same file, though not always spelled the same way.

/// A point in a book; points compare in document order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    /// Child steps from the package document down, the spine's included.
    steps: Vec<u64>,
    /// Characters into the last step.
    offset: u64,
}

/// Where a CFI starts and ends; both the same for a single point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    pub start: Point,
    pub end: Point,
}

impl Range {
    /// Whether the two share any text. Ranges that only touch don't.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.start < other.end && other.start < self.end
    }
}

/// `None` for anything that isn't a CFI of this shape, so that it's never
/// taken to be in the same place as something else.
pub fn parse(cfi: &str) -> Option<Range> {
    let body = cfi.strip_prefix("epubcfi(")?.strip_suffix(')')?;
    // Split at commas, leaving out the `[id]` assertions, which may hold any
    // character (`^` escapes the next one).
    let mut parts = vec![String::new()];
    let mut depth = 0u32;
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '^' => {
                chars.next();
            }
            '[' => depth += 1,
            ']' => depth = depth.checked_sub(1)?,
            _ if depth > 0 => {}
            ',' => parts.push(String::new()),
            c => parts.last_mut()?.push(c),
        }
    }
    match parts.as_slice() {
        [at] => {
            let at = point(at)?;
            Some(Range {
                start: at.clone(),
                end: at,
            })
        }
        [parent, start, end] => Some(Range {
            start: point(&format!("{parent}{start}"))?,
            end: point(&format!("{parent}{end}"))?,
        }),
        _ => None,
    }
}

fn point(path: &str) -> Option<Point> {
    let (path, offset) = match path.split_once(':') {
        Some((path, offset)) => (path, offset.parse().ok()?),
        None => (path, 0),
    };
    let steps = path
        .split(['/', '!'])
        .filter(|step| !step.is_empty())
        .map(|step| step.parse().ok())
        .collect::<Option<Vec<u64>>>()?;
    (!steps.is_empty()).then_some(Point { steps, offset })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(cfi: &str) -> Range {
        parse(cfi).unwrap()
    }

    #[test]
    fn reads_ranges_with_and_without_assertions() {
        assert_eq!(
            range("epubcfi(/6/4[a^]b,c]!/4[body]/2,/1:3,/1:9)"),
            range("epubcfi(/6/4!/4/2,/1:3,/1:9)")
        );
        assert_eq!(
            range("epubcfi(/6/4!/4,/2/1:3,/2/1:9)"),
            range("epubcfi(/6/4!/4/2,/1:3,/1:9)")
        );
        for bad in [
            "",
            "comic-page/2",
            "epubcfi()",
            "epubcfi(/a)",
            "epubcfi(/2,/1:1)",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn compares_places_in_document_order() {
        let first = range("epubcfi(/6/4!/4/2,/1:0,/1:9)");
        let later = range("epubcfi(/6/4!/4/200,/1:0,/1:9)");
        assert!(first.start < later.start);
        assert!(!first.overlaps(&later));
        assert!(first.overlaps(&range("epubcfi(/6/4!/4/2,/1:8,/3:1)")));
        assert!(!first.overlaps(&range("epubcfi(/6/4!/4/2,/1:9,/1:20)")));
    }
}
