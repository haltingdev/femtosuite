//! Web UI: tiny-orders' settings page, `/settings` (plan settings.md):
//! the seller details (ADR 40) and the sending mailbox (ADR 43).
//! Holders of `orders.settings.manage` edit them; everyone else sees
//! what invoices will say about the seller.

use super::*;

#[derive(Template)]
#[template(path = "seller.html")]
pub(super) struct SellerTemplate {
    pub(super) tr: Tr,
    /// The shared settings head (`tiny_ui::settings_head`).
    pub(super) head: String,
    pub(super) editable: bool,
    pub(super) s: Seller,
    pub(super) terms: String,
    /// What new quotes start with, the days as typed.
    pub(super) quote: QuoteDefaults,
    pub(super) quote_days: String,
    pub(super) iban_display: String,
    pub(super) has_error: bool,
    pub(super) error: String,
    /// tiny-crm mailboxes to send invoices from (ADR 43).
    pub(super) mailboxes: Vec<MailboxOption>,
    pub(super) crm_down: bool,
    pub(super) mailbox_label: String,
    /// The read-only view links the rates page itself (one section
    /// gets no jump links).
    pub(super) rates_link: bool,
}

pub(super) struct MailboxOption {
    pub(super) id: i64,
    pub(super) label: String,
    pub(super) selected: bool,
}

/// The mailbox choices, the current one kept even when the CRM no
/// longer lists it.
async fn mailboxes(state: &AppState, current: Option<i64>, tr: &Tr) -> (Vec<MailboxOption>, bool, String) {
    let Some(senders) = state.crm.mail_senders().await else {
        let opts = current.map(|id| vec![MailboxOption { id, label: format!("#{id}"), selected: true }]).unwrap_or_default();
        return (opts, true, current.map(|id| format!("#{id}")).unwrap_or_default());
    };
    let mut opts: Vec<MailboxOption> = senders
        .iter()
        .map(|m| {
            let mut label = if m.name.trim().is_empty() { m.address.clone() } else { format!("{} <{}>", m.name, m.address) };
            if !m.ready {
                label.push_str(&format!(" ({})", tr.t("seller-send-not-ready")));
            }
            MailboxOption { id: m.id, label, selected: Some(m.id) == current }
        })
        .collect();
    if let Some(id) = current.filter(|id| !senders.iter().any(|m| m.id == *id)) {
        opts.push(MailboxOption { id, label: format!("#{id}"), selected: true });
    }
    let label = opts.iter().find(|o| o.selected).map(|o| o.label.clone()).unwrap_or_default();
    (opts, false, label)
}

/// An IBAN in groups of four, for reading.
fn iban_groups(iban: &str) -> String {
    iban.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(" ")
}

/// The form's content; the numbers as typed.
struct Fields {
    s: Seller,
    terms: String,
    quote: QuoteDefaults,
    quote_days: String,
}

async fn page(
    state: &AppState,
    tr: Tr,
    caller: &crate::CallerExt,
    Fields { s, terms, quote, quote_days }: Fields,
    error: String,
    saved: bool,
) -> HtmlTemplate<SellerTemplate> {
    let editable = crate::can_manage_settings(caller);
    let rates = crate::can_read_rates(caller);
    let (mailboxes, crm_down, mailbox_label) = mailboxes(state, s.send_mailbox_id, &tr).await;
    // Jump links to the form's panels; the read-only view has none.
    let mut sections: Vec<tiny_ui::SettingsSection> = if !editable {
        Vec::new()
    } else {
        [
            ("seller-company-heading", "#company"),
            ("seller-tax-heading", "#tax"),
            ("seller-bank-heading", "#bank"),
            ("seller-send-heading", "#sending"),
            ("nav-quotes", "#quotes"),
        ]
        .into_iter()
        .filter(|(_, href)| *href != "#quotes" || tiny_core::features::on("orders.quotes"))
        .map(|(key, href)| tiny_ui::SettingsSection::new(tr.t(key), href))
        .collect()
    };
    // Service types and rates have a page of their own, for those who
    // see prices (customer-billing step 5, B22).
    if rates {
        sections.push(tiny_ui::SettingsSection::new(tr.t("rates-nav"), "/settings/rates"));
    }
    let head = tiny_ui::settings_head(&tr, &sections, saved, !editable);
    HtmlTemplate(SellerTemplate {
        head,
        mailboxes,
        crm_down,
        mailbox_label,
        tr,
        editable,
        iban_display: iban_groups(&s.iban),
        s,
        terms,
        quote,
        quote_days,
        has_error: !error.is_empty(),
        error,
        rates_link: rates && !editable,
    })
}

