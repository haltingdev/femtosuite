---
title: Integrations, starting with meeting links and Brevo
status: in-progress
created: 2026-12-21
started: 2026-12-21
done:
adrs: [58]
notes: >-
  Backlog item "Integrations". G1–G3 decided with the user on
  2026-12-21; the plan with G4–G10 was agreed the same day.
---

# Plan: integrations

## Goal

Connect to good tools instead of rebuilding them. Each integration is
optional and off by default. One page in the org settings lists them all
with their status. The first two:

- **Meeting links:** a call button on contacts that opens your own
  Zoom, Teams or Google Meet link and offers to email it to the contact.
- **Brevo:** contacts who agreed to marketing go to a Brevo list, and
  unsubscribes come back to the CRM.

## Where we are

- tiny-auth holds the org settings and each user's preferences; an
  overview at `/settings` lists every app's settings page (ADR 51).
- tiny-crm seals mailbox passwords with `TINY_CRM_SECRET_KEY`. The
  sealing is bound to `mailbox:<id>:<field>`, so it needs a general form
  before it can hold another credential.
- tiny-crm sends mail through its mailboxes (ADR 43).
- Contacts have no marketing consent field.
- Background jobs run in the app process. The job leases of
  [instance-readiness.md](instance-readiness.md) are not built, so a job
  must be safe when two processes run it.

## Decisions

| # | Decision | Why |
|---|---|---|
| G1 | **Order:** overview page and meeting links first, then Brevo. | Small first step without an outside account. |
| G2 | **Consent is a status with proof:** unknown, agreed or unsubscribed, plus when, where it came from, and who entered it. | The sender has to be able to show the consent. |
| G3 | **Brevo syncs by itself** after a person confirmed the first preview. Unsubscribes come back regularly. | An unsubscribe must not wait for someone to press a button. |
| G4 | **The page is in tiny-auth** (`/admin/integrations`, admins). The list of integrations is code in tiny-core, like `SETTINGS_PAGES`. Each app keeps its own integration's setup and data and reports only a status (off, on, needs attention). | Same split as ADR 51. Credentials stay in the app that uses them. |
| G5 | **The meeting link is a user preference** in tiny-auth and travels with the session, like language and time zone. An org switch turns the feature on. Only `https` links are accepted. | One link per person, usable by every app later. |
| G6 | **Consent history is append-only:** a table of changes, with the current status on the contact. | A single overwritten field proves nothing. |
| G7 | **The CSV import never sets "agreed" by itself.** A person can map a consent column or state a source for the whole file, and an "unsubscribed" contact is never set back by an import. | A bulk import is the easiest way to mail people who never agreed. |
| G8 | **An unsubscribe always wins.** Each run first reads from Brevo, then writes. We never send `emailBlacklisted: false`, and never change the address of an existing Brevo contact (see below). Only a person can set a contact back to "agreed", with a new source. | Protects against mailing someone who opted out. |
| G9 | **Reading by polling, no webhook.** | Works for self-hosted instances that aren't reachable from outside, and Brevo's docs describe no signature for webhooks. |
| G10 | **Little data leaves:** email, name and company, plus fields the admin maps. Never notes, tickets or deals. | Data minimisation. |

## What Brevo's API says

Read on 2026-12-21 at developers.brevo.com.

- Header `api-key`; `GET /v3/account` checks a key.
- `POST /v3/contacts` with `updateEnabled` creates or updates, with our
  id as `ext_id`. `POST /v3/contacts/import` takes up to 10 MB and runs
  in the background.
- `GET /v3/contacts` has `modifiedSince` and pages of up to 1,000. A
  contact shows `emailBlacklisted` and `listUnsubscribed`.
- **Changing the address of a blocklisted contact lifts the block and
  subscribes them again.** When an address changes in the CRM, we
  therefore take the old Brevo contact off the list and add the new
  address only if the contact's status is still "agreed".
- Contacts endpoints allow 10 requests a second on every plan, most
  other endpoints 100 an hour; above that comes a 429.
- Accounts can block unknown IP addresses for API keys. The wizard has
  to explain that error.

To test on a real account, because the docs don't say:

- whether a bulk import re-subscribes someone who unsubscribed (until
  that is clear, the first sync uses single calls);
- what exactly `listUnsubscribed` contains;
- whether blocking unknown IPs is on for new accounts, and how the
  refusal is worded;
- whether an empty value clears a text attribute.

## Steps

1. **Overview and meeting links.** The registry and
   `/admin/integrations`; the org switch; the meeting link in the user's
   settings; on a contact, "Call" opens the link in a new tab and "Send
   meeting link" shows an email to check, edit and send through a CRM
   mailbox. Without a link, the button leads to the setting.
   **Done on 2026-12-21.** The mail goes only to the contact's own
   address and only from mailboxes whose tickets the person sees. While
   the auth app is off (local development) there are no buttons, since
   nobody has a link. No REST or MCP call for the personal link yet.
2. **Consent in tiny-crm.** Status and history on contacts, the edit
   form, a filter in the contact list, the import (G7), API and audit
   event `contact.consent_changed`. Useful without Brevo.
   **Done on 2026-12-21.** Built a little stricter than planned:
   - Consent is for an address. A change goes to every contact with the
     same email, and a contact that gets the address later takes the
     status over (database triggers, so mail ingest is covered too).
   - An unsubscribe can't go back to "unknown". Only a signed-in person
     can record a new consent; another app (stack secret) can't.
   - "Agreed" needs an email address and a source.
   - The change form is a page of its own, linked on the contact, not
     part of the edit form.
   - The import never guesses the consent column. The one thing it
     changes on existing contacts is an unsubscribe. It is audited as
     one `contacts.imported` event with the numbers.
   - MCP shows the status but can't change it.
   - Deleting a contact deletes its history. If the address comes back
     later, the CRM no longer knows about the unsubscribe (see Open).
