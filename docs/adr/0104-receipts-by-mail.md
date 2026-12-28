# 104. One mailbox brings receipts in, and nothing in a mail is trusted

- Status: accepted
- Date: 2026-12-28
- Plan: [receipts.md](../plans/receipts.md), step 6
- Extends: [ADR 85](0085-tiny-books-receipts.md) (tiny-books),
  [ADR 32](0032-email-tickets.md) (mail over IMAP),
  [ADR 76](0076-security-decisions-before-opening.md) (no internal addresses)

## Context

Many invoices arrive as mail. Until now someone downloads the file and hands
it in. tiny-crm reads mailboxes for tickets, but it counts attachments and
doesn't open them, and a ticket is the wrong place for an invoice.

Anyone who knows an address can write to it.

## Decision

- **One mailbox, read by tiny-books itself** over IMAP, with
  `tiny-mail-core`. Whoever manages receipts enters it under Settings. It is
  off until then, and a toggle pauses it.
- **A password, not a sign-in with Google or Microsoft.** It is sealed with
  `TINY_BOOKS_SECRET_KEY`, tried before it is saved, and has to be entered
  anew for another server, user, port or encryption. A password the server
  refuses is tried once, since repeating it can lock the account.
- **Only mail that arrives after the setup.** When the server numbers its
  mails anew, their date decides, once.
- **Every usable file becomes a receipt in the inbox:** PDFs, e-invoices as
  XML, and pictures whose shorter side has at least 400 pixels, which leaves
  out logos. Next to a PDF, a picture inside the text isn't taken either.
  The type comes from the content, never from the mail. Files of a mail that
  was forwarded as an attachment count too.
- **There is no filter for automatic mail,** unlike in tiny-crm: invoices
  come from exactly such senders.
- **The receipt belongs to nobody.** Only people who manage receipts see it.
  It names the sender and the subject and says that nobody has verified them.
- **Nothing happens by itself beyond that.** Nothing is checked, and nothing
  is sent to the model of ADR 103: a stranger could otherwise spend the
  organisation's money and choose what goes to the provider.
- **Limits per day (UTC):** 200 receipts, 1000 mails, 1 GB, and 20 files per
  mail. What is beyond waits in the mailbox until the next day.
- **No mail is lost, and none counts twice.** Mails stay in the mailbox and
  are marked as read. A mail is done only when its receipts are stored; if
  tiny-files is down or full, it waits. It is recognised by its content, not
  by its Message-ID, which some senders use again and again. After three
  failures it is skipped and shown as such.
- **The settings page lists the latest mails with what became of them,** also
  those without a receipt. The senders and subjects of those are deleted
  after 90 days.

## Considered

- **Taking receipts from tiny-crm's mailboxes.** One poller less, but
  receipts would need tiny-crm, and support mail would be searched for
  invoices.
- **Giving the receipt to the member whose address is the sender.** A sender
  can be forged, and the member would then see a file someone else chose. It
  needs the server's check of the sender, as staff mail has in tiny-crm.
- **Turning the text of a mail into a PDF** when nothing is attached. Many
  such mails only hold a link, and rendering foreign HTML is a risk of its
  own. The list shows them, so that someone can get the file.
- **Reading every new receipt with the model.** See above.

## Consequences

- Microsoft 365 takes no passwords over IMAP, so its mailboxes don't work
  yet. Forwarding to a mailbox elsewhere does.
- An address used for other things too turns every PDF into a receipt. The
  page advises an address of its own.
- `TINY_MAIL_POLL_SECS` and `TINY_ALLOW_INTERNAL_HOSTS` count for tiny-books
  too. With a stored password and another secret the app refuses to start.
