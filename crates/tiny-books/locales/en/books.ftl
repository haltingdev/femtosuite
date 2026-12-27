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
