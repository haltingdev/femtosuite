# tiny-time (ADR 38), Deutsch.

nav-week = Meine Woche
nav-entries = Einträge
nav-approvals = Freigaben
nav-settings = Einstellungen
nav-manage = Verwaltung
nav-overviews = Übersichten

save = Speichern
cancel = Abbrechen
delete = Löschen
edit = Bearbeiten
actions = Aktionen
total = Summe
not-billable = nicht abrechenbar
billable-share = davon { $minutes } abrechenbar
projects-unavailable = Projekte sind gerade nicht erreichbar, deshalb stehen in den Zeilen Nummern statt Namen, und neue Stunden lassen sich nur ohne Projekt buchen.

field-work = Projekt / Aufgabe
field-description = Beschreibung
field-billable = Abrechenbar
field-date = Datum
field-duration = Dauer
field-start = Von
field-end = Bis
field-status = Status
field-person = Person
duration-help = Schreib es, wie du magst: 1:30, 1,5, 90m oder 2h 15m. Oder gib stattdessen Beginn und Ende an.

weekday-1 = Mo
weekday-2 = Di
weekday-3 = Mi
weekday-4 = Do
weekday-5 = Fr
weekday-6 = Sa
weekday-7 = So

row-no-project = Ohne Projekt

week-heading = Meine Woche
week-nav-label = Wochen
week-prev = Vorige Woche
week-next = Nächste Woche
week-this = Diese Woche
week-grid-caption = Stunden je Projekt und Tag
week-empty = Diese Woche noch keine Stunden. Füg eine Zeile hinzu oder übernimm die Zeilen der Vorwoche.
week-add-row = Zeile hinzufügen
week-copy-rows = Zeilen der Vorwoche übernehmen
week-submit = Woche einreichen
week-withdraw = Zurückziehen
week-returned = Zurückgegeben:
week-hint = Stunden werden beim Tippen gespeichert. Zellen mit mehreren Einträgen oder mit Beginn und Ende öffnen die Eintragsliste.
week-own-approval = Deine eigene Woche kannst du nicht freigeben. Das muss jemand anderes mit Freigaberecht oder ein Admin tun.
week-hint-no-approval = Einreichen schließt die Woche sofort ab; niemand muss sie freigeben.
cell-locked = Mehrere Einträge, ein Eintrag mit Uhrzeit oder ein eingereichter: in der Eintragsliste ändern

week-status-empty = Keine Stunden
week-status-open = Offen
week-status-submitted = Wartet auf Freigabe
week-status-approved = Freigegeben
week-status-mixed = Teilweise eingereicht
week-status-billed = Abgerechnet

status-open = Offen
status-submitted = Eingereicht
status-approved = Freigegeben
status-billed = Abgerechnet

timer-start = Timer starten
timer-stop = Stoppen
timer-discard = Verwerfen
timer-discard-confirm = Laufenden Timer verwerfen? Die Zeit seit dem Start geht verloren.
timer-running-since = Läuft seit { $time }
timer-description-placeholder = Woran arbeitest du?

entries-heading = Einträge
entries-empty = Keine Einträge in diesem Zeitraum.
entry-new = Neuer Eintrag
entry-edit = Eintrag bearbeiten
filter-from = Von
filter-to = Bis
filter-apply = Anzeigen
filter-all = Alle
filter-everyone = Alle Personen

approvals-heading = Freigaben
approvals-empty = Keine Woche wartet auf Freigabe.
approvals-off = Die Freigabe ist ausgeschaltet, deshalb gelten eingereichte Wochen sofort als freigegeben. Admins können sie in den Einstellungen einschalten.
approvals-approve = Freigeben
approvals-return = Zurückgeben
approvals-note = Hinweis für die Person
approvals-details = Einträge
approvals-approved = Kürzlich freigegeben
approvals-own = Deine eigene Woche: Freigeben oder zurückgeben muss sie jemand anderes mit Freigaberecht oder ein Admin. Zurückziehen kannst du sie unter „Meine Woche“.
approvals-reopen = Wieder öffnen

