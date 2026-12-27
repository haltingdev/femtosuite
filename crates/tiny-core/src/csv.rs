//! CSV as spreadsheets, address books and banks write it: comma,
//! semicolon or tab separated, UTF-8 (with or without BOM), UTF-16 or
//! Windows-1252. Used by the contact import (tiny-crm) and the bank
//! import (tiny-orders).

/// How the file's bytes were read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    /// Excel's "CSV" on Windows: not valid UTF-8, read as Windows-1252.
    Windows1252,
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf16Le | Encoding::Utf16Be => "UTF-16",
            Encoding::Windows1252 => "Windows-1252",
        }
    }
}

/// The text of a file: a byte-order mark decides; else UTF-8 if the
/// bytes are valid UTF-8; else Windows-1252 (which reads any byte).
pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return (String::from_utf16_lossy(&units), Encoding::Utf16Le);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        return (String::from_utf16_lossy(&units), Encoding::Utf16Be);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), Encoding::Utf8),
        Err(_) => (bytes.iter().map(|&b| windows_1252(b)).collect(), Encoding::Windows1252),
    }
}

/// One Windows-1252 byte as a char: Latin-1 except 0x80–0x9F.
fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•',
        '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// Text that a spreadsheet would take for a formula, defused with a
/// leading `'` (the OWASP advice on CSV injection; tab and carriage
/// return count because some spreadsheets skip them).
pub fn defuse(value: &str) -> std::borrow::Cow<'_, str> {
    if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}").into()
    } else {
        value.into()
    }
}

/// One cell for writing, in quotes where it needs them.
pub fn quote(value: &str, sep: char) -> String {
    if value.contains([sep, '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// The delimiters offered: comma, semicolon (Excel in German), tab.
pub const DELIMITERS: [char; 3] = [',', ';', '\t'];

/// The delimiter of a file: Excel's `sep=` line if present, else the
/// one found most often in the header line outside quotes (comma when
/// none is found).
pub fn detect_delimiter(text: &str) -> char {
    let first = text.lines().next().unwrap_or("");
    if let Some(sep) = sep_line(first) {
        return sep;
    }
    let mut counts = [0usize; 3];
    let mut quoted = false;
    for c in first.chars() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted {
            if let Some(i) = DELIMITERS.iter().position(|d| *d == c) {
                counts[i] += 1;
            }
        }
    }
    let (best, n) = counts.iter().enumerate().max_by_key(|(i, n)| (**n, std::cmp::Reverse(*i))).unwrap();
    if *n == 0 {
        ','
    } else {
        DELIMITERS[best]
    }
}

/// Excel writes `sep=;` as the first line when asked to.
fn sep_line(line: &str) -> Option<char> {
    let rest = line.trim().strip_prefix("sep=")?;
    let mut chars = rest.chars();
    let c = chars.next()?;
    (chars.next().is_none()).then_some(c)
}

/// A parsed file: the header cells and the data rows, each with its
/// row number in the file (the header is row 1, as in a spreadsheet).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<(usize, Vec<String>)>,
}

/// Parse CSV text (RFC 4180 plus what spreadsheets write): quoted cells
/// may hold the delimiter, line breaks and doubled quotes; CRLF and LF
/// both end a row; blank rows are dropped. A `sep=` first line is
/// skipped and not counted as a row. Row numbers count from 1.
pub fn parse_rows(text: &str, delim: char) -> Vec<(usize, Vec<String>)> {
    let mut text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if let Some(first) = text.lines().next() {
        if sep_line(first).is_some() {
            text = &text[first.len()..];
            text = text.strip_prefix("\r\n").or_else(|| text.strip_prefix('\n')).unwrap_or(text);
        }
    }
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
        } else if c == delim {
            row.push(std::mem::take(&mut cell));
        } else if c == '\r' || c == '\n' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            records.push(std::mem::take(&mut row));
        } else {
            cell.push(c);
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        records.push(row);
    }
    records.into_iter().enumerate().map(|(i, r)| (i + 1, r)).filter(|(_, r)| r.iter().any(|c| !c.trim().is_empty())).collect()
}

/// [`parse_rows`] of a file whose first row is the header.
pub fn parse(text: &str, delim: char) -> Table {
    let mut rows = parse_rows(text, delim).into_iter();
    let headers = rows.next().map(|(_, h)| h.into_iter().map(|c| c.trim().to_string()).collect()).unwrap_or_default();
    Table { headers, rows: rows.collect() }
}

/// A delimiter as a form value.
pub fn delimiter_key(d: char) -> &'static str {
    match d {
        ';' => "semicolon",
        '\t' => "tab",
        _ => "comma",
    }
}

/// The inverse of [`delimiter_key`]; anything else is a comma.
pub fn delimiter_from_key(k: &str) -> char {
    match k {
        "semicolon" => ';',
        "tab" => '\t',
        _ => ',',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_bom_utf16_and_windows_1252() {
        assert_eq!(decode(b"\xEF\xBB\xBFName"), ("Name".to_string(), Encoding::Utf8));
        assert_eq!(decode("Müller".as_bytes()), ("Müller".to_string(), Encoding::Utf8));
        // Excel on Windows: ü is 0xFC, € is 0x80.
        assert_eq!(decode(b"M\xFCller \x80"), ("Müller €".to_string(), Encoding::Windows1252));
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Jö\t".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode(&utf16), ("Jö\t".to_string(), Encoding::Utf16Le));
    }

    #[test]
    fn detects_the_delimiter() {
        assert_eq!(detect_delimiter("Name;E-Mail;Firma\nA;b;c"), ';');
        assert_eq!(detect_delimiter("Name,Email\n"), ',');
        assert_eq!(detect_delimiter("Name\tEmail\n"), '\t');
        assert_eq!(detect_delimiter("\"Last, First\";Email\n"), ';');
        assert_eq!(detect_delimiter("sep=;\nName,Email"), ';');
        assert_eq!(detect_delimiter("Name\n"), ',');
    }

    #[test]
    fn parses_quotes_line_breaks_and_blank_rows() {
        let t = parse("Name;Notes\r\n\"Roe; Jane\";\"line one\nline \"\"two\"\"\"\r\n\r\n;;\r\nMax;", ';');
        assert_eq!(t.headers, vec!["Name", "Notes"]);
        assert_eq!(
            t.rows,
            vec![(2, vec!["Roe; Jane".to_string(), "line one\nline \"two\"".to_string()]), (5, vec!["Max".to_string(), String::new()])]
        );
        let t = parse("sep=,\nName\nAda", ',');
        assert_eq!(t.headers, vec!["Name"]);
        assert_eq!(t.rows, vec![(2, vec!["Ada".to_string()])]);
        assert_eq!(parse("", ','), Table::default());
    }
}
