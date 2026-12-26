//! Reading what people type or paste from their provider's page: mail
//! servers, SPF and DKIM records, one per line, in the forms such pages
//! show them.

use tiny_mail_api::{DkimRecord, MxRecord, ValidationError};

/// `10 mx1.example.com`, `mx1.example.com 10` or only the host. Hosts
/// without a priority get 10, 20, … in their order.
pub fn mx(text: &str) -> Result<Vec<MxRecord>, ValidationError> {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines
        .enumerate()
        .map(|(i, line)| {
            let words: Vec<&str> = line.split([' ', '\t', ',', ';']).filter(|w| !w.is_empty()).collect();
            let (priority, host) = match words.as_slice() {
                [host] => (Some((i as u16 + 1).saturating_mul(10)), *host),
                [a, b] if a.bytes().all(|c| c.is_ascii_digit()) => (a.parse().ok(), *b),
                [a, b] => (b.parse().ok(), *a),
                _ => (None, line),
            };
            match priority {
                Some(priority) => Ok(MxRecord { priority, host: host.to_string() }),
                None => Err(ValidationError::new("mx-invalid").arg("value", line)),
            }
        })
        .collect()
}

pub fn mx_text(records: &[MxRecord]) -> String {
    records.iter().map(|m| format!("{} {}", m.priority, m.host)).collect::<Vec<_>>().join("\n")
}

/// A whole record (`v=spf1 include:spf.example.com ~all`) or only its
/// terms. The version and the ending are ours to write.
pub fn spf(text: &str) -> Vec<String> {
    let ending = |t: &str| t.trim_start_matches(['+', '-', '~', '?']).eq_ignore_ascii_case("all");
    text.split_whitespace()
        .map(|t| t.trim_matches('"'))
        .filter(|t| !t.is_empty() && !t.to_ascii_lowercase().starts_with("v=") && !ending(t))
        .map(String::from)
        .collect()
}

/// `key1._domainkey key1.mail.example` or `key1._domainkey v=DKIM1; p=…`,
/// with or without the type and quotes.
pub fn dkim(text: &str) -> Result<Vec<DkimRecord>, ValidationError> {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines
        .map(|line| {
            let invalid = || ValidationError::new("dkim-invalid").arg("value", line.chars().take(60).collect::<String>());
            let (name, mut rest) = line.split_once(char::is_whitespace).ok_or_else(invalid)?;
            for word in ["IN", "CNAME", "TXT"] {
                if let Some((first, after)) = rest.trim_start().split_once(char::is_whitespace) {
                    if first.eq_ignore_ascii_case(word) {
                        rest = after;
                    }
                }
            }
            // Long keys come in quoted pieces that belong together.
            let value = rest.trim().replace("\" \"", "").replace('"', "");
            if value.is_empty() {
                return Err(invalid());
            }
            let kind = if value.contains('=') { "txt" } else { "cname" };
            Ok(DkimRecord { name: name.to_string(), kind: kind.into(), value })
        })
        .collect()
}

pub fn dkim_text(records: &[DkimRecord]) -> String {
    records.iter().map(|d| format!("{} {} {}", d.name, d.kind.to_uppercase(), d.value)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_servers_in_any_common_order() {
        let pairs = |t: &str| mx(t).unwrap().into_iter().map(|m| (m.priority, m.host)).collect::<Vec<_>>();
        assert_eq!(pairs("5 a.example\n\n b.example\t7 "), [(5, "a.example".into()), (7, "b.example".into())]);
        assert_eq!(pairs("a.example\nb.example"), [(10, "a.example".into()), (20, "b.example".into())]);
        assert_eq!(mx("a b c").unwrap_err().code, "mx-invalid");
        assert_eq!(mx("99999 a.example").unwrap_err().code, "mx-invalid");
        assert_eq!(mx_text(&mx("5 a.example").unwrap()), "5 a.example");
    }

    #[test]
    fn spf_from_a_whole_record() {
        assert_eq!(spf("\"v=spf1 include:a.example ip4:192.0.2.1 ~all\""), ["include:a.example", "ip4:192.0.2.1"]);
        assert_eq!(spf("include:a.example"), ["include:a.example"]);
        assert!(spf(" v=spf1 -all ").is_empty());
    }

    #[test]
    fn dkim_lines_with_and_without_a_type() {
        let d = dkim("k1._domainkey k1.a.example\nk2._domainkey IN TXT \"v=DKIM1; p=AB\" \"CD\"").unwrap();
        assert_eq!((d[0].kind.as_str(), d[0].value.as_str()), ("cname", "k1.a.example"));
        assert_eq!((d[1].kind.as_str(), d[1].value.as_str()), ("txt", "v=DKIM1; p=ABCD"));
        assert_eq!(dkim(&dkim_text(&d)).unwrap(), d);
        assert_eq!(dkim("only-a-name").unwrap_err().code, "dkim-invalid");
    }
}
