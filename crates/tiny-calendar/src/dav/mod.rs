//! Calendar programs on phones and computers, both ways: CalDAV (RFC 4791)
//! with `sync-collection` (RFC 6578), as far as such programs use it
//! (ADR 92).
//!
//! | Address | |
//! |---|---|
//! | `/.well-known/caldav` | leads to `/dav/`, so that the host is enough to find it |
//! | `/dav/` | says who is signed in |
//! | `/dav/people/{id}/` | the person, and where their calendars are |
//! | `/dav/calendars/` | the calendars whose events they may read |
//! | `/dav/calendars/{id}/` | one calendar |
//! | `/dav/calendars/{id}/{name}.ics` | an event with all its exceptions |
//!
//! Programs sign in with an app password and nothing else: a session of
//! the browser doesn't count here, so no web page can use it.

pub mod xml;

use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use percent_encoding::percent_decode_str;
use tiny_auth_client::api::DEVICE_PURPOSE_CALENDAR;
use tiny_auth_client::DeviceRefusal;
use tiny_calendar_api::{Calendar, Target};
use tiny_core::client_addr::ClientAddr;
use tiny_core::error::AppError;
use tiny_core::web::urlencode;
use tiny_ical::MAX_SERIES_BYTES;

use crate::access::{Level, Synced};
use crate::db::EventRow;
use crate::person::Person;
use crate::service::{self, Expected, Put};
use crate::AppState;
use xml::{element, escape, href, Filter, Multistatus, Name, Problem, Props, Report, APPLE, CALDAV, DAV, SERVER};

/// Below this path only device passwords count.
pub const PREFIX: &str = "/dav/";
/// Only [`discover`] is there.
pub const WELL_KNOWN: &str = "/.well-known/";

const CALENDARS: &str = "/dav/calendars/";
/// An event as a program sends it can be a little longer than as we keep
/// it.
const MAX_BODY: usize = MAX_SERIES_BYTES + 64 * 1024;
const TOKEN: &str = "urn:x-tiny-calendar:sync:";

const MULTI_STATUS: StatusCode = StatusCode::MULTI_STATUS;
const OK: &str = "200 OK";
const NOT_FOUND: &str = "404 Not Found";
const FORBIDDEN: &str = "403 Forbidden";

/// Why a request ends early.
enum Stop {
    App(AppError),
    /// With the rule it broke, in XML.
    Broke(StatusCode, String),
    Plain(StatusCode),
}

impl From<AppError> for Stop {
    fn from(e: AppError) -> Self {
        Self::App(e)
    }
}

impl From<Problem> for Stop {
    fn from(p: Problem) -> Self {
        match p {
            Problem::Malformed => Self::Plain(StatusCode::BAD_REQUEST),
            Problem::UnsupportedReport => Self::Broke(StatusCode::FORBIDDEN, "<D:supported-report/>".into()),
            Problem::UnsupportedFilter => Self::Broke(StatusCode::FORBIDDEN, "<C:supported-filter/>".into()),
        }
    }
}

impl IntoResponse for Stop {
    fn into_response(self) -> Response {
        match self {
            // What is wrong with an event. The standard wants 403 for it, and
            // programs then don't send the same event again and again.
            Self::App(e @ AppError::BadRequestCode { .. }) => {
                let why = format!("<C:valid-calendar-data/><D:responsedescription>{}</D:responsedescription>", escape(&e.to_string()));
                Self::Broke(StatusCode::FORBIDDEN, why).into_response()
            }
            Self::App(AppError::Conflict(_)) => StatusCode::PRECONDITION_FAILED.into_response(),
            Self::App(e) => e.into_response(),
            Self::Broke(status, condition) => (status, xml_type(), xml::error(&condition)).into_response(),
            Self::Plain(status) => status.into_response(),
        }
    }
}

type Answer = Result<Response, Stop>;

