//! The e-invoice for every tax case (ADR 41): well-formed XML with each
//! category's rules. The files land in `target/einvoice-samples/`, where
//! `scripts/kosit.sh` runs the official XRechnung validator over them.
//! Each case also renders its ZUGFeRD PDF there (ADR 42).

use tiny_orders::einvoice::{cii, Document};
use tiny_orders_api::{line_net, line_tax, Invoice, InvoiceLine, Party, Seller, TAX_CASES};

fn seller(small_business: bool) -> Seller {
    Seller {
        name: "Tiny GmbH".into(),
        street: "Hauptstr. 1".into(),
        postcode: "10115".into(),
        city: "Berlin".into(),
        country: "DE".into(),
        vat_id: "DE123456789".into(),
        tax_number: "27/123/45678".into(),
        email: "billing@tiny.test".into(),
        phone: "+49 30 1234567".into(),
        iban: "DE89370400440532013000".into(),
        bic: "COBADEFFXXX".into(),
        footer: "Amtsgericht Berlin HRB 12345 · Geschäftsführung: A. Beispiel".into(),
        small_business,
        ..Default::default()
    }
}

fn buyer(case: &str) -> Party {
    let (country, vat) = match case {
        "reverse_charge" | "intra_community" => ("AT", "ATU12345678"),
        "export" | "not_taxable" => ("CH", ""),
        _ => ("DE", "DE987654321"),
    };
    Party {
        name: "Acme & Söhne GmbH".into(),
        attention: "Jane Doe".into(),
        street: "Industriestr. 7".into(),
        postcode: "80331".into(),
        city: "München".into(),
        country: country.into(),
        vat_id: vat.into(),
        email: "rechnung@acme.test".into(),
        buyer_reference: if case == "standard" { "04011000-12345-67".into() } else { String::new() },
        payment_terms_days: Some(14),
    }
}

fn line(position: i64, case: &str, tax: &str, text: &str, qty: i64, price: i64, reason: &str) -> InvoiceLine {
    let (category, rate) = line_tax(case, tax);
    InvoiceLine {
        id: position,
        invoice_id: 1,
        position,
        text: text.into(),
        quantity_milli: qty,
        unit: "h".into(),
        unit_price_cents: price,
        tax_category: category.into(),
        tax_rate_bp: rate,
        exemption_reason: reason.into(),
        source_kind: String::new(),
        source_ids: String::new(),
        net_cents: line_net(qty, price),
        service_type_id: None,
        rate_id: None,
    }
}

fn invoice(case: &str, lines: &[InvoiceLine]) -> Invoice {
    let t = tiny_orders_api::totals(lines.iter().map(|l| (l.tax_category.as_str(), l.tax_rate_bp, l.net_cents)));
    Invoice {
        id: 1,
        order_id: None,
        number: Some("RE-2026-0001".into()),
        status: "sent".into(),
        crm_company_id: Some(1),
        crm_contact_id: Some(1),
        currency: "EUR".into(),
        tax_case: case.into(),
        service_from: Some("2026-11-01".into()),
        service_to: Some("2026-11-30".into()),
        note: "Thanks for the order <3".into(),
        net_cents: t.net_cents,
        tax_cents: t.tax_cents,
        amount_cents: t.gross_cents,
        issued_at: Some("2026-12-20".into()),
        due_date: "2027-01-03".into(),
        snapshot: None,
        created_at: "2026-12-20T10:00:00Z".into(),
        kind: "invoice".into(),
        corrects_id: None,
        recurring_id: None,
        quote_id: None,
    }
}

