---
title: "tiny-mail: email for each person, with any provider behind it"
status: in-progress
created: 2026-12-26
started: 2026-12-26
done:
adrs: [77]
notes: >-
  Agreed with the user on 2026-12-26: addresses (track B) before the
  mail program (track A). What a hosting platform does behind the
  provisioning contract (M4) is planned there, not here.
---

# Plan: tiny-mail

## Goal

People read and write their own email inside the suite, next to the
contacts, tickets, tasks and files it is about. The mail itself stays
with a mail provider, and the provider can be exchanged.

- **Bring your own mail:** any account with IMAP and SMTP works.
- **Get addresses with the suite:** where whoever runs the instance
  offers it, an admin connects a domain and creates addresses in the
  suite, without visiting the provider.
- The org keeps its domain at its registrar. We never sell or move
  domains; we say which DNS records to set and check them.

Not planned: a mail server of our own (ADR 32 has the reasons), bulk
mail and newsletters (ADR 58), calendar and address book sync, filter
rules on the server, several people working on one shared inbox (that is
tiny-crm's tickets).

## Where we are

- The library crate `tiny-mail-core` (until step 1 `tiny-mail`) has SMTP sending, IMAP fetching, MIME
  parsing, threading, OAuth for Google and Microsoft, and an in-memory
  `FakeBackend`. Its IMAP trait covers what ticket import needs: select,
  list by UID, fetch, mark as read, move, append. It can't list folders,
  read or change flags in general, search, or fetch only headers.
- tiny-crm connects the org's shared mailboxes (`support@`), seals their
  logins with `TINY_CRM_SECRET_KEY`, and turns mail into tickets (ADR
  32, 50). It sends for tiny-orders too (ADR 43).
- tiny-crm shows the text part only. HTML mail and importing attachments
  are open in the backlog.
- `ammonia` cleans HTML in tiny-wiki.
- Before step 5 nothing in the suite looked at DNS records. Nothing
  creates a mailbox at a provider.

## Open and hosted: where the line runs

The rule: **everything a person sees or a self-hoster needs is in this
repository. Only what needs somebody's contract, bill or master key with
a provider stays outside.** No feature is locked; one that needs a
service nobody has connected is not shown (ADR 6).

| | In this repository | With whoever runs the instance |
|---|---|---|
| Reading, writing, search, suite links | all of it | — |
| Connecting an existing account | all of it | — |
| Domain assistant: records to set, checks | all of it | — |
| Creating addresses | the pages, the contract, a client, a fake server | the service that answers the contract |
| Provider contract, prices, included addresses, billing | — | all of it |
| The provider's API key | never | only there |

The last row decides the design. An operator has one account with a mail
provider for all its customers. If an adapter for that provider ran
inside each org's instance, each instance would hold a key that reaches
every other org's mail. So the instance gets a token that is good for
its own org only, and talks to a small service that holds the real key.

```
 browser ── tiny-mail ── IMAP / SMTP ─────────────────▶ any provider
                │                                          ▲
                └── provisioning contract ──▶ service ─────┘
                    (optional, own org only)  (operator's, holds the key)
```

Mail never passes through the service. If it is down, nobody can add an
address, but everyone reads and sends as usual.

## Decisions

| # | Decision | Why |
|---|---|---|
| M1 | **An app of its own, `tiny-mail`** (port 3007), with the usual contract and client crates. The library of that name becomes **`tiny-mail-core`**. | Personal mail has other access rules than the CRM's records. The library has three users in the workspace, so the rename is small, and it must come first. |
| M2 | **IMAP and SMTP are the interface to the provider**, behind the traits of the library. No provider gets special code beyond presets (hosts, ports, expected DNS records), which are data. | That is what makes the provider exchangeable. JMAP can become a second implementation of the same traits later. |
| M3 | **The provider keeps the mail; our database is a cache**: headers of the synced folders, bodies and attachments once opened, up to a limit. Drafts go to the server's drafts folder. Only accounts, links to suite records and the outbox exist solely with us. | Phones and other mail programs keep working on the same mailbox. Changing the hosting or losing the cache loses no mail. The database stays small. |
| M4 | **Addresses are created through a contract we define**, not through provider adapters in this repository. `TINY_MAIL_PROVISIONER_URL` and `TINY_MAIL_PROVISIONER_TOKEN` turn it on; without them the pages are not there. | See above: the key. A self-hoster can answer the contract with a small service in front of their own mail server. |
| M5 | **Everything in the contract may take time.** Each request ends in `pending`, `ready` or `failed` with a reason. | Providers differ, and some steps have no API. An operator can then start by doing a step by hand without the app noticing the difference. |
| M6 | **A person's mail is theirs.** Only the owner reads it, admins included. An admin sees that an account exists, its address and its state, and can disconnect it. This differs on purpose from ADR 37, where admins see restricted records. The stack secret can't read mail either. | Reading a colleague's mail must not be a side effect of being admin. We say plainly what this doesn't cover: whoever can reset the password of an org's address, or runs the server, can get at its mail. Resets are audited, and the owner is told. |
| M7 | **Shared addresses stay in tiny-crm.** An address created in the suite is given either to a person (tiny-mail) or to the team (a tiny-crm mailbox, with triage and tickets). | The CRM already has the shared workflow. ADR 43 argued against a second place for logins; that holds for the org's logins, which stay in the CRM. A personal login belongs to a person, not to the admins who manage those. |
| M8 | **HTML mail is hostile.** Clean it with an allowlist, show it in a sandboxed frame without scripts and with a strict content policy, and load remote images only on request. | A mail is content from strangers, shown on a page with a session. |
| M9 | **Links into the suite are made by a person**, except the match of a sender's address to a contact, which is only shown. Saving a mail to a ticket, task or file copies it there; the copy follows that record's access. | Otherwise private mail turns up on a contact page for all to see. |
| M10 | **No mail over MCP at first**, and mail is in the suite search only for its owner. | Mail from strangers is the easiest way to give an assistant false instructions, and here it could also send. A deviation from ADR 10 that the ADR has to name. |
| M11 | **DNS is checked, never changed by us.** The assistant shows each record with a copy button, what it found, and what is wrong. | We have no access to the registrar, and don't want it. |
| M12 | **Addresses come before the MX change.** The assistant asks for the MX only when the addresses exist, and warns when the domain already receives mail elsewhere. | After the change, mail to a missing address is refused. |

## The provisioning contract

HTTP and JSON, one token per org. The types live in a crate of their own
(`tiny-mail-provisioner-api`) with a specification and test cases, so a
service can be written in any language. A sketch:

| Call | Does |
|---|---|
| `GET /v1/status` | contract version, how many addresses are included and used, whether more can be added, a link to change that |
| `POST /v1/domains`, `GET /v1/domains/{domain}` | connect a domain; its state, and the records to set (type, name, value, purpose) |
| `POST /v1/domains/{domain}/addresses` | create an address |
| `GET …/addresses`, `DELETE …/addresses/{name}` | list, delete |
| `POST …/addresses/{name}/password` | set a new password |
| `PUT …/addresses/{name}/aliases` | other names for the same mailbox, if the service offers it |

- Creating takes an id chosen by us, so a repeated request makes no
  second address.
- A ready address comes with its IMAP and SMTP settings and login. The
  app seals the login and connects the account. The person can set a
  password of their own for their phone, which replaces it.
- A password is in an answer once and never in a log on either side.
- Prices are not in the contract. When the included number is used up,
  the app says so and shows the operator's link.
- Domain ownership is proven to the service before any address on it
  works. Otherwise one org could claim another's domain.

## The domain assistant

Works without a provisioning service too: then the org picks its
provider from the presets, or enters what the provider told it.

1. Enter the domain. We look at its MX, SPF, DKIM and DMARC records.
2. If mail already arrives elsewhere, say so: old mail has to be moved,
   and every existing address created first.
3. Create the addresses.
4. Show the records to set. For SPF, show **one merged record** when
   there is already one: a second SPF record breaks both, and a newsletter
   tool or shop may depend on the first. DMARC starts with `p=none`
   unless there is a record already.
5. Check, now and in the background, until everything is right. Say
   that changes can take up to two days.
6. Later, check once a day and tell admins when a record disappears.

A lookup asks a resolver about a name an admin typed; it never connects
to the hosts it finds.

## Risks

- **A mail program is large.** People compare it with what they have
  used for years. Each step below has to be useful alone, and the
  provider's webmail and any mail program stay a way out.
- **IMAP servers differ** in folder names, `CONDSTORE`, `MOVE`, and in
  whether they file sent mail themselves. Test against at least three
  kinds, one of them in Docker.
- **Many open connections:** each account wants one for new mail.
  Measure memory per account before choosing between waiting (IDLE) and
  polling.
- **Logins of all people in one database.** Sealed with a key of its own
  (`TINY_MAIL_SECRET_KEY`), as in the CRM.
- **Someone leaves.** Deactivating the user disconnects the account and
  deletes the cache; the address at the provider stays until an admin
  hands it on or deletes it. Deleting an address deletes its mail for
  good, so it needs the address typed in.

## Steps

Order: 1, 5, 6, then 2, 3, 4. Track B comes first because it doesn't
need our own mail program: a new address already works in the provider's
webmail, on phones and as a tiny-crm mailbox.

**Track A: the app**

1. **Library.** Rename to `tiny-mail-core`. **Done on 2026-12-26.**
   Extending the IMAP trait was part of this step and moved to step 2,
   where the first code that uses it is written.
2. **Read.** The IMAP trait and `FakeBackend` learn folders, flags,
   headers only, search and expunge. The app with accounts (password and OAuth), folder list,
   conversation list, a safe HTML view, attachments, read and unread,
   move, delete, search. Owner-only access with tests over every read
   path.
3. **Write.** New mail, reply, forward, drafts, signature, attachments;
   an outbox with a few seconds to undo, copy to the sent folder,
   recipients suggested from the CRM and past mail.
4. **Suite.** The contact next to the mail, "make a ticket", "make a
   task", "save to files", the owner's hits in the suite search. The
   safe HTML view also goes to tiny-crm's tickets (backlog).

**Track B: addresses**

5. **Domain assistant.** Presets, DNS checks, merged SPF, the daily
   check. In tiny-mail's settings, usable with any provider.
   - **Done on 2026-12-26:** the checks, `tiny_mail_core::domain`: what
     is missing, what has to go, the merged SPF record, whether mail
     arrives elsewhere today. A failed lookup counts as unknown, never
     as missing. The org's own DMARC policy is left alone.
   - **Done on 2026-12-26, too:** the app with its pages, REST API and
     read-only MCP tools; presets for six providers and "another
     provider"; checks in the background and a mail to the admins when a
     record disappears ([ADR 77](../adr/0077-tiny-mail-domain-assistant.md)).
   - **Open:** SPF allows ten lookups in all, included records counted;
     a merged record can go over that, and nothing checks it yet. More
     presets when someone needs one.
6. **Addresses in the suite.** The contract as a specification with
   types and a fake server; the pages to connect a domain, create an
   address for a person or the team, reset and delete. The contract is
   agreed with whoever runs a service before it is fixed.

After each step: UI review, translations, an ADR for what was settled.

## Open questions

1. **How far back to sync?** Proposal: headers of the last 12 months,
   older mail through search on the server.
2. **A ready-made service for self-hosters**, in front of an open source
   mail server? Proposal: not now; the fake server is the example until
   someone asks.
3. **Do personal accounts from Google and Microsoft matter from the
   start?** The code exists, but each org has to register its own OAuth
   app (ADR 32).
