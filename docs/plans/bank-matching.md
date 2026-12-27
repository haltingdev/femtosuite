---
title: Bank matching in tiny-orders (import a statement, match payments to invoices)
status: in-progress
created: 2026-12-22
started: 2026-12-22
done:
adrs: [63]
notes: >-
  Backlog item "Bank matching", before launch. M1–M3 decided on
  2026-12-22; M4–M10 are built as proposed. Steps 1 to 3 are done.
---

# Plan: bank matching

## Goal

Someone who sends invoices checks their bank account every week, looks
for each payment, and types it into the invoice. Instead: download the
statement from online banking, drop it into tiny-orders, check the
suggestions, confirm. The payments are recorded, the invoices are paid,
and the overdue list is right before a reminder goes out.

**Done means:** a month's statement with 30 payments that name their
invoice takes one upload and one confirmation, and importing it again
changes nothing.

## Where we are

- Payments are entered by hand per invoice (ADR 54):
  `invoices::record_payment` checks the amount, writes
  `invoice_payments` and moves the status, in one transaction. Bank
  matching adds a way in; it does not change this rule.
- A payment has a date, an amount, a note and who entered it. Nothing
  says which bank transaction it came from.
- `orders.payments.record` is the capability for payments. tiny-orders
  is closed to guests (ADR 37).
- Invoice numbers have one form, `RE-<year>-<seq>`, and issued invoices
  keep the buyer's name in their snapshot.
- tiny-crm's contact import already reads CSV as Excel and others write
  it: encoding, delimiter, quoting, guessed columns
  (`tiny-crm/src/import.rs`).

## Decisions

| # | Decision | Why |
|---|---|---|
| M1 | **Only relevant transactions are stored** (decided): incoming payments, and outgoing ones that fit an open refund. Other outgoing transactions are counted in the result and dropped. | A statement holds salaries, rent and private spending. What isn't stored can't leak. Receipts can import the file again later. |
| M2 | **Formats: CAMT and any CSV** (decided). CAMT is read directly. For CSV the app suggests which column is which; a person corrects it once, and it is remembered for files with the same header. No templates per bank. | Every bank names its columns differently and changes them. |
| M3 | **Sure matches are confirmed together** (decided). They are ticked already and booked with one click; the others are confirmed one by one. Nothing is booked at import. | Fast in the usual case, and a person has looked at everything. |
| M4 | **One transaction can pay several invoices, and one invoice can be paid by several transactions.** Each share is a normal payment linked to its transaction. What is left of a transaction stays visible as unassigned. | Customers pay two invoices at once, or one in instalments. |
| M5 | **A payment already entered by hand is linked, not booked again.** If an invoice has an unlinked payment of the same amount within seven days of the transaction, the suggestion is to link it. | Otherwise the first import books everything twice that was typed in before. |
| M6 | **Importing twice adds nothing**, also when two files overlap (see "Importing twice"). | People download "last 90 days" every week. |
| M7 | **"Not an invoice" sets a transaction aside** and clears its name, IBAN and text; the fingerprint stays, so the next import doesn't bring it back. It can be taken back; then the next import of its statement restores the text. A transaction that paid an invoice in part keeps its text. | A tax refund or a private transfer needs no record here. |
| M8 | **Deleting a payment frees its transaction**, which is then open for matching again. The payment itself is deleted as today (ADR 54). "Undo" on the bank page does it for all payments of a transaction; payments entered by hand before are only unlinked. | A mistake is undone where it is seen. |
| M9 | **The uploaded file is not kept.** | It holds what M1 leaves out. The original belongs to the bank and the bookkeeping. |
| M10 | **Everything here needs `orders.payments.record`**, reading included. | Other payments to the company are nobody else's business. |

## Reading a statement

**CAMT**

- CAMT.053 (statement) and CAMT.052 (interim report), versions 02 and
  08. German banks have been moving to version 08 since November 2025,
  and older downloads are still around. The reader looks at element
  names and not at the version's namespace, so a new version doesn't
  stop it by itself.
- Only booked entries; pending ones are skipped, because their date and
  text can still change.
- A collective booking with details is split into its transactions if
  they add up to the entry. If they don't, or have no amounts, the
  entry stays one transaction.
- Read with `roxmltree`, which is already in the lock file through
  typst. It refuses DTDs by default, so an XML file can't pull in other
  files or blow itself up. The file size is limited (10 MB) and the
  number of transactions too (20,000).

**CSV**

- Fields: booking date, amount (one signed column, or credit and debit
  apart), currency, name, IBAN, purpose. Date and amount are required.
- Many banks write account details above the header, so the header is
  the first row that has a date and an amount column.
- Amounts are read cell by cell; `1.234,56` and `1,234.56` can't be
  confused. A sign may also be in a column of its own (S/H).
- Dates like `03/04/2027` are decided for the whole column. If it leaves
  the order open, the person chooses, and that is remembered too.
- Rows with only a date or only an amount are named and left out; a sign
  that can't be read is never guessed.
- The preview shows the first rows as they were understood, before
  anything is stored.

**Both:** if the file names its account, it is compared with the IBAN in
the seller settings, and the preview warns when they differ. Another
account is allowed, as some companies have two.

## Matching

Compared are issued invoices with an open amount, in the
transaction's currency.

| Level | When | In the list |
|---|---|---|
| Sure | The text names one or more invoices, and the amount is exactly what is open on them together | Ticked, confirmed together |
| Likely | It names an invoice but the amount differs; or the amount is exactly one invoice's open amount and the payer's name or IBAN fits its buyer | Suggested, one by one |
| Possible | Only the amount fits | Offered in the search, never suggested as the answer |

