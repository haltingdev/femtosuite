# tiny-calendar: messages. Placeables get no isolation marks (see tiny-core).

# ---- Calendars ----
calendar-name-required = The calendar needs a name.
calendar-name-too-long = The name can have at most { $max } characters.
calendar-color-invalid = “{ $value }” isn't a colour such as #3b6ea5.
calendar-access-invalid = A personal calendar is shared as busy, read or edit, and a team calendar with groups.
calendar-personal-stays = Your own calendar can't be deleted, but you can delete the events in it.
access-keep-own-group = Keep at least one of your own groups, otherwise you would no longer see the calendar yourself.
access-group-unknown = There is no group with the number { $id }.

# ---- Events ----
event-title-required = The event needs a title.
event-title-too-long = The title can have at most { $max } characters.
event-location-too-long = The place can have at most { $max } characters.
event-notes-too-long = The notes can have at most { $max } characters.
event-date-invalid = “{ $value }” isn't a date, or the time is missing or doesn't belong there.
event-repeat-invalid = “{ $value }” doesn't fit how an event can repeat.
event-occurrence-required = Say which occurrence of the event is meant.
event-scope-invalid = “{ $value }” isn't a part of a repeating event; it is all, one or following.
event-private-not-yours = Only whoever entered an event, or the owner of the calendar, can make it private, because nobody else would see it afterwards.
entries-window-invalid = The end has to come after the start, and at most { $max } days can be shown at once.
entries-too-many = There are more than { $max } entries in this time, so please choose a shorter one.

# ---- iCalendar ----
ical-no-event = There is no event in it that ever takes place.
ical-several-series = It holds several events where one is expected.
ical-too-large = The event or the file is too large.
ical-too-many-exceptions = The event has too many changed or skipped occurrences.
ical-date-invalid = A date is missing or isn't valid.
ical-zone-unknown = The time zone “{ $value }” is unknown.
ical-rule-invalid = The rule for repeating the event isn't valid.
ical-rule-unsupported = Events can repeat at most once a day.
ical-start-outside-rule = The event has to start on a day on which it repeats.
ical-end-before-start = The event can't end before it starts.
ical-not-repeating = The event doesn't repeat, so there is no single occurrence to change.
ical-no-series = Only single occurrences of this event are known, so it can't be changed as a whole.
ical-address-invalid = An email address in the event is invalid.
ical-range-unsupported = Another program changed all occurrences from one day on in a way that can only be shown here, not changed.

# ---- Pages ----
nav-calendar = Calendar
nav-calendars = Calendars
nav-import = Import
nav-trash = Trash
view-label = View
view-week = Week
view-month = Month
step-label = Move in time
step-back = Earlier
step-forward = Later
step-today = Today
week-number = Week { $n }
open-week = Open this week
nothing-here = There is nothing in the calendars you have switched on.
more-entries = { $count ->
    [one] 1 more
   *[other] { $count } more
}
busy = Busy
busy-of = { $name } is busy
colleagues = Colleagues
toggles-apply = Show these

weekday-mo = Monday
weekday-tu = Tuesday
weekday-we = Wednesday
weekday-th = Thursday
weekday-fr = Friday
weekday-sa = Saturday
weekday-su = Sunday
weekday-short-mo = Mon
weekday-short-tu = Tue
weekday-short-we = Wed
weekday-short-th = Thu
weekday-short-fr = Fri
weekday-short-sa = Sat
weekday-short-su = Sun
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
date-long = { $weekday }, { $day } { $month } { $year }
date-full = { $day } { $month } { $year }
date-day-month = { $day } { $month }
date-day = { $day }

# ---- Event ----
event-add = New event
event-edit = Change event
event-untitled = Without a title
event-changed-meanwhile = The event has been changed by someone else in the meantime. Please open it again and repeat your change, so that theirs isn't lost.
event-time-required = The event needs a start and an end, each with a date and, unless it lasts all day, a time.
event-repeat-end-before-start = The series would end before its first event. Choose a later last day.
event-repeat-end-required = Say on which day or after how many times the event stops repeating.
event-move-needs-all = A single occurrence can't go to another calendar. Choose to change the whole series, or leave the calendar as it is.
event-move-exists = This event is in the other calendar already.
event-download = Download as an iCalendar file
field-event = Event
field-when = When
field-start = Start
field-start-time = Start time
field-end = End
field-end-time = End time
field-all-day = All day
field-zone = Time zone
zone-help = The event keeps this clock when the clocks change or you travel.
zone-end-help = It ends on the clock of { $zone }.
field-location = Place
field-notes = Notes
field-calendar = Calendar
field-calendars = Calendars
field-shown-as = Visibility
event-private = Private
event-private-help = Other people only see that the time is taken. If one event of a series is private, that goes for the whole series.
event-private-note = Private: other people only see that the time is taken.
event-free = Doesn't take up my time
event-free-help = The event shows in the calendar, but nobody sees you as busy because of it.
event-free-note = Doesn't count as busy time.

