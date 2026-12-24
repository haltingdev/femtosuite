//! Web UI: contact import from CSV (crate::import). Three plain pages
//! that work without JavaScript: upload → map columns with a preview →
//! result. The decoded text travels in a hidden field between the
//! second and third page, so the server keeps nothing in between.

use std::collections::HashMap;

use axum::extract::Multipart;

use super::*;
use crate::import::{self, ConsentChoice, Field, Outcome, Plan, PlannedRow, Skip, Table};

/// Body limit of the import routes: the file, or its text re-sent as a
/// form (URL encoding can triple non-ASCII text).
pub(super) const IMPORT_BODY_LIMIT: usize = import::MAX_FILE_BYTES * 4;

/// Rows shown in the preview; the counts cover all of them.
const PREVIEW_ROWS: usize = 20;
/// Skipped rows listed by number; the rest are counted.
const SKIPPED_LISTED: usize = 200;

#[derive(Template)]
#[template(path = "import_upload.html")]
pub(super) struct ImportUploadTemplate {
    tr: Tr,
    error: String,
    max_mb: usize,
}

/// One column of the file and what it becomes.
pub(super) struct ImportColumn {
    index: usize,
    header: String,
    /// The first non-empty value, to recognise the column.
    sample: String,
    options: Vec<SelectOption>,
}

/// One row of the preview or the skipped list.
pub(super) struct ImportRowView {
    row: usize,
    name: String,
    email: String,
    company: String,
    /// What happens to the row, translated.
    status: String,
    /// `is-success` (created) or `is-warning` (skipped).
    status_class: &'static str,
    /// Marketing consent of a new contact; empty for unknown.
    consent: String,
    consent_class: &'static str,
    /// The existing contact a duplicate points to, or empty.
    link: String,
}

#[derive(Template)]
#[template(path = "import_map.html")]
pub(super) struct ImportMapTemplate {
    tr: Tr,
    data: String,
    /// "Read as … with …": shown after the upload.
    file_note: String,
    delimiter_options: Vec<SelectOption>,
    columns: Vec<ImportColumn>,
    error: String,
    counts: String,
    contacts: usize,
    /// Something to import: contacts, companies or unsubscribes.
    can_run: bool,
    consent: ConsentChoice,
    today: String,
    max_source: usize,
    /// "Marketing consent: …", empty when the file sets none.
    consent_counts: String,
    /// Values of the consent column that can't be read, or empty.
    consent_unread: String,
    preview: Vec<ImportRowView>,
    rows_total: usize,
    skipped: Vec<ImportRowView>,
    skipped_more: usize,
}

#[derive(Template)]
#[template(path = "import_done.html")]
pub(super) struct ImportDoneTemplate {
    tr: Tr,
    counts: String,
    consent_counts: String,
    skipped: Vec<ImportRowView>,
    skipped_more: usize,
}

/// "3 contacts, 1 company, 2 skipped" in the request's language.
fn counts(t: &Tr, key: &str, contacts: usize, companies: usize, skipped: usize) -> String {
    t.t_code(
        key,
        &[("contacts".into(), contacts.to_string()), ("companies".into(), companies.to_string()), ("skipped".into(), skipped.to_string())],
    )
}

/// "Marketing consent: 3 agreed · …", or empty when there is nothing.
fn consent_counts(t: &Tr, key: &str, agreed: usize, unsubscribed: usize, existing: usize) -> String {
    if agreed + unsubscribed + existing == 0 {
        return String::new();
    }
    t.t_code(
        key,
        &[
            ("agreed".into(), agreed.to_string()),
            ("unsubscribed".into(), unsubscribed.to_string()),
            ("existing".into(), existing.to_string()),
        ],
    )
}

fn upload_page(headers: &HeaderMap, error: String) -> Response {
    HtmlTemplate(ImportUploadTemplate { tr: tr(headers), error, max_mb: import::MAX_FILE_BYTES / (1024 * 1024) }).into_response()
}

pub(super) async fn import_page(headers: HeaderMap) -> Response {
    upload_page(&headers, String::new())
}

fn field_label(tr: &Tr, f: Field) -> String {
    tr.t(&format!("import-field-{}", f.key().replace('_', "-")))
}

