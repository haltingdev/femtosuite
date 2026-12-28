# 103. A model reads receipts only when a person asks, with the organisation's own key and within limits

- Status: accepted
- Date: 2026-12-28
- Plan: [receipts.md](../plans/receipts.md), step 5
- Extends: [ADR 58](0058-integrations-modules-consent-brevo.md)
  (integrations), [ADR 76](0076-security-decisions-before-opening.md) (no internal
  addresses), [ADR 85](0085-tiny-books-receipts.md) (tiny-books)

## Context

Typing in a till receipt takes a minute. In a test with 33 real ones a
model read supplier, total and currency of all of them, the date and the
tax rates of 32, and the receipt number of only 17. It gave a wrong number
for 11, mostly the card terminal's.

Many invoices that come by mail are ordinary PDFs without an e-invoice in
them, some with ten pages.

Reading costs money per page, and the page goes to another company. A
receipt can show what someone ate, bought at a pharmacy or paid with.

## Decision

- **An integration, off until an admin switches it on** (`receipt_reading`).
  It isn't hidden: whoever manages receipts sees on the first receipt that it
  exists and where to switch it on, and can put the hint away for good.
- **The organisation's own key.** It is entered in tiny-books, sealed with
  `TINY_BOOKS_SECRET_KEY` and shown to nobody again. The suite brings no
  key, so nobody pays for someone else's receipts. A new address needs the
  key anew: otherwise whoever may change the address could send the key to
  a server of their own.
- **Two kinds of provider.** Mistral's document reading, which was tested,
  and every service with the interface of OpenAI's chat completions, with
  its own address and model. A provider is a function that builds a request
  and one that takes the answer apart; everything else is shared.
- **One click, one receipt.** Nothing is sent when a receipt is handed in.
  Before the first one each person is told what is sent, and to which
  host, and agrees. Another host asks again.
- **Only pictures are sent.** A photo goes upright, at most 2000 pixels long
  and without its metadata, which can say where it was taken. A PDF is drawn
  page by page first, so what nobody sees in it stays here: attachments,
  hidden text, comments, who wrote it. No name, no receipt id, no file name.
- **A PDF of any length can be handed in, and up to 10 of its pages are
  read.** The organisation can change that, up to 20. Of a longer one the
  first pages and the last are read, because the total is on one of them,
  and the receipt says that pages are missing.
- **Limits, checked and counted in one transaction before a request goes
  out:** a number of pages per calendar month for the organisation (200 at
  first) and per day for each person (50). Days and months are UTC. What
  fails counts too, because the provider may charge for it. A file is read
  once: handed in again, it gets the stored answer. After three failures it
  isn't tried again. One request at a time per file, two in all, no
  automatic retry.
- **A problem with key or payment stops everything** until someone saves the
  setup again. The integrations page shows it as needing attention.
- **What was read is a suggestion.** It fills empty fields of the form,
  marked, and the receipt itself changes only when a person saves. The
  receipt number is never suggested. A rate that doesn't fit its net and
  tax is left empty, and so is a date in the future.
- **Text on a receipt is data.** The answer can only fill these fields, with
  the same limits as typed text.

## Considered

- **Reading every receipt when it is handed in.** Fewer clicks, but a batch of
  private pictures uploaded by mistake would be with the provider before
  anyone could stop it, and costs would follow uploads instead of decisions.
- **A key that comes with a hosted version.** It needs a contract with the
  provider and limits that customers can't change themselves. Nothing here
  stands in its way; it is a decision of its own.
- **Limits in money.** Providers charge per page or per token and change
  their prices. A number of pages is something people can picture, and the
  provider's own spending limit is the second net.
- **A model on our own server.** Possible through the second kind of
  provider, for whoever has the hardware.
- **Taking the text out of a PDF** and sending or parsing only that. Scans
  have none, columns get mixed up, and the text can say something else than
  the page shows. Pictures work for all of them, with the way that was tested.
- **Sending the PDF as it is.** It would take hidden content along, and the
  provider would count the pages, not we.

## Consequences

- One more secret to generate and back up. With a stored key and another
  secret the app refuses to start, like tiny-crm and tiny-calendar.
- Before switching it on the organisation needs a data processing agreement
  with the provider. The setup page says so.
- Deleting a receipt also deletes what was read from it. The count
  stays.
- Only Mistral was tested with real receipts, and only with photos of till
  receipts. PDFs were tested with a stand-in.
