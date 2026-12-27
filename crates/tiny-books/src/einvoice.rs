//! Reading e-invoices (ADR 87): XRechnung and other EN 16931 invoices in
//! both syntaxes (CII and UBL), and the XML inside a ZUGFeRD or Factur-X
//! PDF. No model is involved.
//!
//! The files come from strangers. DTDs are refused, sizes, nodes and
//! decompression are limited, and whatever doesn't fit into a receipt is
//! left out. What is read is a suggestion until a person checks it.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use lopdf::{Dictionary, LoadOptions, Object};
use roxmltree::{Document, Node, ParsingOptions};
use tiny_books_api::*;
use tokio::sync::Semaphore;

/// The largest XML that is read; real ones have a few dozen kilobytes.
const MAX_XML_BYTES: usize = 10_000_000;
const MAX_NODES: u32 = 300_000;
/// The largest PDF searched for an e-invoice.
const MAX_PDF_BYTES: usize = 15_000_000;
/// How deep a PDF object is searched for its attachments.
const MAX_DEPTH: usize = 8;
/// The names the ZUGFeRD and Factur-X standards prescribe, newest first.
const NAMES: &[&str] = &["factur-x.xml", "xrechnung.xml", "zugferd-invoice.xml"];
const TIMEOUT: Duration = Duration::from_secs(10);

/// What a file turned out to be.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// No e-invoice.
    Nothing,
    /// It claims to be one, but we can't read it.
    Unreadable,
    Invoice(Box<EInvoice>),
}

/// Look for an e-invoice in a file of this type, beside the request
/// threads: a few at a time, and none for longer than a moment. A PDF
/// that takes too long is taken as an ordinary one.
pub async fn read(content_type: &str, content: Vec<u8>) -> Found {
    static SLOTS: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(2)));
    let pdf = match content_type {
        "application/pdf" => true,
        "application/xml" => false,
        _ => return Found::Nothing,
    };
    let work = async {
        let slot = SLOTS.clone().acquire_owned().await.ok()?;
        tokio::task::spawn_blocking(move || {
            // Held until the work is done, also when nobody waits any more.
            let _slot = slot;
            if pdf {
                in_pdf(&content)
            } else {
                in_xml(&content)
            }
        })
        .await
        .ok()
    };
    match tokio::time::timeout(TIMEOUT, work).await {
        Ok(Some(found)) => found,
        _ => {
            tracing::warn!("looking for an e-invoice took too long or failed");
            if pdf {
                Found::Nothing
            } else {
                Found::Unreadable
            }
        }
    }
}

/// A file that is XML: anything but an invoice counts as unreadable,
/// because nothing else is handed in as XML.
fn in_xml(content: &[u8]) -> Found {
    parse(content).map_or(Found::Unreadable, |i| Found::Invoice(Box::new(i)))
}

// ---- PDF ----

fn in_pdf(content: &[u8]) -> Found {
    if content.len() > MAX_PDF_BYTES {
        return Found::Nothing;
    }
    let Ok(doc) = lopdf::Document::load_mem_with_options(content, LoadOptions::with_max_decompressed_size(MAX_XML_BYTES)) else {
        return Found::Nothing;
    };
    let mut files = Vec::new();
    for object in doc.objects.values() {
        attachments(object, 0, &mut files);
    }
    let named = NAMES.iter().find_map(|n| files.iter().find(|(name, _)| name == n));
    let read = |spec: &Dictionary| -> Option<EInvoice> {
        let file = spec.get(b"EF").ok().and_then(|o| doc.dereference(o).ok()).and_then(|(_, o)| o.as_dict().ok())?;
        let stream = file.get(b"F").or_else(|_| file.get(b"UF")).ok().and_then(|o| doc.dereference(o).ok())?.1.as_stream().ok()?;
        parse(&stream.get_plain_content_with_limit(MAX_XML_BYTES).ok()?)
    };
    let found = |i: EInvoice| Found::Invoice(Box::new(EInvoice { embedded: true, ..i }));
    match named {
        Some((_, spec)) => read(spec).map_or(Found::Unreadable, found),
        // Under another name it may be anything, so only an invoice counts.
        None => files.iter().filter(|(name, _)| name.ends_with(".xml")).take(5).find_map(|(_, s)| read(s)).map_or(Found::Nothing, found),
    }
}

