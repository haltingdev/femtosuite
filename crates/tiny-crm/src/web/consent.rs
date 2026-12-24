//! Web UI: marketing consent of a contact (plan integrations.md, step 2;
//! rules in crate::consent). A panel on the contact page with the
//! history, and a plain page to record a change.

use super::*;
use crate::consent::{self, ConsentError};

/// The tag colour of a status.
pub(super) fn consent_class(status: &str) -> &'static str {
    match status {
        CONSENT_AGREED => "is-success",
        CONSENT_UNSUBSCRIBED => "is-invalid",
        _ => "",
    }
}

/// One line of the history.
pub(super) struct ConsentRow {
    pub(super) status: String,
    pub(super) class: &'static str,
    pub(super) happened_on: String,
    pub(super) source: String,
    /// Who entered it, and how when it wasn't by hand.
    pub(super) actor: String,
    /// `import`, `address`, an integration's id or empty.
    pub(super) via: String,
    pub(super) entered: String,
}

impl ConsentRow {
    pub(super) fn from_event(e: ConsentEvent, fmt: &Fmt, tr: &Tr) -> Self {
        Self {
            class: consent_class(&e.status),
            happened_on: e.happened_on.map(|d| fmt.date(&d)).unwrap_or_default(),
            source: e.source,
            actor: if e.actor_label.is_empty() { tr.t("ticket-event-someone") } else { e.actor_label },
            via: if matches!(e.origin.as_str(), "import" | "address") || tiny_core::integrations::is_integration(&e.origin) {
                e.origin
            } else {
                String::new()
            },
            entered: fmt.datetime(&e.created_at),
            status: e.status,
        }
    }
}

/// Status picker options; `any` adds the "all" entry of the list filter.
pub(super) fn consent_options(tr: &Tr, selected: &str, any: bool) -> Vec<SelectOption> {
    let all = any.then(|| SelectOption { value: String::new(), label: tr.t("consent-filter-all"), selected: selected.is_empty() });
    all.into_iter()
        .chain(CONSENT_STATUSES.iter().map(|s| SelectOption {
            value: s.to_string(),
            label: tr.t_enum("consent", s),
            selected: *s == selected,
        }))
        .collect()
}

#[derive(Template)]
#[template(path = "contact_consent.html")]
pub(super) struct ConsentTemplate {
    tr: Tr,
    contact_id: i64,
    contact_name: String,
    email: String,
    /// The current status is an unsubscribe: say what undoing it means.
    unsubscribed: bool,
    options: Vec<SelectOption>,
    happened_on: String,
    source: String,
    today: String,
    max_source: usize,
    error: String,
}

#[derive(Deserialize)]
pub(super) struct ConsentForm {
    status: String,
    #[serde(default)]
    happened_on: String,
    #[serde(default)]
    source: String,
}

fn consent_form(tr: Tr, contact: ContactWithCompany, form: ConsentForm, error: String) -> HtmlTemplate<ConsentTemplate> {
    HtmlTemplate(ConsentTemplate {
        contact_id: contact.id,
        contact_name: contact.name,
        email: contact.email,
        unsubscribed: contact.marketing_consent == CONSENT_UNSUBSCRIBED,
        options: consent_options(&tr, &form.status, false),
        happened_on: form.happened_on,
        source: form.source,
        today: consent::today().to_string(),
        max_source: MAX_CONSENT_SOURCE,
        error,
        tr,
    })
}

pub(super) async fn consent_page(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<ConsentTemplate>> {
    let contact = db::get_contact(&state.pool, id).await?;
    // Never pre-filled with a date or source: those are the proof.
    let form = ConsentForm { status: contact.marketing_consent.clone(), happened_on: String::new(), source: String::new() };
    Ok(consent_form(tr(&headers), contact, form, String::new()))
}

pub(super) async fn consent_save(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<ConsentForm>,
) -> AppResult<Response> {
    let contact = db::get_contact(&state.pool, id).await?;
    let input = SetConsent { status: form.status.clone(), happened_on: Some(form.happened_on.clone()), source: form.source.clone() };
    match consent::set_as(&state.pool, id, &input, &caller).await {
        Ok(()) => Ok(redirect_response(&headers, &format!("/contacts/{id}?done=consent-saved"))),
        Err(ConsentError::Invalid(e)) => {
            let tr = tr(&headers);
            let error = tr.t_code(e.code, &e.args);
            Ok(consent_form(tr, contact, form, error).into_response())
        }
        Err(ConsentError::Db(e)) => Err(e.into()),
    }
}