# ---- Repeating ----
field-repeat = Repeats
repeat-never = Doesn't repeat
repeat-keep = As now, by a rule from another program
repeat-daily = Every day
repeat-weekly = Every week
repeat-monthly = Every month on the same date
repeat-monthly-nth = Every month on the same weekday, such as the second Tuesday
repeat-monthly-last = Every month on the last such weekday
repeat-yearly = Every year
field-every = Interval
every-help = With 2, a weekly event takes place every other week.
field-days = On these days
days-help = With none ticked, the event repeats on the weekday it starts on.
field-ends = Ends
ends-never = Never
ends-until = On a date
ends-count = After a number of times
field-last-day = Last day
field-count = Number of times
repeats-daily = Every day
repeats-weekly = Every week
repeats-monthly = Every month
repeats-yearly = Every year
repeats-daily-every = Every { $n } days
repeats-weekly-every = Every { $n } weeks
repeats-monthly-every = Every { $n } months
repeats-yearly-every = Every { $n } years
repeats-custom = By a rule from another program
repeats-on = { $repeat } on { $days }
repeats-until = { $repeat }, until { $date }
repeats-times = { $n ->
    [one] { $repeat }, once
   *[other] { $repeat }, { $n } times
}
nth-1 = the first { $day }
nth-2 = the second { $day }
nth-3 = the third { $day }
nth-4 = the fourth { $day }
nth-5 = the fifth { $day }
nth-last = the last { $day }
change-which = What do you want to change?
change-which-help = For several events only what you change here is carried over. Events of the series that were changed by themselves keep their own changes.
delete-which = What do you want to delete?
scope-one = Only this event
scope-following = This and all following events
scope-all = The whole series
delete-note = The event goes to the trash, where it can be restored for 30 days.
delete-series-note = The whole series goes to the trash for 30 days. Single events of a series can't be restored.

# ---- Calendar settings ----
calendar-own = My calendar
calendar-colleague = A colleague
calendar-add = New team calendar
calendar-delete-confirm = Delete this calendar with all its events? It can be restored from the trash for 30 days.
calendars-intro = Everyone has a calendar of their own and decides how much of it colleagues see. Team calendars belong to everyone who may see them.
calendars-all = All calendars
calendars-empty = No calendar has been shared with you yet.
field-color = Colour
field-who-sees = Who sees it
share-legend = What colleagues see
share-help = This goes for admins too. Private events are never shown to anyone else, and guests see nothing of your calendar.
share-busy = Only when I am busy
share-read = My events, except private ones
share-edit = My events, except private ones, and they may change them
share-own-busy = Colleagues see when you are busy
share-own-read = Colleagues see your events
share-own-edit = Colleagues see and change your events
share-theirs-busy = You see when they are busy
share-theirs-read = You see their events
share-theirs-edit = You see and change their events
team-legend = Who sees and changes the events
team-help = With no group ticked, the calendar is open to every member. Guests only see calendars of their groups.
team-no-groups = Every member sees this calendar. Admins can create groups to restrict it to some people.
team-no-directory = The groups can't be shown right now, so who sees the calendar stays as it is.
team-open = Every member
team-groups = Only { $groups }
team-restricted = Only for some groups

# ---- Trash ----
trash-intro = Deleted events and team calendars stay here for { $days } days and can be restored until then.
trash-empty = The trash is empty.
trash-calendar = Team calendar
trash-restore = Restore
trash-restore-named = Restore { $name }
trash-back-already = This event is back in the calendar already, so it can't be restored a second time.
field-deleted = Deleted

