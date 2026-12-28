# tiny-crm messages (i18n plan, decision 2: locales/<lang>/<app>.ftl).
# Shared chrome (skip link, pickers, buttons, enum labels) comes from
# tiny-ui's suite.ftl; raw enum values stay English in CSS classes,
# form values, the API and the database — only displayed labels are
# translated (via tr.t_enum).

# Navbar
nav-contacts = Contacts
nav-companies = Companies
nav-deals = Deals
nav-tickets = Tickets

# Shared field labels and table column headers
field-name = Name
field-company = Company
field-email = Email
field-phone = Phone
field-contact = Contact
field-status = Status
field-subject = Subject
field-title = Title
field-value = Value
field-currency = Currency
field-stage = Stage
field-notes = Notes
field-priority = Priority
field-project = Project
field-task = Task
field-ordered = Ordered
field-total = Total
field-invoice = Invoice
field-amount = Amount
field-due = Due

# Common chrome

# Dashboard
dashboard-title = Dashboard
dashboard-heading = Dashboard
dashboard-stat-contacts = Contacts
dashboard-stat-companies = Companies
dashboard-stat-deals = Deals
dashboard-stat-open-pipeline = Open pipeline
dashboard-stat-open-tickets = Open tickets
dashboard-stat-pending-tickets = Pending tickets
dashboard-recent-tickets = Recent tickets
dashboard-create-first = Create the first one

# Contacts page
contacts-title = Contacts
contacts-heading = Contacts
contacts-all = All contacts
contacts-empty = No contacts yet.
contact-add = Add contact

# Contact detail
contact-back-all = all contacts
contact-since = since {$date}
contact-no-tickets = No tickets for this contact.
contact-linked-tasks = Linked tasks
contact-source-projects = from tiny-projects
contact-no-linked = No linked tasks.
contact-buying-history = Buying history
contact-source-orders = from tiny-orders
contact-no-history = No orders or invoices yet.
contact-no-invoices = No invoices yet.
contact-delete-confirm = Delete this contact?

# Companies page
companies-title = Companies
companies-heading = Companies
companies-all = All companies
companies-none-match = No companies match this filter.
companies-empty = No companies yet.
company-add = Add company
company-delete-confirm = Delete this company?
company-back-all = all companies
company-no-contacts = No contacts at this company yet.
company-no-tickets = No tickets from this company’s contacts.
company-no-deals = No deals with this company’s contacts.

# Deals page
deals-title = Deals
deals-heading = Deals
deals-all = All deals
deals-empty = No deals yet.
deals-none-match = No deal matches this filter.
deal-add = Add deal
deal-delete-confirm = Delete this deal?

# Tickets page
tickets-title = Tickets
tickets-heading = Support tickets
tickets-all = All tickets
tickets-empty = No tickets yet.
tickets-none-match = No ticket matches this filter.
ticket-open = Open ticket

# Ticket detail
ticket-back-all = all tickets
ticket-heading = Ticket #{$id}
ticket-opened = opened {$date}
ticket-delete-confirm = Delete this ticket?
# $status is the status value (open, pending, closed), not its label,
# so the whole phrase can be in sentence case.
ticket-mark-status = { $status ->
    [open] Mark as open
    [pending] Mark as pending
   *[closed] Mark as closed
}
ticket-conversation = Conversation
ticket-jump-reply = Reply
ticket-jump-note = Write a note
ticket-reply-placeholder = Write a reply to the customer
ticket-note-placeholder = Write an internal note
ticket-send-reply = Send reply
message-delete-confirm = Delete this message?

# Form headings and select options (built in Rust with tr)
contact-new-heading = New contact
contact-edit-heading = Edit contact #{$id}
company-new-heading = New company
company-edit-heading = Edit company #{$id}
deal-new-heading = New deal
deal-edit-heading = Edit deal #{$id}
ticket-new-heading = New ticket
ticket-edit-heading = Edit ticket #{$id}
option-no-contact = no contact
option-no-company = no company

# Message direction labels (MessageView)
direction-customer = customer
direction-you = you

# Validation error codes (i18n plan step 5; ftl key == error code).
# Shared codes (name-required, title-required, email-invalid,
# status-invalid, amount-invalid) live in tiny-ui's suite.ftl.
subject-required = Subject must not be empty
body-required = Body must not be empty
stage-invalid = Stage must be one of: { $allowed }
currency-invalid = Currency must be a 3-letter ISO 4217 code, e.g. EUR or USD (got { $value })
ids-invalid = Ids must be a comma-separated list of integers, e.g. ?ids=1,2,3
emails-limit = At most { $max } emails per lookup
linked-task-exactly-one = Provide exactly one of contact_id or deal_id
linked-task-required = Provide contact_id or deal_id
direction-invalid = Direction must be one of: { $allowed }

