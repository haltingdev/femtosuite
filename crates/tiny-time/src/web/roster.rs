//! The shift roster's pages (ADR 99): the week for planners and for
//! everyone, the form for a shift, and the list of positions.

use jiff::civil::Date;

use super::*;
use crate::roster::checks::Context;
use crate::roster::{self, usual, Draft, People, Week};

#[derive(Clone)]
pub struct ShiftItem {
    /// Its form.
    pub href: String,
    /// Who has it, in the list by day.
    pub person: String,
    pub times: String,
    pub details: String,
    pub open: bool,
    pub own: bool,
    /// Not published like this yet.
    pub new: bool,
    /// Published, but no longer planned like this.
    pub gone: bool,
}

pub struct RosterCell {
    /// The form for a new shift, and what the link to it says.
    pub add_href: String,
    pub add_label: String,
    /// A holiday in this person's state only, and that they are away.
    pub notes: Vec<String>,
    /// What to look at before publishing.
    pub warnings: Vec<String>,
    pub shifts: Vec<ShiftItem>,
}

pub struct RosterRow {
    /// `false`: the open shifts.
    pub person: bool,
    pub name: String,
    pub own: bool,
    pub cells: Vec<RosterCell>,
    pub total: String,
    /// Empty without contracted hours.
    pub contracted: String,
    /// Planned minus contracted; empty if they are the same.
    pub difference: String,
}

pub struct RosterDay {
    pub weekday: String,
    /// Empty in the usual week.
    pub label: String,
    pub is_today: bool,
    /// Nationwide.
    pub holiday: String,
    pub add_href: String,
    pub add_label: String,
    pub notes: Vec<String>,
    pub warnings: Vec<String>,
    pub shifts: Vec<ShiftItem>,
}

/// The shifts of a week, by person and by day.
pub struct Grid {
    pub days: Vec<RosterDay>,
    /// Empty where someone reads only their own shifts.
    pub rows: Vec<RosterRow>,
    pub editing: bool,
    pub everyone: bool,
    /// Planners see everyone's hours.
    pub hours: bool,
    /// No shift to show, not even a dropped one.
    pub empty: bool,
}

/// What filling a week did.
pub struct FilledView {
    pub text: String,
    pub left_out: Vec<String>,
}

#[derive(Template)]
#[template(path = "roster.html")]
pub struct RosterTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub week: String,
    pub range: String,
    pub prev: String,
    pub next: String,
    pub this_week: String,
    /// Kept on the links to other weeks: `&view=published`.
    pub view: &'static str,
    /// The draft can be edited here.
    pub editing: bool,
    /// Who plans can switch between the draft and what is published.
    pub plans: bool,
    /// When it was published, else empty.
    pub published: String,
    pub grid: Grid,
    /// The reader's own hours.
    pub total: String,
    /// The draft's revision, if there is something to publish.
    pub publish: Option<i64>,
    pub to_tell: usize,
    pub warnings: usize,
    pub filled: Option<FilledView>,
    pub names_missing: bool,
    /// Shifts can be taken and swapped here (ADR 101), and how many
    /// requests wait for the reader.
    pub swaps: bool,
    pub waiting: usize,
    pub error: String,
}

#[derive(Deserialize, Default)]
pub struct RosterQuery {
    #[serde(default)]
    week: Option<String>,
    #[serde(default)]
    view: Option<String>,
    /// What the week has just been filled from: `usual` or a week.
    #[serde(default)]
    filled: Option<String>,
    #[serde(default)]
    added: usize,
}

pub async fn page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<RosterQuery>) -> AppResult<Response> {
    Ok(HtmlTemplate(render(&state, &c, &headers, q, String::new()).await?).into_response())
}

pub(super) fn warning_text(tr: &Tr, code: &str) -> String {
    match code.strip_prefix("roster-") {
        Some(code) => tr.t(&format!("roster-warn-{code}")),
        None => tr.t(code),
    }
}

/// Everything the cells are made from.
struct Sheet<'a> {
    tr: &'a Tr,
    fmt: Fmt,
    me: &'a Me,
    people: People,
    positions: HashMap<i64, String>,
    /// `None`: the usual week, which has no dates.
    context: Option<Context>,
    warnings: Vec<RosterWarning>,
    today: Date,
}

