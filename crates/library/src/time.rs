//! The times the library writes down.

use chrono::{DateTime, Duration, Timelike, Utc};
use parallax_types::{BookId, DeviceSerial, Timestamp};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::Result;

pub(crate) fn now() -> Timestamp {
    Timestamp::secs(Utc::now())
}

/// When a book was changed or sent. To the millisecond, as the two are compared
/// and an edit can come moments after a book was read for sending.
pub(crate) fn now_millis() -> Timestamp {
    Timestamp::millis(Utc::now())
}

/// A transaction for writing what depends on what's read first, such as an
/// edit's [`edit_stamp`]. It takes the write lock at once, so that no other
/// writer comes between the two.
pub(crate) fn write_transaction(conn: &Connection) -> Result<Transaction<'_>> {
    Ok(Transaction::new_unchecked(
        conn,
        TransactionBehavior::Immediate,
    )?)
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

/// The `seen_at` for what a device reports now about its copy, sent at
/// `sent_at`. A report counts as coming after a send when `seen_at` isn't
/// before `sent_at`, so for a copy dated ahead of the clock (see
/// [`sent_stamp`]) it's that date, or the first millisecond after all of it.
/// Only a time given this way has a fraction of a second, which is how
/// [`predate_reports`] knows one.
pub(crate) fn seen_stamp(sent_at: Option<&Timestamp>) -> Timestamp {
    seen_after(Utc::now(), sent_at)
}

fn seen_after(now: DateTime<Utc>, sent_at: Option<&Timestamp>) -> Timestamp {
    let ahead = sent_at.and_then(|sent| {
        let time = sent.moment()?;
        (time > now).then_some((sent, time))
    });
    match ahead {
        Some((sent, _)) if sent.as_str().contains('.') => sent.clone(),
        Some((_, time)) => Timestamp::millis(time + Duration::seconds(1)),
        None => Timestamp::secs(now),
    }
}

/// On sending a book to a device again: moves a report from before this send,
/// which [`seen_stamp`] dated no earlier than it, to just before it.
pub(crate) fn predate_reports(
    conn: &Connection,
    id: BookId,
    device_serial: &DeviceSerial,
    sent_at: &Timestamp,
) -> Result<()> {
    let Some(time) = sent_at.moment() else {
        return Ok(());
    };
    conn.execute(
        "UPDATE reading SET seen_at = ?4
         WHERE book_id = ?1 AND device_serial = ?2 AND seen_at >= ?3 AND instr(seen_at, '.') > 0",
        params![
            id,
            device_serial,
            sent_at,
            Timestamp::millis(time - Duration::milliseconds(1))
        ],
    )?;
    Ok(())
}

/// The `sent_at` for a copy made now of a book changed at `modified_at`: now,
/// or the book's time if that's a later moment, which would otherwise make the
/// copy look out of date as soon as it was made. One to the second in the
/// current second isn't later, and still counts as a change since, as it sorts
/// after every millisecond of its second.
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

    #[test]
    fn a_report_is_dated_no_earlier_than_the_copy_it_is_about() {
        let now = Timestamp::from("2026-11-01T10:00:05.500Z")
            .moment()
            .unwrap();
        for (sent, expected) in [
            // Under a clock that hasn't gone back, it's when it was seen.
            ("2026-11-01T10:00:04.999Z", "2026-11-01T10:00:05Z"),
            ("2026-11-01T10:00:05Z", "2026-11-01T10:00:05Z"),
            // Sent earlier in this same second.
            ("2026-11-01T10:00:05.123Z", "2026-11-01T10:00:05Z"),
            ("", "2026-11-01T10:00:05Z"),
            ("yesterday", "2026-11-01T10:00:05Z"),
            // A copy dated ahead of it.
            ("2026-11-01T12:00:00.000Z", "2026-11-01T12:00:00.000Z"),
            ("2026-11-01T12:00:00.123Z", "2026-11-01T12:00:00.123Z"),
            ("2026-11-01T12:00:00Z", "2026-11-01T12:00:01.000Z"),
        ] {
            let sent = Timestamp::from(sent);
            let seen = seen_after(now, Some(&sent));
            assert_eq!(seen, expected, "{sent}");
            assert!(seen >= sent || sent == "yesterday", "{sent}");
        }
        assert_eq!(seen_after(now, None), "2026-11-01T10:00:05Z");
    }
}
