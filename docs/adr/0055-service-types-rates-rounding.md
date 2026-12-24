# 55. Service types, bill rates and rounding in tiny-orders

- Status: accepted
- Date: 2026-12-21
- Plan: [customer-billing.md](../plans/customer-billing.md), step 5; decisions B7, B8, B10, B22–B25
- Extends: [ADR 37](0037-groups-capabilities-guests.md), [ADR 39](0039-invoices-with-lines-and-tax.md)
- Note: Numbered 53 on its branch, renumbered at the merge; the comment in the migration `0004_timer_service.sql` still says ADR 53, as sqlx checks the checksums of applied migrations.

## Context

Billing runs (step 6) turn approved hours from tiny-time into invoice
lines. To do that, tiny-orders needs to know three things it doesn't
know yet:

- the **kind of work** an hour was. tiny-time entries already carry a
  `service_id` (ADR 38), but nothing defines the services;
- the **price** of an hour, which differs by customer, project and kind
  of work, and changes over time;
- how hours are **rounded** before they are billed.

The plan settled the details on 2026-12-21:

- B22: a capability of their own for changing them; prices are only
  shown to whoever changes them or writes invoices;
- B23: customer rates are per CRM company;
- B24: the invoice editor can price a line from its service type;
- B25: rounding has an org default and per-company overrides.

## Decision

### Service types (B8)

`service_types(id, name, unit, archived)` holds the kinds of work, with
a unit (`h`, `pcs`, `day` or `flat`) for lines that use them. Names are
unique, ignoring case. tiny-time refers to them by id without a foreign
key (ADR 5), so a service type is never deleted, only archived: it is
then no longer offered, but stays on whatever used it.

`GET /api/v1/service-types` is open to every member, so tiny-time can
show a picker. Changes (`POST`, `PUT /{id}`) need `orders.rates.manage`.

tiny-time's entry form and timer offer the active types from that list,
and an entry keeps an archived type it already has. The week grid has
no picker: it keeps the type of the entries it changes, and hours typed
into a new cell have none, so they get the customer's or the general
rate.

### Bill rates (B7, B23)

`bill_rates` has an optional company, project and service type, a
currency, an amount in cents and a `valid_from` date. The most specific
rate wins, by B7's six levels:

1. company + project + service type;
2. company + project;
3. company + service type;
4. company;
5. service type;
6. the default (none of them).

Within a level, the rate with the latest `valid_from` on or before the
day wins. Rates are per currency: an invoice only uses rates in its own
currency, and there is no conversion. A project rate always names its
company (B23): projects belong to a customer, and the check keeps the
levels apart. Only one rate may exist per key and start date.

A rate that an invoice line used is kept as it was. It can't be changed
or deleted (`rate-in-use`); a new price is a new rate from a later
date. Invoices keep showing the price they were written with, and the
history of prices stays readable.

`GET /api/v1/rates` and `GET /api/v1/rates/resolve` need
`orders.rates.manage`, `orders.invoices.issue` or
`orders.quotes.manage` (B22, ADR 64): other members
don't see prices. `resolve` takes the company, project, service type,
currency and day, and answers the rate or 404.

### Invoice lines (B24)

Invoice lines gain `service_type_id` and `rate_id`. In the editor, a
line can pick a service type. When its price is left empty, the price
comes from the rate for the invoice's company and currency on the end
of its service period (else today); the unit comes from the service
type, and so does the text when it is empty. When no rate applies, the
editor says so and saves nothing.

On every save, a line with a service type keeps the rate whose amount
equals its price. A typed, different price wins, and the line then
keeps no rate. The same rule applies to drafts changed over the API.
Credit notes copy both fields with the lines.

### Rounding (B10, B25)

`billing_rounding` holds the org default (company 0, preset to "per line
after summing, 15 minutes") and per-company overrides. The mode is
`entry` or `line`, the step 1, 6, 15 or 30 minutes, and minutes are
always rounded **up** to the step. This step only stores the setting;
billing runs apply it (`Rounding::apply` in tiny-orders-api).

`GET /api/v1/rounding` follows the read rule for rates, `PUT` and
`DELETE /{company_id}` need `orders.rates.manage`.

### Permissions and the page

The capability `orders.rates.manage` joins the catalogue (ADR 37).
`/settings/rates` shows service types, rates and rounding. It is linked
from the settings page for whoever can read rates. Without
`orders.rates.manage` it is read-only. Project names come from
tiny-projects with the stack secret; when it can't be reached, projects
can't be picked, and existing project rates show their id.

Changes are audit events: `service_type.created`,
`service_type.changed`, `rate.created`, `rate.changed`, `rate.deleted`
and `rounding.changed`.

## Considered

- **Rates per employee or per task**: B7 leaves them out on purpose.
  Employees choose the kind of work, not the price.

## Consequences

- Billing runs (step 6) have what they need to price hours: the
  service type from the entry, the company from tiny-time's
  `customer_id`, the project, and the rounding for the company.
- A changed price never alters an invoice that is already written.
- Contacts without a company only get the service-type or default
  rates. If per-person prices are ever needed, the rate key gains a
  contact; nothing else changes.

## History

- 2026-12-21: accepted. tiny-time's entry form had no service-type
  picker yet.
- 2026-12-21: the picker came to tiny-time's entry form and timer; the
  week grid still has none.
