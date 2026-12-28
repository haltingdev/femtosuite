//! MIME parsing into the few fields a ticket needs (`mail-parser`).
//! HTML is only ever converted to text; it is never passed on as HTML.

use mail_parser::MessageParser;

/// An address with its optional display name; the address is lowercased.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Addr {
    pub email: String,
    pub name: Option<String>,
}

/// The parts of a mail the ticket pipeline uses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedMail {
    /// `Message-ID` without angle brackets.
    pub message_id: Option<String>,
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
    pub from: Option<Addr>,
    pub to: Vec<Addr>,
    pub cc: Vec<Addr>,
    pub subject: String,
    /// The plain-text body (from text/plain, else converted from HTML).
    pub text: String,
    /// How many there are; [`crate::files::files`] has their content.
    pub attachments: usize,
    /// The `Date` header in seconds since 1970, as the sender wrote it.
    pub sent_at: Option<i64>,
    /// The first calendar part (`text/calendar`), such as an invitation or
    /// an answer to one. An event of someone outside, so data to check.
    pub calendar: Option<String>,
    /// The sender of the first forwarded message: an attached
    /// `message/rfc822` part, else an inline "Forwarded message" block.
    pub forwarded_from: Option<Addr>,
    /// Lowercased header names → raw (unfolded, trimmed) values, for
    /// the noise filter.
    pub headers: Vec<(String, String)>,
    /// `multipart/report` (delivery status notifications).
    pub is_report: bool,
}

impl ParsedMail {
    /// The first value of a header (name case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }
}

/// Parse raw RFC 5322 bytes. `None` if nothing mail-like was found.
pub fn parse(raw: &[u8]) -> Option<ParsedMail> {
    let message = MessageParser::new().parse(raw)?;
    let root = message.root();
    let headers_view = root.headers();
    if headers_view.is_empty() {
        return None;
    }

    let addr = |m: mail_parser::Mailbox<'_>| -> Option<Addr> {
        let email = m.address()?.trim().to_ascii_lowercase();
        if email.is_empty() {
            return None;
        }
        let name = m.name().map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        Some(Addr { email, name })
    };
    let addrs = |list: Option<mail_parser::AddressList<'_>>| -> Vec<Addr> {
        list.map(|l| l.mailboxes().filter_map(addr).collect()).unwrap_or_default()
    };
    let ids = |list: Option<mail_parser::TextList<'_>>| -> Vec<String> {
        list.map(|l| l.iter().map(clean_id).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
    };

    let mut headers = Vec::new();
    for h in headers_view.iter() {
        let value = String::from_utf8_lossy(h.raw_value());
        let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        headers.push((h.raw_name().to_ascii_lowercase(), value));
    }

    let text = match root.body_text(0) {
        Some(t) if !t.trim().is_empty() => t.into_owned(),
        _ => root.body_html(0).map(|h| mail_parser::html_to_text(&h)).unwrap_or_default(),
    };
    let text = normalize_newlines(&text);

    let is_report = root.is_content_type("multipart", "report");

    // An attached message/rfc822 (forward as attachment).
    let forwarded_attached = message.messages().skip(1).find_map(|nested| nested.headers().from().and_then(|l| l.first()).and_then(addr));
    let forwarded_from = forwarded_attached.or_else(|| forwarded_inline_sender(&text));

    let attachments = root.attachments().filter(|p| !p.is_content_type("message", "rfc822")).count();

    let calendar = root.parts().find(|p| p.is_content_type("text", "calendar"));
    let calendar = calendar.map(|p| p.text().unwrap_or_else(|| String::from_utf8_lossy(&p.decoded()).into_owned().into()).into_owned());

    Some(ParsedMail {
        message_id: root.message_id().map(clean_id).filter(|s| !s.is_empty()),
        in_reply_to: ids(root.in_reply_to()),
        references: ids(root.references()),
        from: root.from().and_then(|l| l.first()).and_then(addr),
        to: addrs(root.to()),
        cc: addrs(root.cc()),
        subject: root.subject().unwrap_or("").trim().to_string(),
        text,
        attachments,
        sent_at: root.date().map(|d| d.to_timestamp()),
        calendar,
        forwarded_from,
        headers,
        is_report,
    })
}

/// `<abc@host>` → `abc@host`.
pub fn clean_id(id: &str) -> String {
    id.trim().trim_start_matches('<').trim_end_matches('>').trim().to_string()
}

fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n").trim_end().to_string()
}

/// The `From:` line of an inline forward ("---------- Forwarded
/// message ---------", "-------- Original Message --------",
/// "Begin forwarded message:", "Weitergeleitete Nachricht", …).
fn forwarded_inline_sender(text: &str) -> Option<Addr> {
    const MARKERS: &[&str] = &[
        "forwarded message",
        "original message",
        "begin forwarded message",
        "weitergeleitete nachricht",
        "ursprüngliche nachricht",
        "originalnachricht",
    ];
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let l = line.to_lowercase();
        if !MARKERS.iter().any(|m| l.contains(m)) {
            continue;
        }
        for next in lines.by_ref().take(8) {
            let t = next.trim().trim_start_matches('>').trim();
            let lower = t.to_lowercase();
            let rest = ["from:", "von:", "de:"].iter().find_map(|p| lower.starts_with(p).then(|| t[p.len()..].trim()));
            if let Some(rest) = rest {
                return parse_display_addr(rest);
            }
        }
        return None;
    }
    None
}

/// `Ann Example <ann@example.com>` / `ann@example.com` → Addr.
pub fn parse_display_addr(s: &str) -> Option<Addr> {
    let s = s.trim();
    let (name, email) = match (s.rfind('<'), s.rfind('>')) {
        (Some(a), Some(b)) if a < b => {
            let name = s[..a].trim().trim_matches('"').trim();
            (Some(name.to_string()).filter(|n| !n.is_empty()), s[a + 1..b].trim())
        }
        _ => (None, s.trim_matches(|c| c == '[' || c == ']')),
    };
    let email = email.trim().to_ascii_lowercase();
    (email.contains('@') && !email.contains(char::is_whitespace)).then_some(Addr { email, name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_addr_forms() {
        assert_eq!(
            parse_display_addr("\"Ann Example\" <Ann@Example.com>"),
            Some(Addr { email: "ann@example.com".into(), name: Some("Ann Example".into()) })
        );
        assert_eq!(parse_display_addr("bob@example.com").unwrap().email, "bob@example.com");
        assert_eq!(parse_display_addr("no address"), None);
    }
}