impl Sheet<'_> {
    fn item(&self, s: &Shift, draft: Option<&Draft>, published: bool) -> ShiftItem {
        ShiftItem {
            href: format!("{}/{}/edit", self.forms(), s.id),
            person: s.user_id.map(|u| self.people.name(u)).unwrap_or_else(|| self.tr.t("roster-open")),
            times: roster::times(self.tr, s),
            details: roster::details(self.tr, s, &self.positions),
            open: s.user_id.is_none(),
            own: s.user_id.is_some() && s.user_id == self.me.user_id,
            // Before the first time everything would be new.
            new: published && draft.is_some_and(|d| d.difference.new.contains(&s.id)),
            gone: false,
        }
    }

    fn forms(&self) -> &'static str {
        if self.context.is_some() {
            "/roster/shifts"
        } else {
            "/roster/usual"
        }
    }

    fn day_label(&self, day: Date) -> String {
        match self.context {
            Some(_) => format!("{}, {}", roster::weekday(self.tr, day), self.fmt.date(&day.to_string())),
            None => roster::weekday(self.tr, day),
        }
    }

    fn holiday(&self, user: Option<i64>, day: Date) -> Option<String> {
        self.context.as_ref()?.holiday(user, day).map(|id| self.tr.t(&format!("holiday-{id}")))
    }

    /// A holiday that only the person's state has, and that they are away.
    /// Never why (ADR 94), and not twice if there is a warning about it.
    fn notes(&self, user: i64, day: Date) -> Vec<String> {
        let date = day.to_string();
        let own = self.holiday(Some(user), day).filter(|_| self.holiday(None, day).is_none());
        let warned = self.warnings.iter().any(|w| w.user_id == Some(user) && w.date == date && w.code.starts_with("roster-away"));
        let away = self.context.as_ref().and_then(|c| c.away(user, &date)).filter(|_| !warned);
        let away = away.map(|half| self.tr.t(if half { "roster-away-half" } else { "roster-away" }));
        own.into_iter().chain(away).collect()
    }

    fn warnings(&self, user: Option<i64>, day: Date) -> Vec<String> {
        let date = day.to_string();
        let text = |w: &RosterWarning| warning_text(self.tr, &w.code);
        self.warnings.iter().filter(|w| w.user_id == user && w.date == date).map(text).collect()
    }

    fn row(&self, user: Option<i64>, days: &[Date], items: &[(Shift, ShiftItem)]) -> RosterRow {
        let name = user.map(|u| self.people.name(u)).unwrap_or_else(|| self.tr.t("roster-open"));
        let mine = items.iter().filter(|(s, _)| s.user_id == user);
        let total = mine.clone().filter(|(_, i)| !i.gone).map(|(s, _)| s.minutes()).sum::<i64>();
        let cell = |day: &Date| {
            let date = day.to_string();
            RosterCell {
                add_href: format!("{}/new?date={date}{}", self.forms(), user.map(|u| format!("&user={u}")).unwrap_or_default()),
                add_label: self.tr.t_code("roster-add-for", &[("person".into(), name.clone()), ("day".into(), self.day_label(*day))]),
                notes: user.map(|u| self.notes(u, *day)).unwrap_or_default(),
                warnings: self.warnings(user, *day),
                shifts: mine.clone().filter(|(s, _)| s.date == date).map(|(_, i)| i.clone()).collect(),
            }
        };
        // Pay is only for planning: others see no contracted hours.
        let contracted =
            user.filter(|_| self.me.plans).zip(days.first()).and_then(|(u, monday)| self.context.as_ref()?.contracted(u, *monday));
        RosterRow {
            cells: days.iter().map(cell).collect(),
            person: user.is_some(),
            own: user.is_some() && user == self.me.user_id,
            total: if total > 0 || contracted.is_some_and(|c| c > 0) { format_minutes(total) } else { String::new() },
            contracted: contracted.map(format_minutes).unwrap_or_default(),
            difference: contracted.map(|c| total - c).filter(|d| *d != 0).map(format_balance).unwrap_or_default(),
            name,
        }
    }

    fn day(&self, day: Date, items: &[(Shift, ShiftItem)], users: &[i64], everyone: bool) -> RosterDay {
        let date = day.to_string();
        let mut shifts: Vec<ShiftItem> = items.iter().filter(|(s, _)| s.date == date).map(|(_, i)| i.clone()).collect();
        shifts.sort_by_key(|i| (!i.own, !i.open));
        let named = |user: Option<i64>, texts: Vec<String>| {
            let name = user.map(|u| self.people.name(u)).unwrap_or_else(|| self.tr.t("roster-open"));
            texts.into_iter().map(move |text| if everyone { format!("{name}: {text}") } else { text })
        };
        RosterDay {
            weekday: roster::weekday(self.tr, day),
            label: if self.context.is_some() { self.fmt.date(&date) } else { String::new() },
            is_today: day == self.today,
            holiday: self.holiday(None, day).unwrap_or_default(),
            add_href: format!("{}/new?date={date}", self.forms()),
            add_label: self.tr.t_var("roster-add-on", "day", self.day_label(day)),
            notes: users.iter().flat_map(|u| named(Some(*u), self.notes(*u, day))).collect(),
            warnings: std::iter::once(None).chain(users.iter().map(|u| Some(*u))).flat_map(|u| named(u, self.warnings(u, day))).collect(),
            shifts,
        }
    }

    fn grid(&self, days: &[Date], items: &[(Shift, ShiftItem)], editing: bool, everyone: bool) -> Grid {
        // Planners see everyone they could plan, others who has a shift.
        let own = self.me.user_id;
        let mut users: Vec<i64> = items.iter().filter_map(|(s, _)| s.user_id).collect();
        if editing {
            users.extend(self.people.names.keys());
        } else {
            users.extend(own);
        }
        users.sort_by_cached_key(|u| (Some(*u) != own, self.people.name(*u).to_lowercase(), *u));
        users.dedup();
        let has_open = items.iter().any(|(s, _)| s.user_id.is_none());
        let rows = match everyone {
            true => {
                let open = (editing || has_open).then(|| self.row(None, days, items));
                open.into_iter().chain(users.iter().map(|u| self.row(Some(*u), days, items))).collect()
            }
            false => Vec::new(),
        };
        Grid {
            days: days.iter().map(|d| self.day(*d, items, &users, everyone)).collect(),
            rows,
            editing,
            everyone,
            hours: self.me.plans,
            empty: items.is_empty(),
        }
    }

    /// What filling the week did, and what it still leaves to the planner.
    async fn filled(&self, state: &AppState, week: &str, from: &str, added: usize) -> AppResult<Option<FilledView>> {
        let Some(context) = &self.context else { return Ok(None) };
        let source = Some(from).filter(|f| *f != "usual");
        if source.is_some_and(|w| roster::bounds(w).is_err()) {
            return Ok(None);
        }
        let left_out = usual::left_out(&state.pool, self.me, &self.people, context, week, source).await?;
        let line = |l: LeftOut| {
            let person = l.user_name.unwrap_or_else(|| self.tr.t("roster-open"));
            let day = clock::parse_date(&l.date).map(|d| self.day_label(d)).unwrap_or_default();
            let why = self.tr.t(&format!("roster-left-{}", l.reason));
            format!("{person}, {day}, {}–{} ({why})", l.start_time, l.end_time)
        };
        Ok(Some(FilledView { text: self.tr.t_var("roster-filled", "count", added), left_out: left_out.into_iter().map(line).collect() }))
    }
}

