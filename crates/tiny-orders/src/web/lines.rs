//! Web UI: the line editor and the read-only lines, shared by invoices
//! (ADR 39) and quotes (ADR 64): rows as text, reading the form, prices
//! from rates, recipient pickers and number formats. The templates are
//! `_lines_editor.html`, `_lines_table.html` and `_recipient_fields.html`.

use super::*;
use tiny_core::i18n::Locale;

/// Empty rows the editor shows below the lines, and adds on "More lines".
pub(super) const BLANK_ROWS: usize = 2;
pub(super) const MORE_ROWS: usize = 3;

/// One editor row, as text (what the form sent or what is stored).
#[derive(Clone, Default)]
pub(super) struct RowForm {
    pub(super) index: usize,
    pub(super) text: String,
    pub(super) quantity: String,
    pub(super) unit: String,
    pub(super) price: String,
    pub(super) tax: String,
    pub(super) reason: String,
    pub(super) source_kind: String,
    pub(super) source_ids: String,
    /// Where to see the receipt it bills (ADR 102), or "".
    pub(super) receipt_url: String,
    pub(super) net: String,
    /// The service type's id, or "" (plan B24).
    pub(super) service: String,
    /// Exempt lines show the field for their reason.
    pub(super) needs_reason: bool,
    pub(super) unit_options: Vec<SelectOption>,
    pub(super) tax_options: Vec<SelectOption>,
}

impl RowForm {
    pub(super) fn is_blank(&self) -> bool {
        self.text.trim().is_empty() && self.price.trim().is_empty() && self.service.is_empty()
    }
}

/// A line of the read-only view.
pub(super) struct LineView {
    pub(super) position: i64,
    pub(super) text: String,
    pub(super) quantity: String,
    pub(super) unit: String,
    pub(super) price: String,
    pub(super) tax: String,
    pub(super) reason: String,
    pub(super) receipt_url: String,
    pub(super) net: String,
}

/// The page of the receipt a line came from; "" while tiny-books is off.
fn receipt_url(source_kind: &str, source_ids: &str) -> String {
    let id = (source_kind == RECEIPT_SOURCE).then_some(source_ids).and_then(|s| s.parse::<i64>().ok());
    let books = || tiny_core::config::visible_apps().into_iter().find(|a| a.id == "books");
    id.and_then(|id| books().map(|a| format!("{}/receipts/{id}", a.public_url))).unwrap_or_default()
}

pub(super) struct GroupView {
    pub(super) label: String,
    pub(super) net: String,
    pub(super) tax: String,
}

// ---- Number formats ----

fn decimal_sep(fmt: &Fmt) -> char {
    if fmt.locale == Locale::De {
        ','
    } else {
        '.'
    }
}

/// Thousandths as a short decimal: 2500 → `2.5` (de `2,5`).
pub(super) fn format_quantity(milli: i64, fmt: &Fmt) -> String {
    let whole = milli / 1000;
    let frac = (milli % 1000).abs();
    if frac == 0 {
        return whole.to_string();
    }
    let digits = format!("{frac:03}");
    format!("{whole}{}{}", decimal_sep(fmt), digits.trim_end_matches('0'))
}

/// A quantity in thousandths: digits with `.` or `,` and up to three
/// decimals, more than zero.
fn parse_quantity(input: &str) -> Option<i64> {
    let s = input.trim();
    let (whole, frac) = s.split_once(['.', ',']).unwrap_or((s, ""));
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) || (s.len() > whole.len() && frac.is_empty()) {
        return None;
    }
    let w: i64 = whole.parse().ok()?;
    let f: i64 = format!("{frac:0<3}").parse().ok()?;
    w.checked_mul(1000)?.checked_add(f)
}

/// Cents for an input field, in the request's decimal separator.
pub(super) fn price_input(cents: i64, fmt: &Fmt) -> String {
    let s = tiny_core::money::format_decimal(cents);
    if decimal_sep(fmt) == ',' {
        s.replace('.', ",")
    } else {
        s
    }
}

fn rate_label(rate_bp: i64, fmt: &Fmt) -> String {
    let whole = rate_bp / 100;
    let frac = rate_bp % 100;
    if frac == 0 {
        format!("{whole} %")
    } else {
        let digits = format!("{frac:02}");
        format!("{whole}{}{} %", decimal_sep(fmt), digits.trim_end_matches('0'))
    }
}