settings-weeks = Wochen und Timer
settings-approval = Wochen brauchen eine Freigabe
settings-approval-help = An: Wer das Recht „Alle Zeiten sehen und Wochen freigeben“ hat, gibt eingereichte Wochen frei oder zurück. Aus: Einreichen gibt die Woche frei.
settings-rounding = Rundung des Timers
settings-rounding-help = Der Timer rundet die gemessene Zeit auf diesen Schritt auf.
settings-rounding-option = { $minutes ->
    [one] auf die Minute
   *[other] auf { $minutes } Minuten
}

# Validierungscodes (tiny-time-api).
date-invalid = Bitte gib ein Datum als JJJJ-MM-TT an.
time-invalid = Bitte gib eine Uhrzeit als HH:MM an.
duration-invalid = Diese Dauer lässt sich nicht lesen. Versuch 1:30, 1,5, 90m oder 2h 15m.
entry-duration-required = Bitte gib eine Dauer an oder Beginn und Ende.
entry-duration-range = Ein Eintrag dauert zwischen einer Minute und 24 Stunden.
entry-times-both = Gib Beginn und Ende an, oder keins von beiden.
entry-description-too-long = Die Beschreibung darf höchstens { $max } Zeichen lang sein.
entry-status-invalid = Unbekannter Status.
entry-project-unknown = Dieses Projekt gibt es nicht, oder du kannst es nicht sehen.
entry-project-unavailable = Tiny Projects ist nicht erreichbar, deshalb lassen sich gerade keine Stunden auf ein Projekt buchen. Buche sie ohne Projekt oder versuche es gleich noch einmal.
week-invalid = Unbekannte Woche.
week-nothing-to-submit = In dieser Woche gibt es keine offenen Stunden zum Einreichen.
report-period-invalid = Der Zeitraum endet, bevor er beginnt.
report-group-invalid = Gruppiere nach Projekt, Aufgabe, Kunde, Person oder Tag.
settings-rounding-range = Der Rundungsschritt liegt zwischen 1 und 60 Minuten.

# ---- Bezahlung (Schritt 2) ----

nav-month = Mein Monat
nav-team = Team

week-target = Soll { $target } · Differenz { $difference }

month-1 = Januar
month-2 = Februar
month-3 = März
month-4 = April
month-5 = Mai
month-6 = Juni
month-7 = Juli
month-8 = August
month-9 = September
month-10 = Oktober
month-11 = November
month-12 = Dezember

month-heading = Mein Monat
month-nav-label = Monate
month-prev = Voriger Monat
month-next = Nächster Monat
month-open = Offen
month-closed = Abgeschlossen
month-closed-by = Abgeschlossen von { $by } am { $at }.
month-open-hint = Der Monat ist noch offen. Stunden zählen, sobald ihre Woche eingereicht oder, falls ihr mit Freigaben arbeitet, freigegeben ist, und das Soll läuft bis heute.
month-close = Monat abschließen
month-close-hint = Sperrt Stunden und Abwesenheiten des Monats und bewahrt diese Abrechnung auf.
month-close-force = Trotzdem abschließen, ohne die noch nicht zählenden Stunden
month-reopen = Monat wieder öffnen
entry-delete-confirm = Diesen Eintrag löschen? Er lässt sich nicht wiederherstellen.
month-locked = Dieser Monat ist abgeschlossen. Ein Admin muss ihn erst wieder öffnen.

statement-model = Vergütung
statement-worked = Gearbeitet
statement-billable = Abrechenbar
statement-pay = Lohn
statement-salary = Gehalt
statement-target = Soll
statement-difference = Differenz
statement-counted = Angerechnet (Deckel)
statement-paid-out = Ausgezahlt
statement-opening = Saldo vorher
statement-closing = Saldo nachher
statement-cost-per-hour = Kosten pro Stunde
statement-pending = { $hours } Stunden in diesem Monat zählen noch nicht: ihre Wochen sind nicht eingereicht oder freigegeben.
statement-by-project = Stunden nach Projekt
statement-days = Tage
statement-note = Hinweis
statement-csv = CSV
statement-print = Drucken oder PDF
statement-holidays = { $count ->
    [one] 1 Feiertag
   *[other] { $count } Feiertage
}