async fn render(state: &AppState, c: &CallerExt, headers: &HeaderMap, q: RosterQuery, error: String) -> AppResult<RosterTemplate> {
    let me = Me::of(caller(c))?;
    let own = me.own()?;
    let tr = tr(headers);
    let today = clock::today(&clock::zone(caller(c)));
    let this_week = clock::week_of(today);
    let week = q.week.filter(|w| roster::bounds(w).is_ok()).unwrap_or_else(|| this_week.clone());
    let editing = me.plans && q.view.as_deref() != Some("published");
    let found: Week = match editing {
        true => roster::draft(&state.pool, &me, &week).await?,
        false => roster::published(&state.pool, &me, &week).await?,
    };
    let days = clock::days(found.from);
    let (context, warnings) = match editing {
        true => {
            let checked = roster::Checked::load(&state.pool, &found).await?;
            (checked.context, checked.warnings)
        }
        // The state people work in decides on their holidays. Nobody but a
        // planner is shown another person's.
        false => {
            let (pay_of, away_of) = ((!me.plans).then_some(own), (!found.everyone).then_some(own));
            (Context::load(&state.pool, (found.from, found.to), pay_of, away_of).await?, Vec::new())
        }
    };
    let sheet = Sheet {
        tr: &tr,
        fmt: Fmt::from_headers(headers),
        me: &me,
        people: People::load(state).await,
        positions: roster::position_names(&state.pool).await?,
        context: Some(context),
        warnings,
        today,
    };

    let published = found.published_at.is_some();
    let draft = found.draft.as_ref();
    let mut items: Vec<(Shift, ShiftItem)> = found.shifts.iter().map(|s| (s.clone(), sheet.item(s, draft, published))).collect();
    if let Some(d) = draft {
        items.extend(d.difference.gone.iter().map(|s| (s.clone(), ShiftItem { gone: true, ..sheet.item(s, None, published) })));
        items.sort_by(|(a, _), (b, _)| (&a.date, &a.start_time, &a.end_time).cmp(&(&b.date, &b.start_time, &b.end_time)));
    }
    let own_total: i64 = found.shifts.iter().filter(|s| s.user_id == Some(own)).map(Shift::minutes).sum();
    // An empty week can only be published to take back what was there.
    let publishable = draft.filter(|d| !d.difference.is_empty() || (!published && !found.shifts.is_empty()));
    let filled = match q.filled.filter(|_| editing) {
        Some(from) => sheet.filled(state, &week, &from, q.added).await?,
        None => None,
    };
    let waiting = roster::swaps::waiting(&state.pool, &me).await?;
    Ok(RosterTemplate {
        nav: Nav::of(&me, "roster"),
        range: format!("{} – {}", sheet.fmt.date(&found.from.to_string()), sheet.fmt.date(&found.to.to_string())),
        prev: clock::shift_week(&week, -1).unwrap_or_default(),
        next: clock::shift_week(&week, 1).unwrap_or_default(),
        view: if me.plans && !editing { "&view=published" } else { "" },
        editing,
        plans: me.plans,
        published: found.published_at.as_deref().map(|t| sheet.fmt.datetime(t)).unwrap_or_default(),
        grid: sheet.grid(&days, &items, editing, found.everyone),
        total: if own_total > 0 { format_minutes(own_total) } else { String::new() },
        publish: publishable.map(|d| d.revision),
        to_tell: draft.map_or(0, |d| d.to_tell),
        warnings: sheet.warnings.len(),
        filled,
        swaps: waiting.is_some(),
        waiting: waiting.unwrap_or(0),
        names_missing: sheet.people.down,
        this_week,
        week,
        error,
        tr,
    })
}

