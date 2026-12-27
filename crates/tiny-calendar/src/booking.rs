//! Booking pages (ADR 96). Someone outside chooses a free time in a
//! person's own calendar, without signing in. They learn which times are
//! free, and nothing about the others.
//!
//! The appointment is an event with a guest, so that a new time, a
//! cancellation and the mails about them are those of any invitation
//! ([`crate::invitations`]). Here is what comes before it: the page, the
//! free times, and the limits against abuse.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan};
use sqlx::SqliteConnection;
use tiny_auth_client::api::{UserNotice, MAX_NOTICE_SUBJECT};
use tiny_auth_client::Caller;
use tiny_calendar_api::*;
use tiny_core::db::begin_write;
use tiny_core::error::{AppError, AppResult};
use tiny_core::http::ApiError;
use tiny_core::i18n::default_locale;
use tiny_core::web::random_token;
use tiny_crm_client::api::CreateContact;
use tiny_ical::Series;

use crate::access::Reader;
use crate::convert::{details_of, ical_err, stamp, when_of};
use crate::db::{self, BookingPageRow, BookingRow, NewGuest};
use crate::i18n::{tr_for, validation_err};
use crate::person::Person;
use crate::web::text;
use crate::{invitations, service, suite, AppState};

/// Below this path nobody signs in.
pub const PREFIX: &str = "/book/";

/// Times begin at least this often, in minutes.
const STEP: i64 = 30;
/// Bookings of one page within a day.
const MAX_A_DAY: i64 = 20;
/// Appointments one address can have ahead, with anyone here.
const MAX_AHEAD: i64 = 3;
/// How often what follows a booking is tried, and how far apart.
const TRIES: i64 = 5;
const PAUSE: SignedDuration = SignedDuration::from_mins(5);

fn invalid(code: &'static str) -> AppError {
    validation_err(ValidationError::new(code))
}

fn not_found() -> AppError {
    AppError::NotFound("there is no booking page at this address".into())
}

// ---- Limits per client ----

/// What one client may do in a span of time.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Act {
    Look,
    Book,
}

impl Act {
    fn limit(self) -> (u32, Duration) {
        match self {
            Act::Look => (60, Duration::from_secs(60)),
            Act::Book => (5, Duration::from_secs(3600)),
        }
    }
}

/// Since when and how often, for each client.
type Counts = HashMap<(Act, String), (Instant, u32)>;

/// Counted in memory only: addresses of visitors aren't stored.
#[derive(Clone, Default)]
pub struct Visits(Arc<Mutex<Counts>>);

/// Clients remembered at a time, before old ones are cleared out.
const REMEMBERED: usize = 10_000;

impl Visits {
    /// Counts one more; `false`: beyond the limit.
    pub fn count(&self, act: Act, client: &str, now: Instant) -> bool {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if all.len() >= REMEMBERED {
            all.retain(|(act, _), (since, _)| now.duration_since(*since) < act.limit().1);
            if all.len() >= REMEMBERED {
                all.clear();
            }
        }
        let (most, span) = act.limit();
        let seen = all.entry((act, client.to_string())).or_insert((now, 0));
        if now.duration_since(seen.0) >= span {
            *seen = (now, 0);
        }
        seen.1 = seen.1.saturating_add(1);
        seen.1 <= most
    }
}

// ---- The page, for whose it is ----

fn page_url(slug: &str) -> String {
    format!("{}{PREFIX}{slug}", crate::public_url())
}

/// A name as the end of an address.
fn slug_of(name: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        match c {
            'ä' => slug.push_str("ae"),
            'ö' => slug.push_str("oe"),
            'ü' => slug.push_str("ue"),
            'ß' => slug.push_str("ss"),
            c if c.is_ascii_alphanumeric() => slug.push(c),
            _ if !slug.is_empty() && !slug.ends_with('-') => slug.push('-'),
            _ => {}
        }
    }
    slug.truncate(MAX_SLUG);
    slug.trim_end_matches('-').to_string()
}

