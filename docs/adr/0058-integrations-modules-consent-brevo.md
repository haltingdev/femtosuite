# 58. Integrations: optional modules, marketing consent, Brevo sync

- Status: accepted
- Date: 2026-12-22
- Plan: [integrations.md](../plans/integrations.md); decisions G1–G10
- Extends: [ADR 32](0032-email-tickets.md) (sealed credentials), [ADR 51](0051-org-settings-and-app-settings.md)
- Note: tested against a stand-in for Brevo only; the test with a real
  account is open and may change details of the sync.

## Context

The suite should connect to good tools instead of rebuilding them. The
first two are each person's own meeting link (Zoom, Teams, Google Meet)
and Brevo for newsletters. Brevo raises three questions that later
integrations will ask again: where the code and credentials live, who
may be mailed at all, and how two systems stay in step without mailing
someone who opted out. The CRM had no field for marketing consent.

## Decision

**Switch and overview**

- Every integration is off until an admin switches it on under
  `/admin/integrations` in tiny-auth. The list of integrations is code
  in `tiny_core::integrations`; apps learn the switch with the org
  settings, at most a minute later.
- The app that uses an integration keeps its setup, credentials and
  data. For the overview it reports only a state (`off`, `setup`, `on`,
  `attention`) at `GET /api/v1/integrations/{id}`.
- The meeting link is a user preference (`https` only) that travels
  with the session.

**Modules**

- An integration with a setup page is a module compiled into its app,
  behind the `Integration` trait in tiny-crm: settings link, routes,
  health, startup check, background job. It holds its own
  configuration, and the app knows only the list of modules.
- Migrations, templates and messages stay with the app's.

**Marketing consent**

- A status (unknown, agreed, unsubscribed) with date, source and who
  entered it, plus an append-only history. It is for an address: all
  contacts with the same email share it.
- "Agreed" needs an address and a source. After an unsubscribe only a
  signed-in person can record a new consent, never an import, another
  app or an integration.

**Brevo sync**

- A person connects the account, picks a list and fields, sees a preview
  and confirms. The confirmation is for that state of the setup; another
  list, other fields or another account needs a new one.
- A job every 10 minutes reads unsubscribes first, then writes. It
  polls; there is no webhook. Runs are claimed in the database, and
  every step can be repeated, so two processes are safe.
- An unsubscribe always wins. All contacts are read once a day, because
  Brevo doesn't say whether an unsubscribe counts as a change, and each
  person is looked up right before a write.
- The CRM never lifts a block in Brevo and never changes the address of
  a contact there, since both could subscribe someone again. A new
  address becomes a new contact; the old one comes off the list.
- Deleted contacts and withdrawn consent come off the list; the contact
  itself stays in Brevo, with its record of the unsubscribe.
- Only the email address and the mapped fields leave the CRM.
- Problems only a person can solve pause the sync and show "needs
  attention"; anything else is tried again with growing pauses.

## Considered

- **Plugins loaded at runtime (WASM, dynamic libraries)**: need a stable
  interface, permissions and storage of their own, and pay off only
  when others write them. A backlog item.
- **Leaving modules out at build time**: more variants to test, and a
  module that is off does nothing anyway.
- **A crate per integration**: Brevo needs the CRM's contacts and
  consent, and the CRM has to list Brevo; a circular dependency.
- **A shared sync engine now**: with one sync its shape would be a
  guess. Claim, pauses and retries move out when a second one needs them.
- **Webhooks from Brevo**: don't reach instances that aren't public, and
  Brevo's docs describe no signature.
- **Brevo's bulk import for the first sync**: the docs don't say whether
  it subscribes people again.
- **A single overwritten consent field**: proves nothing.

## Consequences

- An unsubscribe in Brevo can take 10 minutes to reach the CRM, or a day
  if Brevo doesn't count it as a change. Brevo itself stops mailing at
  once.
- While the integration is off no unsubscribes are read; they arrive
  once it is on again, but not after a disconnect.
- Someone who agrees again in the CRM is not sent while Brevo blocks
  them; that is lifted only in Brevo.
- A contact deleted in Brevo still counts as sent and is added again
  only when it changes in the CRM.
- Deleting a CRM contact deletes its consent history. If the address is
  imported again later, the CRM no longer knows of the unsubscribe.
- The wording around consent and the processing agreement with Brevo
  need a legal check before this is advertised.
