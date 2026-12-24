---
title: tiny-time — time tracking, employee pay models, hours for customer billing
status: done
created: 2026-12-19
started: 2026-12-20
done: 2026-12-20
adrs: [38]
notes: all five steps shipped (ADR 38); the service-type picker followed on 2026-12-21 (ADR 55)
---

# Plan: tiny-time

## Goal

Every employee records their hours, whether they are paid by the hour
or a fixed salary. Those hours feed two separate things:

- **Employees' pay:**
  - what an hourly employee has earned in a month;
  - a salaried employee's hours against their contracted hours
    (overtime balance).

  This lives in tiny-time.
- **Customer billing:** billable hours become invoice lines at the
  **customer's** price. This lives in another place, next to the
  invoices (see "Customer billing"). tiny-time only supplies the hours.

These are two different rates, kept apart on purpose:

| | **Pay rate** | **Bill rate** |
|---|---|---|
| Says | what we pay the employee | what the customer pays |
| Lives in | tiny-time | customer billing (tiny-orders) |
| Depends on | the employee | customer, project or service |
| Visible to | admins, and the employee their own | admins |

## Where we are

- tiny-projects has projects and tasks, linked to CRM contacts and
  deals by loose ids (ADR 5).
- tiny-auth knows the users and their roles (`admin`, `member`,
  ADR 24).
- tiny-orders creates invoices only **for an order and with a single
  amount**: no line items, and no invoice without an order.

## The app

| | |
|---|---|
| Crates | `tiny-time`, `tiny-time-api`, `tiny-time-client` (ADR 1) |
| Port / icon | 3004, Feather `clock` |
| Database | `time.db` |

### Time entries

- **Time entry:**
  - user: a tiny-auth user id;
  - date, minutes, and optionally a start and end time;
  - description;
  - links: a project and a task (tiny-projects) and a company or
    contact (tiny-crm), all loose ids;
  - `billable` (yes/no);
  - optional `service`: a service type kept in tiny-orders (e.g.
    "Consulting"), which picks the customer's price
    ([customer billing](customer-billing.md), B8);
  - status: `open → submitted → approved`, plus `billed` once customer
    billing has used the entry. Approved and billed entries are locked.
    Deleting a draft invoice gives its entries back (`unbill`).
- **Running timer:** at most one per user. Stopping it creates an
  entry, rounded to the configured step (default 1 minute).
- **Budget** per project, in hours, with a warning at 80 % and 100 %.

### Pay models (decided 2026-12-19)

Each employee has a **pay model** with a "valid from" date, so a change
doesn't alter months already closed. There are two kinds:

- **Hourly:**
  - an hourly rate (amount and currency);
  - the month's pay is the approved hours × the rate valid on each day.
- **Fixed:**
  - a monthly salary;
  - **contracted hours** per week, e.g. 40, or 20 for part-time;
  - the month shows target hours (contracted hours on working days,
    minus holidays and absences) against the hours worked, and the
    difference goes into a running **overtime balance**.

In both cases all hours are tracked. The pay model only changes what
the month-end statement shows.

**Month close:** an admin closes an employee's month. That locks the
month's entries and saves a **monthly statement**: hours by project,
then the amount due (hourly) or target, actual and balance (fixed).
The statement can be exported as CSV or PDF for the payroll
accountant. tiny-time doesn't run payroll itself; no tax and no social
insurance.

**Cost per hour** (for later margin reports):
- for hourly employees, their rate;
- for fixed salaries, the salary ÷ the month's target hours.

Only admins see it.

**Absences** (vacation, sick days, public holidays) are needed for the
target hours of fixed-salary employees. In the first version they are
simple day entries in tiny-time. A leave-request workflow isn't
planned.

### Working time (German law)

Employers in Germany must record the **working time** of their
employees: start, end and length (BAG, 13 Sep 2022). The ArbZG sets the
limits: at most 10 h a day, and breaks of 30 or 45 minutes. The records
must be kept for two years.

Fixed-salary employees with an overtime balance make this more
pressing, so:
- entries can carry a start and end time;
- a daily view shows working time, breaks and the ArbZG checks as
  warnings, not blocks;
- a monthly working-time sheet comes from the same entries.

Non-project time (internal work, admin) is booked as entries without a
project, so the working time is complete.

### Screens

- **My week:** a grid of days by project or task. Type durations
  (`1:30`, `1,5`, `90m`), copy last week, and use the timer. It shows
  the week's target and balance for fixed-salary employees, and must
  work on a phone.
- **Entries:** a filterable list (employee, project, customer, period,
  status) with totals. Admins approve or send back.
- **Team (admin):** pay models, absences, month close, monthly
  statements.
- **Reports:** hours per employee, project or customer; billable share;
  budget used; overtime balances. Export as CSV.

