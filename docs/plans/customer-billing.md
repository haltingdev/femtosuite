---
title: Customer billing in tiny-orders (invoices with line items, rates, billing runs)
status: in-progress
created: 2026-12-19
started: 2026-12-20
done:
adrs: [39, 40, 41, 42, 43, 54, 55, 56]
notes: steps 1–6 done (ADR 39–43, 54–56); later items in step 7
---

# Plan: customer billing in tiny-orders

## Goal

tiny-orders becomes **orders and invoicing**. It should write proper
German invoices for anything we sell:
- hours tracked in tiny-time, priced at the customer's rate;
- fixed-price items and expenses;
- imported orders, as today.

It also handles credit notes, a printable PDF and an e-invoice. The
decision to put this in tiny-orders rather than a separate app was made
on 2026-12-19 (time-tracking plan, open question 2).

## Where we are

- **Step 4 is done** (ADR 54, 2026-12-21): credit notes, full and
  partial, as e-invoices of type 381 (`GS-` numbers, titled
  "Rechnungskorrektur"); payments and refunds; the status follows the
  open balance; `orders.payments.record` for payments.
- **Step 3 is done** (ADR 41–43, 2026-12-20): the XRechnung XML (CII,
  accepted by KoSIT for every tax case), the ZUGFeRD PDF made with Typst
  (valid PDF/A-3b and ZUGFeRD per the Mustang validator), and sending
  by email through a tiny-crm mailbox (ADR 43 changes B16: no mailbox
  of tiny-orders' own). The logo followed with the settings plan
  (settings.md, step 6, 2026-12-21).
- **Step 2 is done** (ADR 40, 2026-12-20): seller settings, billing
  details in tiny-crm, the e-invoice field checks on issue, both parties
  in the snapshot.
- **Step 1 is done** (ADR 39, 2026-12-20): invoices have lines, a
  recipient, currency, service period, tax case and a snapshot on
  issue; numbers are `RE-<year>-<seq>`; each invoice has its page with
  the line editor. The points below describe the state before it.
- **An invoice belongs to exactly one order** (`order_id NOT NULL
  UNIQUE`) and has **one amount**. It has no line items, no recipient
  of its own and no currency of its own (the currency comes from the
  order).
- **There is no tax:** no rates, no net/gross, no seller or recipient
  details. Today an "invoice" is an internal record, not a document
  that meets § 14 UStG.
- **ADR 15/26 rules to keep:** number per year on issue
  (`INV-<year>-<seq>`), one-way status (`draft → sent → paid`,
  `cancelled`), issued fields locked, business calendar
  `TINY_INVOICE_TZ`, exact money in cents.
- **No PDF, no credit notes.** Both are in the backlog.
- **CRM companies have only a name:** no address, VAT ID or payment
  terms.
- **tiny-time's side is ready** (ADR 38, step 5, 2026-12-20):
  - `GET /api/v1/billable`, `POST /api/v1/entries/mark-billed` and
    `unbill`, in `tiny-time-client`;
  - entries carry `service_id` (B8) and `invoice_id` (B9);
  - a project's customer comes from tiny-projects.

## Decisions to make

| # | Proposal | Why |
|---|---|---|
| B1 | **An invoice has a recipient, its own currency and line items.** The recipient is a CRM company or contact (loose id, ADR 5). `order_id` becomes optional, and stays unique when set. Each invoice records a **service period** (`service_from`, `service_to`). | Invoices without an order are the point of this plan. § 14 UStG requires the date or period of the service. |
| B2 | **Line item:** position, text, quantity, unit, unit price, tax rate and an optional **source**. Quantity is stored in thousandths, as an integer. Units are `h`, `pcs`, `day` and `flat`. The tax rate is stored in hundredths of a percent (1900 = 19 %). The source is the tiny-time entry ids, or an order line. | Exact arithmetic without floating point, as in ADR 26. The source keeps every line traceable and lets a deleted draft give its hours back. |
| B3 | **Tax per line; totals per tax category and rate.** The net sum per category and rate is rounded once, then the tax is computed. **All relevant tax cases from the start** (decided 2026-12-20). Each maps to an EN 16931 VAT category code (in brackets) and prints its required note. See the table "Tax cases" below. | This is the usual German method, and it avoids rounding differences between lines and totals. The e-invoice (B14) needs the category per line anyway. |
| B4 | **Seller details are settings**, maintained by admins (ADR 24): name, address, tax number and/or VAT ID, bank details, footer, logo. | One org per instance (hosting plan H1), so one seller. |
| B5 | **Billing details on CRM companies and contacts:** billing address, VAT ID, payment terms in days, invoice email, and optionally a different invoice recipient. This is a change in tiny-crm. | The recipient's data belongs with the customer, not with each invoice. |
| B6 | **Snapshot on issue.** When an invoice is issued, it stores a frozen copy of the seller, the recipient and the totals. All its lines are locked, which extends ADR 26's lock. Later edits in CRM or settings don't change issued invoices. | Issued invoices must stay as they were sent (GoBD). |
| B7 | **Bill rates**, the most specific valid one wins: 1. customer + project + service type; 2. customer + project; 3. customer + service type; 4. customer; 5. service type; 6. the default. Each has an amount, a currency and a "valid from" date. A line stores the rate it used. | This covers negotiated prices per customer and per project without per-entry overrides. |
| B8 | **Service types** (e.g. "Consulting", "Development", "Travel time") are kept in tiny-orders. tiny-time entries get an optional `service` field to pick one. This is a small change in the time-tracking plan. | It is the usual axis for different prices. Employees choose what kind of work it was, not the price. |
| B9 | **Billing run:** 1. pick a customer (and optionally a project) and a period. 2. Fetch approved billable hours from tiny-time. 3. Price them (B7). 4. Preview, grouped by task, service type or employee, with one line per group or per entry. 5. Create a draft. 6. tiny-time marks the entries `billed`, with the draft's id. **Deleting the draft gives the entries back** (`unbill`). When the invoice is issued, they stay billed for good. | No hour is billed twice or lost. The two apps agree through the entry ids stored on the lines. |
| B10 | **Rounding of hours** is a setting per customer: per entry, or per line after summing. The step is 1, 6, 15 or 30 minutes. | Customers' contracts differ. This also answers the time plan's rounding question. |
| B11 | **Credit notes** are a document of their own with their own number range (`GS-<year>-<seq>`, B17), referring to the original invoice. They are full or partial, with negative lines. **Cancelling an issued invoice creates a full credit note**; only drafts are simply cancelled or deleted. | GoBD: an issued invoice is never changed or deleted, only corrected by another document. This replaces ADR 26's `sent → cancelled` with a credit note. |
| B12 | **Payments:** record the date and amount, partial payments allowed. The invoice is `paid` when the open balance is 0. The dashboard's "outstanding" uses the open balances. | A simple status flip can't show partial payments, and dunning (later) needs the balances. |
| B13 | **Output:** a printable HTML view, plus a **PDF made on the server with Typst** (embedded as a library, one template; no headless browser). Issued PDFs are stored, and locked once tiny-files exists. | Typst gives proper typography from a text template, runs in-process and fits the Rust stack. A browser in the image would be heavy. |
| B14 | **E-invoice from the first issued invoice** (decided 2026-12-20, not left for later). Every issued invoice gets an **XRechnung XML (CII, EN 16931)** and a **ZUGFeRD PDF** (profile EN 16931: the Typst PDF as PDF/A-3 with that XML embedded). The ZUGFeRD PDF is the default document; the bare XML is for public-sector buyers and portals. Both are checked in tests with the KoSIT validator (XRechnung configuration). Before issuing, an invoice is checked for the fields the e-invoice needs (B15). A draft that would fail is not issued, and the error names the missing field. | German B2B e-invoicing: receiving has been required since 2025. Issuing becomes required for us on 1 Jan 2028. Doing it from the start means every document we send is already valid, and the data model doesn't have to change again. CII serves both formats. |
| B16 | **Sending by email in the first version** (decided 2026-12-20). "Issue and send" emails the ZUGFeRD PDF (and, for buyers who want it, the XRechnung XML) to the customer's invoice email (B5).<br>- It goes out through a **sending mailbox** set in the seller settings (B4): SMTP with a password or OAuth.<br>- Sending uses `tiny-mail` (SMTP, OAuth, and the fake backend in tests), like ticket replies in tiny-crm (ADR 32). The login is stored encrypted, as the CRM stores its mailboxes.<br>- Subject and text come from a template per language.<br>- Each send is logged on the invoice (when, to whom, the message id) and as the audit event `invoice.sent`.<br>- A failed send leaves the invoice issued and says why. "Send again" is possible.<br>- Sending is optional: download and send by hand still works. | The email-tickets plan already built the mail plumbing. Invoices are its next user, and the plumbing doesn't have to be built twice. |
| B17 | **Number format** (decided 2026-12-20): `RE-<year>-<seq>` for invoices and `GS-<year>-<seq>` for credit notes. The sequence has four digits (`RE-2027-0001`) and widens past 9999. Numbers are assigned on issue, per year in the business calendar (ADR 26). | The usual German format. Since there are only test invoices so far, nothing has to keep the old `INV-` numbers. |
| B15 | **Data the e-invoice needs** is part of the model from step 1:<br>- **Seller (B4):** VAT ID or tax number, an electronic address (email), bank details (IBAN, BIC, account holder).<br>- **Buyer (B5):** address with country code, VAT ID where the tax case needs it, an electronic address (email), and the **buyer reference** (Leitweg-ID for public-sector buyers, otherwise any reference or "n/a").<br>- **Invoice:** payment terms and due date, service period (B1).<br>- **Lines:** units as UN/ECE Rec. 20 codes: `h` → HUR, `pcs` → H87, `day` → DAY, `flat` → LS. | EN 16931 and the XRechnung rules (BR-DE-*) refuse an invoice without these. Checking before issuing is easier than correcting afterwards (B6, GoBD). |

## Tax cases (B3)

| Case | Category | Rate | When | Required note on the invoice |
|------|----------|------|------|------------------------------|
| `standard` | S | 19 % or 7 % per line | Domestic sales, the normal case | none |
| `zero_rated` | Z | 0 % | Zero rate by law, e.g. solar panels (§ 12 Abs. 3 UStG) | the legal reason |
| `exempt` | E | none | Tax-exempt services (§ 4 UStG, e.g. training, healthcare) | the exemption and its paragraph, entered per line |
| `small_business` | E | none | The seller is a small business (§ 19 UStG) | "No VAT charged as a small business under § 19 UStG" |
| `reverse_charge` | AE | none | Buyer owes the tax: EU B2B services (§ 3a Abs. 2, § 13b Abs. 1) and domestic § 13b cases (e.g. construction work) | "Reverse charge"; buyer's VAT ID required for EU buyers |
| `intra_community` | K | none | Goods to a business in another EU country (§ 4 Nr. 1b, § 6a UStG) | the tax-exempt intra-community supply; both VAT IDs required |
| `export` | G | none | Goods exported outside the EU (§ 4 Nr. 1a, § 6 UStG) | "Tax-free export delivery" |
| `not_taxable` | O | none | Services not taxable in Germany, e.g. B2B services to customers outside the EU (§ 3a Abs. 2) | "Not taxable in Germany" |

- **Per invoice and per line:**
  - The invoice has a **tax case**, chosen from the customer's country
    and VAT ID when there are both, and changeable on the draft.
  - `standard` lets each line pick 19 %, 7 %, `zero_rated` or `exempt`.
  - Every other case applies to all lines of the invoice.
  - `small_business` is a seller setting (B4) rather than a per-invoice
    choice. While it is on, every invoice is `small_business`.
- **Checks on issue (B15):**
  - `reverse_charge` with an EU buyer and `intra_community` need the
    buyer's VAT ID;
  - `intra_community` also needs the seller's;
  - `exempt` needs a reason on each such line.
- **Later reporting:** EU sales without German VAT also belong in the
  EC Sales List (Zusammenfassende Meldung). That report is a later
  export (step 8), so its data has to be on the invoice: the buyer's
  VAT ID, the tax case and the date.
- The notes' wording and the choice of cases are to be confirmed with
  the tax adviser before the first real invoice. They are texts in the
  locale files, not code.

## Migration of existing invoices

There are only test invoices so far (answered 2026-12-20), so the
migration only has to be correct, not careful:

- Every existing invoice gets **one line**: "Order <external id>", with
  quantity 1 and the stored amount.
- Its recipient is the order's CRM contact, and its currency is the
  order's currency.
- Its tax mode is `legacy`: no tax shown, marked as created before
  billing existed.
- Issued ones keep their numbers and dates, and get no PDF and no
  e-invoice after the fact.
- The `amount_cents` column stays as the gross total, so the API keeps
  working while clients move to lines.

## Interfaces

- **REST:**
  - invoices with lines;
  - `POST /api/v1/invoices/{id}/issue` and `/send` (B16);
  - credit notes, payments, rates, service types, billing runs
    (preview and create);
  - `GET /api/v1/invoices/{id}.pdf` and `.xml`.
- **MCP:**
  - `list_invoices`;
  - `billing_preview` ("what would we bill ACME for November?");
  - `create_invoice_draft`.

  Issuing and credit notes are not available over MCP; a person does
  those.
- **Interop:**
  - tiny-time: `billable`, `mark-billed`, `unbill`;
  - tiny-crm: billing details, and the invoices list on the company
    page;
  - tiny-files: stored PDFs.

## Steps

1. **Data model:**
   - invoices with recipient, currency, service period and lines;
   - tax per line and tax mode;
   - snapshot on issue;
   - migration of existing invoices;
   - invoice editor with lines (its own page, ADR 39);
   - i18n (ADR 30).

   Amends ADRs 15 and 26. **Done** (ADR 39, 2026-12-20).
2. **Seller settings** and **CRM billing details** (tiny-crm), with the
   e-invoice fields (B15). **Done** (ADR 40, 2026-12-20); the logo
   came later from tiny-auth (settings.md, step 6).
3. **Printable view, PDF and e-invoice:**
   - Typst PDF;
   - XRechnung XML (CII);
   - the ZUGFeRD PDF/A-3 with the XML embedded;
   - the checks on issue;
   - KoSIT validation in tests;
   - sending by email (B16): the sending mailbox in the seller
     settings, "Issue and send", the send log.

   **Done** (ADR 41–43, 2026-12-20). Sending goes through a tiny-crm
   mailbox, and issuing and sending are two buttons (ADR 43).

   From here on, issuing an invoice produces a valid e-invoice, and it
   can go straight to the customer.
4. **Credit notes** and **payments**. The `sent → cancelled` change
   creates a credit note. Credit notes are e-invoices too (type 381).

   **Done** (ADR 54, 2026-12-21).
5. **Rates, service types, rounding settings.**

   **Done** (ADR 55, 2026-12-21): `/settings/rates`, the API under
   `/api/v1/service-types`, `/rates` and `/rounding`, and service types
   on invoice lines.
6. **Billing runs** with tiny-time. Its side is done (time-tracking plan
   step 5).

   **Done** (ADR 56, 2026-12-21): `/billing`, the API under
   `/api/v1/billing`, the MCP tool `billing_preview`; removed lines and
   deleted drafts give hours back.
7. Later: dunning (by email, B16), recurring invoices, DATEV export,
   the EC Sales List export. Dunning and recurring invoices are done
   in their own plan, [reminders-recurring.md](reminders-recurring.md)
   (ADR 57).

Steps 1–4 turn today's invoices into real ones, e-invoices included.

## Open questions

1. ~~Tax situation~~ — decided (2026-12-20): all relevant tax cases
   from the start (see "Tax cases").
2. ~~E-invoice deadline~~ — answered (2026-12-19): issuing becomes
   mandatory for us on 1 Jan 2028. Decided (2026-12-20): build it
   anyway with the first issued invoices (B14, step 3).
3. ~~Issued invoices in production?~~ — answered (2026-12-20): test
   data only.
4. ~~Invoice by email~~ — decided (2026-12-20): in the first version
   (B16).
5. ~~Number format~~ — decided (2026-12-20): `RE-2027-0001` and
   `GS-2027-0001` (B17).

6. ~~Credit notes and payments in detail~~ — decided (2026-12-21) for
   step 4:
   - **B18** full and partial credit notes. Full: one click on an
     issued invoice, issued at once, and the invoice becomes
     `cancelled`. Partial: a draft that starts as a copy of the
     invoice's lines and may only lower them.
   - **B19** a payment entered by mistake can be deleted (audit event
     `invoice.payment_deleted`). The status follows the open balance,
     so `paid` is no longer final (amends ADR 26).
   - **B20** recording payments needs the new capability
     `orders.payments.record` (ADR 37), apart from issuing.
   - **B21** a credit note on a paid invoice leaves a negative balance
     ("credit owed"); a refund, a payment out, brings it back to 0.

7. ~~Rates and service types in detail~~ — decided (2026-12-21) for
   step 5:
   - **B22** a new capability `orders.rates.manage` changes service
     types, rates and rounding. Reading rates needs it or
     `orders.invoices.issue`; other members don't see prices. The list
     of service types is open to members (tiny-time's picker).
   - **B23** customer-specific rates (B7 levels 1–4) are for CRM
     **companies**, as tiny-time's billable `customer_id`. An invoice
     to a contact without a company gets the service-type or default
     rate.
   - **B24** in the invoice editor, a line can pick a service type. An
     empty price is then filled from the rate for the invoice's company,
     currency and service period end, and the line keeps the rate it
     used. A typed price wins, and the line then keeps no rate.
   - **B25** rounding (B10) has an org default (per line after summing,
     15 minutes), overridable per company. Minutes are rounded **up** to
     the step. Billing runs (step 6) apply it; step 5 stores it.

8. ~~Billing runs in detail~~ — decided (2026-12-21) for step 6:
   - **B26** the preview groups hours **per service type** by default
     and can switch to per task, per employee, per project, or one line
     per entry. Hours at different rates never share a line.
   - **B27** removing a line that came from time entries **gives its
     hours back** when the draft is saved (`unbill` for those entries);
     deleting the draft gives all of them back (B9).
   - **B28** hours without a rate that applies are **listed in the
     preview**, with a link to the rates; the draft can't be created
     until they have one.
   - **B29** one run is **one invoice** for one customer and period,
     with all its projects; picking a project narrows it. Lines name
     their project when there is more than one.

All open questions are settled. Still to be confirmed with the tax
adviser before the first real invoice:

- the tax notes' wording (see "Tax cases");
- the title "Rechnungskorrektur" for our credit notes ("Gutschrift"
  means self-billing under § 14 Abs. 2 UStG);
- the credit note's payment text (ADR 54).
