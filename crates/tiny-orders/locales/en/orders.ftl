# tiny-orders messages (i18n plan, decision 2: locales/<lang>/<app>.ftl).
# Shared chrome (skip link, pickers, language switch, buttons, enum
# labels) comes from tiny-ui's suite.ftl.

# Navbar
nav-orders = Orders
nav-invoices = Invoices
nav-sources = Sources

# Shared table headers
table-ordered = Ordered
table-customer = Customer
table-total = Total
table-invoice = Invoice
table-number = Number
table-order = Order
table-amount = Amount
table-sku = SKU
table-item = Item
table-qty = Qty
table-unit-price = Unit price

# Shared form field labels
field-name = Name
field-mode = Mode
field-base-url = Base URL
field-fetch-token = Fetch bearer token
field-enabled = Enabled
field-due-date = Due date

# Shared links / button labels
invoice-edit-action = Edit invoice
invoice-create-action = Create invoice
invoice-button-label = invoice
source-add = Add source
source-edit-action = Edit source
source-delete-action = Delete source
order-view-action = View order

# Dashboard
dashboard-title = Dashboard
dashboard-stat-orders = Orders
dashboard-stat-revenue = Revenue (completed)
dashboard-stat-open-invoices = Open invoices
dashboard-stat-outstanding = Outstanding
dashboard-recent-orders = Recent orders
dashboard-recent-invoices = Recent invoices

# Orders page
orders-title = Orders
orders-intro = Orders come from your shop or another system. You can look at them here but not change them, because the next sync overwrites the copy in this app.
orders-intro-link = Manage the order sources
orders-all = All orders
orders-sync-all = Sync all fetch sources
orders-sync-title = Pulls {$url} from every enabled fetch source
orders-empty = There are no orders yet. They appear here as soon as one of your order sources delivers them.
orders-empty-link = Set up the order sources

# Order detail
order-heading = Order {$id}
order-back = all orders
order-meta-ordered = ordered
order-meta-total = total
order-line-items = Line items
order-no-lines = No line items reported by the external API.
order-invoice-heading = Invoice
order-invoice-due = due
order-all-invoices = all invoices
order-no-invoice = No invoice for this order yet.
order-create-invoice = Create invoice for this order

# Invoices page
invoices-title = Invoices
invoices-empty = There are no invoices yet.
invoices-empty-new = There are no invoices yet. You write one with “New invoice”, and it stays a draft until you issue it.
invoices-empty-orders = There are no invoices yet. You start one from its order, or with “New invoice” if it doesn't belong to an order.
invoices-empty-orders-link = Go to the orders

# Invoice edit
invoice-delete-confirm = Delete this draft invoice?
invoice-delete-draft = Delete draft invoice

# Sources page
sources-heading = Order sources
sources-intro = An order source is a shop or another system that your orders come from. This app either fetches them from there when you sync, or the other system sends them here itself. An order that arrives twice is updated instead of added again, and customers are matched to the contacts in the CRM by their email address.
sources-all = All sources
sources-empty = There are no sources yet. Add one to fetch orders from another system, or to get an address that the other system can send its orders to.
source-enabled = enabled
source-disabled = disabled
source-sync-now = Sync now
source-sync-now-title = Fetch orders from this source now
source-delete-confirm = Delete source {$name}? Orders already synced are kept.
source-fetch-label = Fetch:
source-token-set = bearer token set
source-push-help = Push — the external system POSTs orders (single object or JSON array) to:
source-token-rotate = New token
source-token-rotate-confirm = Replace this ingest token? The external system can push again only once it has the new one.
source-token-rotated-notice = Source '{$name}' has a new ingest token. The old one no longer works.
source-token-label = Ingest token
source-token-shown-once = Copy the token now: it is shown only this once. Only its hash is stored.
source-token-hidden-hint = The ingest token was shown once, when it was made. If it is lost, make a new one.
source-token-placeholder = <ingest token>
source-token-copied = I have copied it
source-added-notice = Source '{$name}' added.
source-deleted-notice = Source '{$name}' deleted.

