# 63. Bank statements are imported and matched to invoices

- Status: accepted
- Date: 2026-12-22
- Plan: [bank-matching.md](../plans/bank-matching.md); decisions M1–M10
- Extends: [ADR 54](0054-credit-notes-and-payments.md)
- Amended by: [ADR 98](0098-outgoing-payments-find-their-receipts.md) (outgoing transactions are passed on to tiny-books)

## Context

Payments were typed in by hand, one invoice at a time (ADR 54). That
takes time every week, and a payment nobody typed in leads to a reminder
for a paid invoice (ADR 57). A bank statement has what is needed, and
also salaries, rent and private spending, which tiny-orders has no
use for.

## Decision

- **A person uploads a statement file and confirms the matches.** No
  live bank connection, and nothing is booked at import. Sure matches
  are ticked and confirmed together, the others one by one.
- **Sure** means the text names the invoices and the amount is exactly
  what is open on them. Amount and payer alone are only a suggestion.
- **Only incoming payments and refunds that are owed are stored.** Other
  outgoing ones are counted and dropped, and the file isn't kept.
- **Confirming records a normal payment** through the same code as by
  hand, with a row in `bank_matches` that links it to its transaction.
  Everything is checked again in the transaction that writes. Deleting
  the payment removes the link and frees the bank transaction.
- **A payment entered by hand is linked** instead of recorded again.
- **Importing twice adds nothing.** Each transaction has a fingerprint
  over account, date, amount, currency, payer, text and bank reference,
  and a number among equal ones, so two real payments that look the
  same stay two.
- **"Not an invoice"** clears payer and text and keeps the fingerprint.
  It can be taken back; the next import of that statement restores the
  text.
- **All of it needs `orders.payments.record`**, reading included. Names
  and texts go into no log and no payment note, since every member can
  read the notes. The date the bank data reaches is shown to everyone
  on the reminders page.
- CAMT files are read with `roxmltree`, by element name whatever the
  version, with DTDs refused and limits on size, nodes and entries.
- **CSV has no templates per bank.** Columns are guessed from their names
  and values, a person sees the result before anything is stored, and
  the choice is remembered for the same header. Date orders that can be
  read two ways are asked for. The text travels in the form between the
  pages, as in the contact import, so the server keeps nothing. Both
  imports read CSV with `tiny_core::csv`.
- **The same transaction from another format** has another fingerprint.
  A new one with the account, day and amount of a stored one that the
  file doesn't have is left out unless a person ticks it.
- **Refunds use the same rules with the signs turned.** An outgoing
  transaction is kept only if it fits money owed back and isn't more.
- **Undo knows what it did.** A match remembers whether it recorded the
  payment or linked one entered by hand; only the former is deleted.

## Consequences

- Whether two formats mean the same transaction is a guess from
  account, day, amount and payer. It errs towards leaving out, and says
  so, because a payment recorded twice is worse than one to add.
- Returned direct debits are still entered by hand.
- What banks really write is tested only with files made up from the
  documentation until real ones are available.
