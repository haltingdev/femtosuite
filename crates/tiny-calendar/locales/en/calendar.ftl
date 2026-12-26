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
ical-range-unsupported = Another program changed all occurrences from one day on in a way that can only be shown here, not changed.
