//! Contract tests for the filtered-list params (ADR 16).

use tiny_crm_api::*;

#[test]
fn parse_ids_handles_lists() {
    assert_eq!(parse_ids(&None).unwrap(), None);
    assert_eq!(parse_ids(&Some(String::new())).unwrap(), None);
    assert_eq!(parse_ids(&Some("1,2,3".to_string())).unwrap(), Some(vec![1, 2, 3]));
    assert_eq!(parse_ids(&Some(" 4 , 5 ".to_string())).unwrap(), Some(vec![4, 5]));
    let err = parse_ids(&Some("1,abc".to_string())).unwrap_err();
    assert_eq!(err.code, "ids-invalid");
}

#[test]
fn list_params_validate() {
    let mut contacts = ListContactsParams::default();
    assert!(contacts.validate().is_ok());
    contacts.ids = Some("1,2".to_string());
    contacts.email = Some("a@b.c".to_string());
    assert!(contacts.validate().is_ok());
    contacts.ids = Some("nope".to_string());
    assert_eq!(contacts.validate().unwrap_err().code, "ids-invalid");

    let mut deals = ListDealsParams::default();
    assert!(deals.validate().is_ok());
    deals.ids = Some("7".to_string());
    assert!(deals.validate().is_ok());
    deals.ids = Some("1,x".to_string());
    assert_eq!(deals.validate().unwrap_err().code, "ids-invalid");
}

#[test]
fn parse_emails_enforces_the_lookup_limit() {
    assert_eq!(parse_emails(&None).unwrap(), None);
    let ok = parse_emails(&Some("A@B.C, X@Y.Z".to_string())).unwrap();
    assert_eq!(ok, Some(vec!["a@b.c".to_string(), "x@y.z".to_string()]));
    let too_many = (0..=MAX_EMAILS_PER_LOOKUP).map(|i| format!("u{i}@example.com")).collect::<Vec<_>>().join(",");
    let err = parse_emails(&Some(too_many)).unwrap_err();
    assert_eq!(err.code, "emails-limit");
    assert_eq!(err.args, vec![("max".to_string(), MAX_EMAILS_PER_LOOKUP.to_string())]);
}

#[test]
fn validate_returns_stable_codes() {
    let company = CreateCompany { name: "  ".to_string() };
    assert_eq!(company.validate().unwrap_err().code, "name-required");

    let contact = CreateContact {
        name: "Jane".to_string(),
        company_id: None,
        email: "not-an-email".to_string(),
        phone: String::new(),
        notes: String::new(),
    };
    let err = contact.validate().unwrap_err();
    assert_eq!(err.code, "email-invalid");
    assert_eq!(err.args, vec![("value".to_string(), "not-an-email".to_string())]);

    let deal =
        CreateDeal { title: "T".to_string(), contact_id: None, value_cents: 0, currency: "EU".to_string(), stage: "lead".to_string() };
    assert_eq!(deal.validate().unwrap_err().code, "currency-invalid");

    let deal =
        CreateDeal { title: "T".to_string(), contact_id: None, value_cents: 0, currency: "EUR".to_string(), stage: "nope".to_string() };
    let err = deal.validate().unwrap_err();
    assert_eq!(err.code, "stage-invalid");
    assert_eq!(err.args, vec![("allowed".to_string(), DEAL_STAGES.join(", "))]);

    // An omitted currency is valid: the CRM server fills in its default.
    let deal: CreateDeal = serde_json::from_str(r#"{"title":"T","contact_id":null}"#).unwrap();
    assert_eq!(deal.currency, "");
    assert!(deal.validate().is_ok());

    let ticket = CreateTicket { subject: "".to_string(), contact_id: None, priority: None, category_id: None };
    assert_eq!(ticket.validate().unwrap_err().code, "subject-required");

    let message = CreateMessage { ticket_id: 1, direction: "sideways".to_string(), body: "hi".to_string() };
    assert_eq!(message.validate().unwrap_err().code, "direction-invalid");

    let status = UpdateTicketStatus { status: "nope".to_string() };
    assert_eq!(status.validate().unwrap_err().code, "status-invalid");

    let both = LinkedTasksParams { contact_id: Some(1), deal_id: Some(2) };
    assert_eq!(both.validate().unwrap_err().code, "linked-task-exactly-one");
    let neither = LinkedTasksParams::default();
    assert_eq!(neither.validate().unwrap_err().code, "linked-task-required");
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
