//! Contract tests: `validate()` rules are the single source of truth
//! applied by every interface (REST, web, MCP) — ADR 4.

use tiny_orders_api::*;

fn valid_external_order() -> ExternalOrder {
    ExternalOrder {
        external_id: "ext-1".to_string(),
        customer_email: "jane@acme.example".to_string(),
        status: "completed".to_string(),
        total_cents: 12000,
        currency: "USD".to_string(),
        ordered_at: "2026-01-15T10:30:00Z".to_string(),
        lines: vec![ExternalLine { sku: "WIDGET".to_string(), name: "Widget".to_string(), quantity: 2, unit_price_cents: 6000 }],
    }
}

#[test]
fn external_order_valid() {
    assert!(valid_external_order().validate().is_ok());
}

#[test]
fn external_order_rejects_empty_external_id() {
    let mut o = valid_external_order();
    o.external_id = "  ".to_string();
    assert!(o.validate().is_err());
}

#[test]
fn external_order_rejects_bad_email() {
    let mut o = valid_external_order();
    o.customer_email = "not-an-email".to_string();
    assert!(o.validate().is_err());
}

#[test]
fn external_order_rejects_unknown_status() {
    let mut o = valid_external_order();
    o.status = "shipped".to_string();
    assert!(o.validate().is_err());
}

#[test]
fn external_order_rejects_negative_total() {
    let mut o = valid_external_order();
    o.total_cents = -1;
    assert!(o.validate().is_err());
}

#[test]
fn external_order_rejects_bad_lines() {
    let mut o = valid_external_order();
    o.lines[0].quantity = 0;
    assert!(o.validate().is_err());
    let mut o = valid_external_order();
    o.lines[0].name = "".to_string();
    assert!(o.validate().is_err());
}

#[test]
fn create_invoice_defaults_are_valid() {
    let input = CreateInvoice { order_id: Some(1), status: "draft".to_string(), ..Default::default() };
    assert!(input.validate().is_ok());
    let input = CreateInvoice { crm_company_id: Some(4), status: "draft".to_string(), ..Default::default() };
    assert!(input.validate().is_ok(), "no order: a recipient is enough");
}

#[test]
fn create_invoice_rejects_bad_fields() {
    let mut input = CreateInvoice { order_id: Some(1), amount_cents: Some(-5), status: "draft".to_string(), ..Default::default() };
    assert!(input.validate().is_err());
    input.amount_cents = Some(100);
    input.status = "paid-ish".to_string();
    assert!(input.validate().is_err());
    input.status = "sent".to_string();
    input.due_date = Some("2026-13-01".to_string());
    assert!(input.validate().is_err());
    input.due_date = Some("2026-02-30".to_string());
    assert!(input.validate().is_err(), "no 30 February");
    input.due_date = Some("2026-02-28".to_string());
    assert!(input.validate().is_ok());
    input.currency = Some("euro".to_string());
    assert_eq!(input.validate().unwrap_err().code, "currency-invalid");
    let nobody = CreateInvoice { status: "draft".to_string(), ..Default::default() };
    assert_eq!(nobody.validate().unwrap_err().code, "invoice-recipient-required");
}

#[test]
fn list_orders_params_reject_unknown_status() {
    let mut params = ListOrdersParams::default();
    assert!(params.validate().is_ok());
    params.status = Some("completed".to_string());
    assert!(params.validate().is_ok());
    params.status = Some("shipped".to_string());
    assert!(params.validate().is_err());
}

fn invoice(status: &str) -> Invoice {
    Invoice {
        id: 7,
        order_id: Some(1),
        number: (status != "draft").then(|| "RE-2026-0001".to_string()),
        status: status.to_string(),
        crm_company_id: None,
        crm_contact_id: Some(3),
        currency: "EUR".to_string(),
        tax_case: "standard".to_string(),
        service_from: None,
        service_to: None,
        note: String::new(),
        net_cents: 100,
        tax_cents: 19,
        amount_cents: 119,
        issued_at: (status != "draft").then(|| "2026-01-01".to_string()),
        due_date: "2026-01-31".to_string(),
        snapshot: None,
        created_at: "2026-01-01T00:00:00Z".to_string(),
        kind: "invoice".into(),
        corrects_id: None,
        recurring_id: None,
        quote_id: None,
    }
}

#[test]
fn invoice_delete_policy_only_drafts() {
    assert!(invoice("draft").validate_delete().is_ok());
    for status in ["sent", "paid", "cancelled"] {
        let err = invoice(status).validate_delete().expect_err("issued invoice must not be deletable");
        assert_eq!(err.code, "invoice-delete-not-draft");
        assert!(err.args.iter().any(|(k, v)| k == "status" && v == status), "args carry the current status: {:?}", err.args);
    }
}

