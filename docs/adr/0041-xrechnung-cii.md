# 41. XRechnung as CII, written from the snapshot

- Status: accepted
- Date: 2026-12-20
- Plan: [customer-billing.md](../plans/customer-billing.md), step 3, first part; decision B14
- Note: The PDF, ZUGFeRD and sending follow in ADR 42 and 43.

## Context

From the first issued invoice on, every invoice must be a valid
e-invoice (B14): XRechnung for public-sector buyers and portals, and
ZUGFeRD (a PDF/A-3 carrying the same XML) as the default document. Both
use the UN/CEFACT Cross Industry Invoice (CII) syntax. ADR 40 put
everything the e-invoice needs into the invoice's snapshot.

## Decision

- **One writer, CII D16B, EN 16931 with XRechnung 3.0** (`BT-24`
  `urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0`),
  in `tiny-orders/src/einvoice.rs`. It writes plain strings in schema
  order; no XML library, no templates.
- **Written from what was frozen on issue**: the stored lines and the
  snapshot's seller and buyer, so the same invoice always gives the
  same XML. It is made on request, not stored; the ZUGFeRD PDF will be
  stored once made (B13).
- **Download**: `GET /api/v1/invoices/{id}/xrechnung.xml` and the same
  path in the web UI, linked under "Parties" on the invoice page. 404
  for drafts and for invoices issued before ADR 40 (no seller and buyer
  in their snapshot).
- **Mapping choices**:
  - Notes and exemption reasons are in **German** (the seller is
    German), from `einvoice-reason-<case>` in the locale files, so the
    tax adviser can change the wording without code. The seller's
    footer goes in as note `REG`.
  - Categories AE, K, G and O carry their VATEX codes; E carries the
    lines' own reasons (or the § 19 note for small businesses).
  - **Category O** (`not_taxable`) has no VAT IDs and no rate on its
    lines (BR-O-2 to BR-O-5); its tax breakdown states 0 %, which
    XRechnung requires (BR-DE-14).
  - **`intra_community`** names the delivery country (BR-IC-12) as
    ship-to party.
  - **Negative prices** (discounts) become a negative quantity at a
    positive price, as EN 16931 forbids negative prices (BR-27).
  - **Buyer reference** (BT-10, required by XRechnung): the CRM's buyer
    reference (Leitweg-ID), else `n/a`.
  - **Seller identifier** (BR-CO-26): without a VAT ID in the document
    the tax number goes in as seller id.
  - Payment means 58 (SEPA credit transfer) with IBAN, account holder
    and BIC; the payment terms say "Zahlbar ohne Abzug bis <DD.MM.YYYY>".
- **New issue checks** that XRechnung needs: a seller phone number
  (BR-DE-6, the seller contact) and, for `intra_community` and
  `export`, the seller's VAT ID (BR-IC-2, BR-G-2).
- **Validation**: a test writes the XML for every tax case to
  `target/einvoice-samples/` and checks it is well-formed and follows
  each category's rules. `scripts/kosit.sh` runs the official KoSIT
  validator (1.6.3, XRechnung configuration 3.0.2 of 2026-08-31) over
  them; all eight are accepted. The validator is Java; it runs in a
  Docker container (`eclipse-temurin:21-jre`) and downloads into
  `.cache/kosit`, never in the app. Not part of `scripts/ci.sh`, which
  stays offline.

## Considered

- **Leaving the e-invoice until issuing one becomes required** (for us
  on 1 Jan 2028; receiving has been required since 2025): doing it from
  the first invoice means every document sent is already valid, and the
  data model doesn't have to change again (B14).

## Consequences

- Every issued invoice has an e-invoice as soon as it is issued.
- The XML is only as right as its mapping: the KoSIT run is what proves
  it, and has to pass before the first real invoice.
- Credit notes (step 4) reuse the writer with type code 381.
