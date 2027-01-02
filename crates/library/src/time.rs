//! The times the library writes down.

use chrono::{DateTime, Duration, SecondsFormat, Timelike, Utc};
use parallax_types::BookId;
use rusqlite::{Connection, OptionalExtension};

use crate::Result;

pub(crate) fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// When a book was changed or sent. To the millisecond, as the two are compared
/// and an edit can come moments after a book was read for sending.
pub(crate) fn now_millis() -> String {
    stamp(Utc::now())
}

pub(crate) fn stamp(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// The `modified_at` for an edit to the book: now, but always after the one it
/// replaces and after every copy of the book was sent. Otherwise an edit in the
/// millisecond of either, or after the clock was set back, wouldn't count.
pub(crate) fn edit_stamp(conn: &Connection, id: BookId) -> Result<String> {
    let mut stmt = conn.prepare(
        "SELECT modified_at FROM books WHERE id = ?1
         UNION ALL SELECT sent_at FROM device_copies WHERE book_id = ?1",
    )?;
    let earlier = stmt
        .query_map([id], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(stamp_after(Utc::now(), &earlier))
}

/// `now`, or the first millisecond after all of `earlier` if that's later. One
/// to the second stands for the whole of that second, as it sorts after the
/// fractions of it. One that isn't a time is ignored.
fn stamp_after(now: DateTime<Utc>, earlier: &[String]) -> String {
    let after = earlier.iter().filter_map(|text| {
        let time = parse(text)?;
        let rest = if time.nanosecond() == 0 && !text.contains('.') {
            Duration::seconds(1)
        } else {
            Duration::milliseconds(1)
        };
        time.checked_add_signed(rest)
    });
    stamp(after.fold(now, DateTime::max))
}

/// The `sent_at` for a copy made now of a book changed at `modified_at`: now,
/// unless the book's time is ahead of the clock, which would make the copy look
/// out of date as soon as it was made.
pub(crate) fn sent_stamp(modified_at: Option<&str>) -> String {
    let now = Utc::now();
    match modified_at.filter(|text| parse(text).is_some_and(|time| time > now)) {
        Some(ahead) => ahead.to_owned(),
        None => stamp(now),
    }
}

/// When the book was last changed, for [`sent_stamp`].
pub(crate) fn modified_at(conn: &Connection, id: BookId) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT modified_at FROM books WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?)
}

fn parse(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|time| time.to_utc())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_is_stamped_after_everything_before_it() {
        let now = parse("2026-11-01T10:00:05.500Z").unwrap();
        for (earlier, expected) in [
            (&[][..], "2026-11-01T10:00:05.500Z"),
            (&["2026-11-01T10:00:05.499Z"], "2026-11-01T10:00:05.500Z"),
            // The same millisecond.
            (&["2026-11-01T10:00:05.500Z"], "2026-11-01T10:00:05.501Z"),
            // The clock has gone back.
            (&["2026-11-01T11:00:00.000Z"], "2026-11-01T11:00:00.001Z"),
            (&["2026-11-01T11:00:00Z"], "2026-11-01T11:00:01.000Z"),
            (
                &["2026-11-01T13:00:00.000+02:00"],
                "2026-11-01T11:00:00.001Z",
            ),
            (
                &["2026-11-01T09:00:00.000Z", "2026-11-01T12:00:00.000Z"],
                "2026-11-01T12:00:00.001Z",
            ),
            (&["", "yesterday"], "2026-11-01T10:00:05.500Z"),
        ] {
            let earlier: Vec<_> = earlier.iter().map(|&t| t.to_owned()).collect();
            assert_eq!(stamp_after(now, &earlier), expected, "{earlier:?}");
        }
    }
}
