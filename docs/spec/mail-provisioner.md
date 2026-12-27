# The mail provisioning contract, version 1

- Status: **draft** (2026-12-27). tiny-mail implements the app's side, and
  the crate `tiny-mail-provisioner-client` has a fake service to try it
  with. It becomes fixed once a first real service has run against it;
  until then it can still change.
- Belongs to: [ADR 82](../adr/0082-addresses-through-a-contract.md),
  [plans/mail.md](../plans/mail.md), step 6
- Types: `tiny-mail-provisioner-api`

How the suite asks a service to create email addresses on the org's own
domain. Whoever runs an instance may offer such a service; it holds the
account with the mail provider, and tiny-mail only ever knows this
contract. Without a service the pages for it are not shown.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. Principles

1. **One token, one org.** A token reaches the domains and addresses of
   its own org and nothing else. The provider's key never leaves the
   service.
2. **The service knows what exists.** tiny-mail keeps no copy that
   counts: it reads the lists. After an instance was restored to an
   earlier state, both still agree.
3. **Everything may take time.** Whatever a service can't do at once, it
   accepts and reports as `pending`. A step done by hand looks the same
   to the app as one done by an API.
4. **Asking twice is harmless.** Things are named by what they are (a
   domain, an address), so a repeated request changes nothing.
5. **The app makes the passwords.** They go to the service, never back,
   so a lost answer loses no password.
6. **Mail never passes through the service.** While it is down nobody
   can add an address, and all mail works as usual.
7. **No more than needed is said.** Requests carry no names of people,
   and answers carry no prices.

## 2. Requests

The instance is given two variables; either both or none:

| Variable | What |
|---|---|
| `TINY_MAIL_PROVISIONER_URL` | the service, without a trailing slash; `https://`, or `http://` to a local host |
| `TINY_MAIL_PROVISIONER_TOKEN` | the org's token |

The token stays the same for as long as the org exists; the service
decides what it is good for. A new one means restarting the instance, so
it isn't changed on a schedule. To switch the offer on or off, or to lock
an org out, the service changes its answers, and the instance needs no
new settings. On a 401 the app stops asking for a while and says that
creating addresses is not possible right now.

Every request carries `Authorization: Bearer <token>`. Bodies are JSON in
UTF-8 with snake_case fields. Both sides ignore fields they don't know.
Domains are lower case and in DNS form (`xn--…`). The service SHOULD
answer within 10 s; the app gives up after 20 s and may ask again.

