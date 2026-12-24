//! The invoice PDF (plan B13, ADR 42): a Typst template compiled
//! in-process into PDF/A-3b, with the XRechnung XML attached and the
//! Factur-X metadata added, which makes it a ZUGFeRD invoice. Quotes
//! (ADR 64) use the same template without the XML and the payment part.
//!
//! Rust prepares every text (labels from the locale file, amounts and
//! dates formatted); the template only lays them out. The data reaches
//! the template as a JSON file, so nothing in it is read as markup.
//! The org logo the invoice was issued with (plan settings.md, step 6)
//! is a file of its own, `/logo.png` or `/logo.svg`.

use std::sync::LazyLock;

use serde::Serialize;
use tiny_core::fmt::Fmt;
use tiny_core::i18n::{Locale, Tr};
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Smart};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

use tiny_orders_api::{Party, PricedLine, Quote, Seller};

use crate::einvoice::Document;

const TEMPLATE: &str = include_str!("../templates/invoice.typ");
/// The attachment's name for the XRechnung profile of ZUGFeRD 2.3.
pub const XML_NAME: &str = "xrechnung.xml";

/// Fonts and the standard library, loaded once per process.
struct Shared {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

static SHARED: LazyLock<Shared> = LazyLock::new(|| {
    let fonts: Vec<Font> = typst_assets::fonts().flat_map(|data| Font::iter(Bytes::new(data))).collect();
    Shared { library: LazyHash::new(Library::default()), book: LazyHash::new(FontBook::from_fonts(&fonts)), fonts }
});

fn file_id(path: &str) -> FileId {
    RootedPath::new(VirtualRoot::Project, VirtualPath::new(path).expect("a valid virtual path")).intern()
}

/// A world of two to four files: the template, its data, and the XML
/// and the logo, if any.
struct DocumentWorld {
    main: Source,
    data: Bytes,
    xml: Option<Bytes>,
    /// Its path (`/logo.png`, `/logo.svg`) and bytes.
    logo: Option<(&'static str, Bytes)>,
    today: Option<Datetime>,
}

impl World for DocumentWorld {
    fn library(&self) -> &LazyHash<Library> {
        &SHARED.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &SHARED.book
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(FileError::NotSource)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == file_id("/data.json") {
            Ok(self.data.clone())
        } else if let Some(xml) = self.xml.as_ref().filter(|_| id == file_id(&format!("/{XML_NAME}"))) {
            Ok(xml.clone())
        } else if let Some((_, bytes)) = self.logo.as_ref().filter(|(path, _)| id == file_id(path)) {
            Ok(bytes.clone())
        } else if id == self.main.id() {
            Ok(Bytes::from_string(self.main.clone()))
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        SHARED.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<typst::foundations::Duration>) -> Option<Datetime> {
        self.today
    }
}

// ---- What the template gets ----

#[derive(Serialize)]
struct Data {
    labels: serde_json::Map<String, serde_json::Value>,
    seller: Vec<String>,
    sender_line: String,
    buyer: Vec<String>,
    facts: Vec<(String, String)>,
    title: String,
    /// Below the title, and before the lines; empty on invoices.
    subtitle: String,
    intro: String,
    lines: Vec<Line>,
    totals: Vec<(String, String)>,
    gross: (String, String),
    notes: Vec<String>,
    /// The last sentence: how to pay, or how long a quote is valid.
    closing: String,
    footer: Vec<Vec<String>>,
    xml_name: Option<&'static str>,
    /// The logo's path in the world; `None` without one.
    logo: Option<&'static str>,
}

#[derive(Serialize)]
struct Line {
    pos: String,
    text: String,
    qty: String,
    unit: String,
    price: String,
    tax: String,
    net: String,
}

fn quantity(milli: i64) -> String {
    let frac = format!("{:03}", (milli % 1000).abs());
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() {
        (milli / 1000).to_string()
    } else {
        format!("{},{frac}", milli / 1000)
    }
}

fn percent(bp: i64) -> String {
    if bp % 100 == 0 {
        format!("{} %", bp / 100)
    } else {
        format!("{},{:02} %", bp / 100, bp % 100)
    }
}

fn non_empty(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).map(str::to_string).collect()
}

/// What every document has: the parties, the lines and what they add up to.
struct Common<'a> {
    seller: &'a Seller,
    buyer: &'a Party,
    lines: &'a [PricedLine],
    totals: tiny_orders_api::Totals,
    tax_case: &'a str,
    currency: &'a str,
}

/// The data every document has; its own function adds the rest.
fn common(doc: &Common, tr: &Tr, fmt: &Fmt) -> Data {
    let (s, b) = (doc.seller, doc.buyer);
    let money = |c: i64| fmt.money(c, doc.currency);
    let t = &doc.totals;

    let mut labels = serde_json::Map::new();
    for key in ["pos", "text", "qty", "unit", "price", "tax", "net", "page", "of"] {
        labels.insert(key.into(), tr.t(&format!("pdf-col-{key}")).into());
    }

    let city_line = format!("{} {}", s.postcode.trim(), s.city.trim());
    let mut buyer = non_empty(&[&b.name]);
    if !b.attention.trim().is_empty() {
        buyer.push(tr.t_var("invoice-attention", "name", b.attention.trim()));
    }
    buyer.extend(non_empty(&[&b.street, &format!("{} {}", b.postcode.trim(), b.city.trim())]));
    // A quote's recipient may have no address yet, so no country either.
    if b.country.trim() != s.country.trim() && !b.country.trim().is_empty() {
        buyer.push(b.country.trim().to_string());
    }

    let lines = doc
        .lines
        .iter()
        .map(|l| Line {
            pos: l.position.to_string(),
            text: if l.tax_category == "E" && !l.exemption_reason.trim().is_empty() && doc.tax_case != "small_business" {
                format!("{}\n{}", l.text.trim(), l.exemption_reason.trim())
            } else {
                l.text.trim().to_string()
            },
            qty: quantity(l.quantity_milli),
            unit: tr.t(&format!("unit-short-{}", l.unit)),
            price: money(l.unit_price_cents),
            tax: if l.tax_category == "S" || l.tax_category == "Z" { percent(l.tax_rate_bp) } else { "–".into() },
            net: money(l.net_cents),
        })
        .collect();

    // Without VAT, the net total is the document's total: one line is enough.
    let taxed: Vec<_> = t.groups.iter().filter(|g| g.category == "S" || g.category == "Z").collect();
    let mut totals = if taxed.is_empty() { vec![] } else { vec![(tr.t("pdf-net"), money(t.net_cents))] };
    for g in taxed {
        let label = tr.t_code("pdf-tax-line", &[("rate".into(), percent(g.rate_bp)), ("base".into(), money(g.net_cents))]);
        totals.push((label, money(g.tax_cents)));
    }

    let mut notes = Vec::new();
    if doc.tax_case != "standard" {
        notes.push(tr.t(&format!("einvoice-reason-{}", doc.tax_case)));
    }

    let tax_id = match (s.vat_id.trim(), s.tax_number.trim()) {
        ("", "") => String::new(),
        ("", number) => format!("{} {number}", tr.t("seller-tax-number")),
        (vat_id, _) => format!("{} {vat_id}", tr.t("field-vat-id")),
    };
    Data {
        labels,
        seller: non_empty(&[&s.name]),
        sender_line: non_empty(&[&s.name, &s.street, &city_line]).join(" · "),
        buyer,
        facts: Vec::new(),
        title: String::new(),
        subtitle: String::new(),
        intro: String::new(),
        lines,
        totals,
        gross: (String::new(), money(t.gross_cents)),
        notes,
        closing: String::new(),
        footer: vec![non_empty(&[&s.name, &s.street, &city_line]), non_empty(&[&s.phone, &s.email, &tax_id])],
        xml_name: None,
        logo: None,
    }
}

/// The seller's legal footer, as the last column.
fn legal_footer(d: &mut Data, s: &Seller) {
    if !s.footer.trim().is_empty() {
        d.footer.push(vec![s.footer.trim().to_string()]);
    }
}

fn invoice_data(doc: &Document, tr: &Tr, fmt: &Fmt) -> Data {
    let inv = doc.invoice;
    let (s, b) = (doc.seller, doc.buyer);
    let number = inv.number.clone().unwrap_or_default();
    let lines: Vec<PricedLine> = doc.lines.iter().map(PricedLine::from).collect();
    let mut d = common(
        &Common {
            seller: s,
            buyer: b,
            lines: &lines,
            totals: crate::crm::issued_totals(inv, doc.lines),
            tax_case: &inv.tax_case,
            currency: &inv.currency,
        },
        tr,
        fmt,
    );
    let gross = d.gross.1.clone();

    let credit = doc.corrects;
    d.facts = match credit {
        Some(c) => vec![
            (tr.t("pdf-credit-number"), number.clone()),
            (tr.t("pdf-credit-date"), fmt.date(inv.issued_at.as_deref().unwrap_or(""))),
            (
                tr.t("pdf-credit-corrects"),
                tr.t_code("pdf-credit-corrects-value", &[("number".into(), c.number.clone()), ("date".into(), fmt.date(&c.issued_at))]),
            ),
        ],
        None => vec![(tr.t("pdf-number"), number.clone()), (tr.t("pdf-date"), fmt.date(inv.issued_at.as_deref().unwrap_or("")))],
    };
    if let (Some(from), Some(to)) = (&inv.service_from, &inv.service_to) {
        let period = if from == to { fmt.date(from) } else { format!("{} – {}", fmt.date(from), fmt.date(to)) };
        d.facts.push((tr.t("pdf-service-period"), period));
    }
    if !b.buyer_reference.trim().is_empty() {
        d.facts.push((tr.t("billing-reference"), b.buyer_reference.trim().to_string()));
    }
    if !b.vat_id.trim().is_empty() {
        d.facts.push((tr.t("pdf-buyer-vat-id"), b.vat_id.trim().to_string()));
    }

    d.title = tr.t_var(if credit.is_some() { "pdf-credit-title" } else { "pdf-title" }, "number", number.as_str());
    d.gross.0 = tr.t(if credit.is_some() { "pdf-credit-gross" } else { "pdf-gross" });
    if !inv.note.trim().is_empty() {
        d.notes.push(inv.note.trim().to_string());
    }
    d.closing = match credit {
        Some(c) => tr.t_code("pdf-credit-payment", &[("amount".into(), gross), ("invoice".into(), c.number.clone())]),
        None => tr.t_code("pdf-payment", &[("amount".into(), gross), ("date".into(), fmt.date(&inv.due_date)), ("number".into(), number)]),
    };

    let holder = if s.account_holder.trim().is_empty() { s.name.trim() } else { s.account_holder.trim() };
    d.footer.push(non_empty(&[
        holder,
        &format!("IBAN {}", iban_groups(&s.iban)),
        &if s.bic.trim().is_empty() { String::new() } else { format!("BIC {}", s.bic.trim()) },
    ]));
    legal_footer(&mut d, s);
    d.xml_name = Some(XML_NAME);
    d
}

/// A quote has no payment details and no e-invoice (plan quotes.md,
/// Q12): it must not pass for an invoice, to people or to software.
fn quote_data(q: &Quote, lines: &[PricedLine], seller: &Seller, buyer: &Party, tr: &Tr, fmt: &Fmt) -> Data {
    let mut d = common(
        &Common { seller, buyer, lines, totals: tiny_orders_api::line_totals(lines), tax_case: &q.tax_case, currency: &q.currency },
        tr,
        fmt,
    );
    let number = q.display_number();
    let valid_until = fmt.date(q.valid_until.as_deref().unwrap_or(""));
    d.facts = vec![
        (tr.t("pdf-quote-number"), number.clone()),
        (tr.t("pdf-quote-date"), fmt.date(q.finalised_on.as_deref().unwrap_or(""))),
        (tr.t("pdf-quote-valid-until"), valid_until.clone()),
    ];
    d.title = tr.t_var("pdf-quote-title", "number", number.as_str());
    d.subtitle = q.title.trim().to_string();
    d.intro = q.text_before.trim().to_string();
    d.gross.0 = tr.t("pdf-quote-gross");
    if !q.text_after.trim().is_empty() {
        d.notes.push(q.text_after.trim().to_string());
    }
    d.closing = tr.t_var("pdf-quote-closing", "date", valid_until.as_str());
    legal_footer(&mut d, seller);
    d
}

fn iban_groups(iban: &str) -> String {
    let compact: String = iban.chars().filter(|c| !c.is_whitespace()).collect();
    compact.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(" ")
}

fn diagnostics(errors: &[SourceDiagnostic]) -> anyhow::Error {
    anyhow::anyhow!("document template: {}", errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join("; "))
}

/// The ZUGFeRD PDF of an issued invoice: the layout from the template,
/// PDF/A-3b, with `xml` attached as `xrechnung.xml` and `logo`
/// (content type, bytes: PNG or SVG) next to the seller's name.
pub fn render(doc: &Document, xml: &str, logo: Option<(&str, &[u8])>) -> anyhow::Result<Vec<u8>> {
    let data = invoice_data(doc, &crate::i18n::tr_de(), &Fmt::new(Locale::De));
    let number = doc.invoice.number.clone().unwrap_or_default();
    let issued = doc.invoice.issued_at.as_deref().unwrap_or("");
    let pdf = compile(data, Some(xml), logo, number, issued, typst_pdf::PdfStandard::A_3b)?;
    crate::zugferd::add_factur_x_metadata(pdf)
}

/// The PDF of a finalised quote: the same layout as PDF/A-2b, which has
/// no attachments.
pub fn render_quote(
    quote: &Quote,
    lines: &[PricedLine],
    seller: &Seller,
    buyer: &Party,
    logo: Option<(&str, &[u8])>,
) -> anyhow::Result<Vec<u8>> {
    let data = quote_data(quote, lines, seller, buyer, &crate::i18n::tr_de(), &Fmt::new(Locale::De));
    let finalised = quote.finalised_on.as_deref().unwrap_or("");
    compile(data, None, logo, quote.display_number(), finalised, typst_pdf::PdfStandard::A_2b)
}

/// Lay the data out. `ident` is stable per document, so the same
/// document gives the same file; `day` (`YYYY-MM-DD`) dates it.
fn compile(
    mut data: Data,
    xml: Option<&str>,
    logo: Option<(&str, &[u8])>,
    ident: String,
    day: &str,
    standard: typst_pdf::PdfStandard,
) -> anyhow::Result<Vec<u8>> {
    let logo = logo.and_then(|(content_type, bytes)| {
        let path = match content_type {
            "image/png" => "/logo.png",
            "image/svg+xml" => "/logo.svg",
            _ => return None,
        };
        Some((path, Bytes::new(bytes.to_vec())))
    });
    data.logo = logo.as_ref().map(|(path, _)| *path);
    let part = |from: usize, to: usize| day.get(from..to).and_then(|s| s.parse::<i64>().ok()).unwrap_or(1);
    let today = Datetime::from_ymd(part(0, 4) as i32, part(5, 7) as u8, part(8, 10) as u8);
    let world = DocumentWorld {
        main: Source::new(file_id("/invoice.typ"), TEMPLATE.to_string()),
        data: Bytes::new(serde_json::to_vec(&data)?),
        xml: xml.map(|x| Bytes::new(x.as_bytes().to_vec())),
        logo,
        today,
    };
    let document: typst_layout::PagedDocument = typst::compile(&world).output.map_err(|e| diagnostics(&e))?;
    let options = typst_pdf::PdfOptions {
        ident: Smart::Custom(ident),
        timestamp: today.map(typst_pdf::Timestamp::new_utc),
        standards: typst_pdf::PdfStandards::new(&[standard]).map_err(|e| anyhow::anyhow!("{}", e.message()))?,
        ..Default::default()
    };
    typst_pdf::pdf(&document, &options).map_err(|e| diagnostics(&e))
}