fn owner(r: &Reader, by: Option<&Caller>) -> AppResult<i64> {
    let member = by.is_some_and(|c| !c.is_guest());
    r.own_calendar()
        .and(r.person())
        .filter(|_| member)
        .ok_or_else(|| AppError::Forbidden("only for people with a calendar of their own".into()))
}

fn shown(row: BookingPageRow, hours: Vec<(i64, String, String)>) -> BookingPage {
    BookingPage {
        url: Some(page_url(&row.slug)),
        enabled: row.enabled,
        slug: row.slug,
        title: row.title,
        intro: row.intro,
        location: row.location,
        minutes: row.minutes,
        buffer_minutes: row.buffer_minutes,
        notice_hours: row.notice_hours,
        days_ahead: row.days_ahead,
        make_contact: row.make_contact,
        hours: hours.into_iter().map(|(weekday, starts, ends)| BookingHours { weekday, starts, ends }).collect(),
    }
}

/// The person's own page, or what a new one starts with.
pub async fn page_of(state: &AppState, r: &Reader, by: Option<&Caller>) -> AppResult<BookingPage> {
    let person = owner(r, by)?;
    let mut conn = state.pool.acquire().await?;
    if let Some(row) = db::booking_page_of(&mut conn, person).await? {
        let hours = db::booking_hours(&mut conn, person).await?;
        return Ok(shown(row, hours));
    }
    let (name, meeting_url) = match by {
        Some(Caller::User(u)) => (u.name.as_str(), u.meeting_url.clone()),
        _ => ("", None),
    };
    let mut slug = slug_of(name);
    if slug.len() < MIN_SLUG || db::booking_slug_taken(&mut conn, &slug, person).await? {
        slug = format!("{}{person}", if slug.is_empty() { "team-".to_string() } else { format!("{slug}-") });
    }
    let on = tiny_core::integrations::enabled(tiny_core::integrations::MEETING_LINKS);
    Ok(BookingPage {
        slug,
        location: meeting_url.filter(|_| on).unwrap_or_default(),
        minutes: 30,
        notice_hours: 24,
        days_ahead: 30,
        make_contact: true,
        hours: (1..=5).map(|weekday| BookingHours { weekday, starts: "09:00".into(), ends: "17:00".into() }).collect(),
        ..Default::default()
    })
}

pub async fn save_page(state: &AppState, r: &Reader, by: Option<&Caller>, input: &BookingPage) -> AppResult<()> {
    let person = owner(r, by)?;
    input.validate().map_err(validation_err)?;
    let row = BookingPageRow {
        person_id: person,
        slug: input.slug.clone(),
        enabled: input.enabled,
        title: text::one_line(&input.title),
        intro: input.intro.trim().to_string(),
        location: text::one_line(&input.location),
        minutes: input.minutes,
        buffer_minutes: input.buffer_minutes,
        notice_hours: input.notice_hours,
        days_ahead: input.days_ahead,
        make_contact: input.make_contact,
    };
    let hours: Vec<_> = input.hours.iter().map(|h| (h.weekday, h.starts.as_str(), h.ends.as_str())).collect();
    let mut tx = begin_write(&state.pool).await?;
    if db::booking_slug_taken(&mut tx, &row.slug, person).await? {
        return Err(invalid("booking-slug-taken"));
    }
    db::set_booking_page(&mut tx, &row, &hours).await?;
    tx.commit().await?;
    let label = by.map(Caller::label).unwrap_or_default();
    tracing::info!(target: "audit", log = "audit", event = "calendar.booking_page_saved", person_id = person, enabled = row.enabled, by = %label);
    Ok(())
}

// ---- Free times ----

pub type Span = (Timestamp, Timestamp);