# ---- Import ----
import-heading = Import events from a file
import-intro = Google, Apple, Outlook and Thunderbird can export a calendar as an .ics file. You see what is in it before anything is added.
import-nowhere = There is no calendar yet that you may add events to.
import-file = File
import-file-help = An .ics file of at most { $max } MB. Unpack a .zip file first.
import-look = Show what is in it
import-no-file = Please choose a file first.
import-new = { $count ->
    [0] Nothing new in this file
    [one] 1 new event
   *[other] { $count } new events
}
import-added = { $count ->
    [0] Nothing was added
    [one] 1 event was added
   *[other] { $count } events were added
}
import-known = { $count ->
    [one] 1 event from the file is in this calendar already and stays as it is.
   *[other] { $count } events from the file are in this calendar already and stay as they are.
}
import-more = { $count ->
    [one] 1 more event isn't listed here.
   *[other] { $count } more events aren't listed here.
}
import-skipped = { $count ->
    [one] 1 event can't be taken over
   *[other] { $count } events can't be taken over
}
import-repeats = repeats
import-run = Add these events
import-to-calendar = To the calendar
import-other-file = Choose another file
field-reason = Reason

command-event-new = New event
command-event-new-keywords = event, appointment, meeting

# ---- Reminders ----
field-reminder = Reminder
reminder-help = You get the mail, nobody else does. For an event that repeats it comes before each date.
reminder-help-new = You get a mail before the event, nobody else does. For an all-day event the time counts from 9:00 in the morning.
reminder-invalid = A reminder can be sent at most { $max } minutes (four weeks) before the event.
remind-none = None
remind-0 = When it starts
remind-minutes = { $count ->
    [one] 1 minute before
   *[other] { $count } minutes before
}
remind-hours = { $count ->
    [one] 1 hour before
   *[other] { $count } hours before
}
remind-1440 = 1 day before
remind-2880 = 2 days before
remind-10080 = 1 week before
remind-day-0 = On the day at 9:00
remind-day-1440 = The day before at 9:00
remind-day-2880 = 2 days before at 9:00
remind-day-10080 = 1 week before at 9:00
reminder-subject = Reminder: { $title }
reminder-greeting = Hi{ $name },
reminder-intro = you asked to be reminded of this event.
reminder-why = You can change this reminder or switch it off on the event's page.

# ---- The rest of the suite ----
layers = Also in the suite
layer-holiday = Public holidays
layer-shift = My shifts
layer-absence = Who is away
layer-task = Tasks due
layer-invoice = Invoices due
layer-holiday-one = Public holiday
layer-shift-one = My shift
layer-absence-one = Absence
layer-task-one = Task due
layer-invoice-one = Invoice due
away = { $name } is away
away-half = { $name } is away for half the day
dates-missing = Some dates are missing because there is no answer at the moment from { $apps }.
field-links = Linked with
record-contact = Contact
record-deal = Deal
record-project = Project
records-contact = Contacts
records-deal = Deals
records-project = Projects
link-search = Search for a record by name
link-search-button = Search
link-chosen = Chosen
link-nothing-found = Nothing was found for “{ $q }”.
link-missing = There is no answer at the moment from { $apps }, so something may be missing here.
link-none = Nothing
link-add = Link
link-remove = No longer link with { $name }
link-help = The event then also shows on the page of that record, but only to people who may read it here.
link-target-invalid = “{ $value }” isn't a contact, a deal or a project that an event can be linked with.
links-too-many = An event can be linked with at most { $max } contacts, deals and projects.

# ---- Subscribing ----
feed-subscribe = Subscribe
feed-subscribe-named = Subscribe to “{ $name }”
feed-heading = Subscribe to “{ $name }”
feed-address = Secret address
feed-intro = With a secret address, another program can show you this calendar too, for example the calendar on your phone. Anyone who knows the address can read along without signing in, so please treat it like a password.
feed-contents-own = It gives access to all of your events, including the private ones.
feed-contents-busy = It only shows when the person is busy, just as you see it here, for one year back and one year ahead.
feed-contents-read = It gives access to the events that you can see here as well. Private events of others only appear as busy time.
feed-new = Your new address
feed-once = The address is only shown now, because we don't store it in a readable form. So please enter it right away wherever you want to see the calendar. The same address works in several programs.
feed-copy = Copy
feed-copied = Copied
feed-open = Open in calendar program
feed-made = You created an address for this calendar on { $date }.
feed-used = A program last fetched it on { $date }.
feed-unused = No program has fetched it so far.
feed-lost = It can't be shown again, but you can replace it with a new one.
feed-create = Create address
feed-replace = Replace with a new one
feed-replace-confirm = Create a new address? The present one stops working at once, and you have to enter the new one in every program that subscribes to this calendar.
feed-remove = Switch address off
feed-remove-confirm = Switch the address off? Programs that subscribe to the calendar with it will no longer receive any events.
feed-how = How to subscribe to the calendar
feed-apple = iPhone and Mac
feed-apple-how = Choose “Open in calendar program” right after creating the address and confirm the subscription. If you keep it in iCloud on a Mac, the calendar also appears on your iPhone.
feed-google = Google Calendar
feed-google-how = In the browser, click the plus sign next to “Other calendars”, choose “From URL” and paste the address. Google fetches it only rarely, so it can take a day until a change arrives there.
feed-outlook = Outlook
feed-outlook-how = In the calendar, choose “Add calendar” and then “Subscribe from web”, and paste the address there. Changes can take a few hours to arrive here as well.
feed-thunderbird = Thunderbird
feed-thunderbird-how = Create a new calendar, choose “On the Network” and paste the address. You don't need a user name.
feed-readonly = In a subscribed calendar you can only look at events. If you also want to add and change them in your program, connect the device instead.
feed-both-ways = Connect your phone and computer

