# 43. Invoices by email, through a tiny-crm mailbox

- Status: accepted
- Date: 2026-12-20
- Plan: [customer-billing.md](../plans/customer-billing.md), step 3, last part; decision B16, which it changes
- Extends: [ADR 32](0032-email-tickets.md), [ADR 42](0042-invoice-pdf-zugferd.md)

## Context

B16 asks for "Issue and send": the ZUGFeRD PDF (and, for buyers who
want it, the XRechnung XML) by email to the buyer's invoice email, from
a sending mailbox, with a log per invoice. The plan imagined the
mailbox's SMTP login in the seller settings. tiny-crm already has
mailboxes (ADR 32): SMTP and IMAP with password or OAuth (Google,
Microsoft), secrets sealed with `TINY_CRM_SECRET_KEY`, a paused state
when a login is refused, and a copy in the Sent folder. Decided
2026-12-20: invoices are sent through the CRM.

## Decision

- **tiny-mail** learns attachments: `OutgoingMail.attachments`; with any,
  the mail is `multipart/mixed` (text, then the files).
- **tiny-crm sends for other apps**:
  - `GET /api/v1/mailboxes/senders` lists the mailboxes (id, name,
    address, `ready` = enabled, with SMTP, login not refused).
  - `POST /api/v1/mailboxes/{id}/send` sends one mail **now**: to, cc,
    subject, text, attachments (base64; at most 5, about 7.5 MB in all).
    From the mailbox's address and login, with a copy in its Sent folder
    when it keeps one, through the same `send_from` the ticket outbox
    uses. A refused login pauses the mailbox, as for tickets. Answers
    the message id, or 409 with the reason.
  - Allowed for the stack's apps (stack secret) and for users with
    `crm.mailboxes.manage`. Audit event `mailbox.mail_sent`.
- **tiny-orders**:
  - The seller settings pick the sending mailbox from that list
    (`send_mailbox_id`, a loose id); "none" means download and send by
    hand.
  - `POST /api/v1/invoices/{id}/send` (and "Send by email" on the page,
    capability `orders.invoices.issue`) for issued or paid invoices:
    to the buyer's invoice email from the snapshot unless another
    address is given; the PDF always, the XML too when asked, by
    default when the buyer has a buyer reference (Leitweg-ID). Subject
    and text are German, from the locale file.
  - Every attempt goes into `invoice_sends` (when, to, PDF or PDF+XML,
    message id or the error, by whom), shown on the invoice page, and
    as audit `invoice.sent` or `invoice.send_failed`. A failed send
    leaves the invoice as it was and says why; "Send again" is the same
    button.
  - Sending is synchronous: the user sees the result at once. The CRM
    call has a 90 s timeout instead of the 2 s for reads.

## Considered

- **A sending mailbox of tiny-orders' own** (the plan's B16: an SMTP
  login in the seller settings): building it again in tiny-orders would
  mean a second secret key, a second OAuth flow and a second place for
  admins to keep logins.
- **A retry queue like the ticket outbox**: sending is synchronous so
  the user sees the result at once; a failed send is retried by hand.

## Consequences

- One place for mail logins (tiny-crm), and OAuth mailboxes work for
  invoices with no extra setup.
- Sending invoices needs tiny-crm up, which issuing already needs.
- No retry queue: a failed send is retried by hand. The ticket outbox
  keeps its own queue.
- "Issue and send" in one click is not there; issuing and sending are
  two buttons on the same page.
- The sent PDF is made again on each send (ADR 42 makes it the same
  every time); storing it with the send is for tiny-files.
