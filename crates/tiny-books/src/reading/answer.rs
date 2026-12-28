//! From what a model wrote to what the form may suggest. The file comes
//! from anywhere and the model makes mistakes, so whatever doesn't look
//! like the field it is for is left out.

use jiff::civil::Date;
use jiff::ToSpan;
use serde_json::Value;
use tiny_books_api::*;

/// Shops round the tax per article, which adds up to a few cents.
const RATE_TOLERANCE_CENTS: i64 = 3;

/// `None`: nothing in it is of use.
pub fn suggestion(answer: &Value, today: Date, host: &str, pages: (usize, usize)) -> Option<ReadSuggestion> {
    let currency = text(&answer["currency"]).to_uppercase();
    let found = ReadSuggestion {
        supplier: text(&answer["supplier"]),
        receipt_date: Some(text(&answer["date"])).filter(|d| plausible(d, today)),
        currency: if currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase()) { currency } else { String::new() },
        total_cents: cents(&answer["total"]).filter(|c| *c != 0),
        taxes: answer["taxes"].as_array().into_iter().flatten().take(MAX_TAX_LINES).filter_map(tax).collect(),
        host: host.to_string(),
        pages_read: pages.0,
        pages_total: pages.1,
    };
    let empty = found.supplier.is_empty() && found.receipt_date.is_none() && found.total_cents.is_none() && found.taxes.is_empty();
    (!empty).then_some(found)
}

/// One line, without control characters, as long as a field takes.
fn text(value: &Value) -> String {
    let plain: String = value.as_str().unwrap_or_default().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let line: String = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TEXT).collect();
    if ["null", "none", "n/a"].contains(&line.to_lowercase().as_str()) {
        return String::new();
    }
    line
}

/// Neither ahead of today nor older than anyone has to keep receipts.
fn plausible(date: &str, today: Date) -> bool {
    let Ok(day) = date.parse::<Date>() else { return false };
    let tomorrow = today.saturating_add(1.day());
    check_date(date).is_ok() && day <= tomorrow && day >= today.saturating_sub(11.years())
}

/// Hundredths of a number: cents, or basis points of a rate in percent.
fn cents(value: &Value) -> Option<i64> {
    let hundredths = (value.as_f64()? * 100.0).round();
    (hundredths.abs() <= MAX_CENTS as f64).then_some(hundredths as i64)
}

fn tax(value: &Value) -> Option<TaxEntry> {
    let rate = cents(&value["rate"]).filter(|r| (0..=10_000).contains(r));
    let (net, tax, gross) = (cents(&value["net"]), cents(&value["tax"]), cents(&value["gross"]));
    // Two amounts give the third. Three that contradict each other leave
    // out the gross, and the person sees which two were printed.
    let (net, tax, gross) = match (net, tax, gross) {
        (Some(n), Some(t), Some(g)) => (Some(n), Some(t), Some(g).filter(|g| n + t == *g)),
        (Some(n), Some(t), None) => (Some(n), Some(t), Some(n + t)),
        (Some(n), None, Some(g)) => (Some(n), Some(g - n), Some(g)),
        (None, Some(t), Some(g)) => (Some(g - t), Some(t), Some(g)),
        some => some,
    };
    let fits = |r: &i64| match (net, tax) {
        (Some(n), Some(t)) => (t - tax_on_net(n, *r)).abs() <= RATE_TOLERANCE_CENTS,
        _ => true,
    };
    let entry = TaxEntry { rate_bp: rate.filter(fits), net_cents: net, tax_cents: tax, gross_cents: gross };
    (entry != TaxEntry::default()).then_some(entry)
}

