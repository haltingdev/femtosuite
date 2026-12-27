//! tiny-time's part of the suite's dates (ADR 94): public holidays in the
//! asking person's state, who is away, and the person's own shifts.
//!
//! Every member learns **that** a colleague is away, on which day and
//! whether for half of it, and never why: a sick day is health data. So
//! kind and note aren't even read here. Everything else about absences
//! stays with `time.pay.read` (ADR 38).

use std::collections::HashMap;

use tiny_core::dates::{DatesParams, DatesResponse, DaysOff, SuiteDate, ABSENCE, HOLIDAY, SHIFT};
use tiny_core::error::{AppError, AppResult};

use crate::access::Me;
use crate::{clock, db, holidays, pay, roster, AppState};

/// The days someone is away for all or half of, and public holidays, in one
/// list that doesn't tell them apart.
pub async fn days_off(state: &AppState, user: i64, params: &DatesParams) -> AppResult<DaysOff> {
    let (from, to) = params.window()?;
    let models = db::pay_models(&state.pool, user).await?;
    let away = db::away(&state.pool, &from.to_string(), &to.to_string()).await?;
    let mut days: std::collections::BTreeSet<String> = away.into_iter().filter(|a| a.0 == user).map(|a| a.1).collect();
    for day in from.series(jiff::Span::new().days(1)).take_while(|d| *d <= to) {
        let date = day.to_string();
        let own_state = pay::model_on(&models, &date).map(|m| m.state.as_str()).unwrap_or("");
        if holidays::on(day, own_state).is_some() {
            days.insert(date);
        }
    }
    Ok(DaysOff { days: days.into_iter().collect() })
}

pub async fn dates(state: &AppState, me: &Me, params: &DatesParams) -> AppResult<DatesResponse> {
    let (from, to) = params.window()?;
    let tr = crate::i18n::tr_for(params.locale());
    let mut dates = Vec::new();

    // Without a pay model only the nationwide holidays are certain.
    let models = match me.user_id {
        Some(id) => db::pay_models(&state.pool, id).await?,
        None => Vec::new(),
    };
    for day in from.series(jiff::Span::new().days(1)).take_while(|d| *d <= to) {
        let date = day.to_string();
        let own_state = pay::model_on(&models, &date).map(|m| m.state.as_str()).unwrap_or("");
        if let Some(id) = holidays::on(day, own_state) {
            let title = tr.t(&format!("holiday-{id}"));
            dates.push(SuiteDate { kind: HOLIDAY.into(), date, title, half_day: false, path: None });
        }
    }

    // Their own shifts, once the week is published (ADR 99).
    if me.user_id.is_some() && tiny_core::features::on("time.roster") {
        let positions = roster::position_names(&state.pool).await?;
        dates.extend(roster::own_shifts(&state.pool, me, (from, to)).await?.into_iter().map(|s| {
            let position = s.position_id.and_then(|p| positions.get(&p));
            let title = [Some(roster::times(&tr, &s)), position.cloned()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let week = clock::parse_date(&s.date).map(clock::week_of).unwrap_or_default();
            // Who plans is led to the published week, not to the draft.
            let view = if me.plans { "&view=published" } else { "" };
            SuiteDate { kind: SHIFT.into(), title, half_day: false, path: Some(format!("/roster?week={week}{view}")), date: s.date }
        }));
    }

    // Absences are for people, not for other apps.
    if me.user_id.is_some() {
        let away = db::away(&state.pool, &from.to_string(), &to.to_string()).await?;
        let known: Option<HashMap<i64, String>> = if away.is_empty() {
            None
        } else {
            let people = state.auth.list_users().await.map_err(|e| AppError::Internal(anyhow::anyhow!("the names of people: {e}")))?;
            people.map(|all| all.into_iter().map(|u| (u.id, if u.name.trim().is_empty() { u.email } else { u.name })).collect())
        };
        dates.extend(away.into_iter().filter_map(|(user, date, half_day)| {
            let title = match &known {
                // Someone whose account is gone is not away.
                Some(names) => names.get(&user)?.clone(),
                None => format!("#{user}"),
            };
            Some(SuiteDate { kind: ABSENCE.into(), date, title, half_day, path: None })
        }));
    }
    dates.sort_by(|a, b| a.date.cmp(&b.date));
    Ok(DatesResponse { app: "time".into(), dates })
}