fn xml_type() -> [(HeaderName, &'static str); 1] {
    [(header::CONTENT_TYPE, "application/xml; charset=utf-8")]
}

pub async fn discover() -> Response {
    (StatusCode::MOVED_PERMANENTLY, [(header::LOCATION, PREFIX)]).into_response()
}

/// What an address stands for.
#[derive(Debug, PartialEq, Eq)]
enum Place {
    Root,
    Person(i64),
    Calendars,
    Calendar(i64),
    Event(i64, String),
}

/// `path` as it was sent, still encoded; also a whole address.
fn place(path: &str) -> Option<Place> {
    let path = match path.split_once("://") {
        Some((_, rest)) => rest.find('/').map(|at| &rest[at..])?,
        None => path,
    };
    let rest = path.strip_prefix(PREFIX)?;
    let parts: Vec<String> =
        rest.split('/').map(|p| percent_decode_str(p).decode_utf8().ok().map(|p| p.into_owned())).collect::<Option<_>>()?;
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    Some(match parts.as_slice() {
        [""] => Place::Root,
        ["people", id] | ["people", id, ""] => Place::Person(id.parse().ok()?),
        ["calendars"] | ["calendars", ""] => Place::Calendars,
        ["calendars", id] | ["calendars", id, ""] => Place::Calendar(id.parse().ok()?),
        ["calendars", id, name] => Place::Event(id.parse().ok()?, (*name).to_string()),
        _ => return None,
    })
}

fn calendar_path(id: i64) -> String {
    format!("{CALENDARS}{id}/")
}

fn event_path(calendar: i64, name: &str) -> String {
    format!("{CALENDARS}{calendar}/{}", urlencode(name))
}

/// Name and password as a program sends them.
fn credentials(headers: &HeaderMap) -> Option<(String, String)> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, data) = value.split_once(' ')?;
    let data = scheme.eq_ignore_ascii_case("basic").then(|| base64::engine::general_purpose::STANDARD.decode(data.trim()).ok())??;
    let text = String::from_utf8(data).ok()?;
    text.split_once(':').map(|(name, password)| (name.to_string(), password.to_string()))
}

/// Who asks. If tiny-auth can't say, that is a 503: after a 401 a phone
/// asks its owner for the password.
async fn sign_in(state: &AppState, headers: &HeaderMap, client: &str) -> Result<Person, Stop> {
    if !state.auth.is_enabled() {
        return Person::ask(state, 0).await?.ok_or(Stop::Plain(StatusCode::UNAUTHORIZED));
    }
    if let Some((email, password)) = credentials(headers) {
        match state.auth.check_device(DEVICE_PURPOSE_CALENDAR, &password, client).await {
            Ok(device) if device.user.email.eq_ignore_ascii_case(email.trim()) => return Ok(Person::of(state, device.user).await?),
            Ok(_) | Err(DeviceRefusal::Unknown) => tracing::info!("a calendar program was refused: wrong email or password"),
            Err(DeviceRefusal::Throttled) => return Err(Stop::Plain(StatusCode::TOO_MANY_REQUESTS)),
            Err(DeviceRefusal::Unavailable) => return Err(AppError::Unavailable("asking tiny-auth about a device failed".into()).into()),
        }
    }
    Err(Stop::Plain(StatusCode::UNAUTHORIZED))
}

