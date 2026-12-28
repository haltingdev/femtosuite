# Shared suite messages — served by tiny-ui, merged into every app's
# bundles (i18n plan, decision 2). Key style: kebab-case, grouped by
# component. More keys join as strings are extracted (plan step 4);
# the step-8 guards check key parity between languages.

# Base template chrome
skip-link = Skip to content
app-picker-title = Switch Tiny suite app
nav-menu = Menu
nav-main-label = Main navigation
toast-dismiss = Dismiss

# Language switch
lang-picker-title = Language
lang-picker-label = Change language
lang-picker-settings = All settings…

# Common buttons (shared by every app)
button-save = Save
button-cancel = Cancel
button-delete = Delete
button-edit = Edit
button-add = Add
# Icon-only row buttons name their record ("Edit Acme").
button-edit-named = Edit { $name }
button-delete-named = Delete { $name }
button-close = Close
link-back = Back

# Common table headers
table-actions = Actions
table-name = Name
table-title = Title
table-status = Status
table-created = Created
table-due = Due

# Multi-step forms (wizard, ADR 33)
wizard-next = Next
wizard-back = Back
wizard-steps-label = Steps

# Folded part of a form (ADR 107)
form-more = More options

# Enum labels — the raw values stay English in CSS classes, form
# values, the API and the database; only the displayed label is
# translated. Prefix by kind: status-*, priority-*, role-*.
status-open = Open
status-pending = Pending
status-closed = Closed
status-todo = To do
status-doing = Doing
status-done = Done
status-lead = Lead
status-qualified = Qualified
status-proposal = Proposal
status-won = Won
status-lost = Lost
status-active = Active
status-archived = Archived
status-completed = Completed
status-refunded = Refunded
status-cancelled = Cancelled
status-draft = Draft
status-sent = Sent
status-paid = Paid
priority-low = Low
priority-normal = Normal
priority-high = High
priority-urgent = Urgent
role-admin = Admin
role-member = Member
role-guest = Guest
cap-crm-mailboxes-manage = Set up and change mailboxes
cap-crm-settings-manage = Manage ticket categories and tags
cap-orders-sources-manage = Set up and change order sources
cap-orders-invoices-issue = Create, change and delete invoices
cap-orders-quotes-manage = Create, change, finalise and delete quotes
cap-orders-payments-record = Record and delete payments and refunds on invoices
cap-orders-rates-manage = Change service types, bill rates and the rounding of hours
cap-orders-settings-manage = Change the seller details and how invoices are sent
cap-wiki-pages-delete = Delete wiki pages and restore them from the trash
cap-files-delete = Delete files for good (empty the trash)
cap-time-entries-approve = See everyone's hours and approve weeks
cap-time-pay-read = See everyone's pay, absences and monthly statements
cap-time-roster-manage = Plan and publish the shift roster
cap-time-settings-manage = Change week approval, rounding and who sees the whole roster
cap-mail-domains-manage = Set up mail domains and check their DNS records
cap-mail-addresses-manage = Create email addresses, give them to people or the team, reset their passwords and delete them
cap-books-receipts-manage = See and check everyone's receipts and change the categories

# Validation error codes (i18n plan step 5) — the key IS the stable
# code the API returns; { } marks message arguments. App-specific
# codes live in the app ftl files.
name-required = Name must not be empty
title-required = Title must not be empty
email-invalid = { $value } is not a valid email address
status-invalid = Status must be one of: { $allowed }
priority-invalid = Priority must be one of: { $allowed }
tag-too-long = A tag may have at most { $max } characters
tag-comma = A tag must not contain a comma: { $value }
tags-too-many = At most { $max } tags per record
tag-scope-invalid = Tag scope must be one of: { $allowed }
category-too-long = A category name may have at most { $max } characters
category-invalid = This category does not exist or is archived
mailbox-triage-invalid = Triage must be one of: { $allowed }
inbox-status-invalid = Status must be one of: { $allowed }
inbox-contact-invalid = Contact choice must be one of: { $allowed }
inbox-contact-required = Pick the contact to link
inbox-reason-invalid = Reason must be one of: { $allowed }
inbox-ticket-invalid = There is no ticket with this number you can see
inbox-block-no-address = This mail has no sender address to block
inbox-bulk-size = Pick between 1 and { $max } mails
primary-contact-invalid = The primary contact must be one of the company's contacts
due-date-invalid = Due date must be YYYY-MM-DD
amount-invalid = { $value } is not an amount — use e.g. 1,200.50 or 1200.50

