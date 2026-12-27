//! Web UI: a bank CSV before it is imported (plan bank-matching.md,
//! M2): what each column is, and how the rows were understood. As in
//! the contact import, the text travels in the form, so the server
//! keeps nothing until the import runs.

use std::collections::{HashMap, HashSet};

use tiny_core::csv::{decode, delimiter_from_key, delimiter_key, DELIMITERS};

use super::*;
use crate::bank::csv::{self, DateOrder, Field, Read, Sheet};
use crate::bank::{self, Presence, Take};

/// The text re-sent as a form: URL encoding can triple it.
pub(super) const CSV_BODY_LIMIT: usize = csv::MAX_FILE_BYTES * 4;
/// Rows shown to check how the file was read.
const PREVIEWED: usize = 20;
/// Row numbers named when they can't be read.
const NAMED_ROWS: usize = 10;

pub(super) struct CsvColumn {
    index: usize,
    header: String,
    sample: String,
    options: Vec<SelectOption>,
}

pub(super) struct CsvRow {
    row: usize,
    date: String,
    amount: String,
    payer: String,
    iban: String,
    purpose: String,
    known: bool,
}

#[derive(Template)]
#[template(path = "bank_csv.html")]
pub(super) struct BankCsvTemplate {
    tr: Tr,
    /// The file's text. Browsers drop a line break right after
    /// `<textarea>`, so the template puts one of its own there.
    data: String,
    delimiters: Vec<SelectOption>,
    columns: Vec<CsvColumn>,
    /// Empty unless the dates can be read two ways.
    date_orders: Vec<SelectOption>,
    /// The columns come from an earlier import.
    remembered: bool,
    error: String,
    counts: Vec<String>,
    unreadable: String,
    warning: String,
    rows: Vec<CsvRow>,
    more: String,
    /// Probably there already; imported only when ticked.
    similar: Vec<CsvRow>,
}

/// The form as sent.
#[derive(Default)]
struct CsvForm {
    data: String,
    delimiter: char,
    fields: HashMap<usize, Field>,
    order: Option<DateOrder>,
    take: HashSet<usize>,
}

impl CsvForm {
    fn new(pairs: Vec<(String, String)>) -> CsvForm {
        let mut form = CsvForm { delimiter: ',', ..CsvForm::default() };
        for (k, v) in pairs {
            match k.as_str() {
                "data" => form.data = v,
                "delimiter" => form.delimiter = delimiter_from_key(&v),
                "date_order" => form.order = DateOrder::parse(&v),
                "take" => form.take.extend(v.parse::<usize>().ok()),
                _ => {
                    if let Some(i) = k.strip_prefix("col_").and_then(|i| i.parse().ok()) {
                        form.fields.insert(i, Field::parse(&v).unwrap_or(Field::Ignore));
                    }
                }
            }
        }
        form
    }
}

/// A file with its columns and date order settled as far as they are.
struct Opened {
    sheet: Sheet,
    fields: Vec<Field>,
    /// A person has to say the date order.
    asks_order: bool,
    order: Option<DateOrder>,
    remembered: bool,
}

/// Cut the text and find the columns: as sent, as remembered for this
/// header, or guessed. Another delimiter gives other columns, so the
/// sent ones only count while their number fits.
async fn open(state: &AppState, form: &CsvForm) -> AppResult<Opened> {
    let sheet = Sheet::open(&form.data, form.delimiter);
    let n = sheet.headers.len();
    let sent = (form.fields.len() == n).then(|| (0..n).map(|i| form.fields.get(&i).copied().unwrap_or(Field::Ignore)).collect());
    let stored = bank::csv_format(&state.pool, &sheet).await?;
    let remembered = sent.is_none() && stored.is_some();
    let stored_order = stored.as_ref().and_then(|s| s.1);
    let fields: Vec<Field> = sent.or(stored.map(|s| s.0)).unwrap_or_else(|| csv::guess(&sheet));
    let found = csv::date_order(&sheet, &fields);
    let asks_order = found.is_err();
    let order = found.ok().or(form.order).or(stored_order);
    Ok(Opened { sheet, fields, asks_order, order, remembered })
}

impl Opened {
    fn read(&self) -> Result<Read, ValidationError> {
        csv::check(&self.fields)?;
        let order = self.order.ok_or_else(|| ValidationError::new("bank-csv-date-order"))?;
        let read = csv::read(&self.sheet, &self.fields, order)?;
        if read.statement.entries.is_empty() && read.statement.pending == 0 {
            return Err(ValidationError::new("bank-csv-no-rows"));
        }
        Ok(read)
    }
}

fn field_label(tr: &Tr, f: Field) -> String {
    tr.t(&format!("bank-field-{}", f.key()))
}

fn error_text(tr: &Tr, e: ValidationError) -> String {
    let args: Vec<(String, String)> = e
        .args
        .into_iter()
        .map(|(k, v)| match Field::parse(&v) {
            Some(f) if k == "field" => (k, field_label(tr, f)),
            _ => (k, v),
        })
        .collect();
    tr.t_code(e.code, &args)
}