pub async fn handle(State(state): State<AppState>, ClientAddr(client): ClientAddr, req: Request) -> Response {
    let mut res = match answer(&state, req, &client).await {
        Ok(res) => res,
        Err(stop) => stop.into_response(),
    };
    let unauthorized = res.status() == StatusCode::UNAUTHORIZED;
    let throttled = res.status() == StatusCode::TOO_MANY_REQUESTS;
    let headers = res.headers_mut();
    if throttled {
        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("300"));
    }
    if unauthorized {
        headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Basic realm=\"Calendar\", charset=\"UTF-8\""));
    }
    headers.insert(HeaderName::from_static("dav"), HeaderValue::from_static("1, 3, calendar-access"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    res
}

async fn answer(state: &AppState, req: Request, client: &str) -> Answer {
    let (head, body) = req.into_parts();
    let method = head.method.as_str().to_string();
    if method == "OPTIONS" {
        return Ok(([(header::ALLOW, "OPTIONS, GET, HEAD, PUT, DELETE, PROPFIND, PROPPATCH, REPORT")], ()).into_response());
    }
    let person = sign_in(state, &head.headers, client).await?;
    // iPhones ask for a list of tasks right away, at an address of their
    // own making.
    if matches!(method.as_str(), "MKCALENDAR" | "MKCOL") {
        return Err(Stop::Plain(StatusCode::FORBIDDEN));
    }
    let place = place(head.uri.path()).ok_or(Stop::Plain(StatusCode::NOT_FOUND))?;
    let dav = Dav { state, all: person.reader.synced(), person };
    match (method.as_str(), place) {
        ("PROPFIND", place) => {
            let props = xml::propfind(&text(body).await?)?;
            // Without a depth it would be everything below, which nobody
            // gets; one level is what programs mean.
            let below = head.headers.get("depth").is_none_or(|d| d != "0");
            dav.propfind(&place, &props, below).await
        }
        ("REPORT", Place::Calendar(id)) => dav.report(id, xml::report(&text(body).await?)?).await,
        ("REPORT", _) => Err(Problem::UnsupportedReport.into()),
        ("GET" | "HEAD", Place::Event(calendar, name)) => dav.get(calendar, &name).await,
        ("PUT", Place::Event(calendar, name)) => {
            let text = text(body).await?;
            dav.put(calendar, &name, text, expected(&head.headers)?).await
        }
        ("DELETE", Place::Event(calendar, name)) => dav.delete(calendar, &name, expected(&head.headers)?).await,
        // Calendars are named and coloured by whoever manages them, in the
        // app. A whole one is also deleted there: on a phone it takes one
        // tap.
        ("PROPPATCH", place) => dav.proppatch(&place, &xml::proppatch(&text(body).await?)?),
        ("DELETE", _) => Err(Stop::Plain(StatusCode::FORBIDDEN)),
        _ => Err(Stop::Plain(StatusCode::METHOD_NOT_ALLOWED)),
    }
}

async fn text(body: Body) -> Result<String, Stop> {
    let bytes = to_bytes(body, MAX_BODY).await.map_err(|_| Stop::Plain(StatusCode::PAYLOAD_TOO_LARGE))?;
    String::from_utf8(bytes.into()).map_err(|_| Stop::Plain(StatusCode::BAD_REQUEST))
}

/// What the program believes is there, so that it doesn't overwrite what
/// it hasn't seen.
fn expected(headers: &HeaderMap) -> Result<Expected, Stop> {
    let get = |name| headers.get(name).map(|v: &HeaderValue| v.to_str().map(str::trim).map_err(|_| Stop::Plain(StatusCode::BAD_REQUEST)));
    if let Some(tags) = get(header::IF_MATCH).transpose()? {
        if tags == "*" {
            return Ok(Expected::Something);
        }
        let tag = |t: &str| t.trim().trim_start_matches("W/").trim_matches('"').to_string();
        return Ok(Expected::Etags(tags.split(',').map(tag).collect()));
    }
    Ok(if get(header::IF_NONE_MATCH).transpose()? == Some("*") { Expected::Nothing } else { Expected::Any })
}

struct Dav<'a> {
    state: &'a AppState,
    person: Person,
    /// The calendars there are for this person.
    all: Vec<Synced>,
}