# Mail tickets (email-tickets plan)
field-requester = From
field-mailbox = Mailbox
ticket-no-subject = (no subject)
message-show-quoted = Show quoted text
message-download-raw = Original mail (.eml)
message-attachments-not-imported = { $count ->
    [one] 1 attachment (not imported yet)
   *[other] { $count } attachments (not imported yet)
}
message-retry = Retry sending
delivery-queued = Queued
delivery-sent = Sent
delivery-failed = Failed
dev-mail-title = Simulate inbound mail
dev-mail-into = Into { $mailbox }
dev-mail-hint = Dev mode only: the mail goes through the same pipeline as fetched mail (noise filter, threading, contacts).
dev-mail-reply-to = Reply to
dev-mail-new-ticket = new mail (no ticket)
dev-mail-body = Text
dev-mail-submit = Deliver mail

# Mailboxes (admin, email-tickets plan step 3)
nav-mailboxes = Mailboxes
mailboxes-heading = Mailboxes
mailboxes-intro = Mail to these addresses becomes tickets; replies from a ticket go out through the same mailbox. Passwords and tokens are stored encrypted and are never shown again.
mailboxes-no-key = TINY_CRM_SECRET_KEY is not set: mailbox passwords and tokens cannot be saved until it is.
mailboxes-all = All mailboxes
mailboxes-intro-sending = The apps of the suite send their mail from these mailboxes, for example invoices and invitations. Nothing is fetched from them while your organisation doesn't use tickets. Passwords and tokens are stored encrypted and are never shown again.
mailboxes-empty-sending = No mailboxes yet. Add one so that the apps of the suite can send mail from it.
mailboxes-empty = No mailboxes yet. Add one to turn incoming mail into tickets.
mailboxes-redirect-uri = OAuth redirect URI for your Google or Microsoft app:
mailbox-add = Add mailbox
mailbox-edit-heading = Edit { $name }
mailbox-edit-action = Edit mailbox
mailbox-delete-action = Delete mailbox
mailbox-delete-confirm = Delete the mailbox { $name }? Its tickets stay.
mailbox-enabled = enabled
mailbox-disabled = disabled
mailbox-needs-reconnect = login failed
mailbox-daily-limit = daily limit reached
mailbox-daily-limit-reached = This mailbox has reached its daily limit for incoming mail. Nothing more is fetched until tomorrow (UTC); the mail stays on the server and comes in then.
mailbox-connect = Connect
mailbox-reconnect = Reconnect
mailbox-test = Test connection
mailbox-test-ok = OK
mailbox-test-messages = { $count ->
    [one] 1 message in the folder
   *[other] { $count } messages in the folder
}
mailbox-fetch-now = Fetch now
mailbox-no-server = No server set yet
mailbox-oauth-account = signed in as { $account }
mailbox-oauth-not-connected = not connected
mailbox-last-polled = last fetched { $time }
mailbox-last-error = Last error:
mailbox-saved = Mailbox saved.
mailbox-deleted = Mailbox deleted.
mailbox-connected = Mailbox connected.
mailbox-fetched = Fetched: { $created } new tickets, { $appended } replies, { $queued } waiting in the inbox, { $dropped } skipped.
mailbox-name-placeholder = Support
field-mailbox-address = Address
field-mailbox-auth = Login
mailbox-auth-help = With Google or Microsoft, leave the server fields empty to use the provider's servers.
mailbox-auth-password = Password (IMAP/SMTP)
mailbox-auth-oauth_google = Google (OAuth2)
mailbox-auth-oauth_microsoft = Microsoft 365 (OAuth2)
mailbox-oauth-legend = OAuth app (Google or Microsoft only)
mailbox-oauth-help = Create the app in your own Google Cloud or Entra tenant (see the setup guide) and register this redirect URI:
field-oauth-client-id = Client ID
field-oauth-client-secret = Client secret
field-oauth-tenant = Tenant (Microsoft)
mailbox-imap-legend = Incoming (IMAP)
mailbox-smtp-legend = Outgoing (SMTP)
mailbox-step-basics = Mailbox
mailbox-step-oauth = OAuth app
mailbox-step-imap = Incoming
mailbox-step-smtp = Outgoing
mailbox-step-access = Access
mailbox-step-access-sending = Use
mailbox-hosts-oauth-help = With Google or Microsoft you can leave these fields blank: the provider's servers apply.
mailbox-hosts-help = Plaintext ("none") is only allowed for servers inside the stack (localhost, compose service names), and those need the operator's switch for internal addresses (TINY_ALLOW_INTERNAL_HOSTS=1).
field-host = Server
field-port = Port
field-tls = Encryption
field-username = User name
field-password = Password
field-folder = Folder
field-after-import = After import
field-move-folder = Move to folder
mailbox-tls-tls = TLS
mailbox-tls-starttls = STARTTLS
mailbox-tls-none = None (local only)
mailbox-after-track = Leave in place
mailbox-after-move = Move to folder
mailbox-after-flag = Mark as read
mailbox-secret-keep = stored (leave empty to keep)
mailbox-secret-none = not set
mailbox-smtp-same = same as IMAP
mailbox-smtp-clear = Use the IMAP password again
mailbox-field-enabled = Fetch mail from this mailbox
mailbox-field-enabled-sending = Use this mailbox
mailbox-field-auto-create = Create contacts for unknown senders
mailbox-tickets-off = The area “Tickets” is switched off. Until an admin switches it on again, new mail stays with the provider.
mailbox-fetch-busy = A fetch for this mailbox is already running.
mailbox-fetch-failed = Fetching failed; see the error on the mailbox.
mailbox-oauth-denied = The sign-in was cancelled or denied.
tickets-mailbox-filter = Mailbox
tickets-mailbox-all = All
tickets-mailbox-none = No mailbox
# Mailbox validation codes
mailbox-auth-invalid = Login must be one of: { $allowed }
mailbox-tls-invalid = Encryption must be one of: { $allowed }
mailbox-after-import-invalid = After import must be one of: { $allowed }
mailbox-port-invalid = Port must be a number from 1 to 65535 (got { $value })
mailbox-folder-required = Folder must not be empty
mailbox-move-folder-required = Set the folder to move imported mail to
mailbox-imap-host-required = Set the IMAP server
mailbox-smtp-host-required = Set the SMTP server
mailbox-user-required = Set the user name
mailbox-host-invalid = Not a valid server name: { $value }
mailbox-oauth-client-required = Set the OAuth client ID and secret first
mailbox-plaintext-remote = Plaintext is only allowed for local servers, not { $host }; choose TLS or STARTTLS
mailbox-host-internal = { $host } is an address inside the server's own network, and a mailbox may not use one. Whoever runs this installation can allow it (TINY_ALLOW_INTERNAL_HOSTS=1).
mailbox-filter-invalid = Mailbox filter must be "none" or a mailbox id (got { $value })
mailbox-secret-key-missing = TINY_CRM_SECRET_KEY is not set, so passwords and tokens cannot be stored
mailbox-address-taken = Another mailbox already uses this address
mailbox-not-oauth = This mailbox does not use OAuth2
mailbox-oauth-state-invalid = The sign-in link expired or was already used; start again
mailbox-oauth-failed = The provider refused the sign-in; check the client ID, secret and redirect URI
# Replies by email (email-tickets plan step 4)
ticket-add-note = Add note
ticket-reply-sends = Sends an email to { $email } from { $mailbox }.
ticket-reply-no-recipient = No email address for this ticket: the reply is saved as a note.
ticket-reply-note = This ticket has no mailbox: the reply is saved as a note, no email is sent.
mailbox-field-append-sent = Copy sent replies to the Sent folder
field-sent-folder = Sent folder
delivery-error-interrupted = Sending was interrupted, and the mail may have gone out all the same. Check with the recipient before you send it again.
delivery-error-mailbox-deleted = The mailbox was deleted.
delivery-error-no-smtp = This mailbox has no SMTP server set.
message-delivery-attempts = { $count ->
    [one] 1 attempt
   *[other] { $count } attempts
}
# Mailbox access (email-tickets plan step 5)
mailbox-access-legend = Who sees the tickets
field-mailbox-visibility = Visible to
mailbox-visibility-everyone = Everyone
mailbox-visibility-members = Only selected groups
mailbox-visibility-help = Admins always see every ticket. With "Only selected groups", only members of the groups ticked below see this mailbox's tickets.
field-mailbox-groups = Groups
mailbox-groups-none = There are no groups yet. Admins create them in the user administration.
mailbox-groups-no-directory = The group list from tiny-auth isn't available (auth off or unreachable), so groups can't be picked right now.
mailbox-legacy-members = Still uses the older member list: { $names }. Convert it to a group on the mailbox list.
mailbox-legacy-notice = { $count ->
    [one] One mailbox still uses the older per-person member list. Converting turns it into a group of the same people.
   *[other] { $count } mailboxes still use the older per-person member list. Converting turns each list into a group of the same people.
}
mailbox-convert = Convert to groups
mailbox-convert-admins-only = An admin can convert them.
mailbox-converted = { $count ->
    [one] Converted one mailbox to a group.
   *[other] Converted { $count } mailboxes to groups.
}
mailbox-convert-not-admin = Only admins can create groups, so the member lists weren't converted.
mailbox-convert-failed = Converting failed: tiny-auth isn't reachable. Nothing changed for the remaining mailboxes; try again.
mailbox-visibility-invalid = Visible to must be one of: { $allowed }
mailbox-delete-restricted = This mailbox is limited to members and still has tickets. Deleting it would show them to everyone: switch it to "Everyone" first, or disable it instead.
mailbox-members-only = groups only