#[derive(Deserialize)]
pub struct PublishForm {
    week: String,
    revision: i64,
}

pub async fn publish(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(f): Form<PublishForm>) -> AppResult<Response> {
    match roster::publish(&state.pool, &Me::of(caller(&c))?, &f.week, f.revision).await {
        Ok(()) => Ok(Redirect::to(&format!("/roster?week={}", f.week)).into_response()),
        Err(e @ (AppError::ConflictCode { .. } | AppError::BadRequestCode { .. })) => {
            let status = if matches!(e, AppError::ConflictCode { .. }) { StatusCode::CONFLICT } else { StatusCode::UNPROCESSABLE_ENTITY };
            let q = RosterQuery { week: Some(f.week), ..Default::default() };
            Ok((status, HtmlTemplate(render(&state, &c, &headers, q, e.localized(&tr(&headers))).await?)).into_response())
        }
        Err(e) => Err(e),
    }
}

// ---- A shift ----

#[derive(Template)]
#[template(path = "roster_shift.html")]
pub struct ShiftTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub heading: String,
    pub action: String,
    pub delete_action: String,
    /// Where "Cancel" leads.
    pub back: String,
    /// The usual week has weekdays instead of a date.
    pub weekdays: Vec<SelectOption>,
    pub people: Vec<SelectOption>,
    pub positions: Vec<SelectOption>,
    /// Weekdays the new shift can be repeated on; empty when editing.
    pub repeat: Vec<SelectOption>,
    pub form: ShiftForm,
    pub error: String,
}

