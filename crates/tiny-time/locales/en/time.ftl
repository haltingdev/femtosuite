# tiny-time (ADR 38), English.

nav-week = My week
nav-entries = Entries
nav-approvals = Approvals
nav-settings = Settings
nav-manage = Manage
nav-overviews = Overviews

save = Save
cancel = Cancel
delete = Delete
edit = Edit
actions = Actions
total = Total
not-billable = not billable
billable-share = { $minutes } billable
projects-unavailable = Projects can't be reached right now, so rows show numbers instead of names, and new hours can only be booked without a project.

field-work = Project / task
field-description = Description
field-billable = Billable
field-date = Date
field-duration = Duration
field-start = From
field-end = Until
field-status = Status
field-person = Person
duration-help = Type it as you like: 1:30, 1,5, 90m or 2h 15m. Or give a start and end time instead.

weekday-1 = Mon
weekday-2 = Tue
weekday-3 = Wed
weekday-4 = Thu
weekday-5 = Fri
weekday-6 = Sat
weekday-7 = Sun

row-no-project = No project

week-heading = My week
week-nav-label = Weeks
week-prev = Previous week
week-next = Next week
week-this = This week
week-grid-caption = Hours per project and day
week-empty = No hours this week yet. Add a row, or copy last week's rows.
week-add-row = Add row
week-copy-rows = Copy last week's rows
week-submit = Submit week
week-withdraw = Withdraw
week-returned = Sent back:
week-hint = Hours save as you type. Cells with several entries or a start and end time open the entry list.
week-own-approval = You can't approve your own week. Someone else with the approval permission, or an admin, has to.
week-hint-no-approval = Submitting closes the week right away; nobody needs to approve it.
cell-locked = Several entries, a timed entry or a submitted one: change it in the entry list

week-status-empty = No hours
week-status-open = Open
week-status-submitted = Waiting for approval
week-status-approved = Approved
week-status-mixed = Partly submitted
week-status-billed = Billed

status-open = Open
status-submitted = Submitted
status-approved = Approved
status-billed = Billed

timer-start = Start timer
timer-stop = Stop
timer-discard = Discard
timer-discard-confirm = Discard the running timer? The time since its start is lost.
timer-running-since = Running since { $time }
timer-description-placeholder = What are you working on?

entries-heading = Entries
entries-empty = No entries in this period.
entry-new = New entry
entry-edit = Edit entry
filter-from = From
filter-to = Until
filter-apply = Show
filter-all = All
filter-everyone = Everyone

approvals-heading = Approvals
approvals-empty = No weeks are waiting for approval.
approvals-off = Approval is switched off, so submitted weeks count as approved right away. Admins can switch it on in the settings.
approvals-approve = Approve
approvals-return = Send back
approvals-note = Note for the person
approvals-details = Entries
approvals-approved = Approved recently
approvals-own = Your own week: someone else with the approval permission, or an admin, has to approve it or send it back. You can withdraw it on “My week”.
approvals-reopen = Open again

settings-weeks = Weeks and timer
settings-approval = Weeks need approval
settings-approval-help = On: people with the permission "See everyone's hours and approve weeks" approve submitted weeks or send them back. Off: submitting a week approves it.
settings-rounding = Timer rounding
settings-rounding-help = The timer rounds the time it measured up to this step.
settings-rounding-option = { $minutes ->
    [one] to the minute
   *[other] up to { $minutes } minutes
}

# Validation codes (tiny-time-api).
date-invalid = Please give a date as YYYY-MM-DD.
time-invalid = Please give a time as HH:MM.
duration-invalid = That duration can't be read. Try 1:30, 1,5, 90m or 2h 15m.
entry-duration-required = Please give a duration, or a start and end time.
entry-duration-range = An entry is between one minute and 24 hours long.
entry-times-both = Give both a start and an end time, or neither.
entry-description-too-long = The description can be at most { $max } characters long.
entry-status-invalid = Unknown status.
entry-project-unknown = This project doesn't exist, or you can't see it.
entry-project-unavailable = Tiny Projects can't be reached, so hours can't be booked on a project right now. Book them without a project, or try again in a moment.
week-invalid = Unknown week.
week-nothing-to-submit = There are no open hours in this week to submit.
report-period-invalid = The period ends before it starts.
report-group-invalid = Group by project, task, customer, person or day.
settings-rounding-range = The rounding step is between 1 and 60 minutes.

