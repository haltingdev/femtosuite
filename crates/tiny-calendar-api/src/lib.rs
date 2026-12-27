//! API contract types for tiny-calendar (ADR 1, ADR 4, ADR 79), shared by
//! the server and `tiny-calendar-client`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_NAME: usize = 100;
pub const MAX_TITLE: usize = 500;
pub const MAX_LOCATION: usize = 500;
pub const MAX_NOTES: usize = 20_000;
/// Longest window of [`EntriesParams`], in days.
pub const MAX_WINDOW_DAYS: i64 = 400;
/// Most entries in one answer.
pub const MAX_ENTRIES: usize = 20_000;
/// Four weeks.
pub const MAX_REMINDER_MINUTES: i64 = 4 * 7 * 24 * 60;
/// How long deleted events and calendars can be restored.
pub const TRASH_DAYS: i64 = 30;
pub const DEFAULT_COLOR: &str = "#3b6ea5";
/// Colours new calendars take in turn, so that they can be told apart.
pub const COLORS: &[&str] = &[DEFAULT_COLOR, "#2e8b6f", "#b5651d", "#8a4fbf", "#c0435a", "#5d7a16", "#0b7d8f", "#9a6b00"];

// ---- Values ----

pub const KIND_PERSONAL: &str = "personal";
pub const KIND_TEAM: &str = "team";

/// What colleagues get from a personal calendar: when the person is
/// busy, everything but private events, or that and the right to change it.
pub const SHARE_BUSY: &str = "busy";
pub const SHARE_READ: &str = "read";
pub const SHARE_EDIT: &str = "edit";
pub const SHARES: &[&str] = &[SHARE_BUSY, SHARE_READ, SHARE_EDIT];

/// [`Calendar::access`] of whoever may also rename, share and delete it.
pub const ACCESS_MANAGE: &str = "manage";

pub const SCOPE_ALL: &str = "all";
pub const SCOPE_ONE: &str = "one";
pub const SCOPE_FOLLOWING: &str = "following";

pub const CUSTOM: &str = "custom";
pub const FREQUENCIES: &[&str] = &["daily", "weekly", "monthly", "yearly", CUSTOM];

// ---- Calendars ----

/// A calendar as the asking person has it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Calendar {
    pub id: i64,
    /// `personal` or `team`.
    pub kind: String,
    /// Empty for a personal calendar, which goes by its owner.
    pub name: String,
    /// `#rrggbb`.
    pub color: String,
    /// Whose personal calendar it is.
    pub owner_id: Option<i64>,
    /// Missing when the user directory can't be asked.
    pub owner_name: Option<String>,
    /// The asking person's own personal calendar.
    pub own: bool,
    /// Personal: what colleagues get (`busy`, `read`, `edit`).
    pub share: Option<String>,
    /// Team: the groups it is restricted to; none = every member.
    pub group_ids: Vec<i64>,
    /// What the asking person may do: `busy`, `read`, `edit` or `manage`.
    pub access: String,
}

/// `POST /api/v1/calendars`: a team calendar. Personal ones are there by
/// themselves.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NewCalendar {
    pub name: String,
    pub color: Option<String>,
    #[serde(default)]
    pub group_ids: Vec<i64>,
}

/// `PUT /api/v1/calendars/{id}`. The name of a personal calendar is
/// ignored.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct CalendarInput {
    #[serde(default)]
    pub name: String,
    pub color: String,
}

/// `PUT /api/v1/calendars/{id}/access`: `share` for a personal calendar,
/// `group_ids` for a team calendar.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct CalendarAccess {
    pub share: Option<String>,
    pub group_ids: Option<Vec<i64>>,
}

/// `/api/v1/calendars/{id}/feed`: the person's own subscription to a
/// calendar, at a secret address (ADR 91).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Feed {
    pub created_at: String,
    /// When a program last fetched it, to about an hour.
    pub used_at: Option<String>,
    /// The address, only in the answer that makes it.
    pub url: Option<String>,
}

/// How many outside calendars one person can have.
pub const MAX_OUTSIDE: usize = 10;

