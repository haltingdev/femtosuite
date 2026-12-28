# tiny-books (ADR 85), English.

nav-receipts = Receipts
nav-settings = Settings

save = Save
delete = Delete

command-go-categories = Receipt categories

upload-heading = Hand in receipts
upload-help = Choose photos or PDFs of receipts and invoices, or the XML files of e-invoices. Every file becomes a receipt of its own, and each may have up to { $max } MB.
upload-choose = Files
upload-submit = Upload
upload-camera = Take a photo
upload-busy = Uploading …
upload-some-refused = These files could not be taken:
upload-no-file = Choose at least one file.
upload-broken = The upload stopped before it was complete, so part of it may be missing. Please look at which receipts have arrived and upload the others again.
upload-failed = This file could not be stored because something went wrong on our side. Please try it again.
too-many-files = One upload can hold at most { $max } files. The ones before this file have arrived, so please upload the rest separately.
file-empty = This file is empty.
file-too-large = This file is too large.
file-type = This is not a file type we can keep as a receipt. Please use a PDF, a photo as JPEG or PNG, or the XML file of an e-invoice.
files-full = The storage for files is full. Somebody has to make room in the files app before new receipts can be stored.
files-unavailable = The originals are kept in the files app, and it does not answer right now. Nothing was stored or changed, so please try again in a moment.
file-missing = The original of this receipt is no longer in the files app, not even for us. As long as it is missing, the receipt can't be checked.
file-locked = The original of this receipt is locked because the receipt has been checked.
file-changed = Somebody has replaced the original in the files app since this page was loaded. You are seeing the new one now, so please compare it with the details before you check the receipt.

tabs-label = Receipts by state
state-inbox = Inbox
state-checked = Checked
state-set_aside = Set aside
status-ready = Ready to check
status-incomplete = Incomplete
payment-open = To pay
payment-partly = Partly paid
payment-paid = Paid
duplicate-tag = Possible duplicate
column-by = Handed in by
column-status = Status
column-total = Total
filter-label = Filter receipts
filter-words = Supplier, number or note
filter-month = Month
filter-month-all = All months
filter-category-all = All categories
filter-apply = Filter
filter-clear = Clear filter
empty-inbox = No receipt is waiting here. Once you hand in a photo or a PDF, it shows up in this list until somebody has checked it.
empty-checked = No receipt has been checked yet. When a receipt in the inbox is complete and matches its original, it can be checked and then appears here.
empty-set_aside = Nothing has been set aside. Duplicates and files that are not receipts end up here.
empty-filtered = No receipt matches this filter.
pages-label = Pages
page-previous = Previous page
page-next = Next page
page-total = { $count ->
    [one] { $count } receipt
   *[other] { $count } receipts
}

notice-added = { $count ->
    [one] One receipt has arrived and is waiting in the inbox.
   *[other] { $count } receipts have arrived and are waiting in the inbox.
}
notice-photo = The photo is in the inbox, and you can take the next one right away.
notice-photo-open = Open this receipt
notice-saved = Saved.
notice-checked-next = The receipt has been checked, and this is the next one from the inbox.
notice-checked-last = The receipt has been checked, and nothing else is waiting in the inbox.
notice-set-aside = The receipt has been set aside.
notice-deleted = The receipt has been deleted. Its original stays in the trash of the files app for a while.
notice-reopened = The receipt is back in the inbox, where it can be corrected. Its original stays locked.

set-aside = Set aside
reopen = Reopen
delete-confirm = Delete this receipt? Everything typed in here is lost, and the original goes to the trash of the files app.
handed-in-by = Handed in by { $by } on { $at }.
checked-by = Checked by { $by } on { $at }.
receipt-unnamed = Receipt { $id }

original-heading = Original
original-open = Open in a new tab
original-download = Download
original-alt = Original { $name }
original-storing = The original is still being stored.
original-no-preview = This is an e-invoice in XML, which we can't show in a readable form. You can download it and open it in another program.
original-locked = The original is locked because this receipt has been checked. It can no longer be changed or deleted.

