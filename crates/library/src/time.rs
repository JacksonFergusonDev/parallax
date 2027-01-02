//! The times the library writes down.

use chrono::{DateTime, Duration, Timelike, Utc};
use parallax_types::{BookId, Timestamp};
use rusqlite::{Connection, OptionalExtension};

use crate::Result;

pub(crate) fn now() -> Timestamp {
    Timestamp::secs(Utc::now())
}

/// When a book was changed or sent. To the millisecond, as the two are compared
/// and an edit can come moments after a book was read for sending.
pub(crate) fn now_millis() -> Timestamp {
    Timestamp::millis(Utc::now())
}

/// The `modified_at` for an edit to the book: now, but always after the one it
/// replaces and after every copy of the book was sent. Otherwise an edit in the
/// millisecond of either, or after the clock was set back, wouldn't count.
pub(crate) fn edit_stamp(conn: &Connection, id: BookId) -> Result<Timestamp> {
    let mut stmt = conn.prepare(
        "SELECT modified_at FROM books WHERE id = ?1
         UNION ALL SELECT sent_at FROM device_copies WHERE book_id = ?1",
    )?;
    let earlier = stmt
        .query_map([id], |r| r.get::<_, Timestamp>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(stamp_after(Utc::now(), &earlier))
}

/// `now`, or the first millisecond after all of `earlier` if that's later. One
/// to the second stands for the whole of that second, as it sorts after the
/// fractions of it. One that isn't a time is ignored.
fn stamp_after(now: DateTime<Utc>, earlier: &[Timestamp]) -> Timestamp {
    let after = earlier.iter().filter_map(|written| {
        let time = written.moment()?;
        let rest = if time.nanosecond() == 0 && !written.as_str().contains('.') {
            Duration::seconds(1)
        } else {
            Duration::milliseconds(1)
        };
        time.checked_add_signed(rest)
    });
    Timestamp::millis(after.fold(now, DateTime::max))
}

/// The `sent_at` for a copy made now of a book changed at `modified_at`: now,
/// unless the book's time is ahead of the clock, which would make the copy look
/// out of date as soon as it was made.
pub(crate) fn sent_stamp(modified_at: Option<&Timestamp>) -> Timestamp {
    let now = Utc::now();
    match modified_at.filter(|written| written.moment().is_some_and(|time| time > now)) {
        Some(ahead) => ahead.clone(),
        None => Timestamp::millis(now),
    }
}

/// When the book was last changed, for [`sent_stamp`].
pub(crate) fn modified_at(conn: &Connection, id: BookId) -> Result<Option<Timestamp>> {
    Ok(conn
        .query_row("SELECT modified_at FROM books WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_is_stamped_after_everything_before_it() {
        let now = Timestamp::from("2026-11-01T10:00:05.500Z")
            .moment()
            .unwrap();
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
            let earlier: Vec<_> = earlier.iter().map(|&t| Timestamp::from(t)).collect();
            assert_eq!(stamp_after(now, &earlier), expected, "{earlier:?}");
        }
    }
}
