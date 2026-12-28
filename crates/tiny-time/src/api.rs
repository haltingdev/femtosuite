//! REST API (JSON) mounted under /api/v1 (ADR 38). Every handler acts as
//! the caller through `service.rs`.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use tiny_core::error::AppResult;
use tiny_core::health::HealthResponse;
use tiny_time_api::*;

use crate::access::Me;
use crate::names::{Names, Sight};
use axum::response::IntoResponse;

use crate::{caller, clock, holidays, pay, roster, service, AppState, CallerExt};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/commands", get(commands))
        .route("/entries", get(list_entries).post(create_entry))
        .route("/entries/{id}", get(get_entry).put(update_entry).delete(delete_entry))
        .route("/timer", get(get_timer).delete(discard_timer))
        .route("/timer/start", post(start_timer))
        .route("/timer/stop", post(stop_timer))
        .route("/weeks/pending", get(pending_weeks))
        .route("/weeks/{week}", get(my_week))
        .route("/weeks/{week}/submit", post(submit_week))
        .route("/weeks/{week}/withdraw", post(withdraw_week))
        .route("/weeks/{week}/users/{user}", get(user_week))
        .route("/weeks/{week}/users/{user}/approve", post(approve_week))
        .route("/weeks/{week}/users/{user}/return", post(return_week))
        .route("/weeks/{week}/users/{user}/reopen", post(reopen_week))
        .route("/report", get(report))
        .route("/report/csv", get(report_csv))
        .route("/hours", get(hours))
        .route("/billable", get(billable))
        .route("/entries/mark-billed", post(mark_billed))
        .route("/entries/unbill", post(unbill))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/pay-models", get(list_pay_models).post(create_pay_model))
        .route("/pay-models/{id}", axum::routing::delete(delete_pay_model))
        .route("/absences", get(list_absences).post(create_absences))
        .route("/absences/{id}", axum::routing::delete(delete_absence))
        .route("/overtime", get(list_overtime).post(create_overtime))
        .route("/overtime/{id}", axum::routing::delete(delete_overtime))
        .route("/statements/{user}/{month}", get(get_statement))
        .route("/statements/{user}/{month}/csv", get(statement_csv))
        .route("/worktime/{user}/{month}", get(get_worktime))
        .route("/worktime/{user}/{month}/csv", get(worktime_csv))
        .route("/statements/{user}/{month}/close", post(close_month))
        .route("/statements/{user}/{month}/reopen", post(reopen_month))
        .route("/team", get(team))
        .route("/holidays", get(list_holidays))
        .route("/dates", get(dates))
        .route("/days-off/{user}", get(days_off))
        .route("/roster/weeks/{week}", get(roster_week))
        .route("/roster/weeks/{week}/publish", post(publish_roster))
        .route("/roster/weeks/{week}/fill", post(fill_roster))
        .route("/roster/weeks/{week}/csv", get(roster_csv))
        .route("/roster/usual", get(list_usual).post(create_usual))
        .route("/roster/usual/{id}", axum::routing::put(update_usual).delete(delete_usual))
        .route("/roster/shifts", post(create_shift))
        .route("/roster/shifts/{id}", get(get_shift).put(update_shift).delete(delete_shift))
        .route("/roster/swaps", get(swaps))
        .route("/roster/swaps/offers", post(offer_shift))
        .route("/roster/swaps/offers/{id}", axum::routing::delete(withdraw_offer))
        .route("/roster/swaps/requests", post(ask_for_shift))
        .route("/roster/swaps/requests/{id}", axum::routing::delete(end_request))
        .route("/roster/swaps/requests/{id}/agree", post(agree_to_swap))
        .route("/roster/swaps/requests/{id}/approve", post(approve_request))
        .route("/roster/positions", get(list_positions).post(create_position))
        .route("/roster/positions/{id}", axum::routing::put(rename_position).delete(delete_position))
}

fn me(c: &CallerExt) -> AppResult<Me> {
    Me::of(caller(c))
}