details-heading = Details
booked-label = Amount paid in { $currency }
booked-help = Enter what was actually taken from your account, which you find on the bank or card statement.
taxes-help = Enter a tax rate and one amount, and the others are worked out from them. If the receipt shows other cents, enter what is printed there.
rate = Rate in %
gross = Gross
tax = Tax
net = Net
rate-add = Another rate
category-none = Not chosen yet
project-none = No project
project-unnamed = Project { $id }
more-fields = Period, VAT ID and note
on-the-spot = This was paid on the spot, for example in cash or by card
save-and-check = Save and check
check-help = By checking, you confirm that these details match the original. After that, nobody can change or delete the original any more, even if the receipt is reopened later.
problems-heading = This is still open before the receipt can be checked:
rounding-note = At { $rate } % the receipt shows { $printed } tax and we get { $expected }. Such a small difference comes from rounding, so what is printed counts.
in-correction = This receipt had been checked before and is being corrected at the moment, which only people who manage receipts can do.
duplicate-text = This may be a duplicate. Please compare it with the following receipts and set one of them aside if it is the same purchase.
duplicate-same-file = the same file

payments-heading = Payments
payment-date = Paid on
payment-amount = Amount
payment-add = Add payment
payment-remove = Remove the payment of { $amount } from { $date }
payment-remove-confirm = Remove this payment? The history keeps a note of it.

history-heading = History
history-set = { $field } is now “{ $to }”.
history-cleared = { $field } was “{ $from }” and is now empty.
history-changed = { $field } was “{ $from }” and is now “{ $to }”.
event-handed_in = Handed in
event-changed = Changed
event-checked = Checked
event-reopened = Reopened
event-set_aside = Set aside
event-payment_added = Payment added
event-payment_removed = Payment removed
event-file_replaced = Original replaced in the files app

change-supplier = Supplier
change-vat-id = Supplier's VAT ID
change-number = Receipt or invoice number
change-date = Date
change-service-from = Period from
change-service-to = Period to
change-currency = Currency
change-total = Total to pay
change-booked = Amount paid
change-tax-case = Tax treatment
change-category = Category
change-project = Project
change-taxes = Tax by rate
change-note = Note
change-payment = Payment

tax-case-standard = Tax shown on the receipt
tax-case-small_business = Supplier is a small business and charges no tax
tax-case-exempt = Exempt from tax
tax-case-reverse_charge = We owe the tax (reverse charge)
tax-case-intra_community = Goods from another EU country
tax-case-import = Import from outside the EU
tax-case-no_deduction = Tax shown, but it can't be deducted

category-goods = Goods and materials
category-services = Services by others
category-software = Software and hosting
category-office = Office supplies
category-equipment = Equipment
category-telecom = Phone and internet
category-rent = Rent and utilities
category-travel = Travel
category-vehicle = Vehicles
category-meals = Meals and entertainment
category-advertising = Advertising
category-insurance = Insurance
category-fees = Fees and contributions
category-training = Training and books
category-other = Other

categories-help = People choose one of these categories for each receipt. You can give them other names, and empty the field to get the original name back. A category that is no longer offered stays on the receipts that already have it.
category-name-of = Name of the category { $name }
category-archived = No longer offered
category-save = Save the category { $name }
category-new = New category
category-add = Add category
category-name-required = Enter a name for the category.
category-unknown = This category does not exist.