/// `19 %`, `0 % (exempt)` and the like for a line or group.
fn tax_label(category: &str, rate_bp: i64, fmt: &Fmt, tr: &Tr) -> String {
    if category == "S" {
        rate_label(rate_bp, fmt)
    } else {
        format!("{} ({})", rate_label(rate_bp, fmt), tr.t_enum("tax-category", category))
    }
}

// ---- Rows ----

fn row_options(row: &mut RowForm, tr: &Tr) {
    row.needs_reason = row.tax == "exempt" || !row.reason.trim().is_empty();
    let units: Vec<&str> = UNITS.iter().map(|(u, _)| *u).collect();
    row.unit_options = opts_enum(&units, &row.unit, tr, "unit");
    row.tax_options = opts_enum(LINE_TAXES, &row.tax, tr, "line-tax");
}

fn blank_row(index: usize, tr: &Tr) -> RowForm {
    let mut row = RowForm { index, unit: "h".into(), tax: "19".into(), ..Default::default() };
    row_options(&mut row, tr);
    row
}

/// Pad with blank rows and renumber, so the form has room to type.
pub(super) fn with_blank_rows(mut rows: Vec<RowForm>, blanks: usize, tr: &Tr) -> Vec<RowForm> {
    rows.retain(|r| !r.is_blank());
    let n = rows.len();
    rows.extend((0..blanks).map(|i| blank_row(n + i, tr)));
    for (i, r) in rows.iter_mut().enumerate() {
        r.index = i;
        row_options(r, tr);
    }
    rows
}

/// Stored lines as editor rows, without the blank ones.
pub(super) fn rows_of(lines: &[PricedLine], currency: &str, fmt: &Fmt) -> Vec<RowForm> {
    lines
        .iter()
        .map(|l| RowForm {
            text: l.text.clone(),
            quantity: format_quantity(l.quantity_milli, fmt),
            unit: l.unit.clone(),
            price: price_input(l.unit_price_cents, fmt),
            tax: line_tax_key(&l.tax_category, l.tax_rate_bp).to_string(),
            reason: l.exemption_reason.clone(),
            source_kind: l.source_kind.clone(),
            source_ids: l.source_ids.clone(),
            receipt_url: receipt_url(&l.source_kind, &l.source_ids),
            net: fmt.money(l.net_cents, currency),
            service: l.service_type_id.map(|s| s.to_string()).unwrap_or_default(),
            ..Default::default()
        })
        .collect()
}

pub(super) fn field<'a>(form: &'a [(String, String)], name: &str) -> &'a str {
    form.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str()).unwrap_or("")
}

/// The form's `l{i}_*` rows, without those ticked for removal.
pub(super) fn read_rows(form: &[(String, String)], tr: &Tr) -> Vec<RowForm> {
    let mut indices: Vec<usize> = form.iter().filter_map(|(k, _)| k.strip_prefix('l')?.split_once('_')?.0.parse().ok()).collect();
    indices.sort_unstable();
    indices.dedup();
    indices
        .into_iter()
        .filter(|i| field(form, &format!("l{i}_remove")).is_empty())
        .map(|i| {
            let f = |name: &str| field(form, &format!("l{i}_{name}")).to_string();
            let mut row = RowForm {
                index: i,
                text: f("text"),
                quantity: f("quantity"),
                unit: f("unit"),
                price: f("price"),
                tax: f("tax"),
                reason: f("reason"),
                source_kind: f("source_kind"),
                source_ids: f("source_ids"),
                service: f("service").trim().to_string(),
                ..Default::default()
            };
            if row.tax.is_empty() {
                row.tax = "19".into();
            }
            row.receipt_url = receipt_url(&row.source_kind, &row.source_ids);
            row_options(&mut row, tr);
            row
        })
        .collect()
}

/// The lines the rows describe, or the first problem (localized).
pub(super) fn line_inputs(rows: &[RowForm], tr: &Tr) -> Result<Vec<LineInput>, String> {
    let mut lines = Vec::new();
    for (n, row) in rows.iter().filter(|r| !r.is_blank()).enumerate() {
        let quantity_milli = parse_quantity(&row.quantity)
            .ok_or_else(|| tr.t_code("line-quantity-invalid", &[("line".to_string(), (n + 1).to_string())]))?;
        let unit_price_cents = tiny_core::money::parse_decimal(&row.price).map_err(|e| tr.t_code(e.code, &e.args))?;
        lines.push(LineInput {
            text: row.text.clone(),
            quantity_milli,
            unit: row.unit.clone(),
            unit_price_cents,
            tax: row.tax.clone(),
            exemption_reason: row.reason.clone(),
            source_kind: row.source_kind.clone(),
            source_ids: row.source_ids.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
            service_type_id: row.service.parse().ok(),
            rate_id: None,
        });
    }
    Ok(lines)
}

