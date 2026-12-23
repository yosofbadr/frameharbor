use std::fmt;
use std::time::SystemTime;

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

const RFC_3339: &str = "%Y-%m-%dT%H:%M:%S%:z";

/// An instant with the local UTC offset that applied to it, written to JSON as
/// RFC 3339 with second precision.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalTime(ZonedDateTime);

impl LocalTime {
    #[must_use]
    pub fn now() -> Self {
        Self(ZonedDateTime::now())
    }

    pub fn year(&self) -> String {
        self.0.strftime("%Y").to_string()
    }

    pub fn month(&self) -> String {
        self.0.strftime("%m").to_string()
    }

    pub fn day(&self) -> String {
        self.0.strftime("%d").to_string()
    }

    pub fn date(&self) -> String {
        self.0.strftime("%Y-%m-%d").to_string()
    }

    /// `2026-05-13_141502Z`, for file names.
    pub(crate) fn utc_stamp(&self) -> String {
        let utc = self.0.with_time_zone(TimeZone::UTC);
        utc.strftime("%Y-%m-%d_%H%M%SZ").to_string()
    }
}

impl From<SystemTime> for LocalTime {
    fn from(time: SystemTime) -> Self {
        // A corrupt directory entry can hold a date outside the calendar.
        let instant = Timestamp::try_from(time).unwrap_or(Timestamp::UNIX_EPOCH);
        Self(instant.to_zoned_datetime(TimeZone::system()))
    }
}

impl fmt::Display for LocalTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.strftime(RFC_3339))
    }
}

impl Serialize for LocalTime {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for LocalTime {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        ZonedDateTime::strptime(RFC_3339, &text)
            .map(Self)
            .map_err(de::Error::custom)
    }
}

/// Seconds since the epoch, rounded down. File systems disagree about anything
/// finer than this.
pub(crate) fn whole_seconds(time: SystemTime) -> i64 {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(before) => {
            let before = before.duration();
            let seconds = i64::try_from(before.as_secs()).unwrap_or(i64::MAX);
            -seconds - i64::from(before.subsec_nanos() > 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn json_keeps_the_offset_it_was_written_with() {
        let text = "\"2026-05-10T09:14:02+01:00\"";
        let time: LocalTime = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&time).unwrap(), text);
        assert_eq!(time.date(), "2026-05-10");
        assert_eq!(time.utc_stamp(), "2026-05-10_081402Z");
    }

    #[test]
    fn seconds_round_down_on_both_sides_of_the_epoch() {
        let epoch = SystemTime::UNIX_EPOCH;
        assert_eq!(whole_seconds(epoch + Duration::from_millis(1999)), 1);
        assert_eq!(whole_seconds(epoch - Duration::from_millis(1)), -1);
        assert_eq!(whole_seconds(epoch - Duration::from_secs(1)), -1);
    }
}
