---
title: "Receipts, in a bookkeeping app of their own (tiny-books)"
status: done
created: 2026-12-27
started: 2026-12-27
done: 2026-12-28
adrs: [85, 86, 87, 88, 98, 102, 103, 104]
notes: >-
  Decided with the user on 2026-12-27: R1 (a new app, tiny-books, instead
  of tiny-orders), R2, R4, R12's place after the bank step, R14, R15 and
  R16. R3, R5 to R11 and R13 were built as proposed in step 1, R15 in
  step 2; the rest are still proposals. The model test on real receipts
  was run on 2026-12-28.
---

# Plan: receipts (Belege)

## Goal

Someone photographs a receipt or drops in a supplier's invoice, and it is
filed, readable and ready for the tax adviser. At the end of the month,
one download holds everything the adviser needs.

**Done means:** a month with 30 receipts is checked in one sitting, and
the ZIP goes to the tax adviser without a question about a missing file
or a total that doesn't add up.

Not planned: approval steps, travel expenses, double-entry bookkeeping,
paying suppliers.

## Where we are

- Step 1 is built (ADR 85, 86): tiny-books with receipts typed in and
  checked by hand. Step 2 is built (ADR 87, 88): e-invoices are read,
  months handed over, and the tax adviser can read. Step 4 is built
  (ADR 98): outgoing payments find their receipts. Step 3 is built
  (ADR 102): receipts go on customers' invoices. Step 5 is built
  (ADR 103): a model reads photos and plain PDFs if the organisation wants
  that. Step 6 is built (ADR 104): a mailbox brings receipts in. What
  follows describes the time before all six.
- tiny-orders holds the money coming in: invoices, credit notes,
  payments, tax cases, seller details. It is about 14,000 lines of Rust.
- **The bank import is in tiny-orders** and drops outgoing transactions
  unless they fit an open refund (ADR 63, M1).
- tiny-files stores contents by hash and attaches files to records. A
  file uploaded to a record is seen by whoever may read the record
  (ADR 62). Locking a file is not built (files plan, step 5).
- Mail attachments are counted, not extracted (`tiny-mail-core`).
- We write XRechnung (CII) and ZUGFeRD, but read neither.

## The main question: where do receipts belong?

| Option | For | Against |
|---|---|---|
| A. tiny-orders, as in the backlog | The bank import, tax cases and seller details are there. Tax figures could read one database. | The app is about customers and sales. Receipts share no table with orders, quotes or invoices. Tax figures, DATEV and supplier files would follow, in what is already a large app. |
| B. tiny-files | The originals are there anyway. | A receipt is a record with amounts, tax and a payment; the file is its evidence. tiny-files would need to know about tax. |
| **C. A new app, `tiny-books`** | One place for what the bookkeeping needs: receipts now, tax figures and the DATEV export later. Its own access rule. tiny-orders stays the sales app. | A new app to deploy and back up. Bank data and issued invoices have to cross an API. |

**Decided on 2026-12-27: C.** What decided it:

1. **Tax figures and DATEV need both sides**, income and expenses. They
   belong to neither sales nor receipts. In tiny-orders they would turn
   it into the bookkeeping app under the wrong name.
2. **The default access is the opposite.** Every member may read orders
   and invoices (ADR 37). Receipts hold rent, insurance and private
   mistakes, so a member should see only their own. tiny-orders could do
   this per page, as the bank page does, but each search, list and MCP
   tool would have to remember it.
3. **Receipts are useful without orders.** Someone who writes invoices
   elsewhere still has to hand over receipts.

**Why this differs from ADR 38**, which rejected a separate
`tiny-billing`: billing would have shared the invoice numbers and the
rules for issued invoices with tiny-orders. Receipts share neither.

**What C costs:** the bank import. See "Bank transactions" for how one
upload still serves both apps. If receipts were certain to stay a small
list, without tax figures or DATEV, A would be the cheaper answer.

## What goes where

