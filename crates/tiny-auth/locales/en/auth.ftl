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
admin-sign-out-everywhere-confirm = Sign { $email } out everywhere? All sessions end, and connected devices have to be set up again.
admin-sign-out-everywhere-title = End all of this user's sessions and remove their devices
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
org-intro = The name, language, time zone and currency apply to the whole organisation. Everyone can still choose their own language and time zone in their settings.
org-from-env = Nothing saved here yet: these values come from the server's configuration.
org-display-name = Name
org-display-name-help = Shown next to each app's name and on the sign-in page, e.g. "Beispielverein e.V.".
org-default-locale = Language
org-default-locale-help = For people who haven't chosen one and whose browser doesn't name one.
org-time-zone = Time zone
org-time-zone-help = For dates of people without their own time zone, and for invoices and statements.
org-currency = Currency
org-currency-help = For new invoices and other amounts, as three letters (EUR, CHF).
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
settings-section-apps = Settings of the apps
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
integration-name-google_calendar = Google Calendar
integration-about-google_calendar = People can connect their calendar at Google. The suite's calendar then shows when they are busy there, but not with what. It is set up in the calendar.
integration-name-microsoft_calendar = Microsoft 365 calendar
integration-about-microsoft_calendar = People can connect their calendar at Microsoft. The suite's calendar then shows when they are busy there, but not with what. It is set up in the calendar.
integration-name-receipt_reading = Reading receipts automatically
integration-about-receipt_reading = A provider such as Mistral reads photographed receipts and PDF invoices and suggests the details in the bookkeeping app. For this, pictures of the receipts go to the provider, with a key of your own and within limits you set. It is set up in the bookkeeping app.
settings-meeting-url = Your meeting link
settings-meeting-url-hint = Your personal link at Zoom, Teams or Google Meet. The CRM opens it when you call and can send it to contacts. Leave empty for none.
meeting-url-invalid = That is not a complete link. It has to start with https://, for example https://zoom.us/j/123456789.
meeting-url-too-long = The link can have at most { $max } characters.

# Devices (ADR 83)
settings-section-devices = Devices
devices-intro = These programs on your devices may work with your account without you signing in each time. Each one has a password of its own, so you can remove a device you no longer use or have lost and the others keep working.
devices-none = No device is connected yet. A sync program such as DriveCraft appears here once you have allowed it to connect, and a phone once you connect it in tiny calendar under “All calendars”.
devices-column-name = Device
devices-column-purpose = Access to
devices-column-added = Added
devices-column-used = Last used
devices-column-action = Action
device-purpose-files = Files
device-purpose-calendar = Calendar
device-never-used = not yet
device-remove = Remove
device-remove-named = Remove { $name }
device-remove-confirm-files = Remove { $name }? It stops syncing within a minute and has to be connected again before it can continue. The files it already copied stay on that computer.
device-remove-confirm-calendar = Remove { $name }? Its password stops working within a minute, and the program gets no more events. Everything stays as it is in the calendar itself.
device-removed = The device was removed and loses its access within a minute.
device-not-found = This device is no longer in your list, so there was nothing to remove.
device-title = Connect a device
device-heading = Let { $name } connect?
device-allows-files = The program will be able to read, change and delete every file and folder that you can see in tiny files, and it gets no access to the other apps.
device-account = It will act in your name, as { $email }.
device-warning = Only allow this if you started the connection yourself a moment ago, in a program on your own computer. If somebody sent you a link to this page, decline, because otherwise they could read your files.
device-name = Name of the device
device-name-hint = You will find the device under this name in your settings, so it helps to mention the computer as well.
device-name-required = The device needs a name so that you can recognise it in your list later.
devices-too-many = You can't connect more than { $max } devices. Please remove one that you no longer use first.
device-allow = Allow
device-deny = Decline
device-request-gone = This request has expired or has already been answered. Please start the connection again in the program on your computer.
device-not-for-guests = Connecting a program is not possible with a guest account. Please ask an admin if you need it.
device-approved-title = The device is connected
device-approved = The program continues by itself now, so you can close this window and return to it. You can remove its access in your settings at any time.
device-to-list = Show my devices
device-throttled = There were too many attempts from this address. Please wait a few minutes and try again.