/// What a shift is planned in. In the usual week the dates of the form
/// stand for weekdays (`usual::MONDAY`).
#[derive(Clone, Copy, PartialEq)]
enum Plan {
    Week,
    Usual,
}

/// The form as typed.
#[derive(Default, Clone)]
pub struct ShiftForm {
    pub user: String,
    pub date: String,
    pub start_time: String,
    pub end_time: String,
    pub break_minutes: String,
    pub position: String,
    pub note: String,
    /// Weekdays (1 to 7) of the same week.
    pub repeat: Vec<String>,
}

impl ShiftForm {
    /// From pairs, since `repeat` comes several times.
    fn from_pairs(pairs: Vec<(String, String)>) -> ShiftForm {
        let mut f = ShiftForm::default();
        for (k, v) in pairs {
            match k.as_str() {
                "user" => f.user = v,
                "date" => f.date = v.trim().to_string(),
                "start_time" => f.start_time = v,
                "end_time" => f.end_time = v,
                "break_minutes" => f.break_minutes = v,
                "position" => f.position = v,
                "note" => f.note = v,
                "repeat" => f.repeat.push(v),
                _ => {}
            }
        }
        f
    }

    fn of(s: Shift) -> ShiftForm {
        ShiftForm {
            user: s.user_id.map(|u| u.to_string()).unwrap_or_default(),
            date: s.date,
            start_time: s.start_time,
            end_time: s.end_time,
            break_minutes: s.break_minutes.to_string(),
            position: s.position_id.map(|p| p.to_string()).unwrap_or_default(),
            note: s.note,
            repeat: Vec::new(),
        }
    }

    fn input(&self) -> AppResult<ShiftInput> {
        let id = |s: &str, code| match s.trim() {
            "" => Ok(None),
            s => s.parse().map(Some).map_err(|_| crate::i18n::validation_err(ValidationError::new(code))),
        };
        let pause = match self.break_minutes.trim() {
            "" => 0,
            m => m.parse().map_err(|_| crate::i18n::validation_err(ValidationError::new("shift-break-too-long")))?,
        };
        Ok(ShiftInput {
            user_id: id(&self.user, "shift-person-unknown")?,
            date: self.date.clone(),
            start_time: self.start_time.clone(),
            end_time: self.end_time.clone(),
            break_minutes: pause,
            position_id: id(&self.position, "shift-position-unknown")?,
            note: self.note.clone(),
        })
    }

    /// The day itself and those it repeats on.
    fn dates(&self) -> Vec<String> {
        let mut dates = std::collections::BTreeSet::from([self.date.clone()]);
        if let Some((monday, _)) = clock::parse_date(&self.date).and_then(|d| clock::week_bounds(&clock::week_of(d))) {
            let days = clock::days(monday);
            let picked = self.repeat.iter().filter_map(|n| days.get(n.parse::<usize>().ok()?.checked_sub(1)?));
            dates.extend(picked.map(|d| d.to_string()));
        }
        dates.into_iter().collect()
    }

    /// The page with its week.
    fn back(&self, plan: Plan) -> String {
        match plan {
            Plan::Usual => "/roster/usual".into(),
            Plan::Week => format!("/roster?week={}", clock::parse_date(&self.date).map(clock::week_of).unwrap_or_default()),
        }
    }
}