# Billing details (ADR 40)
billing-heading = Billing details
billing-intro = What invoices from tiny-orders need of this customer.
billing-name = Name on invoices
billing-street = Street and number
billing-postcode = Postcode
billing-city = City
billing-country = Country (e.g. DE)
billing-vat-id = VAT ID
billing-email = Invoice email
billing-terms = Payment terms (days)
billing-reference = Buyer reference
billing-reference-help = For public-sector customers the Leitweg-ID, otherwise their order or cost-centre reference.
billing-field-too-long = a billing field can have at most { $max } characters
country-invalid = the country must be a two-letter code such as DE
vat-id-invalid = the VAT ID must start with the country code, e.g. DE123456789
invoice-email-invalid = the invoice email is not a valid address
payment-terms-invalid = payment terms are a number of days from 0 to { $max }

# Mail for other apps (ADR 43)
send-recipient-required = a mail needs at least one recipient
send-too-many-recipients = a mail can go to at most { $max } addresses
send-subject-invalid = the subject must not be empty and can have at most { $max } characters
send-body-too-long = the text can have at most { $max } characters
send-attachments-too-large = too many or too large attachments
send-attachment-name-invalid = an attachment needs a plain file name

# Slash commands in the search bar (ADR 48)
command-contact-new = New contact
command-contact-new-keywords = contact, add contact, person
command-company-new = New company
command-company-new-keywords = company, add company, organisation
command-deal-new = New deal
command-deal-new-keywords = deal, add deal, opportunity
command-ticket-new = New ticket
command-ticket-new-keywords = ticket, add ticket, support request

