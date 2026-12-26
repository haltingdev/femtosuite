//! `Authentication-Results` (RFC 8601): what the receiving mail server
//! found out about a mail, here only whether DMARC passed for the
//! `From` domain. tiny-crm gives a mail a team member's rights only
//! with that (the `From` line alone is trivial to forge).
//!
//! # Which header is believed
//!
//! A sender can write an `Authentication-Results` header into the mail,
//! so the question is which one the mailbox's own server added. RFC
//! 8601 (section 5) leaves that to the server's authserv-id: a border
//! server removes foreign headers that claim its id, and a reader
//! believes only headers with the id of its own servers. Position
//! alone doesn't settle it: the header is not reliably above the first
//! `Received` line (Gmail writes it below its own, a delivery over LMTP
//! adds another `Received` on top).
//!
//! So the rule here is conservative, and both parts must hold:
//!
//! 1. Only the **topmost** `Authentication-Results` header counts.
//!    Headers are added at the top, so whatever the sender wrote is
//!    below the receiving server's. This doesn't depend on the server
//!    removing forged headers.
//! 2. Its authserv-id must be one the caller trusts for this mailbox
//!    ([`Trust`]). Without a trusted id nothing is believed.
//!
//! `ARC-Authentication-Results` is not read: the topmost ARC set may
//! come from any server the mail passed.
//!
//! A server that writes its results into several headers passes only
//! if the DMARC one is the topmost; else the mail is treated as
//! unverified, which is the safe side.

use crate::ParsedMail;

/// Which topmost `Authentication-Results` header is the receiving
/// server's own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Trust {
    /// Authserv-ids of the mailbox's receiving servers (lowercase).
    pub authserv_ids: Vec<String>,
    /// Also believe a header without an authserv-id. Microsoft 365
    /// writes its results that way (`Authentication-Results: spf=pass
    /// …; dmarc=pass action=none header.from=…`).
    pub without_id: bool,
}

impl Trust {
    pub fn ids<I: IntoIterator<Item = S>, S: AsRef<str>>(ids: I) -> Self {
        Self {
            authserv_ids: ids.into_iter().map(|s| s.as_ref().trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect(),
            without_id: false,
        }
    }

    fn is_empty(&self) -> bool {
        self.authserv_ids.is_empty() && !self.without_id
    }
}

/// What the receiving server says about the sender in `From`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The trusted header says `dmarc=pass` for the `From` domain.
    DmarcPass,
    /// No trusted authserv-id is known for the mailbox.
    NoTrustedServer,
    /// The mail has no `Authentication-Results` header.
    NoHeader,
    /// The topmost header is not from a trusted server.
    OtherServer,
    /// The trusted header has no `dmarc=pass` for the `From` domain
    /// (fail, none, missing, or a pass for another domain).
    NoPass,
    /// No single `From` address to check the verdict against.
    AmbiguousFrom,
}

impl Verdict {
    pub fn passed(self) -> bool {
        self == Self::DmarcPass
    }

    /// For logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DmarcPass => "dmarc_pass",
            Self::NoTrustedServer => "no_trusted_server",
            Self::NoHeader => "no_header",
            Self::OtherServer => "other_server",
            Self::NoPass => "no_dmarc_pass",
            Self::AmbiguousFrom => "ambiguous_from",
        }
    }
}

/// Whether the mailbox's receiving server vouches for the `From`
/// address of `mail` (see the module text for the rule).
pub fn dmarc_verdict(mail: &ParsedMail, trust: &Trust) -> Verdict {
    // The verdict is about one From domain; with two From lines the
    // server may have judged the other one.
    let from_headers = mail.headers.iter().filter(|(name, _)| name == "from").count();
    let Some(domain) = mail.from.as_ref().and_then(|a| a.email.rsplit_once('@')).map(|(_, d)| d) else {
        return Verdict::AmbiguousFrom;
    };
    if from_headers != 1 || domain.is_empty() {
        return Verdict::AmbiguousFrom;
    }
    if trust.is_empty() {
        return Verdict::NoTrustedServer;
    }
    let Some(value) = mail.header("authentication-results") else {
        return Verdict::NoHeader;
    };
    let header = parse(value);
    let trusted = match &header.authserv_id {
        Some(id) => trust.authserv_ids.iter().any(|t| t == id),
        None => trust.without_id,
    };
    if !trusted {
        return Verdict::OtherServer;
    }
    if header.dmarc_pass_domains.iter().any(|d| d == domain) {
        Verdict::DmarcPass
    } else {
        Verdict::NoPass
    }
}

/// The parts of one `Authentication-Results` value that matter here.
#[derive(Debug, PartialEq, Eq)]
struct Header {
    /// Lowercase; `None` when the header starts with a result.
    authserv_id: Option<String>,
    /// The `header.from` domains of its `dmarc=pass` results (lowercase).
    dmarc_pass_domains: Vec<String>,
}