# ---- Pay (step 2) ----

nav-month = My month
nav-team = Team

week-target = Target { $target } · difference { $difference }

month-1 = January
month-2 = February
month-3 = March
month-4 = April
month-5 = May
month-6 = June
month-7 = July
month-8 = August
month-9 = September
month-10 = October
month-11 = November
month-12 = December

month-heading = My month
month-nav-label = Months
month-prev = Previous month
month-next = Next month
month-open = Open
month-closed = Closed
month-closed-by = Closed by { $by } on { $at }.
month-open-hint = The month is still open. Hours count once their week is submitted or, if you use approvals, approved, and the target runs up to today.
month-close = Close month
month-close-hint = Locks the month's hours and absences and keeps this statement.
month-close-force = Close anyway, without the hours that don't count yet
month-reopen = Open month again
entry-delete-confirm = Delete this entry? It can’t be restored.
month-locked = That month is closed. An admin has to open it again first.

statement-model = Pay model
statement-worked = Worked
statement-billable = Billable
statement-pay = Pay
statement-salary = Salary
statement-target = Target
statement-difference = Difference
statement-counted = Counted (cap)
statement-paid-out = Paid out
statement-opening = Balance before
statement-closing = Balance after
statement-cost-per-hour = Cost per hour
statement-pending = { $hours } hours in this month don't count yet: their weeks aren't submitted or approved.
statement-by-project = Hours by project
statement-days = Days
statement-note = Note
statement-csv = CSV
statement-print = Print or PDF
statement-holidays = { $count ->
    [one] 1 public holiday
   *[other] { $count } public holidays
}

pay-none = No pay model
pay-none-yet = No pay model yet.
pay-kind = Kind
pay-kind-hourly = Hourly
pay-kind-fixed = Fixed salary
pay-summary-hourly = Hourly, { $rate } an hour
pay-summary-fixed = Fixed salary { $salary }, { $hours } h a week
pay-new = New pay model
pay-valid-from = Valid from
pay-amount = Amount
pay-amount-help = The hourly rate, or the monthly salary. 3.200,00 and 3,200.00 both work.
pay-currency = Currency
pay-weekly-hours = Hours a week
pay-cap = Overtime cap a month
pay-cap-help = Fixed salary only. Overtime above this in a month doesn't count. Empty: no cap.
pay-days = Working days
pay-state = State (public holidays)
pay-save = Save pay model
pay-delete-confirm = Delete this pay model? From the day it started, the one before it applies again, and every open statement is worked out anew.
state-none = Nationwide holidays only

team-heading = Team
team-model = Pay model
team-balance = Balance end of { $month }
team-last-closed = Last closed
team-empty = Nobody has hours or a pay model yet.
team-hint = Pay data is confidential: every look at someone else's is logged.

person-months = Months
person-models = Pay models
person-absences = Absences
person-years = Years
person-overtime = Overtime paid out

absence-vacation = Vacation
absence-sick = Sick
absence-overtime_off = Overtime off
absence-other = Other absence
absence-new = Record absence
absence-kind = Kind
absence-note = Note
absence-help = From–until records every working day in between, skipping weekends and public holidays. Vacation and sick days lower the target; overtime off comes out of the balance.
absence-help-plain = Every working day between “From” and “Until” is recorded, while weekends and public holidays are left out.
absence-save = Save absence
absence-delete-confirm = Delete this absence? The day then counts as an ordinary working day again.
absences-empty = No absences this year.
half-day = half day

overtime-empty = No overtime paid out yet.
overtime-month = Month
overtime-hours = Hours
overtime-save = Book payout
overtime-delete-confirm = Delete this payout? Its hours go back into the balance.

holiday-new_year = New Year's Day
holiday-epiphany = Epiphany
holiday-womens_day = International Women's Day
holiday-labour_day = Labour Day
holiday-assumption = Assumption Day
holiday-childrens_day = World Children's Day
holiday-unity_day = German Unity Day
holiday-reformation_day = Reformation Day
holiday-all_saints = All Saints' Day
holiday-christmas_day = Christmas Day
holiday-boxing_day = Second Day of Christmas
holiday-good_friday = Good Friday
holiday-easter_sunday = Easter Sunday
holiday-easter_monday = Easter Monday
holiday-ascension = Ascension Day
holiday-whit_sunday = Whit Sunday
holiday-whit_monday = Whit Monday
holiday-corpus_christi = Corpus Christi
holiday-repentance_day = Day of Repentance and Prayer