# Connecting phones and computers (ADR 92)
devices-title = Connect your phone and computer
devices-link = Connect your phone and computer
devices-new = New device
devices-intro = With the calendar program on your phone or computer you can see, add and change your events, and both sides stay the same. Each device gets a password of its own for this, which works for the calendar only.
devices-name = Name of the device
devices-name-help = The name helps you to remove the right device later, for example when you have lost it.
devices-create = Create password
device-name-invalid = Please give the device a name of at most { $max } characters.
devices-too-many = You can't connect more than { $max } devices. Please remove one that you no longer use first.
devices-made = Access for “{ $name }”
devices-made-intro = Please enter these three details in your calendar program. Further down you will find where to do that.
devices-server = Server
devices-user = User name
devices-password = Password
devices-once = The password is shown only now, because we don't store it in readable form. If you lose it, you can remove the device and connect it again.
copy-named = Copy { $name }
devices-no-sign-in = This calendar runs without sign-in for development, so there are no passwords. Programs reach it at { $server } with any name and password.
devices-how = How to connect the device
devices-iphone = iPhone and iPad
devices-iphone-how = Open the settings, tap “Apps” and then “Calendar”. Add an account there, which some versions of the system keep under “Calendar Accounts”. In the list of providers tap “Add Other Account” and then “CalDAV Account”. Enter the server, the user name and the password there. On the next page leave “Calendars” on and turn “Reminders” off. If “Calendars” is missing there, cancel and add the account once more.
devices-mac = Mac
devices-mac-how = In the Calendar app, open the “Calendar” menu, choose “Add Account” and then “Other CalDAV Account”. Set the account type to “Manual”.
devices-android = Android
devices-android-how = Android needs an additional app for this. Install DAVx⁵, add an account there and choose to log in with a URL and user name. Enter the server as the base URL. The events then appear in the calendar app you are used to.
devices-thunderbird = Thunderbird
devices-thunderbird-how = Create a new calendar, choose “On the Network” and enter the user name and the server. Thunderbird then asks for the password and lets you pick the calendars.
devices-outlook = Outlook
devices-outlook-how = Outlook can't connect in this way. You can still subscribe to single calendars there to look at them, by choosing “Subscribe” under “All calendars”.
devices-limits = The device shows your own calendar, the team calendars and those of colleagues who let you see their events. Private events of others, due dates, absences and public holidays are shown only here.
devices-connected = Connected devices
devices-connected-intro = If you have lost a device or no longer use it, remove it here. Its events stay in the calendar.
device-created = Connected on { $date }.
device-used = Last used on { $date }.
device-unused = Not used yet.
device-remove = Remove
device-remove-named = Remove “{ $name }”
device-remove-confirm = Remove “{ $name }”? Its password stops working, and the program gets no more events.