| | App |
|---|---|
| Quotes, invoices, credit notes, customers' payments, reminders | tiny-orders, unchanged |
| Bank statement upload | tiny-orders, unchanged; it passes outgoing transactions on |
| Receipts, categories, suppliers' payments, monthly handover | tiny-books |
| Tax figures and DATEV export (own plans, later) | tiny-books, reading issued invoices and payments from tiny-orders |
| Seller details (VAT ID, small business) | tiny-orders for now, read through its API |
| Original files | tiny-files, locked |

## Decisions (proposed, unless marked as decided)

| # | Decision | Why |
|---|---|---|
| R1 | **A new app `tiny-books`**, port 3009, with contract and client crates (ADR 1). Decided 2026-12-27. | See above. 3008 is tiny-calendar. |
| R2 | **Every member can hand in receipts and sees their own** (decided 2026-12-27). `books.receipts.manage` sees and checks all of them. Guests: see R15. | Whoever paid has the receipt. |
| R3 | **Three states: inbox, checked, set aside.** Only a person marks a receipt as checked. Reopening is possible and is kept in the receipt's history. | Whatever a file or a model says is a suggestion. |
| R4 | **The original goes to tiny-files and is locked when the receipt is checked** (decided 2026-12-27): from then on no new version, no deletion, no detaching, also after reopening. In the inbox a wrong upload can still be deleted. Without tiny-files the upload is refused with a clear message. | The original is the evidence, and for an e-invoice that is the XML. But a private photo uploaded by mistake must be removable. A second file store would need its own quota and backup. |
| R5 | **Amounts per tax rate**, in integer cents: net, tax and gross. The app checks that they add up. It accepts the printed tax when rounding differs by a cent or two, and says so. | A supermarket receipt has 7 % and 19 %. Suppliers round differently from us. |
| R6 | **Purchases have their own tax cases:** `standard`, `small_business`, `exempt`, `reverse_charge`, `intra_community`, `import`, `no_deduction`. | The sales cases describe what we charge. Here the question is what may be deducted and what we owe ourselves. |
| R7 | **Categories are data**, a short list with names people use (software, travel, office). The mapping to SKR03/SKR04 comes with DATEV. | Nobody should need an account number to file a train ticket. |
| R8 | **Payments are rows** with date and amount, as for invoices (ADR 54). "Paid on the spot" is one tick. | Tax figures by payment date need the date; some invoices are paid in parts. |
| R9 | **Foreign currency keeps both amounts**: the one on the receipt and the euros that left the account. | Common with software subscriptions. |
| R10 | **Duplicates are flagged, not refused**: the same file hash, or the same supplier, number and total. | The photo and the PDF of one invoice are two files. |
| R11 | **The supplier is text on the receipt**, with names suggested from earlier ones. No CRM company is created. | The CRM is about customers. A link can come later. |
| R12 | **Reading photos is an optional integration**, off by default (ADR 58), with a replaceable provider. The setup page says what is sent and where. | Receipts leave the instance only if an admin decides so. |
| R13 | **MCP reads only, as the person.** Text from a receipt is marked as foreign. | A supplier's file can hold instructions for an assistant. |
| R14 | **A receipt can be billed on to a customer in the first version** (decided 2026-12-27), and has an optional project link (loose id, ADR 5). See "Billing on". | Costs passed on by hand are forgotten or billed twice. |
| R15 | **The tax adviser gets the monthly ZIP and read access** (decided 2026-12-27): guests in a group chosen in the settings read checked receipts and their files, and nothing else. | Guests hold no capabilities (ADR 37), so the group is what lets them in. |
| R16 | **Outgoing bank transactions without a receipt are kept until set aside** (decided 2026-12-27), for the list "paid, but no receipt". Setting one aside clears its name and text. Only `books.receipts.manage` sees them. | The list is what people look for at the end of the year. Salaries and private spending are cleared with one click. |

## Getting receipts in

1. **Upload**, several files at once: PDF, XML, JPEG, PNG. Each becomes
   one receipt in the inbox.
