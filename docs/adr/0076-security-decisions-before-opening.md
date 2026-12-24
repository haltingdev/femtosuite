# 76. Security review, the decisions: a domain of the suite's own, staff mail confirmed by the server, no internal addresses, tighter defaults

- Status: accepted
- Date: 2026-12-25
- Extends: [ADR 74](0074-security-review-before-opening.md), [ADR 75](0075-security-fixes-second-round.md)
- Amends: [ADR 18](0018-order-sources.md), [ADR 23](0023-sso-across-hostnames.md), [ADR 32](0032-email-tickets.md), [ADR 36](0036-tiny-files.md), [ADR 38](0038-tiny-time.md), [ADR 74](0074-security-review-before-opening.md)

## Context

The review of ADR 74 left six questions that change how the suite
behaves, so they needed a decision and not only a fix. They were
decided on 2026-12-25.

## Decision

### 1. The suite gets a domain of its own

The session cookie is set for `TINY_COOKIE_DOMAIN` (ADR 23), so every
host under that domain receives it, and whoever holds it is signed in.
The cookie stays as it is. `docs/deployment.md` and `deploy/env.example`
now say: `TINY_DOMAIN` is a name used for nothing but the suite
(`suite.example.com`), never a domain that also serves a blog or a
shop.

### 2. Staff rights by mail need the receiving server's word (tiny-crm)

Mail from a team member's address may post into any ticket thread and
forward for a customer (ADR 32, 68). `From` is easy to forge. Such a
mail now gets those rights only if the mailbox's receiving server
confirms the sender: its `Authentication-Results` header says
`dmarc=pass` for the `From` domain. Otherwise the mail is handled like
any outside sender's, and `mail.staff_sender_unverified` is logged.

- **Which header counts:** the topmost `Authentication-Results` header,
  and only if it carries the id of the mailbox's own server
  (`tiny_mail::authres`). A header the sender wrote sits below the
  server's. "Above the first `Received` line" was not used: providers
  differ in where they put the header.
- **Which server is the mailbox's own:** `TINY_MAIL_AUTHSERV_ID`
  (`mx.example.com` for all mailboxes, `support@example.com=mx.example.com`
  for one). A mailbox signed in with Google trusts `mx.google.com`; one
  signed in with Microsoft trusts the topmost header without an id, as
  Microsoft 365 writes it.
- **Without any of these nobody has staff rights by mail.**
- In dev mode the "simulate inbound mail" form writes a header of its
  own, believed in dev mode only.

### 3. Mailboxes and order sources don't use internal addresses

A mailbox's IMAP and SMTP host (tiny-crm) and an order source's URL
(tiny-orders) may no longer be an address inside the server's own
network: loopback, private, link-local, unique-local, carrier NAT and
the forms that wrap them (`tiny_core::net`). `TINY_ALLOW_INTERNAL_HOSTS=1`
allows them; the local compose stack sets it for its mail server and
mock shop, the production overlay sets it to 0.

Checked twice: when the setting is saved, with a message for the
person, and when connecting, on the addresses the name resolves to at
that moment. The connection goes to the checked addresses and the name
isn't resolved again. A name with one internal address among several
is refused.

### 4. tiny-files: a quota, a smaller file limit, no guest uploads

| Setting | Before | Now | Back to before |
|---|---|---|---|
| `TINY_FILES_QUOTA_GB` | none | 50 | `0` |
| `TINY_FILES_MAX_MB` | 5000 | 1000 | `5000` |
| `TINY_FILES_GUEST_UPLOADS` | (guests upload) | off | `1` |

A guest who may not upload doesn't see the upload controls and gets 403
from the routes. A refused upload over the quota names the quota and
the setting, and the app logs a warning at startup when the stored
files already exceed it. A quota that can't be read is 50 GB, not none.

### 5. tiny-time: nobody approves their own week, and booking needs sight

- **Approving or sending back one's own week is refused,** for admins
  too. Someone else with `time.entries.approve`, or an admin, does it.
  The week view and the approvals page say so. Where approval is
  switched off, submitting still closes the week.
- **Booking on a project needs the right to see it:** a new entry, a
  timer, a grid row, or moving an entry to another project. A hidden
  project answers like one that doesn't exist. An entry on a project
  the person can no longer see stays editable in hours, note and date.
  While tiny-projects can't be reached, hours can be booked without a
  project only.

### 6. A refused trash says which subpage is in the way (tiny-wiki)

ADR 74 refuses to trash a page when a subpage's restriction shares no
group with the page's own. The page is now shown again with a notice
that names and links those subpages and says what to do: move them or
change their access. A subpage the person can't see is not named; the
notice says an admin can help.

## What people notice

- **Staff mail:** on a mailbox with a password (IMAP), a colleague's
  forward becomes their own ticket until `TINY_MAIL_AUTHSERV_ID` is
  set. The team's domain needs DMARC with aligned SPF or DKIM.
- **Internal addresses:** a mailbox or source that points at one stops
  at its next fetch, with the reason in its error, until the switch is
  set.
- **Files:** an installation above 50 GB refuses new uploads until the
  quota is raised or set to 0; files above 1 GB are refused; guests
  can't upload. The usage meter is shown everywhere.
- **Time:** in a team with one approver, an admin approves that
  person's weeks. If that person is the only admin too, their weeks
  wait until someone else gets the right or approval is switched off.
  Booking on a project needs tiny-projects to answer.

## Considered

- **A second cookie for tiny-auth's admin actions,** known to the auth
  host only. It protects roles and removals but not the apps' data,
  which the shared cookie still opens. The domain rule covers both.
- **No staff rights by mail at all.** Safe, but forwarding a customer's
  mail into the CRM is how tickets from personal inboxes arrive.
- **Checking DKIM and DMARC in tiny-crm.** The receiving server has
  done it, with the connection's address, which tiny-crm never sees.
- **Internal addresses as a setting per mailbox.** Who may set it is
  the person the rule guards against.
- **Trashing the page anyway and hiding the subpage from all but
  admins.** A page would lose its readers without anyone deciding it.

## Consequences

- The provider defaults for Google and Microsoft are written from their
  documented header forms and were not tried against live mail. If one
  is wrong, staff mail has no staff rights there; it is not a bypass.
  Mail inside one Microsoft tenant may carry no such header.
- The trust in a named server holds only if that server adds its header
  to every mail it delivers.
- Someone with `time.settings.manage` can still switch approval off,
  resubmit and switch it on again. The audit log shows it.
- An entry with a task of a hidden project but no project is not
  checked.