### Interfaces

- **REST:**
  - entries, timer, absences, pay models, month close, statements,
    reports;
  - `GET /api/v1/billable?customer=…&project=…&until=…` for customer
    billing;
  - `POST /api/v1/entries/mark-billed` and `unbill`.
- **MCP:**
  - `log_time` ("book 2 h on project X for the review");
  - `list_time`;
  - `time_report`;
  - pay data isn't available over MCP.
- **Interop:**
  - tiny-projects shows the hours booked on a project or task;
  - tiny-crm shows the hours per customer (ADR 6);
  - entries resolve names at read time (ADR 5, 16).

### Permissions

- **Members:**
  - see and edit their own entries while they are `open` or sent back;
  - see their own pay model, statements and overtime balance.
- **Admins:** see everything, approve, maintain pay models and
  absences, and close months.
- **Pay data is the most sensitive data in the suite:**
  - it is kept out of the REST lists for non-admins and out of MCP;
  - every read of another person's pay data is an audit event
    (`pay.viewed`).
- A separate "payroll" permission, so that not every admin sees
  salaries, needs ADR 24 extended. See the open questions.

## Customer billing

This is important, but it doesn't belong in tiny-time. A customer's
price and the invoice are customer and accounting matters, and
tiny-orders already owns invoices, numbering and GoBD rules (ADR 15,
26).

**Decided (2026-12-19): customer billing goes into tiny-orders**, which
becomes "orders and invoicing":

- **Invoices with line items and without an order:**
  - each line has a quantity, unit, unit price and text;
  - an invoice can be for a CRM company or contact;
  - ADR 26's numbering, one-way status and business calendar stay;
  - credit notes (already in the backlog) come with this.
- **Bill rates:**
  - a default rate;
  - per customer;
  - per customer and project;
  - optionally per service type (e.g. "consulting", "development").

  Each has a "valid from" date. Rates per employee are possible as one
  more level, if some customers pay by person.
- **Billing run:**
  1. pick a customer or project and a period;
  2. tiny-orders fetches the approved billable hours from tiny-time;
  3. it prices them at the bill rate and shows a preview grouped by
     task, employee or service;
  4. it creates a draft invoice;
  5. tiny-time marks those entries `billed`.
- **Not only hours:** fixed-price items and expenses can go on the
  same invoices later.

Not chosen: a separate `tiny-billing` app. It would have had to share
invoice numbering and the GoBD rules with tiny-orders, or take
invoicing over completely. If invoicing grows a lot later (dunning,
recurring invoices, DATEV export), splitting it out can be revisited.

## Changes in other apps

- tiny-orders: invoices with line items, bill rates, billing run (see
  above; its own plan, amending ADRs 15 and 26).
- tiny-core: add `clock` to the icon sprite and `time` to `SUITE_APPS`.

## Steps

1. ~~Crates, migrations, entries and timer, "My week", approval, i18n
   (ADR 30) with its guards, and the MCP tools.~~ Done 2026-12-20
   (ADR 38).
2. ~~Pay models, absences, month close and monthly statements (CSV and
   PDF), with the pay-data audit.~~ Done 2026-12-20 (ADR 38 amendment;
   PDF through the browser's print view).
3. ~~Working-time view and ArbZG warnings.~~ Done 2026-12-20 (ADR 38
   amendment).
4. ~~Reports and the CSV export; hours shown in tiny-projects and
   tiny-crm.~~ Done 2026-12-20 (ADR 38 amendment): customers and
   budgets live on tiny-projects' projects.
5. ~~The billing API (`billable`, `mark-billed`), ready for the customer
   billing plan.~~ Done 2026-12-20 (ADR 38 amendment): plus `unbill`,
   and `service_id` and `invoice_id` on entries.

Customer billing follows in its own plan:
[customer-billing.md](customer-billing.md).

## Open questions

1. ~~Pay model~~: decided (2026-12-19). Employees are paid hourly or a
   fixed salary, and hours are tracked in both cases.
2. ~~Where does customer billing go?~~ — decided (2026-12-19): into
   tiny-orders.
3. ~~Who may see pay data?~~ — settled by ADR 37 (2026-12-20): a
   capability, `time.pay.read`, granted to groups; admins have it.
4. ~~Approval~~ — decided (2026-12-20): a setting, off by default.
   Off: an entry counts once its week is submitted. On: someone with
   `time.entries.approve` approves the week first.
5. ~~Overtime~~ — decided (2026-12-20): all three. The balance is taken
   as time off ("overtime off" absences), can be paid out (a booking
   such as "paid out 10 h", shown on the monthly statement), and can be
   capped per employee (hours above the monthly cap don't count).
6. ~~Public holidays~~ — decided (2026-12-20): a German state per
   employee; their target hours follow that state's holidays.