# Fields for sorting and deciding (plan crm-fields.md)
field-category = Category
field-tags = Tags
field-primary-contact = Primary contact
option-no-category = No category
option-no-primary-contact = No primary contact
primary-contact-none-yet = Add contacts to this company first.
tags-help = Separate tags with commas.
tags-in-use = In use: { $tags }
tag-filtered = Only entries tagged “{ $tag }”
button-filter = Filter
button-clear-filter = Show all
tickets-filter = Filter tickets
tickets-category-any = Any category
tickets-tag-any = Any tag
tickets-priority-any = Any priority
tickets-sort = Order
tickets-sort-newest = Newest first
tickets-sort-priority = By priority, urgent first
sort-invalid = Sort must be one of: { $allowed }
ticket-history = History
ticket-event-someone = Someone
ticket-event-by-mail = by email
ticket-event-from-inbox = from the inbox
table-when = When
table-who = Who
table-field = Field
table-change = Change
table-tickets = Tickets
table-uses = Used
nav-settings = Settings
settings-title = Settings
settings-heading = Settings
settings-more = More settings
settings-mailboxes-help-sending = These are the email accounts that the apps of the suite send mail from.
settings-mailboxes-help = These are the email accounts that tickets come in through and replies go out from.
settings-read-only = You can look at these lists; changing them needs the right to manage categories and tags.
settings-categories = Ticket categories
settings-categories-help = A ticket has at most one category. The order here is the order in the picker.
settings-categories-empty = There are no categories yet.
settings-company-tags = Company tags
settings-contact-tags = Contact tags
settings-ticket-tags = Ticket tags
settings-deal-tags = Deal tags
settings-tags-empty = No tags yet. They are created when someone tags a record.
category-add = Add category
category-new-heading = New category
category-edit-heading = Edit category “{ $name }”
category-name-taken = A category with this name exists.
category-archived = archived
category-archive = Archived
category-archive-help = Archived categories can no longer be picked; tickets keep them.
category-move-up = Move “{ $name }” up
category-move-down = Move “{ $name }” down
tag-edit-heading = Edit tag “{ $name }”
tag-rename = Rename
tag-name-taken = A tag with this name exists. Merge the two instead.
tag-merge-into = Merge into
tag-merge = Merge
tag-merge-help = Every record with this tag gets the other one; this tag is then deleted.
tag-merge-confirm = Merge the two tags? This can't be undone.
tag-merge-none = There is no other tag to merge into.
tag-merge-invalid = Tags can only be merged into another tag of the same kind.
tag-delete-confirm = { $uses ->
    [one] Delete this tag? It is removed from { $uses } record.
   *[other] Delete this tag? It is removed from { $uses } records.
}