/// Read the uploaded file and show the mapping step.
pub(super) async fn import_upload(State(state): State<AppState>, headers: HeaderMap, mut form: Multipart) -> AppResult<Response> {
    let t = tr(&headers);
    let mut bytes: Option<Vec<u8>> = None;
    while let Ok(Some(field)) = form.next_field().await {
        if field.name() == Some("file") {
            match field.bytes().await {
                Ok(b) => bytes = Some(b.to_vec()),
                Err(_) => return Ok(upload_page(&headers, t.t_var("import-too-large", "max", import::MAX_FILE_BYTES / (1024 * 1024)))),
            }
        }
    }
    let Some(bytes) = bytes.filter(|b| !b.is_empty()) else {
        return Ok(upload_page(&headers, t.t("import-no-file")));
    };
    if bytes.len() > import::MAX_FILE_BYTES {
        return Ok(upload_page(&headers, t.t_var("import-too-large", "max", import::MAX_FILE_BYTES / (1024 * 1024))));
    }
    let (text, encoding) = import::decode(&bytes);
    let delim = import::detect_delimiter(&text);
    let table = import::parse(&text, delim);
    if table.rows.is_empty() {
        return Ok(upload_page(&headers, t.t("import-no-rows")));
    }
    let mapping = import::guess_mapping(&table.headers);
    let file_note = t.t_code(
        "import-file-note",
        &[
            ("encoding".into(), encoding.label().into()),
            ("delimiter".into(), t.t(&format!("import-delimiter-{}", import::delimiter_key(delim)))),
            ("rows".into(), table.rows.len().to_string()),
        ],
    );
    map_page(&state, &headers, MapInput::new(text, delim), &table, mapping, file_note).await
}

/// The mapping form as sent: the text, the delimiter, `col_<i>` fields.
struct MapInput {
    data: String,
    delim: char,
    fields: HashMap<usize, Field>,
    consent: ConsentChoice,
}

impl MapInput {
    fn new(data: String, delim: char) -> Self {
        MapInput { data, delim, fields: HashMap::new(), consent: ConsentChoice::default() }
    }
}

fn read_map_input(pairs: Vec<(String, String)>) -> MapInput {
    let mut input = MapInput::new(String::new(), ',');
    for (k, v) in pairs {
        match k.as_str() {
            "data" => input.data = v,
            "delimiter" => input.delim = import::delimiter_from_key(&v),
            "consent_all" => input.consent.all_agreed = true,
            "consent_source" => input.consent.source = v,
            "consent_date" => input.consent.happened_on = v,
            _ => {
                if let Some(i) = k.strip_prefix("col_").and_then(|i| i.parse().ok()) {
                    input.fields.insert(i, Field::parse(&v).unwrap_or(Field::Ignore));
                }
            }
        }
    }
    input
}

/// The table and mapping from a sent form. A changed delimiter gives new
/// columns, so the mapping is guessed again when the count differs.
fn table_and_mapping(input: &MapInput) -> (Table, Vec<Field>) {
    let table = import::parse(&input.data, input.delim);
    let mapping = if input.fields.len() == table.headers.len() {
        (0..table.headers.len()).map(|i| input.fields.get(&i).copied().unwrap_or(Field::Ignore)).collect()
    } else {
        import::guess_mapping(&table.headers)
    };
    (table, mapping)
}

fn mapping_error(t: &Tr, e: tiny_crm_api::ValidationError) -> String {
    let args: Vec<(String, String)> = e
        .args
        .iter()
        .map(|(k, v)| {
            if k == "field" {
                (k.clone(), Field::parse(v).map(|f| field_label(t, f)).unwrap_or_else(|| v.clone()))
            } else {
                (k.clone(), v.clone())
            }
        })
        .collect();
    t.t_code(e.code, &args)
}

pub(super) async fn import_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let input = read_map_input(pairs);
    let (table, mapping) = table_and_mapping(&input);
    map_page(&state, &headers, input, &table, mapping, String::new()).await
}

pub(super) async fn import_run(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let t = tr(&headers);
    let input = read_map_input(pairs);
    let (table, mapping) = table_and_mapping(&input);
    if table.rows.is_empty() {
        return Ok(upload_page(&headers, t.t("import-no-rows")));
    }
    // The mapping page finds the same error again and shows it.
    if import::check_mapping(&mapping).and_then(|_| rows_within_limit(&table)).is_err() {
        return map_page(&state, &headers, input, &table, mapping, String::new()).await;
    }
    // Planned again right here, so duplicates are checked against the
    // CRM as it is now (a second run of the same file adds nothing).
    let plan = import::plan(&state.pool, &table, &mapping, &input.consent).await?;
    if input.consent.check(&mapping, &plan).is_err() {
        return map_page(&state, &headers, input, &table, mapping, String::new()).await;
    }
    let summary = import::apply(&state.pool, &plan, &input.consent, &crate::author(&caller)).await?;
    tracing::info!(target: "audit", log = "audit", event = "contacts.imported", contacts = summary.contacts, companies = summary.companies,
        skipped = summary.skipped, consent_agreed = summary.agreed,
        consent_unsubscribed = summary.unsubscribed + summary.existing_unsubscribed, by = %crate::caller_label(&caller));
    let (skipped, skipped_more) = skipped_views(&t, &plan);
    Ok(HtmlTemplate(ImportDoneTemplate {
        consent_counts: consent_counts(&t, "import-consent-done", summary.agreed, summary.unsubscribed, summary.existing_unsubscribed),
        counts: counts(&t, "import-done-counts", summary.contacts, summary.companies, summary.skipped),
        skipped,
        skipped_more,
        tr: t,
    })
    .into_response())
}

