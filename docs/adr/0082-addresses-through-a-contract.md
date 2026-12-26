# 82. Email addresses are created through a contract, not through provider code

- Status: accepted
- Date: 2026-12-27
- Plan: [mail.md](../plans/mail.md), step 6
- Extends: [ADR 77](0077-tiny-mail-domain-assistant.md), [ADR 43](0043-invoices-by-email-via-crm-mailbox.md)

## Context

An org should be able to create `anna@its-domain` in the suite, without
visiting a mail provider's console. Creating addresses needs a key to the
account at the provider, and that account often belongs to whoever runs
the instance and holds more orgs than one. Such a key must not be in an
instance. Each provider also has another API, and some have none for
certain steps.

## Decision

- **tiny-mail speaks one contract**,
  [spec/mail-provisioner.md](../spec/mail-provisioner.md): HTTP and JSON,
  one token per org. A service behind it holds the provider's key.
  `TINY_MAIL_PROVISIONER_URL` and `TINY_MAIL_PROVISIONER_TOKEN` turn it
  on, both or neither. Without them the pages aren't there, and the
  domain assistant works as before.
- **No provider adapters in this repository**, but the types, a client
  and a fake service for development and tests.
- **The service knows what exists.** The app stores only who holds an
  address and whom it told what. After a restore on either side they
  still agree; an address without a holder is given again.
- **Everything may be `pending`**, so a slow or manual step looks the
  same. Setting a password is the exception and must have an API, because
  a person doing it would see it.
- **Passwords are made by the app, 24 characters, and stored nowhere.**
  The holder creates theirs and sees it once. An admin can only make the
  old one stop working, and the holder is told.
- **An address belongs to a person or the team.** For the team the app
  hands a new password straight to tiny-crm, as a shared mailbox. It uses
  the session of the person who asked, so they need
  `crm.mailboxes.manage` there; the stack secret gets no new right.
- **`mail.addresses.manage`** is a capability of its own. Guests can't
  hold an address.
- **Ownership of a domain is proven first**, with a record that differs
  per org, before anything is set up at the provider.
- **Mail to one person** goes through tiny-auth:
  `POST /api/v1/user-notice`, only with the stack secret and only to
  members, next to `admin-notice` (ADR 77).
- **Deleting an address deletes its mail**, so it has to be typed in.
- **Prices aren't in the contract**: the app knows how many addresses are
  included and a link to the operator.

## Considered

- **Provider code in tiny-mail, with the key in the instance:** fine for
  an org with its own account, but not where many orgs share one.
- **Creating mailboxes with a password the admin passes on:** the admin
  would know it, and with it could read the mail.
- **Storing the password for the coming mail program:** not before
  something uses it. Step 2 of the plan decides this.
- **The app keeping its own list of addresses:** two lists that disagree
  after a restore.

## Consequences

- A self-hoster without such a service creates addresses at the provider,
  as before.
- While the service is down nobody can add an address; mail works.
- The contract is a draft until a real service has run against it.
- Whoever runs the service or the provider can get at mail, which no
  contract changes.