/// [`OutsideCalendar::kind`]: a file at an address, or an account.
pub const OUTSIDE_ADDRESS: &str = "address";
pub const OUTSIDE_GOOGLE: &str = "google";
pub const OUTSIDE_MICROSOFT: &str = "microsoft";
pub const OUTSIDE_PROVIDERS: &[&str] = &[OUTSIDE_GOOGLE, OUTSIDE_MICROSOFT];

/// A calendar the person keeps elsewhere (ADR 95). Its hours count as
/// taken in their own calendar; its address or sign-in is never shown.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct OutsideCalendar {
    pub id: i64,
    /// `address`, `google` or `microsoft`.
    pub kind: String,
    pub name: String,
    pub created_at: String,
    /// When it was last read.
    pub fetched_at: Option<String>,
    /// Why that failed since, as a code such as `outside-gone`. The hours
    /// read before still count.
    pub problem: Option<String>,
    /// Events in it that couldn't be understood, so their hours are missing.
    pub skipped: i64,
}

/// `POST /api/v1/outside`: a calendar at an address. One at Google or
/// Microsoft needs the person's sign-in there, so it is added on the page.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NewOutsideCalendar {
    pub name: String,
    pub address: String,
}

// ---- Booking page ----

pub const MIN_SLUG: usize = 3;
pub const MAX_SLUG: usize = 40;
pub const MAX_INTRO: usize = 2000;
pub const MAX_MESSAGE: usize = 1000;
pub const BOOKING_LENGTHS: &[i64] = &[15, 20, 30, 45, 60, 90, 120];
pub const BOOKING_BUFFERS: &[i64] = &[0, 5, 10, 15, 30, 60];
/// From an hour to two weeks.
pub const BOOKING_NOTICES: &[i64] = &[1, 4, 24, 48, 72, 168, 336];
pub const BOOKING_DAYS_AHEAD: &[i64] = &[14, 30, 60, 90];

/// `/api/v1/booking-page`: where people outside choose a free time in the
/// asking person's own calendar (ADR 96).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct BookingPage {
    pub enabled: bool,
    /// Ends the address: small letters, digits and hyphens.
    pub slug: String,
    /// What is booked, such as "First call". The title of the events.
    pub title: String,
    #[serde(default)]
    pub intro: String,
    /// Where it is, or a meeting link. Only who has booked learns it.
    #[serde(default)]
    pub location: String,
    pub minutes: i64,
    /// Kept free before and after.
    #[serde(default)]
    pub buffer_minutes: i64,
    /// How long before it can still be booked.
    pub notice_hours: i64,
    pub days_ahead: i64,
    /// Whoever books becomes a contact in tiny-crm.
    #[serde(default)]
    pub make_contact: bool,
    /// At most one span for each day of the week; none: not on that day.
    pub hours: Vec<BookingHours>,
    /// Only in answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct BookingHours {
    /// 1 (Monday) to 7.
    pub weekday: i64,
    /// `09:00`, on the person's own clock.
    pub starts: String,
    pub ends: String,
}

/// Minutes since midnight of `HH:MM`.
pub fn minutes_of(time: &str) -> Option<i64> {
    let (h, m) = time.split_once(':')?;
    let two = |t: &str| (t.len() == 2 && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse::<i64>().ok()).flatten();
    let (h, m) = (two(h)?, two(m)?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

impl BookingPage {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let slug_char = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if !(MIN_SLUG..=MAX_SLUG).contains(&self.slug.len())
            || !self.slug.chars().all(slug_char)
            || self.slug.starts_with('-')
            || self.slug.ends_with('-')
        {
            return Err(ValidationError::new("booking-slug-invalid").arg("min", MIN_SLUG.to_string()).arg("max", MAX_SLUG.to_string()));
        }
        if self.title.trim().is_empty() {
            return Err(ValidationError::new("booking-title-required"));
        }
        for (text, max) in [(&self.title, MAX_NAME), (&self.intro, MAX_INTRO), (&self.location, MAX_LOCATION)] {
            if text.trim().chars().count() > max {
                return Err(ValidationError::new("booking-text-too-long").arg("max", max.to_string()));
            }
        }
        let choices = [
            (self.minutes, BOOKING_LENGTHS),
            (self.buffer_minutes, BOOKING_BUFFERS),
            (self.notice_hours, BOOKING_NOTICES),
            (self.days_ahead, BOOKING_DAYS_AHEAD),
        ];
        if let Some((value, _)) = choices.iter().find(|(value, all)| !all.contains(value)) {
            return Err(ValidationError::new("booking-choice-invalid").arg("value", value.to_string()));
        }
        let mut days = Vec::new();
        for h in &self.hours {
            let span = minutes_of(&h.starts).zip(minutes_of(&h.ends));
            if !(1..=7).contains(&h.weekday) || days.contains(&h.weekday) || !span.is_some_and(|(a, b)| b - a >= self.minutes) {
                return Err(ValidationError::new("booking-hours-invalid").arg("minutes", self.minutes.to_string()));
            }
            days.push(h.weekday);
        }
        if self.enabled && self.hours.is_empty() {
            return Err(ValidationError::new("booking-hours-required"));
        }
        Ok(())
    }
}

/// What someone outside fills in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewBooking {
    pub name: String,
    pub email: String,
    pub message: String,
}

