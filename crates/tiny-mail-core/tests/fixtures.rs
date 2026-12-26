//! Parsing, noise filter and threading against `.eml` fixtures from
//! English and German mail clients.

use tiny_mail_core::{classify, parse, thread, NoiseReason, ParsedMail};

fn load(name: &str) -> ParsedMail {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    parse(&raw).unwrap_or_else(|| panic!("{name} did not parse"))
}

const OWN: &[&str] = &["support@example.com"];

fn own() -> Vec<String> {
    OWN.iter().map(|s| s.to_string()).collect()
}

#[test]
fn new_english_mail() {
    let m = load("en_new.eml");
    assert_eq!(m.message_id.as_deref(), Some("first.1@mail.example.org"));
    let from = m.from.clone().unwrap();
    assert_eq!(from.email, "ann@example.org", "lowercased");
    assert_eq!(from.name.as_deref(), Some("Ann Example"));
    assert_eq!(m.subject, "Printer does not print");
    assert!(m.text.starts_with("Hello,\n\nthe printer"), "{:?}", m.text);
    assert_eq!(m.to[0].email, "support@example.com");
    assert_eq!(classify(&m, &own()), None);
    assert_eq!(thread::ticket_tag(&m.subject), None);
}

#[test]
fn english_reply_threads_and_strips_quotes() {
    let m = load("en_reply.eml");
    assert_eq!(m.in_reply_to, vec!["tiny.7.00ff@example.com"]);
    assert_eq!(m.references, vec!["first.1@mail.example.org", "tiny.7.00ff@example.com"]);
    assert_eq!(thread::ticket_tag(&m.subject), Some(7));
    assert_eq!(thread::strip_quotes(&m.text), "Thanks, that worked.");
    assert_eq!(classify(&m, &own()), None);
}

#[test]
fn german_html_only_mail_becomes_text() {
    let m = load("de_html.eml");
    let from = m.from.clone().unwrap();
    assert_eq!(from.name.as_deref(), Some("Jürgen Müller"));
    assert_eq!(m.subject, "AW: Rechnung für Dezember");
    assert!(m.text.contains("die Rechnung für Dezember fehlt."), "{:?}", m.text);
    assert!(m.text.contains("Viele Grüße"), "{:?}", m.text);
    assert!(!m.text.contains('<'), "no HTML left: {:?}", m.text);
}

#[test]
fn forward_as_attachment_names_the_original_sender() {
    let m = load("fwd_attached.eml");
    assert_eq!(m.from.as_ref().unwrap().email, "kim@example.com");
    let orig = m.forwarded_from.clone().expect("forwarded sender");
    assert_eq!(orig.email, "carla@customer.example");
    assert_eq!(orig.name.as_deref(), Some("Carla Customer"));
    assert_eq!(m.attachments, 0, "the forwarded message itself is not an attachment");
}

#[test]
fn inline_german_forward_names_the_original_sender() {
    let m = load("fwd_inline_de.eml");
    let orig = m.forwarded_from.clone().expect("forwarded sender");
    assert_eq!(orig.email, "dora@kunde.example");
    assert_eq!(orig.name.as_deref(), Some("Dora Kundin"));
}

#[test]
fn noise_is_recognised() {
    assert_eq!(classify(&load("auto_reply.eml"), &own()), Some(NoiseReason::AutoReply));
    assert_eq!(classify(&load("bounce.eml"), &own()), Some(NoiseReason::Bounce));
    assert_eq!(classify(&load("bulk.eml"), &own()), Some(NoiseReason::Bulk));
    // Our own address as sender: loop guard.
    let mut m = load("en_new.eml");
    m.from.as_mut().unwrap().email = "SUPPORT@example.com".to_lowercase();
    assert_eq!(classify(&m, &own()), Some(NoiseReason::OwnAddress));
}

#[test]
fn mail_without_message_id_parses() {
    let m = load("no_message_id.eml");
    assert_eq!(m.message_id, None);
    assert_eq!(m.from.unwrap().email, "bob@example.net");
}

#[test]
fn garbage_is_not_a_mail() {
    assert!(parse(b"").is_none());
}