## Triage inbox (plan mail-triage.md)
nav-inbox = Inbox
inbox-nav-count = { $count ->
    [one] { $count } mail waiting
   *[other] { $count } mails waiting
}
inbox-title = Inbox
inbox-heading = Inbox
inbox-intro = New mail from shared mailboxes waits here until someone decides whether it is a ticket and whether the sender becomes a contact. Replies to tickets go straight to their ticket.
inbox-waiting = Waiting
inbox-decided = Decided
inbox-view-filter = Show
inbox-no-mailboxes = No mailbox you can see sorts new mail here. Turn on triage in a mailbox's settings.
inbox-empty = Nothing waiting. New mail will show up here.
inbox-decided-empty = Nothing decided yet.
inbox-from = From
inbox-received = Received
inbox-decision = Decision
inbox-known-contact = Contact
inbox-known-contact-named = Contact: { $name }
inbox-follow-ups = { $count ->
    [one] +{ $count } mail
   *[other] +{ $count } mails
}
inbox-decide = Decide
inbox-reason-for = Reason for “{ $subject }”
inbox-dismiss = Not a ticket
inbox-dismiss-named = “{ $subject }” is not a ticket
inbox-undo = Undo
inbox-undo-named = Put “{ $subject }” back into the inbox
inbox-to = To
inbox-cc = Cc
inbox-attachments = { $count ->
    [one] { $count } attachment
   *[other] { $count } attachments
}
inbox-accept-heading = This is a ticket
inbox-target = Ticket
inbox-target-new = Open a new ticket
inbox-target-existing = Add to an existing ticket
inbox-ticket-number = Ticket number
inbox-ticket-number-help = Only when adding to an existing ticket. A closed ticket is reopened.
inbox-contact = Sender
inbox-contact-known = Link to { $name }
inbox-contact-create = Create a contact
inbox-contact-link = Link to this contact:
inbox-contact-none = No contact
inbox-contact-pick = Contact to link
inbox-pick-contact = — choose —
inbox-accept = Accept as ticket
inbox-dismiss-heading = Not a ticket
inbox-reason = Reason
inbox-reason-marketing = Marketing
inbox-reason-newsletter = Newsletter
inbox-reason-spam = Spam
inbox-reason-other = Other
inbox-dismiss-keep-contact = Still keep the sender as a contact
inbox-dismiss-help = Dismissed mail can be put back for 90 days. After that its text is removed; the decision stays.
inbox-decision-ticket = Ticket #{ $id } opened
inbox-decision-joined = Added to ticket #{ $id }
inbox-decision-dismissed = Not a ticket: { $reason }
inbox-contact-created = Contact #{ $id } was created.
inbox-contact-linked = Linked to contact #{ $id }.
inbox-stripped = The text was removed after 90 days.
inbox-already-decided = Someone has already decided on this mail.
inbox-decided-by-rule = Dismissed on arrival: the sender is blocked
inbox-block = Block { $email }
inbox-block-help = Future mail from this address to this mailbox is dismissed on arrival. Replies to tickets still arrive. You can unblock it any time.
inbox-blocked = Blocked senders
inbox-blocked-help = Mail from these addresses is dismissed when it arrives in the mailbox. It shows up under “Decided” and can be put back for 90 days.
inbox-blocked-empty = No sender is blocked. You can block one when you decide that a mail is not a ticket.
inbox-blocked-address = Address
inbox-blocked-by = Blocked by
inbox-sender-blocked = Blocked sender
inbox-sender-blocked-note = Mail from { $email } to this mailbox is dismissed on arrival.
inbox-unblock = Unblock
inbox-unblock-named = Unblock { $email }
inbox-bulk = Decide on several mails
inbox-bulk-all = Select all
inbox-bulk-ticked = Selected mails:
inbox-bulk-pick = Select “{ $subject }”
inbox-bulk-accept = Accept as tickets
inbox-bulk-dismiss = Not tickets
inbox-bulk-block = Block the senders
inbox-bulk-none = Select at least one mail first.
inbox-bulk-accepted = { $count ->
    [one] { $count } ticket opened.
   *[other] { $count } tickets opened.
}
inbox-bulk-dismissed = { $count ->
    [one] { $count } mail dismissed.
   *[other] { $count } mails dismissed.
}
inbox-bulk-skipped = { $count ->
    [one] { $count } was skipped because it was already decided.
   *[other] { $count } were skipped because they were already decided.
}
mailbox-field-triage = Sort new mail first
mailbox-triage-help = New mail that doesn't answer a ticket can wait in the inbox until someone decides whether it is a ticket.
mailbox-triage-off = Off: every new mail opens a ticket
mailbox-triage-unknown_senders = Unknown senders: mail from people who are no contact waits in the inbox
mailbox-triage-all = All: every new mail waits in the inbox

