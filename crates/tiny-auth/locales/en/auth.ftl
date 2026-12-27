# tiny-auth messages (i18n plan, decision 2: locales/<lang>/<app>.ftl).
# Shared chrome (skip link, pickers, language switch, buttons, enum
# labels) comes from tiny-ui's suite.ftl.

# Shared field labels
field-email = Email
field-name = Name

# Login page
login-title = Sign in
login-heading = Sign in
login-submit = Email me a sign-in link
login-sent-notice = If that email has an account, a sign-in link is on its way.
login-code-intro = The link in the mail to { $email } signs you in. Or enter the code from it here.
login-other-email = Use another address
login-code-label = 6-digit code
login-code-hint = On macOS and iOS this code can be filled in automatically from the mail.
login-code-submit = Sign in with code

# Dev-mode mail display (login + admin)
dev-notice = Dev mode — no SMTP configured, mail shown here instead:
dev-code-label = Code:

# Redeem page (magic-link landing)
redeem-continue = Continue to sign in to your workspace.
redeem-submit = Sign in

# Admin page
admin-title = Admin
admin-users = Users
admin-sign-out = Sign out
admin-signed-in-as = Signed in as {$email}
admin-invite-teammate = Invite teammate
admin-invite-heading = Invite a teammate
admin-invite-hint = They'll get an email with a link and a code to create their account. Accounts are invite-only.
admin-optional = (optional)
admin-invite-submit = Send invite
admin-invite-role = Role
admin-invite-role-hint = A guest sees only what is shared with their groups.
admin-table-role = Role
admin-sign-out-everywhere = Sign out everywhere
admin-sign-out-everywhere-title = End all of this user's sessions
admin-remove-user = Remove user
admin-remove-user-aria = Remove {$email}
admin-remove-confirm = Remove {$email}? They lose access to every app.
admin-invite-sent = Invite sent to {$email}.
admin-invite-dev-notice = Invite created for {$email} (dev mode — mail shown below).
admin-done-role-updated = Role updated.
admin-done-signed-out = Signed out everywhere.
admin-done-removed = User removed.

# Settings page (i18n step 3)
settings-title = Settings
settings-section-personal = Personal
settings-language = Language
settings-language-default = Browser / server default
settings-timezone = Time zone
settings-timezone-hint = IANA name, e.g. Europe/Berlin. Leave empty for the server default.
settings-save = Save
settings-saved = Settings saved. Apps apply the change within a minute.

## Validation error codes (i18n plan step 5; ftl key == error code)
redeem-input-required = Provide either a token or an email + code pair
role-invalid = Role must be one of: { $allowed }

## Mail strings (i18n plan step 6; rendered in the recipient's locale)
mail-signin-subject = Your sign-in link
mail-invite-subject = You're invited to the team
# $name is empty or a leading space + the recipient's name
mail-greeting = Hi{ $name },
mail-signin-intro = Sign in to your workspace:
mail-code-line = Or enter this 6-digit code: { $code }
mail-expiry-line = The link and code expire in { $expiry } and can be used once.
mail-expiry-minutes = { $count ->
    [one] { $count } minute
   *[other] { $count } minutes
}
mail-expiry-hours = { $count ->
    [one] { $count } hour
   *[other] { $count } hours
}

## Invite form + locale validation (step 6)
admin-invite-locale = Invitation mail language
locale-invalid = { $value } is not a supported language

## Groups and capabilities (plan permissions.md)
admin-tabs-label = Administration
admin-role-of = Role of { $email }
admin-role-save = Save
groups-title = Groups
groups-intro = Groups bundle people. Give a group capabilities (for example deleting files), and limit folders, pages or mailboxes to groups. Guests see only what is shared with their groups.
groups-empty = No groups yet.
groups-members = Members
groups-capabilities = Capabilities
groups-capabilities-hint = Admins have all of them. Without a grant, only admins may do these things.
groups-new = New group
groups-new-placeholder = e.g. Accounting
groups-create = Create group
groups-back = All groups
groups-rename = Rename
groups-delete = Delete group
groups-delete-confirm = Delete the group "{ $name }"? Its members keep their accounts; what was shared only with this group is then visible to admins only.
groups-save = Save members and capabilities
groups-done-created = Group created. Add members and capabilities below.
groups-done-saved = Saved. It applies in every app within a minute.
groups-done-renamed = Group renamed.
groups-done-deleted = Group deleted.
group-name-required = Please give the group a name.
group-name-too-long = The name can be at most { $max } characters long.
group-name-taken = There is already a group called "{ $name }".
group-member-unknown = User { $id } does not exist.
capability-unknown = Unknown capability: { $key }
settings-no-access = As a guest you only see what has been shared with your groups. That app has nothing for you yet.
settings-your-role = Your access:
settings-your-groups = groups:

