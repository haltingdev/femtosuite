//! The e-invoice (plan B14, ADR 41): an issued invoice as UN/CEFACT
//! Cross Industry Invoice (CII, D16B) to EN 16931 with the XRechnung 3.0
//! rules. The same XML goes into the ZUGFeRD PDF.
//!
//! Written from what the invoice froze on issue: its lines and the
//! seller and buyer in its snapshot, so the document is the same every
//! time it is made. Element order follows the CII schema, which
//! requires it.

use std::fmt::Write as _;

use tiny_core::i18n::Tr;
use tiny_orders_api::{unit_code, Invoice, InvoiceLine, Party, Seller, TaxGroup};

/// XRechnung 3.0 on EN 16931 (BT-24).
pub const GUIDELINE: &str = "urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0";
/// Peppol billing process (BT-23), as XRechnung expects it.
pub const PROCESS: &str = "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0";

/// The parts of an issued invoice the XML is written from.
pub struct Document<'a> {
    pub invoice: &'a Invoice,
    pub lines: &'a [InvoiceLine],
    pub seller: &'a Seller,
    pub buyer: &'a Party,
    /// For a credit note: the invoice it corrects (BG-3).
    pub corrects: Option<&'a Corrected>,
}

/// The invoice a credit note corrects, as it was when the credit note
/// was issued (kept in its snapshot, plan B18).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Corrected {
    pub number: String,
    /// `YYYY-MM-DD`.
    pub issued_at: String,
}

/// Escape text for XML content and attribute values.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Control characters aren't allowed in XML 1.0.
            c if (c as u32) < 0x20 && !matches!(c, '\n' | '\r' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

/// Cents as a decimal amount: `-1234` → `-12.34`.
pub fn amount(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let c = cents.unsigned_abs();
    format!("{sign}{}.{:02}", c / 100, c % 100)
}

/// Thousandths as a decimal: `1500` → `1.5`, `2000` → `2`.
fn quantity(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let m = milli.unsigned_abs();
    let frac = format!("{:03}", m % 1000);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        format!("{sign}{}", m / 1000)
    } else {
        format!("{sign}{}.{frac}", m / 1000)
    }
}

/// Hundredths of a percent: `1900` → `19.00`.
fn percent(bp: i64) -> String {
    format!("{}.{:02}", bp / 100, bp % 100)
}

/// `YYYY-MM-DD` → `DD.MM.YYYY`, for the German texts.
fn german_date(d: &str) -> String {
    match (d.get(0..4), d.get(5..7), d.get(8..10)) {
        (Some(y), Some(m), Some(day)) => format!("{day}.{m}.{y}"),
        _ => d.to_string(),
    }
}

/// `YYYY-MM-DD` → CII date format 102 (`YYYYMMDD`).
fn date102(d: &str) -> String {
    d.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// The VATEX code of a category without tax, where there is one
/// (CEF list; E has none of its own, its reason is a text).
fn vatex(category: &str) -> Option<&'static str> {
    match category {
        "AE" => Some("VATEX-EU-AE"),
        "K" => Some("VATEX-EU-IC"),
        "G" => Some("VATEX-EU-G"),
        "O" => Some("VATEX-EU-O"),
        _ => None,
    }
}

/// Category O ("not subject to VAT") lines carry no rate, and the
/// document no VAT IDs (BR-O-2 to BR-O-5).
fn has_rate(category: &str) -> bool {
    category != "O"
}

/// The reason a group without tax states (BR-E-10, BR-AE-10, …): the
/// case's note from the locale file, or for exempt lines their own
/// reasons.
fn exemption_reason(doc: &Document, group: &TaxGroup, tr: &Tr) -> Option<String> {
    match group.category.as_str() {
        "S" | "Z" => None,
        "E" if doc.invoice.tax_case != "small_business" => {
            let mut reasons: Vec<&str> = Vec::new();
            for l in doc.lines.iter().filter(|l| l.tax_category == "E") {
                let r = l.exemption_reason.trim();
                if !r.is_empty() && !reasons.contains(&r) {
                    reasons.push(r);
                }
            }
            Some(reasons.join("; "))
        }
        _ => Some(tr.t(&format!("einvoice-reason-{}", doc.invoice.tax_case))),
    }
}

