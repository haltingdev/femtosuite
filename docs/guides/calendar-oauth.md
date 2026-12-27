# Connecting calendars at Google and Microsoft 365

People can show the hours of their calendar at Google or Microsoft as
busy in tiny-calendar (ADR 95). Every organization brings **its own OAuth
app**, as for [mailboxes](mailbox-oauth.md). One app per provider can
serve both if it has both redirect addresses and permissions.

Checked against the providers' documentation on 2026-12-27, not yet with
real accounts. If a step no longer matches the provider's console, follow
the provider's own documentation (links below).

## Before you start

1. Set `TINY_CALENDAR_SECRET_KEY` (`openssl rand -hex 32`) for
   tiny-calendar and restart it. Keep a copy outside the server.
2. In tiny-auth, open *Admin → Integrations* and switch on *Google
   Calendar* or *Microsoft 365 calendar*. "Set up" leads to the page that
   shows the redirect address and takes the client ID and secret.

The redirect address is `{TINY_CALENDAR_PUBLIC_URL}/outside/callback`.

## Google Workspace

1. In the Google Cloud console, use a project in your Workspace
   organization and enable the **Google Calendar API**.
2. OAuth consent screen: user type **Internal**.
3. Scopes: `https://www.googleapis.com/auth/calendar.freebusy`, `openid`,
   `email`.
4. Create an OAuth client ID, type **Web application**, with the redirect
   address.
5. Enter client ID and secret in tiny-calendar.

An app in the publishing status *Testing* loses its sign-ins after seven
days. Private `@gmail.com` accounts can't use an internal app; they can
connect with their secret address instead.

## Microsoft 365

1. In the Microsoft Entra admin center, register an app. Supported
   accounts: this organizational directory only. Redirect address:
   platform **Web**.
2. API permissions, Microsoft Graph, **delegated**: `Calendars.ReadBasic`,
   `offline_access`, `openid`, `email`. By default none of them needs an
   admin's consent.
3. Create a client secret and note when it expires.
4. Enter client ID, secret and the directory (tenant) ID in tiny-calendar.

## Troubleshooting

- **"Your sign-in with the provider is no longer valid"**: the person
  connects the calendar again.
- **"The provider doesn't accept your organisation's app"**: the secret
  has expired or is wrong, or the Calendar API isn't enabled.

## Sources

- Google: [Freebusy: query](https://developers.google.com/workspace/calendar/api/v3/reference/freebusy/query),
  [OAuth 2.0 and the expiry of refresh tokens](https://developers.google.com/identity/protocols/oauth2)
- Microsoft: [List calendarView](https://learn.microsoft.com/en-us/graph/api/user-list-calendarview?view=graph-rest-1.0),
  [Permissions reference](https://learn.microsoft.com/en-us/graph/permissions-reference)