// ---- Read-only view ----

pub(super) fn line_views(lines: &[PricedLine], currency: &str, fmt: &Fmt, tr: &Tr) -> Vec<LineView> {
    lines
        .iter()
        .map(|l| LineView {
            position: l.position,
            text: l.text.clone(),
            quantity: format_quantity(l.quantity_milli, fmt),
            unit: tr.t_enum("unit-short", &l.unit),
            price: fmt.money(l.unit_price_cents, currency),
            tax: tax_label(&l.tax_category, l.tax_rate_bp, fmt, tr),
            reason: l.exemption_reason.clone(),
            receipt_url: receipt_url(&l.source_kind, &l.source_ids),
            net: fmt.money(l.net_cents, currency),
        })
        .collect()
}

pub(super) fn group_views(t: &Totals, currency: &str, fmt: &Fmt, tr: &Tr) -> Vec<GroupView> {
    t.groups
        .iter()
        .map(|g| GroupView {
            label: tax_label(&g.category, g.rate_bp, fmt, tr),
            net: fmt.money(g.net_cents, currency),
            tax: fmt.money(g.tax_cents, currency),
        })
        .collect()
}

/// An address block: the non-empty lines, in order.
fn address(parts: &[String]) -> Vec<String> {
    parts.iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

pub(super) fn seller_lines(s: &Seller, tr: &Tr) -> Vec<String> {
    // A quote needs neither, so both can be empty.
    let tax = if s.vat_id.is_empty() && s.tax_number.is_empty() {
        String::new()
    } else if s.vat_id.is_empty() {
        format!("{} {}", tr.t("seller-tax-number"), s.tax_number)
    } else {
        format!("{} {}", tr.t("field-vat-id"), s.vat_id)
    };
    address(&[s.name.clone(), s.street.clone(), format!("{} {}", s.postcode, s.city), s.country.clone(), tax, s.email.clone()])
}

pub(super) fn buyer_lines(b: &Party, tr: &Tr) -> Vec<String> {
    let attention = if b.attention.is_empty() { String::new() } else { tr.t_var("invoice-attention", "name", b.attention.as_str()) };
    let vat = if b.vat_id.is_empty() { String::new() } else { format!("{} {}", tr.t("field-vat-id"), b.vat_id) };
    let reference =
        if b.buyer_reference.is_empty() { String::new() } else { format!("{} {}", tr.t("billing-reference"), b.buyer_reference) };
    address(&[
        b.name.clone(),
        attention,
        b.street.clone(),
        format!("{} {}", b.postcode, b.city),
        b.country.clone(),
        vat,
        reference,
        b.email.clone(),
    ])
}

// ---- Recipient, service types and rates ----

/// Company and contact pickers from tiny-crm. When it is down, the
/// current choice stays as `#id` so saving keeps it (ADR 5).
pub(super) async fn recipient_options(
    state: &AppState,
    company_id: &str,
    contact_id: &str,
    tr: &Tr,
) -> (Vec<SelectOption>, Vec<SelectOption>, bool) {
    let none = |selected: bool| SelectOption { value: String::new(), label: tr.t("invoice-recipient-none"), selected };
    let mut companies = vec![none(company_id.is_empty())];
    let mut contacts = vec![none(contact_id.is_empty())];
    let (cs, ps) = (state.crm.companies().await, state.crm.contacts().await);
    let down = cs.is_err() || ps.is_err();
    match cs {
        Ok(list) => companies.extend(list.into_iter().map(|c| SelectOption {
            selected: c.id.to_string() == company_id,
            value: c.id.to_string(),
            label: c.name,
        })),
        Err(_) if !company_id.is_empty() => {
            companies.push(SelectOption { value: company_id.into(), label: format!("#{company_id}"), selected: true })
        }
        Err(_) => {}
    }
    match ps {
        Ok(list) => contacts.extend(list.into_iter().map(|c| SelectOption {
            selected: c.id.to_string() == contact_id,
            value: c.id.to_string(),
            label: match c.company_name {
                Some(company) => format!("{} · {company}", c.name),
                None => c.name,
            },
        })),
        Err(_) if !contact_id.is_empty() => {
            contacts.push(SelectOption { value: contact_id.into(), label: format!("#{contact_id}"), selected: true })
        }
        Err(_) => {}
    }
    (companies, contacts, down)
}

/// The service types a line can pick: the active ones, and an archived
/// one a line still has. "None" first; empty without service types.
pub(super) async fn service_options(state: &AppState, rows: &[RowForm], tr: &Tr) -> AppResult<Vec<SelectOption>> {
    let services = crate::rates::service_types(&state.pool).await?;
    let used = |id: i64| rows.iter().any(|r| r.service == id.to_string());
    let mut options: Vec<SelectOption> = services
        .iter()
        .filter(|s| !s.archived || used(s.id))
        .map(|s| SelectOption { value: s.id.to_string(), label: s.name.clone(), selected: false })
        .collect();
    if !options.is_empty() {
        options.insert(0, SelectOption { value: String::new(), label: tr.t("invoice-service-none"), selected: false });
    }
    Ok(options)
}

/// Lines with a service type and no price get the rate's price, the
/// service type's unit, and its name when they have no text (plan B24).
/// `Ok(Err(message))` when no rate applies to such a line.
pub(super) async fn price_from_rates(
    state: &AppState,
    company: Option<i64>,
    currency: &str,
    service_to: Option<&str>,
    rows: &mut [RowForm],
    fmt: &Fmt,
    tr: &Tr,
) -> AppResult<Result<(), String>> {
    if rows.iter().all(|r| r.service.is_empty() || !r.price.trim().is_empty()) {
        return Ok(Ok(()));
    }
    let services = crate::rates::service_types(&state.pool).await?;
    for (n, row) in rows.iter_mut().filter(|r| !r.is_blank()).enumerate() {
        let Ok(service_id) = row.service.parse::<i64>() else { continue };
        if !row.price.trim().is_empty() {
            continue;
        }
        let Some(service) = services.iter().find(|s| s.id == service_id) else { continue };
        let Some(rate) = crate::rates::rate_for_line(&state.pool, company, currency, service_to, service_id).await? else {
            let day = service_to.map(|d| fmt.date(d)).unwrap_or_else(|| fmt.date(&crate::clock::today().to_string()));
            let args = [("line".to_string(), (n + 1).to_string()), ("service".to_string(), service.name.clone()), ("day".to_string(), day)];
            return Ok(Err(tr.t_code("rate-missing", &args)));
        };
        row.price = price_input(rate.amount_cents, fmt);
        row.unit = service.unit.clone();
        if row.text.trim().is_empty() {
            row.text = service.name.clone();
        }
        if row.quantity.trim().is_empty() {
            row.quantity = "1".into();
        }
    }
    Ok(Ok(()))
}

pub(super) fn opt_id(s: &str) -> Result<Option<i64>, ValidationError> {
    if s.is_empty() {
        return Ok(None);
    }
    s.parse().map(Some).map_err(|_| ValidationError::new("invoice-recipient-required"))
}

pub(super) fn opt_date(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantities_round_trip_in_both_locales() {
        let en = Fmt::with_tz(Locale::En, jiff::tz::TimeZone::UTC);
        let de = Fmt::with_tz(Locale::De, jiff::tz::TimeZone::UTC);
        assert_eq!(format_quantity(2500, &en), "2.5");
        assert_eq!(format_quantity(2500, &de), "2,5");
        assert_eq!(format_quantity(3000, &de), "3");
        assert_eq!(format_quantity(1125, &en), "1.125");
        for s in ["2.5", "2,5", "1.125", "3", "0,25"] {
            let m = parse_quantity(s).unwrap();
            assert_eq!(parse_quantity(&format_quantity(m, &de)), Some(m), "{s}");
        }
        for bad in ["", "1.2345", "1.", "-1", "1e3", "1 000"] {
            assert_eq!(parse_quantity(bad), None, "{bad}");
        }
        assert_eq!(rate_label(1900, &de), "19 %");
        assert_eq!(rate_label(750, &de), "7,5 %");
        assert_eq!(rate_label(725, &en), "7.25 %");
    }
}