#[test]
fn invoice_status_transitions_and_issued_content_is_locked() {
    let sent = invoice("sent");
    assert!(sent.validate_status("paid").is_ok());
    assert!(sent.validate_status("cancelled").is_ok());
    // No way back to draft (which would make it deletable).
    assert!(sent.validate_status("draft").is_err());
    assert_eq!(sent.validate_edit().unwrap_err().code, "invoice-issued-locked");
    let paid = invoice("paid");
    assert!(paid.validate_status("draft").is_err());
    // A paid invoice is cancelled by a credit note (plan B11, B21).
    assert!(paid.validate_status("cancelled").is_ok());
    assert!(invoice("cancelled").validate_status("paid").is_err());
    // Credit notes only get issued.
    let mut credit = invoice("sent");
    credit.kind = "credit_note".into();
    assert_eq!(credit.validate_status("cancelled").unwrap_err().code, "credit-note-status-fixed");
    // Drafts are edited freely; sending them is issuing.
    let draft = invoice("draft");
    assert!(draft.validate_edit().is_ok());
    assert_eq!(draft.validate_status("sent").unwrap_err().code, "invoice-issue-required");
    assert!(draft.validate_status("cancelled").is_ok());
    assert!(draft.validate_status("paid").is_err(), "issue before paying");
    assert_eq!(draft.display_number(), "#7");
}

#[test]
fn issuing_needs_recipient_lines_period_and_reasons() {
    let line = |category: &str, reason: &str| InvoiceLine {
        id: 1,
        invoice_id: 7,
        position: 1,
        text: "Work".into(),
        quantity_milli: 1000,
        unit: "h".into(),
        unit_price_cents: 100,
        tax_category: category.into(),
        tax_rate_bp: 0,
        exemption_reason: reason.into(),
        source_kind: String::new(),
        source_ids: String::new(),
        net_cents: 100,
        service_type_id: None,
        rate_id: None,
    };
    let mut inv = invoice("draft");
    assert_eq!(check_issue(&inv, &[line("S", "")]).unwrap_err().code, "invoice-service-period-required");
    inv.service_from = Some("2026-01-01".into());
    inv.service_to = Some("2026-01-31".into());
    assert!(check_issue(&inv, &[line("S", "")]).is_ok());
    assert_eq!(check_issue(&inv, &[]).unwrap_err().code, "invoice-lines-required");
    assert_eq!(check_issue(&inv, &[line("E", "")]).unwrap_err().code, "line-exemption-reason-required");
    assert!(check_issue(&inv, &[line("E", "§ 4 Nr. 21 UStG")]).is_ok());
    inv.tax_case = "small_business".into();
    assert!(check_issue(&inv, &[line("E", "")]).is_ok(), "§ 19 needs no reason per line");
    inv.crm_contact_id = None;
    assert_eq!(check_issue(&inv, &[line("S", "")]).unwrap_err().code, "invoice-recipient-required");
}

#[test]
fn new_invoices_start_as_draft_or_sent() {
    let input = |status: &str| CreateInvoice { order_id: Some(1), status: status.to_string(), ..Default::default() };
    assert!(input("draft").validate().is_ok());
    assert!(input("sent").validate().is_ok());
    assert!(input("paid").validate().is_err());
}

#[test]
fn email_plausibility() {
    for ok in ["a@example.com", "first.last+tag@sub.example.co.uk", "x@b.de"] {
        assert!(is_plausible_email(ok), "{ok}");
    }
    for bad in ["", "a", "@example.com", "a@", "a@b", "a@@b.com", "a b@c.de", "a@b..de", "a@-b.de", "<a@b.de>", "a@b.de,c@d.de"] {
        assert!(!is_plausible_email(bad), "{bad}");
    }
}

/// Dates are checked against the real calendar: no 30 February, and
/// 29 February only in leap years (2000 yes, 1900 and 2100 no).
#[test]
fn dates_must_exist_in_the_calendar() {
    for ok in ["2027-01-31", "2027-02-28", "2028-02-29", "2000-02-29", "2027-04-30", "2027-12-31"] {
        assert!(is_valid_date(ok), "{ok} is a real date");
    }
    for bad in [
        "2027-02-30",
        "2027-02-29",
        "1900-02-29",
        "2100-02-29",
        "2027-04-31",
        "2027-06-31",
        "2027-09-31",
        "2027-11-31",
        "2027-00-10",
        "2027-13-01",
        "2027-01-00",
        "2027-01-32",
        "2027-1-01",
        "27-01-01",
        "2027-01-1",
        "2027/01/01",
        "+027-01-01",
        "",
    ] {
        assert!(!is_valid_date(bad), "{bad} is not a date");
    }
}
