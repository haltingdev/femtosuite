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

# ---- Shift roster (ADR 99) ----
nav-roster = Roster
roster-caption = Shifts of the week by person and day
roster-open = Open
roster-hours = Hours
roster-unpublished = Not published
roster-changed = Changes not published
roster-published = Published
roster-published-at = last on { $time }
roster-own-hours = { $hours } hours planned
roster-positions = Positions
roster-show-published = See the published roster
roster-show-draft = Back to the draft
roster-publish = Publish
roster-tell = { $count ->
    [0] No email goes out when you publish, because nothing changes for others or the week is already over.
    [one] One person gets an email with their shifts when you publish, because their week is new or has changed.
   *[other] { $count } people get an email with their shifts when you publish, because their week is new or has changed.
}
roster-names-missing = Names can't be loaded right now, so you see numbers instead, and new shifts can only be planned without a person.
roster-not-yet = The roster for this week hasn't been published yet. The shifts will be here as soon as it is ready.
roster-empty-draft = Nothing is planned in this week yet. The plus on a day adds the first shift, and until you publish the week only people who may plan can see it.
roster-empty = No shift is planned in this week.
roster-day-empty = No shift
roster-away = away
roster-away-half = away for half the day
roster-mark-new = new or changed
roster-mark-gone = dropped
roster-add-for = Plan a shift for { $person } on { $day }
roster-add-on = Plan a shift on { $day }
roster-fill = Fill the week
roster-usual = Usual week
roster-of-hours = of { $hours }
roster-filled = { $count ->
    [0] No shift has been added.
    [one] One shift has been added.
   *[other] { $count } shifts have been added.
}
roster-left-out = These shifts have not been planned and are left to you:
roster-left-away = away
roster-left-away-half = away for half the day
roster-left-holiday = public holiday
roster-left-no-account = no account any more
roster-warnings = { $count ->
    [one] There is one thing to check in this roster. You find it at the day it is about, and you can still publish the week.
   *[other] There are { $count } things to check in this roster. You find them at the days they are about, and you can still publish the week.
}
roster-warn-away = shift despite absence
roster-warn-away-half = shift despite being away for half the day
roster-warn-overlap = shifts overlap
roster-check-hint = The draft is compared with absences and with the rules of the German Working Hours Act on hours, breaks, rest, Sundays and public holidays. The app knows nothing about collective agreements or about the protection of young people and expectant mothers, so a roster without warnings can still be unlawful.
usual-help = This is who works when in a normal week. “Fill the week” takes these shifts over into a week of the roster, and changes you make here no longer affect weeks that have already been filled.
usual-empty = The plus on a day adds the first shift.
usual-new = Shift for the usual week
usual-edit = Change a shift of the usual week
usual-weekday = Weekday
usual-repeat-help = The same shift is also added on the weekdays you pick, and each of them can be changed separately afterwards.
usual-delete-confirm = Delete this shift from the usual week? Weeks that have already been filled stay as they are.
fill-from = Take shifts from
fill-week = Week { $range }
fill-help = Anyone who already has a shift on a day keeps it, and nothing is added for them on that day. Shifts on public holidays and on days when someone is away are not planned but listed for you afterwards.
fill-no-usual = If your weeks are much alike, it is worth setting up a usual week once.
fill-usual-link = Go to the usual week
fill-nothing = There is nothing yet that this week could be filled from. Set up a usual week first, or plan a week by hand that you can copy later.
fill-do = Fill
week-shifts = Past shifts without hours
week-shifts-help = These shifts were in the roster, and you haven't recorded any time for them yet. When you take one over, you can enter how long you really worked.
week-shift-take = Take over
week-shift-take-label = Take over the shift on { $day } as hours
entry-from-shift = Take over a shift as hours
entry-break-start = Break from
entry-break-end = Break until
entry-shift-help = The times come from the roster. It doesn't say when the break was, so this is only a suggestion. With a break you get two entries, one before it and one after it.
entry-break-both = Give both the start and the end of the break, or leave both fields empty.
entry-break-outside = The break has to lie between the start and the end of the working time.
csv-weekday = Weekday
csv-break-minutes = Break (minutes)
roster-swaps = Swap shifts
swap-help = Here you can take open shifts and offer your own to the others. A shift only changes hands once someone who plans the roster has agreed, and until then the roster stands as it is published.
swap-waiting = { $count ->
    [one] One request about a shift is waiting for your answer.
   *[other] { $count } requests about shifts are waiting for your answer.
}
swap-waiting-link = Go to the requests
swap-to-consent = Waiting for your consent
swap-to-consent-help = When you agree, the draft and the published roster change at once, and those involved get their shifts by email. Other changes to the draft are not published with it.
swap-to-agree = Swaps offered to you
swap-asked = Your requests
swap-consent = Agree
swap-agree = Accept the swap
swap-decline = Decline
swap-withdraw = Withdraw
swap-return = This shift is given for it:
swap-wants-open = { $person } would like to take this open shift.
swap-wants-from = { $person } would like to take this shift from { $owner }, who agrees.
swap-wants-yours = { $person } would like to take this shift from you.
swap-waits-person = { $owner } still has to agree to the swap.
swap-waits-planner = Someone who plans the roster still has to agree.
swap-available = Shifts you can take
swap-available-none = No shift is open at the moment, and nobody is offering one.
swap-nobody = Nobody has this shift yet.
swap-offered-by = { $person } is offering this shift.
swap-ask = Ask for it
swap-ask-label = Ask for the shift on { $day }
swap-return-choose = Shift you give for it
swap-return-none = Nothing in return
swap-return-option = In exchange for { $shift }
swap-own = Your upcoming shifts
swap-own-none = You have no upcoming shift in the published roster that you could offer.
swap-own-help = When you offer a shift, everyone on the team sees that you have it and would like to give it away. It stays yours until someone takes it.
swap-is-offered = You are offering this shift.
swap-offer = Offer
swap-offer-label = Offer the shift on { $day }
swap-unoffer = Stop offering
swap-unoffer-label = Stop offering the shift on { $day }
swap-gone = This is no longer possible, because something about the shift or the request has changed in the meantime. This page shows how things stand now.
swap-open-no-return = Nobody has an open shift, so there is no one to give another shift to.
swap-draft-changed = The draft plans this shift differently from the published roster. Publish the week first, or put the shift back in the draft, and then you can agree.
swap-mail-subject-asked = { $person } would like to take a shift on { $date }
swap-mail-subject-swap = { $person } would like to swap a shift with you
swap-mail-subject-declined = Your request for { $date } was declined
swap-mail-subject-lapsed = Your request for { $date } no longer applies
swap-mail-asked = { $person } would like to take this shift, which still needs the consent of someone who plans the roster:
swap-mail-swap = { $person } would like to take this shift from you:
swap-mail-declined = You can't take this shift, because your request was declined:
swap-mail-lapsed = This shift is no longer available, because it was changed, given to someone or is no longer offered:
swap-mail-return = This shift is given for it:
settings-swaps = Taking and swapping shifts
settings-swaps-help = With this setting everyone on the team sees the open shifts of the published roster, can ask for them, and can offer their own to the others. Every change needs the consent of someone who may plan the roster.
shift-new = Plan a shift
shift-edit = Change shift
shift-nobody = Nobody, the shift is open
shift-nobody-help = An open shift is in the first row of the roster until you give it to someone.
shift-break = Break (minutes)
shift-break-of = { $minutes } min break
shift-end-help = If the end is before the start, the shift ends on the next day. It counts towards the day it starts on.
shift-next-day = next day
shift-repeat = On these days too
shift-repeat-help = The same shift is also planned on the days you pick in this week, and each of them can be changed separately afterwards.
shift-position = Position
shift-no-position = No position
shift-position-help = If you tell tasks or places apart, you can add positions for them.
shift-note = Note
shift-note-help = Everyone who can see the shift can also read the note once the roster is published.
shift-delete-confirm = Delete this shift? It stays in the published roster until you publish the week again.
positions-help = A position says what someone does on a shift, or where, for example at the bar or in the northern branch.
positions-empty = There are no positions yet. You can plan without them and add them later.
position-name = Name of the position
position-new = New position
position-add = Add
position-delete-confirm = Delete this position? Shifts that already have it keep its name.
settings-roster = Everyone sees the whole roster
settings-roster-help = Without this setting, people see only their own shifts in the published roster. With it, everyone on the team also sees who else is working and which shifts are still open, while guests never get to see the roster.
roster-changed-meanwhile = The roster was changed after you opened this page. Please look at it again and then publish it.
roster-nothing-to-publish = There is nothing to publish in this week.
shift-no-length = Start and end are the same. Please say when the shift ends.
shift-break-too-long = The break has to be a number of minutes and shorter than the shift.
shift-note-too-long = The note can be at most { $max } characters long.
shift-person-unknown = This person has no account here or is a guest, so they can't be given a shift.
shift-position-unknown = This position no longer exists. Please choose another one.
position-name-required = Please give the position a name.
position-name-too-long = The name can be at most { $max } characters long.
position-name-taken = There is already a position with this name.
roster-mail-subject = Your shifts from { $date }
roster-mail-subject-again = Your shifts from { $date } have changed
roster-mail-intro = The roster for the week from { $date } has been published, and these are your shifts:
roster-mail-intro-again = The roster for the week from { $date } has been changed. These are your shifts in that week now:
roster-mail-none = You have no shift in this week.