# Source form
source-edit-heading = Edit source {$name}
source-name-placeholder = e.g. Webshop
source-base-url-hint = (fetch modes; fetched by this server — in docker compose use service names like http://mock-external:9000)
source-fetch-token-hint = (optional; sent as Authorization: Bearer on fetch)
source-token-keep = leave blank to keep the stored token
source-token-none = no token stored
source-optional = optional
source-clear-token = Clear the stored fetch token
source-ingest-endpoint = Push ingest endpoint
source-ingest-help = External systems POST orders here, with the ingest token as bearer token:

# Source mode enum labels (raw values fetch/push/both stay English in
# form values, the API and the DB; only the displayed label is translated)
mode-fetch = Fetch (pull)
mode-push = Push
mode-both = Fetch + Push

# Flash messages
sync-failed = The sync did not work. Try again in a few minutes.
sync-complete = Sync complete: {$created} created, {$updated} updated, {$failed} failed

# Invoice page (ADR 39)
invoice-heading = Invoice {$number}
invoice-back = all invoices
invoice-meta-issued = issued
invoice-meta-due = due
invoice-meta-order = order
invoice-meta-service = service period
invoice-recipient-heading = Recipient and dates
invoice-recipient-none = — none —
invoice-crm-down = tiny-crm can't be reached right now: the lists of companies and contacts are missing. The current recipient stays as it is.
field-company = Company
field-contact = Contact
field-service-from = Service from
field-service-to = Service to
field-currency = Currency
field-tax-case = Tax case
field-note = Note
field-exemption-reason = Exemption reason
invoice-lines-heading = Lines
table-description = Description
table-unit = Unit
table-tax = Tax
table-net = Net
table-remove = Remove
table-pos = Pos.
invoice-reason-placeholder = Exemption reason, for exempt lines
invoice-line-remove = remove
invoice-more-lines = More lines
invoice-service = service type
invoice-service-none = no service type
invoice-service-help = Pick a service type and leave the price empty: it comes from the rate for this customer.
invoice-note-help = Printed below the lines, e.g. payment terms.
invoice-save-draft = Save draft
invoice-issue = Issue invoice
invoice-issue-help = Issuing saves first, assigns the number and locks the invoice.
invoice-no-lines = This invoice has no lines.
invoice-mark-paid = Mark as paid
invoice-cancel = Cancel invoice
invoice-cancel-confirm = Cancel this invoice? It keeps its number and can't be edited again.
invoice-total-net = Net
invoice-total-tax = VAT {$rate}
invoice-total-on = on {$net}
invoice-total-gross = Total
invoice-new-action = New invoice
invoice-new-heading = New invoice
invoice-new-intro = Pick who the invoice is for. You add the lines on the next page. Invoices for an order start from the order.
invoice-new-intro-plain = Pick who the invoice is for. You add the lines on the next page.
invoice-new-create = Create draft
order-open-invoice = Open invoice
invoice-edit-not-draft = This invoice is no longer a draft, because it has been issued in the meantime. Your changes were not saved.
invoice-notice-saved = Draft saved.
invoice-notice-issued = Invoice issued.
invoice-notice-paid = Marked as paid.
invoice-notice-cancelled = Invoice cancelled.
credit-heading = Credit note {$number}
credit-kind = credit note
credit-status-issued = Issued
credit-meta-corrects = corrects invoice
credit-draft-heading = Correction
credit-draft-help = Lower or remove the lines below to what you take back. Per tax rate a credit note can take back at most what the invoice charged, less earlier credit notes. The recipient stays the invoice's.
credit-issue = Issue credit note
credit-issue-help = Gets the next credit note number and is locked after that.
credits-heading = Credit notes
credits-help = A credit note corrects an issued invoice; the invoice itself stays as it is.
credits-help-full = “Cancel with a credit note” cancels the invoice at once.
credit-full = Cancel with a credit note
credit-full-confirm = Issue a credit note for the whole invoice? This cancels it, and it can't be undone.
credit-partial = Partial credit note
payments-heading = Payments
payments-gross = Invoice total
payments-credited = Credit notes
payments-paid = Paid
payments-open = Open
payments-owed-back = Owed back
payments-none = No payments recorded yet.
payments-date = Date
payments-by = Recorded by
payments-refund = refund
payments-record = Record payment
payments-record-refund = Record refund
payments-help = Enter what came in; the invoice is paid when nothing is left open.
payments-refund-help = The customer paid more than the invoice now asks for. Record the refund once you've paid it back.
payments-delete = Delete payment
payments-delete-confirm = Delete this payment? Only for payments entered by mistake.
invoice-notice-payment = Payment recorded.
invoice-notice-payment_deleted = Payment deleted.
invoice-notice-credited = Credit note issued; the invoice is cancelled.
invoice-notice-credit_draft = Credit note draft created from the invoice's lines.
invoice-notice-credit_issued = Credit note issued.

# Tax cases (plan customer-billing.md, "Tax cases")
tax-case-standard = Standard (19 % / 7 %)
tax-case-zero_rated = Zero rated
tax-case-exempt = Tax exempt
tax-case-small_business = Small business (§ 19 UStG)
tax-case-reverse_charge = Reverse charge (§ 13b UStG)
tax-case-intra_community = Intra-community supply
tax-case-export = Export outside the EU
tax-case-not_taxable = Not taxable in Germany
tax-case-legacy = Before line items
tax-case-note-standard = Each line has its own rate: 19 %, 7 %, zero or exempt.
tax-case-note-zero_rated = All lines at 0 %, e.g. solar systems under § 12 (3) UStG.
tax-case-note-exempt = All lines exempt; each line needs the reason (paragraph).
tax-case-note-small_business = No VAT is charged; the invoice names § 19 UStG.
tax-case-note-reverse_charge = The recipient owes the VAT; both VAT IDs are needed.
tax-case-note-intra_community = Tax-free supply to a business in another EU country; both VAT IDs are needed.
tax-case-note-export = Tax-free export of goods outside the EU.
tax-case-note-not_taxable = The service is taxable abroad, e.g. B2B services to non-EU businesses.
tax-case-note-legacy = Issued before invoices had lines and tax.
tax-category-S = standard
tax-category-Z = zero rated
tax-category-E = exempt
tax-category-AE = reverse charge
tax-category-K = intra-community
tax-category-G = export
tax-category-O = not taxable
unit-h = hours
unit-pcs = pieces
unit-day = days
unit-flat = flat
unit-short-h = h
unit-short-pcs = pcs
unit-short-day = d
unit-short-flat = flat
line-tax-19 = 19 %
line-tax-7 = 7 %
line-tax-zero = 0 %
line-tax-exempt = exempt

# Seller settings (ADR 40)
nav-settings = Settings
seller-intro = These details appear on every invoice. Before you can issue one, the name, the address, a VAT ID or tax number, the email, the phone and the IBAN have to be filled in.
seller-company-heading = Company and address
seller-tax-heading = Tax
seller-bank-heading = Bank and payment
seller-name = Company name
seller-email = Billing email
seller-email-help = Printed on invoices and used as the seller's electronic address in e-invoices.
seller-tax-number = Tax number
seller-small-business-label = Small business (§ 19 UStG)
field-iban = IBAN
field-bic = BIC
seller-small-business-help = Invoices then show no VAT and name § 19 UStG; new drafts start with that tax case.
seller-account-holder = Account holder
seller-terms-help = Days until due, when the customer has no terms of their own. Empty means 30.
seller-footer = Footer
seller-footer-help = Printed at the bottom of every invoice, e.g. the managing directors and the register court.
field-street = Street and number
field-postcode = Postcode
field-city = City
field-country = Country
field-country-help = Two-letter code, e.g. DE.
field-phone = Phone
field-vat-id = VAT ID
field-payment-terms = Payment terms (days)
billing-reference = Buyer reference
invoice-parties-heading = Parties
invoice-party-seller = From
invoice-party-buyer = To
invoice-attention = Attn. {$name}

## Validation error codes (i18n plan step 5; ftl key == error code)
external-id-required = external_id must not be empty
total-cents-negative = total_cents must not be negative
ordered-at-required = ordered_at must not be empty
line-name-required = line name must not be empty
line-quantity-positive = line quantity must be positive
line-price-negative = line unit_price_cents must not be negative
amount-cents-negative = amount_cents must not be negative
invoice-start-status = a new invoice starts as 'draft' or 'sent'
mode-invalid = mode must be one of: { $allowed }
base-url-required = base_url is required for fetch mode
base-url-internal = { $host } is an address inside the server's own network, and a source may not point there. Whoever runs this installation can allow it (TINY_ALLOW_INTERNAL_HOSTS=1).
fetch-token-other-server = the address names another server, and the stored fetch token is not sent there: enter the token again or clear it
base-url-invalid = base_url must start with http:// or https://
invoice-delete-not-draft = invoice { $number } is '{ $status }' — only draft invoices can be deleted; set it to 'cancelled' instead
invoice-transition-invalid = an invoice can't go from '{ $from }' to '{ $to }'
invoice-issued-locked = invoice { $number } has been issued — its lines, recipient and dates can no longer change
credit-note-status-fixed = a credit note's status doesn't change: it is a draft until issued
payment-date-invalid = the payment date must be a date (YYYY-MM-DD)
payment-amount-invalid = the amount must not be zero, and not out of range
payment-note-too-long = the payment note can have at most { $max } characters
payment-on-credit-note = payments are recorded on the invoice, not on its credit note
payment-not-issued = a draft can't be paid: issue it first
payment-refund-too-high = a refund can be at most what is owed back to the customer
credit-of-credit-note = a credit note can't be corrected by another credit note
credit-not-issued = a draft has nothing to correct: change or delete it instead
credit-legacy = this invoice was issued before invoices had lines, so it can't get a credit note here
credit-fully-credited = this invoice has been credited in full already
credit-full-after-partial = this invoice already has a credit note: create a partial one for what is left
credit-exceeds-invoice = a credit note can take back at most what the invoice charged, per tax rate, less earlier credit notes
credit-amount-invalid = a credit note must take something back
line-text-required = line { $line }: the description must not be empty
line-text-too-long = line { $line }: the description can have at most { $max } characters
line-quantity-invalid = line { $line }: the quantity must be more than zero, with at most three decimals
line-unit-invalid = line { $line }: the unit must be hours, pieces, days or flat
line-price-invalid = line { $line }: the unit price is out of range
line-tax-invalid = line { $line }: the tax must be 19, 7, zero or exempt
line-source-invalid = line { $line }: unknown source
line-exemption-reason-required = line { $line } is exempt: give the reason (the paragraph) for it
currency-invalid = the currency must be a three-letter ISO code such as EUR
tax-case-invalid = the tax case must be one of: { $allowed }
service-period-invalid = the service period must be two dates, the start not after the end
note-too-long = the note can have at most { $max } characters
lines-too-many = an invoice can have at most { $max } lines
invoice-recipient-required = pick a company or a contact the invoice is for
invoice-lines-required = an invoice needs at least one line before it is issued
invoice-service-period-required = an invoice needs its service period before it is issued
invoice-issue-required = a draft is sent by issuing it
invoice-recipient-unresolved = the recipient can't be found in tiny-crm right now, so the invoice can't be issued; try again when tiny-crm is reachable
order-has-invoice = this order already has an invoice
field-too-long = a field can have at most { $max } characters
footer-too-long = the footer can have at most { $max } characters
country-invalid = the country must be a two-letter code such as DE
vat-id-invalid = the VAT ID must start with the country code, e.g. DE123456789
iban-invalid = the IBAN is not valid; check its digits
bic-invalid = the BIC must have 8 or 11 letters and digits
payment-terms-invalid = payment terms are a number of days from 0 to { $max }
seller-name-missing = the seller settings have no company name yet; fill them in under Settings
seller-address-missing = the seller settings need a full address (street, postcode, city, country)
seller-tax-id-missing = the seller settings need a VAT ID or a tax number
seller-email-missing = the seller settings need a billing email
seller-bank-missing = the seller settings need a valid IBAN
seller-phone-missing = the seller settings need a phone number (XRechnung requires a seller contact)
seller-vat-id-missing = tax-free supplies abroad need the seller's VAT ID in the seller settings
invoice-send-not-issued = only issued invoices can be sent
invoice-send-no-mailbox = no sending mailbox is set in the seller settings
invoice-send-no-einvoice = this invoice was issued before seller and buyer were recorded, so it has no PDF to send
invoice-send-failed = the invoice was not sent: { $value }
seller-small-business = the seller is a small business (§ 19 UStG): use the tax case "Small business"
seller-not-small-business = the tax case "Small business" needs a seller marked as a small business
buyer-address-missing = the recipient needs a full billing address in tiny-crm (name, street, postcode, city, country)
buyer-email-missing = the recipient needs an invoice email in tiny-crm
buyer-vat-id-missing = this tax case needs the recipient's VAT ID in tiny-crm

# E-invoice (ADR 41): notes and reasons in the document
einvoice-reason-small_business = No VAT charged as a small business under § 19 UStG.
einvoice-reason-zero_rated = Zero-rated under § 12 (3) UStG.
einvoice-reason-exempt = Tax-exempt service.
einvoice-reason-reverse_charge = Reverse charge: the recipient owes the VAT.
einvoice-reason-intra_community = Tax-exempt intra-community supply (§ 4 No. 1b, § 6a UStG).
einvoice-reason-export = Tax-free export delivery (§ 4 No. 1a, § 6 UStG).
einvoice-reason-not_taxable = Not taxable in Germany.
einvoice-payment-terms = Payable without deduction by { $date }.
einvoice-credit-terms = Credited against invoice { $number } or refunded.
invoice-download-xrechnung = XRechnung (XML)
invoice-download-xrechnung-help = The e-invoice to EN 16931, e.g. for public-sector portals.

# Invoice PDF (ADR 42); the document itself is German, these keep parity
pdf-title = Invoice { $number }
pdf-number = Invoice number
pdf-date = Invoice date
pdf-service-period = Service period
pdf-buyer-vat-id = Your VAT ID
pdf-col-pos = No.
pdf-col-text = Description
pdf-col-qty = Qty
pdf-col-unit = Unit
pdf-col-price = Unit price
pdf-col-tax = VAT
pdf-col-net = Amount
pdf-col-page = Page
pdf-col-of = of
pdf-net = Net total
pdf-tax-line = plus VAT { $rate } on { $base }
pdf-gross = Invoice total
pdf-payment = Please transfer { $amount } by { $date }, quoting invoice number { $number }.
pdf-credit-title = Credit note { $number }
pdf-credit-number = Credit note number
pdf-credit-date = Credit note date
pdf-credit-corrects = Corrects invoice
pdf-credit-corrects-value = { $number } of { $date }
pdf-credit-gross = Credit total
pdf-credit-payment = We credit { $amount } against invoice { $invoice }; if it has been paid already, we refund the amount.
pdf-quote-title = Quote { $number }
pdf-quote-number = Quote number
pdf-quote-date = Quote date
pdf-quote-valid-until = Valid until
pdf-quote-gross = Quote total
pdf-quote-closing = This quote is valid until { $date }.
invoice-download-pdf = Invoice PDF (ZUGFeRD)
invoice-download-pdf-help = The PDF with the e-invoice inside: what you send to the customer.

# Sending invoices by email (ADR 43)
seller-send-heading = Sending invoices
seller-send-mailbox = Send from mailbox
seller-send-none = None (download and send by hand)
seller-send-help = A tiny-crm mailbox; its login, Sent folder and address are used. Mailboxes are set up in tiny-crm.
seller-send-crm-down = tiny-crm can't be reached right now, so its mailboxes can't be listed.
seller-send-not-ready = not ready
invoice-send-heading = Email
invoice-send-to = To
invoice-send-xml = Also attach the XRechnung XML
invoice-send-help = The PDF always goes along; it carries the e-invoice. Public-sector buyers usually want the XML as well.
invoice-send-button = Send by email
invoice-send-again = Send again
invoice-send-no-mailbox-hint = Mails can't be sent from here yet, because no mailbox has been chosen for them.
invoice-send-settings-link = Choose a mailbox in the settings
invoice-send-when = When
invoice-send-result = Result
invoice-send-ok = sent
invoice-send-failed-label = failed
invoice-sent-pdf = PDF
invoice-sent-with-xml = PDF and XML
invoice-notice-mailed = The invoice was sent.
invoice-mail-subject = Invoice { $number } from { $seller }
invoice-mail-greeting = Hello,
invoice-mail-text = please find attached our invoice { $number } for { $amount }, payable by { $date }.
invoice-mail-einvoice = The PDF contains the e-invoice (ZUGFeRD/XRechnung).
invoice-mail-closing = Kind regards
credit-mail-subject = Credit note { $number } from { $seller }
credit-mail-text = please find attached our credit note { $number } for { $amount }, which corrects invoice { $invoice }.

# Slash commands in the search bar (ADR 48)
command-invoice-new = New invoice
command-invoice-new-keywords = invoice, add invoice, bill

# Service types, bill rates, rounding (customer-billing step 5)
rates-title = Rates
rates-nav = Service types and rates
rates-nav-seller = Seller and sending
rates-intro = Here you set what customers pay per hour or unit, depending on the kind of work. The most specific rate always wins, so a rate for a customer and project comes first, then one for the customer, then one for the service type and finally the general rate. A new price is a new rate from a later date, which is why invoices keep the price they had.
rates-save = Save
services-heading = Service types
services-none = No service types yet. Add the kinds of work you bill at different prices, such as consulting or travel time.
services-name = Name
services-archived = archived
services-new = New service type
services-placeholder = e.g. Consulting
services-add = Add
services-help = People pick a service type for their hours in tiny-time and for invoice lines. Archived ones are no longer offered but stay on what used them.
rates-heading = Rates
rates-none = No rates yet. Start with a general rate for all customers.
rates-customer = Customer
rates-project = Project
rates-service = Service type
rates-price = Price
rates-valid-from = Valid from
rates-used = used
rates-used-help = An invoice line used this rate, so it stays. For a new price, add a rate from a later date.
rates-delete-confirm = Delete this rate? New invoices then use the next rate that applies.
rates-delete = Delete rate
rates-all-customers = All customers
rates-no-project = No project
rates-all-services = All service types
rates-crm-down = tiny-crm can't be reached right now, so customers can't be picked and show by number.
rates-projects-down = tiny-projects can't be reached right now, so projects can't be picked.
rates-add = Add rate
rates-help = A project rate is for the project's customer. Rates are per currency; an invoice uses the rates in its own currency.
rounding-heading = Rounding of hours
rounding-default = Default
rounding-step-label = Step
rounding-step = { $minutes } min
rounding-rule = Rounding
rounding-remove = Use the default
rounding-company = Customer
rounding-mode-label = Rounding
rounding-add = Set for customer
rounding-help = Hours are rounded up to the step when billing runs turn them into invoice lines: each entry on its own, or the sum per line.
rounding-mode-entry = per entry
rounding-mode-line = per line, after summing
service-name-required = the service type needs a name
service-unit-invalid = the unit must be hours, pieces, days or flat
service-name-taken = there's already a service type with this name
service-type-unknown = unknown service type
rate-project-needs-company = a project rate needs the project's customer; pick the customer too
rate-amount-invalid = the price must be zero or more, and not out of range
rate-valid-from-invalid = "valid from" must be a date
rate-in-use = an invoice line used this rate, so it stays; add a new rate from a later date instead
rate-duplicate = there's already a rate for this customer, project and service type from this date
rounding-mode-invalid = rounding is per entry or per line
rounding-step-invalid = the step is 1, 6, 15 or 30 minutes
company-invalid = unknown customer
rate-missing = line { $line }: no rate applies for { $service } on { $day }; enter a price



# Billing runs (customer-billing step 6)
billing-title = Bill hours
billing-action = Bill hours
billing-intro = Approved, billable hours from tiny-time become one draft invoice for a customer. They're priced by the rates and rounded; tiny-time marks them billed on the draft. Deleting the draft, or removing its lines, gives the hours back.
billing-what = Customer and period
billing-pick-customer = Pick a customer
billing-all-projects = All projects
billing-from = From
billing-to = To
billing-group-label = One line per
billing-group-service = service type
billing-group-task = task
billing-group-employee = employee
billing-group-project = project
billing-group-entry = entry
billing-preview = Preview
billing-preview-heading = Preview
billing-none = No approved, unbilled hours for this customer in this period.
billing-period = Period
billing-recorded = Recorded (h)
billing-billed = Billed (h)
billing-total = Total
billing-entries = { $count ->
    [one] 1 entry
   *[other] { $count } entries
    }
billing-rounding = Hours rounded up: { $rule }
billing-create = Create draft invoice
billing-create-help = You check the draft and issue it from there.
billing-unpriced-block = { $count ->
    [one] 1 entry has no rate yet.
   *[other] { $count } entries have no rate yet.
    }
billing-unpriced-heading = Hours without a rate
billing-unpriced-help = No rate applies to these hours on their day, so the run can't bill them yet.
billing-to-rates = Add a rate
billing-date = Date
billing-hours = Hours
billing-who = Who
billing-work-col = Work
billing-work = Work
billing-no-project = No project
invoice-notice-billed = Draft created from the hours. tiny-time marked them billed on it.
billing-company-required = pick a customer
billing-period-invalid = the period needs a start and an end, the start first
billing-group-invalid = lines are per service type, task, employee, project or entry
billing-unpriced = { $count ->
    [one] 1 entry has no rate that applies; add a rate first
   *[other] { $count } entries have no rate that applies; add a rate first
    }
billing-nothing = there are no approved, unbilled hours to bill in this period
billing-conflict = some of these hours were billed meanwhile; look at the preview again
billing-time-down = tiny-time or an app it needs (such as tiny-projects) can't be reached right now, so hours can't be billed or given back; try again later
billing-time-off = tiny-time is switched off, so hours can't be billed or given back. An admin can switch the app on again.
billing-project-hidden = this project does not exist or you may not see it
billing-entries-fixed = lines can't take other time entries; run a new billing for them

# Receipts billed on (ADR 102)
receipt-already-billed = this receipt is already billed on invoice { $number }
receipt-other-currency = this invoice is in { $currency }; the receipt needs a draft in its own currency
receipt-line-invalid = a receipt needs an amount other than zero and an invoice, not a credit note
receipt-line-text = the text of the line is missing or longer than { $max } characters
receipt-lines-fixed = lines can't take other receipts; bill them on from tiny-books
line-receipt-view = View receipt

# Payment reminders (plan reminders-recurring.md, R1, R2)
reminders-title = Reminders
reminders-action = Reminders
reminders-intro = This page lists the issued invoices that are past their due date and still have an amount open. You send each level yourself, starting with the payment reminder and followed by the 1st and 2nd dunning notice. Each mail names the open amount and a new deadline 7 days out, and the invoice is attached as a PDF.
reminders-empty = No overdue invoices.
reminders-open = Open
reminders-last-heading = Last sent
reminders-none-yet = nothing yet
reminders-last = { $level } on { $date }
reminders-days-overdue = { $days ->
    [one] 1 day overdue
   *[other] { $days } days overdue
}
reminders-send = Send { $level }
reminders-sent = The { $level } was sent.
reminders-all-sent = all levels sent
reminders-wait = next level after { $date }
reminder-level-1 = payment reminder
reminder-level-2 = 1st dunning notice
reminder-level-3 = 2nd dunning notice
reminder-not-overdue = This invoice is not overdue or is already paid.
reminder-all-sent = Every reminder level has been sent for this invoice.
reminder-level-changed = This reminder level has already been sent. Nothing was sent again; the list shows what comes next.
reminder-too-early = The last reminder gave the customer until { $date } to pay. The next level can be sent after that.
reminder-in-progress = This reminder is being sent right now. Nothing was sent twice.
reminder-mail-subject-1 = Payment reminder for invoice { $number } from { $seller }
reminder-mail-subject-2 = 1st dunning notice for invoice { $number } from { $seller }
reminder-mail-subject-3 = 2nd dunning notice for invoice { $number } from { $seller }
reminder-mail-text-1 = it may have slipped through: our invoice { $number } was due on { $due }, and { $amount } is still open. Please pay the amount by { $deadline }. The invoice is attached again.
reminder-mail-text-2 = despite our payment reminder, we have not yet received payment for invoice { $number }, due on { $due }. { $amount } is open. Please pay the amount by { $deadline }.
reminder-mail-text-3 = our invoice { $number }, due on { $due }, is still open despite a reminder and a dunning notice: { $amount }. Please pay the amount by { $deadline } at the latest. After that we will have to take further steps.
reminder-mail-settled = If you have paid in the meantime, please disregard this message.

# Recurring invoices (plan reminders-recurring.md, R3–R5)
recurring-title = Recurring invoices
recurring-action = Recurring
recurring-intro = A series repeats an invoice every month, quarter or year. On the day, tiny-orders drafts it by itself; you check the draft and issue it. A series starts on an invoice's page with “Repeat as a series”.
recurring-empty = There are no series yet. You start the first one on the page of an invoice.
recurring-run = Draft due invoices now
recurring-drafted = { $count ->
    [0] Nothing due, no draft made.
    [one] 1 draft made.
   *[other] { $count } drafts made.
}
recurring-notice-saved = The series was saved.
recurring-notice-deleted = The series was deleted; its invoices stay.
recurring-schedule = Schedule
recurring-next-heading = Next draft
recurring-next = Period { $period }, drafted on { $date }
recurring-paused = paused
recurring-interval = Interval
recurring-interval-month = monthly
recurring-interval-quarter = quarterly
recurring-interval-year = yearly
recurring-timing = Billing
recurring-timing-advance = in advance (on the period's first day)
recurring-timing-arrears = in arrears (on the day after the period)
recurring-start = First period starts on
recurring-new-heading = New recurring invoice
recurring-name-placeholder = e.g. Acme maintenance
recurring-template-heading = Template
recurring-template-help = Recipient, currency, tax case, note and lines come from an invoice. To change them, edit a draft of the series and choose “Use this invoice for the series” there.
recurring-form-help = Each draft gets its service period and a due date from the customer's payment terms. Nothing is issued or sent without you.
recurring-locked-help = Interval and start are fixed once the first draft exists.
recurring-pause = Paused (no new drafts)
recurring-save = Save
recurring-create = Create series
recurring-delete = Delete series
recurring-delete-confirm = Delete this series? Its drafts and invoices stay.
recurring-invoices-heading = Invoices of this series
recurring-draft-label = Draft
recurring-panel-heading = Series
recurring-from-series = Drafted by the series
recurring-take-template = Use this invoice for the series
recurring-take-template-help = The series' next drafts get this invoice's recipient, lines and note.
recurring-repeat = Repeat as a series
recurring-repeat-help = Drafts this invoice again every month, quarter or year.
invoice-notice-template_taken = The series now uses this invoice as its template.
recurring-interval-invalid = Interval must be one of { $allowed }.
recurring-timing-invalid = Billing must be one of { $allowed }.
recurring-from-credit-note = A credit note can't become a series.
recurring-schedule-locked = Interval and start can't change after the first draft.

# Bank matching (plan bank-matching.md)
bank-title = Bank matching
bank-action = Bank
bank-through = Bank data up to { $date }
bank-import-heading = Import a statement
bank-file = Statement files
bank-file-help = From your online banking: CAMT files (.xml), up to { $max } MB each, or one CSV file. Use CAMT if your bank has it. Only incoming payments and refunds you owe are stored here, and the file itself is not kept. Importing the same days twice adds nothing.
bank-file-books-help = Other outgoing payments are passed on to Tiny Books to find their receipts, provided that you manage receipts there.
bank-import = Import
bank-imported = { $count ->
    [0] Nothing new in this statement.
    [one] 1 incoming payment added.
   *[other] { $count } incoming payments added.
}
bank-imported-known = { $count ->
    [one] 1 was already there.
   *[other] { $count } were already there.
}
bank-imported-outgoing = { $count ->
    [one] 1 outgoing payment was not stored.
   *[other] { $count } outgoing payments were not stored.
}
bank-imported-pending = { $count ->
    [one] 1 entry is still pending at the bank and was left out. It comes with a later statement.
   *[other] { $count } entries are still pending at the bank and were left out. They come with a later statement.
}
bank-other-account = This statement is from another account than the one in the settings. If that was a mistake, set its payments aside.
bank-view-open = To do
bank-view-matched = Assigned
bank-view-set-aside = Set aside
bank-more = Only { $count } payments per section are shown. The rest follow once these are done.
bank-empty-first = No statement has been imported yet. Once you import one, you see here which invoices were paid.
bank-empty-open = Every payment is assigned, so there is nothing left to do here.
bank-empty-view = There are no payments in this view.
bank-sure = Sure matches
bank-sure-help = Invoice number and amount fit
bank-likely = Please check
bank-likely-help = Confirm each one
bank-unclear = No matching invoice
bank-unclear-help = Assign it yourself or set it aside
bank-confirm = Confirm
bank-confirm-ticked = Confirm ticked payments
bank-confirm-named = Confirm { $amount } for { $numbers }
bank-confirmed = { $count ->
    [one] 1 payment assigned.
   *[other] { $count } payments assigned.
}
bank-rest = { $amount } of it is not assigned yet
bank-reason-number-amount = Number and amount fit
bank-reason-number = Names the invoice, but { $open } is open
bank-reason-payer = Amount and payer fit
bank-reason-payer-several = Amount and payer fit several invoices; this one is due first
bank-reason-by-hand = Already recorded by hand on { $date }; it is only linked, not recorded again
bank-hint-settled = Names { $numbers }, where nothing is open
bank-hint-same-amount = Same amount open on { $numbers }
bank-other = Something else
bank-assign = Assign
bank-assign-number = Invoice number
bank-set-aside = Not an invoice
bank-set-aside-confirm = Set this payment aside? Its payer and text are deleted here.
bank-set-aside-help = Payer and text of these payments were deleted. If you take one back, the next import of its statement brings them back.
bank-take-back = Take back
bank-undo-help = Undoing deletes the payments recorded here from their invoices. Payments you entered by hand before stay there.
bank-from-bank = Bank
bank-file-missing = Choose a file first.
bank-file-too-large = The file is too large. Up to { $max } MB per file.
bank-file-zip = This is a ZIP file. Unpack it and import the .xml files in it.
bank-file-not-camt = This XML file is not a CAMT statement. Look for “CAMT.053” or “CAMT.052” in your bank's download.
bank-file-invalid = This statement has an entry without a readable date or amount. Nothing was imported.
bank-file-too-many = This file has more than { $max } entries. Export a shorter period.
bank-set-aside-done = This payment has been set aside.
bank-already-assigned = This payment has already been assigned, or less of it is left than shown.
bank-match-stale = This suggestion no longer applies. The list shows the current state.
bank-currency-differs = Invoice { $number } is in another currency.
bank-invoice-settled = Less is open on invoice { $number } than this payment would record. Nothing was recorded for it.
bank-invoice-unknown = There is no invoice “{ $value }”.
bank-file-excel = This is an Excel file. Save it as CSV, or export CAMT or CSV from your online banking.
bank-file-pdf = This is a PDF. Export the statement as CAMT or CSV from your online banking.
bank-imported-similar = { $count ->
    [one] 1 payment was left out: one with its day and amount is already there from another file, in other words.
   *[other] { $count } payments were left out: ones with their day and amount are already there from another file, in other words.
}
bank-take-similar = Also import payments that seem to be there already
bank-csv-title = Check the CSV file
bank-csv-preview = This is how the file was read
bank-csv-preview-help = Nothing is stored yet
bank-csv-new = { $count ->
    [0] No new incoming payments.
    [one] 1 new incoming payment.
   *[other] { $count } new incoming payments.
}
bank-csv-outgoing = { $count ->
    [one] 1 outgoing payment will not be stored.
   *[other] { $count } outgoing payments will not be stored.
}
bank-csv-outgoing-books = { $count ->
    [one] 1 outgoing payment will be passed on to Tiny Books, where you can match it with its receipt.
   *[other] { $count } outgoing payments will be passed on to Tiny Books, where you can match them with their receipts.
}
bank-imported-books = { $count ->
    [one] 1 outgoing payment was passed on to Tiny Books and waits there for its receipt.
   *[other] { $count } outgoing payments were passed on to Tiny Books and wait there for their receipts.
}
bank-imported-books-known = { $count ->
    [one] 1 outgoing payment was already in Tiny Books.
   *[other] { $count } outgoing payments were already in Tiny Books.
}
bank-imported-books-similar = { $count ->
    [one] Tiny Books left out 1 outgoing payment, because one of the same day and amount is already there from another file, only worded differently.
   *[other] Tiny Books left out { $count } outgoing payments, because ones of the same day and amount are already there from another file, only worded differently.
}
bank-imported-books-failed = Outgoing payments could not all be passed on to Tiny Books, because it isn't answering right now. If you use it, import the same statement again later, and what is missing will be added.
bank-csv-unreadable = These rows can't be read and will be left out: { $rows }. Check the columns below.
bank-csv-known = already there
bank-csv-more = { $count ->
    [one] 1 more like these.
   *[other] { $count } more like these.
}
bank-csv-other-account = This file is from another account than the one in the settings.
bank-csv-similar = Probably there already
bank-csv-similar-help = Payments with this day and amount are there from another file, in other words. Tick only what is really a second payment.
bank-csv-columns = Columns
bank-csv-columns-help = Say what each column is and update the preview. The app remembers it for the next file with these columns.
bank-csv-remembered = These are the columns as you imported this kind of file last time.
bank-csv-column = Column
bank-csv-column-unnamed = Column { $n }
bank-csv-sample = Example
bank-csv-meaning = What it is
bank-csv-update = Update preview
bank-csv-delimiter = Separator
bank-csv-delimiter-comma = Comma
bank-csv-delimiter-semicolon = Semicolon
bank-csv-delimiter-tab = Tab
bank-csv-order = Dates like 03/04/2027
bank-csv-order-choose = Please choose
bank-csv-order-day-first = 3 April (day first)
bank-csv-order-month-first = 4 March (month first)
bank-csv-date-order = The dates in this file can be read two ways. Choose below whether the day or the month comes first.
bank-csv-one-file = Import CSV files one at a time.
bank-csv-no-date = No column is the booking date yet. Choose it below.
bank-csv-no-amount = No column is the amount yet. Choose it below.
bank-csv-two-amounts = Choose either one amount column, or money in and money out, not both.
bank-csv-field-twice = “{ $field }” is chosen for two columns. Only the purpose can be several.
bank-csv-no-rows = No payments were found with these columns. Check the date and the amount below.
bank-field-ignore = Ignore
bank-field-date = Booking date
bank-field-amount = Amount
bank-field-direction = Plus or minus (debit/credit)
bank-field-credit = Money in
bank-field-debit = Money out
bank-field-currency = Currency
bank-field-name = Payer
bank-field-iban = Payer's IBAN
bank-field-purpose = Purpose
bank-field-account = Own account
bank-field-status = Status (booked or pending)
bank-imported-refunds = { $count ->
    [one] 1 refund you owed was added.
   *[other] { $count } refunds you owed were added.
}
bank-csv-refunds = { $count ->
    [one] 1 new refund that you owed.
   *[other] { $count } new refunds that you owed.
}
bank-refund = Refund
bank-reason-number-refund = Names the invoice, but { $open } is owed back
bank-refund-settled = Less is owed back on invoice { $number } than this refund would record. Nothing was recorded for it.
bank-split = Several invoices
bank-split-title = Assign to several invoices
bank-split-left = { $amount } to assign
bank-split-number = Invoice number, line { $n }
bank-split-amount = Amount, line { $n }
bank-split-help = Without an amount, the app takes what is open on the invoice. What is left of the payment stays in the list.
bank-split-more = Another line
bank-split-overpayment = Record more on an invoice than is open. You then owe the customer the difference.
bank-split-twice = Each invoice can only be there once.
bank-split-too-much = That is more than is left of this payment.
bank-split-nothing-left = The other amounts use up the payment. Nothing is left for invoice { $number }.
bank-match-empty = Enter at least one invoice.
bank-undo = Undo
bank-undo-confirm = Undo this assignment? The payments recorded with it are deleted from their invoices.
bank-not-assigned = Nothing of this payment is assigned.
bank-csv-unknown = The columns of this CSV file are not known yet. Import one such file on the bank page first.
bank-csv-row-unreadable = Row { $row } can't be read. Import this file on the bank page to see why.
bank-view-unknown = There is no view “{ $value }”.
bank-field-payee = Payee (for refunds)

# Quotes (ADR 64)
nav-quotes = Quotes
quotes-empty = There are no quotes yet. You write a quote with the same lines as an invoice, and once the customer says yes, it becomes the invoice draft.
quotes-empty-reader = There are no quotes yet.
quotes-empty-view = There are no quotes in this view.
quotes-open-sum = Open and still valid:
quotes-view-current = Current
quotes-view-draft = Drafts
quotes-view-open = Open
quotes-view-expired = Expired
quotes-view-replaced = Replaced
quote-status-draft = Draft
quote-status-open = Open
quote-status-expired = Expired
quote-status-accepted = Accepted
quote-status-declined = Declined
quote-status-replaced = Replaced
quote-heading = Quote { $number }
quote-back = all quotes
quote-new-action = New quote
quote-new-intro = Pick who the quote is for. You add the lines on the next page.
quote-title = What it is about
quote-title-help = Printed as a heading on the quote, e.g. “Website relaunch”.
quote-valid-until = Valid until
quote-valid-until-help = { $days ->
    [one] Empty means one day from finalising.
   *[other] Empty means { $days } days from finalising.
}
quote-text-before = Text before the lines
quote-text-after = Text after the lines
quote-finalise = Finalise
quote-finalise-help = Finalising saves first, assigns the number and locks the quote. Nothing is sent.
quote-delete-draft = Delete quote draft
quote-delete-confirm = Delete this quote draft?
quote-no-lines = This quote has no lines yet.
quote-download-pdf = Quote PDF
quote-new-version = New version
quote-new-version-help = A finalised quote no longer changes. A new version starts as a draft with the same content; until it is finalised, this one still counts.
quote-versions = Versions
quote-finalised-on = Finalised
quote-meta-finalised = dated
quote-meta-valid-until = valid until
quote-replaces-hint = This is a new version. Once finalised, it replaces { $number }.
quote-replaces-blocked = This draft can no longer replace { $number }: that quote has been accepted in the meantime. Take the answer back there, or delete this draft.
quote-next-draft = A new version is being written:
quote-next-final = Replaced by:
quote-notice-saved = Draft saved.
quote-notice-finalised = Quote finalised.
quote-notice-version = New version created as a draft.
quote-locked = quote { $number } is finalised and can no longer change; start a new version instead
quote-no-new-version = quote { $number } can't get a new version: only open and declined quotes can
quote-text-too-long = a text on a quote has at most { $max } characters
quote-valid-until-invalid = the valid-until date is not a date
quote-valid-until-past = the valid-until date is in the past; pick a later one or leave it empty
quote-valid-days-invalid = the validity is a number of days from 1 to { $max }
quote-recipient-required = pick a company or contact the quote is for
quote-recipient-unresolved = the recipient can't be found in tiny-crm right now, so the quote can't be finalised; the draft is saved, try again when tiny-crm is reachable
quote-lines-required = a quote needs at least one line before it is finalised
quote-changed = someone else just changed the recipient; check the draft, then finalise it
quote-replaces-accepted = the version this draft would replace has been accepted or replaced in the meantime
seller-quote-days = Valid for (days)
seller-quote-days-help = From the day you finalise the quote. Empty means 30.
seller-quote-texts = Texts before and after the lines
seller-quote-texts-help = Every new quote starts with these; you can change them in the draft.

# Quotes: sending, answer, invoice
quotes-view-accepted = Accepted
quotes-view-declined = Declined
quote-notice-mailed = Quote sent.
quote-notice-accepted = Recorded as accepted.
quote-notice-declined = Recorded as declined.
quote-notice-undone = Answer taken back. The quote is open again.
quote-send-help = The PDF goes along as an attachment.
quote-send-expired = quote { $number } has expired; start a new version with a new date and send that
quote-send-status = quote { $number } can't be sent: only open and accepted quotes can
quote-send-failed = the quote was not sent: { $value }
quote-answer-heading = The customer's answer
quote-answer-date = Answered on
quote-answer-note = Note
quote-answer-note-help = For example “by phone” or “email from Ms Kern”. Only visible internally.
quote-accept = Record as accepted
quote-decline = Record as declined
quote-expired-hint = The quote was valid until { $date }.
quote-accept-expired-label = Accept although it has expired
quote-answer-accepted = Accepted
quote-answer-declined = Declined
quote-answer-line = { $answer } on { $date }.
quote-answer-line-by = { $answer } on { $date }, recorded by { $by }.
quote-answer-undo = Take the answer back
quote-not-open = quote { $number } is not open; an answer can only be recorded for an open quote
quote-answer-date-invalid = the day of the answer is not a date
quote-answer-date-range = the day of the answer lies between the quote's date and today
quote-accept-expired = the quote had expired by that day; tick the box if you honour it anyway (accept_expired)
quote-not-answered = no answer is recorded for quote { $number }
quote-not-accepted = quote { $number } can't become an invoice: it is not accepted
quote-has-invoice = this quote already has invoice { $invoice }
quote-invoice-heading = Invoice
quote-invoice-create = Create invoice draft
quote-invoice-help = The draft takes over recipient, lines and prices. You enter the service period there.
quote-invoice-none = No invoice yet.
quote-invoice-note = As per quote { $number } of { $date }.
quote-mail-subject = Quote { $number } from { $seller }
quote-mail-text = please find attached our quote { $number } for { $amount }. It is valid until { $date }.
quote-mail-questions = If you have any questions, just reply to this email.
invoice-meta-quote = Quote
invoice-notice-from-quote = Invoice draft created from the quote. It still needs the service period.

# Quotes, step 3: deal, project, command bar (ADR 64)
command-quote-new = New quote
command-quote-new-keywords = quote, add quote, offer, estimate
quote-deal = Deal
quote-deal-to-proposal = Move the deal to “Proposal”
quote-deal-to-won = On a yes, move the deal to “Won”
quote-deal-proposal = The deal is now at “Proposal”.
quote-deal-won = The deal is now at “Won”.
quote-deal-failed = The deal was not changed: tiny-crm didn't take the new stage. Set it there yourself.
quote-notice-project = Project created.
quote-project-heading = Project
quote-project-create = Create project
quote-project-help = Created in tiny-projects with the quote's title and customer.
quote-project-budget = Hour budget from the lines in hours: { $hours } h.
quote-project-not-accepted = quote { $number } can't become a project: it is not accepted
quote-has-project = this quote already has a project
quote-project-forbidden = no project was created: you may not create projects in tiny-projects
quote-project-failed = no project was created: tiny-projects can't be reached or refused it; try again later
quote-billed-twice = { $hours } billable hours are booked on this quote's project. If they are billed through a billing run, don't make an invoice from the quote as well.
quote-billed-twice-unknown = tiny-time can't be reached. Check whether hours on this quote's project are billed through a billing run, so the work isn't billed twice.