receipt-changed = Somebody else has changed this receipt in the meantime. Please look at the current details before you go on, because yours have not been saved.
receipt-closed = This receipt can't be changed in its current state. If something has to be corrected, somebody who manages receipts can reopen it.
receipt-stays = This receipt has been checked before, so it can't be deleted any more. It can be set aside instead.
supplier-required = The supplier is missing.
date-required = The date of the receipt is missing.
total-required = The total is missing.
taxes-required = The tax rate is missing. If the receipt shows no tax, enter 0 as the rate.
total-mismatch = The amounts by tax rate add up to { $sum }, but the total is { $total }.
tax-mismatch = At { $rate } % the tax should be { $expected }, but { $printed } is entered.
tax-case-without-tax = With this tax treatment the supplier charges no tax, but an amount of tax is entered.
rate-required = An amount has no tax rate. Enter the rate that belongs to it, or 0 if no tax is charged.
rate-invalid = { $value } % is not a possible tax rate.
line-incomplete = The gross or net amount at { $rate } % is missing, because the tax alone is not enough to work it out.
line-sum-wrong = At { $rate } % net and tax add up to { $sum }, but { $gross } is entered as gross.
amount-too-large = This amount is too large.
too-many-rates = A receipt can have at most { $max } tax rates.
text-too-long = One of the texts is too long. At most { $max } characters fit in there.
date-invalid = “{ $value }” is not a date.
service-period-reversed = The period ends before it begins.
currency-invalid = Enter the currency with its three letters, for example EUR or USD.
tax-case-invalid = This tax treatment does not exist.
payment-zero = Enter an amount other than zero.

# E-invoices (ADR 87)
event-einvoice_read = Details taken from the e-invoice
einvoice-read = These details were read from the e-invoice. Please compare them with it before you check the receipt, and choose a category.
einvoice-read-embedded = These details come from the data inside this PDF. Please compare them with the page you see, because the two can differ if the supplier's program made a mistake.
einvoice-unreadable = This file presents itself as an e-invoice, but we could not read it. Please enter the details yourself, and ask the supplier for a corrected file if you need one.
einvoice-differs = These details no longer say the same as the e-invoice, so please look at them once more:
einvoice-view-help = This is what the e-invoice says, laid out for reading. The file itself is the original, and you can download it.
einvoice-credit-note = Credit note
einvoice-buyer = Customer
einvoice-due = Due on
einvoice-iban = Account (IBAN)
einvoice-prepaid = Already paid
einvoice-left = Still to pay
einvoice-line = Item
einvoice-quantity = Quantity
einvoice-more-lines = { $count ->
    [one] One more item is only in the file.
   *[other] { $count } more items are only in the file.
}

# Handover (ADR 88)
nav-handovers = Handover
command-go-handover = Hand over a month to the tax adviser
handovers-heading = Handover to the tax adviser
months-heading = Months
months-help = For each month you can create a ZIP file that holds the originals of all checked receipts and a list of them. It also includes receipts from earlier months that came in late, and those that have changed since you last handed them over.
months-undated = { $count ->
    [one] One receipt in the inbox has no date yet, so it doesn't show up in any month.
   *[other] { $count } receipts in the inbox have no date yet, so they don't show up in any month.
}
months-empty = There is no receipt with a date yet. As soon as you enter one, its month appears here.
month-open = Still in the inbox
month-handed-over = Handed over
month-not-yet = Not yet
month-news = { $count ->
    [one] { $count } new or changed
   *[other] { $count } new or changed
}
zip-make = Create ZIP
zip-make-for = Create the ZIP for { $month }
zip-download = Download ZIP
zip-download-of = Download the ZIP for { $month }
zip-files-unavailable = The originals are kept in the files app, and it does not answer right now. Please try the download again in a moment.
handover-made = The ZIP for this month is ready. You can send it to your tax adviser, and it stays available further down on this page.
handover-empty = No checked receipt belongs to this month, so there is nothing to hand over.
handovers-done = Handed over so far
handovers-empty = No month has been handed over yet.
handovers-empty-adviser = No month has been handed over yet. As soon as one is, you can download it here.
handover-created = Created
handover-supplements = From other months
handed-over-on = Handed over to the tax adviser on { $date }.
handed-over-changed = Handed over to the tax adviser on { $date } and changed since then, so it will be included in the next handover again.
changed-tag = Changed since handover
month-invalid = This is not a month.
empty-adviser = No receipt has been checked yet. Checked receipts appear here.

