# 39. Invoices with line items, recipients and tax cases

- Status: accepted
- Date: 2026-12-20
- Plan: [customer-billing.md](../plans/customer-billing.md), step 1
- Amends: [ADR 15](0015-invoice-integrity.md), [ADR 26](0026-invoice-lifecycle.md)
- Amended by: [ADR 54](0054-credit-notes-and-payments.md), [ADR 69](0069-exact-credits-and-no-guessed-customers.md)

## Context

Until now an invoice in tiny-orders belonged to exactly one order and
had a single amount, with no tax, no lines and no recipient of its own.
The customer-billing plan turns it into a real German invoice: lines,
tax per line, the tax cases of the plan's table, and later the PDF, the
e-invoice and sending by email (steps 2 and 3). Step 1 lays the data
model those build on. All invoices so far are test data (plan,
2026-12-20).

## Decision

**Invoice** (migration 0008 rebuilds the table):
- `order_id` is optional and still unique when set. Invoices without an
  order are the normal case from now on.
- The **recipient** is a tiny-crm company and/or contact (loose ids,
  ADR 5). An invoice from an order takes the order's contact.
- **Currency** is per invoice (ISO 4217, default `EUR`; an order's
  invoice takes the order's currency).
- **Service period:** `service_from` and `service_to` (§ 14 UStG).
- **Tax case** (`tax_case`): one of
  - `standard`, `zero_rated`, `exempt`, `small_business`,
    `reverse_charge`, `intra_community`, `export`, `not_taxable`;
  - `legacy`, for invoices issued before this ADR: not selectable, no
    tax shown.
- A free-text **note** printed above the lines.
- Stored totals: `net_cents`, `tax_cents`, and `amount_cents` (the
  gross total, as before, so totals and the CRM's view keep working).
- A **snapshot** (JSON), written on issue: the recipient's names and
  email as they were, the lines' tax groups and the totals. Step 2 adds
  the seller and the billing address.

**Lines** (`invoice_lines`):
- position, text, `quantity_milli` (thousandths), `unit` (`h`, `pcs`,
  `day`, `flat`; UN/ECE codes HUR, H87, DAY, LS), `unit_price_cents`;
- `tax_category` (EN 16931: S, Z, E, AE, K, G, O), `tax_rate_bp`
  (hundredths of a percent, 1900 = 19 %), `exemption_reason`;
- a **source** (`source_kind` `order_line` or `time_entries`, and the
  ids), so billing runs (step 6) can give hours back;
- `net_cents`.

**Tax per line, from the tax case:**
- Under `standard`, each line picks 19 %, 7 %, `zero` (Z) or `exempt`
  (E, with a reason).
- Every other case fixes the category for all lines, at 0 %:
  `zero_rated` Z, `exempt` and `small_business` E, `reverse_charge` AE,
  `intra_community` K, `export` G, `not_taxable` O.
- The rule lives in one pure function in the contract crate
  (`line_tax`), and the API ignores what a client sends for lines
  under a fixed case.

**Arithmetic** (exact, integers only; amends the plan's B3 wording):
- A line's net is `quantity_milli × unit_price_cents / 1000`, rounded
  half away from zero to whole cents.
- Lines are summed per tax category and rate. The tax of a group is its
  net × rate, rounded once.
- Gross is net plus tax.
- Negative unit prices (discounts) are allowed; quantities must be
  positive.

**Lifecycle (ADR 26 stays, with these changes):**
- A draft is edited as a whole: `PUT /api/v1/invoices/{id}` sends the
  header and all lines, and the lines are replaced.
- **Issuing** is its own step: `POST /api/v1/invoices/{id}/issue`. It
  checks that the invoice:
  - has a recipient and at least one line;
  - has a valid service period;
  - gives a reason on every exempt line;
  - has a due date.

  Then it assigns the number, sets the issue date, writes the snapshot
  and moves the invoice to `sent`. Step 2 adds the seller's and the
  buyer's tax and e-invoice fields (plan B15) to these checks.
- **Status after issue:** `PUT /api/v1/invoices/{id}/status` moves an
  invoice to `paid` or `cancelled` along ADR 26's one-way rules. Credit
  notes replace "cancel after issue" in step 4.
- **Numbers** are `RE-<year>-<seq>` (plan B17). They use the same
  per-year counter, so the sequence continues. Old `INV-` numbers stay
  on the test invoices that have them.
- **Locked lines, in the database too:** triggers refuse to insert,
  change or delete lines of an invoice that isn't a draft. The header
  fields are locked by the update itself (`WHERE status = 'draft'`).
- An issued invoice keeps its order: an order is never deleted, and
  the foreign key is `ON DELETE SET NULL` in case one ever is.

**Creating:**
- From an order (`order_id`):
  - The order's lines become invoice lines (`pcs`, at the order's
    prices, 19 %). The draft is a starting point and can be edited.
  - If `amount_cents` is given, there is one flat line "Order <id>" at
    that net amount instead.
- Without an order: a draft for a CRM company and/or contact, with no
  lines yet.
- Creating with `status: "sent"` issues right away, through the same
  checks.

**Interfaces:**
- **Web:**
  - Every invoice has a page, `/invoices/{id}`. A draft shows an editor
    with header fields and line rows (add and remove rows, save, issue)
    as a plain form, so it works without JavaScript.
  - An issued invoice shows read-only lines, tax groups and totals,
    with "mark as paid" and "cancel".
  - The line editor is a page, not a modal (ADR 7).
  - "New invoice" on the invoices page picks a CRM company or contact.
- **MCP:**
  - `list_invoices` and `get_invoice` (with lines);
  - `create_invoice_draft` (from an order, or for a recipient).

  Issuing stays with people (plan).
- **Search** finds invoices with or without an order, and leads to the
  invoice page.

## Considered

- **Rounding the net once per tax group** (the plan's B3 wording): EN
  16931 requires the invoice total to equal the sum of the line nets
  exactly (BR-CO-10). Rounding per line means the e-invoice needs no
  adjustment lines.
- **The line editor in a modal** (ADR 7): a dozen lines don't fit a
  dialog.

## Consequences

- `InvoiceWithOrder` gains:
  - the recipient company;
  - net and tax;
  - the tax case;
  - the service period.

  `order_id` becomes optional, and `order_external_id` is empty
  without an order. The CRM's history view only reads, so it keeps
  working.
- The old `UpdateInvoice` (`status`, `amount_cents`, `due_date` in
  one) is replaced by the draft update and the status change. The
  amount of a draft now comes from its lines.
- The VAT ID checks for `reverse_charge` and `intra_community`, and the
  notes printed for each tax case, come with step 2 (CRM billing
  details, seller settings) and step 3 (PDF and e-invoice). Until then
  the tax case is stored and shown, but not yet checked against the
  customer's data.