# Which apps the org uses (ADR 97)
apps-title = Apps
apps-intro = Here you decide which apps your organisation uses. An app that is switched off disappears for everyone from the app picker, the search and the other apps, but keeps its data. Some apps have areas that can be switched off by themselves as well, and these are listed indented below their app. It can take a minute until a change has arrived everywhere.
apps-column-name = App
apps-not-running = doesn't answer
apps-cancel = Cancel
apps-switched-on = The app is switched on, and everything in it is back. It can take a minute until it shows up everywhere.
apps-switched-off = The app is switched off, and its data is kept. It can take a minute until it has disappeared everywhere.
apps-area-switched-on = The area is switched on, and everything in it is back. It can take a minute until it shows up everywhere.
apps-area-switched-off = The area is switched off, and its data is kept. It can take a minute until it has disappeared everywhere.
apps-off-heading = Switch off { $name }?
apps-on-heading = Switch on { $name }?
apps-off-along = Along with { $name }, what can't work without it is switched off as well: { $apps }.
apps-on-along = Along with { $name }, what it needs to work is switched on as well: { $apps }.
apps-off-stays = Nothing is deleted, and you can switch the app on again at any time. Trash and retention periods keep running, though, even while nobody can look inside.
apps-area-off-stays = Nothing is deleted, and you can switch the area on again at any time.
apps-switch-off-together = Switch off together
apps-switch-on-together = Switch on together
app-needs-others = This app only works together with others that are switched off at the moment: { $apps }.
app-needed-by-others = Other apps can't work without this one and would have to be switched off as well: { $apps }.
app-about-crm = Contacts, companies, deals and tickets, and the mailboxes that other apps send their mail from as well.
app-about-crm-deals = Sales opportunities with their value and how far they have come.
app-about-crm-tickets = Requests from customers, along with the inbox where new mail waits, and the categories.
app-about-projects = The team's projects and tasks.
app-about-orders = Quotes, invoices, payments and orders from shops.
app-about-orders-sources = Orders from shops and other sources that can be turned into invoices.
app-about-orders-quotes = Write quotes, send them, and turn them into an invoice once they are accepted.
app-about-orders-recurring = Invoices that repeat at fixed intervals and are prepared as drafts.
app-about-orders-bank = Import bank statements and match payments with open invoices.
app-about-wiki = Shared knowledge on pages that link to each other and to other records of the suite.
app-about-files = Documents in folders, and the attachments of contacts, tasks, invoices and other records.
app-about-time = Working hours, absences and monthly statements.
app-about-time-pay = Salaries and hourly rates, overtime, and closing each month.
app-about-time-roster = Planning and publishing shifts, for teams that work by a roster.
app-about-mail = Check mail domains and manage the team's email addresses.
app-about-calendar = Appointments, invitations, and pages where others can book a time.
app-about-calendar-booking = Pages where people without an account book a free time.
app-about-books = Collect receipts, check them and hand them over to the tax adviser.
app-about-books-bank = Match outgoing payments from imported bank statements with their receipts.
app-about-books-billing = Put receipts on the invoices of the customers they were bought for.
app-loss-crm = The CRM disappears for everyone, and no mail is fetched from the mailboxes while it is off. It stays with the provider and arrives all at once after switching on. Replies that are already written still go out. Without the CRM, the calendar can't send invitations or confirmations to people outside.
app-loss-crm-deals = Deals disappear for everyone from the CRM and the search. Quotes, tasks and events still know in the background which deal they belong to but no longer show it, and an accepted quote no longer sets its deal to “won”.
app-loss-crm-tickets = Tickets and the inbox disappear for everyone, and no mail is fetched from the mailboxes while the area is off. It stays with the provider and arrives all at once after switching on. Invoices and invitations still go out from the mailboxes, and so do replies that are already written. When someone answers an invitation by mail instead of through the link in it, their answer doesn't show up on the event during this time.
app-loss-projects = Projects and tasks disappear for everyone, including the due tasks in the calendar. New hours can only be booked without a project, and hours that are already on projects can't be billed until the app is switched on again.
app-loss-orders = Quotes, invoices and orders disappear for everyone. Recurring invoices aren't prepared during this time and are made up for as drafts after switching on. Shops can't deliver orders.
app-loss-orders-sources = Orders and their sources disappear for everyone, and shops can't deliver orders during this time. Invoices that were made from an order stay as they are and only stop showing which one it was.
app-loss-orders-quotes = Quotes disappear for everyone, including from the deals in the CRM. Invoices that were made from a quote stay as they are.
app-loss-orders-recurring = No recurring invoices are prepared during this time. After switching on, drafts are made for the periods that were left out, and you can check them before they are sent.
app-loss-orders-bank = Bank statements can no longer be imported. You can still record payments by hand on the invoice, and what has been matched already stays recorded.
app-loss-wiki = The wiki disappears for everyone, and pages you have shared with people outside through a link can't be reached any more either.
app-loss-files = All files disappear from the suite, including the attachments of contacts, tasks and invoices. Computers that keep a folder in sync hold on to their files and carry on as soon as the app is switched on again.
app-loss-time = Time tracking disappears for everyone. Hours can't be billed, the calendar shows neither absences nor public holidays, and booking pages no longer know who is on leave.
app-loss-time-pay = Salaries, overtime and monthly statements disappear for everyone, including payroll. Working hours and absences stay, and the working days and the state that are stored for a person still apply to vacation and public holidays. Closed months stay locked and can only be reopened after switching on.
app-loss-time-roster = The roster disappears for everyone, and no more emails go out about new or changed shifts. Working hours and absences stay as they are.
app-loss-mail = The pages for domains and addresses disappear, and the domains are no longer checked. The addresses themselves keep working as before.
app-loss-calendar = The calendar disappears for everyone, and booking pages, invitation pages and subscribed calendars can't be reached any more. Reminders aren't sent. Phones and computers keep the events they already have.
app-loss-calendar-booking = Nobody can reach the booking pages any more, not even through links you have already handed out. Booked appointments stay in the calendar, and whoever booked one still reaches it through the link in the confirmation.
app-loss-books = The receipts disappear for everyone, including the tax adviser.
app-loss-books-bank = Outgoing payments are no longer taken over from Tiny Orders, and the list of payments without a receipt can no longer be seen. You can still record payments by hand on the receipt, and what has been matched already stays recorded.
app-loss-books-billing = Receipts can no longer be put on a customer's invoice, and their pages no longer show whether they have been billed on. What is on an invoice or a draft already stays there.
command-admin-apps = Switch apps on and off
command-admin-apps-keywords = apps, modules, areas, switch on, switch off, hide

# Apps on the home screen (ADR 105)
settings-section-phone = On your phone
phone-intro = Every app can have an icon of its own on your phone’s home screen, and it then opens without the browser’s bars. Open the app you want to have there on your phone first, because the icon always belongs to the page that is open at that moment. The first time you open it through the icon, you may have to sign in once more.
phone-iphone = iPhone and iPad
phone-iphone-text = Open the app in Safari, tap “Share” and choose “Add to Home Screen” from the list. In newer versions “Share” is behind the three dots next to the address. If your iPhone asks whether to open the page as a web app, leave that switched on, because otherwise the icon only opens Safari.
phone-android = Android
phone-android-text = Open the app in Chrome, tap the three dots at the top right and choose “Add to Home screen” or “Install app”, depending on what your phone offers. Other browsers usually have a similar entry in their menu.
