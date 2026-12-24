# 56. Billing runs: hours from tiny-time become a draft invoice

- Status: accepted
- Date: 2026-12-21
- Plan: [customer-billing.md](../plans/customer-billing.md), step 6; decisions B9, B26–B29
- Extends: [ADR 39](0039-invoices-with-lines-and-tax.md)
- Uses: [ADR 38](0038-tiny-time.md), [ADR 55](0055-service-types-rates-rounding.md)
- Note: Numbered 54 on its branch, renumbered at the merge.

## Context

tiny-time records hours; since ADR 38 it lists approved, billable,
unbilled hours (`GET /api/v1/billable`) and marks them billed on an
invoice or gives them back (`mark-billed`, `unbill`). ADR 55 added
service types, rates and rounding to tiny-orders. What was missing is
the step that puts them together: turning a customer's hours into an
invoice, without billing an hour twice or losing one.

The plan settled the details on 2026-12-21:

- B26: lines per service type by default, switchable;
- B27: removing a line gives its hours back;
- B28: hours without a rate block the run and are listed;
- B29: one run is one invoice for one customer, all its projects.

## Decision

### A run

A run is a CRM company, optionally one of its projects, a period
(inclusive), a grouping and a currency (the org's default unless
picked). It needs `orders.invoices.issue`. tiny-orders calls tiny-time
with the stack secret (ADR 17) and checks the caller's capability
itself.

1. **Fetch** the company's approved, billable, unbilled entries in the
   period from tiny-time (it decides the customer: the project's, else
   the entry's company).
2. **Price** each entry by B7, on the entry's own day: company, the
   entry's project and service type, the run's currency. An entry no
   rate applies to is *unpriced*.
3. **Group** priced entries into lines (B26): per service type
   (default), task, employee, project, or one per entry. Entries at
   different rates never share a line, so a price change in the
   middle of a period gives two lines. When the run's entries span more
   than one project, lines are kept apart per project and name it
   (B29); this is decided over all entries, priced or not, so the texts
   don't change once a missing rate is added.
4. **Round** each line by the company's rounding (B10, B25): per entry
   or per line after summing, always up to the step. The quantity is
   hours in thousandths (unit `h`), the price the rate's.
5. **Preview** shows the lines, recorded and billed hours, net, and the
   unpriced entries with a link to the rates.
6. **Create** refuses while entries are unpriced (B28) or nothing is
   left (`billing-unpriced`, `billing-nothing`). Otherwise it creates
   one draft for the company (due date by its payment terms, ADR 40),
   with the period as service period and the lines with
   `source_kind = time_entries`, the entry ids, the service type and
   the rate. Then tiny-time marks the entries billed on the draft. If
   it refuses (another run was quicker, 409) or can't be reached, the
   draft is deleted again: a run is all or nothing. Audit event
   `invoice.billing_run`.

Line texts are German, like the invoice documents (ADR 41), whichever
interface starts the run.

### Keeping the two apps in step

- **Saving a draft** whose lines dropped time entries gives those back
  (`unbill` with their ids) before the save (B27). Lines can't take
  entries they didn't have (`billing-entries-fixed`): only a run marks
  hours.
- **Deleting a draft** gives all its hours back first. If tiny-time
  can't be reached, the draft stays (`billing-time-down`), so no hour
  is lost; deleting works again once it answers.
- **Issued invoices** keep their hours billed for good (B9). Credit
  notes copy the lines but never bill or give back hours themselves.

### Interfaces

- REST: `GET /api/v1/billing/preview` and `POST /api/v1/billing/runs`
  (answers the new draft).
- MCP: `billing_preview`, read only. Creating the draft stays with a
  person, like issuing.
- Web: `/billing` ("Stunden abrechnen"), from the invoices list. The
  form defaults to last month; the preview comes with the form, and
  "create draft" leads to the draft's page.

## Consequences

- No hour is billed twice: tiny-time marks entries all or nothing, and
  a run that loses that race leaves no draft.
- No hour is lost: removed lines and deleted drafts give hours back,
  and a delete waits for tiny-time rather than dropping them.
- A rate change takes effect per entry day, so a period across the
  change bills both prices on separate lines.
- If tiny-time can't be reached, runs and deleting run drafts wait.
  Other invoices are not affected.
- Saving a draft with removed run lines needs tiny-time too. If it is
  down, the save is refused with the reason.
