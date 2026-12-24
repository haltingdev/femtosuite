---
title: Triage inbox for shared mailboxes (ticket or not, contact or not)
status: done
created: 2026-12-21
started: 2026-12-21
done: 2026-12-21
adrs: [50]
notes: >-
  Optional per mailbox. The decisions people make here are labelled
  data for decision-models.md.
---

# Plan: triage inbox for shared mailboxes

A shared address such as `info@` receives much more than support
requests: newsletters, marketing, invoices from suppliers, cold
outreach, notices. Today every mail that is not technical noise opens a
ticket, and every unknown sender becomes a contact (when the mailbox has
`auto_create_contacts` on). On a busy shared mailbox that fills the
ticket list and the contacts with things nobody wants there.

The triage inbox puts a person in between. A new mail waits until
someone decides whether it **is a ticket**, and whether its sender
**becomes a contact**. Each of those decisions is a labelled example of
the two questions the decision-model plan
([decision-models.md](decision-models.md)) wants a model to answer
later (`noise`, and "create a contact?").

## Where we are

- Ingest (`crates/tiny-crm/src/mail/ingest.rs`) works in this order:
  1. parse the mail;
  2. drop technical noise (`tiny_mail::classify`: auto-replies,
     bounces, loops, our own addresses);
  3. skip duplicates (Message-ID per mailbox);
  4. find the thread (headers, `[#id]` subject tag);
  5. match the requester to a contact, or create one
     (`auto_create_contacts`);
  6. store the message and the raw `.eml`.
- Marketing mail passes step 2 on purpose: `classify` only drops what
  is certainly not written by a person.
- Mailboxes have a visibility (everyone, or members of some groups;
  ADR 32, 37). Tickets from a mailbox inherit it.
- Tickets now have a history (ADR 49). Its `source` column can record
  where a ticket came from.

## What changes

A mailbox gets a **triage** setting (default off, so nothing changes
for existing mailboxes).

| Mail | Triage off (today) | Triage on |
|---|---|---|
| Technical noise | dropped | dropped (unchanged) |
| Reply to an existing ticket (threaded) | appended to the ticket | appended to the ticket (no triage) |
| New mail | new ticket, maybe new contact | waits in the mailbox's **inbox** |

In the inbox someone opens a mail and decides:

- **Ticket**: the mail becomes a new ticket, or is added to an
  existing ticket (the sender wrote a second time without replying).
  Category and priority can be set at the same time.
- **Not a ticket**: the mail is dismissed, with an optional reason
  (`marketing`, `newsletter`, `spam`, `other`).
- In both cases: **create a contact** for an unknown sender, link the
  mail to an existing contact, or do neither. The box starts out as
  the mailbox's `auto_create_contacts` setting suggests.

A second mail from the same sender, or a reply in the same thread,
while the first still waits, joins the waiting item instead of making a
new one.

## Options

### Where waiting mail lives

| Option | How | For | Against |
|---|---|---|---|
| **A. Own table `inbox_mails`** with the parsed message and the raw `.eml` path. Accepting it creates the ticket and moves the message over. | Tickets stay tickets: counts, lists, search and visibility are not touched. Dismissed mail never shows up as a ticket. The decision is one row with clear columns, which makes good training data. | A second place for messages, with its own list and detail page. Threading has to look at both tables. |
| B. A ticket status `triage` | Reuses messages, threading and the ticket page | Every ticket query must leave out triage tickets. Dismissed mail would be deleted tickets, or a status nobody should see. The training labels end up mixed into the ticket history. |

Recommendation: **A**.

### What to keep after "not a ticket"

| Option | For | Against |
|---|---|---|
| **Keep the dismissed item** (sender, subject, cleaned text, decision, who, when). Delete the raw `.eml` and the body after a retention period (e.g. 90 days), and keep the decision row. | Undo for a while; the decisions remain training data. | Stores marketing text for that period. |
| Delete at once, keep only the decision | Least data | No undo; a model can't learn from a decision without the text. |

Recommendation: keep for a retention period, then strip to the
decision plus subject and sender domain.

### Which new mail goes to the inbox

