//! The rest of the suite, asked live and as the person looking (ADR 94):
//! its dates for the week and the month, and the contacts, deals and
//! projects an event is linked with. Nothing is copied here, and an app
//! that doesn't answer is only missing (ADR 6).

use std::time::Duration;

use jiff::civil::Date;
use tiny_calendar_api::Record;
use tiny_core::config::SuiteApp;
use tiny_core::dates::{DatesResponse, DaysOff, SuiteDate, ABSENCE, HOLIDAY, INVOICE, TASK};
use tiny_core::http::ApiError;
use tiny_core::i18n::Tr;
use tiny_crm_client::TinyCrmClient;
use tiny_projects_client::TinyProjectsClient;

use crate::AppState;

const TIMEOUT: Duration = Duration::from_millis(1500);

/// What can be switched on and off, and which app has it.
pub const LAYERS: [(&str, &str); 4] = [(HOLIDAY, "time"), (ABSENCE, "time"), (TASK, "projects"), (INVOICE, "orders")];

/// The suite's dates in a window.
#[derive(Default)]
pub struct SuiteDates {
    /// With full addresses instead of paths.
    pub dates: Vec<SuiteDate>,
    /// Names of the apps that didn't answer.
    pub missing: Vec<&'static str>,
}

/// One of the suite's apps, unless the org doesn't use it (ADR 97).
fn app<'a>(state: &'a AppState, id: &str) -> Option<&'a SuiteApp> {
    state.apps.iter().find(|a| a.id == id && tiny_core::features::on(a.id))
}

/// Asks the apps behind the layers that are on. Both days are included.
pub async fn dates(state: &AppState, token: Option<&str>, lang: &str, (from, to): (Date, Date), layers: &[&str]) -> SuiteDates {
    let mut asked: Vec<SuiteApp> = Vec::new();
    for (_, id) in LAYERS.iter().filter(|(layer, _)| layers.contains(layer)) {
        if let Some(app) = app(state, id).filter(|a| !asked.iter().any(|b| b.id == a.id)) {
            asked.push(app.clone());
        }
    }
    let mut answers = tokio::task::JoinSet::new();
    for (i, app) in asked.iter().enumerate() {
        let (base, token) = (app.url.clone(), token.map(str::to_string));
        let path = format!("/api/v1/dates?from={from}&to={to}&lang={lang}");
        answers.spawn(async move { (i, tiny_ui::search::ask::<DatesResponse>(&base, &path, token.as_deref()).await) });
    }
    let mut got: Vec<_> = answers.join_all().await;
    got.sort_by_key(|(i, _)| *i);
    let mut all = SuiteDates::default();
    for (i, answer) in got {
        let app = &asked[i];
        match answer {
            Err(_) => all.missing.push(app.name),
            // Not open to this person, so there is nothing for them.
            Ok(None) => {}
            Ok(Some(answer)) => {
                // An app speaks only for its own kinds.
                let its = |d: &SuiteDate| layers.contains(&d.kind.as_str()) && LAYERS.contains(&(d.kind.as_str(), app.id));
                all.dates.extend(
                    answer
                        .dates
                        .into_iter()
                        .filter(its)
                        .map(|d| SuiteDate { path: d.path.filter(|p| p.starts_with('/')).map(|p| format!("{}{p}", app.public_url)), ..d }),
                );
            }
        }
    }
    all
}

/// The days someone doesn't work, for their booking page (ADR 96). None
/// are known while tiny-time doesn't answer, or isn't there.
pub async fn days_off(state: &AppState, person: i64, (from, to): (Date, Date)) -> Vec<Date> {
    let Some(app) = app(state, "time") else { return Vec::new() };
    let path = format!("/api/v1/days-off/{person}?from={from}&to={to}");
    let secret = tiny_core::config::stack_secret_from_env();
    match tiny_ui::search::ask::<DaysOff>(&app.url, &path, secret.as_deref()).await {
        Ok(off) => off.unwrap_or_default().days.iter().filter_map(|d| d.parse().ok()).collect(),
        Err(_) => {
            tracing::warn!("tiny-time doesn't answer, so a booking page doesn't know who is away");
            Vec::new()
        }
    }
}

/// A linked record as the person sees it.
pub struct LinkView {
    pub record: Record,
    pub kind: String,
    pub name: String,
    pub href: String,
}

/// A record to choose.
pub struct RecordOption {
    pub record: Record,
    pub name: String,
}

/// What an app said about records. `Closed`: it isn't open to this person,
/// or the org doesn't use it.
enum Found {
    Names(Vec<RecordOption>),
    Closed,
    Down,
}

fn found<T>(kind: (&str, &str), answer: Result<Vec<T>, ApiError>, name: impl Fn(T) -> (i64, String)) -> Found {
    match answer {
        Ok(all) => Found::Names(
            all.into_iter()
                .map(|t| {
                    let (id, name) = name(t);
                    RecordOption { record: Record { app: kind.0.into(), kind: kind.1.into(), id }, name }
                })
                .collect(),
        ),
        Err(ApiError::Status { status: 401 | 403, .. }) => Found::Closed,
        Err(_) => Found::Down,
    }
}

