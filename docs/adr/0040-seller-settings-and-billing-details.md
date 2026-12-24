# 40. Seller settings and billing details

- Status: accepted
- Date: 2026-12-20
- Plan: [customer-billing.md](../plans/customer-billing.md), step 2; decisions B4, B5, B6, B15
- Extends: [ADR 39](0039-invoices-with-lines-and-tax.md)
- Amended by: [ADR 51](0051-org-settings-and-app-settings.md)

## Context

ADR 39 gave invoices lines, a recipient and tax, but an invoice still
lacks what § 14 UStG and EN 16931 require of both parties: the seller's
address, tax number or VAT ID and bank details, and the buyer's address,
electronic address and, for some tax cases, VAT ID. Step 3 writes the
PDF and the XRechnung/ZUGFeRD XML from exactly these fields, so they
must exist, be checked before issue and be kept in the snapshot.

## Decision

**Seller settings** live in tiny-orders (one org per instance, so one
seller): table `seller_settings` with a single row.
- Name, street, postcode, city, country (ISO 3166-1 alpha-2, default
  `DE`), VAT ID and tax number, email (the seller's electronic address,
  BT-34), phone, bank details (account holder, IBAN, BIC), default
  payment terms in days, a footer text, and `small_business`
  (§ 19 UStG).
- Edited by **admins** (ADR 24) on the page `/seller`, or
  `GET/PUT /api/v1/seller`; every member reads them.
- IBANs are checked with their mod-97 check digits, VAT IDs and country
  codes by shape, emails for plausibility. Fields may stay empty while
  saving; completeness is checked on issue.
- The logo waits for step 3 (PDF), where it is used.

**Billing details** live in tiny-crm, in their own table
`billing_details`, one row per company or per contact (exactly one of
the two, unique, deleted with it). Company and contact types don't
change; the details have their own endpoints:
`GET/PUT /api/v1/companies/{id}/billing` and
`/api/v1/contacts/{id}/billing` (a missing row reads as empty).
- Fields: the name on invoices (empty = the company's or contact's
  name; this covers a different invoice recipient), street, postcode,
  city, country, VAT ID, invoice email, payment terms in days, buyer
  reference (BT-10; the Leitweg-ID for public-sector buyers).
- Edited in the company and contact edit forms, in a section of their
  own; contacts without a company are the private customers.

**Which details an invoice uses:** the company's when the invoice has a
company, else the contact's. The contact is then only the person the
invoice is addressed to ("Attn."), its email the fallback invoice
email.

**Issuing** checks, after ADR 39's checks (first failure wins, each with
its own code naming the missing part):
- seller: name, full address, VAT ID or tax number, email, IBAN;
- buyer: full address, invoice email; a VAT ID for `reverse_charge` and
  `intra_community`;
- `small_business` both ways: a small-business seller only issues with
  that tax case, and the case needs a small-business seller.
New drafts start with `small_business` when the seller is one, and the
due date follows the buyer's payment terms, else the seller's default,
else 30 days.

**Snapshot** (B6): issuing now also freezes the seller settings and the
buyer's billing details as they were (`seller`, `buyer` in the JSON).
Issued invoices show both from the snapshot; later edits in tiny-crm or
the settings don't change them.

The e-invoice party model (`Party`, `Seller`) lives in
`tiny-orders-api`, so step 3's XML writer and the checks share it;
tiny-orders maps tiny-crm's billing details onto it.

## Considered

- **Entering the buyer's details on each invoice**: the recipient's data
  belongs with the customer (B5). The invoice keeps its own copy only in
  the snapshot.

## Consequences

- Issuing needs tiny-crm reachable (as in ADR 39) and complete seller
  settings: a fresh instance has to fill in `/seller` before its first
  invoice. The error says which part is missing.
- Invoices issued before this ADR have snapshots without seller and
  buyer; they show what they have.
- tiny-crm gains two endpoints and a form section; its company and
  contact contracts are unchanged.