2. **Phone**: the same page with the camera as a source, and on phones
   and tablets a button that opens the camera directly and sends the
   photo at once (2026-12-28). A photo taken that way on an iPhone
   arrived as JPEG.
3. **Mail** (ADR 104): a mailbox for receipts, polled with
   `tiny-mail-core`. Each usable attachment becomes a receipt with its
   sender shown. Anyone can write to that address, so size and number
   are limited and nothing from it is ever checked automatically.

An upload creates the receipt first and then stores the file on it,
because tiny-files asks the record's app who may see a file. If storing
fails, the receipt is removed again.

## Reading them

- **E-invoices** are read without a model: XRechnung in both syntaxes
  (CII and UBL) and the XML inside a ZUGFeRD PDF. `roxmltree` and `lopdf`
  are already in the workspace. DTDs are refused and sizes limited, as
  for bank statements.
- **The XML wins** over what the PDF shows, and the page says that the
  values come from the e-invoice.
- **Photos and plain PDFs** can be read by a model, which suggests
  supplier, date and amounts (ADR 103). Suggested fields are marked until a
  person saves them. Of a PDF up to 10 pages are read, or as many as the
  organisation allows.

## Bank transactions

People should upload a statement once. So the upload stays in
tiny-orders:

- On import, tiny-orders passes outgoing transactions that fit no refund
  to tiny-books, as the signed-in person. It stores none of them itself,
  so M1 stays true there.
- tiny-books stores them and suggests the receipt each one paid, by amount
  and by number or supplier. A person confirms.
- What is left is the list **"paid, but no receipt"**. A receipt that
  arrives later is matched from there. "Needs no receipt" (salary, tax,
  private) clears name and text and keeps the fingerprint, as M7 does.
- Importing twice adds nothing, with the rules of ADR 63: fingerprint,
  number among equals, and the check for the same transaction from
  another format. tiny-books has to apply them to its own rows.
- Without tiny-books, or without the right to manage receipts,
  everything stays as it is today. If tiny-books is down, the import says
  that outgoing payments are missing, and importing again adds them.

Moving the whole bank page to tiny-books would be cleaner on paper. It
would also cut confirming a payment and updating its invoice into two
databases, where today both happen in one transaction.

## Billing on

- "Bill on" on a checked receipt adds a line to a new or open invoice
  draft in tiny-orders, as the signed-in person, who needs
  `orders.invoices.issue`. The customer comes from the project if there
  is one.
- The line has the receipt's net amount and the tax of the
  invoice, not the tax printed on the receipt. Someone who can't deduct
  the tax bills the gross amount. The amount can be changed on the draft.
- The line keeps the receipt as its source, like billed hours (ADR 56). A
  receipt is billed once. Removing the line or deleting the draft gives
  it back.
- Built as described on 2026-12-28 (ADR 102). Only tiny-orders knows what
  is billed; tiny-books asks. The tax adviser's answer (open question 4)
  is still missing, and the page says so.
- Costs paid in the customer's name (durchlaufende Posten) are treated
  differently and are left out until the tax adviser has answered.

## Handover

"Hand over March" makes a ZIP with the original files and a CSV list:
date, supplier, number, category, tax case, net, tax and gross per rate,
payment date and file name. The adviser can also sign in and read (R15).
tiny-books hands out the files itself after its own check, because
tiny-files gives guests no attachments (ADR 62).

The ZIP covers checked receipts and names those still in the inbox. A
receipt changed after it was handed over is marked, and the next handover
lists it again.

## Data

`books.db`, first migration:

- `receipts`: state, supplier, supplier's VAT ID, number, receipt date,
  service period, currency, totals, euro total, tax case, category,
  project, source (upload, mail), file id and hash, who handed it in, who
  checked it and when. Not the invoice it was billed on: that is asked
  from tiny-orders (ADR 102).
- `receipt_taxes`: receipt, rate, net, tax.
- `receipt_payments`: receipt, date, amount, bank transaction if any.
- `bank_transactions`: outgoing ones, with fingerprint and `set_aside_at`.
- `receipt_events`: append-only history of changes.
- `categories`, `handovers`, `handover_receipts`.