/// tiny-time's slash commands for the search bar (ADR 48), the same
/// entries as its menu.
async fn commands(c: CallerExt, Query(params): Query<tiny_core::commands::CommandsParams>) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let mut specs = Vec::new();
    if let Ok(me) = me(&c) {
        specs.push(C::new("entry.new", "/entries/new"));
        specs.push(C::go("go.week", "/week", "nav-week"));
        specs.push(C::go("go.entries", "/entries", "nav-entries"));
        specs.push(C::go("go.month", "/month", "nav-month"));
        specs.push(C::go("go.worktime", "/worktime", "nav-worktime"));
        specs.push(C::go("go.absences", "/absences", "person-absences"));
        specs.push(C::go("go.roster", "/roster", "nav-roster"));
        specs.push(C::go("go.reports", "/reports", "nav-reports"));
        if me.approves {
            specs.push(C::go("go.approvals", "/approvals", "nav-approvals"));
        }
        if me.pay_read {
            specs.push(C::go("go.team", "/team", "nav-team"));
        }
        if me.settings {
            specs.push(C::go("go.settings", "/settings", "nav-settings"));
        }
    }
    specs.retain(|s| tiny_core::features::area_of_path("time", s.path()).is_none_or(|a| tiny_core::features::on(a.id)));
    Json(tiny_ui::command_list(
        "time",
        &[("en", crate::i18n::TIME_FTL_EN), ("de", crate::i18n::TIME_FTL_DE)],
        params.lang.as_deref(),
        specs,
    ))
}

async fn names(state: &AppState, headers: &HeaderMap) -> Names {
    Names::load(state, tiny_core::web::session_token(headers)).await
}

/// Project sight of the acting person, for bookings.
fn sight(state: &AppState, headers: &HeaderMap) -> Sight {
    Sight::new(state, tiny_core::web::session_token(headers))
}

async fn health(draining: tiny_core::serve::Draining) -> impl axum::response::IntoResponse {
    HealthResponse::answer("tiny-time", draining)
}

// ---- Entries ----

async fn list_entries(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(p): Query<ListEntriesParams>,
) -> AppResult<Json<Vec<EntryView>>> {
    let entries = service::list(&state.pool, &me(&c)?, &p).await?;
    let names = names(&state, &headers).await;
    Ok(Json(entries.into_iter().map(|e| names.view(e)).collect()))
}