/// The times that can be booked on the days `from` to `to`, by time.
fn free_times(page: &BookingPage, zone: &TimeZone, now: Timestamp, (from, to): (Date, Date), off: &[Date], taken: &[Span]) -> Vec<Span> {
    let length = SignedDuration::from_mins(page.minutes);
    let buffer = SignedDuration::from_mins(page.buffer_minutes);
    let earliest = now.saturating_add(SignedDuration::from_hours(page.notice_hours)).unwrap_or(now);
    let mut free = Vec::new();
    for day in from.series(1.day()).take_while(|d| *d <= to).filter(|d| !off.contains(d)) {
        let weekday = i64::from(day.weekday().to_monday_one_offset());
        let hours = page.hours.iter().find(|h| h.weekday == weekday);
        let Some((starts, ends)) = hours.and_then(|h| minutes_of(&h.starts).zip(minutes_of(&h.ends))) else { continue };
        let mut minute = starts;
        while minute + page.minutes <= ends {
            let (h, m) = ((minute / 60) as i8, (minute % 60) as i8);
            minute += page.minutes.min(STEP);
            let Ok(start) = zone.to_timestamp(day.at(h, m, 0, 0)) else { continue };
            let Ok(end) = start.checked_add(length) else { continue };
            let (Ok(first), Ok(last)) = (start.checked_sub(buffer), end.checked_add(buffer)) else { continue };
            if start >= earliest && !taken.iter().any(|(s, e)| *s < last && *e > first) {
                free.push((start, end));
            }
        }
    }
    // An hour the clocks skip is there twice.
    free.sort_unstable();
    free.dedup();
    free
}

/// A page as someone outside gets it.
pub struct Open {
    pub page: BookingPage,
    pub owner: Person,
    /// The first and the last day that can be booked, on the owner's clock.
    pub days: (Date, Date),
    pub privacy_url: String,
}

/// The page at an address, if it is switched on and its owner still here.
pub async fn open(state: &AppState, slug: &str, now: Timestamp) -> AppResult<Open> {
    if slug.len() > MAX_SLUG {
        return Err(not_found());
    }
    let mut conn = state.pool.acquire().await?;
    let row = db::open_booking_page(&mut conn, slug).await?.ok_or_else(not_found)?;
    let hours = db::booking_hours(&mut conn, row.person_id).await?;
    let privacy_url = db::privacy_url(&mut conn).await?;
    drop(conn);
    let owner = Person::ask(state, row.person_id)
        .await?
        .filter(|p| !p.caller.is_guest() && p.reader.own_calendar().is_some())
        .ok_or_else(not_found)?;
    let today = owner.zone.to_datetime(now).date();
    let last = today.saturating_add(row.days_ahead.days());
    Ok(Open { page: shown(row, hours), owner, days: (today, last), privacy_url })
}

impl Open {
    async fn free_in(&self, tx: &mut SqliteConnection, now: Timestamp, days: (Date, Date), off: &[Date]) -> AppResult<Vec<Span>> {
        let zone = &self.owner.zone;
        let start_of = |d: Date| zone.to_timestamp(d.at(0, 0, 0, 0)).map_err(|e| AppError::Internal(e.into()));
        // A buffer reaches into the days next to these.
        let window = (start_of(days.0.saturating_sub(1.day()))?, start_of(days.1.saturating_add(2.days()))?);
        let taken = self.owner.reader.own_taken(tx, window, zone).await?;
        Ok(free_times(&self.page, zone, now, days, off, &taken))
    }

    /// What can be booked.
    pub async fn free(&self, state: &AppState, now: Timestamp) -> AppResult<Vec<Span>> {
        let off = suite::days_off(state, self.owner.id, self.days).await;
        let mut conn = state.pool.acquire().await?;
        self.free_in(&mut conn, now, self.days, &off).await
    }
}

// ---- Booking ----