pay-none = Keine Vergütung hinterlegt
pay-none-yet = Noch keine Vergütung hinterlegt.
pay-kind = Art
pay-kind-hourly = Stundenlohn
pay-kind-fixed = Festgehalt
pay-summary-hourly = Stundenlohn, { $rate } pro Stunde
pay-summary-fixed = Festgehalt { $salary }, { $hours } h pro Woche
pay-new = Neue Vergütung
pay-valid-from = Gültig ab
pay-amount = Betrag
pay-amount-help = Der Stundenlohn oder das Monatsgehalt. 3.200,00 und 3,200.00 gehen beide.
pay-currency = Währung
pay-weekly-hours = Stunden pro Woche
pay-cap = Überstunden-Deckel pro Monat
pay-cap-help = Nur bei Festgehalt. Überstunden darüber zählen im Monat nicht. Leer: kein Deckel.
pay-days = Arbeitstage
pay-state = Bundesland (Feiertage)
pay-save = Vergütung speichern
pay-delete-confirm = Diese Vergütung löschen? Für die Tage ab ihrem Beginn gilt dann wieder die vorige, und alle offenen Abrechnungen werden danach neu berechnet.
state-none = Nur bundesweite Feiertage

team-heading = Team
team-model = Vergütung
team-balance = Saldo Ende { $month }
team-last-closed = Zuletzt abgeschlossen
team-empty = Noch niemand hat Stunden oder eine Vergütung.
team-hint = Gehaltsdaten sind vertraulich: Jeder Blick auf die Daten anderer wird protokolliert.

person-months = Monate
person-models = Vergütungen
person-absences = Abwesenheiten
person-years = Jahre
person-overtime = Ausgezahlte Überstunden

absence-vacation = Urlaub
absence-sick = Krank
absence-overtime_off = Überstundenabbau
absence-other = Sonstige Abwesenheit
absence-new = Abwesenheit eintragen
absence-kind = Art
absence-note = Notiz
absence-help = Von–bis trägt jeden Arbeitstag dazwischen ein, ohne Wochenenden und Feiertage. Urlaub und Krankheit senken das Soll; Überstundenabbau geht vom Saldo ab.
absence-help-plain = Zwischen „Von“ und „Bis“ wird jeder Arbeitstag eingetragen, während Wochenenden und Feiertage frei bleiben.
absence-save = Abwesenheit speichern
absence-delete-confirm = Diese Abwesenheit löschen? Der Tag zählt danach wieder als normaler Arbeitstag.
absences-empty = Keine Abwesenheiten in diesem Jahr.
half-day = halber Tag

overtime-empty = Noch keine Überstunden ausgezahlt.
overtime-month = Monat
overtime-hours = Stunden
overtime-save = Auszahlung buchen
overtime-delete-confirm = Diese Auszahlung löschen? Die Stunden stehen danach wieder im Saldo.

holiday-new_year = Neujahr
holiday-epiphany = Heilige Drei Könige
holiday-womens_day = Internationaler Frauentag
holiday-labour_day = Tag der Arbeit
holiday-assumption = Mariä Himmelfahrt
holiday-childrens_day = Weltkindertag
holiday-unity_day = Tag der Deutschen Einheit
holiday-reformation_day = Reformationstag
holiday-all_saints = Allerheiligen
holiday-christmas_day = 1. Weihnachtstag
holiday-boxing_day = 2. Weihnachtstag
holiday-good_friday = Karfreitag
holiday-easter_sunday = Ostersonntag
holiday-easter_monday = Ostermontag
holiday-ascension = Christi Himmelfahrt
holiday-whit_sunday = Pfingstsonntag
holiday-whit_monday = Pfingstmontag
holiday-corpus_christi = Fronleichnam
holiday-repentance_day = Buß- und Bettag