async fn get_entry(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Json<EntryView>> {
    let e = service::entry(&state.pool, &me(&c)?, id).await?;
    Ok(Json(names(&state, &headers).await.view(e)))
}

async fn create_entry(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Json(input): Json<EntryInput>,
) -> AppResult<Json<Entry>> {
    Ok(Json(service::create(&state.pool, &me(&c)?, &sight(&state, &headers), &input).await?))
}

async fn update_entry(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<EntryInput>,
) -> AppResult<Json<Entry>> {
    Ok(Json(service::update(&state.pool, &me(&c)?, &sight(&state, &headers), id, &input).await?))
}

async fn delete_entry(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    service::delete(&state.pool, &me(&c)?, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Timer ----

async fn get_timer(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Option<Timer>>> {
    Ok(Json(service::timer(&state.pool, &me(&c)?).await?))
}

async fn start_timer(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Json(input): Json<StartTimer>,
) -> AppResult<Json<Timer>> {
    Ok(Json(service::start_timer(&state.pool, &me(&c)?, &sight(&state, &headers), &input).await?))
}

async fn stop_timer(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Entry>> {
    let tz = clock::zone(caller(&c));
    Ok(Json(service::stop_timer(&state.pool, &me(&c)?, &tz).await?))
}

async fn discard_timer(State(state): State<AppState>, c: CallerExt) -> AppResult<StatusCode> {
    service::discard_timer(&state.pool, &me(&c)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Weeks ----

async fn my_week(State(state): State<AppState>, c: CallerExt, Path(week): Path<String>) -> AppResult<Json<Week>> {
    let me = me(&c)?;
    Ok(Json(service::week(&state.pool, &me, me.own()?, &week).await?))
}

async fn user_week(State(state): State<AppState>, c: CallerExt, Path((week, user)): Path<(String, i64)>) -> AppResult<Json<Week>> {
    Ok(Json(service::week(&state.pool, &me(&c)?, user, &week).await?))
}

async fn submit_week(State(state): State<AppState>, c: CallerExt, Path(week): Path<String>) -> AppResult<Json<Week>> {
    Ok(Json(service::submit(&state.pool, &me(&c)?, &week).await?))
}

async fn withdraw_week(State(state): State<AppState>, c: CallerExt, Path(week): Path<String>) -> AppResult<Json<Week>> {
    Ok(Json(service::withdraw(&state.pool, &me(&c)?, &week).await?))
}

async fn approve_week(State(state): State<AppState>, c: CallerExt, Path((week, user)): Path<(String, i64)>) -> AppResult<Json<Week>> {
    Ok(Json(service::approve(&state.pool, &me(&c)?, user, &week).await?))
}

async fn return_week(
    State(state): State<AppState>,
    c: CallerExt,
    Path((week, user)): Path<(String, i64)>,
    Json(input): Json<ReturnWeek>,
) -> AppResult<Json<Week>> {
    Ok(Json(service::return_week(&state.pool, &me(&c)?, user, &week, &input.note).await?))
}

async fn reopen_week(State(state): State<AppState>, c: CallerExt, Path((week, user)): Path<(String, i64)>) -> AppResult<Json<Week>> {
    Ok(Json(service::reopen(&state.pool, &me(&c)?, user, &week).await?))
}

/// Weeks waiting for approval (approvers).
async fn pending_weeks(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Json<Vec<Week>>> {
    let me = me(&c)?;
    let names = names(&state, &headers).await;
    let mut weeks = Vec::new();
    for (user, week) in service::pending(&state.pool, &me).await? {
        let mut w = service::week(&state.pool, &me, user, &week).await?;
        w.user_name = Some(names.user(user));
        weeks.push(w);
    }
    Ok(Json(weeks))
}

// ---- Report, settings ----

async fn report(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(p): Query<ReportParams>) -> AppResult<Json<Report>> {
    let names = names(&state, &headers).await;
    Ok(Json(service::report(&state.pool, &me(&c)?, &p, &names, "—").await?))
}

async fn report_csv(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(p): Query<ReportParams>,
) -> AppResult<axum::response::Response> {
    let tr = crate::i18n::tr(&headers);
    let names = names(&state, &headers).await;
    let report = service::report(&state.pool, &me(&c)?, &p, &names, &tr.t("report-none")).await?;
    let csv = crate::statement::report_csv(&report, &tr, tr.lang() == "de");
    let file = format!("hours-{}-{}.csv", report.from, report.to);
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"{file}\"")),
        ],
        csv,
    )
        .into_response())
}

async fn hours(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(p): Query<HoursParams>) -> AppResult<Json<Hours>> {
    let me = me(&c)?;
    let tr = crate::i18n::tr(&headers);
    let (names, today) = context_parts(&state, &c, &headers).await;
    Ok(Json(service::hours(&state.pool, &me, &names, &p, today, &tr.t("report-none")).await?))
}

async fn billable(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(p): Query<BillableParams>,
) -> AppResult<Json<Billable>> {
    let me = me(&c)?;
    let names = names(&state, &headers).await;
    Ok(Json(service::billable(&state.pool, &me, &names, &p).await?))
}

async fn mark_billed(State(state): State<AppState>, c: CallerExt, Json(m): Json<MarkBilled>) -> AppResult<Json<BillingResult>> {
    Ok(Json(service::mark_billed(&state.pool, &me(&c)?, &m).await?))
}

async fn unbill(State(state): State<AppState>, c: CallerExt, Json(u): Json<Unbill>) -> AppResult<Json<BillingResult>> {
    Ok(Json(service::unbill(&state.pool, &me(&c)?, &u).await?))
}

async fn get_settings(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Settings>> {
    me(&c)?;
    Ok(Json(crate::db::settings(&state.pool).await?))
}

async fn put_settings(State(state): State<AppState>, c: CallerExt, Json(s): Json<Settings>) -> AppResult<Json<Settings>> {
    Ok(Json(service::save_settings(&state.pool, &me(&c)?, &s).await?))
}

// ---- Pay data (step 2) ----

#[derive(serde::Deserialize, Default)]
pub struct PayQuery {
    #[serde(default)]
    user_id: Option<i64>,
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
}

/// Whose pay data: the requested person, else the caller.
fn whose(me: &Me, requested: Option<i64>) -> AppResult<i64> {
    match requested {
        Some(u) => Ok(u),
        None => me.own(),
    }
}

/// What statements need: names as the reader sees them, today in the
/// caller's zone.
pub async fn context_parts(state: &AppState, c: &CallerExt, headers: &HeaderMap) -> (Names, jiff::civil::Date) {
    (names(state, headers).await, clock::today(&clock::zone(caller(c))))
}

async fn list_pay_models(State(state): State<AppState>, c: CallerExt, Query(q): Query<PayQuery>) -> AppResult<Json<Vec<PayModel>>> {
    let me = me(&c)?;
    Ok(Json(pay::pay_models(&state.pool, &me, whose(&me, q.user_id)?).await?))
}

async fn create_pay_model(State(state): State<AppState>, c: CallerExt, Json(input): Json<PayModelInput>) -> AppResult<Json<PayModel>> {
    Ok(Json(pay::add_pay_model(&state.pool, &me(&c)?, &input).await?))
}

async fn delete_pay_model(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    pay::delete_pay_model(&state.pool, &me(&c)?, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_absences(State(state): State<AppState>, c: CallerExt, Query(q): Query<PayQuery>) -> AppResult<Json<Vec<Absence>>> {
    let me = me(&c)?;
    let from = q.from.unwrap_or_else(|| "0000-01-01".into());
    let to = q.to.unwrap_or_else(|| "9999-12-31".into());
    Ok(Json(pay::absences(&state.pool, &me, whose(&me, q.user_id)?, &from, &to).await?))
}

async fn create_absences(State(state): State<AppState>, c: CallerExt, Json(input): Json<AbsenceInput>) -> AppResult<Json<Vec<Absence>>> {
    Ok(Json(pay::add_absences(&state.pool, &me(&c)?, &input).await?))
}

async fn delete_absence(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    pay::delete_absence(&state.pool, &me(&c)?, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_overtime(State(state): State<AppState>, c: CallerExt, Query(q): Query<PayQuery>) -> AppResult<Json<Vec<OvertimeBooking>>> {
    let me = me(&c)?;
    Ok(Json(pay::overtime(&state.pool, &me, whose(&me, q.user_id)?).await?))
}

async fn create_overtime(
    State(state): State<AppState>,
    c: CallerExt,
    Json(input): Json<OvertimeInput>,
) -> AppResult<Json<OvertimeBooking>> {
    Ok(Json(pay::book_overtime(&state.pool, &me(&c)?, &input).await?))
}

async fn delete_overtime(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    pay::delete_overtime(&state.pool, &me(&c)?, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_statement(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, month)): Path<(i64, String)>,
) -> AppResult<Json<Statement>> {
    let me = me(&c)?;
    let (names, today) = context_parts(&state, &c, &headers).await;
    let ctx = pay::Context { names: &names, today, no_project: crate::i18n::tr_en().t("row-no-project") };
    Ok(Json(pay::statement(&state.pool, &me, &ctx, user, &month).await?))
}

/// The statement as CSV for the payroll accountant (in the caller's language).
async fn statement_csv(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, month)): Path<(i64, String)>,
) -> AppResult<axum::response::Response> {
    let me = me(&c)?;
    let tr = crate::i18n::tr(&headers);
    let (names, today) = context_parts(&state, &c, &headers).await;
    let ctx = pay::Context { names: &names, today, no_project: tr.t("row-no-project") };
    let s = pay::statement(&state.pool, &me, &ctx, user, &month).await?;
    let german = tr.lang() == "de";
    let csv = crate::statement::csv(&s, &tr, german);
    let file = format!("statement-{user}-{month}.csv");
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"{file}\"")),
        ],
        csv,
    )
        .into_response())
}

async fn get_worktime(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, month)): Path<(i64, String)>,
) -> AppResult<Json<WorkSheet>> {
    let me = me(&c)?;
    me.read_worktime(user)?;
    let names = names(&state, &headers).await;
    Ok(Json(crate::worktime::load(&state.pool, &me, &names, user, &month).await?))
}

