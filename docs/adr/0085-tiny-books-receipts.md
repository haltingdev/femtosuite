# 85. tiny-books: an app of its own for receipts, seen by who handed them in

- Status: accepted
- Date: 2026-12-27
- Plan: [receipts.md](../plans/receipts.md), step 1
- Extends: [ADR 37](0037-groups-capabilities-guests.md), [ADR 62](0062-attachments-follow-the-record.md)
- Deviates from: [ADR 10](0010-mcp-surface-read-create-first.md) (nothing can be created over MCP)

## Context

Receipts and suppliers' invoices have to be filed with their amounts and
handed to a tax adviser. The backlog put them into tiny-orders. But
every member may read orders and invoices, while receipts hold rent,
insurance and private mistakes, and the tax figures and the DATEV export
that follow need income and expenses together. Unlike the separate
billing app that ADR 38 rejected, receipts share neither the invoice
numbers nor the rules for issued invoices.

## Decision

- **A new app, `tiny-books`** (port 3009, icon `archive`), with contract
  and client crates like the others. The bank import stays in
  tiny-orders.
- **Members see the receipts they handed in.** `books.receipts.manage`
  sees and checks all of them. Every read takes the person, so a query
  without the rule doesn't exist, and a receipt someone may not see is a
  404, which tiny-files goes by for the original. Even a suspected
  duplicate is shown only to people who may see the other receipt.
  Guests and the stack secret get nothing: an app that needs a receipt
  asks as a person. (Since ADR 88, guests in the tax adviser's group read
  checked receipts.)
- **Three states:** inbox, checked, set aside. Only a person checks, and
  only with supplier, date, total and amounts per rate that add up.
  Members edit their own receipts until the first check. Reopening is a
  step in a history that only grows; the database refuses the rest.
- **Amounts are integer cents per tax rate.** The printed tax counts when
  it is at most two cents from ours. Purchases have tax cases of their
  own, which say what may be deducted and what we owe ourselves.
- **The original is in tiny-files.** The receipt is created first,
  because tiny-files asks who may see its file, and removed again when
  storing fails. Without tiny-files nothing is taken in or checked.
  Checking locks the original first (ADR 86), then marks the receipt.
- **Nobody overwrites or checks what they haven't seen:** each change
  carries the revision it is based on, and a file replaced in tiny-files
  since then stops the check.
- **What a file is, its first bytes say.** PDF, JPEG, PNG and XML are
  taken. XML is only downloaded; an e-invoice is shown as text (ADR 87). PDFs are framed by our own page with a
  policy that lets them load nothing, so the proxy adds
  `X-Frame-Options: DENY` only where an app set none.
- **MCP reads only**, as the person, and marks the text as foreign: a
  supplier's file can hold instructions for an assistant.

## Consequences

- One more app to deploy, back up and give a DNS record.
- Whoever manages receipts can read them all, private mistakes included.
  Until the check, a wrong upload can be deleted for good.
- A file detached or deleted in tiny-files before the check leaves a
  receipt without its original. It can't be checked, and the page says so.
- If the app stops between locking and checking, the receipt is in the
  inbox with a locked original. Checking again finishes it.
