//! Reads CAMT.053 (statement) and CAMT.052 (interim report) files.
//!
//! Elements are found by name, whatever the namespace, so versions 02
//! and 08 are both read: they differ in where a party's name, a
//! transaction's amount and the status are. DTDs are refused, so a
//! file can't pull in others or expand without end.

use jiff::civil::Date;
use roxmltree::{Document, Node, ParsingOptions};
use tiny_orders_api::ValidationError;

use super::{clean, compact, cut, MAX_NAME, MAX_PURPOSE};

/// XML nodes in one file; 20,000 transactions stay far below.
const MAX_NODES: u32 = 3_000_000;
/// Transactions in one file.
pub const MAX_ENTRIES: usize = 20_000;

/// What a file says about one account.
#[derive(Debug, Default, PartialEq)]
pub struct Statement {
    /// IBAN, or the bank's own account number.
    pub account: String,
    /// The last day covered.
    pub through: Option<Date>,
    pub entries: Vec<Entry>,
    /// Entries not booked yet; they can still change and are left out.
    pub pending: usize,
}

/// One booked transaction. Positive: money came in.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub booked_on: Date,
    pub amount_cents: i64,
    pub currency: String,
    /// The other side: name and IBAN.
    pub name: String,
    pub iban: String,
    pub purpose: String,
    pub reference: String,
}

fn invalid() -> ValidationError {
    ValidationError::new("bank-file-invalid")
}

/// Text at `path`, with runs of whitespace as one space.
fn text(node: Node<'_, '_>, path: &[&str]) -> String {
    let mut node = node;
    for name in path {
        let Some(next) = node.children().find(|c| c.is_element() && c.tag_name().name() == *name) else {
            return String::new();
        };
        node = next;
    }
    clean(node.text().unwrap_or(""))
}