async fn worktime_csv(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, month)): Path<(i64, String)>,
) -> AppResult<axum::response::Response> {
    let me = me(&c)?;
    me.read_worktime(user)?;
    let tr = crate::i18n::tr(&headers);
    let names = names(&state, &headers).await;
    let ws = crate::worktime::load(&state.pool, &me, &names, user, &month).await?;
    let csv = crate::statement::worktime_csv(&ws, &tr, tr.lang() == "de");
    let file = format!("working-time-{user}-{month}.csv");
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"{file}\"")),
        ],
        csv,
    )
        .into_response())
}

async fn close_month(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, month)): Path<(i64, String)>,
    body: Option<Json<CloseMonth>>,
) -> AppResult<Json<Statement>> {
    let me = me(&c)?;
    let (names, today) = context_parts(&state, &c, &headers).await;
    let ctx = pay::Context { names: &names, today, no_project: crate::i18n::tr_en().t("row-no-project") };
    let force = body.map(|b| b.force).unwrap_or(false);
    Ok(Json(pay::close(&state.pool, &me, &ctx, user, &month, force).await?))
}

async fn reopen_month(State(state): State<AppState>, c: CallerExt, Path((user, month)): Path<(i64, String)>) -> AppResult<StatusCode> {
    pay::reopen(&state.pool, &me(&c)?, user, &month).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn team(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Json<Vec<TeamMember>>> {
    let me = me(&c)?;
    let (names, today) = context_parts(&state, &c, &headers).await;
    let ctx = pay::Context { names: &names, today, no_project: crate::i18n::tr_en().t("row-no-project") };
    Ok(Json(pay::team(&state.pool, &me, &ctx).await?))
}

/// The suite's dates (ADR 94): public holidays and who is away.
async fn dates(
    State(state): State<AppState>,
    c: CallerExt,
    Query(params): Query<tiny_core::dates::DatesParams>,
) -> AppResult<Json<tiny_core::dates::DatesResponse>> {
    Ok(Json(crate::dates::dates(&state, &me(&c)?, &params).await?))
}

/// For tiny-calendar's booking pages (ADR 96): the days someone doesn't
/// work, and nothing about why. Only for the suite's apps.
async fn days_off(
    State(state): State<AppState>,
    c: CallerExt,
    Path(user): Path<i64>,
    Query(params): Query<tiny_core::dates::DatesParams>,
) -> AppResult<Json<tiny_core::dates::DaysOff>> {
    if !matches!(caller(&c), Some(tiny_auth_client::Caller::Stack | tiny_auth_client::Caller::AuthDisabled)) {
        return Err(tiny_core::error::AppError::Forbidden("only for the suite's apps".into()));
    }
    Ok(Json(crate::dates::days_off(&state, user, &params).await?))
}

#[derive(serde::Deserialize)]
pub struct HolidayQuery {
    year: i16,
    #[serde(default)]
    state: String,
}

#[derive(serde::Serialize)]
pub struct Holiday {
    date: String,
    id: &'static str,
    name: String,
}

/// Public holidays of a year in a state (names in English).
async fn list_holidays(c: CallerExt, Query(q): Query<HolidayQuery>) -> AppResult<Json<Vec<Holiday>>> {
    me(&c)?;
    if !(1900..=2200).contains(&q.year) {
        return Err(tiny_core::error::AppError::bad_request("year out of range"));
    }
    let tr = crate::i18n::tr_en();
    Ok(Json(
        holidays::of_year(q.year, &q.state)
            .into_iter()
            .map(|(d, id)| Holiday { date: d.to_string(), id, name: tr.t(&format!("holiday-{id}")) })
            .collect(),
    ))
}

// ---- Shift roster (ADR 99) ----

#[derive(serde::Deserialize)]
struct RosterQuery {
    /// What is being planned, for planners; else what is published.
    #[serde(default)]
    draft: bool,
}

async fn load_roster(state: &AppState, me: &Me, week: &str, draft: bool) -> AppResult<Roster> {
    let found = match draft {
        true => roster::draft(&state.pool, me, week).await?,
        false => roster::published(&state.pool, me, week).await?,
    };
    roster::view(state, week, found).await
}

async fn roster_week(
    State(state): State<AppState>,
    c: CallerExt,
    Path(week): Path<String>,
    Query(q): Query<RosterQuery>,
) -> AppResult<Json<Roster>> {
    Ok(Json(load_roster(&state, &me(&c)?, &week, q.draft).await?))
}

/// The same shifts as the week shows the caller.
async fn roster_csv(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(week): Path<String>,
    Query(q): Query<RosterQuery>,
) -> AppResult<axum::response::Response> {
    let found = load_roster(&state, &me(&c)?, &week, q.draft).await?;
    let tr = crate::i18n::tr(&headers);
    let csv = crate::statement::roster_csv(&found, &tr, tr.lang() == "de");
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"roster-{}.csv\"", found.week)),
        ],
        csv,
    )
        .into_response())
}

