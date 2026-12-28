# 102. A receipt is billed on as an invoice line, and only that line says so

- Status: accepted
- Date: 2026-12-28
- Plan: [receipts.md](../plans/receipts.md), step 3
- Extends: [ADR 39](0039-invoices-with-lines-and-tax.md) (a third source
  for lines), [ADR 85](0085-tiny-books-receipts.md),
  [ADR 97](0097-switching-apps-off.md)

## Context

Someone buys something for a customer and passes the cost on. The receipt
is in tiny-books, the invoice in tiny-orders. The cost must not be
forgotten and must not be billed twice, and it has to be free again when
its line or its draft goes. The plan had the invoice stored with the
receipt as well. Then both apps would hold the same fact, and each
removed line would need a call that can fail.

## Decision

- **The invoice line is the only record.** It has the source kind
  `receipt` and the receipt's id. tiny-books stores nothing about it and
  asks tiny-orders, as the person looking. Removing the line or deleting
  the draft frees the receipt without a word between the apps.
- **A receipt is billed while a line with it is on an invoice that isn't
  cancelled.** That includes an invoice credited in full. Credit notes
  copy the lines of their invoice and don't count. Hours differ: they
  stay billed after a full credit note (ADR 56), because tiny-time holds
  their mark.
- **Billed once.** The check and the new line are one write in
  tiny-orders (`POST /api/v1/receipt-lines`), and a trigger holds the
  rule in the database. Saving a draft can drop or change such lines, but
  not add any.
- **No half state.** If the answer gets lost, the page of the receipt
  shows whether the line is there, and trying again can't bill twice. If
  tiny-orders doesn't answer at all, the page says that it can't tell. A
  new draft that gets no line is deleted again.
- **Who:** whoever sees the receipt and holds `orders.invoices.issue`.
  tiny-books acts with the person's session, so tiny-orders checks it
  too. Only a checked receipt can be billed on. The tax adviser sees
  nothing of it.
- **Where to:** an open draft in the same currency, or a new one for a
  company or contact. The customer of the receipt's project, or their
  open draft, is chosen already.
- **The amount is the net amount of the receipt.** It is the gross amount
  if the receipt's tax can't be deducted (`no_deduction`) or the seller is
  a small business. A receipt in another currency counts with what left
  the account, if that is known. The line gets the tax of the invoice, not
  the one on the receipt. Both can be changed on the draft.
- **Reopening a billed receipt** is allowed and leaves the invoice alone,
  since the customer may have it already.
- **Its own switch,** `books.billing`. While it or tiny-orders is off,
  nothing in tiny-books mentions billing on. Lines that exist stay.

## Not answered yet

A tax adviser has not confirmed how costs that are passed on are taxed.
The page says so and points to the draft. Costs paid in the customer's
name (durchlaufende Posten) carry no tax of our own and are not supported
as such.

## Consequences

- Each page of a receipt that was checked once asks tiny-orders, for up to
  five seconds if it hangs. Its health check is cached, so an app that is
  down costs little.
- tiny-books can't list "not billed on yet" without asking for every
  receipt. That list is in the backlog.
- `invoice_lines` was rebuilt to allow the new source kind. After a
  rollback the old version reads and issues invoices with such lines, but
  can't save a draft that has one.
- Two people editing one draft still overwrite each other. Someone who
  saves a draft they opened before the receipt was added removes its line,
  and the receipt is free again.
