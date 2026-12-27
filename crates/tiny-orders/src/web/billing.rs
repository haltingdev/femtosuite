//! Web UI: billing runs, `/billing` (plan customer-billing.md step 6,
//! B9, B26–B29). Pick a customer and period, look at the preview, then
//! create the draft. Needs `orders.invoices.issue`.

use super::*;

#[derive(Template)]
#[template(path = "billing.html")]
pub(super) struct BillingTemplate {
    pub(super) tr: Tr,
    pub(super) has_error: bool,
    pub(super) error: String,
    pub(super) company_options: Vec<SelectOption>,
    pub(super) project_options: Vec<SelectOption>,
    pub(super) group_options: Vec<SelectOption>,
    pub(super) from: String,
    pub(super) to: String,
    pub(super) currency: String,
    pub(super) crm_down: bool,
    pub(super) projects_down: bool,
    /// The form was sent: show the preview (or why there is none).
    pub(super) has_preview: bool,
    pub(super) lines: Vec<RunLineView>,
    pub(super) unpriced: Vec<UnpricedView>,
    pub(super) total_hours: String,
    pub(super) total_billed: String,
    pub(super) total_net: String,
    pub(super) rounding: String,
    /// The run's parameters, for the create form.
    pub(super) company_id: String,
    pub(super) project_id: String,
    pub(super) group: String,
}

pub(super) struct RunLineView {
    pub(super) text: String,
    pub(super) entries: usize,
    pub(super) period: String,
    pub(super) hours: String,
    pub(super) billed: String,
    pub(super) price: String,
    pub(super) net: String,
}

pub(super) struct UnpricedView {
    pub(super) date: String,
    pub(super) hours: String,
    pub(super) who: String,
    pub(super) what: String,
}

#[derive(Deserialize, Default, Clone)]
pub(super) struct BillingForm {
    #[serde(default)]
    pub(super) crm_company_id: String,
    #[serde(default)]
    pub(super) project_id: String,
    #[serde(default)]
    pub(super) from: String,
    #[serde(default)]
    pub(super) to: String,
    #[serde(default)]
    pub(super) group: String,
    #[serde(default)]
    pub(super) currency: String,
}

impl BillingForm {
    fn params(&self) -> Result<BillingParams, ValidationError> {
        let company = self.crm_company_id.trim();
        if company.is_empty() {
            return Err(ValidationError::new("billing-company-required"));
        }
        let project = self.project_id.trim();
        let currency = self.currency.trim().to_uppercase();
        Ok(BillingParams {
            crm_company_id: company.parse().map_err(|_| ValidationError::new("billing-company-required"))?,
            project_id: if project.is_empty() { None } else { Some(project.parse().map_err(|_| ValidationError::new("company-invalid"))?) },
            from: self.from.trim().to_string(),
            to: self.to.trim().to_string(),
            group: if self.group.is_empty() { "service".into() } else { self.group.clone() },
            currency: if currency.is_empty() { None } else { Some(currency) },
        })
    }
}

/// Last month, the usual period to bill.
fn last_month() -> (String, String) {
    let today = crate::clock::today();
    let first = today.first_of_month();
    let last = first.checked_sub(jiff::Span::new().days(1)).unwrap_or(first);
    (last.first_of_month().to_string(), last.to_string())
}

pub(super) fn hours(minutes: i64, fmt: &Fmt) -> String {
    format_quantity(tiny_orders_api::minutes_to_milli(minutes), fmt)
}