/// Whether a name carries an address of a page or a mailbox. The name goes
/// into a mail to an address nobody has checked, which must not become a
/// way to send advertising to strangers.
fn has_link(name: &str) -> bool {
    let word = |w: &str| {
        w.contains(['/', '@', '\\'])
            || w.to_lowercase().starts_with("www.")
            || w.split('.').collect::<Vec<_>>().windows(2).any(|p| p[0].chars().count() > 1 && p[1].chars().count() > 1)
    };
    name.split_whitespace().any(word)
}

impl NewBooking {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ValidationError::new("booking-name-required"));
        }
        if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) || has_link(name) {
            return Err(ValidationError::new("booking-name-invalid").arg("max", MAX_NAME.to_string()));
        }
        if !is_plausible_email(self.email.trim()) {
            return Err(ValidationError::new("booking-email-invalid"));
        }
        if self.message.chars().count() > MAX_MESSAGE {
            return Err(ValidationError::new("booking-message-too-long").arg("max", MAX_MESSAGE.to_string()));
        }
        Ok(())
    }
}

pub fn validate_name(name: &str) -> Result<(), ValidationError> {
    if name.trim().is_empty() {
        return Err(ValidationError::new("calendar-name-required"));
    }
    if name.trim().chars().count() > MAX_NAME {
        return Err(ValidationError::new("calendar-name-too-long").arg("max", MAX_NAME.to_string()));
    }
    Ok(())
}

pub fn validate_color(color: &str) -> Result<(), ValidationError> {
    match color.strip_prefix('#') {
        Some(hex) if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) => Ok(()),
        _ => Err(ValidationError::new("calendar-color-invalid").arg("value", color)),
    }
}

// ---- Events ----

/// When an event takes place, on the clock of its own zone.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct EventTime {
    /// Whole days: `start` and `end` are dates, and `end` is the last day.
    #[serde(default)]
    pub all_day: bool,
    /// `2026-03-30T09:00`, or `2026-03-30` for whole days.
    pub start: String,
    pub end: String,
    /// IANA name such as `Europe/Berlin`. Left out on a new event: the
    /// person's own zone. Left out on a change: the zone stays. Missing in
    /// an answer: the time holds wherever the reader is.
    pub zone: Option<String>,
    /// Only when the event ends in another zone, such as a flight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_zone: Option<String>,
}

/// How an event repeats, at most once a day.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct EventRepeat {
    /// `daily`, `weekly`, `monthly`, `yearly`, or `custom` with `rule`.
    pub frequency: String,
    /// Every how many days, weeks, … ; left out = 1.
    pub interval: Option<u16>,
    /// Weekly: `MO`, `TU`, … . Monthly: one such as `1MO` (first Monday)
    /// or `-1FR` (last Friday). None = as the start.
    #[serde(default)]
    pub days: Vec<String>,
    /// The last day it may take place on.
    pub until: Option<String>,
    /// Or: how many times.
    pub count: Option<u32>,
    /// `custom`: an iCalendar rule the other fields can't express.
    pub rule: Option<String>,
}

/// What a person enters.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct EventFields {
    pub title: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub notes: String,
    /// Doesn't take up the person's time.
    #[serde(default)]
    pub free: bool,
    /// Others see only that the time is taken. For a repeating event it
    /// covers every occurrence as soon as one of them is private.
    #[serde(default)]
    pub private: bool,
    #[serde(flatten)]
    pub time: EventTime,
    pub repeat: Option<EventRepeat>,
}