fn parse(value: &str) -> Header {
    let clean = strip_comments(value);
    let mut parts = split_unquoted(&clean, ';').into_iter();
    let first = parts.next().unwrap_or_default();
    let mut dmarc_pass_domains = Vec::new();
    // `authserv-id [version]`; a first part with `=` is already a
    // result (no authserv-id).
    let authserv_id = if first.contains('=') {
        dmarc_pass_domains.extend(dmarc_pass_domain(&first));
        None
    } else {
        first.split_whitespace().next().map(|id| unquote(id).to_ascii_lowercase()).filter(|id| !id.is_empty())
    };
    for part in parts {
        dmarc_pass_domains.extend(dmarc_pass_domain(&part));
    }
    Header { authserv_id, dmarc_pass_domains }
}

/// `dmarc=pass … header.from=example.com` → `example.com`.
fn dmarc_pass_domain(resinfo: &str) -> Option<String> {
    // `method [/ version] = result`, then `ptype.property = value`
    // pairs; white space is allowed around `=`, `/` and `.`.
    let tokens = key_values(resinfo);
    let mut tokens = tokens.iter();
    let (method, result) = tokens.next()?;
    let method = method.split('/').next().unwrap_or("").trim();
    if !method.eq_ignore_ascii_case("dmarc") || !result.eq_ignore_ascii_case("pass") {
        return None;
    }
    tokens
        .find(|(key, _)| key.eq_ignore_ascii_case("header.from"))
        .map(|(_, value)| value.trim_end_matches('.').to_ascii_lowercase())
        .filter(|d| !d.is_empty())
}

/// The `key=value` pairs of one result, with white space around `=`
/// and inside keys removed and values unquoted. Words without `=` are
/// skipped.
fn key_values(resinfo: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut rest = resinfo.trim();
    while let Some(eq) = rest.find('=') {
        // The key is the last word before `=` (earlier words are stray).
        let before = rest[..eq].trim_end();
        let key_start = last_key_start(before);
        let key: String = before[key_start..].chars().filter(|c| !c.is_whitespace()).collect();
        let after = rest[eq + 1..].trim_start();
        let (value, tail) = match after.strip_prefix('"') {
            Some(quoted) => match quoted.find('"') {
                Some(end) => (&quoted[..end], &quoted[end + 1..]),
                None => (quoted, ""),
            },
            None => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (&after[..end], &after[end..])
            }
        };
        pairs.push((key, value.to_string()));
        rest = tail;
    }
    pairs
}

/// Where the key before a `=` starts: the last word, taking `a . b`
/// and `a / 1` together as one key.
fn last_key_start(before: &str) -> usize {
    let mut start = before.len();
    let mut glue = false; // the word to the left belongs to the key too
    for (i, word) in word_spans(before).into_iter().rev() {
        if start != before.len() && !glue && !word.ends_with(['.', '/']) {
            break;
        }
        start = i;
        glue = word.starts_with(['.', '/']);
    }
    start
}