async fn fill_roster(
    State(state): State<AppState>,
    c: CallerExt,
    Path(week): Path<String>,
    Json(f): Json<FillRoster>,
) -> AppResult<Json<FilledRoster>> {
    Ok(Json(roster::usual::fill(&state, &me(&c)?, &week, f.from.as_deref()).await?))
}

/// What the caller sees after any change to it.
async fn load_swaps(state: &AppState, me: &Me) -> AppResult<Json<Swaps>> {
    Ok(Json(roster::swaps::view(state, me).await?))
}

async fn swaps(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Swaps>> {
    load_swaps(&state, &me(&c)?).await
}

async fn offer_shift(State(state): State<AppState>, c: CallerExt, Json(input): Json<ShiftOfferInput>) -> AppResult<Json<Swaps>> {
    let me = me(&c)?;
    roster::swaps::offer(&state.pool, &me, input.shift_id).await?;
    load_swaps(&state, &me).await
}

async fn withdraw_offer(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Swaps>> {
    let me = me(&c)?;
    roster::swaps::withdraw(&state.pool, &me, id).await?;
    load_swaps(&state, &me).await
}

async fn ask_for_shift(State(state): State<AppState>, c: CallerExt, Json(input): Json<ShiftRequestInput>) -> AppResult<Json<Swaps>> {
    let me = me(&c)?;
    roster::swaps::ask(&state.pool, &me, &input).await?;
    load_swaps(&state, &me).await
}

async fn end_request(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Swaps>> {
    let me = me(&c)?;
    roster::swaps::end(&state.pool, &me, id).await?;
    load_swaps(&state, &me).await
}

async fn agree_to_swap(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Swaps>> {
    let me = me(&c)?;
    roster::swaps::agree(&state.pool, &me, id).await?;
    load_swaps(&state, &me).await
}

async fn approve_request(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Swaps>> {
    let me = me(&c)?;
    roster::swaps::approve(&state.pool, &me, id).await?;
    load_swaps(&state, &me).await
}

async fn list_usual(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<UsualShift>>> {
    Ok(Json(roster::usual::list(&state.pool, &me(&c)?).await?))
}

async fn create_usual(
    State(state): State<AppState>,
    c: CallerExt,
    Json(input): Json<UsualShiftInput>,
) -> AppResult<(StatusCode, Json<UsualShift>)> {
    let mut added = roster::usual::add(&state, &me(&c)?, &input, &[input.weekday]).await?;
    Ok((StatusCode::CREATED, Json(added.remove(0))))
}

async fn update_usual(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<UsualShiftInput>,
) -> AppResult<Json<UsualShift>> {
    Ok(Json(roster::usual::update(&state, &me(&c)?, id, &input).await?))
}

async fn delete_usual(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    roster::usual::delete(&state.pool, &me(&c)?, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn publish_roster(
    State(state): State<AppState>,
    c: CallerExt,
    Path(week): Path<String>,
    Json(p): Json<PublishRoster>,
) -> AppResult<Json<Roster>> {
    let me = me(&c)?;
    roster::publish(&state.pool, &me, &week, p.revision).await?;
    let published = roster::published(&state.pool, &me, &week).await?;
    Ok(Json(roster::view(&state, &week, published).await?))
}

async fn create_shift(State(state): State<AppState>, c: CallerExt, Json(input): Json<ShiftInput>) -> AppResult<(StatusCode, Json<Shift>)> {
    let mut added = roster::add_shifts(&state, &me(&c)?, &input, std::slice::from_ref(&input.date)).await?;
    Ok((StatusCode::CREATED, Json(added.remove(0))))
}

async fn get_shift(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Shift>> {
    Ok(Json(roster::shift(&state.pool, &me(&c)?, id).await?))
}

async fn update_shift(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<ShiftInput>,
) -> AppResult<Json<Shift>> {
    Ok(Json(roster::update_shift(&state, &me(&c)?, id, &input).await?))
}

async fn delete_shift(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    roster::delete_shift(&state.pool, &me(&c)?, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_positions(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<Position>>> {
    me(&c)?.require_planner()?;
    Ok(Json(roster::positions(&state.pool).await?))
}

async fn create_position(
    State(state): State<AppState>,
    c: CallerExt,
    Json(input): Json<PositionInput>,
) -> AppResult<(StatusCode, Json<Position>)> {
    Ok((StatusCode::CREATED, Json(roster::add_position(&state.pool, &me(&c)?, &input).await?)))
}

async fn rename_position(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<PositionInput>,
) -> AppResult<Json<Position>> {
    Ok(Json(roster::rename_position(&state.pool, &me(&c)?, id, &input).await?))
}

async fn delete_position(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    roster::delete_position(&state.pool, &me(&c)?, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