/// `before`: the shift that is edited.
async fn shift_page(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    plan: Plan,
    before: Option<&Shift>,
    form: ShiftForm,
    error: String,
) -> AppResult<ShiftTemplate> {
    let me = Me::of(caller(c))?;
    me.require_planner()?;
    let tr = tr(headers);
    let people = People::load(state).await;
    let mut names: Vec<(i64, String)> = people.names.iter().map(|(id, name)| (*id, name.clone())).collect();
    // Someone who can't be chosen any more may keep the shift.
    names.extend(before.and_then(|b| b.user_id).filter(|u| !people.names.contains_key(u)).map(|u| (u, people.name(u))));
    names.sort_by_key(|(_, name)| name.to_lowercase());
    let option_of = |value: String, label: String, chosen: &str| SelectOption { selected: value == chosen, value, label };
    let option = |(id, label): (i64, String), chosen: &str| option_of(id.to_string(), label, chosen);
    let positions = roster::positions(&state.pool).await?.into_iter();
    let positions = positions.filter(|p| !p.archived || before.and_then(|b| b.position_id) == Some(p.id));
    let forms = if plan == Plan::Usual { "/roster/usual" } else { "/roster/shifts" };
    let (new, edit) = if plan == Plan::Usual { ("usual-new", "usual-edit") } else { ("shift-new", "shift-edit") };
    let weekdays = match plan {
        Plan::Usual => {
            clock::days(usual::MONDAY).into_iter().map(|d| option_of(d.to_string(), roster::weekday(&tr, d), &form.date)).collect()
        }
        Plan::Week => Vec::new(),
    };
    let repeat = match before {
        Some(_) => Vec::new(),
        None => (1..=7)
            .map(|n: i64| SelectOption {
                value: n.to_string(),
                label: tr.t(&format!("weekday-{n}")),
                selected: form.repeat.contains(&n.to_string()),
            })
            .collect(),
    };
    Ok(ShiftTemplate {
        nav: Nav::of(&me, "roster"),
        heading: tr.t(if before.is_some() { edit } else { new }),
        action: before.map(|b| format!("{forms}/{}/edit", b.id)).unwrap_or_else(|| format!("{forms}/new")),
        delete_action: before.map(|b| format!("{forms}/{}/delete", b.id)).unwrap_or_default(),
        back: before.map(|b| ShiftForm::of(b.clone())).unwrap_or_else(|| form.clone()).back(plan),
        weekdays,
        people: names.into_iter().map(|p| option(p, &form.user)).collect(),
        positions: positions.map(|p| option((p.id, p.name), &form.position)).collect(),
        repeat,
        form,
        error,
        tr,
    })
}

#[derive(Deserialize)]
pub struct NewShiftQuery {
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    user: Option<i64>,
}

pub async fn new_shift(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<NewShiftQuery>,
) -> AppResult<Response> {
    let today = clock::today(&clock::zone(caller(&c))).to_string();
    let form = ShiftForm {
        user: q.user.map(|u| u.to_string()).unwrap_or_default(),
        date: q.date.filter(|d| check_date(d).is_ok()).unwrap_or(today),
        ..Default::default()
    };
    Ok(HtmlTemplate(shift_page(&state, &c, &headers, Plan::Week, None, form, String::new()).await?).into_response())
}

pub async fn create_shift(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let form = ShiftForm::from_pairs(pairs);
    let added = match form.input() {
        Ok(input) => roster::add_shifts(&state, &me, &input, &form.dates()).await.map(|_| ()),
        Err(e) => Err(e),
    };
    saved(&state, &c, &headers, Plan::Week, None, form, added).await
}

/// Back to the week, or the form again with what is wrong.
async fn saved(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    plan: Plan,
    before: Option<&Shift>,
    form: ShiftForm,
    result: AppResult<()>,
) -> AppResult<Response> {
    match result {
        Ok(()) => Ok(Redirect::to(&form.back(plan)).into_response()),
        Err(e) => {
            let page = shift_page(state, c, headers, plan, before, form, form_error(headers, e)?).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
        }
    }
}

pub async fn edit_shift(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let shift = roster::shift(&state.pool, &Me::of(caller(&c))?, id).await?;
    let page = shift_page(&state, &c, &headers, Plan::Week, Some(&shift), ShiftForm::of(shift.clone()), String::new()).await?;
    Ok(HtmlTemplate(page).into_response())
}

