# 50. Triage inbox for shared mailboxes

- Status: accepted
- Date: 2026-12-21
- Plan: [mail-triage.md](../plans/mail-triage.md)
- Extends: [ADR 32](0032-email-tickets.md), [ADR 37](0037-groups-capabilities-guests.md), [ADR 49](0049-crm-tags-ticket-category-priority-history.md)
- Amended by: [ADR 65](0065-raw-mail-in-the-database.md) (the raw mail is in the database),
  [ADR 66](0066-blocked-senders-bulk-triage-inbox-search.md) (blocked senders, bulk decisions, search)

## Context

A shared address such as `info@` receives newsletters, marketing,
supplier notices and cold outreach as well as support requests. Until
now every new mail that the noise filter let through opened a ticket.
Every unknown sender also became a contact when the mailbox had
`auto_create_contacts` on. The decision-model plan
([decision-models.md](../plans/decision-models.md)) also needs labelled
examples of two questions: "is this a ticket?" and "should the sender
become a contact?". Settled on 2026-12-21:
- waiting mail lives in its own table;
- each mailbox has its own triage setting;
- dismissed mail is kept for 90 days;
- the inbox has its own nav entry with a count.

## Decision

- **Each mailbox has a triage setting** (`mailboxes.triage`):
  - `off`, the default, works as before;
  - `unknown_senders`: mail from a sender who is not yet a contact
    waits;
  - `all`: every new mail waits.

  The setting sits in the mailbox form, in REST and in MCP. Replies to
  a ticket never wait, whether they thread by headers or by the
  subject tag.
- **Waiting mail lives in `inbox_mails`, not in `tickets`.**
  - Ingest runs as before up to the threading step. A new conversation
    in a triage mailbox is then stored in `inbox_mails`. Its raw mail
    is stored as `<mailbox>/<year>/inbox-<id>.eml`.
  - No contact is created at this point.
  - Deduplication also checks `inbox_mails`.
  - A reply to a waiting mail joins it as a follow-up (`parent_id`).
    So does further mail from the same sender while the first one
    waits.
  - Follow-ups are decided together with the first mail.
- **Accepting** opens a new ticket, with an optional category and
  priority. It can instead add the mail to an existing ticket the
  person can see; a closed ticket is reopened.
  - Every mail of the conversation moves into `messages`. Each keeps
    its received time, Message-ID and raw file, so later replies
    thread to the ticket.
  - The sender can become a new contact, be linked to an existing one,
    or have no contact.
    - A sender who already is a contact is linked, never doubled.
    - Without an explicit choice, the mailbox's `auto_create_contacts`
      decides.
  - The ticket history records the opening, the priority and the
    category with source `triage` (a new value in `ticket_events`,
    ADR 49). The ticket page shows such entries as "from the inbox".
- **Dismissing** needs a reason: `marketing`, `newsletter`, `spam` or
  `other`. It can still keep the sender as a contact.
  - A dismissal can be undone for 90 days.
  - After 90 days the poller strips the item, at most once an hour.
    The text, the raw `.eml`, the recipients and the sender's name and
    local part are removed.
  - What stays: the decision, the subject, the sender's domain and the
    Message-ID, so a mail fetched again is still a duplicate.
- **Who may triage:** anyone who can see the mailbox (ADR 32, 37).
  There is no new capability. A mailbox that is hidden from someone
  hides its inbox too; its mail answers 404.
- **Every decision stays on the row** as training data:
  - `status`, `dismiss_reason` and `contact_action`
    (`created`/`linked`/`none`);
  - `ticket_id` and `joined_existing`;
  - `category_id` and `priority`;
  - who decided, and when.

  `scripts/decision-spike/export.py --inbox` exports these decisions as
  labelled, anonymised records.
- **Interfaces:**
  - Web:
    - `/inbox`, with Waiting and Decided views and mailbox tabs;
    - "Not a ticket" with a reason as a row action;
    - `/inbox/{id}`, with an accept form and a dismiss form that work
      without JS;
    - a nav entry loaded by HTMX (`/web/inbox/nav-item`), shown only
      to people who see a triage mailbox, with the waiting count.
  - REST: `GET /inbox`, `GET /inbox/{id}`, and
    `POST /inbox/{id}/accept|dismiss|undo`. A mail that is already
    decided answers 409.
  - MCP: `list_inbox`, `read_inbox_mail`, `accept_inbox_mail` and
    `dismiss_inbox_mail`.

## Considered

- **A ticket status `triage`** instead of a table of its own: every
  ticket query would have to leave such tickets out. Dismissed mail
  would be deleted tickets, or a status nobody should see. The training
  labels would be mixed into the ticket history.
- **Deleting dismissed mail at once**, keeping only the decision: no
  undo, and a model can't learn from a decision without the text.

## Consequences

- A busy shared mailbox no longer fills the ticket list and the
  contacts. The cost is a person deciding each new conversation.
  `unknown_senders` keeps that cost low for known customers.
- Two people deciding the same mail at once: the second gets "already
  decided", checked inside the transaction.
- A waiting mail is not a ticket. It is not found by the suite search
  and has no SLA; until someone decides, only the inbox count shows it.
- Turning triage off keeps the waiting mail in the inbox; it still has
  to be decided. New mail opens tickets again.
- Rules ("always dismiss this sender"), bulk decisions and model
  suggestions are not part of this. The decisions collected here are
  what such suggestions would be trained and measured on.