impl EventFields {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.title.trim().is_empty() {
            return Err(ValidationError::new("event-title-required"));
        }
        let limits = [
            ("event-title-too-long", &self.title, MAX_TITLE),
            ("event-location-too-long", &self.location, MAX_LOCATION),
            ("event-notes-too-long", &self.notes, MAX_NOTES),
        ];
        for (code, text, max) in limits {
            if text.chars().count() > max {
                return Err(ValidationError { code, args: vec![("max".into(), max.to_string())] });
            }
        }
        Ok(())
    }
}

/// `PUT /api/v1/events/{id}/reminder`: a mail to the asking person before
/// each occurrence of the event. Everyone sets their own.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Reminder {
    /// How long before the start; whole days count from 9:00 in the
    /// morning. `null`: none.
    pub minutes: Option<i64>,
}

impl Reminder {
    pub fn validate(&self) -> Result<(), ValidationError> {
        match self.minutes {
            Some(m) if !(0..=MAX_REMINDER_MINUTES).contains(&m) => {
                Err(ValidationError::new("reminder-invalid").arg("max", MAX_REMINDER_MINUTES.to_string()))
            }
            _ => Ok(()),
        }
    }
}

/// `POST /api/v1/events`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NewEvent {
    /// Left out: the person's own calendar.
    pub calendar_id: Option<i64>,
    /// As [`Reminder::minutes`], for the asking person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_minutes: Option<i64>,
    /// Records the event is about, each as in [`LinkTarget::target`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    #[serde(flatten)]
    pub event: EventFields,
}

// ---- Links with records of other apps (ADR 94) ----

/// Most records one event is linked with.
pub const MAX_LINKS: usize = 20;

/// A record in another app, written `crm:contact:12`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Record {
    pub app: String,
    pub kind: String,
    pub id: i64,
}

impl Record {
    /// What an event can be linked with: app and kind.
    pub const KINDS: [(&'static str, &'static str); 3] = [("crm", "contact"), ("crm", "deal"), ("projects", "project")];

    pub fn parse(text: &str) -> Result<Self, ValidationError> {
        let parts: Vec<&str> = text.trim().split(':').collect();
        if let [app, kind, id] = parts[..] {
            if let Some(id) = id.parse().ok().filter(|id| *id > 0 && Self::KINDS.contains(&(app, kind))) {
                return Ok(Self { app: app.into(), kind: kind.into(), id });
            }
        }
        Err(ValidationError::new("link-target-invalid").arg("value", text.chars().take(60).collect::<String>()))
    }

    pub fn is(&self, (app, kind): (&str, &str)) -> bool {
        self.app == app && self.kind == kind
    }
}

impl std::fmt::Display for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.app, self.kind, self.id)
    }
}

/// `POST` and `DELETE /api/v1/events/{id}/links`, `GET /api/v1/linked`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct LinkTarget {
    /// A contact, a deal or a project: `crm:contact:12`, `crm:deal:4`,
    /// `projects:project:7`.
    pub target: String,
}

/// `GET /api/v1/linked`: the events about a record that the person may
/// read, the next ones first and then those that are over.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct LinkedEvents {
    pub events: Vec<LinkedEvent>,
    /// Whether the person has a calendar to add events to.
    pub can_add: bool,
}

/// An event about a record, a repeating one with its next occurrence, or
/// its last if it is over.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct LinkedEvent {
    pub event_id: i64,
    pub title: String,
    pub location: String,
    pub repeating: bool,
    pub over: bool,
    #[serde(flatten)]
    pub time: EventTime,
    /// The start as an instant.
    pub starts_at: String,
    /// Path of its page, relative to the app's base URL.
    pub path: String,
}

/// Which part of a repeating event a change is for.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Target {
    /// `all` (also when left out), `one`, or `following`: `occurrence` and
    /// all after it.
    pub scope: Option<String>,
    /// From [`EventEntry::occurrence`]; for `one` and `following`.
    pub occurrence: Option<String>,
    /// The event's `etag` when it was read. If it changed since, the
    /// answer is 409.
    pub etag: Option<String>,
}