# Contact import from CSV
import-button = Import
import-title = Import contacts
import-heading = Import contacts and companies
import-intro = Upload a CSV file, for example saved from Excel, Outlook or Google Contacts. Next you choose what each column becomes and see a preview; nothing is saved before you confirm.
import-formats = Comma, semicolon or tab separated; UTF-8, UTF-16 or Windows encoding. At most { $max } MB. A row with a company but no person adds just the company.
import-file = CSV file
import-read = Read file
import-no-file = Choose a file first.
import-too-large = The file is larger than { $max } MB.
import-no-rows = The file has no rows below the header line.
import-too-many-rows = The file has more than { $max } rows. Split it and import the parts one after another.
import-file-note = Read as { $encoding }, separated by { $delimiter }: { $rows } rows.
import-other-file = choose another file
import-map-heading = Columns
import-map-hint = Check what each column becomes. Columns set to “ignore” are not imported. Duplicates are found by email.
import-delimiter = Separator
import-delimiter-comma = comma
import-delimiter-semicolon = semicolon
import-delimiter-tab = tab
import-column = Column
import-column-unnamed = Column { $n }
import-sample = First value
import-becomes = Becomes
import-field-ignore = ignore
import-field-name = Name
import-field-first-name = First name
import-field-last-name = Last name
import-field-email = Email
import-field-phone = Phone
import-field-company = Company
import-field-notes = Notes
import-field-tags = Tags
import-field-twice = Two columns are set to “{ $field }”. Choose one.
import-name-unmapped = Set a column to Name (or First name, Last name or Company).
import-update-preview = Update preview
import-preview-heading = Preview
import-counts = New contacts: { $contacts } · new companies: { $companies } · skipped rows: { $skipped }
import-preview-more = { $count ->
    [one] and 1 more row
   *[other] and { $count } more rows
}
import-skipped-heading = Skipped rows
import-skipped-more = { $count ->
    [one] and 1 more skipped row
   *[other] and { $count } more skipped rows
}
import-run = { $count ->
    [one] Import 1 contact
   *[other] Import { $count } contacts
}
import-row = Row
import-result = Result
import-open-contact = open
import-status-new = new
import-status-company-only = company only
import-skip-no-name = no name
import-skip-exists = { $email } is already in the CRM ({ $name })
import-skip-repeated = { $email } is already in row { $row }
import-done-heading = Import finished
import-done-counts = Added contacts: { $contacts } · added companies: { $companies } · skipped rows: { $skipped }
import-to-contacts = Go to contacts
import-to-companies = Go to companies

# Meeting links (plan integrations.md)
meeting-call = Call
meeting-call-hint = Opens your meeting link in a new tab
meeting-set-up = Set up your meeting link
meeting-send = Send meeting link
meeting-send-now = Send
meeting-sent = The meeting link has been sent.
meeting-to = To
meeting-from = From
meeting-text = Text
meeting-no-email = This contact has no email address.
meeting-no-mailbox = There is no mailbox you can send from. Someone who may manage mailboxes can set one up.
meeting-mailbox-gone = You can't send from this mailbox right now. Choose another one.
meeting-send-failed = The mail was not sent: { $error }
meeting-mail-subject = Link for our call
meeting-mail-greeting = Hello { $name },
meeting-mail-text = you can join our call with this link:
meeting-mail-closing = Best regards