csv-person = Person
csv-month = Monat
csv-status = Status
csv-pay-model = Vergütung
csv-worked-hours = Gearbeitete Stunden
csv-billable-hours = Abrechenbare Stunden
csv-pending-hours = Noch nicht zählende Stunden
csv-pay = Lohn
csv-salary = Gehalt
csv-target-hours = Sollstunden
csv-difference = Differenz
csv-counted = Angerechnet nach Deckel
csv-paid-out = Ausgezahlt
csv-opening-balance = Saldo vorher
csv-closing-balance = Saldo nachher
csv-vacation-days = Urlaubstage
csv-sick-days = Krankheitstage
csv-overtime-off-days = Tage Überstundenabbau
csv-cost-per-hour = Kosten pro Stunde
csv-hours = Stunden
csv-note = Hinweis

# Validierungscodes (Bezahlung).
pay-kind-invalid = Wähle Stundenlohn oder Festgehalt.
pay-currency-invalid = Die Währung ist ein Code aus drei Buchstaben wie EUR.
pay-days-invalid = Kreuz mindestens einen Arbeitstag an.
pay-state-invalid = Unbekanntes Bundesland.
pay-cap-invalid = Der Deckel kann nicht negativ sein.
pay-rate-required = Bitte gib den Stundenlohn an.
pay-salary-required = Bitte gib das Monatsgehalt an.
pay-hours-required = Bitte gib die vertraglichen Wochenstunden an.
amount-invalid = Dieser Betrag lässt sich nicht lesen. Versuch 3200, 3.200,00 oder 45,50.
month-invalid = Bitte gib einen Monat als JJJJ-MM an.
month-not-over = Ein Monat lässt sich abschließen, sobald er vorbei ist.
month-later-closed = Ein späterer Monat ist schon abgeschlossen. Monate werden der Reihe nach abgeschlossen.
month-earlier-open = Monate werden der Reihe nach abgeschlossen, damit der Saldo jeden Monat enthält, und { $month } ist noch offen.
month-not-latest = Nur der zuletzt abgeschlossene Monat lässt sich wieder öffnen.
month-pending = { $hours } Stunden in diesem Monat zählen noch nicht. Reich ihre Wochen ein oder gib sie frei, oder schließ trotzdem ab.
absence-period-invalid = Der Zeitraum endet vor dem Beginn oder ist länger als ein Jahr.
absence-kind-invalid = Unbekannte Art von Abwesenheit.
absence-half-day-one = Ein halber Tag ist ein einzelner Tag.
absence-no-working-days = In diesem Zeitraum liegt kein Arbeitstag.

# ---- Arbeitszeit (Schritt 3) ----

nav-worktime = Arbeitszeit
wt-heading = Arbeitszeit
wt-show = Anzeigen
wt-start = Beginn
wt-end = Ende
wt-breaks = Pausen
wt-rest = Ruhezeit davor
wt-warnings = Prüfungen
wt-warning-days = Tage mit Hinweis
wt-hint = Arbeitszeit ist alle erfasste Zeit, egal in welchem Status. Beginn, Ende und Pausen kommen aus Einträgen mit Uhrzeiten; Pausen zählen ab 15 Minuten. Die Prüfungen folgen dem Arbeitszeitgesetz (ArbZG) und warnen nur: Tarifverträge und Ausnahmen können mehr erlauben.
wt-over-10h = mehr als 10 h
wt-break-30 = Pause unter 30 Min.
wt-break-45 = Pause unter 45 Min.
wt-over-6h-straight = über 6 h ohne Pause
wt-rest-11h = Ruhezeit unter 11 h
wt-sunday = Sonntagsarbeit
wt-holiday = Feiertagsarbeit
wt-overlap = Einträge überschneiden sich
wt-breaks-unknown = Pausen unbekannt: Einträge ohne Uhrzeit

# ---- Berichte (Schritt 4) ----