## Suite-wide search (plan search.md)
search-label = Search all apps
search-placeholder = Search or type / for commands
search-button = Search
search-heading = Search
search-results-label = Search results
search-no-results = Nothing found for “{ $q }”.
search-not-reached = Not searched, not reachable right now: { $apps }
search-show-all = Show all results
search-too-short = Type at least two letters or digits.
search-summary = { $count ->
    [0] No results.
    [one] One result.
   *[other] { $count } results.
}
search-kind-contact = Contact
search-kind-company = Company
search-kind-deal = Deal
search-kind-ticket = Ticket
search-kind-inbox = Inbox
search-kind-project = Project
search-kind-task = Task
search-kind-order = Order
search-kind-invoice = Invoice
search-kind-quote = Quote
search-kind-page = Wiki page
search-kind-file = File
search-kind-folder = Folder
search-kind-event = Event
linked-events-heading = Events
linked-events-add = New event
linked-events-empty = There is no event about this in your calendars yet.
linked-events-repeats = Repeats
search-kind-receipt = Receipt
wiki-mentions-heading = In the wiki

# "Hours" panel from Tiny Time (projects, CRM)
time-hours-heading = Hours
time-hours-heading-customer = Hours for { $name }
time-hours-no-task = Without a task
time-hours-no-project = Without a project
time-hours-source = from Tiny Time
time-hours-report = Report
time-hours-total = Total
time-hours-month = This month
time-hours-billable = Billable
time-hours-budget-of = { $used } of { $budget } budget hours ({ $percent } %)
time-hours-near = 80 % reached
time-hours-over = budget used up
time-hours-more = { $count ->
    [one] and 1 more
   *[other] and { $count } more
}

## Attachments panel (tiny-files, plan files.md step 2, ADR 45)
attachments-heading = Attachments
attachments-source = from Tiny Files
attachments-choose = Add files
attachments-upload = Upload
attachments-empty = No files attached yet.
attachments-details = Details of "{ $name }"
attachments-remove-confirm = Remove “{ $name }” here? A file that is attached to nothing else goes to the trash.
attachments-remove = Remove "{ $name }" from this record
attachments-error-upload-too-large = The file is too large. The limit is { $max } per file.
attachments-error-upload-over-quota = There is not enough storage left for this upload: the limit for all files together is { $quota }. An admin can raise it (setting TINY_FILES_QUOTA_GB).
attachments-error-upload-no-file = Please choose a file to upload.
attachments-error-upload-broken = The upload broke off. Please try again.
attachments-error-target-invalid = Files can't be attached to this record.
attachments-error-record-not-found = That record does not exist (any more).
attachments-error-record-unavailable = The app this record belongs to does not answer right now. Please try again in a moment.
attachments-error-file-locked = This file is locked because a checked record relies on it, so it stays attached.
attachments-error-upload-failed = The file could not be stored. Please try again in a moment.
attachments-pick = From documents

# Slash commands in the search bar (ADR 48)
command-list-label = Commands
command-go = Go to { $page }
command-open-app = Open { $app }
command-settings-app = Settings: { $app }
command-settings-overview = Overview
command-none = No command starts with “/{ $q }”.
command-tab-hint = Tab: pick a record
command-pick = Choose a record
command-pick-project = Choose a project
command-pick-contact = Choose a contact
command-pick-company = Choose a company
command-pick-type = type to search
command-pick-skip = Continue without one
command-chip-remove = Remove the command

# Settings pages (tiny_ui::settings_head, plan settings.md)
suite-settings-heading = Settings
suite-settings-sections = Sections
suite-settings-saved = Saved.
suite-settings-read-only = You can see these settings but not change them.

# Link to the source of the running version, at the foot of every page (ADR 52)
source-link = Source code
source-licence = free software under the AGPL-3.0
source-licences = Licences of the libraries used

# An app the org has switched off (ADR 97)
switched-off-heading = { $app } is switched off
switched-off-text = Your organisation doesn't use this app at the moment, so there is nothing to see here. Nothing has been deleted, and an admin can switch the app on again at any time.
switched-off-area-heading = The area “{ $area }” is switched off
switched-off-area-text = Your organisation doesn't use this area of { $app } at the moment, so there is nothing to see here. Nothing has been deleted, and an admin can switch the area on again at any time.
area-crm-deals = Deals
area-crm-tickets = Tickets
area-orders-sources = Orders
area-orders-quotes = Quotes
area-orders-recurring = Recurring invoices
area-orders-bank = Bank matching
area-time-pay = Pay and monthly statements
area-time-roster = Shift roster
area-calendar-booking = Booking pages
area-books-bank = Bank matching
area-books-billing = Billing receipts on
switched-off-apps = To the list of apps (for admins)

# An app installed on an iPhone, without a browser around it (ADR 106)
phone-back = Back
phone-reload = Reload the page
phone-file-loading = The file is being loaded.
phone-file-ready = You can pass the file on to another app, or save it on your phone and look at it there.
phone-file-failed = The file could not be loaded. Check your connection and try again.
phone-file-refused = Your phone can’t pass on this kind of file from here. You can download it in the browser or on a computer.
phone-file-share = Share or save