/// `PUT /api/v1/events/{id}`. With scope `all` the time is that of the
/// first occurrence; with `one`, `repeat` is ignored.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct EventChange {
    #[serde(flatten)]
    pub target: Target,
    /// Moves the event to this calendar, only as a whole (scope `all`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_id: Option<i64>,
    #[serde(flatten)]
    pub event: EventFields,
}

/// An event, with all its occurrences.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Event {
    pub id: i64,
    pub calendar_id: i64,
    pub uid: String,
    pub etag: String,
    #[serde(flatten)]
    pub event: EventFields,
    /// It has single occurrences, by a rule or by extra dates.
    pub repeating: bool,
    pub can_edit: bool,
    pub created_by: Option<i64>,
    pub updated_at: String,
    /// The asking person's own [`Reminder`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_minutes: Option<i64>,
    /// The records it is about, as in [`LinkTarget::target`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    /// Who is invited, for everyone who reads the event.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guests: Vec<Guest>,
    /// The asking person's own answer, if the event came to their calendar
    /// as an invitation. Such an event is its organiser's to change, and
    /// deleting it declines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invitation: Option<OwnInvitation>,
}

// ---- Invitations (ADR 93) ----

pub const ANSWER_OPEN: &str = "open";
pub const ANSWER_ACCEPTED: &str = "accepted";
pub const ANSWER_MAYBE: &str = "maybe";
pub const ANSWER_DECLINED: &str = "declined";
/// What someone can answer.
pub const ANSWERS: &[&str] = &[ANSWER_ACCEPTED, ANSWER_MAYBE, ANSWER_DECLINED];

/// Most people invited to one event.
pub const MAX_GUESTS: usize = 50;

/// Someone who is invited to an event.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Guest {
    pub id: i64,
    /// A colleague.
    pub person_id: Option<i64>,
    /// Or someone outside the suite.
    pub email: Option<String>,
    /// Empty when it isn't known.
    pub name: String,
    /// `open`, `accepted`, `maybe` or `declined`. Asked for one occurrence,
    /// the answer to that one.
    pub answer: String,
    /// Occurrences they answered differently, by date.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dates: Vec<DateAnswer>,
    /// `sent`, `waiting` (goes out within a minute or two), `failed`, or
    /// `not_sent`: there is no mailbox for it, so whoever invites passes on
    /// the file or the address of the answer page.
    pub mail: String,
    /// Where someone outside answers, only for who may change the event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_url: Option<String>,
}

/// An answer to one occurrence of a series.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct DateAnswer {
    /// As in [`Target`].
    pub occurrence: String,
    pub answer: String,
}

pub const MAIL_SENT: &str = "sent";
pub const MAIL_WAITING: &str = "waiting";
pub const MAIL_FAILED: &str = "failed";
pub const MAIL_NOT_SENT: &str = "not_sent";

/// `POST /api/v1/events/{id}/guests`: invites colleagues, people outside,
/// or both. They get a mail; nothing enters a calendar until they accept.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Invite {
    #[serde(default)]
    pub person_ids: Vec<i64>,
    #[serde(default)]
    pub emails: Vec<String>,
}

impl Invite {
    /// Addresses in one form, without doubles.
    pub fn addresses(&self) -> Result<Vec<String>, ValidationError> {
        let mut all: Vec<String> = Vec::new();
        for email in self.emails.iter().map(|e| e.trim()).filter(|e| !e.is_empty()) {
            if !is_plausible_email(email) {
                return Err(ValidationError::new("guest-email-invalid").arg("value", email.chars().take(100).collect::<String>()));
            }
            if !all.iter().any(|a| a.eq_ignore_ascii_case(email)) {
                all.push(email.to_lowercase());
            }
        }
        Ok(all)
    }
}

/// Rough check of an address, as in the other contract crates.
pub fn is_plausible_email(email: &str) -> bool {
    let bad = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';' | ':' | '"' | '\\' | '(' | ')');
    if email.len() > 254 || email.chars().any(bad) {
        return false;
    }
    match email.split_once('@') {
        Some((local, domain)) => {
            let labels: Vec<&str> = domain.split('.').collect();
            !local.is_empty()
                && local.len() <= 64
                && labels.len() > 1
                && !domain.contains('@')
                && labels.iter().all(|l| !l.is_empty() && !l.starts_with('-') && !l.ends_with('-'))
        }
        None => false,
    }
}