fn rows_within_limit(table: &Table) -> Result<(), tiny_crm_api::ValidationError> {
    if table.rows.len() > import::MAX_ROWS {
        return Err(tiny_crm_api::ValidationError::new("import-too-many-rows").arg("max", import::MAX_ROWS.to_string()));
    }
    Ok(())
}

fn row_view(t: &Tr, r: &PlannedRow) -> ImportRowView {
    let (status, status_class, link) = match &r.outcome {
        Outcome::Contact => (t.t("import-status-new"), "is-success", String::new()),
        Outcome::CompanyOnly => (t.t("import-status-company-only"), "is-success", String::new()),
        Outcome::Skipped(Skip::NoName) => (t.t("import-skip-no-name"), "is-warning", String::new()),
        Outcome::Skipped(Skip::Invalid(e)) => (t.t_code(e.code, &e.args), "is-warning", String::new()),
        Outcome::Skipped(Skip::Exists { email, contact_id, name }) => (
            t.t_code("import-skip-exists", &[("email".into(), email.clone()), ("name".into(), name.clone())]),
            "is-warning",
            format!("/contacts/{contact_id}"),
        ),
        Outcome::Skipped(Skip::Repeated { email, row }) => (
            t.t_code("import-skip-repeated", &[("email".into(), email.clone()), ("row".into(), row.to_string())]),
            "is-warning",
            String::new(),
        ),
    };
    let shown = r.outcome == Outcome::Contact && r.consent != CONSENT_UNKNOWN;
    ImportRowView {
        row: r.row,
        name: r.name.clone(),
        email: r.email.clone(),
        company: r.company.clone(),
        status,
        status_class,
        consent: if shown { t.t_enum("consent", r.consent) } else { String::new() },
        consent_class: consent_class(r.consent),
        link,
    }
}

fn skipped_views(t: &Tr, plan: &Plan) -> (Vec<ImportRowView>, usize) {
    let all: Vec<&PlannedRow> = plan.skipped().collect();
    let listed = all.iter().take(SKIPPED_LISTED).map(|r| row_view(t, r)).collect();
    (listed, all.len().saturating_sub(SKIPPED_LISTED))
}

async fn map_page(
    state: &AppState,
    headers: &HeaderMap,
    input: MapInput,
    table: &Table,
    mapping: Vec<Field>,
    file_note: String,
) -> AppResult<Response> {
    let t = tr(headers);
    let MapInput { data, delim, consent, .. } = input;
    // The preview needs a usable mapping; a row limit error still shows
    // the columns so the person sees the file was read.
    let mut plan = Plan::default();
    let mut checked = import::check_mapping(&mapping).and_then(|_| rows_within_limit(table));
    if checked.is_ok() {
        plan = import::plan(&state.pool, table, &mapping, &consent).await?;
        checked = consent.check(&mapping, &plan);
    }
    let error = checked.err().map(|e| mapping_error(&t, e)).unwrap_or_default();
    let (agreed, unsubscribed) = plan.consents();
    let columns = table
        .headers
        .iter()
        .enumerate()
        .map(|(i, h)| ImportColumn {
            index: i,
            header: if h.is_empty() { t.t_var("import-column-unnamed", "n", i + 1) } else { h.clone() },
            sample: table
                .rows
                .iter()
                .filter_map(|(_, r)| r.get(i))
                .map(|c| c.trim())
                .find(|c| !c.is_empty())
                .unwrap_or("")
                .chars()
                .take(60)
                .collect(),
            options: Field::ALL
                .into_iter()
                .map(|f| SelectOption { value: f.key().to_string(), label: field_label(&t, f), selected: mapping.get(i) == Some(&f) })
                .collect(),
        })
        .collect();
    let delimiter_options = import::DELIMITERS
        .into_iter()
        .map(|d| SelectOption {
            value: import::delimiter_key(d).to_string(),
            label: t.t(&format!("import-delimiter-{}", import::delimiter_key(d))),
            selected: d == delim,
        })
        .collect();
    let preview = plan.rows.iter().take(PREVIEW_ROWS).map(|r| row_view(&t, r)).collect();
    let (skipped, skipped_more) = skipped_views(&t, &plan);
    Ok(HtmlTemplate(ImportMapTemplate {
        data,
        file_note,
        delimiter_options,
        columns,
        error,
        counts: counts(&t, "import-counts", plan.contacts(), plan.new_companies.len(), plan.skipped().count()),
        contacts: plan.contacts(),
        can_run: plan.contacts() + plan.new_companies.len() + plan.unsubscribe.len() > 0,
        consent,
        today: crate::consent::today().to_string(),
        max_source: MAX_CONSENT_SOURCE,
        consent_counts: consent_counts(&t, "import-consent-counts", agreed, unsubscribed, plan.unsubscribe.len()),
        consent_unread: if plan.unread_consent.is_empty() {
            String::new()
        } else {
            t.t_var("import-consent-unread", "values", plan.unread_consent.join(", "))
        },
        preview,
        rows_total: plan.rows.len(),
        skipped,
        skipped_more,
        tr: t,
    })
    .into_response())
}
