//! The page where people take open shifts and swap with each other, and
//! where planners consent (ADR 101).

use super::*;
use crate::roster::{self, swaps};

/// A shift as one line.
pub struct SwapShift {
    pub id: i64,
    /// Whose it is; empty for an open one.
    pub person: String,
    pub day: String,
    pub text: String,
}

impl SwapShift {
    /// As the label of an option.
    pub fn label(&self) -> String {
        format!("{} {}", self.day, self.text)
    }
}

pub struct OwnItem {
    pub shift: SwapShift,
    pub offered: bool,
}

pub struct RequestItem {
    pub id: i64,
    /// Who wants what from whom.
    pub text: String,
    pub shift: SwapShift,
    pub in_return: Option<SwapShift>,
    /// What consenting would add to the roster's warnings.
    pub warnings: Vec<String>,
}

#[derive(Template)]
#[template(path = "roster_swaps.html")]
pub struct SwapsTemplate {
    pub tr: Tr,
    pub nav: Nav,
    /// For a planner to consent to.
    pub to_consent: Vec<RequestItem>,
    /// For the caller to agree to: a shift for one of theirs.
    pub to_agree: Vec<RequestItem>,
    /// The caller's own requests.
    pub asked: Vec<RequestItem>,
    pub available: Vec<SwapShift>,
    pub own: Vec<OwnItem>,
    pub error: String,
}

async fn render(state: &AppState, c: &CallerExt, headers: &HeaderMap, error: String) -> AppResult<SwapsTemplate> {
    let me = Me::of(caller(c))?;
    let found = swaps::view(state, &me).await?;
    let positions = roster::position_names(&state.pool).await?;
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let day = |date: &str| match clock::parse_date(date) {
        Some(d) => format!("{}, {}", roster::weekday(&tr, d), fmt.date(date)),
        None => String::new(),
    };
    let shift = |s: &ShiftView| {
        let details = roster::details(&tr, &s.shift, &positions);
        SwapShift {
            id: s.shift.id,
            person: s.user_name.clone().unwrap_or_default(),
            day: day(&s.shift.date),
            text: [roster::times(&tr, &s.shift), details].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · "),
        }
    };
    let mine = |r: &ShiftRequest| me.user_id == Some(r.user_id);
    let item = |r: &ShiftRequest, asked: bool| {
        let owner = r.shift.user_name.clone();
        let kind = match (asked, r.agreed, owner.is_some()) {
            (true, false, _) => "swap-waits-person",
            (true, true, _) => "swap-waits-planner",
            (false, false, _) => "swap-wants-yours",
            (false, true, true) => "swap-wants-from",
            (false, true, false) => "swap-wants-open",
        };
        let args = [("person".to_string(), r.user_name.clone()), ("owner".to_string(), owner.unwrap_or_default())];
        let warning = |w: &RosterWarning| {
            let name = [&r.shift, r.in_return.as_ref().unwrap_or(&r.shift)].into_iter().find(|s| s.shift.user_id == w.user_id);
            let name = name.and_then(|s| s.user_name.clone()).filter(|_| w.user_id != Some(r.user_id)).unwrap_or(r.user_name.clone());
            format!("{name}, {}: {}", day(&w.date), super::roster::warning_text(&tr, &w.code))
        };
        RequestItem {
            id: r.id,
            text: tr.t_code(kind, &args),
            shift: shift(&r.shift),
            in_return: r.in_return.as_ref().map(shift),
            warnings: r.warnings.iter().flatten().map(warning).collect(),
        }
    };
    let which = |wanted: &dyn Fn(&ShiftRequest) -> bool, asked: bool| {
        found.requests.iter().filter(|r| wanted(r)).map(|r| item(r, asked)).collect::<Vec<_>>()
    };
    let asked = which(&mine, true);
    let taken = |s: &&ShiftView| !asked.iter().any(|a| a.shift.id == s.shift.id);
    Ok(SwapsTemplate {
        to_consent: which(&|r| r.decides && r.agreed, false),
        to_agree: which(&|r| r.decides && !r.agreed, false),
        available: found.available.iter().filter(taken).map(shift).collect(),
        own: found.own.iter().map(|o| OwnItem { shift: shift(&o.shift), offered: o.offered }).collect(),
        asked,
        nav: Nav::of(&me, "roster"),
        error,
        tr,
    })
}

pub async fn page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    Ok(HtmlTemplate(render(&state, &c, &headers, String::new()).await?).into_response())
}

/// Back to the page, with what went wrong if anything did.
async fn done(state: &AppState, c: &CallerExt, headers: &HeaderMap, result: AppResult<()>) -> AppResult<Response> {
    match result {
        Ok(()) => Ok(Redirect::to("/roster/swaps").into_response()),
        Err(e @ AppError::BadRequestCode { .. }) => {
            let page = render(state, c, headers, e.localized(&tr(headers))).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
        }
        Err(e) => Err(e),
    }
}

pub async fn offer(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(f): Form<ShiftOfferInput>) -> AppResult<Response> {
    let result = swaps::offer(&state.pool, &Me::of(caller(&c))?, f.shift_id).await;
    done(&state, &c, &headers, result).await
}

pub async fn withdraw(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let result = swaps::withdraw(&state.pool, &Me::of(caller(&c))?, id).await;
    done(&state, &c, &headers, result).await
}

#[derive(Deserialize)]
pub struct AskForm {
    shift_id: i64,
    /// Empty: nothing in return.
    #[serde(default)]
    return_shift_id: String,
}

pub async fn ask(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(f): Form<AskForm>) -> AppResult<Response> {
    // Not a number: a shift that doesn't exist, which is refused.
    let return_shift_id = Some(f.return_shift_id.trim()).filter(|r| !r.is_empty()).map(|r| r.parse().unwrap_or(0));
    let input = ShiftRequestInput { shift_id: f.shift_id, return_shift_id };
    let result = swaps::ask(&state.pool, &Me::of(caller(&c))?, &input).await.map(|_| ());
    done(&state, &c, &headers, result).await
}

pub async fn agree(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let result = swaps::agree(&state.pool, &Me::of(caller(&c))?, id).await;
    done(&state, &c, &headers, result).await
}

pub async fn approve(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let result = swaps::approve(&state.pool, &Me::of(caller(&c))?, id).await;
    done(&state, &c, &headers, result).await
}

pub async fn end(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let result = swaps::end(&state.pool, &Me::of(caller(&c))?, id).await;
    done(&state, &c, &headers, result).await
}
