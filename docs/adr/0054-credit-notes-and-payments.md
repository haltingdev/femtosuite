# 54. Credit notes and payments; the status follows the balance

- Status: accepted
- Date: 2026-12-21
- Plan: [customer-billing.md](../plans/customer-billing.md), step 4; decisions B11, B12, B18–B21
- Amends: [ADR 26](0026-invoice-lifecycle.md), [ADR 39](0039-invoices-with-lines-and-tax.md)
- Extends: [ADR 37](0037-groups-capabilities-guests.md), [ADR 41](0041-xrechnung-cii.md), [ADR 42](0042-invoice-pdf-zugferd.md), [ADR 43](0043-invoices-by-email-via-crm-mailbox.md)
- Note: Numbered 52 on its branch, renumbered at the merge.
- Amended by: [ADR 69](0069-exact-credits-and-no-guessed-customers.md)

## Context

Since ADR 26 an invoice went `sent → paid` or `sent → cancelled`, and
both were final. That leaves gaps:

- A cancelled invoice had no document behind it. An issued invoice may
  not be changed or deleted (GoBD), so it can only be corrected by a
  further document that refers to it.
- Partial payments and refunds could not be recorded.
- "Outstanding" on the dashboard counted drafts, and every unpaid
  invoice at its full amount.

The plan settled the questions on 2026-12-21:

- B18: full and partial credit notes;
- B19: a mistaken payment may be deleted;
- B20: payments need their own capability;
- B21: a negative balance is money owed back, settled by a refund.

On the name: in German tax law a "Gutschrift" is self-billing (§ 14
Abs. 2 UStG), where the buyer writes the invoice. A correction of our
own invoice is a "Rechnungskorrektur" (or "Stornorechnung"). The
documents are titled that way; their numbers keep the `GS-` prefix from
B17.

## Decision

- **Credit notes are invoices of another kind.** They live in the same
  table (migration 0012):
  - `kind` is `invoice` or `credit_note`;
  - `corrects_id` points to the corrected invoice;
  - numbers come from their own counter, `GS-<year>-<seq>`, assigned on
    issue like invoice numbers (ADR 26).

  A credit note has lines, totals and a snapshot like an invoice, and
  the same locks after issue. Its amounts are positive, as EN 16931 has
  credit notes. They count against the invoice's balance.
- **Full or partial (B18).**
  - "Cancel with a credit note" makes a copy of all lines and issues it
    at once. `PUT /status` with `cancelled` on an issued invoice does
    the same.
  - "Partial credit note" makes a draft with a copy of the lines, to be
    lowered or removed. Recipient, currency and tax case stay the
    invoice's; saving ignores changes to them.
  - On issue, in the same transaction, it is checked against the lines
    of the invoice and of its issued credit notes. Per tax category and
    rate, the credit note may take back at most what is left, and
    something in all. So a rate the invoice didn't have can't appear.
  - A full credit note is offered only while nothing has been credited.
- **The snapshot** of a credit note is the invoice's snapshot (seller,
  buyer, logo as invoiced), with the credit note's totals and
  `corrects` (the invoice's number and issue date).
- **The e-invoice:**
  - The XML has `TypeCode` 381 and the invoice in BG-3
    (`InvoiceReferencedDocument`, number and date), after the monetary
    summation.
  - The payment terms say the amount is credited against the invoice or
    refunded.
  - KoSIT accepts the sample, and the PDF passes the PDF/A-3b check.
  - The PDF is titled "Rechnungskorrektur GS-…", names the invoice, and
    says the amount is credited or refunded instead of asking for
    payment.
  - Mail subject and text say "Rechnungskorrektur" too.
- **Payments (B12, B19, B21).**
  - `invoice_payments` holds the payment date, the amount (negative is
    a refund), a note and who entered it.
  - They are recorded only on issued invoices, never on credit notes.
    A refund is allowed only up to what is owed back.
  - A payment entered by mistake can be deleted.
  - Audit events: `invoice.payment_recorded` and
    `invoice.payment_deleted`.
  - Invoices that were `paid` before this get one payment of their
    amount, dated on their issue date.
- **The status follows the balance (amends ADR 26).**
  - Open = gross − issued credit notes − payments (view
    `invoice_balances`).
  - After each credit note or payment the status is recomputed:
    - `cancelled` when fully credited, even with a refund still owed;
    - `paid` when nothing is open;
    - `sent` otherwise.
  - So `paid` is no longer final.
  - Invoices cancelled before credit notes existed stay cancelled.
  - `PUT /status` stays for compatibility:
    - `paid` records a payment of the open amount today;
    - `cancelled` issues a full credit note;
    - a draft can still be cancelled.
  - A credit note's status doesn't change after issue. It is shown as
    "Issued" (Gestellt), not "Sent".
- **Interfaces:**
  - `POST /api/v1/invoices/{id}/credit-notes` with `{full}`;
  - `GET` and `POST /api/v1/invoices/{id}/payments`;
  - `DELETE /api/v1/invoices/{id}/payments/{pid}`.

  The invoice detail gains `balance`, `payments` and `credit_notes`. A
  list row gains `kind`, `corrects_id`, `corrects_number` and
  `open_cents`. MCP gets nothing new: a person issues and corrects.
- **Capabilities (B20, ADR 37):**
  - Recording and deleting payments, and `PUT /status` with `paid`,
    need the new `orders.payments.record`.
  - Credit notes need `orders.invoices.issue`.
  - Reading the balance is open to members.
- **Pages:**
  - An issued invoice has a "Payments" panel: the balance beside the
    list, and the form. The form offers the open amount, or after a
    correction the refund as a negative amount.
  - A "Credit notes" panel lists the invoice's credit notes and has the
    two buttons.
  - A credit note's page links back to its invoice.
  - In the list, credit notes are marked and have no due date.
  - The dashboard's outstanding sums the open balances of `sent`
    invoices; drafts no longer count.

## Considered

- **Negative lines on credit notes**, as the plan's B11 first said:
  EN 16931 has credit notes with positive amounts.
- **`paid` as a plain status flip** (ADR 26): it can't show partial
  payments, and dunning needs the balances.

## Consequences

- An invoice is never cancelled without a document, and its PDF and XML
  stay as issued. The credit note is the correction, as the
  Rechnungskorrektur under GoBD expects.
- Balances are computed when read, from credit notes and payments. No
  stored amount can drift; the status is the one derived value, and it
  is written in the same transaction.
- Partial payments, overpayments and refunds work, but without bank
  matching. Payments are entered by hand. Dunning (step 7) can build on
  the open amount.
- A credit note is not itself paid. Money back is a refund on the
  invoice, so one balance tells the whole story.
- The wording "Rechnungskorrektur" and the credit note's payment text go
  on the list for the tax adviser.
