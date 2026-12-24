# 69. Credit notes add up to the invoice; hours are never guessed onto a customer

- Status: accepted
- Date: 2026-12-24
- Amends: [ADR 38](0038-tiny-time.md), [ADR 39](0039-invoices-with-lines-and-tax.md), [ADR 54](0054-credit-notes-and-payments.md)

## Context

- **A cent off.** Tax is rounded once per document and rate. An invoice
  over 10.50 net has 2.00 tax; three credit notes of 3.50 have 0.67
  each, 2.01 together. The invoice was over-credited by a cent, or, with
  other amounts, never closed. The limit on credits compares net
  amounts and doesn't see it.
- **Guessed customers.** The customer of an hour is its project's, which
  only tiny-projects knows. When it didn't answer, reports by customer
  and the hours panels used the customer noted on the entry, or none,
  and showed the result as if it were complete. Billing already refuses
  in that case (ADR 56).

## Decision

- **A credit note's tax is what is still missing.** Per tax group: the
  tax on everything credited so far including this note, minus the tax
  already credited. The credit notes for a whole group therefore add up
  to exactly the invoice's tax, in whatever parts they were made. A
  single note may be a cent away from its own net times the rate.
- The amounts are fixed when the credit note is issued, in its snapshot;
  page, PDF and XRechnung read them from there. A draft shows what it
  would be now. Issued credit notes don't change.
- **Reports by customer** (grouped or filtered, page, CSV, REST, MCP)
  and **the hours API** answer 503 while tiny-projects doesn't, unless
  no project is involved. The report page says so in words; the panels
  in other apps disappear, as they do without tiny-time.

## Consequences

- An invoice that older credit notes left a cent over or under is not
  corrected. The next credit note on that tax group is computed against
  what was really credited and closes the gap.
- Reports by project, person, task or day don't need tiny-projects and
  work as before.