/// The receipt as the form shows it: what was read, where nothing is typed
/// in yet. Also the names of the fields that were filled.
pub fn fill(r: &Receipt, read: &ReadSuggestion) -> (Receipt, Vec<&'static str>) {
    let (mut shown, mut filled) = (r.clone(), Vec::new());
    if r.supplier.is_empty() && !read.supplier.is_empty() {
        shown.supplier.clone_from(&read.supplier);
        filled.push("supplier");
    }
    if r.receipt_date.is_none() && read.receipt_date.is_some() {
        shown.receipt_date.clone_from(&read.receipt_date);
        filled.push("date");
    }
    // An amount someone typed is in the currency they saw next to it.
    if r.total_cents.is_none() && r.taxes.is_empty() {
        if !read.currency.is_empty() && read.currency != r.currency {
            shown.currency.clone_from(&read.currency);
            filled.push("currency");
        }
        if read.total_cents.is_some() {
            shown.total_cents = read.total_cents;
            filled.push("total");
        }
    }
    if r.taxes.is_empty() && !read.taxes.is_empty() {
        // With a gap the lines are only in the form, for a person to close.
        shown.taxes = complete(shown.total_cents, &read.taxes).map(|(_, lines)| lines).unwrap_or_default();
        filled.push("taxes");
    }
    (shown, filled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(answer: Value) -> Option<ReadSuggestion> {
        suggestion(&answer, "2026-12-28".parse().unwrap(), "api.example.com", (1, 1))
    }

    #[test]
    fn a_whole_receipt() {
        let got = read(json!({"supplier": " Paper\n Shop ", "number": "4711", "date": "2026-12-20", "total": 21.4, "currency": "eur",
            "taxes": [{"rate": 7, "net": 20.0, "tax": 1.4, "gross": null}]}))
        .unwrap();
        assert_eq!((got.supplier.as_str(), got.receipt_date.as_deref()), ("Paper Shop", Some("2026-12-20")));
        assert_eq!((got.currency.as_str(), got.total_cents), ("EUR", Some(2140)));
        let line = TaxEntry { rate_bp: Some(700), net_cents: Some(2000), tax_cents: Some(140), gross_cents: Some(2140) };
        assert_eq!(got.taxes, [line]);
        assert!(!serde_json::to_string(&got).unwrap().contains("4711"), "the number is never suggested");
    }

    /// From the test: 11 % read where the amounts say 19 %.
    #[test]
    fn a_rate_that_does_not_fit_is_left_out() {
        let rate = |rate: f64, net: f64, tax: f64| {
            read(json!({"taxes": [{"rate": rate, "net": net, "tax": tax, "gross": null}]})).unwrap().taxes[0].rate_bp
        };
        assert_eq!(rate(11.0, 85.87, 16.32), None);
        assert_eq!(rate(19.0, 85.87, 16.32), Some(1900));
        assert_eq!(rate(19.0, 85.87, 16.34), Some(1900), "rounded per article");
        assert_eq!(rate(190.0, 85.87, 16.32), None);
    }

    #[test]
    fn amounts_that_contradict_each_other() {
        let got = read(json!({"taxes": [{"rate": 19, "net": 100, "tax": 19, "gross": 191}]})).unwrap();
        assert_eq!(got.taxes[0], TaxEntry { rate_bp: Some(1900), net_cents: Some(10000), tax_cents: Some(1900), gross_cents: None });
    }

    #[test]
    fn nonsense_stays_out() {
        for none in [
            json!(null),
            json!([]),
            json!({}),
            json!({"supplier": "null", "date": "20.12.2026", "total": "12", "currency": "€", "taxes": {}}),
        ] {
            assert_eq!(read(none), None);
        }
        for date in ["2026-12-30", "2009-01-01", "2026-02-30", "26-12-01"] {
            assert_eq!(read(json!({"date": date})), None, "{date}");
        }
        assert_eq!(read(json!({"total": 1e300})), None);
        let long = read(json!({"supplier": "x".repeat(5000), "taxes": vec![json!({"rate": 19}); 50]})).unwrap();
        assert_eq!((long.supplier.len(), long.taxes.len()), (MAX_TEXT, MAX_TAX_LINES));
    }
}