fn well_formed(xml: &str) {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut depth = 0i32;
    loop {
        match reader.read_event().expect("well-formed XML") {
            quick_xml::events::Event::Start(_) => depth += 1,
            quick_xml::events::Event::End(_) => depth -= 1,
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
    }
    assert_eq!(depth, 0);
}

#[test]
fn every_tax_case_makes_a_valid_looking_einvoice() {
    let tr = tiny_orders::i18n::tr_de();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/einvoice-samples");
    std::fs::create_dir_all(&dir).unwrap();
    for case in TAX_CASES {
        let lines = if *case == "standard" {
            vec![
                line(1, case, "19", "Development", 12_500, 9500, ""),
                line(2, case, "7", "Books", 2000, 1999, ""),
                line(3, case, "exempt", "Training", 1000, 50000, "§ 4 Nr. 21 UStG"),
                line(4, case, "19", "Discount", 1000, -5000, ""),
            ]
        } else {
            vec![line(1, case, "", "Consulting", 8000, 12000, if *case == "exempt" { "§ 4 Nr. 21 UStG" } else { "" })]
        };
        let inv = invoice(case, &lines);
        let s = seller(*case == "small_business");
        let b = buyer(case);
        let xml = cii(&Document { invoice: &inv, lines: &lines, seller: &s, buyer: &b, corrects: None }, &tr);
        well_formed(&xml);
        std::fs::write(dir.join(format!("{case}.xml")), &xml).unwrap();
        let pdf = tiny_orders::pdf::render(&Document { invoice: &inv, lines: &lines, seller: &s, buyer: &b, corrects: None }, &xml, None)
            .expect("the PDF renders");
        assert!(pdf.starts_with(b"%PDF-"));
        let raw = String::from_utf8_lossy(&pdf);
        assert!(raw.contains("<fx:ConformanceLevel>XRECHNUNG</fx:ConformanceLevel>") && raw.contains("pdfaid:part"), "{case}: ZUGFeRD XMP");
        std::fs::write(dir.join(format!("{case}.pdf")), &pdf).unwrap();

        assert!(xml.contains("&amp; Söhne") && xml.contains("&lt;3"), "{case}: escaped");
        assert!(xml.contains(&format!("<ram:GrandTotalAmount>{}</ram:GrandTotalAmount>", tiny_orders::einvoice::amount(inv.amount_cents))));
        match *case {
            "standard" => {
                assert!(xml.contains("<ram:RateApplicablePercent>19.00</ram:RateApplicablePercent>"));
                assert!(xml.contains("<ram:RateApplicablePercent>7.00</ram:RateApplicablePercent>"));
                assert!(xml.contains("<ram:BuyerReference>04011000-12345-67</ram:BuyerReference>"));
                // The discount: negative quantity, positive price (BR-27).
                assert!(xml.contains("<ram:ChargeAmount>50.00</ram:ChargeAmount>") && xml.contains(">-1</ram:BilledQuantity>"));
            }
            "small_business" => assert!(xml.contains("§ 19 UStG")),
            "reverse_charge" => assert!(xml.contains("VATEX-EU-AE") && xml.contains("ATU12345678")),
            "intra_community" => assert!(xml.contains("VATEX-EU-IC") && xml.contains("<ram:ShipToTradeParty>")),
            "export" => assert!(xml.contains("VATEX-EU-G")),
            "not_taxable" => {
                assert!(xml.contains("VATEX-EU-O"));
                assert!(!xml.contains("schemeID=\"VA\""), "category O has no VAT IDs");
                assert_eq!(xml.matches("RateApplicablePercent>").count(), 2, "only the breakdown's rate (BR-DE-14), none on the line");
            }
            _ => {}
        }
    }
}

/// A valid RGBA PNG, `w`×`w`, half transparent: stored (uncompressed)
/// deflate blocks, so the test needs no image crate.
fn png(w: u32) -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend(data);
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    let mut raw = Vec::new();
    for y in 0..w {
        raw.push(0); // filter: none
        for x in 0..w {
            let on = (x + y) % 2 == 0;
            raw.extend([0x2f, 0x3a, 0x4a, if on { 255 } else { 0 }]);
        }
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push((i + 1 == blocks.len()) as u8);
        z.extend((block.len() as u16).to_le_bytes());
        z.extend((!(block.len() as u16)).to_le_bytes());
        z.extend(*block);
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]); // 8 bit, RGBA
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[test]
fn the_org_logo_goes_on_the_pdf() {
    let tr = tiny_orders::i18n::tr_de();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/einvoice-samples");
    std::fs::create_dir_all(&dir).unwrap();
    let lines = vec![line(1, "standard", "19", "Consulting", 1000, 12000, "")];
    let inv = invoice("standard", &lines);
    let (s, b) = (seller(false), buyer("standard"));
    let doc = Document { invoice: &inv, lines: &lines, seller: &s, buyer: &b, corrects: None };
    let xml = cii(&doc, &tr);
    let without = tiny_orders::pdf::render(&doc, &xml, None).unwrap();
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40"><rect width="40" height="40" rx="8" fill="#2f3a4a"/><circle cx="20" cy="20" r="9" fill="#fff" fill-opacity="0.8"/></svg>"##;
    for (name, content_type, bytes) in [("logo-svg", "image/svg+xml", svg.to_vec()), ("logo-png", "image/png", png(16))] {
        let pdf = tiny_orders::pdf::render(&doc, &xml, Some((content_type, &bytes))).unwrap_or_else(|e| panic!("{name}: {e}"));
        let raw = String::from_utf8_lossy(&pdf);
        assert!(raw.contains("pdfaid:part") && raw.contains("XRECHNUNG"), "{name}: still ZUGFeRD / PDF/A");
        assert!(pdf.len() > without.len(), "{name}: the logo adds to the document");
        if content_type == "image/png" {
            assert!(raw.contains("/Subtype /Image") || raw.contains("/Subtype/Image"), "{name}: an image XObject");
        }
        std::fs::write(dir.join(format!("{name}.pdf")), &pdf).unwrap();
    }
    // Anything else is left out rather than failing the invoice.
    assert!(tiny_orders::pdf::render(&doc, &xml, Some(("image/gif", b"GIF89a"))).is_ok());
}