Credit notes from suppliers are receipts with negative amounts.

## Steps

1. **Done (2026-12-27, ADR 85, 86). The app and receipts by hand:** crates, sign-in, access rule, compose,
   Caddy and backup entries; locked files in tiny-files; upload, typing
   in, checking, duplicates, project link, list and search. ADR for the
   new app.
2. **Done (2026-12-27, ADR 87, 88). E-invoices and handover:** read
   XRechnung and ZUGFeRD; the monthly ZIP; read access for the tax
   adviser. Tested with what tiny-orders writes and with UBL samples of
   our own; the public XRechnung samples and invoices of real suppliers
   have not been tried.
3. **Done (2026-12-28, ADR 102). Billing on:** the line source in
   tiny-orders, giving receipts back, its own switch.
4. **Done (2026-12-27, ADR 98). Bank:** tiny-orders passes outgoing
   transactions on; suggestions, confirmation and "paid, but no
   receipt". Amends ADR 63. Tested with statements of our own; a real
   one has not been tried.
5. **Done (2026-12-28, ADR 103). Reading photos and PDFs:** the integration
   `receipt_reading`, off by default, with the organisation's own key,
   Mistral or any provider with OpenAI's interface, agreement before the
   first receipt and limits in pages per month and person. Built after a model test,
   whose tool is in
   [scripts/receipt-spike](../../scripts/receipt-spike/README.md),
   candidates are in its `models.json`.

   Result, 2026-12-28: `mistral-ocr-latest` on 33 till receipts
   from five shops, ten of them sideways, ten creased. Supplier, total
   and currency right on all; the date missing once; one tax rate wrong
   (11 instead of 19 %), which comparing the rate with net and tax finds.
   The receipt number is right on 17 and wrong on 11, mostly because the
   card terminal's number was taken. About 4 seconds and half a cent
   each. Not tested: other shops, restaurants, fuel, foreign currency,
   and the other candidates.
6. **Done (2026-12-28, ADR 104). Receipts by mail:** attachments in
   `tiny-mail-core`, one mailbox with a password, its page under Settings.
   Tested with a fake mail server; a real mailbox has not been tried.
7. **Done (2026-12-28). UI review** of all pages with unslop and
   impeccable, at desktop and phone size
   ([ui-review.md](../ui-review.md)). A real phone has not been tried.

Usable after step 2. The first version is steps 1 to 4 with their UI
review. Tax figures and DATEV get their own plans afterwards; they need a
call in tiny-orders that lists payments over a period, which today exists
only per invoice.

## Tests

- E-invoices: the ones tiny-orders writes, the public XRechnung samples in
  both syntaxes, hostile XML, a PDF with a broken attachment.
- Access: a member can't reach someone else's receipt through the list,
  search, REST, MCP or tiny-files.
- Guests: only checked receipts, no bank data, no inbox, no totals of what
  they can't see.
- Billing on: twice at once, a deleted draft, tiny-orders down halfway.
- Locked files: every path in tiny-files that changes or deletes,
  including the trash purge and folder sync.
- Amounts as a table of cases: two rates, rounding, negative, foreign
  currency.
- Bank: the same statement twice, tiny-books down during an import.

## Open questions

1. ~~A new app, or tiny-orders after all?~~ Decided (2026-12-27): a new
   app.
2. ~~Keep outgoing transactions without a receipt?~~ Decided (2026-12-27):
   yes, until set aside (R16).
3. **The name.** `tiny-books` in code; "Bookkeeping" / "Buchhaltung" in
   the interface.
4. **For the tax adviser.** Step 3 was built without the answer: how
   costs billed on are taxed, and what counts as paid in the customer's
   name. Before we advertise
   any of it: whether a photo may replace the paper, how long originals
   must be kept, whether history and locking are enough for GoBD, the
   purchase tax cases, and which columns the handover list needs.