3. **Brevo setup.** General sealing for credentials (existing mailbox
   values stay readable); the wizard: key, list, fields, preview with
   counts and reasons for skipped contacts, confirm. Capability
   `crm.settings.manage`.
   **Done on 2026-12-22.** `/settings/brevo` in tiny-crm, linked from its
   settings and, once switched on, from the overview.
   - Sealing is by slot (`crate::secrets`): `mailbox:<id>:<field>` as
     before, `brevo:api_key` new.
   - The fields on offer are first name, last name, full name, company
     and phone. The CRM has one name field, so the first word counts as
     the first name. Only Brevo's text attributes can be chosen, not
     `SMS` (Brevo treats it as an identity of the contact).
   - A confirmation is for one state of the setup (`revision`). Another
     list or other fields take it back; so does a key for another
     account. A new key for the same account keeps everything.
   - Contacts with the same address go once, with the oldest contact's
     fields.
   - The preview doesn't know who unsubscribed in Brevo; it says so.
   - Switching the integration off hides the setup but keeps the key.
   - No REST or MCP call for the setup.
   - Not tried against the real API yet. How Brevo words a refusal for a
     blocked IP address isn't documented; the check looks for "IP
     address" in its message.
4. **Brevo sync.** A job that reads unsubscribes, then writes changes;
   safe with two processes; backs off on 429; a revoked key pauses the
   sync and shows "needs attention". Deleting a contact or withdrawing
   consent takes them off the list. Status and last run on the settings
   page. Tests against a fake Brevo server, then once against a real
   account.
   **Built on 2026-12-22; the test against a real account is open.**
   `crate::integrations::brevo::sync` in tiny-crm:
   - A run every 10 minutes, claimed in the database; the claim is
     renewed before each write. "Sync now" on the settings page starts
     one at once and is the way out of a pause.
   - Brevo doesn't say whether an unsubscribe counts as a change for
     `modifiedSince`. So every contact is read once a day, and each
     person is looked up right before they are written.
   - A block (`emailBlacklisted`) or an unsubscribe from one of our
     lists becomes "unsubscribed" in the CRM, with the origin `brevo`.
     An unsubscribe from another list doesn't count. Each block is taken
     over once: a new consent recorded in the CRM later stays, but
     nothing is sent until the block is gone in Brevo. The settings page
     shows how many wait like that.
   - The CRM remembers which addresses it put on a list
     (`brevo_contacts`), noted before the call. People who unsubscribed
     in the CRM come off the list whoever put them there; anyone else
     the CRM doesn't know there is left alone.
   - Contacts are created without `updateEnabled` and changed by Brevo's
     contact id. `ext_id` isn't used. An empty field doesn't overwrite a
     value in Brevo unless the CRM sent that value.
   - Up to 500 people per run, then the next run starts right away and
     reads unsubscribes again first.
   - A refused contact is shown with Brevo's reason and tried again
     after a day or when it changes. Five refusals in a row end the run.
   - Pauses until someone acts: key, IP address, permission, activation,
     list or attribute gone, unreadable stored key. Everything else is
     tried again after 1, 5, 15, then 60 minutes; from the fifth failure
     on it "needs attention" too.
   - Another list waits for its confirmation; unsubscribes are still
     read and withdrawals still taken off meanwhile.
   - While the integration is off, nothing is read either: unsubscribes
     arrive once it is on again. After a disconnect they don't arrive.
   - The overview asks the app (`GET /api/v1/integrations/brevo`, stack
     secret) and shows "setup not finished" or "needs attention".
   **Made a module on 2026-12-22**, agreed with the user: integrations
   are modules compiled into their app, not plugins loaded at runtime.
   - `crate::integrations` in tiny-crm has the `Integration` trait: id,
     settings link, routes, health, startup check, background job. The
     app only knows the list of modules; its comment says what adding
     one takes. A test keeps the list and the registry in tiny-core the
     same.
   - Everything about Brevo is in `integrations/brevo/`, with its own
     configuration (it was part of the mail settings before). Templates,
     messages and migrations stay with the app's.
   - No build switches: a module that is off does nothing.
   - The job with its claim, pauses and retries is still Brevo's own. It
     becomes shared code when a second sync needs it.
   - Meeting links have no setup page or job and stay a plain feature.
   - Plugins by others (WASM) are a backlog item.
5. **ADR and backlog.** **Done on 2026-12-22**
   ([ADR 58](../adr/0058-integrations-modules-consent-brevo.md)). The
   plan stays open until the test with a real Brevo account.

Each step ships on its own.

## Open

- A Brevo account for the real test of the sync. An admin enters the key
  in the app; it never goes into the repository or a chat.
- An unsubscribed contact that is deleted and imported again starts at
  "unknown", and an import may then set it to "agreed". Keeping a hash
  of the address would prevent that; to decide with the legal check.
- When a contact is deleted in the CRM: only off the list (as built), or
  deleted in Brevo too? Deleting there also loses Brevo's record of the
  unsubscribe.
- The wording around consent and the processing agreement with Brevo
  needs a legal check before it is advertised.

## Not in this plan

Creating a meeting per call (needs sign-in with Zoom, Microsoft or
Google), webhooks for n8n, Make or Zapier, the research into further
tools, guides for tools without a wizard. They stay in the backlog.