/// A credit note (plan B18): type 381, the corrected invoice in BG-3,
/// credit wording instead of a payment request; positive amounts.
#[test]
fn a_credit_note_is_type_381_and_names_its_invoice() {
    let tr = tiny_orders::i18n::tr_de();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/einvoice-samples");
    std::fs::create_dir_all(&dir).unwrap();
    let lines = vec![line(1, "standard", "19", "Development, 4 h less", 4000, 9500, ""), line(2, "standard", "7", "Books", 1000, 1999, "")];
    let mut inv = invoice("standard", &lines);
    inv.kind = "credit_note".into();
    inv.corrects_id = Some(7);
    inv.number = Some("GS-2026-0001".into());
    inv.due_date = "2026-12-20".into();
    let corrected = tiny_orders::einvoice::Corrected { number: "RE-2026-0042".into(), issued_at: "2026-12-01".into() };
    let (s, b) = (seller(false), buyer("standard"));
    let doc = Document { invoice: &inv, lines: &lines, seller: &s, buyer: &b, corrects: Some(&corrected) };
    let xml = cii(&doc, &tr);
    well_formed(&xml);
    assert!(xml.contains("<ram:TypeCode>381</ram:TypeCode>"));
    assert!(xml.contains(
        "<ram:InvoiceReferencedDocument><ram:IssuerAssignedID>RE-2026-0042</ram:IssuerAssignedID>\
         <ram:FormattedIssueDateTime><qdt:DateTimeString format=\"102\">20261201</qdt:DateTimeString></ram:FormattedIssueDateTime>\
         </ram:InvoiceReferencedDocument></ram:ApplicableHeaderTradeSettlement>"
    ));
    assert!(xml.contains("Wird mit Rechnung RE-2026-0042 verrechnet oder erstattet."), "credit terms");
    assert!(xml.contains(&format!("<ram:GrandTotalAmount>{}</ram:GrandTotalAmount>", tiny_orders::einvoice::amount(inv.amount_cents))));
    assert!(inv.amount_cents > 0, "positive, as EN 16931 has credit notes");
    std::fs::write(dir.join("credit_note.xml"), &xml).unwrap();
    let pdf = tiny_orders::pdf::render(&doc, &xml, None).expect("the PDF renders");
    std::fs::write(dir.join("credit_note.pdf"), &pdf).unwrap();
    // The title is set as document metadata, so it can be read back.
    assert!(String::from_utf8_lossy(&pdf).contains("Rechnungskorrektur GS-2026-0001"), "the PDF's title");
}