| Option | For | Against |
|---|---|---|
| **All new mail** when triage is on | Simple, predictable | Known customers wait too |
| Only mail from **unknown senders**; known contacts open tickets directly | Customers are never held up | Marketing from a sender who is already a contact (a supplier) still opens tickets |

Recommendation: a mailbox setting with three values: `off` (today),
`unknown_senders`, `all`.

## Who may triage

Whoever can see the mailbox (ADR 32, 37). No new capability. The inbox
link shows its count only to people who can see mailboxes with triage
on.

## Training data

Each decision is stored with the mail. It records:
- `is_ticket` (yes/no) and the dismiss reason;
- `contact_action` (`created`, `linked`, `none`);
- the category and priority if they were set when the mail was
  accepted;
- who decided and when.

A ticket made from the inbox records `source = 'triage'` in its first
history entry. `export.py` in `scripts/decision-spike/` gains an export
of these decisions next to the ticket fields, so the spike can be
re-run on real data once there is enough (decision-models.md suggests
about 300).

Later, a model can pre-fill the decision ("looks like marketing, 92 %").
The person still confirms. Whether the suggestion was accepted goes
into the same row, which is what the history's `suggestion` source
was reserved for.

## Steps

1. Migration:
   - `mailboxes.triage` (`off` / `unknown_senders` / `all`);
   - `inbox_mails`, holding the message columns plus `status`
     (`waiting`, `accepted`, `dismissed`), `dismiss_reason`,
     `contact_action`, `ticket_id`, `decided_by_*` and `decided_at`;
   - allow `triage` as a ticket event source.
2. Ingest:
   - after threading, a new mail in a mailbox with triage on goes to
     `inbox_mails`;
   - threading and deduplication also look at waiting items;
   - no contact is created at ingest.
3. Decisions in `db.rs`:
   - accept (new ticket, or add to an existing one), with or without a
     contact;
   - dismiss with a reason;
   - undo within the retention period.
4. Web:
   - an inbox page per mailbox, or one page with mailbox tabs like the
     tickets list;
   - a detail page with the mail and the decision form, working
     without JS;
   - "Dismiss" right from the list as a row action;
   - a count in the nav;
   - the triage setting in the mailbox form.
5. REST and MCP: list waiting mail, accept, dismiss (so an agent can
   triage, or suggest).
6. Retention job: strip dismissed items after the period.
7. Strings (de, en), tests (ingest with triage on, accept and dismiss
   paths, visibility, threading into a waiting item), ADR, decision
   export in the spike.

Out of scope: rules ("always dismiss mail from this sender"), bulk
decisions, automatic suggestions.

## Decisions (2026-12-21)

- Waiting mail lives in its **own table** (`inbox_mails`, option A).
  Accepting it creates the ticket.
- Each mailbox has a **triage setting**: `off` (the default),
  `unknown_senders` or `all`. Replies to existing tickets never wait.
- **Dismissed mail is kept 90 days**, then stripped to the decision,
  the subject and the sender's domain.
- The inbox is **its own nav entry with a count**, shown only to people
  who can see a mailbox with triage on.

## Outcome (2026-12-21)

Built as planned; the details are in
[ADR 50](../adr/0050-triage-inbox-for-shared-mailboxes.md).

- Migration `0011_mail_triage.sql` adds `mailboxes.triage` and
  `inbox_mails`, and rebuilds `ticket_events` so that `triage` is a
  valid source.
- The decisions live in `crates/tiny-crm/src/inbox.rs`, shared by the
  web pages, REST and MCP.
- Beyond the steps above:
  - a follow-up from the same sender joins the waiting mail, not only
    a reply by headers;
  - a sender who already is a contact is linked, never doubled;
  - a mail fetched again after stripping is still recognised as a
    duplicate, because the Message-ID stays.
- `scripts/decision-spike/export.py --inbox` exports the decisions as
  labelled records.
- Tests: `crates/tiny-crm/tests/mail_triage.rs` (9 tests).

## Open questions

- Should "not a ticket" also offer **block sender**, which dismisses
  that sender's future mail automatically? That is a rule, so it is
  out of scope above, but it is the obvious next wish.
