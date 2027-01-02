//! Moments in time, kept as the text they're written as.

use std::borrow::Borrow;
use std::fmt;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::ids::text_id;

text_id! {
    /// A time as Parallax saves and shows it, usually RFC 3339. It's the saved
    /// text itself, so that loading and saving never rewrites it, whatever its
    /// precision or form: a device's, an older version's or one edited by hand.
    ///
    /// Times compare as their text does, which is the order the database puts
    /// them in too. Between the times Parallax writes for itself, all in UTC
    /// with `Z`, that is the order they happened in, except that one to the
    /// second counts as later than any to the millisecond in that second.
    Timestamp
}

impl Timestamp {
    /// To the second, such as `2026-11-01T10:00:05Z`.
    pub fn secs(time: DateTime<Utc>) -> Self {
        Self::new(time.to_rfc3339_opts(SecondsFormat::Secs, true))
    }

    /// To the millisecond, such as `2026-11-01T10:00:05.123Z`.
    pub fn millis(time: DateTime<Utc>) -> Self {
        Self::new(time.to_rfc3339_opts(SecondsFormat::Millis, true))
    }

    /// With the offset spelled out and as many digits as the time has, as
    /// device times are saved: `2026-11-01T10:00:05+00:00`.
    pub fn rfc3339(time: DateTime<Utc>) -> Self {
        Self::new(time.to_rfc3339())
    }

    /// The moment this names, or `None` if it isn't RFC 3339.
    pub fn moment(&self) -> Option<DateTime<Utc>> {
        DateTime::parse_from_rfc3339(self.as_str())
            .ok()
            .map(|time| time.to_utc())
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        Timestamp::from(text).moment().unwrap()
    }

    #[test]
    fn parallaxs_own_times_compare_in_the_order_they_happened() {
        let start = at("2026-12-31T23:59:58Z");
        let times: Vec<_> = [0, 1, 999, 1000, 1001, 2000, 3000, 90_000_000]
            .map(|ms| start + Duration::milliseconds(ms))
            .into();
        for (i, &earlier) in times.iter().enumerate() {
            for &later in &times[i + 1..] {
                assert!(Timestamp::millis(earlier) < Timestamp::millis(later));
                if earlier.timestamp() != later.timestamp() {
                    assert!(Timestamp::secs(earlier) < Timestamp::millis(later));
                    assert!(Timestamp::millis(earlier) < Timestamp::secs(later));
                }
            }
        }
        // Within a second, one to the second counts as the end of it.
        let second = Timestamp::secs(start);
        for ms in [0, 1, 999] {
            assert!(Timestamp::millis(start + Duration::milliseconds(ms)) < second);
        }
    }

    #[test]
    fn a_time_is_saved_and_shown_as_written() {
        for text in ["", "2026-10-20 20:00:00.000", "yesterday"] {
            let time = Timestamp::from(text);
            assert_eq!(time.to_string(), text);
            assert_eq!(serde_json::to_string(&time).unwrap(), format!("{text:?}"));
            assert_eq!(time.moment(), None);
        }
        let offset = Timestamp::from("2026-11-01T12:00:05+02:00");
        assert_eq!(offset.as_str(), "2026-11-01T12:00:05+02:00");
        assert_eq!(offset.moment(), Some(at("2026-11-01T10:00:05Z")));
    }
}