/// The asking person's own answer to an event.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct OwnInvitation {
    /// Of the [`Invitation`].
    pub id: i64,
    /// Asked for one occurrence, the answer to that one.
    pub answer: String,
    pub invited_by: i64,
}

/// An event the asking person is invited to: `GET /api/v1/invitations`,
/// those that aren't over, by time.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Invitation {
    pub id: i64,
    pub answer: String,
    pub invited_by: i64,
    /// Missing when the user directory can't be asked.
    pub invited_by_name: Option<String>,
    #[serde(flatten)]
    pub event: EventFields,
    pub repeating: bool,
    /// The start as an instant, of the next occurrence if it repeats.
    pub starts_at: String,
    pub ends_at: String,
    /// The event in the person's own calendar, once they said yes or maybe.
    pub event_id: Option<i64>,
    /// The next occurrences of a series, each with the answer that holds
    /// for it. Only when one invitation is asked for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dates: Vec<InvitationDate>,
}

/// One occurrence of a series someone is invited to.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct InvitationDate {
    /// To answer for this one only.
    pub occurrence: String,
    pub starts_at: String,
    pub ends_at: String,
    pub answer: String,
}

/// Most occurrences in [`Invitation::dates`].
pub const MAX_DATES: usize = 60;
/// Most occurrences of a series one guest can answer apart from the rest.
pub const MAX_DATE_ANSWERS: usize = 200;

/// `PUT /api/v1/invitations/{id}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct InvitationAnswer {
    /// `accepted`, `maybe` or `declined`.
    pub answer: String,
    /// Answers for this occurrence of a series only. Without it the answer
    /// is for all of it and replaces those for single ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<String>,
}

/// `POST /api/v1/invitations/reply`, for the stack's apps only: an answer
/// that came by mail. The app has checked that the mail is from `from`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct InvitationReply {
    pub from: String,
    /// The mail's calendar part.
    pub calendar: String,
}

/// Whether the mail is dealt with. If not, someone has to read it.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ReplyTaken {
    pub taken: bool,
}

// ---- What a view shows ----

/// `GET /api/v1/entries`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EntriesParams {
    /// A date (`2026-03-30`, from its midnight) or an instant
    /// (`2026-03-30T07:00:00Z`).
    pub from: String,
    /// Exclusive, in the same forms.
    pub to: String,
    /// Only this calendar.
    pub calendar_id: Option<i64>,
    /// The reader's zone; left out = the person's own.
    pub zone: Option<String>,
}

/// Something in a calendar within the window asked for.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    Event(EventEntry),
    Busy(BusyEntry),
}

impl Entry {
    pub fn starts_at(&self) -> &str {
        match self {
            Entry::Event(e) => &e.starts_at,
            Entry::Busy(b) => &b.starts_at,
        }
    }

    pub fn calendar_id(&self) -> i64 {
        match self {
            Entry::Event(e) => e.calendar_id,
            Entry::Busy(b) => b.calendar_id,
        }
    }
}

/// One occurrence of an event the person may read.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct EventEntry {
    pub calendar_id: i64,
    pub event_id: i64,
    /// Names the occurrence in a change; only of a repeating event.
    pub occurrence: Option<String>,
    pub title: String,
    pub location: String,
    pub free: bool,
    pub private: bool,
    /// Differs from the rest of its series.
    pub changed: bool,
    #[serde(flatten)]
    pub time: EventTime,
    /// The instants, whole days by the reader's zone. The end is exclusive.
    pub starts_at: String,
    pub ends_at: String,
    pub can_edit: bool,
}

/// Taken time. A type of its own, so that nothing else can slip in.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct BusyEntry {
    pub calendar_id: i64,
    pub all_day: bool,
    pub starts_at: String,
    /// Exclusive.
    pub ends_at: String,
    /// The outside calendar it comes from; only for its owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside: Option<String>,
}

// ---- Trash ----

/// `GET /api/v1/trash`: what the person may restore.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Trash {
    pub calendars: Vec<TrashedCalendar>,
    pub events: Vec<TrashedEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct TrashedCalendar {
    pub id: i64,
    pub name: String,
    pub deleted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct TrashedEvent {
    pub id: i64,
    pub calendar_id: i64,
    pub title: String,
    pub starts_at: String,
    pub deleted_at: String,
}

/// A validation failure with a stable code (same shape as in the other
/// contract crates; the ftl key equals the code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub code: &'static str,
    pub args: Vec<(String, String)>,
}