pub async fn save_shift(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let before = roster::shift(&state.pool, &me, id).await?;
    let form = ShiftForm::from_pairs(pairs);
    let result = match form.input() {
        Ok(input) => roster::update_shift(&state, &me, id, &input).await.map(|_| ()),
        Err(e) => Err(e),
    };
    saved(&state, &c, &headers, Plan::Week, Some(&before), form, result).await
}

pub async fn delete_shift(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    let gone = roster::delete_shift(&state.pool, &Me::of(caller(&c))?, id).await?;
    Ok(Redirect::to(&ShiftForm::of(gone).back(Plan::Week)))
}

// ---- The usual week ----

#[derive(Template)]
#[template(path = "roster_usual.html")]
pub struct UsualTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub grid: Grid,
    pub names_missing: bool,
}

/// As a shift in the week that stands for the usual one.
fn dated(s: &UsualShift) -> Shift {
    let day = usize::try_from(s.weekday - 1).ok().and_then(|i| clock::days(usual::MONDAY).get(i).copied()).unwrap_or(usual::MONDAY);
    s.on(day.to_string())
}

fn weekday_of(date: &str) -> i64 {
    clock::parse_date(date).map_or(0, |d| i64::from(d.weekday().to_monday_one_offset()))
}

fn usual_input(i: ShiftInput) -> UsualShiftInput {
    UsualShiftInput {
        user_id: i.user_id,
        weekday: weekday_of(&i.date),
        start_time: i.start_time,
        end_time: i.end_time,
        break_minutes: i.break_minutes,
        position_id: i.position_id,
        note: i.note,
    }
}

pub async fn usual_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let shifts: Vec<Shift> = usual::list(&state.pool, &me).await?.iter().map(dated).collect();
    let tr = tr(&headers);
    let sheet = Sheet {
        tr: &tr,
        fmt: Fmt::from_headers(&headers),
        me: &me,
        people: People::load(&state).await,
        positions: roster::position_names(&state.pool).await?,
        context: None,
        warnings: Vec::new(),
        today: clock::today(&clock::zone(caller(&c))),
    };
    let items: Vec<(Shift, ShiftItem)> = shifts.iter().map(|s| (s.clone(), sheet.item(s, None, false))).collect();
    let grid = sheet.grid(&clock::days(usual::MONDAY), &items, true, true);
    let names_missing = sheet.people.down;
    Ok(HtmlTemplate(UsualTemplate { nav: Nav::of(&me, "roster"), grid, names_missing, tr }).into_response())
}

pub async fn new_usual(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<NewShiftQuery>,
) -> AppResult<Response> {
    let form = ShiftForm {
        user: q.user.map(|u| u.to_string()).unwrap_or_default(),
        date: q.date.unwrap_or_else(|| usual::MONDAY.to_string()),
        ..Default::default()
    };
    Ok(HtmlTemplate(shift_page(&state, &c, &headers, Plan::Usual, None, form, String::new()).await?).into_response())
}

pub async fn create_usual(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let form = ShiftForm::from_pairs(pairs);
    let weekdays: Vec<i64> = form.dates().iter().map(|d| weekday_of(d)).collect();
    let added = match form.input() {
        Ok(input) => usual::add(&state, &me, &usual_input(input), &weekdays).await.map(|_| ()),
        Err(e) => Err(e),
    };
    saved(&state, &c, &headers, Plan::Usual, None, form, added).await
}

pub async fn edit_usual(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let shift = dated(&usual::get(&state.pool, &Me::of(caller(&c))?, id).await?);
    let page = shift_page(&state, &c, &headers, Plan::Usual, Some(&shift), ShiftForm::of(shift.clone()), String::new()).await?;
    Ok(HtmlTemplate(page).into_response())
}

pub async fn save_usual(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let before = dated(&usual::get(&state.pool, &me, id).await?);
    let form = ShiftForm::from_pairs(pairs);
    let result = match form.input() {
        Ok(input) => usual::update(&state, &me, id, &usual_input(input)).await.map(|_| ()),
        Err(e) => Err(e),
    };
    saved(&state, &c, &headers, Plan::Usual, Some(&before), form, result).await
}

pub async fn delete_usual(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    usual::delete(&state.pool, &Me::of(caller(&c))?, id).await?;
    Ok(Redirect::to("/roster/usual"))
}