/// `to_books`: outgoing payments go on to tiny-books.
async fn render(state: &AppState, headers: &HeaderMap, form: CsvForm, to_books: bool) -> AppResult<Response> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let opened = open(state, &form).await?;
    let sample = |i: usize| {
        let cell = opened.sheet.rows.iter().filter_map(|(_, r)| r.get(i)).map(|c| c.trim()).find(|c| !c.is_empty());
        cell.unwrap_or("").chars().take(60).collect()
    };
    let columns = opened
        .sheet
        .headers
        .iter()
        .enumerate()
        .map(|(i, h)| CsvColumn {
            index: i,
            header: if h.is_empty() { tr.t_var("bank-csv-column-unnamed", "n", i as i64 + 1) } else { h.clone() },
            sample: sample(i),
            options: Field::ALL
                .into_iter()
                .map(|f| SelectOption { value: f.key().into(), label: field_label(&tr, f), selected: opened.fields.get(i) == Some(&f) })
                .collect(),
        })
        .collect();
    let mut page = BankCsvTemplate {
        delimiters: DELIMITERS
            .into_iter()
            .map(|d| SelectOption {
                value: delimiter_key(d).into(),
                label: tr.t(&format!("bank-csv-delimiter-{}", delimiter_key(d))),
                selected: d == form.delimiter,
            })
            .collect(),
        columns,
        date_orders: [DateOrder::DayFirst, DateOrder::MonthFirst]
            .into_iter()
            .filter(|_| opened.asks_order)
            .map(|o| SelectOption {
                value: o.key().into(),
                label: tr.t(&format!("bank-csv-order-{}", o.key().replace('_', "-"))),
                selected: opened.order == Some(o),
            })
            .collect(),
        remembered: opened.remembered,
        data: form.data,
        error: String::new(),
        counts: Vec::new(),
        unreadable: String::new(),
        warning: String::new(),
        rows: Vec::new(),
        more: String::new(),
        similar: Vec::new(),
        tr,
    };
    let read = match opened.read() {
        Ok(read) => read,
        Err(e) => {
            page.error = error_text(&page.tr, e);
            return Ok(HtmlTemplate(page).into_response());
        }
    };
    let presence = bank::preview(&state.pool, &read.statement).await?;
    let count = |p: Option<Presence>| presence.iter().filter(|q| **q == p).count() as i64;
    // `None` is outgoing, and refunds are the outgoing ones that stay.
    let refunds = read.statement.entries.iter().zip(&presence).filter(|(e, p)| e.amount_cents < 0 && **p == Some(Presence::New)).count();
    let refunds = refunds as i64;
    page.counts.push(page.tr.t_var("bank-csv-new", "count", count(Some(Presence::New)) - refunds));
    for (key, n) in [
        ("bank-csv-refunds", refunds),
        ("bank-imported-known", count(Some(Presence::Known))),
        (if to_books { "bank-csv-outgoing-books" } else { "bank-csv-outgoing" }, count(None)),
        ("bank-imported-pending", read.statement.pending as i64),
    ] {
        if n > 0 {
            page.counts.push(page.tr.t_var(key, "count", n));
        }
    }
    if !read.unreadable.is_empty() {
        let mut rows = read.unreadable.iter().take(NAMED_ROWS).map(usize::to_string).collect::<Vec<_>>().join(", ");
        if read.unreadable.len() > NAMED_ROWS {
            rows.push_str(", …");
        }
        page.unreadable = page.tr.t_var("bank-csv-unreadable", "rows", rows);
    }
    let own = db::get_seller(&state.pool).await?.iban;
    if bank::is_other_account(&own, &read.statement.account) {
        page.warning = page.tr.t("bank-csv-other-account");
    }
    let mut incoming = 0;
    for ((e, row), presence) in read.statement.entries.iter().zip(&read.rows).zip(presence) {
        let Some(presence) = presence else { continue };
        let view = CsvRow {
            row: *row,
            date: fmt.date(&e.booked_on.to_string()),
            amount: fmt.money(e.amount_cents, &e.currency),
            payer: e.name.clone(),
            iban: e.iban.clone(),
            purpose: e.purpose.clone(),
            known: presence == Presence::Known,
        };
        if presence == Presence::Similar {
            page.similar.push(view);
            continue;
        }
        incoming += 1;
        if page.rows.len() < PREVIEWED {
            page.rows.push(view);
        }
    }
    if incoming > PREVIEWED {
        page.more = page.tr.t_var("bank-csv-more", "count", (incoming - PREVIEWED) as i64);
    }
    Ok(HtmlTemplate(page).into_response())
}

/// The first look at an uploaded file.
pub(super) async fn bank_csv_page(state: &AppState, headers: &HeaderMap, bytes: &[u8], to_books: bool) -> AppResult<Response> {
    let (data, _) = decode(bytes);
    let delimiter = csv::detect_delimiter(&data);
    render(state, headers, CsvForm { data, delimiter, ..CsvForm::default() }, to_books).await
}

pub(super) async fn bank_csv_preview_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let to_books = bank::books::ready(&state, &caller, &headers).await;
    render(&state, &headers, CsvForm::new(pairs), to_books).await
}

pub(super) async fn bank_csv_import_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let books = bank::books::of(&state, &caller, &headers);
    let form = CsvForm::new(pairs);
    let opened = open(&state, &form).await?;
    // The page finds the same error again and shows it.
    let Ok(read) = opened.read() else {
        let to_books = bank::books::ready(&state, &caller, &headers).await;
        return render(&state, &headers, form, to_books).await;
    };
    let take = Take::These(read.rows.iter().enumerate().filter(|(_, row)| form.take.contains(row)).map(|(i, _)| i).collect());
    let imported = bank::store(&state.pool, &[read.statement], "csv", &take, &by).await.map_err(AppError::from)?;
    let said = opened.order.filter(|_| opened.asks_order);
    bank::remember_csv_format(&state.pool, &opened.sheet, &opened.fields, said, &by).await?;
    let done = bank::books::pass_on(&state, books, imported, &take).await;
    // What was left out was on the page with a box to tick.
    Ok(super::bank::imported(&BankImport { similar: 0, ..done }))
}