| Request | Does | Answer |
|---|---|---|
| `GET /v1/status` | what is offered | 200 [Status](#status) |
| `GET /v1/domains` | all domains of the org | 200, a list of [Domain](#domain) |
| `PUT /v1/domains/{domain}` | connect a domain, no body | 200 Domain |
| `GET /v1/domains/{domain}` | one domain | 200 Domain |
| `POST /v1/domains/{domain}/check` | look at the DNS records now | 200 Domain |
| `DELETE /v1/domains/{domain}` | disconnect it and give up the proof of ownership; only without addresses | 204 |
| `GET /v1/domains/{domain}/addresses` | all addresses on it | 200, a list of [Address](#address) |
| `PUT /v1/domains/{domain}/addresses/{name}` | create an address, no body; it has no password yet | 200 Address |
| `PUT /v1/domains/{domain}/addresses/{name}/password` | set or replace the password, `{"password": "…"}` | 200 Address |
| `DELETE /v1/domains/{domain}/addresses/{name}` | delete it **and its mail, for good** | 200 Address in `deleting`, or 204 when it is gone |

`PUT …/addresses/{name}` on an address that exists answers with that
address and changes nothing. A new address receives mail from the start;
nobody can sign in to it before a password was set.

At a provider with several passwords per address, `PUT …/password`
replaces the one the service set before and leaves the others alone.

### Status

```json
{ "contract": 1, "addresses": { "limit": 5, "used": 2 }, "more_url": "https://…", "ends_at": null }
```

- `limit` is `null` without one. `used` counts everything that isn't
  `failed`, also what is still `pending` or `deleting`.
- `more_url` (may be `null`): where the org can change what it has. The
  app opens it as a link and says nothing about prices.
- A limit that was lowered below `used` deletes nothing by itself; no
  address can be added until there is room again.
- `ends_at` (RFC 3339 time or `null`): when the addresses will be deleted
  with their mail, for example after the offer was cancelled. The app
  says so to the admins and to everyone who has an address, and that
  mail can be copied over IMAP until then.
- `status` is the only place for these numbers. What an instance learns
  about limits in another way doesn't count here.

### Domain

```json
{
  "name": "example.com",
  "state": "pending",
  "reason": "ownership",
  "records": [
    { "purpose": "ownership", "kind": "TXT", "name": "_mail-check.example.com", "priority": null, "value": "…" },
    { "purpose": "receiving", "kind": "MX", "name": "example.com", "priority": 5, "value": "mx.provider.example" },
    { "purpose": "spf", "kind": "TXT", "name": "example.com", "priority": null, "value": "v=spf1 include:spf.provider.example ~all" },
    { "purpose": "dkim", "kind": "CNAME", "name": "k1._domainkey.example.com", "priority": null, "value": "k1.provider.example" }
  ],
  "imap": { "host": "mail.provider.example", "port": 993, "security": "tls" },
  "smtp": { "host": "mail.provider.example", "port": 465, "security": "tls" },
  "webmail_url": "https://…"
}
```

- `state`: `pending`, `ready` or `failed`. Addresses can be created once
  it is `ready`. It MUST NOT wait for the MX record: the addresses have
  to exist before mail is sent to them.
- **Ownership is proven first.** Until the `ownership` record was found
  the domain stays `pending` with the reason `ownership`, and nothing is
  set up at the provider. The value differs per org, so a record made
  for one org doesn't serve another. A domain that was proven stays
  proven when the record is removed, until the org disconnects it. That
  way a domain that changes hands is free for the next org. Taking one
  from an org that doesn't let go is up to the operator, outside this
  contract.
- `records` may grow: a provider often creates its DKIM key only once
  the domain is set up there. The app shows them all, merges the SPF
  record with the one the org has, suggests a DMARC record when there is
  none, and checks everything itself.
- `security`: `tls` or `starttls`. `webmail_url` is
  `null` unless people can sign in there with the address and that
  password.

### Address

```json
{ "name": "anna", "address": "anna@example.com", "login": "anna@example.com",
  "state": "ready", "reason": null, "password": "set", "sending": true }
```

- `name`: 1–64 characters of `a-z`, `0-9`, `.`, `_` and `-`, starting and
  ending with a letter or digit, without two dots in a row.
- `state`: `pending`, `ready`, `failed` or `deleting`. A `failed` address
  doesn't count towards the limit, and it can be created again or
  deleted.
- `login`: the user name for IMAP and SMTP; `null` while `pending`.
- `password`: `none`, `pending` (accepted, not in force yet) or `set`.
- `sending`: `false` when the provider has stopped outgoing mail, for
  example after too much spam. `reason` then says why.

### Passwords

The app makes them: 24 random characters of `A-Z`, `a-z`, `0-9` and
`-`, with at least one of each. A service MUST accept these. It passes them on and MUST NOT keep, log or
show them. **Setting a password MUST NOT be done by hand**: the person
doing it would see it. A
service without a way to set passwords by program can't offer addresses
through this contract. Connecting a domain by hand is fine.

### Reasons

`reason` is a code or `null`. The app has a text for each of these and
shows a general one for any other:

| Code | Means |
|---|---|
| `ownership` | the ownership record wasn't found yet |
| `waiting` | the service or the provider is still working on it |
| `by_hand` | a person does this step, which can take a working day; for domains only |
| `provider_refused` | the provider refused, and asking again won't help |
| `spam` | sending was stopped because of spam |

## 3. Errors

`{ "error": "<code>" }` with the status. The app has texts for the codes
and never shows other fields, which a service may add for its logs.

| Status | Code | When |
|---|---|---|
| 401 | `unauthorized` | token missing or unknown |
| 403 | `limit_reached` | no further address is included |
| 404 | `not_found` | also for what belongs to another org |
| 409 | `domain_taken` | another org has proven this domain |
| 409 | `domain_not_ready` | an address on a domain that isn't `ready` |
| 409 | `domain_has_addresses` | disconnecting a domain that still has some |
| 409 | `address_withheld` | deleted a while ago and not free again yet |
| 422 | `invalid` | the domain, name or password breaks the rules above |
| 429 | `too_many_requests` | with `Retry-After` in seconds |
| 503 | `unavailable` | try again later |

Limits on how often someone may ask count **per token, not per client
address**: many instances can share one address.

`domain_taken` is only said after the asking org has put its own
ownership record in place. Before that, it would tell strangers who is
a customer.

## 4. What the app does with it

- It asks about a domain every half hour while that is being set up,
  daily afterwards, and when someone opens the page of one that is
  `pending`. The addresses are read when a page shows them. Whether a
  domain was proven is taken from the service's answer, not from the
  app's own look at the DNS.
- Domains the service has and the app doesn't know are added to its
  list, and those the service lost are connected again. That way both
  agree after either side was restored.
- `domain_taken` shows as a domain that failed, with what to do.
- When `ends_at` appears, admins and everyone who has an address get a
  mail about it.
- An address is given to **a person or the team**. The service isn't
  told which.
  - *A person* sets the password in tiny-mail and sees it once; the
    admin who created the address never knows one. An admin can reset
    it, which only makes the old one stop working: the new one is thrown
    away unseen, the person is told and sets their own again.
  - *The team*: the app makes a new password and hands it straight to
    tiny-crm, which connects the address as a shared mailbox.
- Who an address was given to is known only to the app. After a restore
  to an earlier state the list can hold addresses the app doesn't know:
  it shows them as not given to anyone, and an admin gives them to a
  person or the team again.
- A shared mailbox whose login fails, for example after such a restore,
  can be connected again: the app makes a new password for the address
  and hands it to tiny-crm.
- Deleting asks for the address to be typed in.
- tiny-mail stores no password.

## 5. When it ends

The end of an offer is between the org and the operator, not in this
contract: the app never asks a service to give up everything. The
service says when with `ends_at`, and mail keeps working until then,
also when the instance is already gone.

## 6. Left out on purpose

Aliases, forwarding, storage sizes and automatic replies. They can be
added without a new version: `status` would name what a service offers,
and an app that doesn't know it shows nothing.

## 7. Versions

`status.contract` is the version. Additions keep the number; anything an
older app or service would get wrong raises it, and a service answers
the old and the new one side by side for a while. An app that finds a
version it doesn't know hides the pages and logs it.