fn word_spans(s: &str) -> Vec<(usize, &str)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices() {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(b)) => {
                spans.push((b, &s[b..i]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(b) = start {
        spans.push((b, &s[b..]));
    }
    spans
}

fn unquote(s: &str) -> &str {
    s.trim().trim_matches('"')
}

/// Remove RFC 5322 comments (`( … )`, nested, `\` quotes a character);
/// parentheses inside a quoted string stay.
fn strip_comments(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut depth = 0usize;
    let mut quoted = false;
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let next = chars.next();
                if depth == 0 {
                    out.push(c);
                    out.extend(next);
                }
            }
            '"' if depth == 0 => {
                quoted = !quoted;
                out.push(c);
            }
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth > 0 => {
                depth -= 1;
                // A comment separates words like white space does.
                if depth == 0 {
                    out.push(' ');
                }
            }
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

fn split_unquoted(value: &str, sep: char) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in value.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if c == sep && !quoted {
            parts.push(String::new());
        } else if let Some(last) = parts.last_mut() {
            last.push(c);
        }
    }
    parts.into_iter().map(|p| p.trim().to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail(headers: &str) -> ParsedMail {
        crate::parse(format!("{headers}To: support@example.com\r\nSubject: Hi\r\nMessage-ID: <a@x>\r\n\r\nHello\r\n").as_bytes()).unwrap()
    }

    fn trust() -> Trust {
        Trust::ids(["mx.example.com"])
    }

    #[test]
    fn a_trusted_pass_for_the_from_domain_counts() {
        let m = mail(
            "Received: by mx.example.com; Mon, 14 Dec 2026 10:00:00 +0000\r\n\
             Authentication-Results: mx.example.com;\r\n\
             \tdkim=pass header.i=@example.com header.s=k1;\r\n\
             \tspf=pass (sender is 203.0.113.7) smtp.mailfrom=kim@example.com;\r\n\
             \tdmarc=pass (p=REJECT sp=REJECT dis=NONE) header.from=example.com\r\n\
             From: Kim <Kim@Example.com>\r\n",
        );
        assert_eq!(dmarc_verdict(&m, &trust()), Verdict::DmarcPass);
        // Ids compare without case; a version after the id is fine.
        let m = mail("Authentication-Results: MX.Example.Com 1; DMARC = Pass header . from = \"EXAMPLE.com\"\r\nFrom: kim@example.com\r\n");
        assert_eq!(dmarc_verdict(&m, &trust()), Verdict::DmarcPass);
    }

    #[test]
    fn nothing_is_believed_without_a_trusted_server() {
        let m = mail("Authentication-Results: mx.example.com; dmarc=pass header.from=example.com\r\nFrom: kim@example.com\r\n");
        assert_eq!(dmarc_verdict(&m, &Trust::default()), Verdict::NoTrustedServer);
        assert_eq!(dmarc_verdict(&m, &Trust::ids(["mx.other.example"])), Verdict::OtherServer);
        // Not a prefix or suffix match.
        assert_eq!(dmarc_verdict(&m, &Trust::ids(["example.com"])), Verdict::OtherServer);
        let none = mail("From: kim@example.com\r\n");
        assert_eq!(dmarc_verdict(&none, &trust()), Verdict::NoHeader);
    }

    #[test]
    fn only_the_topmost_header_counts() {
        // The sender wrote a header with the server's id; the server's
        // own is above it and says fail.
        let m = mail(
            "Authentication-Results: mx.example.com; dmarc=fail header.from=example.com\r\n\
             Received: from evil.example by mx.example.com; Mon, 14 Dec 2026 10:00:00 +0000\r\n\
             Authentication-Results: mx.example.com; dmarc=pass header.from=example.com\r\n\
             From: kim@example.com\r\n",
        );
        assert_eq!(dmarc_verdict(&m, &trust()), Verdict::NoPass);
        // The server added a header under another id (or none it is
        // known by): the forged one below is still not read.
        let m = mail(
            "Authentication-Results: filter.example.net; dmarc=none header.from=example.com\r\n\
             Authentication-Results: mx.example.com; dmarc=pass header.from=example.com\r\n\
             From: kim@example.com\r\n",
        );
        assert_eq!(dmarc_verdict(&m, &trust()), Verdict::OtherServer);
    }

    #[test]
    fn fail_none_and_a_pass_for_another_domain_do_not_count() {
        for results in [
            "dmarc=fail (p=NONE) header.from=example.com",
            "dmarc=none header.from=example.com",
            "dmarc=pass header.from=evil.example",
            "dmarc=pass header.from=sub.example.com",
            "dmarc=pass header.from=notexample.com",
            "dmarc=pass",
            "dkim=pass header.d=example.com; spf=pass smtp.mailfrom=example.com",
            "none",
            // Words in a comment or a quoted string are not results.
            "dkim=fail (dmarc=pass header.from=example.com)",
            "dkim=fail reason=\"x; dmarc=pass header.from=example.com\"",
            // A pass, but the property belongs to another result.
            "dmarc=pass; dkim=pass header.from=example.com",
            "dmarc=fail header.from=example.com; x=pass header.from=example.com",
        ] {
            let m = mail(&format!("Authentication-Results: mx.example.com; {results}\r\nFrom: kim@example.com\r\n"));
            assert_eq!(dmarc_verdict(&m, &trust()), Verdict::NoPass, "{results}");
        }
    }

    #[test]
    fn a_header_without_an_id_needs_to_be_asked_for() {
        let m = mail(
            "Authentication-Results: spf=pass (sender IP is 203.0.113.7)\r\n\
             \tsmtp.mailfrom=example.com; dkim=pass (signature was verified)\r\n\
             \theader.d=example.com;dmarc=pass action=none\r\n\
             \theader.from=example.com;compauth=pass reason=100\r\n\
             From: kim@example.com\r\n",
        );
        assert_eq!(dmarc_verdict(&m, &trust()), Verdict::OtherServer);
        assert_eq!(dmarc_verdict(&m, &Trust { authserv_ids: vec![], without_id: true }), Verdict::DmarcPass);
        // And a header with an id is then not the one asked for.
        let with_id = mail("Authentication-Results: evil.example; dmarc=pass header.from=example.com\r\nFrom: kim@example.com\r\n");
        assert_eq!(dmarc_verdict(&with_id, &Trust { authserv_ids: vec![], without_id: true }), Verdict::OtherServer);
    }

    #[test]
    fn two_from_lines_are_never_vouched_for() {
        let m = mail(
            "Authentication-Results: mx.example.com; dmarc=pass header.from=example.com\r\n\
             From: kim@example.com\r\nFrom: eve@evil.example\r\n",
        );
        assert_eq!(dmarc_verdict(&m, &trust()), Verdict::AmbiguousFrom);
    }

    #[test]
    fn comments_and_quotes_are_parsed() {
        assert_eq!(strip_comments("a (b (c) \\) d) e \"(f)\""), "a   e \"(f)\"");
        assert_eq!(
            parse("mx.example.com (the (border) server) 1 ; dmarc/1 = pass reason=\"ok; fine\" policy.dmarc=none header.from=Example.COM."),
            Header { authserv_id: Some("mx.example.com".into()), dmarc_pass_domains: vec!["example.com".into()] }
        );
        assert_eq!(parse("mx.example.com; none"), Header { authserv_id: Some("mx.example.com".into()), dmarc_pass_domains: vec![] });
    }
}