/// Every attachment in the object, with its name in lower case.
fn attachments<'a>(object: &'a Object, depth: usize, out: &mut Vec<(String, &'a Dictionary)>) {
    if depth > MAX_DEPTH {
        return;
    }
    let dict = match object {
        Object::Dictionary(d) => d,
        Object::Stream(s) => &s.dict,
        Object::Array(list) => return list.iter().for_each(|o| attachments(o, depth + 1, out)),
        _ => return,
    };
    if dict.has(b"EF") {
        let name = dict.get(b"UF").or_else(|_| dict.get(b"F")).and_then(Object::as_str).map(pdf_text).unwrap_or_default();
        out.push((name.to_lowercase(), dict));
    } else {
        dict.iter().for_each(|(_, o)| attachments(o, depth + 1, out));
    }
}

fn pdf_text(bytes: &[u8]) -> String {
    match bytes.strip_prefix(b"\xFE\xFF") {
        Some(rest) => String::from_utf16_lossy(&rest.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()),
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

// ---- XML ----

/// The child elements with this local name; prefixes differ by software.
fn children<'a, 'i>(node: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

fn at<'a, 'i>(node: Node<'a, 'i>, path: &[&'a str]) -> Option<Node<'a, 'i>> {
    path.iter().try_fold(node, |n, name| children(n, name).next())
}

/// The element's text on one line, at most as long as a receipt's texts.
fn clean(node: Node<'_, '_>) -> String {
    let text = node.text().unwrap_or_default();
    let line = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    line.chars().take(MAX_TEXT).collect::<String>().trim_end().to_string()
}

fn text(node: Node<'_, '_>, path: &[&str]) -> String {
    let mut n = node;
    for name in path {
        match n.children().find(|c| c.is_element() && c.tag_name().name() == *name) {
            Some(c) => n = c,
            None => return String::new(),
        }
    }
    clean(n)
}

/// A decimal number in hundredths, rounded half away from zero.
fn hundredths(s: &str) -> Option<i64> {
    let s = s.trim();
    let (negative, digits) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    let plain = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    if !plain(whole) || !plain(part) || (whole.is_empty() && part.is_empty()) || whole.len() > 15 {
        return None;
    }
    let digit = |i: usize| part.as_bytes().get(i).map_or(0, |b| i64::from(b - b'0'));
    let n = whole.parse().unwrap_or(0) * 100 + digit(0) * 10 + digit(1) + i64::from(digit(2) >= 5);
    Some(if negative { -n } else { n })
}

fn cents(node: Node<'_, '_>, path: &[&str]) -> Option<i64> {
    hundredths(&text(node, path)).filter(|c| c.abs() <= MAX_CENTS)
}

/// `2027-03-01` or `20270301`, as the day it is; a time zone is dropped.
fn day(s: &str) -> Option<String> {
    let digits = |s: &str| s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit());
    let iso = if digits(s) { format!("{}-{}-{}", &s[..4], &s[4..6], &s[6..]) } else { s.get(..10)?.to_string() };
    check_date(&iso).is_ok().then_some(iso)
}

fn date(node: Node<'_, '_>, path: &[&str]) -> Option<String> {
    day(&text(node, path))
}

/// The invoice in an XML file, or `None` when it isn't one.
fn parse(bytes: &[u8]) -> Option<EInvoice> {
    if bytes.len() > MAX_XML_BYTES {
        return None;
    }
    let (xml, _) = tiny_core::csv::decode(bytes);
    let options = ParsingOptions { allow_dtd: false, nodes_limit: MAX_NODES, ..ParsingOptions::default() };
    let doc = Document::parse_with_options(&xml, options).ok()?;
    let root = doc.root_element();
    let mut i = match (root.tag_name().name(), root.tag_name().namespace().unwrap_or_default()) {
        ("CrossIndustryInvoice", "urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100") => cii(root)?,
        ("Invoice", "urn:oasis:names:specification:ubl:schema:xsd:Invoice-2") => ubl(root, false)?,
        ("CreditNote", "urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2") => ubl(root, true)?,
        _ => return None,
    };
    // An invoice without a number or a total says nothing.
    if i.number.is_empty() || i.total_cents.is_none() {
        return None;
    }
    if i.credit_note && i.total_cents > Some(0) {
        turn(&mut i);
    }
    Some(i)
}

/// The document types of EN 16931 that give money back (UNTDID 1001).
fn is_credit(code: &str) -> bool {
    ["81", "83", "261", "262", "296", "308", "381", "396", "420", "458", "532"].contains(&code)
}

/// A credit note states what is given back as positive amounts; for us
/// it is a receipt with negative ones.
fn turn(i: &mut EInvoice) {
    let totals = [&mut i.total_cents, &mut i.prepaid_cents, &mut i.payable_cents].into_iter().flatten();
    let lines = i.lines.iter_mut().filter_map(|l| l.net_cents.as_mut());
    let taxes = i.taxes.iter_mut().flat_map(|t| [&mut t.net_cents, &mut t.tax_cents]);
    totals.chain(lines).chain(taxes).for_each(|c| *c = -*c);
}

/// Address lines that aren't empty, on one line.
fn joined(parts: &[String]) -> String {
    parts.iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(", ")
}

fn cii(root: Node<'_, '_>) -> Option<EInvoice> {
    const DAY: &str = "DateTimeString";
    let document = at(root, &["ExchangedDocument"])?;
    let trade = at(root, &["SupplyChainTradeTransaction"])?;
    let agreement = at(trade, &["ApplicableHeaderTradeAgreement"])?;
    let settlement = at(trade, &["ApplicableHeaderTradeSettlement"])?;
    let sums = at(settlement, &["SpecifiedTradeSettlementHeaderMonetarySummation"])?;
    let party = |name: &str| {
        let Some(p) = agreement.children().find(|c| c.tag_name().name() == name) else {
            return EParty::default();
        };
        let vat = children(p, "SpecifiedTaxRegistration").filter_map(|r| at(r, &["ID"])).find(|id| id.attribute("schemeID") == Some("VA"));
        let place = |part| text(p, &["PostalTradeAddress", part]);
        EParty {
            name: text(p, &["Name"]),
            vat_id: vat.map(clean).unwrap_or_default(),
            address: joined(&[
                place("LineOne"),
                format!("{} {}", place("PostcodeCode"), place("CityName")).trim().into(),
                place("CountryID"),
            ]),
        }
    };
    let delivered = date(trade, &["ApplicableHeaderTradeDelivery", "ActualDeliverySupplyChainEvent", "OccurrenceDateTime", DAY]);
    let period = |edge| date(settlement, &["BillingSpecifiedPeriod", edge, DAY]);
    let lines: Vec<Node> = children(trade, "IncludedSupplyChainTradeLineItem").collect();
    Some(EInvoice {
        syntax: "cii".into(),
        credit_note: is_credit(&text(document, &["TypeCode"])),
        number: text(document, &["ID"]),
        issue_date: date(document, &["IssueDateTime", DAY]),
        due_date: children(settlement, "SpecifiedTradePaymentTerms").find_map(|t| date(t, &["DueDateDateTime", DAY])),
        service_from: period("StartDateTime").or_else(|| delivered.clone()),
        service_to: period("EndDateTime").or(delivered),
        currency: text(settlement, &["InvoiceCurrencyCode"]),
        seller: party("SellerTradeParty"),
        buyer: party("BuyerTradeParty"),
        lines_total: lines.len() as i64,
        lines: lines
            .into_iter()
            .take(MAX_EINVOICE_LINES)
            .map(|l| ELine {
                text: text(l, &["SpecifiedTradeProduct", "Name"]),
                quantity: text(l, &["SpecifiedLineTradeDelivery", "BilledQuantity"]),
                net_cents: cents(l, &["SpecifiedLineTradeSettlement", "SpecifiedTradeSettlementLineMonetarySummation", "LineTotalAmount"]),
            })
            .collect(),
        taxes: children(settlement, "ApplicableTradeTax")
            .take(MAX_TAX_LINES)
            .filter_map(|t| {
                Some(ETax {
                    category: text(t, &["CategoryCode"]),
                    rate_bp: hundredths(&text(t, &["RateApplicablePercent"])).unwrap_or(0),
                    net_cents: cents(t, &["BasisAmount"])?,
                    tax_cents: cents(t, &["CalculatedAmount"])?,
                    reason: text(t, &["ExemptionReason"]),
                })
            })
            .collect(),
        total_cents: cents(sums, &["GrandTotalAmount"]),
        prepaid_cents: cents(sums, &["TotalPrepaidAmount"]).filter(|c| *c != 0),
        payable_cents: cents(sums, &["DuePayableAmount"]),
        iban: children(settlement, "SpecifiedTradeSettlementPaymentMeans")
            .map(|m| text(m, &["PayeePartyCreditorFinancialAccount", "IBANID"]))
            .find(|i| !i.is_empty())
            .unwrap_or_default(),
        notes: children(document, "IncludedNote").map(|n| text(n, &["Content"])).filter(|n| !n.is_empty()).take(10).collect(),
        embedded: false,
    })
}

fn ubl(root: Node<'_, '_>, credit_note: bool) -> Option<EInvoice> {
    let sums = at(root, &["LegalMonetaryTotal"])?;
    let (code, line, quantity) = match credit_note {
        true => ("CreditNoteTypeCode", "CreditNoteLine", "CreditedQuantity"),
        false => ("InvoiceTypeCode", "InvoiceLine", "InvoicedQuantity"),
    };
    let currency = text(root, &["DocumentCurrencyCode"]);
    let party = |role: &str| {
        let Some(p) = root.children().find(|c| c.tag_name().name() == role).and_then(|r| at(r, &["Party"])) else {
            return EParty::default();
        };
        let legal = text(p, &["PartyLegalEntity", "RegistrationName"]);
        let place = |part| text(p, &["PostalAddress", part]);
        EParty {
            name: if legal.is_empty() { text(p, &["PartyName", "Name"]) } else { legal },
            vat_id: children(p, "PartyTaxScheme")
                .find(|t| text(*t, &["TaxScheme", "ID"]) == "VAT")
                .map(|t| text(t, &["CompanyID"]))
                .unwrap_or_default(),
            address: joined(&[
                place("StreetName"),
                format!("{} {}", place("PostalZone"), place("CityName")).trim().into(),
                text(p, &["PostalAddress", "Country", "IdentificationCode"]),
            ]),
        }
    };
    // A second total may give the tax in the accounting currency.
    let taxes = children(root, "TaxTotal")
        .filter(|t| at(*t, &["TaxAmount"]).and_then(|a| a.attribute("currencyID")).is_none_or(|c| c == currency))
        .flat_map(|t| children(t, "TaxSubtotal"))
        .take(MAX_TAX_LINES)
        .filter_map(|t| {
            Some(ETax {
                category: text(t, &["TaxCategory", "ID"]),
                rate_bp: hundredths(&text(t, &["TaxCategory", "Percent"])).unwrap_or(0),
                net_cents: cents(t, &["TaxableAmount"])?,
                tax_cents: cents(t, &["TaxAmount"])?,
                reason: text(t, &["TaxCategory", "TaxExemptionReason"]),
            })
        })
        .collect();
    let delivered = date(root, &["Delivery", "ActualDeliveryDate"]);
    let lines: Vec<Node> = children(root, line).collect();
    Some(EInvoice {
        syntax: "ubl".into(),
        credit_note: credit_note || is_credit(&text(root, &[code])),
        number: text(root, &["ID"]),
        issue_date: date(root, &["IssueDate"]),
        due_date: date(root, &["DueDate"]).or_else(|| date(root, &["PaymentMeans", "PaymentDueDate"])),
        service_from: date(root, &["InvoicePeriod", "StartDate"]).or_else(|| delivered.clone()),
        service_to: date(root, &["InvoicePeriod", "EndDate"]).or(delivered),
        seller: party("AccountingSupplierParty"),
        buyer: party("AccountingCustomerParty"),
        lines_total: lines.len() as i64,
        lines: lines
            .into_iter()
            .take(MAX_EINVOICE_LINES)
            .map(|l| ELine {
                text: text(l, &["Item", "Name"]),
                quantity: text(l, &[quantity]),
                net_cents: cents(l, &["LineExtensionAmount"]),
            })
            .collect(),
        taxes,
        total_cents: cents(sums, &["TaxInclusiveAmount"]),
        prepaid_cents: cents(sums, &["PrepaidAmount"]).filter(|c| *c != 0),
        payable_cents: cents(sums, &["PayableAmount"]),
        iban: children(root, "PaymentMeans").map(|m| text(m, &["PayeeFinancialAccount", "ID"])).find(|i| !i.is_empty()).unwrap_or_default(),
        notes: children(root, "Note").map(clean).filter(|n| !n.is_empty()).take(10).collect(),
        currency,
        embedded: false,
    })
}

// ---- From the e-invoice to the receipt ----

/// The tax case the categories of the e-invoice stand for. A mixed one
/// is an ordinary invoice with some lines free of tax.
fn tax_case(i: &EInvoice) -> &'static str {
    let mut categories = i.taxes.iter().map(|t| t.category.as_str());
    let Some(first) = categories.next().filter(|first| categories.all(|c| c == *first)) else {
        return "standard";
    };
    let says = |t: &str| i.taxes.iter().map(|t| &t.reason).chain(&i.notes).any(|r| r.to_lowercase().contains(t));
    match first {
        "E" | "O" if says("kleinunternehmer") || says("§ 19") || says("§19") => "small_business",
        "E" | "O" => "exempt",
        "AE" => "reverse_charge",
        "K" => "intra_community",
        "G" => "import",
        _ => "standard",
    }
}

/// The receipt's details as the e-invoice gives them. `current` keeps
/// what an e-invoice doesn't say.
pub fn suggest(i: &EInvoice, current: &Receipt) -> ReceiptInput {
    // One line per rate: categories with the same rate belong together.
    let mut taxes: Vec<TaxLine> = Vec::new();
    for t in &i.taxes {
        let line = match taxes.iter_mut().find(|l| l.rate_bp == t.rate_bp) {
            Some(line) => line,
            None => taxes.push_mut(TaxLine { rate_bp: t.rate_bp, ..Default::default() }),
        };
        line.net_cents += t.net_cents;
        line.tax_cents += t.tax_cents;
        line.gross_cents = line.net_cents + line.tax_cents;
    }
    let mut input = ReceiptInput {
        revision: current.revision,
        supplier: i.seller.name.clone(),
        supplier_vat_id: Some(i.seller.vat_id.replace(' ', "")).filter(|v| v.chars().count() <= 20).unwrap_or_default(),
        number: i.number.clone(),
        receipt_date: i.issue_date.clone(),
        service_from: i.service_from.clone(),
        service_to: i.service_to.clone(),
        currency: i.currency.clone(),
        total_cents: i.total_cents,
        tax_case: tax_case(i).into(),
        taxes,
        note: current.note.clone(),
        category_id: current.category_id,
        project_id: current.project_id,
        booked_cents: current.booked_cents,
        paid_on_the_spot: false,
    }
    .normalized();
    // What can't be right is left for the person to type in.
    if input.service_from > input.service_to && input.service_to.is_some() {
        (input.service_from, input.service_to) = (None, None);
    }
    if input.currency.len() != 3 || !input.currency.bytes().all(|b| b.is_ascii_uppercase()) {
        input.currency = current.currency.clone();
    }
    if input.validate().is_err() {
        input.taxes.clear();
    }
    input
}

/// Which details of the receipt say something else than its e-invoice:
/// names of fields, as in the history.
pub fn differences(i: &EInvoice, r: &Receipt) -> Vec<&'static str> {
    let says = suggest(i, r);
    [
        ("number", says.number != r.number),
        ("date", says.receipt_date != r.receipt_date),
        ("currency", says.currency != r.currency),
        ("total", says.total_cents != r.total_cents),
        ("taxes", !says.taxes.is_empty() && says.taxes != r.taxes),
    ]
    .into_iter()
    .filter_map(|(field, differs)| differs.then_some(field))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const UBL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ubl:Invoice xmlns:ubl="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"
  xmlns:cac="urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2"
  xmlns:cbc="urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2">
 <cbc:ID>R 2027/7</cbc:ID><cbc:IssueDate>2027-03-05</cbc:IssueDate><cbc:DueDate>2027-03-19</cbc:DueDate>
 <cbc:InvoiceTypeCode>380</cbc:InvoiceTypeCode><cbc:Note>Thank  you
 very much</cbc:Note><cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>
 <cac:AccountingSupplierParty><cac:Party><cac:PartyName><cbc:Name>Brand</cbc:Name></cac:PartyName>
  <cac:PostalAddress><cbc:StreetName>Weg 1</cbc:StreetName><cbc:CityName>Bonn</cbc:CityName><cbc:PostalZone>53111</cbc:PostalZone>
   <cac:Country><cbc:IdentificationCode>DE</cbc:IdentificationCode></cac:Country></cac:PostalAddress>
  <cac:PartyTaxScheme><cbc:CompanyID>12/345</cbc:CompanyID><cac:TaxScheme><cbc:ID>FC</cbc:ID></cac:TaxScheme></cac:PartyTaxScheme>
  <cac:PartyTaxScheme><cbc:CompanyID>DE 123456789</cbc:CompanyID><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:PartyTaxScheme>
  <cac:PartyLegalEntity><cbc:RegistrationName>Muster &amp; Co. KG</cbc:RegistrationName></cac:PartyLegalEntity></cac:Party></cac:AccountingSupplierParty>
 <cac:Delivery><cbc:ActualDeliveryDate>2027-03-01</cbc:ActualDeliveryDate></cac:Delivery>
 <cac:PaymentMeans><cac:PayeeFinancialAccount><cbc:ID>DE02</cbc:ID></cac:PayeeFinancialAccount></cac:PaymentMeans>
 <cac:TaxTotal><cbc:TaxAmount currencyID="EUR">20.40</cbc:TaxAmount>
  <cac:TaxSubtotal><cbc:TaxableAmount>100.00</cbc:TaxableAmount><cbc:TaxAmount>19.00</cbc:TaxAmount>
   <cac:TaxCategory><cbc:ID>S</cbc:ID><cbc:Percent>19</cbc:Percent></cac:TaxCategory></cac:TaxSubtotal>
  <cac:TaxSubtotal><cbc:TaxableAmount>20.00</cbc:TaxableAmount><cbc:TaxAmount>1.40</cbc:TaxAmount>
   <cac:TaxCategory><cbc:ID>S</cbc:ID><cbc:Percent>7.0</cbc:Percent></cac:TaxCategory></cac:TaxSubtotal></cac:TaxTotal>
 <cac:TaxTotal><cbc:TaxAmount currencyID="USD">22.00</cbc:TaxAmount></cac:TaxTotal>
 <cac:LegalMonetaryTotal><cbc:TaxInclusiveAmount>140.40</cbc:TaxInclusiveAmount><cbc:PrepaidAmount>40.40</cbc:PrepaidAmount>
  <cbc:PayableAmount>100.00</cbc:PayableAmount></cac:LegalMonetaryTotal>
 <cac:InvoiceLine><cbc:InvoicedQuantity>2</cbc:InvoicedQuantity><cbc:LineExtensionAmount>100.00</cbc:LineExtensionAmount>
  <cac:Item><cbc:Name>Paper</cbc:Name></cac:Item></cac:InvoiceLine>
 <cac:InvoiceLine><cbc:LineExtensionAmount>20.00</cbc:LineExtensionAmount><cac:Item><cbc:Name>Book</cbc:Name></cac:Item></cac:InvoiceLine>
</ubl:Invoice>"#;

    fn invoice(found: Found) -> EInvoice {
        match found {
            Found::Invoice(i) => *i,
            other => panic!("{other:?}"),
        }
    }

    fn line(rate_bp: i64, net_cents: i64, tax_cents: i64) -> TaxLine {
        TaxLine { rate_bp, net_cents, tax_cents, gross_cents: net_cents + tax_cents }
    }

    #[test]
    fn ubl_is_read() {
        let i = invoice(in_xml(UBL.as_bytes()));
        assert_eq!((i.syntax.as_str(), i.number.as_str(), i.currency.as_str()), ("ubl", "R 2027/7", "EUR"));
        assert_eq!((i.seller.name.as_str(), i.seller.address.as_str()), ("Muster & Co. KG", "Weg 1, 53111 Bonn, DE"));
        assert_eq!((i.lines.len(), i.lines_total, i.lines[0].quantity.as_str()), (2, 2, "2"));
        assert_eq!((i.prepaid_cents, i.payable_cents, i.notes[0].as_str()), (Some(4040), Some(10_000), "Thank you very much"));

        let r = suggest(&i, &Receipt { note: "mine".into(), ..Default::default() });
        assert_eq!((r.supplier_vat_id.as_str(), r.note.as_str(), r.tax_case.as_str()), ("DE123456789", "mine", "standard"));
        assert_eq!((r.receipt_date.as_deref(), r.service_from.as_deref()), (Some("2027-03-05"), Some("2027-03-01")));
        // The whole amount, not what a down payment left of it.
        assert_eq!((r.total_cents, r.taxes.clone()), (Some(14_040), vec![line(1900, 10_000, 1900), line(700, 2000, 140)]));
        assert_eq!(r.validate(), Ok(()));
    }

    #[test]
    fn a_credit_note_is_negative_once() {
        let credit = UBL
            .replace("Invoice-2", "CreditNote-2")
            .replace("ubl:Invoice", "ubl:CreditNote")
            .replace("InvoiceLine", "CreditNoteLine")
            .replace("InvoicedQuantity", "CreditedQuantity")
            .replace("InvoiceTypeCode>380", "CreditNoteTypeCode>381")
            .replace("InvoiceTypeCode", "CreditNoteTypeCode");
        let i = invoice(in_xml(credit.as_bytes()));
        assert_eq!((i.total_cents, i.taxes[0].tax_cents, i.lines[0].net_cents), (Some(-14_040), -1900, Some(-10_000)));
        // Some software writes the minus itself.
        let minus = UBL.replace("Code>380", "Code>381").replace("140.40", "-140.40").replace(">100.00<", ">-100.00<");
        assert_eq!(invoice(in_xml(minus.as_bytes())).total_cents, Some(-14_040));
    }

    #[test]
    fn what_makes_no_sense_is_left_out() {
        let odd = UBL
            .replace("2027-03-05", "2027-02-30")
            .replace("<cbc:DocumentCurrencyCode>EUR", "<cbc:DocumentCurrencyCode>Euro")
            .replace("currencyID=\"EUR\"", "currencyID=\"Euro\"")
            .replace(">7.0<", ">700<");
        let r = suggest(&invoice(in_xml(odd.as_bytes())), &Receipt { currency: "CHF".into(), ..Default::default() });
        assert_eq!((r.receipt_date.as_deref(), r.currency.as_str(), r.taxes.len()), (None, "CHF", 0));
        assert_eq!(r.validate(), Ok(()));
        // Names are cut to what a receipt holds.
        let long = UBL.replace("Muster &amp; Co. KG", &"ä".repeat(5000));
        assert_eq!(invoice(in_xml(long.as_bytes())).seller.name.chars().count(), MAX_TEXT);
    }

    #[test]
    fn tax_cases_from_categories() {
        let case = |category: &str, reason: &str| {
            let tax = ETax { category: category.into(), reason: reason.into(), ..Default::default() };
            tax_case(&EInvoice { taxes: vec![tax], ..Default::default() })
        };
        assert_eq!(case("S", ""), "standard");
        assert_eq!(case("E", "§ 4 Nr. 21 UStG"), "exempt");
        assert_eq!(case("E", "Kein Ausweis von Umsatzsteuer, § 19 UStG"), "small_business");
        assert_eq!(case("AE", ""), "reverse_charge");
        assert_eq!(case("K", ""), "intra_community");
        assert_eq!(case("G", ""), "import");
        assert_eq!(case("", ""), "standard");
    }

    #[test]
    fn hostile_and_foreign_xml_is_unreadable() {
        let dtd = UBL.replacen("<ubl:Invoice", "<!DOCTYPE x [<!ENTITY a \"aaaa\">]><ubl:Invoice", 1);
        let deep = format!("<?xml version=\"1.0\"?>{}", "<a>".repeat(200_000));
        let closed = format!("<?xml version=\"1.0\"?>{}{}", "<a>".repeat(20_000), "</a>".repeat(20_000));
        let other = UBL.replace("xsd:Invoice-2", "xsd:Order-2");
        let cut = &UBL[..UBL.len() / 2];
        let unnumbered = UBL.replace("R 2027/7", " ");
        for bad in [dtd.as_str(), &deep, &closed, &other, cut, &unnumbered, "<?xml version=\"1.0\"?><Invoice/>"] {
            assert_eq!(in_xml(bad.as_bytes()), Found::Unreadable, "{}", &bad[..60.min(bad.len())]);
        }
    }

    #[test]
    fn decimals() {
        for (s, want) in [("1", 100), ("-1.005", -101), ("0.1", 10), (".5", 50), ("12.3449", 1234), ("+3.00", 300)] {
            assert_eq!(hundredths(s), Some(want), "{s}");
        }
        for s in ["", ".", "1,00", "1e5", "--1", "NaN", "9999999999999999"] {
            assert_eq!(hundredths(s), None, "{s}");
        }
        assert_eq!((day("20270301"), day("2027-03-01+01:00")), (Some("2027-03-01".into()), Some("2027-03-01".into())));
        assert_eq!((day("2027-02-30"), day("ääääääää"), day("")), (None, None, None));
    }

    /// A PDF with one attachment.
    fn pdf(name: Object, xml: &[u8]) -> Vec<u8> {
        use lopdf::{dictionary, Stream};
        let mut doc = lopdf::Document::with_version("1.7");
        let mut stream = Stream::new(dictionary! { "Type" => "EmbeddedFile" }, xml.to_vec());
        stream.compress().unwrap();
        let file = doc.add_object(stream);
        // The attachment lies directly in the catalog's name list, as some software writes it.
        let spec = dictionary! { "Type" => "Filespec", "F" => name.clone(), "UF" => name, "EF" => dictionary! { "F" => file } };
        let names = dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![Object::string_literal("x"), spec.into()] } };
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Names" => names });
        doc.trailer.set("Root", catalog);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn the_xml_inside_a_pdf() {
        let name = Object::string_literal("factur-x.xml");
        let i = invoice(in_pdf(&pdf(name.clone(), UBL.as_bytes())));
        assert!(i.embedded && i.number == "R 2027/7");
        let utf16: Vec<u8> = [0xFE, 0xFF].into_iter().chain("Factur-X.xml".encode_utf16().flat_map(u16::to_be_bytes)).collect();
        assert!(invoice(in_pdf(&pdf(Object::string_literal(utf16), UBL.as_bytes()))).embedded);
        assert!(invoice(in_pdf(&pdf(Object::string_literal("bill.xml"), UBL.as_bytes()))).embedded);

        // Broken, and a small file that unpacks to more than we take.
        assert_eq!(in_pdf(&pdf(name.clone(), b"<broken")), Found::Unreadable);
        assert_eq!(in_pdf(&pdf(name, &vec![b' '; MAX_XML_BYTES + 1])), Found::Unreadable);
        // Attachments that are something else, and PDFs that are none.
        assert_eq!(in_pdf(&pdf(Object::string_literal("data.xml"), b"<data/>")), Found::Nothing);
        assert_eq!(in_pdf(&pdf(Object::string_literal("photo.jpg"), UBL.as_bytes())), Found::Nothing);
        assert_eq!(in_pdf(b"%PDF-1.4\nnothing in here"), Found::Nothing);
    }
}
