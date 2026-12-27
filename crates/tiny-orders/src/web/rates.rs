//! Web UI: service types, bill rates and rounding, `/settings/rates`
//! (plan customer-billing.md step 5, B7, B8, B10, B22–B25). Holders of
//! `orders.rates.manage` change them; whoever writes invoices reads
//! them; other members don't see prices.

use super::*;

#[derive(Template)]
#[template(path = "rates.html")]
pub(super) struct RatesTemplate {
    pub(super) tr: Tr,
    pub(super) head: String,
    pub(super) editable: bool,
    pub(super) has_error: bool,
    pub(super) error: String,
    pub(super) services: Vec<ServiceRow>,
    pub(super) unit_options: Vec<SelectOption>,
    pub(super) rates: Vec<RateRow>,
    pub(super) company_options: Vec<SelectOption>,
    pub(super) project_options: Vec<SelectOption>,
    pub(super) service_options: Vec<SelectOption>,
    pub(super) amount: String,
    pub(super) note: String,
    pub(super) currency: String,
    pub(super) today: String,
    pub(super) crm_down: bool,
    pub(super) projects_down: bool,
    pub(super) default_mode_options: Vec<SelectOption>,
    pub(super) default_step_options: Vec<SelectOption>,
    pub(super) mode_options: Vec<SelectOption>,
    pub(super) step_options: Vec<SelectOption>,
    pub(super) roundings: Vec<RoundingRow>,
    pub(super) rounding_company_options: Vec<SelectOption>,
}

pub(super) struct ServiceRow {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) unit_label: String,
    pub(super) unit_options: Vec<SelectOption>,
    pub(super) archived: bool,
}

pub(super) struct RateRow {
    pub(super) id: i64,
    pub(super) customer: String,
    pub(super) project: String,
    pub(super) service: String,
    pub(super) price: String,
    pub(super) valid_from: String,
    pub(super) note: String,
    pub(super) used: bool,
}

pub(super) struct RoundingRow {
    pub(super) company_id: i64,
    pub(super) company: String,
    pub(super) rule: String,
}

/// "15 min" and the like.
fn step_label(minutes: i64, tr: &Tr) -> String {
    tr.t_var("rounding-step", "minutes", minutes.to_string())
}

fn step_options(current: i64, tr: &Tr) -> Vec<SelectOption> {
    ROUNDING_STEPS.iter().map(|m| SelectOption { value: m.to_string(), label: step_label(*m, tr), selected: *m == current }).collect()
}

fn rule_label(r: &Rounding, tr: &Tr) -> String {
    format!("{}, {}", tr.t_enum("rounding-mode", &r.mode), step_label(r.minutes, tr))
}

