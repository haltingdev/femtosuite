# 101. Taking and swapping shifts: offered by people, decided by planners

- Status: accepted
- Date: 2026-12-28
- Plan: [shift-roster.md](../plans/shift-roster.md), step 6
- Extends: [ADR 99](0099-shift-rosters.md)

## Context

A published roster has open shifts, and people who can't make one of
theirs. Without the app they arrange it among themselves, and the planner
learns of it late or not at all. By default people see only their own
shifts (ADR 99), so nobody can simply pick a colleague's.

## Decision

- **A setting of its own,** `roster_swaps` (`time.settings.manage`, off at
  first), because it shows everyone the open shifts. While it is off there
  is no page, no link and no mail.
- **Only what is open or offered can be asked for.** Whoever offers a
  shift shows the others that they have it. Nothing else about anyone's
  shifts is shown, whatever the settings say about the whole roster.
- **A swap is a request with one of the asker's own shifts in return.**
  Whoever has the shift has to agree to that one. Without a shift in
  return they agreed by offering.
- **Then a planner consents.** Several people may ask for the same shift,
  and the planner picks one. The page shows what consenting would add to
  the warnings of the draft; as everywhere, they never block. Planners may
  consent to their own requests, as they may plan their own shifts.
- **Consent changes the draft and the published week at once,** only for
  the shifts it is about. Other changes in the draft stay unpublished. If
  the draft plans one of the shifts differently, consenting is refused,
  since nobody could tell which of the two is meant.
- **Offers and requests keep a copy of their shifts.** They end when a
  shift is published differently, has changed hands, is no longer offered
  or has begun. Those who asked are told, unless it has begun.
- **Mails:** whoever published the week last hears of a request to decide;
  whoever has a shift, of one offered in return; the asker, when it was
  declined or ended. After consent both get their shifts of the week, the
  same mail as after publishing. One that isn't needed any more isn't sent.
- **Consent is audited** as `time.roster_shift_passed_on`.

## Consequences

- Other planners get no mail. They see on the roster how many requests
  wait, and any of them can decide.
- Weeks published before this was introduced have nobody to mail until
  they are published again.
- Whoever asks isn't warned themselves. Absences and the working-time
  rules are for the planner to weigh.
- Changing only the note or the position of a shift ends its requests too.