## Service errors shown on pages (codes, ADR 30)
error-unknown = Something went wrong. Try again, or ask an admin.
redirect-invalid = That return address is not part of this workspace.
code-attempts-exceeded = Too many wrong codes. Use the link from the mail, or try again later.
link-invalid = This link or code is invalid or has expired. Request a new one.
account-missing = There is no account for this email address.
time-zone-invalid = { $value } is not a known time zone. Use a name like Europe/Berlin.
last-admin = The workspace needs at least one admin. Make someone else an admin first.
invite-email-invalid = That is not a valid email address.
invite-user-exists = There is already an account with this email address.
link-requests-throttled = Too many sign-in links were requested from your network. Wait a few minutes and try again.

# Slash commands in the search bar (ADR 48)
command-settings = Your settings
command-settings-keywords = settings, account, profile, language, time zone
command-admin-users = Users and invites
command-admin-users-keywords = users, invite, admin, people
command-admin-groups = Groups and permissions
command-admin-groups-keywords = groups, permissions, capabilities

# Organisation (plan settings.md, step 2)
admin-organization = Organisation
org-intro = Name, language, time zone and currency for the whole organisation. Everyone can still choose their own language and time zone in their settings.
org-from-env = Nothing saved here yet: these values come from the server's configuration.
org-display-name = Name
org-display-name-help = Shown next to each app's name and on the sign-in page, e.g. "Beispielverein e.V.".
org-default-locale = Language
org-default-locale-help = For people who haven't chosen one and whose browser doesn't name one.
org-time-zone = Time zone
org-time-zone-help = For dates of people without their own time zone, and for invoices and statements.
org-currency = Currency
org-currency-help = For new deals and invoices, as three letters (EUR, CHF).
org-save = Save
org-saved = Organisation settings saved.
org-logo = Logo
org-logo-none = No logo yet.
org-logo-current = Current logo
org-logo-file = Image file
org-logo-help = PNG or SVG, at most 256 KB. It appears small in every app's bar, so a simple, square mark works best.
org-logo-upload = Upload logo
org-logo-remove = Remove logo
org-logo-saved = Logo saved.
org-logo-removed = Logo removed.
org-name-too-long = The name can be at most { $max } characters long.
org-time-zone-required = Enter a time zone, like Europe/Berlin.
org-currency-invalid = { $value } is not a currency code. Use three letters, like EUR.
logo-empty = Choose an image file.
logo-type = The logo must be a PNG or SVG file.
logo-too-large = The logo can be at most { $max } KB.
logo-svg-unsafe = This SVG contains scripts or links to other files. Export it again as a plain SVG, or use a PNG.

# Settings overview (plan settings.md, step 5)
settings-section-organisation = Organisation
settings-section-apps = Apps
settings-org-unnamed = No name yet
settings-org-change = Change
settings-app-read-only = view only

# Integrations (plan integrations.md)
integrations-title = Integrations
integrations-intro = Connections to other tools. Each one is optional and off at first. Other apps pick up a change within a minute.
integrations-column-name = Integration
integrations-column-status = Status
integrations-column-action = Action
integrations-on = on
integrations-off = off
integrations-switch-on = Switch on
integrations-switch-off = Switch off
integrations-switch-on-named = Switch on { $name }
integrations-switch-off-named = Switch off { $name }
integrations-switched-on = Integration switched on.
integrations-switched-off = Integration switched off. What people entered for it stays stored.
integrations-attention = needs attention
integrations-setup-open = setup not finished
integrations-set-up = Set up
integrations-set-up-named = Set up { $name }
integration-name-brevo = Brevo (newsletters)
integration-about-brevo = Contacts who agreed to marketing go to a list in your Brevo account. Unsubscribes come back to the CRM. Set up in the CRM.
integration-name-meeting_links = Meeting links (Zoom, Teams, Google Meet)
integration-about-meeting_links = Each person enters their own link in their settings. On contacts in the CRM, a button opens the link or sends it by email.
settings-meeting-url = Your meeting link
settings-meeting-url-hint = Your personal link at Zoom, Teams or Google Meet. The CRM opens it when you call and can send it to contacts. Leave empty for none.
meeting-url-invalid = That is not a complete link. It has to start with https://, for example https://zoom.us/j/123456789.
meeting-url-too-long = The link can have at most { $max } characters.

# Passwords for programs (ADR 84)
settings-section-devices = Connected devices
settings-devices-intro = These programs sign in with a password of their own, which opens nothing but your calendar. If you have lost a device or no longer use it, remove it here.
device-created = Connected on { $date }.
device-used = Last used on { $date }.
device-unused = Not used yet.
device-remove = Remove
device-remove-named = Remove “{ $name }”
device-remove-confirm = Remove “{ $name }”? Its password stops working within a minute, and the program gets no more events.
device-name-invalid = Please give the device a name of at most { $max } characters.
app-password-scope-invalid = An app password has to be for one of these: { $allowed }.
app-passwords-too-many = You can't connect more than { $max } devices. Please remove one that you no longer use first.