- **Invoice numbers** are found despite how banks and people write them:
  upper or lower case, without hyphens, with the spaces and line breaks
  banks put in (`re 2027 0012`, `RE20270012`, `RE-2027-00 12`). A longer
  number doesn't match a shorter one inside it.
- **Two invoices that fit equally well** are never sure.
- **The payer's IBAN** counts once an earlier confirmed payment from it
  went to the same customer. No extra table; the links already say so.
- **Too little paid** (bank fees, cash discount): the payment is booked
  as it is and the rest stays open. Writing off the rest changes the tax
  and needs a credit note, as today.
- **Too much paid:** the open amount is suggested and the rest stays
  unassigned. It can be booked on the invoice by hand and is then owed
  back (B21).
- **Refunds:** an outgoing transaction is compared the same way with
  invoices where money is owed back, and may name the credit note
  instead. It is stored only if it isn't more than is owed: suppliers
  can have invoice numbers like ours. Issue the credit note first; a
  statement imported before it can be imported again.
- **Returned direct debits** are not handled. The payment is deleted by
  hand.

When a match is confirmed, the amounts are checked again in the
transaction that writes. If the invoice was paid in the meantime, this
one is refused and says why; the others are booked.

## Importing twice

Banks give no reference that is reliably there and unique in both
formats, so:

- Each transaction gets a fingerprint: a hash of account, booking date,
  amount, currency, payer and text without spaces, plus the bank's
  reference when there is one.
- Two equal payments on one day are real and look the same. So the
  import counts: if the file has three with a fingerprint and two are
  stored, one is added.
- The same transactions first as CAMT and then as CSV, or as CSV with
  other columns chosen, have different texts, and the fingerprint can't
  see it. So a new transaction is compared with stored ones that the
  file doesn't have: same account, day and amount, and the payer or text
  doesn't contradict. The CSV preview lists those unticked. CAMT has no
  preview, so the import leaves them out, says so, and offers to import
  them after all.

## Data

Migration 0017 in tiny-orders:

- `bank_imports`: one row per import and account, with the last day it
  covers (for the reminders page) and its counts. No file name.
- `bank_transactions`: account, booking date, amount, currency, payer,
  payer's IBAN, text, fingerprint, number among equals, format,
  its import; `set_aside_at`. Unique on fingerprint and number.
- `bank_matches`: transaction, payment (unique, removed with the
  payment), who confirmed and when.
- `bank_matches.recorded` (migration 0019): whether the match recorded
  the payment or linked one that was there.
- `bank_csv_formats` (migration 0018): header fingerprint, the chosen
  columns and the date order, if a person had to say it.

What is unassigned of a transaction is computed from its matches, as
balances are (ADR 54), and not stored.

## Pages and API

- **"Bank" in tiny-orders** (`/bank`): upload, open transactions with
  their suggestions, "Confirm n matches", a search for another invoice,
  and "Not an invoice". Matched ones are behind a filter.
- **On the invoice**, a payment that came from the bank shows it.
- **On the reminders page:** "Bank data up to 14 March", so nobody
  sends a reminder on old data.
- **Several invoices** (`/bank/{id}/split`): number and amount per line,
  without an amount what is open. Also the way to record more than is
  open, which has to be ticked.
- REST: `POST /api/v1/bank/imports` (the body is the file),
  `GET /api/v1/bank/transactions` with the suggestions,
  `POST` and `DELETE /api/v1/bank/transactions/{id}/matches`. A CSV is
  accepted once its columns were chosen on the page, as there is no
  preview. No MCP tools: a person confirms.
- Audit: `bank.imported` (counts only), `bank.matched`, `bank.unmatched`,
  `bank.set_aside`, next to the existing payment events. No names or
  texts in the log.

## Steps

1. ✅ **CAMT, sure and likely matches:** migration, CAMT reader, importing
   twice, matching, the page with the joint confirmation, linking
   payments entered by hand, assigning one invoice by its number, the
   hint on the reminders page (ADR 63).
2. ✅ **CSV:** move the encoding, delimiter and parsing code from tiny-crm
   to tiny-core so both apps use it; columns, preview, remembered
   formats, the warning for the other format.
3. ✅ **The rest:** several invoices per transaction by hand, refunds,
   undo, REST API.
4. Backlog, UI review of the new page.

Usable for customers after step 2; each step can ship on its own.

## Tests

- Statement files made up for the tests in versions 02 and 08, with a
  collective booking, a pending entry, and hostile XML.
- **Real files are needed before launch**, from at least three banks,
  with names and texts replaced. The formats above come from
  documentation; what banks really write is known only from their files.
- Matching as a table of cases: spellings of numbers, two invoices in
  one payment, equal amounts, wrong currency.
- Overlapping files, equal payments on one day, two people confirming at
  once, an invoice paid in between.

## Not planned

- A live connection to the bank (FinTS, PSD2, EBICS).
- MT940: banks are replacing it with CAMT.
- Booking without a person.
- Outgoing payments and receipts. Since ADR 98 tiny-books takes them.

## Open

- **ZIP files.** Some banks may hand out CAMT as a ZIP with one file per
  day. The upload takes several files at once; whether ZIP is needed
  shows with the first real files, as it means a new dependency and
  limits on unpacking.
- **How long to keep matched transactions**, and whether they count as
  bookkeeping records: ask the tax adviser, with the other questions
  collected in the customer-billing plan.