impl Dav<'_> {
    fn calendar(&self, id: i64) -> Result<&Synced, Stop> {
        self.all.iter().find(|c| c.calendar.id == id).ok_or(Stop::Plain(StatusCode::NOT_FOUND))
    }

    // ---- Reading ----

    async fn propfind(&self, place: &Place, props: &Props, below: bool) -> Answer {
        let mut out = Multistatus::default();
        match place {
            Place::Root => self.show(&mut out, PREFIX, props, &self.root_props()),
            Place::Person(id) if *id == self.person.id => self.show(&mut out, &self.principal(), props, &self.person_props()),
            Place::Person(_) => return Err(Stop::Plain(StatusCode::NOT_FOUND)),
            Place::Calendars => {
                self.show(&mut out, CALENDARS, props, &self.home_props());
                if below {
                    let names = service::with_owners(self.state, self.all.iter().map(|c| c.calendar.clone()).collect()).await;
                    for (c, named) in self.all.iter().zip(&names) {
                        self.show(&mut out, &calendar_path(c.calendar.id), props, &self.calendar_props(c, named));
                    }
                }
            }
            Place::Calendar(id) => {
                let c = self.calendar(*id)?;
                let named = service::with_owners(self.state, vec![c.calendar.clone()]).await;
                self.show(&mut out, &calendar_path(*id), props, &self.calendar_props(c, named.first().unwrap_or(&c.calendar)));
                if below {
                    for (name, row) in self.person.reader.dav_events(*id, None).await? {
                        self.show_event(&mut out, c, &name, &row, props);
                    }
                }
            }
            Place::Event(id, name) => {
                let c = self.calendar(*id)?;
                let row = self.person.reader.dav_event(*id, name).await?.ok_or(Stop::Plain(StatusCode::NOT_FOUND))?;
                self.show_event(&mut out, c, name, &row, props);
            }
        }
        Ok((MULTI_STATUS, xml_type(), out.finish(None)).into_response())
    }

    async fn report(&self, id: i64, report: Report) -> Answer {
        let c = self.calendar(id)?;
        let reader = &self.person.reader;
        let mut out = Multistatus::default();
        let mut token = None;
        match report {
            Report::Query(props, filter) => {
                let range = match filter {
                    Filter::Nothing => return Ok((MULTI_STATUS, xml_type(), out.finish(None)).into_response()),
                    Filter::All => None,
                    Filter::Range(from, to) => Some((from, to, &self.person.zone)),
                };
                for (name, row) in reader.dav_events(id, range).await? {
                    self.show_event(&mut out, c, &name, &row, &props);
                }
            }
            Report::Multiget(props, hrefs) => {
                let all: std::collections::HashMap<String, EventRow> = reader.dav_events(id, None).await?.into_iter().collect();
                for asked in hrefs {
                    let found = match place(&asked) {
                        Some(Place::Event(calendar, name)) if calendar == id => all.get_key_value(&name),
                        _ => None,
                    };
                    match found {
                        Some((name, row)) => self.show_event(&mut out, c, name, row, &props),
                        None => out.gone(&asked),
                    }
                }
            }
            Report::Sync(props, since) => {
                let since = since.map(|t| self.since(c, &t)).transpose()?;
                // The token was read before the events, so a change in
                // between comes once more, and never not at all.
                match since {
                    None => {
                        for (name, row) in reader.dav_events(id, None).await? {
                            self.show_event(&mut out, c, &name, &row, &props);
                        }
                    }
                    Some(seq) => {
                        for (name, row) in reader.dav_changes(id, seq).await? {
                            match row {
                                Some(row) => self.show_event(&mut out, c, &name, &row, &props),
                                None => out.gone(&event_path(id, &name)),
                            }
                        }
                    }
                }
                token = Some(sync_token(c));
            }
        }
        Ok((MULTI_STATUS, xml_type(), out.finish(token.as_deref())).into_response())
    }

    /// The counter in a token. One that can't be ours makes the program
    /// start over, as after the return to an older backup.
    fn since(&self, c: &Synced, token: &str) -> Result<i64, Stop> {
        let own = token.strip_prefix(&token_start(c));
        let seq = own.and_then(|t| t.parse::<i64>().ok()).filter(|seq| (0..=c.seq).contains(seq));
        seq.ok_or_else(|| Stop::Broke(StatusCode::FORBIDDEN, "<D:valid-sync-token/>".into()))
    }

    async fn get(&self, calendar: i64, name: &str) -> Answer {
        let c = self.calendar(calendar)?;
        let row = self.person.reader.dav_event(calendar, name).await?.ok_or(Stop::Plain(StatusCode::NOT_FOUND))?;
        let head = [(header::CONTENT_TYPE, "text/calendar; charset=utf-8".to_string()), (header::ETAG, format!("\"{}\"", c.etag(&row)))];
        Ok((head, c.source(&row)).into_response())
    }

    // ---- Writing ----

    async fn put(&self, calendar: i64, name: &str, text: String, expected: Expected) -> Answer {
        self.calendar(calendar)?;
        let done = service::put_source(self.state, &self.person.reader, calendar, name, text, &expected).await?;
        let (what, status) = match done {
            // No `ETag`: we don't keep the text letter for letter, and
            // without one the program fetches what we made of it.
            Put::Created => ("created", StatusCode::CREATED),
            Put::Changed => ("changed", StatusCode::NO_CONTENT),
            Put::UidAt(name) => {
                let there = format!("<C:no-uid-conflict>{}</C:no-uid-conflict>", href(&event_path(calendar, &name)));
                return Err(Stop::Broke(StatusCode::CONFLICT, there));
            }
        };
        self.audit("calendar.event_synced", calendar, what);
        Ok(status.into_response())
    }

    async fn delete(&self, calendar: i64, name: &str, expected: Expected) -> Answer {
        self.calendar(calendar)?;
        let row = self.person.reader.dav_event(calendar, name).await?.ok_or(Stop::Plain(StatusCode::NOT_FOUND))?;
        if !expected.allows(Some(&row.etag)) {
            return Err(Stop::Plain(StatusCode::PRECONDITION_FAILED));
        }
        // The etag again: it may have changed since the line above.
        let target = Target { etag: Some(row.etag), ..Default::default() };
        service::delete_event(self.state, &self.person.reader, row.id, &target).await?;
        self.audit("calendar.event_synced", calendar, "deleted");
        Ok(StatusCode::NO_CONTENT.into_response())
    }

    fn audit(&self, event: &str, calendar: i64, what: &str) {
        let by = self.person.caller.label();
        tracing::info!(target: "audit", log = "audit", event, calendar_id = calendar, what, by = %by);
    }

    /// Nothing can be set from outside, and each property says so.
    fn proppatch(&self, place: &Place, names: &[Name]) -> Answer {
        let path = match place {
            Place::Root => PREFIX.to_string(),
            Place::Person(_) => self.principal(),
            Place::Calendars => CALENDARS.to_string(),
            Place::Calendar(id) => {
                self.calendar(*id)?;
                calendar_path(*id)
            }
            Place::Event(..) => return Err(Stop::Plain(StatusCode::FORBIDDEN)),
        };
        let mut out = Multistatus::default();
        out.add(&path, &[(FORBIDDEN, names.iter().map(|n| element(n, "")).collect())]);
        Ok((MULTI_STATUS, xml_type(), out.finish(None)).into_response())
    }

    // ---- Properties ----

    fn principal(&self) -> String {
        format!("{PREFIX}people/{}/", self.person.id)
    }

    fn show(&self, out: &mut Multistatus, path: &str, asked: &Props, has: &[(&str, &str, String)]) {
        let own = |(ns, name, value): &(&str, &str, String)| element(&((*ns).to_string(), (*name).to_string()), value);
        match asked {
            Props::All => out.add(path, &[(OK, has.iter().map(own).collect())]),
            Props::Names => out.add(path, &[(OK, has.iter().map(|(ns, name, _)| own(&(ns, name, String::new()))).collect())]),
            Props::List(names) => {
                let (mut found, mut missing) = (String::new(), String::new());
                for asked in names {
                    match has.iter().find(|(ns, name, _)| *ns == asked.0 && *name == asked.1) {
                        Some(p) => found.push_str(&own(p)),
                        None => missing.push_str(&element(asked, "")),
                    }
                }
                // Only what is there, unless there is nothing.
                if found.is_empty() && !missing.is_empty() {
                    out.add(path, &[(NOT_FOUND, missing)]);
                } else {
                    out.add(path, &[(OK, found), (NOT_FOUND, missing)]);
                }
            }
        }
    }

    fn show_event(&self, out: &mut Multistatus, c: &Synced, name: &str, row: &EventRow, asked: &Props) {
        let mut has = vec![
            (DAV, "resourcetype", String::new()),
            (DAV, "getetag", escape(&format!("\"{}\"", c.etag(row)))),
            (DAV, "getcontenttype", "text/calendar; charset=utf-8; component=vevent".into()),
            (DAV, "current-user-privilege-set", privileges(c.level)),
        ];
        // The text itself only for those who ask for it.
        if matches!(asked, Props::List(names) if names.iter().any(|(ns, name)| ns == CALDAV && name == "calendar-data")) {
            has.push((CALDAV, "calendar-data", escape(&c.source(row))));
        }
        self.show(out, &event_path(c.calendar.id, name), asked, &has);
    }

    fn root_props(&self) -> Vec<(&'static str, &'static str, String)> {
        vec![
            (DAV, "resourcetype", "<D:collection/>".into()),
            (DAV, "current-user-principal", href(&self.principal())),
            (DAV, "principal-collection-set", href(&format!("{PREFIX}people/"))),
            (CALDAV, "calendar-home-set", href(CALENDARS)),
        ]
    }

    fn person_props(&self) -> Vec<(&'static str, &'static str, String)> {
        let mut props = vec![
            (DAV, "resourcetype", "<D:collection/><D:principal/>".into()),
            (DAV, "displayname", escape(&self.person.name)),
            (DAV, "principal-URL", href(&self.principal())),
            (DAV, "current-user-principal", href(&self.principal())),
            (CALDAV, "calendar-home-set", href(CALENDARS)),
        ];
        if let tiny_auth_client::Caller::User(user) = &self.person.caller {
            props.push((CALDAV, "calendar-user-address-set", href(&format!("mailto:{}", user.email))));
        }
        props
    }

    fn home_props(&self) -> Vec<(&'static str, &'static str, String)> {
        vec![
            (DAV, "resourcetype", "<D:collection/>".into()),
            (DAV, "current-user-principal", href(&self.principal())),
            (DAV, "owner", href(&self.principal())),
            // No new calendars from a program.
            (DAV, "current-user-privilege-set", privileges(Level::Read)),
        ]
    }

    /// `named` is the calendar with its owner's name.
    fn calendar_props(&self, c: &Synced, named: &Calendar) -> Vec<(&'static str, &'static str, String)> {
        let report = |r: &str| format!("<D:supported-report><D:report><{r}/></D:report></D:supported-report>");
        let mut props = vec![
            (DAV, "resourcetype", "<D:collection/><C:calendar/>".into()),
            (DAV, "displayname", escape(&crate::web::calendar_label(&self.person.tr, named))),
            (DAV, "current-user-principal", href(&self.principal())),
            (DAV, "current-user-privilege-set", privileges(c.level)),
            (DAV, "sync-token", escape(&sync_token(c))),
            (
                DAV,
                "supported-report-set",
                ["C:calendar-query", "C:calendar-multiget", "D:sync-collection"].into_iter().map(report).collect(),
            ),
            (SERVER, "getctag", escape(&sync_token(c))),
            (CALDAV, "supported-calendar-component-set", "<C:comp name=\"VEVENT\"/>".into()),
            (CALDAV, "supported-calendar-data", "<C:calendar-data content-type=\"text/calendar\" version=\"2.0\"/>".into()),
            (CALDAV, "max-resource-size", MAX_SERIES_BYTES.to_string()),
            (APPLE, "calendar-color", escape(&c.calendar.color)),
        ];
        if c.calendar.own {
            props.push((DAV, "owner", href(&self.principal())));
        }
        props
    }
}