/// The records of one kind: those with these ids, or all to choose from.
async fn records(state: &AppState, token: Option<&str>, kind: (&str, &str), ids: Option<&[i64]>) -> Found {
    let Some(app) = app(state, kind.0).filter(|_| tiny_core::features::record_on(kind.0, kind.1)) else { return Found::Closed };
    if !tiny_core::availability::is_available(&app.url).await {
        return Found::Down;
    }
    if kind.0 == "projects" {
        let client = TinyProjectsClient::with_timeout(&app.url, TIMEOUT);
        let client = if let Some(t) = token { client.with_user_token(t) } else { client };
        return found(kind, client.list_projects().await, |p| (p.id, p.name));
    }
    let client = TinyCrmClient::with_timeout(&app.url, TIMEOUT);
    let client = if let Some(t) = token { client.with_user_token(t) } else { client };
    match (kind.1, ids) {
        ("deal", Some(ids)) => found(kind, client.list_deals_by_ids(ids).await, |d| (d.id, d.title)),
        ("deal", None) => found(kind, client.list_deals().await, |d| (d.id, d.title)),
        (_, Some(ids)) => found(kind, client.list_contacts_by_ids(ids).await, |c| (c.id, c.name)),
        (_, None) => found(kind, client.list_contacts().await, |c| {
            let company = c.company_name.filter(|n| !n.is_empty()).map(|n| format!(" ({n})")).unwrap_or_default();
            (c.id, format!("{}{company}", c.name))
        }),
    }
}

const CONTACT: (&str, &str) = Record::KINDS[0];
const DEAL: (&str, &str) = Record::KINDS[1];
const PROJECT: (&str, &str) = Record::KINDS[2];

/// The three kinds at once, `None` for what isn't asked for.
async fn all_kinds(state: &AppState, token: Option<&str>, wanted: impl Fn((&str, &str)) -> Option<Option<Vec<i64>>>) -> [Option<Found>; 3] {
    let one = |kind: (&'static str, &'static str)| {
        let ids = wanted(kind);
        async move {
            match ids {
                Some(ids) => Some(records(state, token, kind, ids.as_deref()).await),
                None => None,
            }
        }
    };
    let (a, b, c) = tokio::join!(one(CONTACT), one(DEAL), one(PROJECT));
    [a, b, c]
}

fn kind_name(tr: &Tr, kind: &str) -> String {
    tr.t(&format!("record-{kind}"))
}

/// The page of a record in its app.
fn href(state: &AppState, r: &Record) -> String {
    let base = app(state, &r.app).map(|a| a.public_url.as_str()).unwrap_or_default();
    match r.kind.as_str() {
        "deal" => format!("{base}/deals/{}/edit", r.id),
        "project" => format!("{base}/projects/{}", r.id),
        _ => format!("{base}/contacts/{}", r.id),
    }
}

/// Names for linked records. One whose app is down, or doesn't know it any
/// more, goes by its number; one in an app that isn't open to this person
/// is left out.
pub async fn links(state: &AppState, token: Option<&str>, tr: &Tr, records: Vec<Record>) -> Vec<LinkView> {
    let ids = |kind: (&str, &str)| {
        let ids: Vec<i64> = records.iter().filter(|r| r.is(kind)).map(|r| r.id).collect();
        (!ids.is_empty()).then_some(Some(ids))
    };
    let answers = all_kinds(state, token, ids).await;
    let mut views = Vec::new();
    for r in &records {
        let Some(i) = Record::KINDS.iter().position(|k| r.is(*k)) else { continue };
        let name = match &answers[i] {
            Some(Found::Closed) => continue,
            Some(Found::Names(all)) => all.iter().find(|o| o.record == *r).map(|o| o.name.clone()),
            _ => None,
        };
        views.push(LinkView {
            kind: kind_name(tr, &r.kind),
            name: name.unwrap_or_else(|| format!("#{}", r.id)),
            href: href(state, r),
            record: r.clone(),
        });
    }
    views
}

/// Records of one kind to choose from.
pub struct OptionGroup {
    pub label: String,
    pub options: Vec<RecordOption>,
}

/// Everything an event could be linked with, as far as the apps answer.
pub async fn options(state: &AppState, token: Option<&str>, tr: &Tr) -> Vec<OptionGroup> {
    let answers = all_kinds(state, token, |_| Some(None)).await;
    let mut groups = Vec::new();
    for (kind, answer) in Record::KINDS.iter().zip(answers) {
        if let Some(Found::Names(mut options)) = answer {
            if !options.is_empty() {
                options.sort_by_key(|o| o.name.to_lowercase());
                groups.push(OptionGroup { label: tr.t(&format!("records-{}", kind.1)), options });
            }
        }
    }
    groups
}