nav-reports = Berichte
reports-heading = Berichte
field-project = Projekt
report-presets = Zeiträume
report-this-week = Diese Woche
report-this-month = Dieser Monat
report-last-month = Letzter Monat
report-this-year = Dieses Jahr
report-group-by = Gruppieren nach
report-group-project = Projekt
report-group-task = Aufgabe
report-group-customer = Kunde
report-group-user = Person
report-group-day = Tag
report-billable-share = Anteil abrechenbar
report-budget = Budget (gesamt)
report-budget-of = { $used } von { $budget } ({ $percent } %)
report-budget-hours = Budgetstunden
report-budget-used = Budget verbraucht (%)
report-empty = Keine Stunden in diesem Zeitraum.
report-total = Summe
report-projects-down = Tiny Projects ist nicht erreichbar, und nur dort steht, zu welchem Kunden ein Projekt gehört. Versuche es gleich noch einmal oder gruppiere anders.
report-projects-off = Tiny Projects ist ausgeschaltet, und nur dort steht, zu welchem Kunden ein Projekt gehört. Gruppiere anders oder lass den Kundenfilter weg.
report-none = Nicht zugeordnet
report-period = Zeitraum
report-hint = Stunden zählen unabhängig vom Status. Mitglieder sehen ihre eigenen Stunden, Freigebende die aller. Kunde und Budget eines Projekts werden in Tiny Projects gepflegt; die Budgetspalte vergleicht alle jemals auf das Projekt gebuchten Stunden.
billable-target-required = Gib einen Kunden oder ein Projekt an.
billing-invalid = Gib eine Rechnung und mindestens einen Eintrag an.
hours-target-required = Gib ein Projekt oder einen Kunden an.
entry-customer-none = Kein Kunde
entry-customer-help = Für Stunden ohne Projekt. Stunden auf einem Projekt zählen für dessen Kunden.
field-service = Leistungsart
service-none = Keine Leistungsart
entry-service-help = Bestimmt den Stundensatz bei der Abrechnung. Ohne Leistungsart gilt der Satz des Kunden oder der allgemeine.

# Slash-Befehle in der Suchleiste (ADR 48)
command-entry-new = Zeit erfassen
command-entry-new-keywords = Zeit, Stunden, neuer Eintrag, Zeiteintrag