# ---- Invitations (ADR 93) ----
nav-invitations = Invitations
nav-free = Free times
invitations-intro = These are the events that someone has invited you to and that aren't over yet. They only enter your calendar once you accept or answer “Maybe”.
invitations-empty = At the moment nobody has invited you to an event that is still to come.
invitations-waiting = { $count ->
    [one] One invitation is waiting for your answer
   *[other] { $count } invitations are waiting for your answer
}
field-invited-by = Invited by
field-answer = Answer
field-invitation = Invitation
field-guests = Invited
answer-open = No answer yet
answer-accepted = Accepted
answer-maybe = Maybe
answer-declined = Declined
answer-say-accepted = Accept
answer-say-maybe = Maybe
answer-say-declined = Decline
answer-date = Answer for a single date
answer-date-help = Your answer then holds for this date only. Dates without a remark follow your answer for the whole series, and a new answer for the whole series replaces the ones for single dates.
answer-for = The answer applies to
field-date = Date
dates-too-many = At most { $max } dates of a series can be answered one by one. Please answer for the whole series instead.
guest-dates = Answered differently for { $dates }
answer-invalid = “{ $value }” isn't an answer to an invitation, which can be accepted, maybe or declined.
invitation-open = You haven't answered yet, so the event isn't in your calendar.
invitation-accepted = You accepted, and the event is in your calendar.
invitation-maybe = You may come, and the event is in your calendar in the meantime.
invitation-declined = You declined. You can still change your mind until the event is over.
invitation-open-some = You haven't answered for the whole series yet. Only the dates you accepted are in your calendar.
invitation-open-kept = The time has changed, so we need your answer once more. The event stays in your calendar until then.
invitation-declined-some = You declined the series, and only the dates you accepted are in your calendar.
invitation-date-accepted = You accepted for { $when }.
invitation-date-maybe = You may come on { $when }.
invitation-date-declined = You declined for { $when }, and this date isn't in your calendar.
invitation-to-event = Go to the event
invitation-from = { $name } invited you.
invitation-event-help = Only the person who invited you can change the event, and changes appear here by themselves. If you decline, it disappears from your calendar.
invitation-zone = Time zone { $zone }
event-is-invitation = This event is an invitation, and only the person who sent it can change it. It can be declined on the page of the invitation.
event-over = This event is already over.
guest-add = Invite people
guest-invite = Send invitation
guest-emails = Email addresses of others
guest-emails-help = Separate several addresses with a comma. They receive the event by mail, with its place and notes, and can answer without an account.
guest-find-time = Compare the free times of your colleagues
guest-remove = Take back the invitation of { $name }
guest-remove-confirm = Take back the invitation of { $name }? Anyone who has already received an invitation is told by mail.
guest-required = Please choose someone or enter an email address.
guest-email-invalid = “{ $value }” isn't a complete email address.
guest-unknown = Only members with a calendar of their own can be invited here. Guests of the suite can be invited by their email address.
guest-owns-calendar = The event is already in this person's calendar, so there is no need to invite them.
guests-too-many = At most { $max } people can be invited to an event.
guest-mail-waiting = The mail goes out in the next few minutes.
guest-mail-failed = The mail couldn't be sent. You can invite this person again, or send them this address yourself so that they can answer.
guest-mail-by-hand = No mailbox has been set up for invitations by mail yet. Send this address to the person yourself, and they can look at the event and answer.
guest-url = Address to answer at for { $name }
change-guests-note = People are invited to this event. They are told of your change by mail after about a minute, and if the time changes they have to answer again.
delete-guests-note = Everyone who is invited will be told that the event is cancelled.

# Free times
free-who = With whom
free-nobody = None of your colleagues has opened the calendar yet, so there is nothing to compare.
free-length = Length
free-minutes = { $count } minutes
free-times = Times that suit everyone
free-none = There is no time this week that is long enough and free for everyone. Try a shorter length or another week.
free-help = This covers Monday to Friday from 8:00 to 18:00 and only the personal calendars of the people you chose, so team calendars, public holidays and absences are left out.
free-away = Away on this day: { $names }