zip-name = Receipts
zip-folder-receipts = Receipts
zip-folder-supplements = Supplements
zip-list-receipts = Receipts
zip-list-supplements = Supplements
zip-list-open = Still open
csv-id = Receipt ID
csv-date = Date
csv-supplier = Supplier
csv-vat-id = VAT ID
csv-number = Number
csv-service-from = Period from
csv-service-to = Period to
csv-category = Category
csv-tax-case = Tax treatment
csv-rate = Tax rate in %
csv-net = Net
csv-tax = Tax
csv-gross = Gross
csv-currency = Currency
csv-booked = Amount paid in own currency
csv-paid = Payment status
csv-payments = Payments
csv-file = File
csv-reason = Remark
reason-late = Came in after its month had been handed over
reason-changed = Changed since it was handed over on { $date }
reason-withdrawn = Handed over on { $date } and withdrawn since, please don't book it

settings-categories = Categories
settings-adviser = Tax adviser
adviser-help = If your tax adviser should look at receipts online, invite them as a guest in the account app and put them into a group of their own. Guests in the group you choose here see all checked receipts with their originals and notes, and can download the months that were handed over. They can't change anything, and they don't see the inbox.
adviser-group = Group with read access
adviser-nobody = Nobody
adviser-group-gone = Group { $id }, which no longer exists
adviser-group-unknown = This group does not exist.
adviser-groups-unavailable = The groups come from the account app, and it does not answer right now. Please try again in a moment.

# Bank (ADR 98)
nav-bank = Bank
bank-heading = Payments and their receipts
bank-import-link = Import a statement
bank-views-label = Payments by status
bank-view-open = To do
bank-view-matched = Matched
bank-view-set_aside = Needs no receipt
bank-view-unknown = There is no such view.
bank-payee-unknown = Payee not given
bank-payment-name = { $amount } on { $date } to { $payee }
bank-rest = Still without a receipt: { $amount }
bank-more = Only the newest { $count } payments are shown.
bank-sure = Certain
bank-sure-help = The text of these payments names the receipt's number, and the amount is right as well. You can confirm them together, and if one of them looks wrong to you, untick it first.
bank-confirm-ticked = Confirm the selected ones
bank-likely = Likely
bank-likely-help = A good deal speaks for these receipts, but not everything. Please compare both sides before you confirm a payment.
bank-confirm = Confirm
bank-choose-other = Another receipt
bank-missing = Paid, but no receipt
bank-missing-help = We found no receipt for these payments. Usually it still has to be handed in, and then it appears here as a suggestion. Salaries, taxes and private spending need no receipt, so you can select them and take them off this list.
bank-choose = Choose a receipt
bank-set-aside = Needs no receipt
bank-set-aside-ticked = The selected ones need no receipt
bank-set-aside-confirm = Take this off the list? The payee and the text are deleted, and only the day and the amount remain.
bank-take-back = Put back
bank-undo = Undo the match
bank-undo-confirm = Undo the match? Payments that were recorded on the receipt by matching are removed again. What had been entered by hand before stays.
bank-empty-first = This is where every payment that still lacks a receipt will be listed. Import a bank statement in Tiny Orders to begin, because the outgoing payments in it are passed on to this page when you manage receipts.
bank-empty-no-import = This is where every payment that still lacks a receipt will be listed. The payments come from bank statements imported in Tiny Orders, and your organisation has switched that area off at the moment.
bank-empty-open = Every payment imported so far has a receipt or needs none.
bank-empty-matched = No payment has been matched with a receipt yet.
bank-empty-set_aside = No payment has been taken off the list so far.
bank-help-matched = These payments belong to a receipt, which shows them as paid. If something is wrong, you can undo the match.
bank-help-set_aside = Only the day and the amount of these payments were kept. When you put one back, its payee and text return as soon as you import the same statement again.
bank-reason-number-and-amount = Names the receipt's number, and the amount is right.
bank-reason-number-only = Names the receipt's number, but { $open } is to be paid there.
bank-reason-one-of-several = The payment's text fits several receipts, but this is the only one with the right amount.
bank-reason-amount-and-supplier = The amount and the supplier are right.
bank-reason-other-currency = The supplier fits, but the amount can't be compared because the currency differs.
bank-reason-by-hand = This payment was already entered on the receipt by hand, dated { $date }. Confirming only links the two.
bank-hint-amount = { $count ->
    [one] One receipt has exactly this amount to pay, but its supplier doesn't seem to fit.
   *[other] { $count } receipts have exactly this amount to pay, but their suppliers don't seem to fit.
}
bank-notice-confirmed = { $count ->
    [0] No payment was selected.
    [one] One payment was confirmed.
   *[other] { $count } payments were confirmed.
}
bank-notice-set-aside = { $count ->
    [0] No payment was selected.
    [one] One payment was taken off the list.
   *[other] { $count } payments were taken off the list.
}
bank-notice-matched = The payment was matched.
bank-notice-undone = The match was undone.
bank-notice-taken-back = The payment is on the list again.
bank-some-refused = These payments could not be confirmed:
bank-match-heading = The receipt for a payment
bank-choices = Receipts
bank-choices-help = Select one or more receipts that were paid with this payment. You only need to enter an amount if the payment should be divided differently from what is open on each receipt.
bank-choices-empty = No receipt fits here. Receipts that were set aside or are already fully matched are not shown.
bank-amount-fits = Amount fits
bank-receipt-open = { $amount } still open
bank-receipt-by-hand = already entered as paid by hand
bank-receipt-view = View
bank-amount-for = Amount for { $supplier }
bank-match-submit = Match
bank-too-many = This statement has too many payments. At most { $max } are possible.
bank-not-outgoing = Only outgoing payments are taken here, but this statement holds something else.
bank-already-matched = This payment is already fully matched.
bank-set-aside-done = This payment was already taken off the list because it needs no receipt.
bank-not-matched = This payment isn't matched with a receipt.
bank-match-stale = Something about this receipt has changed in the meantime, so nothing was matched. Please look at the suggestion again.
bank-match-empty = Select at least one receipt.
bank-receipt-twice = The same receipt was selected twice.
bank-amount-invalid = Enter an amount above zero.
bank-too-much = Together the amounts are higher than what is left of this payment.
bank-nothing-left = Nothing of this payment is left for "{ $value }". Leave this receipt out or enter the amounts yourself.
bank-receipt-settled = Less is to be paid on "{ $value }" than would be recorded here.
bank-total-missing = "{ $value }" has no total yet. Enter it on the receipt first, because it is in another currency.