# ---- Dienstplan (ADR 99) ----
nav-roster = Dienstplan
roster-caption = Schichten der Woche nach Person und Tag
roster-open = Offen
roster-hours = Stunden
roster-unpublished = Nicht veröffentlicht
roster-changed = Änderungen nicht veröffentlicht
roster-published = Veröffentlicht
roster-published-at = zuletzt am { $time }
roster-own-hours = { $hours } Stunden geplant
roster-positions = Positionen
roster-show-published = Veröffentlichten Plan ansehen
roster-show-draft = Zurück zum Entwurf
roster-publish = Veröffentlichen
roster-tell = { $count ->
    [0] Beim Veröffentlichen geht keine E-Mail hinaus, weil sich für andere nichts ändert oder die Woche schon vorbei ist.
    [one] Beim Veröffentlichen bekommt eine Person ihre Schichten per E-Mail, weil ihre Woche neu geplant oder geändert wurde.
   *[other] Beim Veröffentlichen bekommen { $count } Personen ihre Schichten per E-Mail, weil ihre Woche neu geplant oder geändert wurde.
}
roster-names-missing = Die Namen lassen sich gerade nicht laden, deshalb stehen hier Nummern, und neue Schichten können nur ohne Person geplant werden.
roster-not-yet = Der Dienstplan für diese Woche ist noch nicht veröffentlicht. Sobald er fertig ist, stehen hier die Schichten.
roster-empty-draft = In dieser Woche ist noch nichts geplant. Mit dem Plus an einem Tag legst du die erste Schicht an, und bis du die Woche veröffentlichst, sehen sie nur die Personen, die planen dürfen.
roster-empty = In dieser Woche ist keine Schicht geplant.
roster-day-empty = Keine Schicht
roster-away = abwesend
roster-away-half = halbtags abwesend
roster-mark-new = neu oder geändert
roster-mark-gone = entfällt
roster-add-for = Schicht für { $person } am { $day } planen
roster-add-on = Schicht am { $day } planen
roster-fill = Woche füllen
roster-usual = Übliche Woche
roster-of-hours = von { $hours }
roster-filled = { $count ->
    [0] Es ist keine Schicht dazugekommen.
    [one] Eine Schicht ist dazugekommen.
   *[other] { $count } Schichten sind dazugekommen.
}
roster-left-out = Diese Schichten sind nicht eingetragen und bleiben dir überlassen:
roster-left-away = abwesend
roster-left-away-half = halbtags abwesend
roster-left-holiday = Feiertag
roster-left-no-account = kein Konto mehr
roster-warnings = { $count ->
    [one] Zu diesem Plan gibt es einen Hinweis. Er steht beim jeweiligen Tag, und veröffentlichen kannst du die Woche trotzdem.
   *[other] Zu diesem Plan gibt es { $count } Hinweise. Sie stehen beim jeweiligen Tag, und veröffentlichen kannst du die Woche trotzdem.
}
roster-warn-away = Schicht trotz Abwesenheit
roster-warn-away-half = Schicht trotz halbtägiger Abwesenheit
roster-warn-overlap = Schichten überschneiden sich
roster-check-hint = Der Entwurf wird mit den Abwesenheiten und mit den Regeln des Arbeitszeitgesetzes zu Arbeitszeit, Pausen, Ruhezeit, Sonntagen und Feiertagen verglichen. Tarifverträge, Jugendarbeitsschutz und Mutterschutz kennt die App nicht, deshalb kann auch ein Plan ohne Hinweise unzulässig sein.
usual-help = Hier steht, wer in einer normalen Woche wann arbeitet. Mit „Woche füllen“ übernimmst du diese Schichten in eine Woche des Dienstplans, und Änderungen hier wirken sich auf Wochen, die schon gefüllt sind, nicht mehr aus.
usual-empty = Mit dem Plus an einem Tag legst du die erste Schicht an.
usual-new = Schicht für die übliche Woche
usual-edit = Schicht der üblichen Woche ändern
usual-weekday = Wochentag
usual-repeat-help = Dieselbe Schicht wird zusätzlich an den gewählten Wochentagen eingetragen, und danach lässt sich jede für sich ändern.
usual-delete-confirm = Soll diese Schicht aus der üblichen Woche gelöscht werden? Wochen, die schon gefüllt sind, bleiben, wie sie sind.
fill-from = Schichten übernehmen aus
fill-week = Woche { $range }
fill-help = Wer an einem Tag schon eine Schicht hat, behält sie, und an diesem Tag kommt für diese Person nichts dazu. Schichten an Feiertagen und an Tagen, an denen jemand abwesend ist, werden nicht eingetragen, sondern danach aufgelistet.
fill-no-usual = Wenn sich eure Wochen ähneln, lohnt es sich, einmal eine übliche Woche anzulegen.
fill-usual-link = Zur üblichen Woche
fill-nothing = Es gibt noch nichts, womit sich diese Woche füllen lässt. Lege zuerst eine übliche Woche an oder plane eine Woche von Hand, die du danach kopieren kannst.
fill-do = Füllen
week-shifts = Vergangene Schichten ohne Stunden
week-shifts-help = Diese Schichten standen im Dienstplan, und du hast für sie noch keine Zeit erfasst. Beim Übernehmen kannst du eintragen, wie lange du wirklich gearbeitet hast.
week-shift-take = Übernehmen
week-shift-take-label = Schicht am { $day } als Stunden übernehmen
entry-from-shift = Schicht als Stunden übernehmen
entry-break-start = Pause von
entry-break-end = Pause bis
entry-shift-help = Die Zeiten kommen aus dem Dienstplan. Der Plan sagt nicht, wann die Pause war, deshalb steht hier ein Vorschlag. Mit einer Pause entstehen zwei Einträge, einer davor und einer danach.
entry-break-both = Gib Beginn und Ende der Pause an oder lass beide Felder leer.
entry-break-outside = Die Pause muss zwischen Beginn und Ende der Arbeitszeit liegen.
csv-weekday = Wochentag
csv-break-minutes = Pause (Minuten)
roster-swaps = Schichten tauschen
swap-help = Hier kannst du offene Schichten übernehmen und deine eigenen anderen anbieten. Eine Schicht wechselt erst, wenn jemand aus der Planung zugestimmt hat, und bis dahin gilt der Dienstplan, wie er veröffentlicht ist.
swap-waiting = { $count ->
    [one] Eine Anfrage zu einer Schicht wartet auf deine Antwort.
   *[other] { $count } Anfragen zu Schichten warten auf deine Antwort.
}
swap-waiting-link = Zu den Anfragen
swap-to-consent = Wartet auf deine Zustimmung
swap-to-consent-help = Wenn du zustimmst, ändern sich der Entwurf und der veröffentlichte Plan sofort, und die Beteiligten bekommen ihre Schichten per E-Mail. Andere Änderungen am Entwurf werden dabei nicht veröffentlicht.
swap-to-agree = Tauschangebote an dich
swap-asked = Deine Anfragen
swap-consent = Zustimmen
swap-agree = Tausch annehmen
swap-decline = Ablehnen
swap-withdraw = Zurückziehen
swap-return = Dafür wird diese Schicht abgegeben:
swap-wants-open = { $person } möchte diese offene Schicht übernehmen.
swap-wants-from = { $person } möchte diese Schicht von { $owner } übernehmen, und { $owner } ist einverstanden.
swap-wants-yours = { $person } möchte diese Schicht von dir übernehmen.
swap-waits-person = { $owner } muss dem Tausch noch zustimmen.
swap-waits-planner = Jemand aus der Planung muss noch zustimmen.
swap-available = Schichten, die du übernehmen kannst
swap-available-none = Zurzeit ist keine Schicht offen, und niemand bietet eine an.
swap-nobody = Diese Schicht ist noch offen.
swap-offered-by = { $person } bietet diese Schicht an.
swap-ask = Anfragen
swap-ask-label = Schicht am { $day } anfragen
swap-return-choose = Schicht, die du dafür abgibst
swap-return-none = Ohne Gegenschicht
swap-return-option = Im Tausch gegen { $shift }
swap-own = Deine kommenden Schichten
swap-own-none = Im veröffentlichten Dienstplan hast du keine kommende Schicht, die du anbieten könntest.
swap-own-help = Wenn du eine Schicht anbietest, sehen alle im Team, dass du sie hast und abgeben möchtest. Sie bleibt deine, bis jemand sie übernimmt.
swap-is-offered = Du bietest diese Schicht an.
swap-offer = Anbieten
swap-offer-label = Schicht am { $day } anbieten
swap-unoffer = Nicht mehr anbieten
swap-unoffer-label = Schicht am { $day } nicht mehr anbieten
swap-gone = Das geht nicht mehr, weil sich an der Schicht oder an der Anfrage inzwischen etwas geändert hat. Hier steht der aktuelle Stand.
swap-open-no-return = Eine offene Schicht gehört niemandem, deshalb kannst du dafür keine andere abgeben.
swap-draft-changed = Im Entwurf ist diese Schicht anders geplant als im veröffentlichten Plan. Veröffentliche zuerst die Woche, oder stelle die Schicht im Entwurf wieder her, dann kannst du zustimmen.
swap-mail-subject-asked = { $person } möchte eine Schicht am { $date } übernehmen
swap-mail-subject-swap = { $person } möchte eine Schicht mit dir tauschen
swap-mail-subject-declined = Deine Anfrage für den { $date } wurde abgelehnt
swap-mail-subject-lapsed = Deine Anfrage für den { $date } hat sich erledigt
swap-mail-asked = { $person } möchte diese Schicht übernehmen, und dafür braucht es noch die Zustimmung der Planung:
swap-mail-swap = { $person } möchte diese Schicht von dir übernehmen:
swap-mail-declined = Du kannst diese Schicht leider nicht übernehmen, weil deine Anfrage abgelehnt wurde:
swap-mail-lapsed = Diese Schicht steht nicht mehr zur Verfügung, weil sie geändert, vergeben oder nicht mehr angeboten wurde:
swap-mail-return = Dafür wird diese Schicht abgegeben:
settings-swaps = Schichten übernehmen und tauschen
settings-swaps-help = Mit dieser Einstellung sehen alle im Team die offenen Schichten im veröffentlichten Plan, können sich dafür melden und ihre eigenen anderen anbieten. Jeder Wechsel braucht die Zustimmung einer Person, die den Dienstplan planen darf.
shift-new = Schicht planen
shift-edit = Schicht ändern
shift-nobody = Niemand, die Schicht ist offen
shift-nobody-help = Eine offene Schicht steht in der ersten Zeile des Plans, bis du sie jemandem gibst.
shift-break = Pause (Minuten)
shift-break-of = { $minutes } Min. Pause
shift-end-help = Liegt das Ende vor dem Beginn, dann endet die Schicht am nächsten Tag. Sie zählt zu dem Tag, an dem sie beginnt.
shift-next-day = am nächsten Tag
shift-repeat = Auch an diesen Tagen
shift-repeat-help = Dieselbe Schicht wird in dieser Woche zusätzlich an den gewählten Tagen eingetragen, und danach lässt sich jede für sich ändern.
shift-position = Position
shift-no-position = Keine Position
shift-position-help = Wenn ihr Aufgaben oder Orte unterscheidet, kannst du dafür Positionen anlegen.
shift-note = Notiz
shift-note-help = Die Notiz sehen alle, die auch die Schicht sehen, sobald der Plan veröffentlicht ist.
shift-delete-confirm = Soll diese Schicht gelöscht werden? Im veröffentlichten Plan bleibt sie stehen, bis du die Woche erneut veröffentlichst.
positions-help = Eine Position sagt, was jemand in einer Schicht macht oder wo, zum Beispiel an der Bar oder in der Filiale Nord.
positions-empty = Es gibt noch keine Positionen. Du kannst auch ohne sie planen und sie später ergänzen.
position-name = Name der Position
position-new = Neue Position
position-add = Hinzufügen
position-delete-confirm = Soll diese Position gelöscht werden? Schichten, die sie schon haben, behalten ihren Namen.
settings-roster = Alle sehen den ganzen Dienstplan
settings-roster-help = Ohne diese Einstellung sieht jede Person im veröffentlichten Plan nur ihre eigenen Schichten. Mit ihr sehen alle im Team auch, wer sonst arbeitet und welche Schichten noch offen sind, während Gäste den Plan nie zu sehen bekommen.
roster-changed-meanwhile = Der Plan wurde geändert, nachdem du diese Seite geöffnet hast. Bitte sieh ihn dir noch einmal an und veröffentliche ihn dann.
roster-nothing-to-publish = An dieser Woche gibt es nichts zu veröffentlichen.
shift-no-length = Beginn und Ende sind gleich. Bitte gib an, wann die Schicht endet.
shift-break-too-long = Die Pause muss eine Zahl von Minuten sein und kürzer als die Schicht.
shift-note-too-long = Die Notiz darf höchstens { $max } Zeichen lang sein.
shift-person-unknown = Diese Person hat hier kein Konto oder ist Gast, deshalb kann sie keine Schicht bekommen.
shift-position-unknown = Diese Position gibt es nicht mehr. Bitte wähle eine andere.
position-name-required = Bitte gib der Position einen Namen.
position-name-too-long = Der Name darf höchstens { $max } Zeichen lang sein.
position-name-taken = Eine Position mit diesem Namen gibt es schon.
roster-mail-subject = Dein Dienstplan ab { $date }
roster-mail-subject-again = Dein Dienstplan ab { $date } hat sich geändert
roster-mail-intro = Der Dienstplan für die Woche ab { $date } ist veröffentlicht, und das sind deine Schichten:
roster-mail-intro-again = Der Dienstplan für die Woche ab { $date } wurde geändert. In dieser Woche hast du jetzt diese Schichten:
roster-mail-none = In dieser Woche hast du keine Schicht.