# Marketing consent (plan integrations.md, step 2)
consent-heading = Marketing consent
consent-unknown = unknown
consent-agreed = agreed
consent-unsubscribed = unsubscribed
consent-none = Nothing recorded. This contact gets no marketing mail.
consent-change = Change
consent-applies-to = Applies to every contact with the address { $email }.
consent-was-unsubscribed = This person has unsubscribed. Set “agreed” only if they agreed again, and say where.
consent-source = Source
consent-source-hint = Where the consent can be shown, for example “trade fair form, May 2026”. Required for “agreed”.
consent-date = Agreed or unsubscribed on
consent-date-hint = Leave empty if you don't know the day.
consent-entered = Entered
consent-save = Save
consent-saved = The marketing consent has been saved.
consent-via-import = by import
consent-via-address = same address
consent-filter-all = Marketing consent: all
contacts-filter = Filter contacts
contacts-none-match = No contacts match this filter.
consent-status-invalid = Marketing consent must be one of: { $allowed }
consent-source-required = “Agreed” needs a source: where did the person agree?
consent-source-too-long = The source can have at most { $max } characters.
consent-date-invalid = “{ $value }” is not a date (YYYY-MM-DD).
consent-date-future = The date can't be in the future.
consent-email-required = This contact has no email address, so there is nothing to agree to yet.
consent-unsubscribe-stays = This person has unsubscribed. That can't go back to “unknown”.
consent-person-required = This person has unsubscribed. Only a signed-in person can record a new consent.
import-field-consent = Marketing consent
import-consent-intro = No contact is marked as agreed unless you say so here: set a column to “Marketing consent”, or tick the box if everyone in the file agreed. Someone already in the CRM is only changed if the file says they unsubscribed.
import-consent-all = Everyone in this file agreed to marketing mail
import-consent-source-hint = Where these people agreed. Required as soon as someone is marked as agreed.
import-consent-both = Either set a column to “Marketing consent” or tick “Everyone in this file agreed”, not both.
import-consent-counts = Marketing consent: { $agreed } agreed · { $unsubscribed } unsubscribed · { $existing } existing contacts will be unsubscribed
import-consent-done = Marketing consent: { $agreed } agreed · { $unsubscribed } unsubscribed · { $existing } existing contacts unsubscribed
import-consent-unread = Not understood, so left as unknown: { $values }
import-consent-date = Agreed on
import-run-other = Import