impl ValidationError {
    pub fn new(code: &'static str) -> Self {
        Self { code, args: Vec::new() }
    }

    pub fn arg(mut self, name: &str, value: impl Into<String>) -> Self {
        self.args.push((name.to_string(), value.into()));
        self
    }
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)
    }
}

impl std::error::Error for ValidationError {}

#[cfg(test)]
mod tests {
    #[test]
    fn names_of_people_and_not_of_pages() {
        let ok =
            |name: &str| super::NewBooking { name: name.into(), email: "a@example.com".into(), ..Default::default() }.validate().is_ok();
        for name in ["Anna Weber", "Dr. Weber", "J.R. Tolkien", "Prof. Dr. O'Neill-Lang", "Jürgen", "王芳"] {
            assert!(ok(name), "{name}");
        }
        for name in ["", " ", "Win at spam.com", "https://spam", "www.spam", "me@spam", "a\nb", &"a".repeat(101)] {
            assert!(!ok(name), "{name}");
        }
    }

    #[test]
    fn a_booking_page_makes_sense() {
        let hours = |weekday, starts: &str, ends: &str| super::BookingHours { weekday, starts: starts.into(), ends: ends.into() };
        let page = super::BookingPage {
            enabled: true,
            slug: "mara".into(),
            title: "Call".into(),
            minutes: 30,
            notice_hours: 24,
            days_ahead: 30,
            hours: vec![hours(1, "09:00", "17:00")],
            ..Default::default()
        };
        assert!(page.validate().is_ok());
        for slug in ["ab", "-ab", "Mara", "a b c", "mära", &"a".repeat(41)] {
            assert!(super::BookingPage { slug: slug.into(), ..page.clone() }.validate().is_err(), "{slug}");
        }
        for bad in [
            vec![],
            vec![hours(8, "09:00", "17:00")],
            vec![hours(1, "17:00", "09:00")],
            vec![hours(1, "09:00", "09:15")],
            vec![hours(1, "9:00", "17:00")],
            vec![hours(1, "09:00", "24:00")],
            vec![hours(1, "09:00", "10:00"), hours(1, "11:00", "12:00")],
        ] {
            assert!(super::BookingPage { hours: bad.clone(), ..page.clone() }.validate().is_err(), "{bad:?}");
        }
        assert!(super::BookingPage { minutes: 31, ..page }.validate().is_err());
    }

    use super::*;

    #[test]
    fn a_change_is_one_flat_object() {
        let json = r#"{"scope":"one","occurrence":"2026-03-30T09:00:00","title":"T","start":"2026-03-30T10:00","end":"2026-03-30T11:00"}"#;
        let c: EventChange = serde_json::from_str(json).unwrap();
        assert_eq!(
            (c.target.scope.as_deref(), c.event.title.as_str(), c.event.time.start.as_str()),
            (Some("one"), "T", "2026-03-30T10:00")
        );
        assert!(c.event.repeat.is_none() && !c.event.time.all_day);
    }

    #[test]
    fn addresses_of_guests() {
        let invite = |all: &[&str]| Invite { emails: all.iter().map(|e| e.to_string()).collect(), ..Default::default() }.addresses();
        assert_eq!(invite(&[" Anna@Example.org ", "", "anna@example.org"]).unwrap(), ["anna@example.org"]);
        for bad in ["anna", "a@b", "a b@example.org", "a@example..org", "a@example.org\r\nX: 1", "Anna <a@example.org>", "a:b@example.org"]
        {
            assert!(invite(&[bad]).is_err(), "{bad}");
        }
    }

    #[test]
    fn colors_and_names() {
        assert!(validate_color("#3b6eA5").is_ok());
        for bad in ["", "red", "#fff", "#12345g", "#1234567", "3b6ea5"] {
            assert!(validate_color(bad).is_err(), "{bad}");
        }
        assert!(validate_name(" ").is_err() && validate_name(&"x".repeat(101)).is_err() && validate_name("Team").is_ok());
    }
}