async fn page(
    state: &AppState,
    caller: &crate::CallerExt,
    headers: &HeaderMap,
    error: String,
    saved: bool,
    typed: RateForm,
) -> AppResult<Response> {
    crate::require_rates_read(caller)?;
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let editable = crate::can_manage_rates(caller);
    let services = crate::rates::service_types(&state.pool).await?;
    let rates = crate::rates::rates(&state.pool).await?;
    let used = crate::rates::used_rates(&state.pool).await?;
    let rounding = crate::rates::rounding(&state.pool).await?;
    let (companies, crm_down) = match state.crm.companies().await {
        Ok(c) => (c, false),
        Err(_) => (Vec::new(), true),
    };
    let projects = crate::rates::projects().await;
    let projects_down = projects.is_none() && tiny_core::features::on("projects");
    let projects = projects.unwrap_or_default();
    let company_name = |id: i64| companies.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_else(|| format!("#{id}"));
    let project_name = |id: i64| projects.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_else(|| format!("#{id}"));
    let units: Vec<&str> = UNITS.iter().map(|(u, _)| *u).collect();
    let service = |id: i64| services.iter().find(|s| s.id == id);

    let sections: Vec<tiny_ui::SettingsSection> = [
        ("rates-nav-seller", "/settings"),
        ("services-heading", "#services"),
        ("rates-heading", "#rates"),
        ("rounding-heading", "#rounding"),
    ]
    .into_iter()
    .map(|(key, href)| tiny_ui::SettingsSection::new(tr.t(key), href))
    .collect();
    let head = tiny_ui::settings_head(&tr, &sections, saved, !editable);

    let mut company_options =
        vec![SelectOption { value: String::new(), label: tr.t("rates-all-customers"), selected: typed.crm_company_id.is_empty() }];
    let picked = |id: i64, typed: &str| typed == id.to_string();
    company_options.extend(companies.iter().map(|c| SelectOption {
        value: c.id.to_string(),
        label: c.name.clone(),
        selected: picked(c.id, &typed.crm_company_id),
    }));
    let mut project_options =
        vec![SelectOption { value: String::new(), label: tr.t("rates-no-project"), selected: typed.project_id.is_empty() }];
    project_options.extend(projects.iter().filter(|p| p.status != "archived").map(|p| SelectOption {
        value: p.id.to_string(),
        label: match p.crm_company_id {
            Some(c) => format!("{} ({})", p.name, company_name(c)),
            None => p.name.clone(),
        },
        selected: picked(p.id, &typed.project_id),
    }));
    let mut service_options =
        vec![SelectOption { value: String::new(), label: tr.t("rates-all-services"), selected: typed.service_type_id.is_empty() }];
    service_options.extend(services.iter().filter(|s| !s.archived).map(|s| SelectOption {
        value: s.id.to_string(),
        label: s.name.clone(),
        selected: picked(s.id, &typed.service_type_id),
    }));
    let rounding_company_options: Vec<SelectOption> =
        companies.iter().map(|c| SelectOption { value: c.id.to_string(), label: c.name.clone(), selected: false }).collect();

    let html = RatesTemplate {
        head,
        editable,
        has_error: !error.is_empty(),
        error,
        services: services
            .iter()
            .map(|s| ServiceRow {
                id: s.id,
                name: s.name.clone(),
                unit_label: tr.t_enum("unit", &s.unit),
                unit_options: opts_enum(&units, &s.unit, &tr, "unit"),
                archived: s.archived,
            })
            .collect(),
        unit_options: opts_enum(&units, "h", &tr, "unit"),
        rates: rates
            .iter()
            .map(|r| {
                let unit = r.service_type_id.and_then(service).map(|s| s.unit.as_str()).unwrap_or("h");
                RateRow {
                    id: r.id,
                    customer: r.crm_company_id.map(company_name).unwrap_or_else(|| tr.t("rates-all-customers")),
                    project: r.project_id.map(project_name).unwrap_or_default(),
                    service: r
                        .service_type_id
                        .map(|id| service(id).map(|s| s.name.clone()).unwrap_or_else(|| format!("#{id}")))
                        .unwrap_or_else(|| tr.t("rates-all-services")),
                    price: format!("{} / {}", fmt.money(r.amount_cents, &r.currency), tr.t_enum("unit-short", unit)),
                    valid_from: fmt.date(&r.valid_from),
                    note: r.note.clone(),
                    used: used.contains(&r.id),
                }
            })
            .collect(),
        company_options,
        project_options,
        service_options,
        amount: typed.amount,
        note: typed.note,
        currency: if typed.currency.is_empty() { tiny_core::org::default_currency() } else { typed.currency },
        today: if typed.valid_from.is_empty() { crate::clock::today().to_string() } else { typed.valid_from },
        crm_down,
        projects_down,
        default_mode_options: opts_enum(ROUNDING_MODES, &rounding.default.mode, &tr, "rounding-mode"),
        default_step_options: step_options(rounding.default.minutes, &tr),
        mode_options: opts_enum(ROUNDING_MODES, "line", &tr, "rounding-mode"),
        step_options: step_options(15, &tr),
        roundings: rounding
            .companies
            .iter()
            .map(|c| RoundingRow {
                company_id: c.crm_company_id,
                company: company_name(c.crm_company_id),
                rule: rule_label(&Rounding { mode: c.mode.clone(), minutes: c.minutes }, &tr),
            })
            .collect(),
        rounding_company_options,
        tr,
    };
    Ok(HtmlTemplate(html).into_response())
}

#[derive(Deserialize, Default)]
pub(super) struct RatesQuery {
    #[serde(default)]
    pub(super) saved: Option<String>,
}

pub(super) async fn rates_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<RatesQuery>,
) -> AppResult<Response> {
    page(&state, &caller, &headers, String::new(), q.saved.is_some(), RateForm::default()).await
}

/// After a change: back to the section, or the page with the error.
async fn done(
    state: &AppState,
    caller: &crate::CallerExt,
    headers: &HeaderMap,
    result: crate::invoices::Outcome<()>,
    anchor: &str,
) -> AppResult<Response> {
    match result {
        Ok(()) => Ok(Redirect::to(&format!("/settings/rates?saved=1#{anchor}")).into_response()),
        Err(crate::invoices::Fail::Invalid(e)) => {
            let msg = tr(headers).t_code(e.code, &e.args);
            page(state, caller, headers, msg, false, RateForm::default()).await
        }
        Err(crate::invoices::Fail::Other(e)) => Err(e),
    }
}