#[derive(Deserialize, Default)]
pub(super) struct SavedQuery {
    #[serde(default)]
    pub(super) saved: Option<String>,
}

pub(super) async fn seller_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<SavedQuery>,
) -> AppResult<HtmlTemplate<SellerTemplate>> {
    let s = db::get_seller(&state.pool).await?;
    let terms = s.payment_terms_days.map(|d| d.to_string()).unwrap_or_default();
    let quote = db::quote_defaults(&state.pool).await?;
    let quote_days = quote.quote_valid_days.map(|d| d.to_string()).unwrap_or_default();
    Ok(page(&state, tr(&headers), &caller, Fields { s, terms, quote, quote_days }, String::new(), q.saved.is_some()).await)
}

#[derive(Deserialize)]
pub(super) struct SellerForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    street: String,
    #[serde(default)]
    postcode: String,
    #[serde(default)]
    city: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    vat_id: String,
    #[serde(default)]
    tax_number: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    phone: String,
    #[serde(default)]
    account_holder: String,
    #[serde(default)]
    iban: String,
    #[serde(default)]
    bic: String,
    #[serde(default)]
    payment_terms_days: String,
    #[serde(default)]
    footer: String,
    #[serde(default)]
    small_business: Option<String>,
    #[serde(default)]
    send_mailbox_id: String,
    #[serde(default)]
    quote_valid_days: String,
    #[serde(default)]
    quote_text_before: String,
    #[serde(default)]
    quote_text_after: String,
}

pub(super) async fn save_seller_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(f): Form<SellerForm>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.settings.manage")?;
    let tr = tr(&headers);
    let terms = f.payment_terms_days.trim().to_string();
    let seller = Seller {
        name: f.name,
        street: f.street,
        postcode: f.postcode,
        city: f.city,
        country: f.country,
        vat_id: f.vat_id,
        tax_number: f.tax_number,
        email: f.email,
        phone: f.phone,
        account_holder: f.account_holder,
        iban: f.iban,
        bic: f.bic,
        payment_terms_days: None,
        footer: f.footer,
        small_business: f.small_business.is_some(),
        send_mailbox_id: f.send_mailbox_id.trim().parse().ok(),
    }
    .normalized();
    let quote_days = f.quote_valid_days.trim().to_string();
    let quote =
        QuoteDefaults { quote_valid_days: None, quote_text_before: f.quote_text_before, quote_text_after: f.quote_text_after }.normalized();
    let quote_checked = match quote_days.parse::<i64>() {
        _ if quote_days.is_empty() => Ok(quote.clone()),
        Ok(days) => Ok(QuoteDefaults { quote_valid_days: Some(days), ..quote.clone() }),
        Err(_) => Err(ValidationError::new("quote-valid-days-invalid").arg("max", MAX_QUOTE_VALID_DAYS.to_string())),
    }
    .and_then(|q| q.validate().map(|_| q));
    let parsed = if terms.is_empty() { Ok(None) } else { terms.parse::<i64>().map(Some) };
    let checked = match parsed {
        Ok(days) => {
            let seller = Seller { payment_terms_days: days, ..seller.clone() };
            seller.validate().map(|_| seller)
        }
        Err(_) => Err(ValidationError::new("payment-terms-invalid").arg("max", MAX_PAYMENT_DAYS.to_string())),
    };
    match checked.and_then(|s| quote_checked.map(|q| (s, q))) {
        Ok((seller, quote)) => {
            db::save_seller(&state.pool, &seller).await?;
            db::save_quote_defaults(&state.pool, &quote).await?;
            tracing::info!(target: "audit", log = "audit", event = "seller.updated");
            Ok(Redirect::to("/settings?saved=1").into_response())
        }
        Err(e) => {
            let error = tr.t_code(e.code, &e.args);
            Ok(page(&state, tr, &caller, Fields { s: seller, terms, quote, quote_days }, error, false).await.into_response())
        }
    }
}
