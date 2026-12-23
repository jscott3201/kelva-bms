//! Local time: a date and a time of day as a clock on the wall shows them.

use std::error::Error;
use std::fmt;
use std::time::SystemTime;

use jiff::civil::DateTime;

/// A date and a time of day in some time zone, in the years -9999 to 9999 and to the nanosecond.
///
/// It is no instant: a zone's clocks can show it once, never or twice, which
/// [`TimeZone::instants`](super::TimeZone::instants) says. A later one is greater, also where the clocks go back
/// between the two. Its text is that of ISO 8601 without an offset, such as `2026-03-08T01:30:00`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalDateTime(pub(super) DateTime);

impl LocalDateTime {
    /// The year, month and day of `date` at the hour, minute and second of `time`.
    ///
    /// # Errors
    ///
    /// [`NoSuchDateTime`] when no calendar or no clock shows it, such as 29 February 2026, 24:00:00 or 23:59:60.
    pub fn new(date: (i16, u8, u8), time: (u8, u8, u8)) -> Result<Self, NoSuchDateTime> {
        let small = |number: u8| i8::try_from(number).map_err(|_| NoSuchDateTime);
        let (year, month, day) = (date.0, small(date.1)?, small(date.2)?);
        let (hour, minute, second) = (small(time.0)?, small(time.1)?, small(time.2)?);
        DateTime::new(year, month, day, hour, minute, second, 0)
            .map(Self)
            .map_err(|_| NoSuchDateTime)
    }

    /// The year, month (1 to 12) and day of the month (1 to 31).
    #[must_use]
    pub fn date(self) -> (i16, u8, u8) {
        let [month, day] = [self.0.month(), self.0.day()].map(i8::unsigned_abs);
        (self.0.year(), month, day)
    }

    /// The hour (0 to 23), minute and second (each 0 to 59).
    #[must_use]
    pub fn time(self) -> (u8, u8, u8) {
        let Self(at) = self;
        [at.hour(), at.minute(), at.second()]
            .map(i8::unsigned_abs)
            .into()
    }

    /// The nanoseconds of the second that has begun, 0 to 999,999,999.
    #[must_use]
    pub fn nanosecond(self) -> u32 {
        self.0.subsec_nanosecond().unsigned_abs()
    }
}

impl fmt::Display for LocalDateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What the clocks in a zone show at an instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LocalTime {
    /// The date and the time of day.
    pub date_time: LocalDateTime,
    /// How far these clocks are ahead of UTC then, in seconds: positive east of Greenwich, as in ISO 8601. With it the
    /// two passes through a repeated hour can be told apart.
    pub offset_seconds: i32,
}

/// When the clocks in a zone show a local date and time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Instants {
    /// Once, as nearly always.
    One(SystemTime),
    /// Never: they were put forward over it. The two instants are those around the change.
    Skipped {
        /// The last instant before it, one nanosecond before the other one.
        last_before: SystemTime,
        /// The first instant after it. What a schedule has at a skipped time takes effect here.
        first_after: SystemTime,
    },
    /// Twice: they were put back, and went through it again. Clocks that are put back twice in a short time can show it
    /// three times or more, and then these are the first and the last. No zone of the bundled copy has such changes.
    Twice {
        /// The first time.
        first: SystemTime,
        /// The second time, or the last one.
        second: SystemTime,
    },
}

/// A date or a time of day that does not exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoSuchDateTime;

impl fmt::Display for NoSuchDateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("there is no such date in the years -9999 to 9999, or no such time of day")
    }
}

impl Error for NoSuchDateTime {}

/// An instant outside of the range that local time is worked out for, which goes from -9999-01-02T01:59:59Z to the end of
/// the second 9999-12-30T22:00:00Z. In it every zone shows a date in the years -9999 to 9999.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfRange;

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("local time is worked out only from 2 January -9999 to 30 December 9999")
    }
}

impl Error for OutOfRange {}