# Mails about invitations
mail-someone = Someone from the team
mail-subject-invite = Invitation: { $title }
mail-subject-moved = New time: { $title }
mail-subject-update = Changed: { $title }
mail-subject-open = Changed: { $title }
mail-subject-cancel = Cancelled: { $title }
mail-subject-uninvite = No longer invited: { $title }
mail-invite = { $name } invites you to this event.
mail-moved = { $name } changed the time of this event, so we need your answer once more.
mail-update = { $name } changed this event. Your answer still stands.
mail-open = { $name } changed this event. We still need your answer.
mail-cancel = { $name } cancelled this event. If it was in your calendar, we have removed it there.
mail-uninvite = { $name } took back your invitation to this event. If it was in your calendar, we have removed it there.
mail-answer-there = You can accept or decline there. The event only enters your calendar with your answer.
mail-see-there = You can look at the event and change your answer there.
mail-out-greeting = Hello,
mail-out-invite = { $name } invites you to this event.
mail-out-moved = { $name } changed the time of this event and asks you to answer once more.
mail-out-update = { $name } changed this event. This is what it looks like now.
mail-out-open = { $name } changed this event. This is what it looks like now, and your answer is still open.
mail-out-cancel = { $name } cancelled this event.
mail-out-uninvite = { $name } took back your invitation to this event.
mail-out-answer = You can answer in your mail program or on this page, for which you don't need an account:
mail-told-accepted = { $name } accepted: { $title }
mail-told-maybe = { $name } may come: { $title }
mail-told-declined = { $name } declined: { $title }
mail-told-dates = { $name } answered for single dates: { $title }
mail-told-dates-text = { $name } answered for single dates of “{ $title }”:
mail-told-accepted-text = { $name } accepted your invitation to this event.
mail-told-maybe-text = { $name } may come to this event.
mail-told-declined-text = { $name } can't come to this event.

# The page for people from outside
public-open = Please let us know whether you can come.
public-accepted = You accepted. You can change your answer here until the event is over.
public-maybe = You may come. You can change your answer here until the event is over.
public-declined = You declined. You can change your answer here until the event is over.
public-date-accepted = You accepted for { $when }.
public-date-maybe = You may come on { $when }.
public-date-declined = You declined for { $when }.
public-closed = Invitation
public-not-there = There is no invitation at this address any more. Perhaps the event was cancelled, or a character is missing in the address.
public-thanks = Thank you, we have received your answer.
public-file = Download the event for your own calendar

# Settings
settings-title = Calendar settings
settings-saved = The settings have been saved.
settings-mail = Invitations by mail
settings-mail-intro = People without an account in the suite receive invitations from a mailbox of tiny-crm. Their answers come back there too and are noted on the event, without becoming a ticket.
settings-mail-intro-one-way = People without an account in the suite receive invitations from a mailbox of tiny-crm. As your organisation doesn't use tickets at the moment, no mail is fetched there, so only answers given through the link in the invitation show up on the event.
settings-mailbox = Mailbox
settings-mailbox-none = None, everyone sends invitations themselves
settings-mailbox-help = You can choose from the mailboxes that tiny-crm can send mail from. All members can then invite people in its name.
settings-mailbox-unknown = Mailbox no. { $id }
settings-crm-down = tiny-crm isn't answering at the moment, so the mailboxes can't be shown.
settings-crm-off = Mail to people outside goes through the mailboxes of tiny-crm, and that app is switched off at the moment. That is why people outside the organisation don't get invitations right now.
settings-providers = Calendars at Google and Microsoft
settings-providers-intro = Before your colleagues can connect their accounts there, the suite needs an app that your organisation creates with the provider.