/// `1234.5` as cents. The standard allows five decimals; a fraction of
/// a cent is an error and not rounded.
fn cents(s: &str) -> Option<i64> {
    let (whole, fraction) = s.trim().split_once('.').unwrap_or((s.trim(), ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(fraction) {
        return None;
    }
    let fraction = fraction.trim_end_matches('0');
    if fraction.len() > 2 {
        return None;
    }
    whole.parse::<i64>().ok()?.checked_mul(100)?.checked_add(format!("{fraction:0<2}").parse().ok()?)
}

/// The date of an ISO date or date-time, as the bank wrote it.
fn date(s: &str) -> Option<Date> {
    s.get(..10)?.parse().ok()
}

fn date_at(node: Node<'_, '_>, name: &str) -> Option<Date> {
    date(&text(node, &[name, "Dt"])).or_else(|| date(&text(node, &[name, "DtTm"])))
}

/// `Amt` with its currency, signed by the node's `CdtDbtInd` or else
/// by `credit`.
fn amount(node: Node<'_, '_>, path: &[&str], credit: bool) -> Option<(i64, String)> {
    let mut amt = node;
    for name in path {
        amt = amt.children().find(|c| c.is_element() && c.tag_name().name() == *name)?;
    }
    let value = cents(amt.text()?)?;
    let credit = match text(node, &["CdtDbtInd"]).as_str() {
        "CRDT" => true,
        "DBIT" => false,
        _ => credit,
    };
    Some((if credit { value } else { -value }, amt.attribute("Ccy").unwrap_or("").to_string()))
}

/// Who paid, or was paid: (name, IBAN).
fn party(details: Node<'_, '_>, role: &str) -> (String, String) {
    let first = |paths: &[&[&str]]| paths.iter().map(|p| text(details, p)).find(|s| !s.is_empty()).unwrap_or_default();
    let ultimate = format!("Ultmt{role}");
    let account = format!("{role}Acct");
    (
        cut(
            &first(&[
                &["RltdPties", role, "Nm"],
                &["RltdPties", role, "Pty", "Nm"],
                &["RltdPties", &ultimate, "Nm"],
                &["RltdPties", &ultimate, "Pty", "Nm"],
            ]),
            MAX_NAME,
        ),
        cut(&compact(&text(details, &["RltdPties", &account, "Id", "IBAN"])), 34),
    )
}

/// The remittance text: free lines, then references in fields of
/// their own.
fn purpose(details: Node<'_, '_>) -> Vec<String> {
    let mut parts = Vec::new();
    for info in children_of(details, "RmtInf") {
        parts.extend(children_of(info, "Ustrd").map(|u| clean(u.text().unwrap_or(""))));
        for s in children_of(info, "Strd") {
            parts.extend(children_of(s, "RfrdDocInf").map(|d| text(d, &["Nb"])));
            parts.push(text(s, &["CdtrRefInf", "Ref"]));
            parts.extend(children_of(s, "AddtlRmtInf").map(|a| clean(a.text().unwrap_or(""))));
        }
    }
    // Many senders put the invoice number here.
    let end_to_end = text(details, &["Refs", "EndToEndId"]);
    if !end_to_end.eq_ignore_ascii_case("NOTPROVIDED") {
        parts.push(end_to_end);
    }
    parts.retain(|p| !p.is_empty());
    parts
}

fn joined(mut parts: Vec<String>) -> String {
    let mut seen = std::collections::HashSet::new();
    parts.retain(|p| seen.insert(p.clone()));
    cut(&parts.join(" "), MAX_PURPOSE)
}

/// The transactions of one `Ntry`: its details if they add up to it,
/// else the entry as one.
fn read_entry(entry: Node<'_, '_>, out: &mut Statement) -> Result<(), ValidationError> {
    // 02: <Sts>BOOK</Sts>, 08: <Sts><Cd>BOOK</Cd></Sts>
    let status = Some(text(entry, &["Sts", "Cd"])).filter(|s| !s.is_empty()).unwrap_or_else(|| text(entry, &["Sts"]));
    if !status.is_empty() && status != "BOOK" {
        out.pending += 1;
        return Ok(());
    }
    let credit = match text(entry, &["CdtDbtInd"]).as_str() {
        "CRDT" => true,
        "DBIT" => false,
        _ => return Err(invalid()),
    };
    let (total, currency) = amount(entry, &["Amt"], credit).ok_or_else(invalid)?;
    let booked_on = date_at(entry, "BookgDt").or_else(|| date_at(entry, "ValDt")).ok_or_else(invalid)?;
    if total == 0 {
        return Ok(());
    }
    // A reversal turns the money around and keeps the roles: in a
    // returned payment of ours, we are still the debtor.
    let reversal = matches!(text(entry, &["RvslInd"]).as_str(), "true" | "1");
    let other = |cents: i64| if (cents > 0) != reversal { "Dbtr" } else { "Cdtr" };
    let reference = text(entry, &["AcctSvcrRef"]);
    let info = text(entry, &["AddtlNtryInf"]);
    let details: Vec<Node> = children_of(entry, "NtryDtls").flat_map(|d| children_of(d, "TxDtls")).collect();

    let parts: Option<Vec<(i64, String)>> = details
        .iter()
        .map(|d| {
            amount(*d, &["Amt"], credit)
                .or_else(|| amount(*d, &["AmtDtls", "TxAmt", "Amt"], credit))
                .or_else(|| amount(*d, &["AmtDtls", "InstdAmt", "Amt"], credit))
                .filter(|(_, c)| *c == currency)
        })
        .collect();
    let sum = parts.as_ref().and_then(|p| p.iter().try_fold(0i64, |sum, (cents, _)| sum.checked_add(*cents)));
    if details.len() > 1 && sum == Some(total) {
        for (d, (cents, _)) in details.iter().zip(parts.unwrap_or_default()) {
            if cents == 0 {
                continue;
            }
            let (name, iban) = party(*d, other(cents));
            let own = text(*d, &["Refs", "AcctSvcrRef"]);
            out.entries.push(Entry {
                booked_on,
                amount_cents: cents,
                currency: currency.clone(),
                name,
                iban,
                purpose: joined(purpose(*d)),
                reference: if own.is_empty() { reference.clone() } else { own },
            });
        }
        return Ok(());
    }
    let (name, iban) = match details.as_slice() {
        [only] => party(*only, other(total)),
        _ => Default::default(),
    };
    let mut lines: Vec<String> = details.iter().flat_map(|d| purpose(*d)).collect();
    if lines.is_empty() {
        lines.push(info);
    }
    let reference = match details.as_slice() {
        [only] if reference.is_empty() => text(*only, &["Refs", "AcctSvcrRef"]),
        _ => reference,
    };
    out.entries.push(Entry { booked_on, amount_cents: total, currency, name, iban, purpose: joined(lines), reference });
    Ok(())
}

fn children_of<'a, 'i>(node: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

/// Read a file: one [`Statement`] per account, in the file's order.
pub fn read(bytes: &[u8]) -> Result<Vec<Statement>, ValidationError> {
    if bytes.starts_with(b"PK") {
        return Err(ValidationError::new("bank-file-zip"));
    }
    let (xml, _) = tiny_core::csv::decode(bytes);
    let options = ParsingOptions { allow_dtd: false, nodes_limit: MAX_NODES, ..ParsingOptions::default() };
    let doc = Document::parse_with_options(&xml, options).map_err(|_| ValidationError::new("bank-file-not-camt"))?;
    let root = doc.root_element();
    let blocks: Vec<Node> = children_of(root, "BkToCstmrStmt")
        .flat_map(|m| children_of(m, "Stmt"))
        .chain(children_of(root, "BkToCstmrAcctRpt").flat_map(|m| children_of(m, "Rpt")))
        .collect();
    if blocks.is_empty() {
        return Err(ValidationError::new("bank-file-not-camt"));
    }
    let mut out: Vec<Statement> = Vec::new();
    for block in blocks {
        let iban = text(block, &["Acct", "Id", "IBAN"]);
        let account = compact(&if iban.is_empty() { text(block, &["Acct", "Id", "Othr", "Id"]) } else { iban });
        let i = out.iter().position(|s| s.account == account).unwrap_or_else(|| {
            out.push(Statement { account, ..Statement::default() });
            out.len() - 1
        });
        let statement = &mut out[i];
        for entry in children_of(block, "Ntry") {
            read_entry(entry, statement)?;
        }
        // The period it states, the closing balance, or the last entry.
        let closing =
            children_of(block, "Bal").filter(|b| text(*b, &["Tp", "CdOrPrtry", "Cd"]) == "CLBD").filter_map(|b| date_at(b, "Dt")).max();
        let period = date(&text(block, &["FrToDt", "ToDtTm"])).or_else(|| date(&text(block, &["FrToDt", "ToDt"])));
        let last = statement.entries.iter().map(|e| e.booked_on).max();
        statement.through = [statement.through, closing, period, last].into_iter().flatten().max();
    }
    if out.iter().map(|s| s.entries.len()).sum::<usize>() > MAX_ENTRIES {
        return Err(ValidationError::new("bank-file-too-many").arg("max", MAX_ENTRIES.to_string()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(message: &str, block: &str, body: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.05x"><{message}><GrpHdr><MsgId>1</MsgId></GrpHdr>
<{block}><Acct><Id><IBAN>DE89 3704 0044 0532 0130 00</IBAN></Id></Acct>{body}</{block}></{message}></Document>"#
        )
    }
    fn v02(body: &str) -> Vec<Statement> {
        read(doc("BkToCstmrStmt", "Stmt", body).as_bytes()).unwrap()
    }
    fn day(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn version_02() {
        let s = v02(r#"
<Bal><Tp><CdOrPrtry><Cd>CLBD</Cd></CdOrPrtry></Tp><Amt Ccy="EUR">9.00</Amt><Dt><Dt>2027-03-14</Dt></Dt></Bal>
<Ntry><Amt Ccy="EUR">1190.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts>BOOK</Sts><BookgDt><Dt>2027-03-10</Dt></BookgDt>
<AcctSvcrRef>R1</AcctSvcrRef><NtryDtls><TxDtls><Refs><EndToEndId>NOTPROVIDED</EndToEndId></Refs>
<RltdPties><Dbtr><Nm>Acme GmbH</Nm></Dbtr><DbtrAcct><Id><IBAN>DE02120300000000202051</IBAN></Id></DbtrAcct></RltdPties>
<RmtInf><Ustrd>Rechnung RE-2027-00</Ustrd><Ustrd>12
  danke</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
<Ntry><Amt Ccy="EUR">5</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts>BOOK</Sts><BookgDt><DtTm>2027-03-11T10:00:00+01:00</DtTm></BookgDt>
<AddtlNtryInf>Fee</AddtlNtryInf></Ntry>
<Ntry><Amt Ccy="EUR">7.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts>PDNG</Sts></Ntry>"#);
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].account.as_str(), s[0].pending, s[0].through), ("DE89370400440532013000", 1, Some(day("2027-03-14"))));
        assert_eq!(
            s[0].entries[0],
            Entry {
                booked_on: day("2027-03-10"),
                amount_cents: 119_000,
                currency: "EUR".into(),
                name: "Acme GmbH".into(),
                iban: "DE02120300000000202051".into(),
                purpose: "Rechnung RE-2027-00 12 danke".into(),
                reference: "R1".into(),
            }
        );
        assert_eq!((s[0].entries[1].amount_cents, s[0].entries[1].purpose.as_str()), (-500, "Fee"));
    }

    #[test]
    fn version_08_interim_report() {
        let xml = doc(
            "BkToCstmrAcctRpt",
            "Rpt",
            r#"<Ntry><Amt Ccy="EUR">20.5</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts><BookgDt><Dt>2027-03-10</Dt></BookgDt>
<NtryDtls><TxDtls><Refs><EndToEndId>RE-2027-0001</EndToEndId></Refs><RltdPties><Dbtr><Pty><Nm>Beta AG</Nm></Pty></Dbtr></RltdPties>
</TxDtls></NtryDtls></Ntry>
<Ntry><Amt Ccy="EUR">1.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>PDNG</Cd></Sts></Ntry>"#,
        );
        let s = read(xml.as_bytes()).unwrap();
        assert_eq!((s[0].entries.len(), s[0].pending), (1, 1));
        let e = &s[0].entries[0];
        assert_eq!((e.amount_cents, e.name.as_str(), e.purpose.as_str()), (2050, "Beta AG", "RE-2027-0001"));
    }

    #[test]
    fn collective_bookings_are_split_only_if_they_add_up() {
        let tx = |amt: &str, name: &str| {
            format!(
                r#"<TxDtls><AmtDtls><TxAmt><Amt Ccy="EUR">{amt}</Amt></TxAmt></AmtDtls><RltdPties><Dbtr><Nm>{name}</Nm></Dbtr></RltdPties>
<RmtInf><Ustrd>for {name}</Ustrd></RmtInf></TxDtls>"#
            )
        };
        let entry = |details: String| {
            format!(
                r#"<Ntry><Amt Ccy="EUR">30.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts>BOOK</Sts><BookgDt><Dt>2027-03-10</Dt></BookgDt>
<NtryDtls>{details}</NtryDtls></Ntry>"#
            )
        };
        let split = v02(&entry(tx("10.00", "A") + &tx("20.00", "B")));
        let got: Vec<_> = split[0].entries.iter().map(|e| (e.amount_cents, e.name.as_str())).collect();
        assert_eq!(got, [(1000, "A"), (2000, "B")]);

        let whole = v02(&entry(tx("10.00", "A") + &tx("15.00", "B")));
        assert_eq!(whole[0].entries.len(), 1);
        assert_eq!((whole[0].entries[0].amount_cents, whole[0].entries[0].purpose.as_str()), (3000, "for A for B"));
    }

    #[test]
    fn a_returned_payment_of_ours_names_the_other_side() {
        let s = v02(r#"<Ntry><Amt Ccy="EUR">10.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><RvslInd>true</RvslInd><Sts>BOOK</Sts>
<BookgDt><Dt>2027-03-10</Dt></BookgDt><NtryDtls><TxDtls><RltdPties><Dbtr><Nm>We</Nm></Dbtr><Cdtr><Nm>Supplier</Nm></Cdtr></RltdPties>
</TxDtls></NtryDtls></Ntry>"#);
        assert_eq!((s[0].entries[0].amount_cents, s[0].entries[0].name.as_str()), (1000, "Supplier"));
    }

    #[test]
    fn latin_1_files_are_read() {
        let xml = doc(
            "BkToCstmrStmt",
            "Stmt",
            r#"<Ntry><Amt Ccy="EUR">1.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts>BOOK</Sts><BookgDt><Dt>2027-03-10</Dt></BookgDt>
<AddtlNtryInf>Müller</AddtlNtryInf></Ntry>"#,
        );
        let bytes: Vec<u8> = xml.chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
        assert_eq!(read(&bytes).unwrap()[0].entries[0].purpose, "Müller");
    }

    #[test]
    fn other_files_are_refused() {
        let code = |b: &[u8]| read(b).unwrap_err().code;
        assert_eq!(code(b"PK\x03\x04"), "bank-file-zip");
        assert_eq!(code(b"Datum;Betrag\n1;2"), "bank-file-not-camt");
        assert_eq!(code(b"<html/>"), "bank-file-not-camt");
        assert_eq!(code(b"<!DOCTYPE d [<!ENTITY a \"aa\">]><Document>&a;</Document>"), "bank-file-not-camt");
        let bad = doc("BkToCstmrStmt", "Stmt", "<Ntry><Amt Ccy=\"EUR\">1.005</Amt><CdtDbtInd>CRDT</CdtDbtInd></Ntry>");
        assert_eq!(code(bad.as_bytes()), "bank-file-invalid");
    }

    #[test]
    fn amounts() {
        for (s, want) in
            [("1", Some(100)), ("1.5", Some(150)), ("0.01", Some(1)), ("12.34000", Some(1234)), ("1.005", None), ("-1", None), ("", None)]
        {
            assert_eq!(cents(s), want, "{s}");
        }
    }
}
