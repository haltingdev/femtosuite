//! iCalendar events for the Tiny suite (calendar plan, step 1a):
//!
//! - [`Series`]: everything a calendar stores under one UID, an event
//!   that happens once or repeats, with its changed occurrences. It keeps
//!   the iCalendar source, so properties we don't know survive a change;
//! - [`Series::occurrences`]: when it takes place within a window;
//! - the changes to one occurrence, to one and all after it, or to all
//!   ([`Series::update_one`], [`Series::update_following`],
//!   [`Series::update_all`]) and the matching deletions;
//! - [`read_file`]: an `.ics` file with any number of events;
//! - [`write_feed`]: many series as one calendar to subscribe to;
//! - [`Series::invitation`] and [`read_reply`]: invitations by mail and the
//!   answers to them.
//!
//! No database, no network, and no clock: callers pass the time in.
//!
//! `calcard` reads and writes the format and counts out the repeat rule in
//! local time. Zones, clock changes, the end of a rule and exceptions are
//! done here with `jiff`, because `calcard` 0.3 loses the zone of a time in
//! the missing or doubled hour, and the last occurrence when `UNTIL` is in
//! UTC. It also puts backslashes into addresses, see `source`. Its types and `chrono` don't appear in this crate's interface.

mod change;
mod feed;
mod file;
mod invite;
mod occurrences;
mod rule;
mod series;
mod source;
mod when;
mod zone;

pub use feed::write_feed;
pub use file::{read_file, ReadFile, Skipped};
pub use invite::{read_reply, Answer, GuestChange, Method, Named, Party, Reply};
pub use occurrences::{Occurrence, OccurrenceId};
pub use rule::{Day, Ends, Frequency, Repeat, RepeatRule};
pub use series::{Details, Series};
pub use when::{Moment, When};
pub use zone::Zone;

/// Largest source of one series, in bytes.
pub const MAX_SERIES_BYTES: usize = 1024 * 1024;
/// Largest file to import, in bytes.
pub const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
/// Most changed occurrences, and most single dates (`RDATE`, `EXDATE`),
/// of one series.
pub const MAX_EXCEPTIONS: usize = 5_000;
/// Most series read from one file; the rest is reported as skipped.
pub const MAX_FILE_SERIES: usize = 20_000;

/// Why something can't be read or changed. [`Error::code`] is the key for
/// a translated message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No `VCALENDAR` with an event in it.
    NoEvent,
    /// Events with different UIDs where one series is expected.
    SeveralSeries,
    TooLarge,
    TooManyExceptions,
    /// A date is missing, or isn't one.
    InvalidDate,
    /// A zone that is neither known nor described in the file.
    UnknownZone(String),
    /// The repeat rule is broken.
    InvalidRule,
    /// More than one occurrence a day, or not by the Gregorian calendar.
    UnsupportedRule,
    /// The first day isn't one the rule repeats on.
    StartOutsideRule,
    /// The end is before the start.
    EndBeforeStart,
    /// There is no such occurrence (any more).
    NoSuchOccurrence,
    /// Asked for one occurrence of an event that happens once.
    NotRepeating,
    /// Only single occurrences are known, as when someone was invited to
    /// one of them, so the series can't be changed.
    NoSeries,
    /// A changed occurrence stands for all after it (`RANGE=THISANDFUTURE`).
    /// Such a series is shown, but we can't change it.
    UnsupportedRange,
    /// Not an address a mail can go to.
    InvalidAddress,
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoEvent => "ical-no-event",
            Self::SeveralSeries => "ical-several-series",
            Self::TooLarge => "ical-too-large",
            Self::TooManyExceptions => "ical-too-many-exceptions",
            Self::InvalidDate => "ical-date-invalid",
            Self::InvalidAddress => "ical-address-invalid",
            Self::UnknownZone(_) => "ical-zone-unknown",
            Self::InvalidRule => "ical-rule-invalid",
            Self::UnsupportedRule => "ical-rule-unsupported",
            Self::StartOutsideRule => "ical-start-outside-rule",
            Self::EndBeforeStart => "ical-end-before-start",
            Self::NoSuchOccurrence => "ical-occurrence-unknown",
            Self::NotRepeating => "ical-not-repeating",
            Self::NoSeries => "ical-no-series",
            Self::UnsupportedRange => "ical-range-unsupported",
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownZone(zone) => write!(f, "{}: {zone}", self.code()),
            _ => f.write_str(self.code()),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
