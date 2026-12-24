# Connecting a Google or Microsoft 365 mailbox (OAuth2)

tiny-crm reads a support mailbox over IMAP and sends replies over SMTP
(ADR 32). Google and Microsoft 365 mailboxes log in with OAuth2
(XOAUTH2) instead of a password. Every organization brings **its own
OAuth app**: there is no shared tiny app, so no third party sits between
your mailbox and your CRM.

Checked on 2026-12-19. Provider policies change. If a step here no
longer matches the provider's console, follow the provider's own
documentation (links below).

## What tiny-crm needs

| Field in *Mailboxes → Add mailbox* | Where it comes from |
| --- | --- |
| Login | `Google (OAuth2)` or `Microsoft 365 (OAuth2)` |
| Client ID / Client secret | your OAuth app (below) |
| Tenant (Microsoft only) | your directory (tenant) ID, or leave empty for `organizations` |
| Server fields | leave empty: the provider's IMAP/SMTP servers are filled in |

The **redirect URI** to register is shown on the Mailboxes page:
`{TINY_CRM_PUBLIC_URL}/mailboxes/oauth/callback`. Set
`TINY_CRM_PUBLIC_URL` to the URL admins use to open the CRM, e.g.
`https://crm.example.com`. A mismatch is the most common cause of
"The provider refused the sign-in".

Then click **Connect**, sign in as the mailbox account and agree to
the consent screen. The CRM stores only the refresh token, encrypted
with `TINY_CRM_SECRET_KEY`. If the token is revoked or expires, the
mailbox shows "login failed" and stops polling until an admin clicks
**Reconnect**.

## Google Workspace

1. In the Google Cloud console, create a project (or use one) in
   **your Workspace organization**.
2. *APIs & Services → OAuth consent screen*: user type **Internal**.
   An internal app can only be used by accounts of your own Workspace,
   which is exactly the support mailbox case.
3. Scopes: `https://mail.google.com/`, `openid`, `email`. IMAP and SMTP
   need the full `https://mail.google.com/` scope. Google treats it as
   a *restricted* scope.
4. *Credentials → Create credentials → OAuth client ID*, type **Web
   application**, and add the redirect URI from above.
5. Copy the client ID and secret into the mailbox form.
6. Check that IMAP is allowed for the mailbox's users in the Workspace
   admin console (*Apps → Google Workspace → Gmail → End user access*).

Restricted scopes normally require Google's verification, and possibly
a third-party security assessment (CASA), for apps used outside your
organization. Google's FAQ points internal apps to the *Internal* user
type. Confirm in the consent screen that no verification is requested
for your internal app before you rely on it. A private `@gmail.com`
account cannot use an internal app; tiny-crm targets Workspace
mailboxes.

## Microsoft 365 (Exchange Online)

1. In the Microsoft Entra admin center: *App registrations → New
   registration*. Supported account types: **this organizational
   directory only**. Redirect URI: platform **Web**, the URI from
   above.
2. *Certificates & secrets → New client secret*. Copy the **value**
   (not the ID) into the mailbox form. Note its expiry date: when the
   secret expires, the mailbox needs a new secret and a Reconnect.
3. *API permissions → Add a permission*, **delegated**:
   `IMAP.AccessAsUser.All` and `SMTP.Send`, plus `offline_access`,
   `openid`, `email`. The Entra portal lists the mail permissions
   under *Microsoft Graph*; tiny-crm requests them for the Exchange
   resource (`https://outlook.office.com/IMAP.AccessAsUser.All`,
   `https://outlook.office.com/SMTP.Send`), as Microsoft's IMAP/SMTP
   OAuth docs describe. Grant admin consent for your organization.
4. Put the **Directory (tenant) ID** in the Tenant field (or leave it
   empty to use `organizations`).
5. SMTP AUTH must be enabled for the mailbox. In Exchange Online
   PowerShell:
   `Set-CASMailbox -Identity support@example.com -SmtpClientAuthenticationDisabled $false`.
   IMAP must not be disabled for it either (`-ImapEnabled $true`).

Microsoft is retiring Basic authentication (passwords) for SMTP AUTH in
Exchange Online. The timeline was revised in January 2026. Plan for
OAuth2 on Microsoft 365 mailboxes rather than the password login.

## Troubleshooting

- **"The sign-in link expired or was already used"**: the sign-in has
  to finish within 10 minutes, by the same admin who clicked Connect.
- **"The provider refused the sign-in"**: wrong client secret, a
  redirect URI that doesn't match exactly, or missing admin consent.
- **"login failed" on the mailbox later**: the refresh token was
  revoked (password change, admin revocation, Google's token limits)
  or the client secret expired. Click **Reconnect**.
- **Test connection** on the Mailboxes page checks IMAP and SMTP
  separately and shows the server's answer.

## Sources

- Google Cloud: [OAuth verification FAQ](https://support.google.com/cloud/answer/13463817)
  (IMAP/SMTP need `https://mail.google.com/`, a restricted scope; internal apps)
- Google: [XOAUTH2 for IMAP and SMTP](https://developers.google.com/gmail/xoauth_migration)
- Google: [Gmail scopes](https://developers.google.com/gmail/api/auth/scopes)
- Microsoft Exchange Team: [Updated SMTP AUTH Basic authentication deprecation timeline](https://techcommunity.microsoft.com/blog/Exchange/updated-exchange-online-smtp-auth-basic-authentication-deprecation-timeline/4489835)
- Microsoft Learn: *Authenticate an IMAP, POP or SMTP connection using OAuth*