# Brevo setup (plan integrations.md, step 3)
settings-brevo-help = Here you choose which contacts are sent to Brevo for your newsletter.
brevo-title = Brevo
brevo-intro = Contacts who agreed to marketing go to a list in your Brevo account. You choose the list and the fields, and see who would be sent before you confirm.
brevo-off = Brevo isn't switched on for the CRM. If an admin just switched it on, it takes up to a minute to arrive here.
brevo-step-key = Step 1 of 3: connect your account
brevo-step-list = Step 2 of 3: list and fields
brevo-step-preview = Step 3 of 3: preview
brevo-key = API key
brevo-key-new = New key
brevo-key-open = Open “SMTP & API” in Brevo
brevo-key-generate = Under “API keys”, generate a new key, for example named “Tiny CRM”. Brevo shows it only once.
brevo-key-paste = Paste it here.
brevo-key-hint = Stored encrypted and never shown again. If your Brevo account blocks unknown IP addresses, allow this server's address there first (in Brevo under your name, “Security”, “Authorized IPs”).
brevo-key-check = Check and save
brevo-key-saved = The new key works and is saved.
brevo-key-change = Change key
brevo-key-change-hint = Connected to { $account }. With a key for the same account, list and fields stay. With a key for another account, you choose them again.
brevo-connected-to = Connected to { $account }
brevo-setup = Setup
brevo-state-confirmed = confirmed
brevo-state-open = not finished
brevo-open-list = The key works. Next, choose the list and the fields.
brevo-open-preview = Check the preview and confirm it. Nothing is sent before that.
brevo-confirmed-note = Confirmed on { $at } by { $by }.
brevo-confirmed-notice = The setup is confirmed. The sync is starting.
brevo-account = Account
brevo-list = List
brevo-list-label = Contacts go to this list
brevo-list-choose = Choose a list
brevo-list-hint = You create lists in Brevo. A list of its own for contacts from the CRM keeps them apart from others. If you choose another list later, the CRM moves its contacts there.
brevo-list-change = Change list and fields
brevo-no-lists = This Brevo account has no lists yet. Create one in Brevo, then reload this page.
brevo-fields = Fields
brevo-fields-hint = The email address always goes along. Choose what else Brevo gets; notes, tickets and deals never leave the CRM. Only text attributes from your Brevo account are listed.
brevo-field-first_name = First name (first word of the name)
brevo-field-last_name = Last name (rest of the name)
brevo-field-name = Full name
brevo-field-company = Company
brevo-field-phone = Phone
brevo-field-not-sent = don't send
brevo-column-field = In the CRM
brevo-column-attribute = Attribute in Brevo
brevo-to-preview = Save and preview
brevo-continue = Choose list and fields
brevo-retry = Try again
brevo-preview-show = Show preview
brevo-preview-sent = Would go to “{ $list }”
brevo-preview-none = Nobody yet: no contact with an email address has agreed to marketing. You can still confirm the setup.
brevo-preview-skipped = Not sent
brevo-preview-changed = The setup was changed in the meantime. Please check the preview again.
brevo-more = and { $count } more
brevo-column-reason = Reason
brevo-column-count = Contacts
brevo-column-contacts = Who
brevo-skip-no-consent = No marketing consent recorded
brevo-skip-unsubscribed = Unsubscribed
brevo-skip-no-email = No email address
brevo-skip-invalid-email = Email address isn't valid
brevo-skip-same-address = Same address as an older contact, sent only once
brevo-confirm-heading = Confirm
brevo-confirm-hint = You confirm the list, the fields and the rule: only contacts who agreed to marketing. That also covers contacts who agree later. People who unsubscribed in Brevo stay unsubscribed; they aren't counted here.
brevo-confirm = Confirm and start the sync
brevo-already-confirmed = This setup is confirmed. If you change the list or the fields, you confirm it again.
brevo-disconnect = Disconnect
brevo-disconnect-hint = Removes the key and the setup from the CRM and ends the sync. Contacts already in Brevo stay there, and unsubscribes no longer reach the CRM. Delete the key in Brevo as well.
brevo-disconnect-confirm = Disconnect Brevo and forget the key?
brevo-error-key-empty = Enter the API key.
brevo-error-key-smtp = That is an SMTP key. The CRM needs one from the “API keys” tab.
brevo-error-key = Brevo doesn't accept this key. Check that it is complete and still exists, and whether your Brevo account blocks unknown IP addresses.
brevo-error-ip = Your Brevo account blocks the address { $ip }. Allow it in Brevo under your name, “Security”, “Authorized IPs”, then try again.
brevo-error-ip-unnamed = Your Brevo account blocks this server's address. Allow it in Brevo under your name, “Security”, “Authorized IPs”, then try again.
brevo-error-permission = This key isn't allowed to do that in Brevo.
brevo-error-activation = Your Brevo account isn't activated yet or has no credits. Check it in Brevo.
brevo-error-rate = Brevo got too many requests just now. Try again later.
brevo-error-unreachable = Brevo can't be reached right now. Try again later.
brevo-error-unexpected = Brevo gave an unexpected answer (status { $status }). Try again later.
brevo-error-secret-key = TINY_CRM_SECRET_KEY is not set on the server, so the key can't be stored.
brevo-error-undecryptable = The stored key can't be read any more. Enter it again.
brevo-error-list = Choose a list.
brevo-error-attribute-twice = Two fields go to { $attribute }. Choose another attribute for one of them.
brevo-error-attribute-gone = The attribute { $attribute } no longer exists in Brevo. Choose another one.
brevo-error-changed = Someone changed the setup in the meantime. Check your choice and save again.
brevo-skip-blocked-in-brevo = Agreed in the CRM, but unsubscribed or blocked in Brevo
brevo-sync = Sync
brevo-sync-about = Runs every 10 minutes: first it takes over unsubscribes from Brevo, then it sends changes. Who unsubscribes, is deleted or no longer agrees comes off the list; the contact itself stays in Brevo.
brevo-sync-attention = needs attention
brevo-sync-running = running
brevo-sync-paused = The sync is paused. Solve the problem, then choose “Sync now”.
brevo-sync-on-list = Sent
brevo-sync-on-list-count = { $done } of { $total }
brevo-sync-last = Last complete run
brevo-sync-never = none yet
brevo-sync-next = Next run
brevo-sync-blocked = Blocked in Brevo
brevo-sync-blocked-hint = agreed again in the CRM, but Brevo still blocks them. The CRM never lifts that; if the person really wants mail again, do it in Brevo.
brevo-sync-refused = Refused by Brevo
brevo-sync-refused-hint = Tried again when the contact changes, or after a day.
brevo-sync-now = Sync now
brevo-sync-requested = The sync starts in a moment.
brevo-problem-rate = Brevo got too many requests. The sync goes on by itself later.
brevo-problem-unreachable = Brevo couldn't be reached in the last run. The sync tries again by itself.
brevo-problem-unexpected = Brevo gave an unexpected answer (status { $status }). The sync tries again by itself.
brevo-problem-secret-key = TINY_CRM_SECRET_KEY is not set on the server, so the stored key can't be read.
brevo-problem-list-gone = The list no longer exists in Brevo. Choose another one.
brevo-problem-attribute-gone = The attribute { $attribute } no longer exists in Brevo. Choose the fields again.
brevo-problem-refusals = Brevo refused several contacts in a row, the last one with: { $message }. The sync tries again by itself.
brevo-problem-other = The last run failed. The sync tries again by itself.
consent-via-brevo = from Brevo

# A deal's quotes (tiny-orders, ADR 64)
deal-quotes = Quotes
deal-quotes-empty = No quotes for this deal yet.
deal-quote = Quote
deal-quote-new = New quote
deal-quote-amount = Amount
quote-status-draft = Draft
quote-status-open = Open
quote-status-expired = Expired
quote-status-accepted = Accepted
quote-status-declined = Declined