csv-person = Person
csv-month = Month
csv-status = Status
csv-pay-model = Pay model
csv-worked-hours = Hours worked
csv-billable-hours = Billable hours
csv-pending-hours = Hours not counted yet
csv-pay = Pay
csv-salary = Salary
csv-target-hours = Target hours
csv-difference = Difference
csv-counted = Counted after cap
csv-paid-out = Paid out
csv-opening-balance = Balance before
csv-closing-balance = Balance after
csv-vacation-days = Vacation days
csv-sick-days = Sick days
csv-overtime-off-days = Overtime off days
csv-cost-per-hour = Cost per hour
csv-hours = Hours
csv-note = Note

# Validation codes (pay).
pay-kind-invalid = Choose hourly or fixed salary.
pay-currency-invalid = The currency is a three-letter code like EUR.
pay-days-invalid = Tick at least one working day.
pay-state-invalid = Unknown state.
pay-cap-invalid = The cap can't be negative.
pay-rate-required = Please give the hourly rate.
pay-salary-required = Please give the monthly salary.
pay-hours-required = Please give the contracted hours a week.
amount-invalid = That amount can't be read. Try 3200, 3.200,00 or 45,50.
month-invalid = Please give a month as YYYY-MM.
month-not-over = A month can be closed once it's over.
month-later-closed = A later month is already closed. Months close in order.
month-earlier-open = Months close in order so that the balance includes every one of them, and { $month } is still open.
month-not-latest = Only the latest closed month can be opened again.
month-pending = { $hours } hours in this month don't count yet. Submit or approve their weeks, or close anyway.
absence-period-invalid = The period ends before it starts, or is longer than a year.
absence-kind-invalid = Unknown kind of absence.
absence-half-day-one = A half day is a single day.
absence-no-working-days = There's no working day in that period.

# ---- Working time (step 3) ----

nav-worktime = Working time
wt-heading = Working time
wt-show = Show
wt-start = Start
wt-end = End
wt-breaks = Breaks
wt-rest = Rest before
wt-warnings = Checks
wt-warning-days = Days with a warning
wt-hint = Working time is all recorded time, whatever the status. Start, end and breaks come from entries with times; breaks count from 15 minutes. The checks follow the Working Hours Act (ArbZG) and only warn: collective agreements and exceptions can allow more.
wt-over-10h = more than 10 h
wt-break-30 = break under 30 min
wt-break-45 = break under 45 min
wt-over-6h-straight = over 6 h without a break
wt-rest-11h = rest under 11 h
wt-sunday = Sunday work
wt-holiday = holiday work
wt-overlap = entries overlap
wt-breaks-unknown = breaks unknown: entries without times

# ---- Reports (step 4) ----

nav-reports = Reports
reports-heading = Reports
field-project = Project
report-presets = Periods
report-this-week = This week
report-this-month = This month
report-last-month = Last month
report-this-year = This year
report-group-by = Group by
report-group-project = Project
report-group-task = Task
report-group-customer = Customer
report-group-user = Person
report-group-day = Day
report-billable-share = Billable share
report-budget = Budget (all time)
report-budget-of = { $used } of { $budget } ({ $percent } %)
report-budget-hours = Budget hours
report-budget-used = Budget used (%)
report-empty = No hours in this period.
report-total = Total
report-projects-down = Tiny Projects can’t be reached, and it knows which customer a project belongs to. Try again in a moment, or group by something else.
report-projects-off = Tiny Projects is switched off, and only it knows which customer a project belongs to. Group by something else, or leave out the customer filter.
report-none = Not assigned
report-period = Period
report-hint = Hours count whatever their status. Members see their own hours; approvers everyone's. A project's customer and budget are set in Tiny Projects; the budget column compares all hours ever booked on the project.
billable-target-required = Ask for a customer or a project.
billing-invalid = Name an invoice and at least one entry.
hours-target-required = Ask for a project or a customer.
entry-customer-none = No customer
entry-customer-help = For hours without a project. Hours on a project count for the project's customer.
field-service = Service type
service-none = No service type
entry-service-help = Sets the rate when the hours are billed. Without one, the customer’s or the general rate applies.

# Slash commands in the search bar (ADR 48)
command-entry-new = Log time
command-entry-new-keywords = time, hours, new entry, track time
