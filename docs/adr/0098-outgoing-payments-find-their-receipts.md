# 98. Outgoing payments go to tiny-books and find their receipts there

- Status: accepted
- Date: 2026-12-27
- Plan: [receipts.md](../plans/receipts.md), step 4
- Amends: [ADR 63](0063-bank-matching.md) (outgoing transactions are no longer dropped)
- Extends: [ADR 85](0085-tiny-books-receipts.md),
  [ADR 97](0097-switching-apps-off.md)

## Context

tiny-orders reads bank statements and dropped every outgoing transaction
that was no refund (ADR 63, M1). They are what shows that a receipt is
paid, and which receipt is missing. They also hold salaries and private
spending, which most people who may read invoices should not see.

## Decision

- **The statement is still uploaded in tiny-orders.** It keeps incoming
  payments and refunds it owes, and passes the other outgoing ones on to
  tiny-books, which stores them. tiny-orders stores none of them.
- **Passing on happens as the person who imports**, with their session,
  and only if they hold `books.receipts.manage`. For everyone else the
  import does what it did before. The stack secret opens no bank data.
- **An import never fails because of tiny-books.** What tiny-orders keeps
  is stored first. If tiny-books doesn't answer, the page says that
  payments are missing, and importing the same file again adds them.
- **One rule for "already there".** Fingerprint, counting among equals
  and "similar" from another format moved from tiny-orders to
  `tiny_core::bank`, unchanged. A test pins a fingerprint, because the
  databases of running instances hold them.
- **A person confirms every match.** Sure means that the text names the
  receipt's number and the amount is what is open on it. Suppliers'
  numbers can be anything, so one under six characters counts only when
  the supplier fits as well. Amount and supplier alone are likely. An
  amount alone is only a hint.
- **The supplier fits** by name, by a word of it in the text (card
  payments name the payment service), by the IBAN on its e-invoice, or by
  an IBAN that was confirmed for this supplier before.
- **Subscriptions** have the same amount each month: over all
  transactions, the pairs closest in time go first.
- **Confirming records a normal payment** on the receipt, or links one
  that was entered by hand. Undo deletes only what matching recorded.
  Deleting the payment or the receipt, or setting the receipt aside,
  frees the transaction.
- **Another currency:** the amounts can't be compared, so a receipt takes
  what is left of the transaction and counts as paid. What left the
  account becomes its paid amount in our currency, if nobody typed one.
- **"Paid, but no receipt"** lists the rest until someone says that a
  payment needs none. That clears payee, IBAN and text and keeps the
  fingerprint, so another import doesn't bring it back.
- **Only `books.receipts.manage` sees any of it**, reading included. The
  person who handed a receipt in sees that it is paid. The tax adviser
  sees the payment without a word about the bank. MCP has no bank tools.
  Logs and the receipt's history hold no payee and no text.
- **It has a switch of its own,** `books.bank`. While it is off, or all of
  tiny-books, tiny-orders passes nothing on and reports no failure. With
  only `orders.bank` off, the list stays and no longer links to imports.

## Consequences

- Both apps have a bank page. tiny-books links to the upload in
  tiny-orders, so whoever keeps the books needs both apps, and
  `orders.payments.record` besides `books.receipts.manage`.
- A tiny-books that isn't installed looks like one that is down. The
  message after an import covers both.
- An outgoing payment that tiny-books took can later fit a credit note.
  If the statement is imported again, both apps then have it, and it has
  to be set aside in tiny-books.
- A supplier's refund comes in and stays in tiny-orders, where it fits no
  invoice. It is set aside there, and typed in on the receipt by hand.
- The CSV preview shows what is similar only for payments that
  tiny-orders keeps. Outgoing ones that tiny-books takes for similar are
  left out and counted afterwards, and only a CAMT import or the REST API
  can take them after all.
