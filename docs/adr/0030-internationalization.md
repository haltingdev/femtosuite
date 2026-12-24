# 30. Internationalization: Fluent messages, per-user language, coded errors

- Status: accepted
- Date: 2026-12-19
- Amends: [ADR 4](0004-validation-in-contract-crates.md), [ADR 21](0021-explicit-dev-mode.md), [ADR 23](0023-sso-across-hostnames.md), [ADR 24](0024-caller-identity-roles-and-user-lifecycle.md)

## Context

The web UI and the sign-in mails were English only, money was shown
with a hard-coded `$`, and dates were in UTC. The first orgs work in
German. The plan, its eight steps and the review that followed are in
[`docs/plans/i18n.md`](../plans/i18n.md).

Machine interfaces stay English by rule: REST, MCP tools, JSON field
names, enum values in the database and API (`doing`, `paid`), log and
audit events.

## Decision

**Messages**
- [Fluent](https://projectfluent.org/) files, embedded at compile time:
  - each app has `locales/<lang>/<app>.ftl`;
  - tiny-ui has a shared `suite.ftl` for navigation, buttons, enum
    labels and shared error codes.
- Languages: English and German (`tiny_core::i18n::Locale`).
- Templates call a per-request translator, `tr`:
  - `tr.t("key")` and `tr.t_var(…)`;
  - `tr.t_enum("status", value)` for enum labels. Raw values stay
    English in CSS classes, form values, the API and the database.
- A missing key falls back to English, then to the key itself.

**Which language a request gets** (`resolve_locale`, first match wins):
1. **The `tiny_lang` cookie**: this browser's latest explicit choice.
   It is set on the suite's shared cookie domain (`TINY_COOKIE_DOMAIN`,
   ADR 23), so switching in one app switches all of them at once.
2. **The user's saved language** from tiny-auth. It travels with the
   session (ADR 24) and reaches handlers as the internal header
   `x-tiny-user-locale`, which the auth middleware sets and strips from
   client requests. It applies on devices without a cookie and picks
   the language of mails.
3. `Accept-Language`, q-value aware.
4. `TINY_DEFAULT_LOCALE`, else English.

**Language switch** (globe button in every app, served by tiny-ui):
- every entry is a small **POST** form to `/web/lang/{tag}`;
- the switch sets the shared cookie;
- for a signed-in user, it also saves the language in tiny-auth through
  `PUT /api/v1/me/locale`, using that browser's own session (no stack
  secret: users may only change their own setting);
- the session cookie is SameSite=Lax, so another site can't change a
  user's saved language;
- the return target must pass `is_safe_relative_path`, the suite's one
  redirect check;
- saving on tiny-auth's settings page writes the same cookie (and
  clearing the setting deletes it), so the page and the cookie never
  disagree.

**Time zone**: the user's saved setting (header `x-tiny-user-tz`), then
`TINY_TZ`, then `TINY_INVOICE_TZ`, then UTC. Invoice dates and number
years still follow the business calendar `TINY_INVOICE_TZ` (ADR 26).

**Formatting** (`tiny_core::fmt::Fmt`), built-in rules (no ICU):
- money as `1,234.56 EUR` / `1.234,56 EUR`, always with the ISO code;
- date-times shifted to the display time zone;
- plain dates never shifted;
- form inputs and API payloads stay neutral (ISO dates, plain
  decimals).

**Deal currency**: CRM deals carry an ISO 4217 currency. A create
without one gets the CRM server's `TINY_DEFAULT_CURRENCY` (else EUR),
filled in by the server.

**Validation errors are codes** (amends ADR 4):
- each contract crate's `validate()` returns `ValidationError
  { code, args }`;
- the code is the Fluent key;
- the web UI translates it;
- the REST API answers `400 {"error": "<English text>", "code": "<code>"}`;
- MCP tools return the English text.

**Mails** are written in the recipient's language: their saved setting,
else the request's language. For invites, the admin picks the language
(default: the admin's own). Counts use Fluent plurals ("1 minute" /
"15 minutes", "1 Stunde" / "72 Stunden").

**Guards** (tests in every crate):
- identical keys in every locale;
- every referenced key and every validation code resolves in every
  locale;
- no bare English text in templates;
- a **pseudo-locale** (`[!! … !!]` around every message) that renders
  real pages and fails on any unwrapped word. It is switched on with
  `TINY_PSEUDO_LOCALE=1` and only works together with `TINY_DEV=1`
  (amends ADR 21: dev tooling stays behind the one dev switch).

## Considered

- **A plain key → string table** (`rust-i18n`, YAML): easier, but weaker
  on plurals. Fluent handles plurals, German grammar and variables, and
  is readable for translators.
- **Full ICU** for formatting: built-in rules for `en` and `de`
  (separators, date order) cover the two languages.

## Consequences

- **A third language** needs:
  - `.ftl` files for every crate;
  - a `Locale` variant;
  - its formatting rules in `fmt`.

  The parity tests list every missing key.
- **Text that is still English**:
  - some service-level errors (e.g. on the settings page);
  - the dev toolbar and `nav.js`;
  - the orders sync report.

  They are tracked in the backlog.
- **Native date inputs** follow the browser's language, not the
  page's.
- **Changing the saved language takes effect in other apps only after
  their session cache expires** (up to 60 s, ADR 17). That's fine,
  because the cookie switches the UI at once; it only delays mails and
  other devices.
- **API clients that matched on error text** must switch to `code`.
  The English text is no longer a stable interface.
- **Production must set `TINY_COOKIE_DOMAIN` on every app**, not only
  tiny-auth. Otherwise the switch covers only the app it was used in
  (`deploy/compose.prod.yml` does this).