// ---- Filling a week ----

#[derive(Template)]
#[template(path = "roster_fill.html")]
pub struct FillTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub week: String,
    pub range: String,
    /// `usual`, if there is anything in it, and weeks with shifts.
    pub sources: Vec<SelectOption>,
    pub has_usual: bool,
}

/// How many earlier weeks can be copied.
const WEEKS: usize = 8;

fn range(fmt: &Fmt, week: &str) -> String {
    let day = |d: Date| fmt.date(&d.to_string());
    roster::bounds(week).map(|(from, to)| format!("{} – {}", day(from), day(to))).unwrap_or_default()
}

#[derive(Deserialize)]
pub struct FillQuery {
    week: String,
}

pub async fn fill_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<FillQuery>) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let has_usual = !usual::list(&state.pool, &me).await?.is_empty();
    let weeks = usual::weeks_before(&state.pool, &me, &q.week, WEEKS).await?;
    let (tr, fmt) = (tr(&headers), Fmt::from_headers(&headers));
    let option = |value: String, label: String| SelectOption { value, label, selected: false };
    let usual = has_usual.then(|| option("usual".into(), tr.t("roster-usual")));
    let sources = usual.into_iter().chain(weeks.into_iter().map(|w| {
        let label = tr.t_var("fill-week", "range", range(&fmt, &w));
        option(w, label)
    }));
    let page =
        FillTemplate { sources: sources.collect(), nav: Nav::of(&me, "roster"), range: range(&fmt, &q.week), week: q.week, has_usual, tr };
    Ok(HtmlTemplate(page).into_response())
}

#[derive(Deserialize)]
pub struct FillForm {
    week: String,
    from: String,
}

pub async fn fill(State(state): State<AppState>, c: CallerExt, Form(f): Form<FillForm>) -> AppResult<Redirect> {
    let from = Some(f.from.as_str()).filter(|from| *from != "usual");
    let done = usual::fill(&state, &Me::of(caller(&c))?, &f.week, from).await?;
    // Both are weeks by now, or the word.
    Ok(Redirect::to(&format!("/roster?week={}&filled={}&added={}", f.week, f.from, done.added)))
}

// ---- Positions ----

#[derive(Template)]
#[template(path = "roster_positions.html")]
pub struct PositionsTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub positions: Vec<Position>,
    /// The name that was typed for a new one.
    pub typed: String,
    pub error: String,
}

async fn positions_page(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    typed: String,
    error: String,
) -> AppResult<PositionsTemplate> {
    let me = Me::of(caller(c))?;
    me.require_planner()?;
    let mut positions = roster::positions(&state.pool).await?;
    positions.retain(|p| !p.archived);
    Ok(PositionsTemplate { tr: tr(headers), nav: Nav::of(&me, "roster"), positions, typed, error })
}

pub async fn positions(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    Ok(HtmlTemplate(positions_page(&state, &c, &headers, String::new(), String::new()).await?).into_response())
}

pub async fn add_position(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(f): Form<PositionInput>,
) -> AppResult<Response> {
    match roster::add_position(&state.pool, &Me::of(caller(&c))?, &f).await {
        Ok(_) => Ok(Redirect::to("/roster/positions").into_response()),
        Err(e) => {
            let page = positions_page(&state, &c, &headers, f.name, form_error(&headers, e)?).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
        }
    }
}

pub async fn rename_position(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<PositionInput>,
) -> AppResult<Response> {
    match roster::rename_position(&state.pool, &Me::of(caller(&c))?, id, &f).await {
        Ok(_) => Ok(Redirect::to("/roster/positions").into_response()),
        Err(e) => {
            let mut page = positions_page(&state, &c, &headers, String::new(), form_error(&headers, e)?).await?;
            // What was typed stays in its field.
            if let Some(p) = page.positions.iter_mut().find(|p| p.id == id) {
                p.name = f.name;
            }
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
        }
    }
}

pub async fn delete_position(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    roster::delete_position(&state.pool, &Me::of(caller(&c))?, id).await?;
    Ok(Redirect::to("/roster/positions"))
}