/// Books a time. Returns the token of the page about the appointment.
pub async fn book(state: &AppState, slug: &str, at: Timestamp, input: &NewBooking, now: Timestamp) -> AppResult<String> {
    input.validate().map_err(validation_err)?;
    let open = open(state, slug, now).await?;
    let (person, zone, page) = (open.owner.id, &open.owner.zone, &open.page);
    let day = zone.to_datetime(at).date();
    if day < open.days.0 || day > open.days.1 {
        return Err(invalid("booking-taken"));
    }
    let off = suite::days_off(state, person, (day, day)).await;
    let calendar = open.owner.reader.own_calendar().ok_or_else(not_found)?;
    let (name, email) = (text::one_line(&input.name), input.email.trim().to_lowercase());

    // From here on nobody else writes, so whoever comes second finds the
    // time taken.
    let mut tx = begin_write(&state.pool).await?;
    let free = open.free_in(&mut tx, now, (day, day), &off).await?;
    let Some((start, end)) = free.into_iter().find(|(start, _)| *start == at) else {
        return Err(invalid("booking-taken"));
    };
    let day_ago = stamp(now.saturating_sub(SignedDuration::from_hours(24)).unwrap_or(now));
    let (today, ahead) = db::booking_counts(&mut tx, person, &day_ago, &email, &stamp(now)).await?;
    if today >= MAX_A_DAY {
        return Err(invalid("booking-page-full"));
    }
    if ahead >= MAX_AHEAD {
        return Err(validation_err(ValidationError::new("booking-too-many").arg("max", MAX_AHEAD.to_string())));
    }
    let clock = |t: Timestamp| zone.to_datetime(t).strftime("%Y-%m-%dT%H:%M").to_string();
    let time = EventTime { start: clock(start), end: clock(end), zone: zone.iana_name().map(Into::into), ..Default::default() };
    let fields = EventFields { title: format!("{}: {name}", page.title), location: page.location.clone(), time, ..Default::default() };
    fields.validate().map_err(validation_err)?;
    let when = when_of(&fields.time, None, zone)?;
    let series = Series::new(&random_token(), &details_of(&fields), &when, None, now).map_err(ical_err)?;
    let event = service::insert(&mut tx, calendar, &series, Some(person), now).await?;
    let token = random_token();
    let guest = NewGuest {
        event,
        person: None,
        email: Some(&email),
        token: Some(&token),
        answer: ANSWER_ACCEPTED,
        invited_by: person,
        pending: db::send_mailbox(&mut tx).await?.is_some(),
        whole: true,
        booked: true,
    };
    db::insert_guest(&mut tx, &guest, &stamp(now)).await?;
    let booking = BookingRow {
        event_id: event,
        person_id: person,
        name,
        email,
        message: input.message.trim().to_string(),
        starts_at: stamp(start),
        created_at: stamp(now),
        tell: true,
        contact: page.make_contact,
        tries: 0,
    };
    db::insert_booking(&mut tx, &booking).await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "calendar.booked", event_id = event, person_id = person);
    Ok(token)
}

// ---- What follows ----