# Calendars someone keeps elsewhere
busy-outside = Busy ({ $name })
outside-link = Other calendars as busy time
outside-title = Other calendars
outside-intro = If you also have appointments elsewhere, for example in a private calendar, your calendar here can show those hours as busy. Colleagues then see that you aren't available, but neither the reason nor the name of the other calendar. Only the hours are stored, and nothing is changed there.
outside-yours = Your other calendars
outside-connected = The calendar is connected.
outside-kind-address = Address
outside-kind-google = Google
outside-kind-microsoft = Microsoft
outside-fetched = Last read on { $date }.
outside-still = Until then, the hours from { $date } apply.
outside-skipped = { $count ->
    [one] We couldn't understand one event in it, so its hours are missing.
   *[other] We couldn't understand { $count } events in it, so their hours are missing.
}
outside-off = An admin has switched off the connection to this provider. Until it is back on, these hours don't count as busy.
outside-refresh = Read now
outside-refresh-named = Read “{ $name }” now
outside-again = Connect again
outside-again-named = Connect “{ $name }” again
outside-remove = Remove
outside-remove-named = Remove “{ $name }”
outside-remove-confirm = Remove “{ $name }”? Its hours will no longer count as busy here. Nothing changes in the other calendar.
outside-account = Connect an account
outside-account-intro = You sign in with the provider and allow us to read your main calendar there. It is read again every 15 minutes. You can also take the permission back in your account with the provider at any time.
outside-connect-google = Connect Google
outside-connect-microsoft = Connect Microsoft
outside-address = A calendar with an address
outside-address-intro = Most calendars have a secret address where other programs can read along. We read it once an hour and store it encrypted.
outside-name = Name
outside-name-help = Only you see the name.
outside-url = Secret address
outside-add = Connect calendar
outside-where = Where to find the address
outside-where-google = Open the calendar's settings in the browser. Under “Integrate calendar” you will find the “Secret address in iCal format”.
outside-where-outlook = Open the settings in the browser and choose “Shared calendars” under “Calendar”. Publish the calendar and copy the ICS link. Publishing only your availability is enough for this.
outside-icloud = iCloud
outside-where-icloud = Switch on “Public Calendar” in the calendar's sharing options and copy the link. Anyone who knows it can read all the events in it.
outside-too-many = You can't connect more than { $max } other calendars. Remove one that you no longer need first.
outside-cancelled = You cancelled the sign-in, so nothing has been connected.
outside-state-invalid = The sign-in took too long or was already used. Please connect the calendar again.
outside-sign-in-failed = Signing in with the provider didn't work. Try again, and ask an admin if it keeps happening.
outside-unreachable = The calendar can't be reached at the moment. We will try again soon.
outside-gone = There is no calendar at this address, or the address is no longer valid.
outside-no-calendar = There is something other than a calendar at this address. Check that you copied the address for other programs and not that of the web page.
outside-too-large = This calendar is too large to be read.
outside-internal = This address is inside the server's own network, so it isn't read.
outside-own = This is an address of this very calendar, which already knows its own hours.
outside-address-invalid = This isn't an address we can read. It has to start with https:// or webcal://.
outside-no-key = Other calendars can only be connected once a key for encryption has been set on the server. Whoever runs the server does this with the setting TINY_CALENDAR_SECRET_KEY.
outside-signed-out = Your sign-in with the provider is no longer valid. Please connect the calendar again.
outside-denied = The provider doesn't let us read this calendar. Connect it again and allow access to the calendar while you do.
outside-client = The provider doesn't accept your organisation's app. An admin has to check it in the calendar's settings.

# The app at the provider, for admins
setup-title-google = Set up Google Calendar
setup-title-microsoft = Set up Microsoft 365
setup-app = Your organisation's app
setup-intro-google = No third party stands between your calendars and the suite, so you create an app of your own in the Google Cloud console. It only learns when someone is busy.
setup-intro-microsoft = No third party stands between your calendars and the suite, so you create an app of your own in the Microsoft Entra admin center. It may read events without their text, and only the hours are stored.
setup-steps-google = Switch on the Google Calendar API in the project, choose “Internal” on the consent screen and add the scope calendar.freebusy. Then create an OAuth client ID for a web application and enter the redirect address there.
setup-steps-microsoft = Register an app for the accounts of your organisation and enter the redirect address for the platform “Web”. Under API permissions, add the delegated permission Calendars.ReadBasic of Microsoft Graph, and create a client secret.
setup-redirect = Redirect address
setup-client-id = Client ID
setup-client-secret = Client secret
setup-secret-keep = A secret is stored. Leave the field empty to keep it.
setup-tenant = Directory (tenant) ID
setup-tenant-help = You will find it in the app's overview. If you leave it empty, accounts of any organisation that the app allows can sign in.
setup-off = This connection is switched off. You can switch it on in the administration under “Integrations”.
outside-setup-incomplete = Enter the client ID and the client secret.
outside-setup-invalid = One of the values doesn't look right. Copy it once more from the provider's administration.

# ---- Booking page ----

