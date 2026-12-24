# 42. Invoice PDF with Typst, as ZUGFeRD

- Status: accepted
- Date: 2026-12-20
- Plan: [customer-billing.md](../plans/customer-billing.md), step 3, second part; decisions B13, B14
- Extends: [ADR 41](0041-xrechnung-cii.md)

## Context

The customer gets a PDF (B13), and that PDF should be the e-invoice too
(B14): ZUGFeRD is a PDF/A-3 with the CII XML attached and described in
the PDF's metadata. The plan chose Typst, embedded as a library.

## Decision

- **Typst 0.15 in-process** (`typst`, `typst-pdf`, `typst-layout`,
  `typst-assets` for fonts) in `tiny-orders/src/pdf.rs`. A minimal
  `World` serves three virtual files: the template
  (`templates/invoice.typ`, compiled in), `data.json` and the XML.
- **Rust prepares every text**: labels from the locale file, amounts and
  dates formatted German, the parties' lines. The template only lays
  them out, and data reaches it as JSON, so nothing a customer typed is
  read as Typst markup.
- **Layout**: A4, DIN 5008-like (sender line and address where a window
  envelope shows them), facts block (number, date, service period, buyer
  reference, buyer VAT ID), the lines with per-line VAT, totals per
  rate, the tax case's note, payment request, and a footer on every page
  with address, contact, tax id, bank and the seller's legal footer.
  German, in the formal "Sie" (a document to customers, not the app's
  UI). Font: Libertinus Serif, bundled with Typst; no font files to ship
  or download.
- **ZUGFeRD 2.3, profile XRECHNUNG**: PDF/A-3b, the XML attached as
  `xrechnung.xml` with relationship `Alternative` (Typst's `pdf.attach`).
  The Factur-X XMP (`fx:DocumentType`, `DocumentFileName`, `Version`,
  `ConformanceLevel`) and its extension schema are added afterwards with
  `lopdf`, into the schema list Typst already writes (`zugferd.rs`); the
  metadata stream stays unfiltered.
- **Reproducible**: the issue date is the PDF's date and the invoice
  number its document id, so the same invoice gives the same document.
  It is made on request (about a tenth of a second, on a blocking
  thread), not stored yet; storing and locking the sent PDF comes with
  tiny-files (B13) or with sending (B16).
- **Download**: `GET /api/v1/invoices/{id}/invoice.pdf` and the same path
  in the web UI, next to the XML on the invoice page.

## Considered

- **A headless browser** for the PDF: a browser in the image would be
  heavy. Typst gives proper typography from a text template, runs
  in-process and fits the Rust stack (B13).

## Consequences

- The binary grows by Typst and its fonts.
- Large test binaries (Typst plus an in-process CRM) make macOS's linker
  note a big unwind table; those tests allow `linker_messages`.
- Checked: `scripts/pdfa-check.sh` runs the Mustang validator 2.27.0
  (veraPDF for PDF/A, plus the XRechnung rules for the embedded XML) in
  Docker over the sample PDF of every tax case; all eight are valid
  PDF/A-3b and valid ZUGFeRD (2026-12-20). Like `scripts/kosit.sh` it
  downloads into `.cache/` and stays out of the offline `scripts/ci.sh`;
  run both after changing the template, the XML or a dependency.
- Logo (plan settings.md, step 6, 2026-12-21): the org logo from
  tiny-auth (PNG or SVG), beside the seller's name; without one the
  header is as before. Issuing copies it into tiny-orders
  (`invoice_logos`, by content hash) and the snapshot names it, so an
  issued invoice keeps the logo it was issued with, like the rest of
  its snapshot (ADR 40). If tiny-auth can't be reached, the invoice is
  issued without a logo rather than held up. The header block keeps its
  height, so the address stays in the envelope window. The SVG and PNG
  (with transparency) samples pass the Mustang check.
