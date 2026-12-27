//! Threading helpers: the `[#123]` ticket tag, reply subjects, the
//! References chain, generated Message-IDs, and stripping quoted
//! history from replies.

use rand::Rng;

/// The ticket id from a `[#123]` tag in a subject (the last one wins:
/// `Re: [#1] Fwd: [#2]` is about ticket 2).
pub fn ticket_tag(subject: &str) -> Option<i64> {
    let mut found = None;
    let mut rest = subject;
    while let Some(start) = rest.find("[#") {
        let after = &rest[start + 2..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && after[digits.len()..].starts_with(']') {
            found = digits.parse().ok();
        }
        rest = after;
    }
    found
}

/// `Re: <subject> [#id]`: one `Re:` prefix, one tag.
pub fn reply_subject(subject: &str, ticket_id: i64) -> String {
    let base = strip_reply_prefixes(&remove_tag(subject, ticket_id));
    let base = if base.is_empty() { format!("#{ticket_id}") } else { base };
    format!("Re: {base} [#{ticket_id}]")
}

fn remove_tag(subject: &str, ticket_id: i64) -> String {
    subject.replace(&format!("[#{ticket_id}]"), "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drop leading `Re:`, `RE:`, `Aw:`, `AW:`, `Fwd:`, `WG:` … prefixes.
pub fn strip_reply_prefixes(subject: &str) -> String {
    let mut s = subject.trim();
    loop {
        let lower = s.to_ascii_lowercase();
        let Some(p) = ["re:", "aw:", "fwd:", "fw:", "wg:", "antw:"].iter().find(|p| lower.starts_with(**p)) else {
            return s.to_string();
        };
        s = s[p.len()..].trim_start();
    }
}

/// The References list for a reply: the parent's References plus the
/// parent's Message-ID, deduplicated, at most the last 20.
pub fn reply_references(parent_references: &[String], parent_id: Option<&str>) -> Vec<String> {
    let mut refs: Vec<String> = Vec::new();
    for r in parent_references.iter().map(String::as_str).chain(parent_id) {
        if !r.is_empty() && !refs.iter().any(|x| x == r) {
            refs.push(r.to_string());
        }
    }
    let skip = refs.len().saturating_sub(20);
    refs.split_off(skip)
}

/// A fresh Message-ID (without brackets) for a reply on `ticket_id`,
/// in the sending mailbox's domain.
pub fn new_message_id(ticket_id: i64, from_address: &str) -> String {
    let domain = from_address.rsplit('@').next().filter(|d| d.contains('.')).unwrap_or("tiny.local");
    let nonce: u64 = rand::thread_rng().gen();
    format!("tiny.{ticket_id}.{nonce:016x}@{domain}")
}

/// Cut quoted history from a reply: `>` lines and everything from an
/// attribution line ("On … wrote:", "Am … schrieb …:", Outlook's
/// "-----Original Message-----" / "From: … Sent: …") on. Returns the
/// full text if stripping would leave nothing.
pub fn strip_quotes(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if is_attribution(t) || is_attribution_split(t, lines.get(i + 1).map(|l| l.trim())) {
            break;
        }
        if t.starts_with('>') {
            i += 1;
            continue;
        }
        out.push(line);
        i += 1;
    }
    let result = out.join("\n").trim_end().to_string();
    // A signature delimiter that was only followed by quotes stays.
    if result.trim().is_empty() {
        text.trim_end().to_string()
    } else {
        result
    }
}

fn is_attribution(t: &str) -> bool {
    let lower = t.to_lowercase();
    if lower.starts_with("-----original message")
        || lower.starts_with("-----ursprüngliche nachricht")
        || lower.starts_with("________________________________")
    {
        return true;
    }
    // "On Mon, 1 Jan 2026 at 10:00, Ann <a@b> wrote:"
    if lower.starts_with("on ") && lower.ends_with("wrote:") {
        return true;
    }
    // "Am 01.01.2026 um 10:00 schrieb Ann <a@b>:"
    if lower.starts_with("am ") && lower.contains("schrieb") && lower.ends_with(':') {
        return true;
    }
    // Outlook header block: "From: …" followed by "Sent:" / "Gesendet:".
    false
}

/// Attribution wrapped over two lines ("On … Ann <a@b>" / "wrote:"),
/// or an Outlook header block ("From: …" + "Sent: …"). The German form
/// needs the whole word "schrieb" and the colon at the end: "Am Montag …"
/// followed by "… geschrieben" is a customer's own sentence.
fn is_attribution_split(t: &str, next: Option<&str>) -> bool {
    let Some(next) = next else { return false };
    let lower = t.to_lowercase();
    let next_lower = next.to_lowercase();
    let wrote = |s: &str| s.split_whitespace().any(|w| w.trim_end_matches(':') == "schrieb");
    let german = lower.starts_with("am ")
        && next_lower.ends_with(':')
        && (wrote(&next_lower) || next_lower.ends_with("geschrieben:") || (wrote(&lower) && next_lower.contains('@')));
    (lower.starts_with("on ") && next_lower.ends_with("wrote:"))
        || german
        || ((lower.starts_with("from:") || lower.starts_with("von:"))
            && (next_lower.starts_with("sent:")
                || next_lower.starts_with("gesendet:")
                || next_lower.starts_with("date:")
                || next_lower.starts_with("datum:")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags() {
        assert_eq!(ticket_tag("Re: Printer broken [#42]"), Some(42));
        assert_eq!(ticket_tag("Re: [#1] Fwd: [#2]"), Some(2));
        assert_eq!(ticket_tag("Order #42"), None);
        assert_eq!(ticket_tag("[#x] [#]"), None);
    }

    #[test]
    fn reply_subjects() {
        assert_eq!(reply_subject("Printer broken", 7), "Re: Printer broken [#7]");
        assert_eq!(reply_subject("AW: Re: Printer broken [#7]", 7), "Re: Printer broken [#7]");
        assert_eq!(reply_subject("", 7), "Re: #7 [#7]");
    }

    #[test]
    fn references_chain() {
        let r = reply_references(&["a".into(), "b".into()], Some("c"));
        assert_eq!(r, vec!["a", "b", "c"]);
        let r = reply_references(&["a".into()], Some("a"));
        assert_eq!(r, vec!["a"]);
        let many: Vec<String> = (0..30).map(|i| i.to_string()).collect();
        assert_eq!(reply_references(&many, Some("x")).len(), 20);
    }

    #[test]
    fn message_ids_are_unique_and_in_domain() {
        let a = new_message_id(3, "support@example.com");
        let b = new_message_id(3, "support@example.com");
        assert_ne!(a, b);
        assert!(a.starts_with("tiny.3.") && a.ends_with("@example.com"));
    }

    #[test]
    fn strips_english_and_german_quotes() {
        let en = "Thanks, that worked.\n\nOn Mon, 1 Dec 2026 at 10:00, Support <support@example.com> wrote:\n> Try turning it off\n> and on again.";
        assert_eq!(strip_quotes(en), "Thanks, that worked.");
        let de = "Danke!\n\nAm 01.12.2026 um 10:00 schrieb Support <support@example.com>:\n> Bitte neu starten.";
        assert_eq!(strip_quotes(de), "Danke!");
        let wrapped = "Ok.\nOn Mon, 1 Dec 2026 at 10:00, Support Team <support@example.com>\nwrote:\n> x";
        assert_eq!(strip_quotes(wrapped), "Ok.");
        for wrapped in [
            "Ok.\nAm 01.12.2026 um 10:00 Uhr\nschrieb Support <support@example.com>:\n> x",
            "Ok.\nAm Di., 1. Dez. 2026 um 10:00 Uhr schrieb Support Team <\nsupport@example.com>:\n> x",
            "Ok.\nAm 01.12.2026 um 10:00 Uhr hat Support\n<support@example.com> geschrieben:\n> x",
        ] {
            assert_eq!(strip_quotes(wrapped), "Ok.");
        }
        let own_words = "Hallo,\n\nAm Montag habe ich die Ware bestellt\nund euch geschrieben, aber keine Antwort bekommen.";
        assert_eq!(strip_quotes(own_words), own_words);
        let outlook = "Fine.\n\nFrom: Support <support@example.com>\nSent: Monday, 1 December 2026 10:00\nSubject: Re: x";
        assert_eq!(strip_quotes(outlook), "Fine.");
        let inline = "> question?\nanswer";
        assert_eq!(strip_quotes(inline), "answer");
        let only_quote = "> just a quote";
        assert_eq!(strip_quotes(only_quote), "> just a quote");
    }
}
