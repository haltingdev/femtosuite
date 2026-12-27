# 88. A month is handed over as a snapshot, and the tax adviser may read checked receipts

- Status: accepted
- Date: 2026-12-27
- Plan: [receipts.md](../plans/receipts.md), step 2
- Extends: [ADR 37](0037-groups-capabilities-guests.md), [ADR 85](0085-tiny-books-receipts.md)

## Context

The tax adviser needs the originals of a month and a list of them, and
has to learn about it when a receipt comes late or changes after they
booked it. Some would rather look at the receipts online.

## Decision

- **A handover stores each receipt as it was.** Its ZIP is made when it
  is downloaded, from the snapshot and the locked originals, so it can
  be fetched again and still says the same. The database refuses
  changes to it. When nothing is new since the last one of the month,
  that one is the answer.
- **In it are** all checked receipts of the month, and apart from them
  the supplements: receipts of earlier months that came after their
  month had been handed over, those that changed since (a payment
  counts), and those set aside, without file or amounts, not to be
  booked. A separate list names what is still open, without file names,
  which may say something private.
- **The lists are CSV** with one row per tax rate, in the reader's
  language: semicolons and decimal commas in German. Text that a
  spreadsheet would run is defused; the helpers for it moved from
  tiny-time to tiny-core. Notes and projects aren't in them.
- **The ZIP is complete before the first byte goes out**, built in a
  temporary file without a name. If tiny-files fails, the answer is an
  error and not half an archive. The `zip` crate stores without
  compressing, since photos and PDFs already are.
- **The tax adviser is a guest in the group chosen in the settings.**
  They read checked receipts, their originals and the handovers, and
  nothing else: no inbox, no history, no list of what is open, no MCP,
  and from an old ZIP nothing that isn't checked any more.
- **Closed unless opened:** a middleware turns away every other guest as
  before, and a handler lets the adviser in only by asking for a
  `Reader`. Whatever takes a `Person` refuses guests.
- **tiny-books fetches the originals itself** for them, with the stack
  secret and after its own check, because tiny-files shows guests no
  attachments (ADR 62).

## Consequences

- Every guest in that group sees all checked receipts with their notes.
  It should be a group for the tax adviser alone, and the settings say
  so.
- A ZIP needs temporary disk space for a month's originals. Two are
  built at a time.
- The download waits until the ZIP is complete.
- Nobody has checked yet whether the columns are what a tax adviser
  needs.
