//! The files in a mail, for apps that take them in. What a sender says
//! about a file is only passed on: its type has to be found out from its
//! content.

use mail_parser::MessageParser;

/// More are never looked at: a mail can claim any number of parts.
const MAX_FILES: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailFile {
    /// Empty when the mail names none.
    pub name: String,
    pub content: Vec<u8>,
    /// Shown inside the text, as logos are, but also the photos that some
    /// phones send.
    pub inline: bool,
}

/// Every file of a mail, in its order, also those of mails that are
/// attached to it. A text without a file name is the mail's own text.
pub fn files(raw: &[u8]) -> Vec<MailFile> {
    let Some(message) = MessageParser::new().parse(raw) else {
        return Vec::new();
    };
    let own_text = |p: &mail_parser::MessagePart<'_>| p.is_text() && p.attachment_name().is_none();
    message
        .parts()
        .filter(|p| !p.is_multipart() && !p.is_message() && !own_text(p))
        .take(MAX_FILES)
        .map(|p| MailFile {
            name: p.attachment_name().unwrap_or_default().trim().to_string(),
            inline: p.is_inline() || p.content_id().is_some(),
            content: p.decoded().into_owned(),
        })
        .filter(|f| !f.content.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIL: &str = "From: a@example.com\r\nSubject: Invoice\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=o\r\n\r\n\
--o\r\nContent-Type: multipart/related; boundary=i\r\n\r\n\
--i\r\nContent-Type: text/html\r\n\r\n<p>Hello <img src=\"cid:logo\"></p>\r\n\
--i\r\nContent-Type: image/png\r\nContent-ID: <logo>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw==\r\n--i--\r\n\
--o\r\nContent-Type: application/octet-stream; name=\"=?utf-8?Q?Rechnung_M=C3=A4rz.pdf?=\"\r\nContent-Disposition: attachment\r\n\
Content-Transfer-Encoding: base64\r\n\r\nJVBERi0x\r\n\
--o\r\nContent-Type: text/xml; name=\"xrechnung.xml\"\r\nContent-Disposition: attachment\r\n\r\n<?xml version=\"1.0\"?><a/>\r\n\
--o\r\nContent-Type: message/rfc822\r\n\r\n\
From: b@example.com\r\nSubject: Inner\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=n\r\n\r\n\
--n\r\nContent-Type: text/plain\r\n\r\nSee attached.\r\n\
--n\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"inner.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\r\nJVBERi0y\r\n--n--\r\n\
--o--\r\n";

    #[test]
    fn files_of_a_mail_and_of_the_mail_in_it() {
        let found = files(MAIL.as_bytes());
        let names: Vec<(&str, bool)> = found.iter().map(|f| (f.name.as_str(), f.inline)).collect();
        assert_eq!(names, [("", true), ("Rechnung März.pdf", false), ("xrechnung.xml", false), ("inner.pdf", false)]);
        assert_eq!(found[1].content, b"%PDF-1");
        assert!(found[2].content.starts_with(b"<?xml"));
        assert_eq!(found[3].content, b"%PDF-2");
    }

    #[test]
    fn a_mail_without_files() {
        assert_eq!(files(b"From: a@example.com\r\nSubject: Hi\r\n\r\nJust text."), []);
        assert_eq!(files(b""), []);
    }
}