# Billing on (ADR 102)
billing-heading = Bill on to a customer
billing-help = If you bought this for a customer, you can put it on their invoice. It becomes a line on a draft that you can still change in Tiny Orders before you issue it.
billing-start = Bill on
billing-open = Open in Tiny Orders
billing-on-draft = This receipt is on an invoice draft with { $amount }.
billing-on-invoice = This receipt is billed on invoice { $number } with { $amount }.
billing-release-help = If its line is removed from a draft, or the invoice is cancelled, it can be billed on again.
billing-unknown = Tiny Orders does not answer right now, so nobody can tell whether this receipt has been billed on already. Please look again in a moment.
billing-no-answer = Tiny Orders did not answer in time. Please see below whether the receipt is on an invoice before you try again. It can't be billed twice.
billing-unavailable = Tiny Orders does not answer right now, so nothing can be billed on. Please try again in a moment.
billing-line-heading = Line on the invoice
billing-basis-net = The customer is charged the receipt's net amount, because you can deduct the tax on it and the invoice adds its own.
billing-basis-gross = The customer is charged the receipt's gross amount, because you can't deduct the tax on it and it is part of what you paid.
billing-basis-small = The customer is charged the receipt's gross amount, because as a small business you can't deduct the tax on it.
billing-tax-help = The line gets the tax of the invoice and not the one printed on the receipt. You can change both the amount and the tax on the draft, and your tax adviser can tell you which tax applies to costs you pass on.
billing-target = Invoice
billing-target-choose = Please choose
billing-drafts = Open drafts
billing-companies = Companies
billing-contacts = Contacts
billing-new-draft = New draft for { $name }
billing-target-help = You can add the receipt to a draft that is still open or start a new one for a customer. Only drafts in the same currency are listed.
billing-crm-down = The customers come from Tiny CRM, which does not answer right now, so you can only choose a draft that is still open.
billing-draft = Draft { $id } for { $name }
billing-draft-unnamed = Draft { $id }
billing-text = Text on the invoice
billing-text-help = This is what your customer reads. If you leave it empty, the supplier, the number and the date of the receipt are used.
billing-line = { $supplier }, receipt of { $date }
billing-line-number = { $supplier }, receipt { $number } of { $date }
billing-submit = Put on the invoice
billing-back = Back to the receipt
billing-target-required = Please choose the draft or the customer this receipt should be billed to.
billing-already = This receipt is on an invoice already, so it can't be billed a second time.
billing-other-currency = That draft is in another currency than the amount of this receipt. Please choose another one.
billing-draft-full = That draft already has as many lines as an invoice can hold. Please choose another one.
billing-draft-gone = That draft was issued or deleted in the meantime. Please choose another one.
billing-not-checked = Only a checked receipt can be billed on. Please check this one first.
billing-nothing = This receipt comes to zero, so there is nothing to bill on.
notice-billed = The receipt is on the invoice draft now. Please look the draft over in Tiny Orders before you issue it.