fn address(x: &mut String, street: &str, postcode: &str, city: &str, country: &str) {
    x.push_str("<ram:PostalTradeAddress>");
    if !postcode.trim().is_empty() {
        let _ = write!(x, "<ram:PostcodeCode>{}</ram:PostcodeCode>", esc(postcode.trim()));
    }
    if !street.trim().is_empty() {
        let _ = write!(x, "<ram:LineOne>{}</ram:LineOne>", esc(street.trim()));
    }
    if !city.trim().is_empty() {
        let _ = write!(x, "<ram:CityName>{}</ram:CityName>", esc(city.trim()));
    }
    let _ = write!(x, "<ram:CountryID>{}</ram:CountryID></ram:PostalTradeAddress>", esc(country.trim()));
}

fn date_element(x: &mut String, tag: &str, d: &str) {
    let _ = write!(x, "<ram:{tag}><udt:DateTimeString format=\"102\">{}</udt:DateTimeString></ram:{tag}>", date102(d));
}

/// The CII XML of an issued invoice. `tr` gives the notes and reasons
/// in the document's language.
pub fn cii(doc: &Document, tr: &Tr) -> String {
    let inv = doc.invoice;
    let (seller, buyer) = (doc.seller, doc.buyer);
    let not_subject = inv.tax_case == "not_taxable";
    let t = crate::crm::issued_totals(inv, doc.lines);
    let cur = esc(&inv.currency);
    let mut x = String::with_capacity(8 * 1024);

    x.push_str(concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        "\n",
        r#"<rsm:CrossIndustryInvoice xmlns:rsm="urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100""#,
        r#" xmlns:ram="urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100""#,
        r#" xmlns:qdt="urn:un:unece:uncefact:data:standard:QualifiedDataType:100""#,
        r#" xmlns:udt="urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100">"#,
    ));
    let _ = write!(
        x,
        "<rsm:ExchangedDocumentContext>\
         <ram:BusinessProcessSpecifiedDocumentContextParameter><ram:ID>{PROCESS}</ram:ID></ram:BusinessProcessSpecifiedDocumentContextParameter>\
         <ram:GuidelineSpecifiedDocumentContextParameter><ram:ID>{GUIDELINE}</ram:ID></ram:GuidelineSpecifiedDocumentContextParameter>\
         </rsm:ExchangedDocumentContext>"
    );

    // ---- The document: number, type 380 (commercial invoice) or 381
    // (credit note), date, notes ----
    let type_code = if doc.corrects.is_some() { 381 } else { 380 };
    let _ = write!(
        x,
        "<rsm:ExchangedDocument><ram:ID>{}</ram:ID><ram:TypeCode>{type_code}</ram:TypeCode>",
        esc(inv.number.as_deref().unwrap_or(""))
    );
    date_element(&mut x, "IssueDateTime", inv.issued_at.as_deref().unwrap_or(""));
    let mut notes: Vec<String> = Vec::new();
    if !inv.note.trim().is_empty() {
        notes.push(inv.note.trim().to_string());
    }
    if inv.tax_case != "standard" {
        notes.push(tr.t(&format!("einvoice-reason-{}", inv.tax_case)));
    }
    if !seller.footer.trim().is_empty() {
        // REG: the seller's legal details (register, managing directors).
        notes.push(seller.footer.trim().to_string());
    }
    for (i, n) in notes.iter().enumerate() {
        let subject = if i + 1 == notes.len() && !seller.footer.trim().is_empty() { "<ram:SubjectCode>REG</ram:SubjectCode>" } else { "" };
        let _ = write!(x, "<ram:IncludedNote><ram:Content>{}</ram:Content>{subject}</ram:IncludedNote>", esc(n));
    }
    x.push_str("</rsm:ExchangedDocument><rsm:SupplyChainTradeTransaction>");

    // ---- Lines ----
    for l in doc.lines {
        // EN 16931 has no negative prices (BR-27): a discount is a
        // negative quantity at a positive price instead.
        let (qty, price) =
            if l.unit_price_cents < 0 { (-l.quantity_milli, -l.unit_price_cents) } else { (l.quantity_milli, l.unit_price_cents) };
        let _ = write!(
            x,
            "<ram:IncludedSupplyChainTradeLineItem>\
             <ram:AssociatedDocumentLineDocument><ram:LineID>{}</ram:LineID></ram:AssociatedDocumentLineDocument>\
             <ram:SpecifiedTradeProduct><ram:Name>{}</ram:Name></ram:SpecifiedTradeProduct>\
             <ram:SpecifiedLineTradeAgreement><ram:NetPriceProductTradePrice><ram:ChargeAmount>{}</ram:ChargeAmount></ram:NetPriceProductTradePrice></ram:SpecifiedLineTradeAgreement>\
             <ram:SpecifiedLineTradeDelivery><ram:BilledQuantity unitCode=\"{}\">{}</ram:BilledQuantity></ram:SpecifiedLineTradeDelivery>\
             <ram:SpecifiedLineTradeSettlement><ram:ApplicableTradeTax><ram:TypeCode>VAT</ram:TypeCode><ram:CategoryCode>{}</ram:CategoryCode>",
            l.position,
            esc(l.text.trim()),
            amount(price),
            unit_code(&l.unit),
            quantity(qty),
            esc(&l.tax_category),
        );
        if has_rate(&l.tax_category) {
            let _ = write!(x, "<ram:RateApplicablePercent>{}</ram:RateApplicablePercent>", percent(l.tax_rate_bp));
        }
        let _ = write!(
            x,
            "</ram:ApplicableTradeTax>\
             <ram:SpecifiedTradeSettlementLineMonetarySummation><ram:LineTotalAmount>{}</ram:LineTotalAmount></ram:SpecifiedTradeSettlementLineMonetarySummation>\
             </ram:SpecifiedLineTradeSettlement></ram:IncludedSupplyChainTradeLineItem>",
            amount(l.net_cents)
        );
    }

    // ---- Parties ----
    let reference = if buyer.buyer_reference.trim().is_empty() { "n/a" } else { buyer.buyer_reference.trim() };
    let _ =
        write!(x, "<ram:ApplicableHeaderTradeAgreement><ram:BuyerReference>{}</ram:BuyerReference><ram:SellerTradeParty>", esc(reference));
    let seller_vat = !not_subject && !seller.vat_id.trim().is_empty();
    if !seller_vat {
        // BR-CO-26 wants an identifier of the seller; without a VAT ID
        // in the document, it's the tax number (or the VAT ID as a
        // plain id under category O).
        let id = if seller.tax_number.trim().is_empty() { &seller.vat_id } else { &seller.tax_number };
        let _ = write!(x, "<ram:ID>{}</ram:ID>", esc(id.trim()));
    }
    let _ = write!(x, "<ram:Name>{}</ram:Name>", esc(seller.name.trim()));
    // BR-DE-2, -5, -6, -7: a contact with name, phone and email.
    let _ = write!(
        x,
        "<ram:DefinedTradeContact><ram:PersonName>{}</ram:PersonName>\
         <ram:TelephoneUniversalCommunication><ram:CompleteNumber>{}</ram:CompleteNumber></ram:TelephoneUniversalCommunication>\
         <ram:EmailURIUniversalCommunication><ram:URIID>{}</ram:URIID></ram:EmailURIUniversalCommunication></ram:DefinedTradeContact>",
        esc(seller.name.trim()),
        esc(seller.phone.trim()),
        esc(seller.email.trim()),
    );
    address(&mut x, &seller.street, &seller.postcode, &seller.city, &seller.country);
    let _ = write!(
        x,
        "<ram:URIUniversalCommunication><ram:URIID schemeID=\"EM\">{}</ram:URIID></ram:URIUniversalCommunication>",
        esc(seller.email.trim())
    );
    if !seller.tax_number.trim().is_empty() {
        let _ = write!(
            x,
            "<ram:SpecifiedTaxRegistration><ram:ID schemeID=\"FC\">{}</ram:ID></ram:SpecifiedTaxRegistration>",
            esc(seller.tax_number.trim())
        );
    }
    if seller_vat {
        let _ = write!(
            x,
            "<ram:SpecifiedTaxRegistration><ram:ID schemeID=\"VA\">{}</ram:ID></ram:SpecifiedTaxRegistration>",
            esc(seller.vat_id.trim())
        );
    }
    let _ = write!(x, "</ram:SellerTradeParty><ram:BuyerTradeParty><ram:Name>{}</ram:Name>", esc(buyer.name.trim()));
    if !buyer.attention.trim().is_empty() {
        let _ = write!(
            x,
            "<ram:DefinedTradeContact><ram:PersonName>{}</ram:PersonName></ram:DefinedTradeContact>",
            esc(buyer.attention.trim())
        );
    }
    address(&mut x, &buyer.street, &buyer.postcode, &buyer.city, &buyer.country);
    let _ = write!(
        x,
        "<ram:URIUniversalCommunication><ram:URIID schemeID=\"EM\">{}</ram:URIID></ram:URIUniversalCommunication>",
        esc(buyer.email.trim())
    );
    if !not_subject && !buyer.vat_id.trim().is_empty() {
        let _ = write!(
            x,
            "<ram:SpecifiedTaxRegistration><ram:ID schemeID=\"VA\">{}</ram:ID></ram:SpecifiedTaxRegistration>",
            esc(buyer.vat_id.trim())
        );
    }
    x.push_str("</ram:BuyerTradeParty></ram:ApplicableHeaderTradeAgreement>");

    // ---- Delivery: for intra-community supplies the country it goes to (BR-IC-12) ----
    x.push_str("<ram:ApplicableHeaderTradeDelivery>");
    if inv.tax_case == "intra_community" {
        x.push_str("<ram:ShipToTradeParty>");
        address(&mut x, &buyer.street, &buyer.postcode, &buyer.city, &buyer.country);
        x.push_str("</ram:ShipToTradeParty>");
    }
    x.push_str("</ram:ApplicableHeaderTradeDelivery>");

    // ---- Settlement: currency, bank, tax breakdown, period, terms, totals ----
    let _ = write!(
        x,
        "<ram:ApplicableHeaderTradeSettlement><ram:InvoiceCurrencyCode>{cur}</ram:InvoiceCurrencyCode>\
         <ram:SpecifiedTradeSettlementPaymentMeans><ram:TypeCode>58</ram:TypeCode>\
         <ram:PayeePartyCreditorFinancialAccount><ram:IBANID>{}</ram:IBANID>",
        esc(seller.iban.trim())
    );
    let holder = if seller.account_holder.trim().is_empty() { seller.name.trim() } else { seller.account_holder.trim() };
    let _ = write!(x, "<ram:AccountName>{}</ram:AccountName></ram:PayeePartyCreditorFinancialAccount>", esc(holder));
    if !seller.bic.trim().is_empty() {
        let _ = write!(
            x,
            "<ram:PayeeSpecifiedCreditorFinancialInstitution><ram:BICID>{}</ram:BICID></ram:PayeeSpecifiedCreditorFinancialInstitution>",
            esc(seller.bic.trim())
        );
    }
    x.push_str("</ram:SpecifiedTradeSettlementPaymentMeans>");
    for g in &t.groups {
        let _ = write!(
            x,
            "<ram:ApplicableTradeTax><ram:CalculatedAmount>{}</ram:CalculatedAmount><ram:TypeCode>VAT</ram:TypeCode>",
            amount(g.tax_cents)
        );
        if let Some(reason) = exemption_reason(doc, g, tr).filter(|r| !r.is_empty()) {
            let _ = write!(x, "<ram:ExemptionReason>{}</ram:ExemptionReason>", esc(&reason));
        }
        let _ = write!(
            x,
            "<ram:BasisAmount>{}</ram:BasisAmount><ram:CategoryCode>{}</ram:CategoryCode>",
            amount(g.net_cents),
            esc(&g.category)
        );
        if let Some(code) = vatex(&g.category) {
            let _ = write!(x, "<ram:ExemptionReasonCode>{code}</ram:ExemptionReasonCode>");
        }
        // The breakdown always states its rate, 0 for O too (BR-DE-14);
        // only O's lines go without one.
        let _ = write!(x, "<ram:RateApplicablePercent>{}</ram:RateApplicablePercent>", percent(g.rate_bp));
        x.push_str("</ram:ApplicableTradeTax>");
    }
    if let (Some(from), Some(to)) = (&inv.service_from, &inv.service_to) {
        x.push_str("<ram:BillingSpecifiedPeriod>");
        date_element(&mut x, "StartDateTime", from);
        date_element(&mut x, "EndDateTime", to);
        x.push_str("</ram:BillingSpecifiedPeriod>");
    }
    let terms = match doc.corrects {
        Some(c) => tr.t_var("einvoice-credit-terms", "number", c.number.as_str()),
        None => tr.t_var("einvoice-payment-terms", "date", german_date(&inv.due_date)),
    };
    let _ = write!(x, "<ram:SpecifiedTradePaymentTerms><ram:Description>{}</ram:Description>", esc(&terms));
    date_element(&mut x, "DueDateDateTime", &inv.due_date);
    let _ = writeln!(
        x,
        "</ram:SpecifiedTradePaymentTerms>\
         <ram:SpecifiedTradeSettlementHeaderMonetarySummation>\
         <ram:LineTotalAmount>{net}</ram:LineTotalAmount>\
         <ram:TaxBasisTotalAmount>{net}</ram:TaxBasisTotalAmount>\
         <ram:TaxTotalAmount currencyID=\"{cur}\">{tax}</ram:TaxTotalAmount>\
         <ram:GrandTotalAmount>{gross}</ram:GrandTotalAmount>\
         <ram:DuePayableAmount>{gross}</ram:DuePayableAmount>\
         </ram:SpecifiedTradeSettlementHeaderMonetarySummation>",
        net = amount(t.net_cents),
        tax = amount(t.tax_cents),
        gross = amount(t.gross_cents),
    );
    // BG-3: the corrected invoice, by number and date (BT-25, BT-26).
    if let Some(c) = doc.corrects {
        let _ = write!(x, "<ram:InvoiceReferencedDocument><ram:IssuerAssignedID>{}</ram:IssuerAssignedID>", esc(&c.number));
        if !c.issued_at.is_empty() {
            x.push_str("<ram:FormattedIssueDateTime>");
            let _ = write!(x, "<qdt:DateTimeString format=\"102\">{}</qdt:DateTimeString>", date102(&c.issued_at));
            x.push_str("</ram:FormattedIssueDateTime>");
        }
        x.push_str("</ram:InvoiceReferencedDocument>");
    }
    x.push_str("</ram:ApplicableHeaderTradeSettlement></rsm:SupplyChainTradeTransaction></rsm:CrossIndustryInvoice>\n");
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_formats() {
        assert_eq!((amount(-1234), amount(5), amount(100000)), ("-12.34".into(), "0.05".into(), "1000.00".into()));
        assert_eq!((quantity(1500), quantity(2000), quantity(1)), ("1.5".into(), "2".into(), "0.001".into()));
        assert_eq!((percent(1900), percent(700)), ("19.00".into(), "7.00".into()));
        assert_eq!(date102("2026-12-20"), "20261220");
        assert_eq!(german_date("2027-01-03"), "03.01.2027");
        assert_eq!(esc("A & B <c> \"d\" 'e'\u{1}"), "A &amp; B &lt;c&gt; &quot;d&quot; &apos;e&apos;");
    }
}