async fn render(
    state: &AppState,
    headers: &HeaderMap,
    reader: &crate::billing::Reader,
    form: BillingForm,
    preview: Option<Result<BillingPreview, String>>,
    error: String,
) -> AppResult<Response> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let (defaults_from, defaults_to) = last_month();
    let from = if form.from.is_empty() { defaults_from } else { form.from.clone() };
    let to = if form.to.is_empty() { defaults_to } else { form.to.clone() };
    let (companies, crm_down) = match state.crm.companies().await {
        Ok(c) => (c, false),
        Err(_) => (Vec::new(), true),
    };
    // The projects this person may see, like the hours of the preview.
    let projects = crate::rates::projects_as(reader.user_token()).await;
    let projects_down = projects.is_none() && tiny_core::features::on("projects");
    let company_name = |id: i64| companies.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_else(|| format!("#{id}"));
    let mut company_options =
        vec![SelectOption { value: String::new(), label: tr.t("billing-pick-customer"), selected: form.crm_company_id.is_empty() }];
    company_options.extend(companies.iter().map(|c| SelectOption {
        value: c.id.to_string(),
        label: c.name.clone(),
        selected: c.id.to_string() == form.crm_company_id,
    }));
    // A customer tiny-crm can't name right now stays picked by number.
    if !form.crm_company_id.is_empty() && !company_options.iter().any(|o| o.selected) {
        company_options.push(SelectOption {
            value: form.crm_company_id.clone(),
            label: format!("#{}", form.crm_company_id),
            selected: true,
        });
    }
    let mut project_options =
        vec![SelectOption { value: String::new(), label: tr.t("billing-all-projects"), selected: form.project_id.is_empty() }];
    project_options.extend(projects.unwrap_or_default().into_iter().filter(|p| p.status != "archived" && p.crm_company_id.is_some()).map(
        |p| SelectOption {
            value: p.id.to_string(),
            label: format!("{} ({})", p.name, p.crm_company_id.map(company_name).unwrap_or_default()),
            selected: p.id.to_string() == form.project_id,
        },
    ));
    let group = if form.group.is_empty() { "service".to_string() } else { form.group.clone() };
    let mut page = BillingTemplate {
        has_error: !error.is_empty(),
        error,
        company_options,
        project_options,
        group_options: opts_enum(BILLING_GROUPS, &group, &tr, "billing-group"),
        from,
        to,
        currency: if form.currency.is_empty() { tiny_core::org::default_currency() } else { form.currency.trim().to_uppercase() },
        crm_down,
        projects_down,
        has_preview: false,
        lines: Vec::new(),
        unpriced: Vec::new(),
        total_hours: String::new(),
        total_billed: String::new(),
        total_net: String::new(),
        rounding: String::new(),
        company_id: form.crm_company_id.clone(),
        project_id: form.project_id.clone(),
        group,
        tr,
    };
    match preview {
        None => {}
        Some(Err(msg)) => {
            page.has_error = true;
            page.error = msg;
        }
        Some(Ok(p)) => {
            let tr = &page.tr;
            let money = |c: i64| fmt.money(c, &p.currency);
            page.has_preview = true;
            page.rounding = tr.t_var(
                "billing-rounding",
                "rule",
                format!("{}, {}", tr.t_enum("rounding-mode", &p.rounding.mode), tr.t_var("rounding-step", "minutes", p.rounding.minutes)),
            );
            page.lines = p
                .lines
                .iter()
                .map(|l| RunLineView {
                    text: l.text.clone(),
                    entries: l.entry_ids.len(),
                    period: if l.first_date == l.last_date {
                        fmt.date(&l.first_date)
                    } else {
                        format!("{} – {}", fmt.date(&l.first_date), fmt.date(&l.last_date))
                    },
                    hours: hours(l.minutes, &fmt),
                    billed: hours(l.billed_minutes, &fmt),
                    price: money(l.unit_price_cents),
                    net: money(l.net_cents),
                })
                .collect();
            page.unpriced = p
                .unpriced
                .iter()
                .map(|u| UnpricedView {
                    date: fmt.date(&u.date),
                    hours: hours(u.minutes, &fmt),
                    who: u.user_name.clone(),
                    what: [u.service_name.as_str(), u.project_name.as_str(), u.description.as_str()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                })
                .collect();
            page.total_hours = hours(p.minutes, &fmt);
            page.total_billed = hours(p.billed_minutes, &fmt);
            page.total_net = money(p.net_cents);
        }
    }
    Ok(HtmlTemplate(page).into_response())
}

/// The form, and the preview once a customer is picked.
pub(super) async fn billing_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(form): Query<BillingForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let reader = crate::billing::Reader::of(caller.as_ref().map(|c| &c.0), &headers);
    if form.crm_company_id.is_empty() {
        return render(&state, &headers, &reader, form, None, String::new()).await;
    }
    let t = tr(&headers);
    let preview = match form.params() {
        Err(e) => Err(t.t_code(e.code, &e.args)),
        Ok(p) => match crate::billing::preview(&state, &p, &reader).await {
            Ok(p) => Ok(p),
            Err(e) => Err(page_error(e, &t)?),
        },
    };
    render(&state, &headers, &reader, form, Some(preview), String::new()).await
}

/// Create the draft and go to it.
pub(super) async fn billing_run_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(form): Form<BillingForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let t = tr(&headers);
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let reader = crate::billing::Reader::of(caller.as_ref().map(|c| &c.0), &headers);
    let result = match form.params() {
        Err(e) => Err(crate::invoices::Fail::Invalid(e)),
        Ok(p) => crate::billing::run(&state, &p, &by, &reader).await,
    };
    match result {
        Ok(invoice) => Ok(Redirect::to(&format!("/invoices/{}?notice=billed", invoice.id)).into_response()),
        Err(e) => {
            let msg = page_error(e, &t)?;
            // Show the preview again, as it is now, with the reason.
            let preview = match form.params() {
                Ok(p) => crate::billing::preview(&state, &p, &reader).await.ok().map(Ok),
                Err(_) => None,
            };
            render(&state, &headers, &reader, form, preview, msg).await
        }
    }
}