# Reading receipts with a model (ADR 103)
reading-heading = Having receipts read
reading-intro = Instead of typing in a receipt, you can have it read by a service on the internet, photos as well as ordinary PDF invoices. Supplier, date, amounts and taxes then appear in the form as suggestions, and nothing is saved until a person has compared them with the receipt. The app always reads e-invoices itself, without sending anything.
reading-back = Settings
reading-to-setup = Set up reading
reading-to-integrations = Go to the integrations
reading-hint-off = This receipt could be read automatically, so that you only compare the details instead of typing them in. That is switched off at the moment, because the receipt is sent to an outside provider and each page costs a little. An administrator can switch it on under the integrations, using the organisation's own access to a provider.
reading-hint-setup = An administrator has switched on reading receipts, but nobody has entered the access to a provider yet. As soon as that is done, you can have this receipt read here.
reading-hint-hide = Don't show this again
reading-paused = Receipts can't be read at the moment, because the provider no longer accepts our access. Until someone who manages the receipts has looked at it, please type in the details yourself.
reading-first = This receipt can be read for you. To do that we send its pages as pictures to { $host }, without the place of a photo, the file name or your name, and get back supplier, date, amounts and taxes as suggestions.
reading-first-choice = Please only agree if the receipt shows nothing that should stay in the house. You will only be asked again if the provider changes, and you decide about each receipt separately. You can always type in the details yourself instead.
reading-agree = Agree and have it read
reading-ready = If you like, { $host } reads this receipt, and you only compare the details afterwards.
reading-read = Have the receipt read
reading-reading = Reading the receipt…
reading-filled = The fields with a dashed frame were read from the receipt by { $host } and aren't saved yet. Please compare them with the original, because a model can misread a figure without noticing. The receipt number is left for you, since many receipts carry several numbers that are easily confused.
reading-filled-part = Only { $read } of the { $total } pages of this PDF were read, namely the first ones and the last, so amounts on the other pages may be missing.
event-read_by_model = Read automatically
change-read-by = Read by
reading-only = Photos in JPEG or PNG format and PDFs can be read.
reading-off = Reading receipts isn't switched on or isn't set up yet.
reading-agree-first = Please agree first that the receipt is sent to the provider.
reading-not-opened = This file can't be opened, is protected by a password or is too large to be read. Please type in the details yourself.
reading-running = This receipt is being read right now. Please load the page again in a moment.
reading-tried = This receipt couldn't be read after several attempts, so it won't be sent again. Please type in the details yourself.
reading-month-limit = The organisation has at most { $max } pages read per month, and this receipt would go beyond that. Please type in the details yourself, or ask someone who manages the receipts to raise the limit.
reading-day-limit = One person can have at most { $max } pages read in a day, and this receipt would go beyond that today. You can go on tomorrow, and until then you can type in the details yourself.
reading-problem-key = The provider doesn't accept the key. It may have expired, been withdrawn or not be meant for this service.
reading-problem-payment = The provider wants a payment before it reads any more receipts. Please check your balance and your payment details there.
reading-problem-address = The provider doesn't know this address or this model. Please compare both with its documentation.
reading-problem-busy = Too many receipts are being read at the moment. Please try again in a few minutes.
reading-problem-unreachable = The provider can't be reached at the moment. Please try again later or type in the details yourself.
reading-problem-refused = The provider didn't accept the receipt. Please type in the details yourself.
reading-problem-unreadable = Nothing useful could be read from this receipt. With a photo, a sharper picture in better light may help, otherwise please type in the details yourself.
reading-problem-then = No receipts are sent until you have saved the setup again.
reading-off-heading = Reading receipts is switched off
reading-off-text = An administrator switches it on under the integrations. If that has just happened, it takes up to a minute until this page knows about it.
reading-setup-heading = Access to a provider
reading-usage = Receipts are read by { $host }. This month { $used } of at most { $max } pages have been sent, including those that couldn't be read.
reading-what-is-sent = Only pictures of the pages are sent, made smaller and without the data a phone adds, such as the place. A receipt is only sent when someone presses the button on it, and everyone has to agree the first time. A receipt can still show private things, for example what somebody bought at a pharmacy.
reading-contract = The provider processes personal data for you. Before you switch this on, please conclude a data processing agreement with it and check where it stores the receipts, how long it keeps them and whether it trains its models with them.
reading-no-secret = A key can only be stored once the server has something to encrypt it with. Whoever runs the server does this with the setting TINY_BOOKS_SECRET_KEY.
reading-provider = Provider
reading-provider-mistral = Mistral (tested with till receipts)
reading-provider-chat = Another provider with an interface like OpenAI's
reading-url = Address of the interface
reading-url-help = The address the provider names as its base URL, for example https://api.example.com/v1. It has to begin with https.
reading-model = Model
reading-model-help = With Mistral you can leave this empty, and { $model } is used. With another provider it has to be a model that can see pictures and answers in a given form.
reading-key = API key
reading-key-help = You create the key in your own account with the provider, which also sends you the bill. It is stored encrypted and never shown again.
reading-key-stored = A key is stored. Leave this empty to keep it, or enter a new one to replace it. If you change the provider or its address, the key has to be entered again.
reading-month-label = Pages per month for everyone
reading-day-label = Pages per day and person
reading-pages-label = Pages per PDF
reading-pages-help = If a PDF has more pages, the first ones and the last are read, and the receipt says so.
reading-limits-help = A photo counts as one page. When a limit is reached, nothing more is sent, and people type in the details themselves. Every page that was sent counts, even if nothing could be read. In our test at the end of 2026 a hundred till receipts cost about 0.50 US dollars with Mistral. As a second safeguard, please also set a spending limit with the provider.
reading-save = Check and save
reading-setup-saved = The provider accepts the key, and receipts can be read from now on.
reading-key-removed = The key has been deleted, and no more receipts are sent.
reading-remove = Remove the access
reading-remove-help = The stored key is deleted, and no more receipts are read. The receipts and their details stay as they are. Please also withdraw the key with the provider if you no longer need it.
reading-remove-confirm = Delete the stored key?
reading-limit-invalid = Please enter a whole number between 1 and { $max }.
reading-url-invalid = This address can't be used. It has to begin with https and must not contain a user name or anything after a question mark.
reading-url-internal = This address lies in the server's own network and can't be used. Whoever runs the server can allow such addresses.
reading-model-required = Please enter the name of the model.
reading-key-invalid = The key or the name of the model contains characters that don't belong there, or it is too long.
reading-key-required = Please enter the key of this provider.