/// Tells whose page it is.
async fn tell(state: &AppState, b: &BookingRow, now: Timestamp) -> AppResult<()> {
    let person = Person::ask(state, b.person_id).await?;
    if !db::claim_booking_mail(&state.pool, b.event_id).await? {
        return Ok(());
    }
    let Some(person) = person else { return Ok(()) };
    let event = match person.reader.event(b.event_id).await {
        Ok((event, _)) => event,
        // Deleted meanwhile.
        Err(AppError::NotFound(_)) => return Ok(()),
        Err(e) => return Err(e),
    };
    let tr = &person.tr;
    let series = crate::access::series_of(&event)?;
    let zone = person.zone_for(&series);
    let (start, end) = series.when().and_then(|w| w.instants(&zone)).map_err(ical_err)?;
    let when = text::when(tr, false, zone.to_datetime(start), zone.to_datetime(end));
    let title = text::one_line(&series.details().title);
    let greeting = if person.name.is_empty() { String::new() } else { format!(" {}", person.name) };
    let mut body = vec![
        tr.t_var("reminder-greeting", "name", greeting),
        tr.t_var("mail-booked-text", "name", b.name.as_str()),
        format!("{title}\n{when}\n{}", b.email),
    ];
    if !b.message.is_empty() {
        body.push(format!("{}\n{}", tr.t("mail-booked-message"), b.message));
    }
    body.push(format!("{}/events/{}", crate::public_url(), b.event_id));
    let subject = tr.t_var("mail-subject-new-booking", "title", title).chars().take(MAX_NOTICE_SUBJECT).collect();
    let notice = UserNotice::text(person.id, tr.lang(), subject, format!("{}\n", body.join("\n\n")));
    match state.auth.notify_user(&notice).await {
        Ok(_) => Ok(()),
        Err(ApiError::Status { status, .. }) if b.tries + 1 < TRIES => {
            tracing::warn!(event_id = b.event_id, status, "the mail about a booking wasn't taken, trying again");
            Ok(db::retry_booking(&state.pool, b.event_id, true, &stamp(now.saturating_add(PAUSE).unwrap_or(now))).await?)
        }
        Err(e) => {
            tracing::error!(event_id = b.event_id, "the mail about a booking is lost: {e}");
            Ok(())
        }
    }
}

/// Links the event with the contact at that address, and makes one if
/// there is none. A contact that is there stays as it is: nobody has
/// checked that the address is really theirs.
async fn contact(state: &AppState, b: &BookingRow, now: Timestamp) -> AppResult<()> {
    let id = async {
        let crm = invitations::crm(state).ok_or_else(|| ApiError::Transport("there is no tiny-crm".into()))?;
        if let Some(c) = crm.find_contact_by_email(&b.email).await? {
            return Ok::<i64, ApiError>(c.id);
        }
        let tr = tr_for(default_locale());
        let day = b.created_at.parse::<Timestamp>().unwrap_or(now);
        let day = text::day_long(&tr, tiny_core::fmt::tz().to_datetime(day).date());
        let notes = tr.t_var("booking-contact-note", "date", day);
        let new = CreateContact { name: b.name.clone(), company_id: None, email: b.email.clone(), phone: String::new(), notes };
        Ok(crm.create_contact(&new).await?.id)
    };
    match id.await {
        Ok(id) => {
            let mut tx = begin_write(&state.pool).await?;
            db::add_link(&mut tx, b.event_id, &Record { app: "crm".into(), kind: "contact".into(), id }).await?;
            db::booking_contact_done(&mut tx, b.event_id).await?;
            tx.commit().await?;
        }
        Err(e) if b.tries + 1 < TRIES => {
            tracing::warn!(event_id = b.event_id, "the contact of a booking has to wait: {e}");
            db::retry_booking(&state.pool, b.event_id, false, &stamp(now.saturating_add(PAUSE).unwrap_or(now))).await?;
        }
        Err(e) => {
            tracing::error!(event_id = b.event_id, "a booking has no contact in tiny-crm: {e}");
            let mut conn = state.pool.acquire().await?;
            db::booking_contact_done(&mut conn, b.event_id).await?;
        }
    }
    Ok(())
}

/// Does what is due.
pub async fn run(state: &AppState, now: Timestamp) -> AppResult<()> {
    for b in db::bookings_due(&state.pool, &stamp(now)).await? {
        // The contact is made up for once the org uses tiny-crm (again).
        if b.contact && tiny_core::features::on("crm") {
            if let Err(e) = contact(state, &b, now).await {
                tracing::warn!(event_id = b.event_id, "the contact of a booking has to wait: {e}");
            }
        }
        if b.tell {
            if let Err(e) = tell(state, &b, now).await {
                tracing::warn!(event_id = b.event_id, "the mail about a booking has to wait: {e}");
            }
        }
    }
    Ok(())
}

pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_secs(30));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            match tiny_core::lease::acquire(&state.pool, "bookings").await {
                Ok(Some(lease)) => {
                    if let Err(e) = run(&state, Timestamp::now()).await {
                        tracing::warn!("what follows a booking failed: {e}");
                    }
                    lease.release().await;
                }
                Ok(None) => {}
                Err(e) => tracing::warn!("taking the lease for bookings failed: {e}"),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(hours: &[(i64, &str, &str)]) -> BookingPage {
        let hours = hours.iter().map(|(weekday, s, e)| BookingHours { weekday: *weekday, starts: (*s).into(), ends: (*e).into() });
        BookingPage { minutes: 30, notice_hours: 1, days_ahead: 30, hours: hours.collect(), ..Default::default() }
    }

    fn t(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn d(text: &str) -> Date {
        text.parse().unwrap()
    }

    fn starts(free: Vec<Span>) -> Vec<String> {
        free.iter().map(|(s, _)| s.to_string()[5..16].to_string()).collect()
    }

    #[test]
    fn free_times_leave_room_for_what_is_there() {
        let (utc, now) = (TimeZone::UTC, t("2026-03-01T00:00:00Z"));
        // A Monday.
        let days = (d("2026-03-02"), d("2026-03-03"));
        let p = page(&[(1, "09:00", "11:00")]);
        assert_eq!(starts(free_times(&p, &utc, now, days, &[], &[])), ["03-02T09:00", "03-02T09:30", "03-02T10:00", "03-02T10:30"]);
        // One appointment may follow the other.
        let taken = [(t("2026-03-02T09:30:00Z"), t("2026-03-02T10:00:00Z"))];
        assert_eq!(starts(free_times(&p, &utc, now, days, &[], &taken)), ["03-02T09:00", "03-02T10:00", "03-02T10:30"]);
        let wide = BookingPage { buffer_minutes: 10, ..p.clone() };
        assert_eq!(starts(free_times(&wide, &utc, now, days, &[], &taken)), ["03-02T10:30"]);
        let long = BookingPage { minutes: 60, ..p.clone() };
        assert_eq!(starts(free_times(&long, &utc, now, days, &[], &taken)), ["03-02T10:00"]);
        assert_eq!(starts(free_times(&p, &utc, t("2026-03-02T08:45:00Z"), days, &[], &[])), ["03-02T10:00", "03-02T10:30"]);
        assert!(free_times(&p, &utc, now, days, &[d("2026-03-02")], &[]).is_empty());
    }

    #[test]
    fn hours_are_on_the_owners_clock() {
        let berlin = tiny_core::fmt::parse_time_zone("Europe/Berlin").unwrap();
        // The clocks change on Sunday, 29 March 2026, from two to three.
        let days = (d("2026-03-27"), d("2026-03-30"));
        let p = page(&[(5, "09:00", "09:30"), (7, "01:30", "03:30"), (1, "09:00", "09:30")]);
        let free = free_times(&p, &berlin, t("2026-03-01T00:00:00Z"), days, &[], &[]);
        assert_eq!(starts(free), ["03-27T08:00", "03-29T00:30", "03-29T01:00", "03-29T01:30", "03-30T07:00"]);
    }

    #[test]
    fn visits_are_counted_for_each_client() {
        let (visits, now) = (Visits::default(), Instant::now());
        for _ in 0..5 {
            assert!(visits.count(Act::Book, "a", now));
        }
        assert!(!visits.count(Act::Book, "a", now));
        assert!(visits.count(Act::Book, "b", now) && visits.count(Act::Look, "a", now));
        assert!(visits.count(Act::Book, "a", now + Duration::from_secs(3600)));
    }

    #[test]
    fn a_name_becomes_an_address() {
        assert_eq!(slug_of("Mara Lindner"), "mara-lindner");
        assert_eq!(slug_of("  Jörg Groß-Müller (Kiel) "), "joerg-gross-mueller-kiel");
        assert_eq!(slug_of("王芳"), "");
    }
}