booking-link = Booking page
booking-title = Your booking page
booking-intro = People outside can choose a free time in your calendar on this page, and they don't need an account for it. They only see which times are free, and never what you have planned otherwise.
booking-saved = Your booking page has been saved.
booking-enabled = The page is open to everyone who has the address
booking-url = Address of your booking page
booking-open = Open the page
booking-no-mailbox = No mailbox has been chosen for invitations yet, so visitors don't get a confirmation by mail. They see their appointment on a page instead, and an admin can choose a mailbox in the calendar settings.
booking-slug = End of the address
booking-slug-help = The page is then found at { $base } followed by this text. You can use small letters, digits and hyphens. Once you change it, the old address no longer works.
booking-what = What can be booked
booking-what-help = This is the heading of the page, and together with the visitor's name it becomes the title of the event.
booking-text = Description
booking-text-help = You can use this to say what the conversation is about and what visitors should prepare for it.
booking-where = Place or meeting link
booking-where-help = Visitors only learn this once they have booked, in the confirmation and on the page of their appointment.
booking-length = Length
booking-buffer = Break before and after
booking-notice = Notice of at least
booking-ahead = Bookable for the next
booking-none = None
booking-minutes = { $count ->
    [one] { $count } minute
   *[other] { $count } minutes
}
booking-hours = { $count ->
    [one] { $count } hour
   *[other] { $count } hours
}
booking-days = { $count ->
    [one] { $count } day
   *[other] { $count } days
}
booking-when = Hours
booking-starts = { $day }, from
booking-ends = { $day }, until
booking-when-help = The times are for the time zone { $zone }. Days without times can't be booked, and neither can days on which tiny-time knows you to be away or a public holiday. If you want to keep your lunch break free, add it to your calendar as a repeating event.
booking-contact = Add visitors to tiny-crm as contacts
booking-contact-help = If there is already a contact with the address, the event is only linked with it and the contact stays as it is.
booking-contact-note = Booked an appointment on a booking page on { $date }.
booking-slug-invalid = The end of the address needs { $min } to { $max } characters. Small letters, digits and hyphens are possible, but no hyphen at the beginning or the end.
booking-slug-taken = Someone else's booking page already has this address.
booking-title-required = Please say what can be booked.
booking-text-too-long = This text can have at most { $max } characters.
booking-choice-invalid = { $value } isn't one of the values to choose from.
booking-hours-invalid = Each day needs a beginning and an end, with room for at least one appointment of { $minutes } minutes in between.
booking-hours-required = The page needs hours on at least one day before it can be opened.
field-booked-by = Booked by
field-booked-with = Appointment with

book-choose = Choose a time
book-later = Later days
book-first = Back to the first days
book-nothing = There are no free times at the moment.
book-zone = Show times
book-zone-own = Your device is set to another time zone.
book-other = Choose another time
book-name = Your name
book-email = Your email address
book-email-help = The confirmation and any changes to the appointment go to this address.
book-message = Message (optional)
book-website = Please leave this field empty
book-data = We use your details for this appointment. { $name } sees them, and so do the people who look after the contacts here.
book-privacy = Privacy policy
book-submit = Book the appointment

booking-name-required = Please enter your name.
booking-name-invalid = Please enter just your name, without web or email addresses and with at most { $max } characters.
booking-email-invalid = This email address isn't valid.
booking-message-too-long = The message can have at most { $max } characters.
booking-taken = This time is no longer free. Please choose another one.
booking-page-full = No more appointments can be booked here today. Please try again tomorrow.
booking-too-many = There are already { $max } upcoming appointments for this email address. You can book another one once one of them is over.
booking-cancelled = This appointment has been cancelled, and its time may have been given to someone else. Please book a new one.
booking-closed = Book an appointment
booking-not-there = There is no booking page at this address. Perhaps it has been closed, or a character is missing in the address.
booking-unavailable = Appointments can't be booked at the moment. Please try again in a few minutes.
booking-too-often = There were too many requests from your connection. Please try again a little later.
booking-refused = The booking couldn't be accepted. Please open the page again and choose a time.

booked-open = The time of your appointment has changed. Please let us know whether the new one suits you.
booked-accepted = Your appointment is booked.
booked-maybe = You may come to this appointment. The time is reserved for you.
booked-declined = You cancelled this appointment.
booked-again = Book a new appointment
booked-thanks = Thank you, your appointment is booked. Please keep the address of this page, since you can cancel the appointment here.
booked-thanks-mail = Thank you, your appointment is booked. We are sending you a confirmation by mail.
booked-cancel = Cancel the appointment
booked-cancel-note = The time is then free for others, so you can't take this back.
booked-cancel-now = Cancel now

mail-subject-booked = Appointment: { $title }
mail-out-booked = Your appointment with { $name } is booked.
mail-out-booked-link = You can look at the appointment and cancel it on this page, for which you don't need an account:
mail-subject-new-booking = New appointment: { $title }
mail-booked-text = { $name } booked an appointment on your booking page.
mail-booked-message = Message:

settings-booking = Booking pages
settings-privacy = Address of the privacy policy
settings-privacy-help = Members can open a booking page, where people outside leave their name and email address. The page links to your privacy policy if you enter its address here.
settings-privacy-invalid = The address of the privacy policy has to begin with https:// or http:// and can't contain spaces.