# Receipts by mail (ADR 104)
upload-by-mail = You can also simply forward invoices you receive by mail to { $address }.
handed-in-mail = Arrived by mail from { $by } on { $at }, although nobody has verified the sender.
handed-in-subject = The subject was “{ $subject }”.
mail-heading = Receipts by mail
mail-intro = Many invoices arrive by mail anyway. If you enter a mailbox here, every PDF, photo and e-invoice that arrives in it becomes a receipt in the inbox, and nobody has to download it and hand it in any more.
mail-to-setup = Set up the mailbox
mail-latest = Latest arrivals
mail-fetch = Fetch now
mail-switch-off = Stop fetching
mail-switch-on = Start fetching
mail-status-off = The mailbox isn't being fetched at the moment. Whatever arrives in the meantime stays there and is taken in as soon as you switch fetching on again.
mail-status-waiting = The mailbox will be fetched for the first time within a minute.
mail-status-on = The mailbox is fetched regularly, most recently on { $at }. The mails stay there and are marked as read.
mail-none-yet = No mail has arrived since the mailbox was set up.
mail-col-mail = Mail
mail-col-outcome = Result
mail-no-subject = No subject
mail-outcome-taken = { $count ->
    [0] The receipt from it was deleted
    [one] One receipt
   *[other] { $count } receipts
}
mail-outcome-empty = No receipt attached
mail-outcome-failed = Not everything could be taken in
mail-outcome-open = Still being taken in
mail-setup = Access to the mailbox
mail-own-box = It is best to create an address of its own for this, such as receipts@ at your domain, and to forward invoices to it or give it to your suppliers right away. From a mailbox you also use for other things, every PDF attachment would become a receipt. Only mail that arrives after the setup is taken in.
mail-what-happens = Anyone can write to this address, so a person still checks every receipt, and no more than 200 a day are taken in. Only people who may manage receipts can see the ones from the mailbox. If an invoice is only in the text of a mail or behind a link, you still have to hand it in as a PDF yourself.
mail-no-secret = A password can only be stored once the server has something to encrypt it with. Whoever runs the server does this with the setting TINY_BOOKS_SECRET_KEY.
mail-address = Mail address
mail-host = IMAP server
mail-tls = Encryption
mail-tls-tls = TLS from the start (usual)
mail-tls-starttls = STARTTLS
mail-tls-none = None, only in your own network
mail-username = User name
mail-username-help = Leave this empty if you sign in with the mail address.
mail-password = Password
mail-password-help = It is stored encrypted and never shown again. Some providers ask for a separate app password here. Signing in doesn't work with Microsoft 365, because Microsoft no longer accepts passwords for this.
mail-password-stored = A password is stored. Leave this empty to keep it. If you change the server, the port, the encryption or the user name, it has to be entered again.
mail-port = Port
mail-port-help = Leave this empty to use the usual one.
mail-folder = Folder
mail-saved = Signing in worked, and new mail is fetched from now on.
mail-removed = The mailbox and its password have been deleted from the app.
mail-fetched = { $count ->
    [0] There was no new receipt.
    [one] One new receipt is in the inbox.
   *[other] { $count } new receipts are in the inbox.
}
mail-remove = Remove the mailbox
mail-remove-help = The app forgets the mailbox and its password. The mails stay with the provider, and the receipts that came from them stay here.
mail-remove-confirm = Remove the mailbox from the app?
mail-off = No mailbox is set up, or fetching is switched off.
mail-busy = The mailbox is being fetched right now. Please try again in a moment.
mail-limit = As many mails or receipts have arrived today as are allowed in one day. The rest waits in the mailbox and is fetched tomorrow. Please check whether someone is misusing the address.
mail-problem-login = The mail server doesn't accept the user name or the password. Nothing more is fetched until you have saved the access again.
mail-problem-connection = The mail server can't be reached or doesn't answer as expected. As soon as it works again, everything is caught up on.
mail-problem-folder = Signing in worked, but the folder couldn't be opened. Please check what it is called at your provider.
mail-problem-files = The file storage can't be reached at the moment, so new mails wait in the mailbox. They are taken in as soon as it works again.
mail-problem-full = The file storage is full, so new mails wait in the mailbox until there is room again.
mail-problem-mail = One mail couldn't be taken in. It is tried a few more times, after which it is skipped and shown in the list here.
mail-address-invalid = Please enter a valid mail address.
mail-field-invalid = One of the fields is empty, too long or contains characters that don't belong there.
mail-port-invalid = Please enter a number between 1 and 65535 as the port.
mail-host-internal = This server lies in the server's own network or can't be found under this name.
mail-password-required = Please enter the password for this mailbox.
