# 66. Triage inbox: blocked senders, bulk decisions, search

- Status: accepted
- Date: 2026-12-23
- Amends: [ADR 50](0050-triage-inbox-for-shared-mailboxes.md)
- Extends: [ADR 32](0032-email-tickets.md), [ADR 35](0035-suite-search.md)

## Context

The triage inbox (ADR 50) asked for a decision on every new
conversation, one at a time. The same newsletter had to be dismissed
every week, a Monday morning's mail was decided row by row, and nobody
could search for a mail that was still waiting. A reply to a waiting
mail opened its own ticket when triage had been turned off in the
meantime.

## Decision

- **A reply joins the waiting mail it answers, whatever the triage
  setting.** It is matched by `In-Reply-To` and `References`. The looser
  match, further mail from the same sender, applies only while triage is
  on: with triage off, new mail opens tickets again.
- **"Block sender" is an option of dismissing.** It adds a rule to
  `inbox_blocked_senders`: this address, this mailbox, the reason picked.
  - Mail from that address is then stored as dismissed on arrival, with
    the rule's reason. It is listed under "Decided", can be put back, and
    is stripped after 90 days like any dismissed mail.
  - The rule holds whatever the mailbox's triage setting is. Otherwise
    turning triage off would open tickets for blocked senders.
  - Replies to a ticket still arrive. So does mail that a colleague
    forwards by hand from a blocked sender.
  - Putting a mail back does not lift the rule. The mail's page says
    that the sender is blocked and offers to unblock.
- **A rule belongs to one mailbox.** Whoever sees the mailbox may triage
  it (ADR 50), so they may also block, see the rules and lift them. A
  rule for all mailboxes would act on mailboxes its author can't see.
  The rules are the inbox's third view, "Blocked senders".
- **Mail dismissed by a rule is marked** (`inbox_mails.by_rule`). It is
  not a person's decision, so the training export leaves it out.
- **Bulk decisions decide each mail on its own.** Mail that someone else
  decided meanwhile, or that the caller can't see, is skipped, and the
  answer says which. The two cases are not told apart, so an id reveals
  nothing. At most 500 mails at once, as many as the list shows.
  - Accepting opens one ticket per conversation, and the mailbox's
    `auto_create_contacts` decides about the sender.
  - Dismissing takes one reason, and can block the senders.
- **The suite search finds waiting mail** (kind `inbox`), by subject,
  text and sender, as its conversation. It follows the mailbox's
  visibility like tickets do. Accepted mail is found as its ticket.
  Dismissed mail is not found: newsletters would fill the results.
- **Interfaces:**
  - REST: `block_sender` in `POST /inbox/{id}/dismiss`;
    `POST /inbox/bulk/accept` and `/inbox/bulk/dismiss`;
    `GET /inbox/blocked-senders` and
    `DELETE /inbox/blocked-senders/{id}`.
  - MCP: `block_sender` in `dismiss_inbox_mail`; `accept_inbox_mails`,
    `dismiss_inbox_mails`, `list_blocked_senders`, `unblock_sender`.
  - Audit events: `inbox.sender_blocked`, `inbox.sender_unblocked`,
    `inbox.dismissed_by_rule`. They name the rule or mail, not the
    address.

## Considered

- **Dropping blocked mail** like noise: a wrong block would lose mail
  without a trace.
- **Blocking whole domains**: one click on a freemail address would
  block thousands of people. It can be added as its own choice.
- **One transaction for a bulk decision**: one mail decided by someone
  else would undo all the others.

## Consequences

- A rule keeps the sender's full address until someone lifts it, longer
  than the 90 days dismissed mail keeps it.
- A sender who changes the address on every mail is not caught.
- A mailbox with triage off keeps its inbox entry while it has blocked
  senders.