/// With and without alarms are two different sets of events, so whoever goes
/// from one to the other starts over.
fn token_start(c: &Synced) -> String {
    format!("{TOKEN}{}:{}", c.calendar.id, if c.without_alarms() { "r:" } else { "" })
}

fn sync_token(c: &Synced) -> String {
    format!("{}{}", token_start(c), c.seq)
}

fn privileges(level: Level) -> String {
    let all: &[&str] = if level >= Level::Edit {
        &["read", "write", "write-content", "bind", "unbind", "read-current-user-privilege-set"]
    } else {
        &["read", "read-current-user-privilege-set"]
    };
    all.iter().map(|p| format!("<D:privilege><D:{p}/></D:privilege>")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_as_we_write_them() {
        for name in ["a@b.ics", "ä b/c.ics", "100%.ics"] {
            assert_eq!(place(&event_path(3, name)), Some(Place::Event(3, name.into())), "{name}");
        }
        assert_eq!(place("/dav/"), Some(Place::Root));
        assert_eq!(place("/dav/calendars"), Some(Place::Calendars));
        assert_eq!(place(&format!("https://calendar.example.com{}", calendar_path(3))), Some(Place::Calendar(3)));
        assert_eq!(place("/dav/people/2/"), Some(Place::Person(2)));
        for wrong in ["/", "/dav", "/dav/x/", "/dav/calendars/x/", "/dav/calendars/3/a/b", "/dav/calendars/3/%ff.ics", "https://x"] {
            assert_eq!(place(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_program_says_what_it_expects() {
        let read = |name: HeaderName, value: &str| expected(&HeaderMap::from_iter([(name, value.parse().unwrap())])).ok().unwrap();
        assert!(matches!(expected(&HeaderMap::new()), Ok(Expected::Any)));
        assert!(matches!(read(header::IF_NONE_MATCH, "*"), Expected::Nothing));
        assert!(matches!(read(header::IF_MATCH, "*"), Expected::Something));
        let tags = read(header::IF_MATCH, "\"a\", W/\"b\"");
        assert!(tags.allows(Some("a")) && tags.allows(Some("b")) && !tags.allows(Some("c")) && !tags.allows(None));
    }
}