fn label(caller: &crate::CallerExt) -> String {
    caller.as_ref().map(|c| c.0.label()).unwrap_or_default()
}

/// An optional id from a select ("" is none).
fn opt_id(s: &str) -> Result<Option<i64>, ValidationError> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    s.parse().map(Some).map_err(|_| ValidationError::new("company-invalid"))
}

#[derive(Deserialize)]
pub(super) struct ServiceForm {
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) unit: String,
    #[serde(default)]
    pub(super) archived: Option<String>,
}

pub(super) async fn create_service_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(f): Form<ServiceForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    let input = SaveServiceType { name: f.name, unit: f.unit, archived: false };
    let result = crate::rates::save_service_type(&state.pool, None, &input, &label(&caller)).await.map(|_| ());
    done(&state, &caller, &headers, result, "services").await
}

pub(super) async fn update_service_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(f): Form<ServiceForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    let input = SaveServiceType { name: f.name, unit: f.unit, archived: f.archived.is_some() };
    let result = crate::rates::save_service_type(&state.pool, Some(id), &input, &label(&caller)).await.map(|_| ());
    done(&state, &caller, &headers, result, "services").await
}

#[derive(Default, Deserialize)]
pub(super) struct RateForm {
    #[serde(default)]
    pub(super) crm_company_id: String,
    #[serde(default)]
    pub(super) project_id: String,
    #[serde(default)]
    pub(super) service_type_id: String,
    #[serde(default)]
    pub(super) amount: String,
    #[serde(default)]
    pub(super) currency: String,
    #[serde(default)]
    pub(super) valid_from: String,
    #[serde(default)]
    pub(super) note: String,
}

pub(super) async fn create_rate_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(f): Form<RateForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    let result = async {
        let project_id = opt_id(&f.project_id)?;
        let mut crm_company_id = opt_id(&f.crm_company_id)?;
        // A project rate is its customer's (B23): take the project's
        // company when none was picked.
        if let (Some(project), None) = (project_id, crm_company_id) {
            crm_company_id =
                crate::rates::projects().await.and_then(|ps| ps.into_iter().find(|p| p.id == project)).and_then(|p| p.crm_company_id);
        }
        let amount_cents =
            tiny_core::money::parse_decimal(&f.amount).map_err(|e| ValidationError::new(e.code).arg("value", f.amount.as_str()))?;
        let input = SaveBillRate {
            crm_company_id,
            project_id,
            service_type_id: opt_id(&f.service_type_id)?,
            currency: f.currency.trim().to_uppercase(),
            amount_cents,
            valid_from: f.valid_from.trim().to_string(),
            note: f.note.clone(),
        };
        crate::rates::save_rate(&state.pool, None, &input, &label(&caller)).await.map(|_| ())
    }
    .await;
    if let Err(crate::invoices::Fail::Invalid(e)) = &result {
        let msg = tr(&headers).t_code(e.code, &e.args);
        return page(&state, &caller, &headers, msg, false, f).await;
    }
    done(&state, &caller, &headers, result, "rates").await
}

pub(super) async fn delete_rate_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    let result = crate::rates::delete_rate(&state.pool, id, &label(&caller)).await;
    done(&state, &caller, &headers, result, "rates").await
}

#[derive(Deserialize)]
pub(super) struct RoundingForm {
    #[serde(default)]
    pub(super) crm_company_id: String,
    #[serde(default)]
    pub(super) mode: String,
    #[serde(default)]
    pub(super) minutes: String,
}

pub(super) async fn save_rounding_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(f): Form<RoundingForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    let result = async {
        let input = SaveRounding {
            crm_company_id: opt_id(&f.crm_company_id)?,
            mode: f.mode.clone(),
            minutes: f.minutes.trim().parse().map_err(|_| ValidationError::new("rounding-step-invalid"))?,
        };
        crate::rates::save_rounding(&state.pool, &input, &label(&caller)).await.map(|_| ())
    }
    .await;
    done(&state, &caller, &headers, result, "rounding").await
}

pub(super) async fn delete_rounding_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(company_id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    let result = crate::rates::delete_company_rounding(&state.pool, company_id, &label(&caller)).await.map(|_| ());
    done(&state, &caller, &headers, result, "rounding").await
}
