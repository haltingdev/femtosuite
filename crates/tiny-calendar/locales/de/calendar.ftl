# tiny-calendar: Meldungen.

# ---- Kalender ----
calendar-name-required = Der Kalender braucht einen Namen.
calendar-name-too-long = Der Name darf höchstens { $max } Zeichen haben.
calendar-color-invalid = „{ $value }“ ist keine Farbe wie #3b6ea5.
calendar-access-invalid = Ein persönlicher Kalender wird mit busy, read oder edit freigegeben, ein Teamkalender für Gruppen.
calendar-personal-stays = Der eigene Kalender lässt sich nicht löschen, die Termine darin aber schon.
access-keep-own-group = Mindestens eine eigene Gruppe muss bleiben, weil der Kalender sonst für dich selbst nicht mehr sichtbar wäre.
access-group-unknown = Eine Gruppe mit der Nummer { $id } gibt es nicht.

# ---- Termine ----
event-title-required = Der Termin braucht einen Titel.
event-title-too-long = Der Titel darf höchstens { $max } Zeichen haben.
event-location-too-long = Der Ort darf höchstens { $max } Zeichen haben.
event-notes-too-long = Die Notizen dürfen höchstens { $max } Zeichen haben.
event-date-invalid = „{ $value }“ ist kein Datum, oder die Uhrzeit fehlt oder gehört dort nicht hin.
event-repeat-invalid = „{ $value }“ passt nicht zu den Wiederholungen, die ein Termin haben kann.
event-occurrence-required = Es fehlt die Angabe, welcher Termin der Serie gemeint ist.
event-scope-invalid = „{ $value }“ ist kein Teil einer Serie, möglich sind all, one und following.
event-private-not-yours = Nur wer den Termin eingetragen hat oder wem der Kalender gehört, kann ihn privat machen, weil ihn danach sonst niemand mehr sieht.
entries-window-invalid = Das Ende muss nach dem Anfang liegen, und es lassen sich höchstens { $max } Tage auf einmal zeigen.
entries-too-many = In diesem Zeitraum liegen mehr als { $max } Einträge, bitte einen kürzeren wählen.

# ---- iCalendar ----
ical-no-event = Darin ist kein Termin, der jemals stattfindet.
ical-several-series = Darin sind mehrere Termine, wo nur einer erwartet wird.
ical-too-large = Der Termin oder die Datei ist zu groß.
ical-too-many-exceptions = Der Termin hat zu viele geänderte oder ausgelassene Wiederholungen.
ical-date-invalid = Ein Datum fehlt oder ist ungültig.
ical-zone-unknown = Die Zeitzone „{ $value }“ ist unbekannt.
ical-rule-invalid = Die Regel für die Wiederholung ist ungültig.
ical-rule-unsupported = Termine können sich höchstens einmal am Tag wiederholen.
ical-start-outside-rule = Der Termin muss an einem Tag beginnen, an dem er sich wiederholt.
ical-end-before-start = Der Termin kann nicht enden, bevor er beginnt.
ical-not-repeating = Der Termin wiederholt sich nicht, es gibt also keinen einzelnen Termin einer Serie zu ändern.
ical-no-series = Von dieser Serie sind nur einzelne Termine bekannt, deshalb lässt sie sich nicht als Ganzes ändern.
ical-address-invalid = Eine E-Mail-Adresse im Termin ist ungültig.
ical-range-unsupported = Ein anderes Programm hat alle Termine ab einem Tag auf eine Weise geändert, die sich hier nur anzeigen und nicht ändern lässt.

# ---- Seiten ----
nav-calendar = Kalender
nav-calendars = Alle Kalender
nav-import = Import
nav-trash = Papierkorb
view-label = Ansicht
view-week = Woche
view-month = Monat
step-label = Zeitraum wechseln
step-back = Früher
step-forward = Später
step-today = Heute
week-number = KW { $n }
open-week = Diese Woche öffnen
nothing-here = In den eingeschalteten Kalendern steht hier nichts.
more-entries = { $count } weitere
busy = Belegt
busy-of = { $name } ist belegt
colleagues = Kollegen
toggles-apply = Diese anzeigen

weekday-mo = Montag
weekday-tu = Dienstag
weekday-we = Mittwoch
weekday-th = Donnerstag
weekday-fr = Freitag
weekday-sa = Samstag
weekday-su = Sonntag
weekday-short-mo = Mo
weekday-short-tu = Di
weekday-short-we = Mi
weekday-short-th = Do
weekday-short-fr = Fr
weekday-short-sa = Sa
weekday-short-su = So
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
date-long = { $weekday }, { $day }. { $month } { $year }
date-full = { $day }. { $month } { $year }
date-day-month = { $day }. { $month }
date-day = { $day }.

# ---- Termin ----
event-add = Neuer Termin
event-edit = Termin ändern
event-untitled = Ohne Titel
event-changed-meanwhile = Der Termin wurde inzwischen von jemand anderem geändert. Bitte öffne ihn neu und wiederhole deine Änderung, damit die andere nicht verloren geht.
event-time-required = Der Termin braucht Beginn und Ende, jeweils mit Datum und, wenn er nicht ganztägig ist, mit Uhrzeit.
event-repeat-end-before-start = Die Serie wäre zu Ende, bevor der erste Termin stattfindet. Wähle einen späteren letzten Tag.
event-repeat-end-required = Es fehlt die Angabe, an welchem Tag oder nach wie vielen Malen die Serie endet.
event-move-needs-all = Ein einzelner Termin einer Serie kann nicht in einen anderen Kalender. Ändere die ganze Serie, oder lass den Kalender, wie er ist.
event-move-exists = Dieser Termin steht schon im anderen Kalender.
event-download = Als iCalendar-Datei herunterladen
field-event = Termin
field-when = Wann
field-start = Beginn
field-start-time = Uhrzeit Beginn
field-end = Ende
field-end-time = Uhrzeit Ende
field-all-day = Ganztägig
field-zone = Zeitzone
zone-help = Der Termin richtet sich nach dieser Uhr, auch wenn die Zeit umgestellt wird oder du auf Reisen bist.
zone-end-help = Er endet nach der Uhr von { $zone }.
field-location = Ort
field-notes = Notizen
field-calendar = Kalender
field-calendars = Kalender
field-shown-as = Sichtbarkeit
event-private = Privat
event-private-help = Andere sehen nur, dass die Zeit belegt ist. Ist ein Termin einer Serie privat, gilt das für die ganze Serie.
event-private-note = Privat, andere sehen nur, dass die Zeit belegt ist.
event-free = Belegt meine Zeit nicht
event-free-help = Der Termin steht im Kalender, aber niemand sieht dich deswegen als belegt.
event-free-note = Zählt nicht als belegte Zeit.

# ---- Wiederholung ----
field-repeat = Wiederholung
repeat-never = Einmalig
repeat-keep = Wie bisher, nach einer Regel aus einem anderen Programm
repeat-daily = Jeden Tag
repeat-weekly = Jede Woche
repeat-monthly = Jeden Monat am selben Datum
repeat-monthly-nth = Jeden Monat am selben Wochentag, etwa am zweiten Dienstag
repeat-monthly-last = Jeden Monat am letzten solchen Wochentag
repeat-yearly = Jedes Jahr
field-every = Abstand
every-help = Mit 2 findet ein wöchentlicher Termin jede zweite Woche statt.
field-days = An diesen Tagen
days-help = Ist keiner angehakt, wiederholt sich der Termin an dem Wochentag, an dem er beginnt.
field-ends = Endet
ends-never = Nie
ends-until = An einem Tag
ends-count = Nach einer Anzahl
field-last-day = Letzter Tag
field-count = Wie oft
repeats-daily = Jeden Tag
repeats-weekly = Jede Woche
repeats-monthly = Jeden Monat
repeats-yearly = Jedes Jahr
repeats-daily-every = Alle { $n } Tage
repeats-weekly-every = Alle { $n } Wochen
repeats-monthly-every = Alle { $n } Monate
repeats-yearly-every = Alle { $n } Jahre
repeats-custom = Nach einer Regel aus einem anderen Programm
repeats-on = { $repeat }: { $days }
repeats-until = { $repeat }, bis { $date }
repeats-times = { $n ->
    [one] { $repeat }, einmal
   *[other] { $repeat }, { $n }-mal
}
nth-1 = erster { $day }
nth-2 = zweiter { $day }
nth-3 = dritter { $day }
nth-4 = vierter { $day }
nth-5 = fünfter { $day }
nth-last = letzter { $day }
change-which = Was möchtest du ändern?
change-which-help = Bei mehreren Terminen wird nur übernommen, was du hier änderst. Einzeln geänderte Termine der Serie behalten ihre eigenen Änderungen.
delete-which = Was möchtest du löschen?
scope-one = Nur diesen Termin
scope-following = Diesen und alle folgenden Termine
scope-all = Die ganze Serie
delete-note = Der Termin kommt in den Papierkorb und lässt sich dort 30 Tage lang wiederherstellen.
delete-series-note = Die ganze Serie kommt für 30 Tage in den Papierkorb. Einzelne Termine einer Serie lassen sich nicht wiederherstellen.

# ---- Einstellungen eines Kalenders ----
calendar-own = Mein Kalender
calendar-colleague = Jemand aus dem Team
calendar-add = Neuer Teamkalender
calendar-delete-confirm = Diesen Kalender mit allen Terminen löschen? Er lässt sich 30 Tage lang aus dem Papierkorb wiederherstellen.
calendars-intro = Jeder hat einen eigenen Kalender und entscheidet, wie viel Kollegen davon sehen. Teamkalender gehören allen, die sie sehen dürfen.
calendars-all = Kalender
calendars-empty = Für dich ist noch kein Kalender freigegeben.
field-color = Farbe
field-who-sees = Wer ihn sieht
share-legend = Was Kollegen sehen
share-help = Das gilt auch für Admins. Private Termine sieht nie jemand anderes, und Gäste sehen von deinem Kalender nichts.
share-busy = Nur, wann ich belegt bin
share-read = Meine Termine, außer privaten
share-edit = Meine Termine, außer privaten, und sie dürfen sie ändern
share-own-busy = Kollegen sehen, wann du belegt bist
share-own-read = Kollegen sehen deine Termine
share-own-edit = Kollegen sehen und ändern deine Termine
share-theirs-busy = Du siehst, wann die Person belegt ist
share-theirs-read = Du siehst die Termine
share-theirs-edit = Du siehst und änderst die Termine
team-legend = Wer die Termine sieht und ändert
team-help = Ist keine Gruppe angehakt, ist der Kalender für alle Mitglieder offen. Gäste sehen nur Kalender ihrer Gruppen.
team-no-groups = Alle Mitglieder sehen diesen Kalender. Admins können Gruppen anlegen, um ihn auf einige Personen zu beschränken.
team-no-directory = Die Gruppen lassen sich gerade nicht anzeigen, deshalb bleibt es dabei, wer den Kalender sieht.
team-open = Alle Mitglieder
team-groups = Nur { $groups }
team-restricted = Nur für einige Gruppen

# ---- Papierkorb ----
trash-intro = Gelöschte Termine und Teamkalender bleiben { $days } Tage hier und lassen sich bis dahin wiederherstellen.
trash-empty = Der Papierkorb ist leer.
trash-calendar = Teamkalender
trash-restore = Wiederherstellen
trash-restore-named = { $name } wiederherstellen
trash-back-already = Dieser Termin steht schon wieder im Kalender und lässt sich deshalb nicht noch einmal wiederherstellen.
field-deleted = Gelöscht

# ---- Import ----
import-heading = Termine aus einer Datei übernehmen
import-intro = Google, Apple, Outlook und Thunderbird können einen Kalender als .ics-Datei exportieren. Du siehst zuerst, was darin steht, bevor etwas übernommen wird.
import-nowhere = Es gibt noch keinen Kalender, in den du Termine eintragen darfst.
import-file = Datei
import-file-help = Eine .ics-Datei mit höchstens { $max } MB. Eine .zip-Datei bitte vorher entpacken.
import-look = Inhalt ansehen
import-no-file = Bitte zuerst eine Datei auswählen.
import-new = { $count ->
    [0] Nichts Neues in dieser Datei
    [one] 1 neuer Termin
   *[other] { $count } neue Termine
}
import-added = { $count ->
    [0] Es wurde nichts übernommen
    [one] 1 Termin wurde übernommen
   *[other] { $count } Termine wurden übernommen
}
import-known = { $count ->
    [one] 1 Termin aus der Datei steht schon in diesem Kalender und bleibt, wie er ist.
   *[other] { $count } Termine aus der Datei stehen schon in diesem Kalender und bleiben, wie sie sind.
}
import-more = { $count ->
    [one] 1 weiterer Termin ist hier nicht aufgeführt.
   *[other] { $count } weitere Termine sind hier nicht aufgeführt.
}
import-skipped = { $count ->
    [one] 1 Termin lässt sich nicht übernehmen
   *[other] { $count } Termine lassen sich nicht übernehmen
}
import-repeats = Serie
import-run = Diese Termine übernehmen
import-to-calendar = Zum Kalender
import-other-file = Andere Datei wählen
field-reason = Grund

command-event-new = Neuer Termin
command-event-new-keywords = Termin, Besprechung, Verabredung

# ---- Erinnerungen ----
field-reminder = Erinnerung
reminder-help = Die Mail bekommst nur du. Bei einer Serie kommt sie vor jedem Termin.
reminder-help-new = Du bekommst vor dem Termin eine Mail, sonst niemand. Bei ganztägigen Terminen zählt die Zeit ab 9:00 Uhr morgens.
reminder-invalid = Eine Erinnerung kann höchstens { $max } Minuten (vier Wochen) vor dem Termin kommen.
remind-none = Keine
remind-0 = Zu Beginn
remind-minutes = { $count ->
    [one] 1 Minute vorher
   *[other] { $count } Minuten vorher
}
remind-hours = { $count ->
    [one] 1 Stunde vorher
   *[other] { $count } Stunden vorher
}
remind-1440 = 1 Tag vorher
remind-2880 = 2 Tage vorher
remind-10080 = 1 Woche vorher
remind-day-0 = Am selben Tag um 9:00
remind-day-1440 = Am Tag vorher um 9:00
remind-day-2880 = 2 Tage vorher um 9:00
remind-day-10080 = 1 Woche vorher um 9:00
reminder-subject = Erinnerung: { $title }
reminder-greeting = Hallo{ $name },
reminder-intro = du wolltest an diesen Termin erinnert werden.
reminder-why = Auf der Seite des Termins kannst du die Erinnerung ändern oder ausschalten.

# ---- The rest of the suite ----
layers = Aus der Suite
layer-holiday = Feiertage
layer-shift = Meine Schichten
layer-absence = Abwesenheiten
layer-task = Fällige Aufgaben
layer-invoice = Fällige Rechnungen
layer-holiday-one = Feiertag
layer-shift-one = Meine Schicht
layer-absence-one = Abwesenheit
layer-task-one = Aufgabe fällig
layer-invoice-one = Rechnung fällig
away = { $name } ist abwesend
away-half = { $name } ist einen halben Tag abwesend
dates-missing = Einige Termine fehlen, weil von { $apps } gerade keine Antwort kommt.
field-links = Verknüpft mit
record-contact = Kontakt
record-deal = Deal
record-project = Projekt
records-contact = Kontakte
records-deal = Deals
records-project = Projekte
link-search = Eintrag nach Namen suchen
link-search-button = Suchen
link-chosen = Ausgewählt
link-nothing-found = Zu „{ $q }“ wurde nichts gefunden.
link-missing = Von { $apps } kommt gerade keine Antwort, deshalb kann hier etwas fehlen.
link-none = Nichts
link-add = Verknüpfen
link-remove = Verknüpfung mit { $name } entfernen
link-help = Der Termin steht dann auch auf der Seite dieses Eintrags, aber nur für alle, die ihn auch hier lesen dürfen.
link-target-invalid = „{ $value }“ ist kein Kontakt, Deal oder Projekt, mit dem ein Termin verknüpft werden kann.
links-too-many = Ein Termin kann mit höchstens { $max } Kontakten, Deals und Projekten verknüpft werden.

# ---- Abonnieren ----
feed-subscribe = Abonnieren
feed-subscribe-named = „{ $name }“ abonnieren
feed-heading = „{ $name }“ abonnieren
feed-address = Geheime Adresse
feed-intro = Mit einer geheimen Adresse zeigt dir auch ein anderes Programm diesen Kalender, zum Beispiel der Kalender auf deinem Handy. Wer die Adresse kennt, kann ohne Anmeldung mitlesen, deshalb solltest du sie wie ein Passwort behandeln.
feed-contents-own = Darüber sind alle deine Termine zu lesen, auch die privaten.
feed-contents-busy = Darüber ist nur zu sehen, wann die Person belegt ist, so wie hier auch. Das gilt für ein Jahr zurück und ein Jahr voraus.
feed-contents-read = Darüber sind die Termine zu lesen, die du auch hier siehst. Private Termine anderer erscheinen nur als belegte Zeit.
feed-new = Deine neue Adresse
feed-once = Die Adresse wird nur jetzt angezeigt, weil wir sie nicht im Klartext speichern. Trage sie deshalb gleich überall ein, wo du den Kalender sehen möchtest. Dieselbe Adresse funktioniert in mehreren Programmen.
feed-copy = Kopieren
feed-copied = Kopiert
feed-open = Im Kalenderprogramm öffnen
feed-made = Du hast am { $date } eine Adresse für diesen Kalender erstellt.
feed-used = Zuletzt hat sie ein Programm am { $date } abgerufen.
feed-unused = Bisher hat sie noch kein Programm abgerufen.
feed-lost = Sie lässt sich nicht noch einmal anzeigen, aber du kannst sie durch eine neue ersetzen.
feed-create = Adresse erstellen
feed-replace = Durch eine neue ersetzen
feed-replace-confirm = Eine neue Adresse erstellen? Die bisherige funktioniert dann sofort nicht mehr, und du musst die neue in jedem Programm eintragen, das diesen Kalender abonniert hat.
feed-remove = Adresse abschalten
feed-remove-confirm = Die Adresse abschalten? Programme, die den Kalender darüber abonniert haben, bekommen dann keine Termine mehr.
feed-how = So abonnierst du den Kalender
feed-apple = iPhone und Mac
feed-apple-how = Wähle gleich nach dem Erstellen „Im Kalenderprogramm öffnen“ und bestätige das Abonnement. Wenn du es auf dem Mac in iCloud ablegst, erscheint der Kalender auch auf dem iPhone.
feed-google = Google Kalender
feed-google-how = Klicke im Browser neben „Weitere Kalender“ auf das Pluszeichen, wähle „Per URL“ und füge die Adresse ein. Google ruft sie nur selten ab, deshalb kann es einen Tag dauern, bis eine Änderung dort ankommt.
feed-outlook = Outlook
feed-outlook-how = Wähle im Kalender „Kalender hinzufügen“ und dann „Aus dem Internet abonnieren“, und füge die Adresse dort ein. Auch hier können Änderungen einige Stunden brauchen.
feed-thunderbird = Thunderbird
feed-thunderbird-how = Lege einen neuen Kalender an, wähle „Im Netzwerk“ und füge die Adresse ein. Einen Benutzernamen brauchst du nicht.
feed-readonly = In einem abonnierten Kalender kannst du Termine nur ansehen. Wenn du sie auch in deinem Programm eintragen und ändern möchtest, verbinde stattdessen das Gerät.
feed-both-ways = Handy und Computer verbinden

# Handy und Computer verbinden (ADR 92)
devices-title = Handy und Computer verbinden
devices-link = Mit Handy und Computer verbinden
devices-new = Neues Gerät
devices-intro = Mit dem Kalenderprogramm auf deinem Handy oder Computer kannst du deine Termine ansehen, eintragen und ändern, und alles bleibt auf beiden Seiten gleich. Dafür bekommt jedes Gerät ein eigenes Passwort, das nur für den Kalender gilt.
devices-name = Name des Geräts
devices-name-help = Der Name hilft dir später, das richtige Gerät wieder zu entfernen, zum Beispiel wenn du es verloren hast.
devices-create = Passwort erstellen
device-name-invalid = Gib dem Gerät einen Namen mit höchstens { $max } Zeichen.
devices-too-many = Mehr als { $max } Geräte lassen sich nicht verbinden. Entferne zuerst eines, das du nicht mehr benutzt.
devices-made = Zugang für „{ $name }“
devices-made-intro = Trage diese drei Angaben in deinem Kalenderprogramm ein. Wo das geht, steht weiter unten.
devices-server = Server
devices-user = Benutzername
devices-password = Passwort
devices-once = Das Passwort wird nur jetzt angezeigt, weil wir es nicht im Klartext speichern. Wenn du es verlierst, entfernst du das Gerät und verbindest es neu.
copy-named = { $name } kopieren
devices-no-sign-in = Dieser Kalender läuft zur Entwicklung ohne Anmeldung, deshalb gibt es keine Passwörter. Programme erreichen ihn unter { $server } mit beliebigem Namen und Passwort.
devices-how = So verbindest du das Gerät
devices-iphone = iPhone und iPad
devices-iphone-how = Öffne die Einstellungen, tippe auf „Apps“ und dann auf „Kalender“. Dort fügst du einen Account hinzu, je nach Version des Systems unter „Kalender-Accounts“. In der Liste der Anbieter tippst du auf „Anderen Account hinzufügen“ und dann auf „CalDAV-Account“. Dort trägst du Server, Benutzername und Passwort ein. Auf der nächsten Seite lässt du „Kalender“ eingeschaltet und schaltest „Erinnerungen“ aus. Falls „Kalender“ dort nicht erscheint, brich ab und füge den Account noch einmal hinzu.
devices-mac = Mac
devices-mac-how = Wähle im Programm Kalender im Menü „Kalender“ den Punkt „Account hinzufügen“ und dort „Anderer CalDAV-Account“. Als Accounttyp stellst du „Manuell“ ein.
devices-android = Android
devices-android-how = Android braucht dafür eine zusätzliche App. Installiere DAVx⁵, füge dort ein Konto hinzu und wähle die Anmeldung mit URL und Benutzername. Als Basis-URL trägst du den Server ein. Danach erscheinen die Termine in deiner gewohnten Kalender-App.
devices-thunderbird = Thunderbird
devices-thunderbird-how = Lege einen neuen Kalender an, wähle „Im Netzwerk“ und trage Benutzername und Server ein. Thunderbird fragt dann nach dem Passwort und zeigt dir die Kalender zur Auswahl.
devices-outlook = Outlook
devices-outlook-how = Outlook kann sich so nicht verbinden. Du kannst dort aber einzelne Kalender zum Ansehen abonnieren, wenn du unter „Alle Kalender“ auf „Abonnieren“ klickst.
devices-limits = Auf dem Gerät erscheinen dein eigener Kalender, die Teamkalender und die Kalender von Kollegen, die dir ihre Termine zeigen. Private Termine anderer, Fälligkeiten, Abwesenheiten und Feiertage siehst du nur hier.
devices-connected = Verbundene Geräte
devices-connected-intro = Wenn du ein Gerät verloren hast oder nicht mehr benutzt, entferne es hier. Seine Termine bleiben im Kalender.
device-created = Verbunden am { $date }.
device-used = Zuletzt benutzt am { $date }.
device-unused = Noch nicht benutzt.
device-remove = Entfernen
device-remove-named = „{ $name }“ entfernen
device-remove-confirm = „{ $name }“ entfernen? Das Passwort funktioniert dann nicht mehr, und das Programm bekommt keine Termine mehr.

# ---- Einladungen (ADR 93) ----
nav-invitations = Einladungen
nav-free = Freie Zeiten
invitations-intro = Hier stehen die Termine, zu denen dich jemand eingeladen hat und die noch nicht vorbei sind. In deinen Kalender kommen sie erst, wenn du zusagst oder „Vielleicht“ antwortest.
invitations-empty = Im Moment hat dich niemand zu einem Termin eingeladen, der noch bevorsteht.
invitations-waiting = { $count ->
    [one] Eine Einladung wartet auf deine Antwort
   *[other] { $count } Einladungen warten auf deine Antwort
}
field-invited-by = Eingeladen von
field-answer = Antwort
field-invitation = Einladung
field-guests = Eingeladen
answer-open = Noch keine Antwort
answer-accepted = Zugesagt
answer-maybe = Vielleicht
answer-declined = Abgesagt
answer-say-accepted = Zusagen
answer-say-maybe = Vielleicht
answer-say-declined = Absagen
answer-date = Für einen einzelnen Termin antworten
answer-date-help = Die Antwort gilt dann nur für diesen einen Termin. Termine ohne Zusatz richten sich nach der Antwort für die ganze Serie, und eine neue Antwort für die ganze Serie ersetzt die einzelnen.
answer-for = Die Antwort gilt für
field-date = Termin
dates-too-many = Bei einer Serie lassen sich höchstens { $max } Termine einzeln beantworten. Bitte antworte stattdessen für die ganze Serie.
guest-dates = Andere Antwort für { $dates }
answer-invalid = „{ $value }“ ist keine Antwort auf eine Einladung, möglich sind accepted, maybe und declined.
invitation-open = Du hast noch nicht geantwortet, deshalb steht der Termin noch nicht in deinem Kalender.
invitation-accepted = Du hast zugesagt, und der Termin steht in deinem Kalender.
invitation-maybe = Du kommst vielleicht, und der Termin steht so lange in deinem Kalender.
invitation-declined = Du hast abgesagt. Bis der Termin vorbei ist, kannst du es dir noch anders überlegen.
invitation-open-some = Für die ganze Serie hast du noch nicht geantwortet. In deinem Kalender stehen nur die Termine, für die du zugesagt hast.
invitation-open-kept = Die Zeit hat sich geändert, deshalb brauchen wir noch einmal deine Antwort. Bis dahin bleibt der Termin in deinem Kalender.
invitation-declined-some = Du hast die Serie abgesagt. In deinem Kalender stehen nur die Termine, für die du zugesagt hast.
invitation-date-accepted = Für { $when } hast du zugesagt.
invitation-date-maybe = Für { $when } hast du „Vielleicht“ geantwortet.
invitation-date-declined = Für { $when } hast du abgesagt, und dieser Termin steht nicht in deinem Kalender.
invitation-to-event = Zum Termin
invitation-from = { $name } hat dich eingeladen.
invitation-event-help = Nur wer eingeladen hat, kann den Termin ändern, und Änderungen erscheinen von selbst auch hier. Wenn du absagst, verschwindet er aus deinem Kalender.
invitation-zone = Zeitzone { $zone }
event-is-invitation = Zu diesem Termin wurde jemand eingeladen, und ändern kann ihn nur, wer eingeladen hat. Absagen lässt er sich über die Einladung.
event-over = Dieser Termin ist schon vorbei.
guest-add = Einladen
guest-invite = Einladung senden
guest-emails = E-Mail-Adressen von anderen
guest-emails-help = Mehrere Adressen trennst du mit einem Komma. Sie bekommen den Termin mit Ort und Notizen per Mail und können ohne Konto antworten.
guest-find-time = Freie Zeiten der Kollegen vergleichen
guest-remove = { $name } ausladen
guest-remove-confirm = { $name } ausladen? Wer schon eine Einladung bekommen hat, erfährt davon per Mail.
guest-required = Bitte wähle jemanden aus oder gib eine E-Mail-Adresse ein.
guest-email-invalid = „{ $value }“ ist keine vollständige E-Mail-Adresse.
guest-unknown = Einladen lassen sich hier nur Mitglieder mit einem eigenen Kalender. Wer als Gast in der Suite ist, bekommt die Einladung über die E-Mail-Adresse.
guest-owns-calendar = Der Termin steht schon im Kalender dieser Person, deshalb brauchst du sie nicht einzuladen.
guests-too-many = Zu einem Termin lassen sich höchstens { $max } Personen einladen.
guest-mail-waiting = Die Mail geht in den nächsten Minuten hinaus.
guest-mail-failed = Die Mail konnte nicht gesendet werden. Du kannst die Person noch einmal einladen oder ihr diese Adresse selbst schicken, damit sie antworten kann.
guest-mail-by-hand = Für Einladungen per Mail ist noch kein Postfach eingerichtet. Schicke der Person diese Adresse selbst, dann kann sie den Termin ansehen und antworten.
guest-url = Adresse zum Antworten für { $name }
change-guests-note = Zu diesem Termin sind Personen eingeladen. Sie erfahren nach etwa einer Minute per Mail von deiner Änderung, und wenn sich die Zeit ändert, müssen sie neu antworten.
delete-guests-note = Alle, die eingeladen sind, bekommen eine Absage.

# Freie Zeiten
free-who = Mit wem
free-nobody = Von deinen Kollegen hat noch niemand den Kalender geöffnet, deshalb lässt sich nichts vergleichen.
free-length = Dauer
free-minutes = { $count } Minuten
free-times = Zeiten, die allen passen
free-none = In dieser Woche gibt es keine gemeinsame freie Zeit, die lang genug ist. Versuche es mit einer kürzeren Dauer oder in einer anderen Woche.
free-help = Berücksichtigt sind Montag bis Freitag von 8 bis 18 Uhr und nur die eigenen Kalender der ausgewählten Personen, also keine Teamkalender, Feiertage und Abwesenheiten.
free-away = An diesem Tag abwesend: { $names }

# Mails zu Einladungen
mail-someone = Jemand aus dem Team
mail-subject-invite = Einladung: { $title }
mail-subject-moved = Neue Zeit: { $title }
mail-subject-update = Geändert: { $title }
mail-subject-open = Geändert: { $title }
mail-subject-cancel = Abgesagt: { $title }
mail-subject-uninvite = Ausgeladen: { $title }
mail-invite = { $name } lädt dich zu diesem Termin ein.
mail-moved = { $name } hat die Zeit für diesen Termin geändert. Deshalb brauchen wir noch einmal deine Antwort.
mail-update = { $name } hat diesen Termin geändert. Deine Antwort gilt weiterhin.
mail-open = { $name } hat diesen Termin geändert. Deine Antwort fehlt uns noch.
mail-cancel = { $name } hat diesen Termin abgesagt. Falls er in deinem Kalender stand, haben wir ihn dort entfernt.
mail-uninvite = { $name } hat deine Einladung zu diesem Termin zurückgenommen. Falls er in deinem Kalender stand, haben wir ihn dort entfernt.
mail-answer-there = Dort kannst du zusagen oder absagen. In deinen Kalender kommt der Termin erst mit deiner Antwort.
mail-see-there = Dort siehst du den Termin und kannst deine Antwort ändern.
mail-out-greeting = Guten Tag,
mail-out-invite = { $name } lädt Sie zu diesem Termin ein.
mail-out-moved = { $name } hat die Zeit für diesen Termin geändert und bittet Sie noch einmal um eine Antwort.
mail-out-update = { $name } hat diesen Termin geändert. So sieht er jetzt aus.
mail-out-open = { $name } hat diesen Termin geändert. So sieht er jetzt aus, und Ihre Antwort steht noch aus.
mail-out-cancel = { $name } hat diesen Termin abgesagt.
mail-out-uninvite = { $name } hat Ihre Einladung zu diesem Termin zurückgenommen.
mail-out-answer = Antworten können Sie in Ihrem Mailprogramm oder auf dieser Seite, für die Sie kein Konto brauchen:
mail-told-accepted = { $name } hat zugesagt: { $title }
mail-told-maybe = { $name } kommt vielleicht: { $title }
mail-told-declined = { $name } hat abgesagt: { $title }
mail-told-dates = { $name } hat für einzelne Termine geantwortet: { $title }
mail-told-dates-text = { $name } hat für einzelne Termine von „{ $title }“ geantwortet:
mail-told-accepted-text = { $name } hat deine Einladung zu diesem Termin angenommen.
mail-told-maybe-text = { $name } kommt vielleicht zu diesem Termin.
mail-told-declined-text = { $name } kann zu diesem Termin nicht kommen.

# Die Seite für Eingeladene von außen
public-open = Bitte geben Sie Bescheid, ob Sie kommen können.
public-accepted = Sie haben zugesagt. Bis der Termin vorbei ist, können Sie Ihre Antwort hier ändern.
public-maybe = Sie kommen vielleicht. Bis der Termin vorbei ist, können Sie Ihre Antwort hier ändern.
public-declined = Sie haben abgesagt. Bis der Termin vorbei ist, können Sie Ihre Antwort hier ändern.
public-date-accepted = Für { $when } haben Sie zugesagt.
public-date-maybe = Für { $when } haben Sie „Vielleicht“ geantwortet.
public-date-declined = Für { $when } haben Sie abgesagt.
public-closed = Einladung
public-not-there = Unter dieser Adresse gibt es keine Einladung mehr. Vielleicht wurde der Termin abgesagt, oder in der Adresse fehlt ein Zeichen.
public-thanks = Vielen Dank, Ihre Antwort ist angekommen.
public-file = Termin für den eigenen Kalender herunterladen

# Einstellungen
settings-title = Einstellungen des Kalenders
settings-saved = Die Einstellungen sind gespeichert.
settings-mail = Einladungen per Mail
settings-mail-intro = Wer kein Konto in der Suite hat, bekommt Einladungen aus einem Postfach von tiny-crm. Auch die Antworten kommen dorthin zurück und werden beim Termin eingetragen, ohne dass daraus ein Ticket entsteht.
settings-mail-intro-one-way = Wer kein Konto in der Suite hat, bekommt Einladungen aus einem Postfach von tiny-crm. Weil deine Organisation gerade keine Tickets benutzt, werden dort keine Mails abgeholt. Deshalb zählen im Termin nur Antworten, die über den Link in der Einladung gegeben werden.
settings-mailbox = Postfach
settings-mailbox-none = Keines, Einladungen verschickt jeder selbst
settings-mailbox-help = Zur Auswahl stehen die Postfächer, aus denen tiny-crm Mails senden kann. Alle Mitglieder können dann in seinem Namen einladen.
settings-mailbox-unknown = Postfach Nr. { $id }
settings-crm-down = tiny-crm antwortet gerade nicht, deshalb lassen sich die Postfächer nicht anzeigen.
settings-crm-off = Mails nach außen gehen über die Postfächer von tiny-crm, und diese App ist zurzeit ausgeschaltet. Deshalb bekommen Personen außerhalb der Organisation gerade keine Einladungen.
settings-providers = Kalender von Google und Microsoft
settings-providers-intro = Damit sich deine Kollegen mit ihrem Konto dort verbinden können, braucht die Suite eine App, die eure Organisation beim Anbieter anlegt.

# Kalender, die jemand woanders führt
busy-outside = Belegt ({ $name })
outside-link = Andere Kalender als belegte Zeit
outside-title = Andere Kalender
outside-intro = Wenn du auch woanders Termine hast, zum Beispiel in einem privaten Kalender, dann kann dein Kalender hier diese Zeiten als belegt zeigen. Kollegen sehen dann, dass du nicht kannst, aber weder den Grund noch den Namen des anderen Kalenders. Gespeichert werden nur die Zeiten, und dort wird nichts geändert.
outside-yours = Deine anderen Kalender
outside-connected = Der Kalender ist verbunden.
outside-kind-address = Adresse
outside-kind-google = Google
outside-kind-microsoft = Microsoft
outside-fetched = Zuletzt gelesen am { $date }.
outside-still = Bis dahin gelten die Zeiten vom { $date }.
outside-skipped = { $count ->
    [one] Einen Termin darin konnten wir nicht verstehen, deshalb fehlt seine Zeit.
   *[other] { $count } Termine darin konnten wir nicht verstehen, deshalb fehlen ihre Zeiten.
}
outside-off = Ein Admin hat die Verbindung zu diesem Anbieter ausgeschaltet. Solange zählen diese Zeiten nicht als belegt.
outside-refresh = Jetzt lesen
outside-refresh-named = „{ $name }“ jetzt lesen
outside-again = Neu verbinden
outside-again-named = „{ $name }“ neu verbinden
outside-remove = Entfernen
outside-remove-named = „{ $name }“ entfernen
outside-remove-confirm = „{ $name }“ entfernen? Die Zeiten daraus zählen dann hier nicht mehr als belegt. Im anderen Kalender ändert sich nichts.
outside-account = Mit einem Konto verbinden
outside-account-intro = Du meldest dich beim Anbieter an und erlaubst dort, dass wir deinen Hauptkalender lesen. Er wird alle 15 Minuten neu gelesen. Die Erlaubnis kannst du auch in deinem Konto beim Anbieter jederzeit zurücknehmen.
outside-connect-google = Mit Google verbinden
outside-connect-microsoft = Mit Microsoft verbinden
outside-address = Kalender mit einer Adresse
outside-address-intro = Die meisten Kalender haben eine geheime Adresse, unter der andere Programme mitlesen können. Wir lesen sie einmal in der Stunde und speichern sie verschlüsselt.
outside-name = Name
outside-name-help = Den Namen siehst nur du.
outside-url = Geheime Adresse
outside-add = Kalender verbinden
outside-where = Wo du die Adresse findest
outside-where-google = Öffne im Browser die Einstellungen des Kalenders. Unter „Kalender integrieren“ steht die „Privatadresse im iCal-Format“.
outside-where-outlook = Öffne im Browser die Einstellungen und dort unter „Kalender“ den Punkt „Freigegebene Kalender“. Veröffentliche den Kalender und kopiere den ICS-Link. Wenn du nur die Verfügbarkeit veröffentlichst, genügt das hier.
outside-icloud = iCloud
outside-where-icloud = Schalte bei der Freigabe des Kalenders „Öffentlicher Kalender“ ein und kopiere den Link. Wer ihn kennt, kann alle Termine darin lesen.
outside-too-many = Mehr als { $max } andere Kalender lassen sich nicht verbinden. Entferne zuerst einen, den du nicht mehr brauchst.
outside-cancelled = Du hast die Anmeldung abgebrochen, deshalb ist nichts verbunden.
outside-state-invalid = Die Anmeldung hat zu lange gedauert oder wurde schon benutzt. Bitte verbinde den Kalender noch einmal.
outside-sign-in-failed = Die Anmeldung beim Anbieter hat nicht geklappt. Versuche es noch einmal, und wende dich an einen Admin, wenn es dabei bleibt.
outside-unreachable = Der Kalender ist gerade nicht zu erreichen. Wir versuchen es bald wieder.
outside-gone = Unter dieser Adresse gibt es keinen Kalender, oder sie gilt nicht mehr.
outside-no-calendar = Unter dieser Adresse liegt etwas anderes als ein Kalender. Prüfe, ob du die Adresse für andere Programme kopiert hast und nicht die der Webseite.
outside-too-large = Dieser Kalender ist zu groß, um ihn zu lesen.
outside-internal = Diese Adresse liegt im eigenen Netz des Servers und wird deshalb nicht gelesen.
outside-own = Das ist eine Adresse dieses Kalenders hier. Seine Zeiten kennt er schon.
outside-address-invalid = Das ist keine Adresse, die wir lesen können. Sie muss mit https:// oder webcal:// anfangen.
outside-no-key = Andere Kalender lassen sich erst verbinden, wenn auf dem Server ein Schlüssel zum Verschlüsseln hinterlegt ist. Das macht, wer den Server betreibt, mit der Einstellung TINY_CALENDAR_SECRET_KEY.
outside-signed-out = Die Anmeldung beim Anbieter gilt nicht mehr. Bitte verbinde den Kalender neu.
outside-denied = Der Anbieter lässt uns diesen Kalender nicht lesen. Verbinde ihn neu und erlaube dabei den Zugriff auf den Kalender.
outside-client = Der Anbieter nimmt die App eurer Organisation nicht an. Ein Admin muss sie in den Einstellungen des Kalenders prüfen.

# Die App beim Anbieter, für Admins
setup-title-google = Google Kalender einrichten
setup-title-microsoft = Microsoft 365 einrichten
setup-app = App eurer Organisation
setup-intro-google = Zwischen euren Kalendern und der Suite steht niemand Drittes, deshalb legt ihr in der Google Cloud Console eine eigene App an. Sie erfährt nur, wann jemand belegt ist.
setup-intro-microsoft = Zwischen euren Kalendern und der Suite steht niemand Drittes, deshalb legt ihr im Microsoft Entra Admin Center eine eigene App an. Sie darf Termine ohne ihren Text lesen, und gespeichert werden nur die Zeiten.
setup-steps-google = Schalte im Projekt die Google Calendar API ein, wähle beim Zustimmungsbildschirm „Intern“ und gib den Bereich calendar.freebusy frei. Erstelle dann eine OAuth-Client-ID für eine Webanwendung und trage dort die Weiterleitungsadresse ein.
setup-steps-microsoft = Registriere eine App für die Konten eurer Organisation und trage die Weiterleitungsadresse für die Plattform „Web“ ein. Füge unter den API-Berechtigungen bei Microsoft Graph die delegierte Berechtigung Calendars.ReadBasic hinzu, und erstelle einen geheimen Clientschlüssel.
setup-redirect = Weiterleitungsadresse
setup-client-id = Client-ID
setup-client-secret = Clientschlüssel
setup-secret-keep = Ein Schlüssel ist gespeichert. Lass das Feld leer, um ihn zu behalten.
setup-tenant = Verzeichnis-ID (Mandant)
setup-tenant-help = Du findest sie in der Übersicht der App. Ohne Angabe können sich Konten aus jeder Organisation anmelden, die die App zulässt.
setup-off = Diese Verbindung ist ausgeschaltet. Einschalten kannst du sie in der Verwaltung unter „Integrationen“.
outside-setup-incomplete = Trage die Client-ID und den Clientschlüssel ein.
outside-setup-invalid = Eine der Angaben sieht nicht richtig aus. Kopiere sie noch einmal aus der Verwaltung des Anbieters.

# ---- Buchungsseite ----

booking-link = Buchungsseite
booking-title = Deine Buchungsseite
booking-intro = Auf dieser Seite können sich Leute von außen eine freie Zeit in deinem Kalender aussuchen, ohne ein Konto zu brauchen. Sie sehen nur, welche Zeiten frei sind, und nie, was du sonst vorhast.
booking-saved = Deine Buchungsseite ist gespeichert.
booking-enabled = Die Seite ist für alle offen, die ihre Adresse haben
booking-url = Adresse deiner Buchungsseite
booking-open = Seite öffnen
booking-no-mailbox = Für Einladungen ist noch kein Postfach ausgewählt, deshalb bekommen Besucher keine Bestätigung per Mail. Sie sehen ihren Termin stattdessen auf einer Seite, und ein Admin kann das Postfach in den Einstellungen des Kalenders auswählen.
booking-slug = Ende der Adresse
booking-slug-help = Die Seite ist dann unter { $base } und diesem Text zu finden. Möglich sind kleine Buchstaben, Ziffern und Bindestriche. Wenn du ihn änderst, gilt die alte Adresse nicht mehr.
booking-what = Was gebucht werden kann
booking-what-help = Das ist die Überschrift der Seite, und zusammen mit dem Namen des Besuchers wird daraus der Titel des Termins.
booking-text = Beschreibung
booking-text-help = Hier kannst du schreiben, worum es in dem Gespräch geht und was Besucher dafür vorbereiten sollten.
booking-where = Ort oder Meeting-Link
booking-where-help = Besucher erfahren das erst, wenn sie gebucht haben, nämlich in der Bestätigung und auf der Seite zu ihrem Termin.
booking-length = Dauer
booking-buffer = Pause davor und danach
booking-notice = Vorlauf mindestens
booking-ahead = Buchbar für die nächsten
booking-none = Keine
booking-minutes = { $count ->
    [one] { $count } Minute
   *[other] { $count } Minuten
}
booking-hours = { $count ->
    [one] { $count } Stunde
   *[other] { $count } Stunden
}
booking-days = { $count ->
    [one] { $count } Tag
   *[other] { $count } Tage
}
booking-when = Zeiten
booking-starts = { $day }, von
booking-ends = { $day }, bis
booking-when-help = Die Zeiten gelten in der Zeitzone { $zone }. Tage ohne Zeiten sind nicht buchbar, ebenso Feiertage und Tage, an denen du laut tiny-time nicht da bist. Wenn deine Mittagspause frei bleiben soll, trage sie als wiederkehrenden Termin in deinen Kalender ein.
booking-contact = Besucher als Kontakte in tiny-crm anlegen
booking-contact-help = Gibt es dort schon einen Kontakt mit der Adresse, wird der Termin nur mit ihm verknüpft, und der Kontakt bleibt, wie er ist.
booking-contact-note = Hat am { $date } über eine Buchungsseite einen Termin gebucht.
booking-slug-invalid = Das Ende der Adresse braucht { $min } bis { $max } Zeichen. Möglich sind kleine Buchstaben, Ziffern und Bindestriche, aber kein Bindestrich am Anfang oder am Ende.
booking-slug-taken = Diese Adresse hat schon die Buchungsseite von jemand anderem.
booking-title-required = Bitte gib an, was gebucht werden kann.
booking-text-too-long = Dieser Text darf höchstens { $max } Zeichen haben.
booking-choice-invalid = { $value } gehört nicht zu den Werten, die zur Auswahl stehen.
booking-hours-invalid = Jeder Tag braucht einen Anfang und ein Ende, und dazwischen muss mindestens ein Termin von { $minutes } Minuten passen.
booking-hours-required = Bevor die Seite offen sein kann, braucht sie an mindestens einem Tag Zeiten.
field-booked-by = Gebucht von
field-booked-with = Termin mit

book-choose = Zeit auswählen
book-later = Spätere Tage
book-first = Zurück zu den ersten Tagen
book-nothing = Im Moment gibt es keine freien Zeiten.
book-zone = Zeiten anzeigen
book-zone-own = Ihr Gerät ist auf eine andere Zeitzone eingestellt.
book-other = Andere Zeit auswählen
book-name = Ihr Name
book-email = Ihre E-Mail-Adresse
book-email-help = An diese Adresse gehen die Bestätigung und spätere Änderungen am Termin.
book-message = Nachricht (freiwillig)
book-website = Bitte lassen Sie dieses Feld leer
book-data = Wir verwenden Ihre Angaben für diesen Termin. { $name } bekommt sie zu sehen und ebenso alle, die hier die Kontakte pflegen.
book-privacy = Datenschutzerklärung
book-submit = Termin buchen

booking-name-required = Bitte geben Sie Ihren Namen an.
booking-name-invalid = Bitte geben Sie nur Ihren Namen an, ohne Web- oder E-Mail-Adressen und mit höchstens { $max } Zeichen.
booking-email-invalid = Diese E-Mail-Adresse ist nicht gültig.
booking-message-too-long = Die Nachricht darf höchstens { $max } Zeichen haben.
booking-taken = Diese Zeit ist nicht mehr frei. Bitte wählen Sie eine andere.
booking-page-full = Heute können hier keine weiteren Termine gebucht werden. Bitte versuchen Sie es morgen noch einmal.
booking-too-many = Für diese E-Mail-Adresse stehen schon { $max } Termine bevor. Sobald einer davon vorbei ist, können Sie einen weiteren buchen.
booking-cancelled = Dieser Termin wurde abgesagt, und seine Zeit kann inzwischen an jemand anderen vergeben sein. Bitte buchen Sie einen neuen.
booking-closed = Termin buchen
booking-not-there = Unter dieser Adresse gibt es keine Buchungsseite. Vielleicht wurde sie geschlossen, oder in der Adresse fehlt ein Zeichen.
booking-unavailable = Im Moment lassen sich keine Termine buchen. Bitte versuchen Sie es in ein paar Minuten noch einmal.
booking-too-often = Von Ihrem Anschluss kamen zu viele Anfragen. Bitte versuchen Sie es etwas später noch einmal.
booking-refused = Die Buchung konnte nicht angenommen werden. Bitte öffnen Sie die Seite noch einmal und wählen Sie eine Zeit aus.

booked-open = Die Zeit Ihres Termins hat sich geändert. Bitte geben Sie Bescheid, ob Ihnen die neue passt.
booked-accepted = Ihr Termin ist gebucht.
booked-maybe = Sie kommen vielleicht zu diesem Termin. Die Zeit ist für Sie reserviert.
booked-declined = Sie haben diesen Termin abgesagt.
booked-again = Neuen Termin buchen
booked-thanks = Vielen Dank, Ihr Termin ist gebucht. Bitte heben Sie die Adresse dieser Seite auf, denn hier können Sie den Termin absagen.
booked-thanks-mail = Vielen Dank, Ihr Termin ist gebucht. Eine Bestätigung kommt per Mail.
booked-cancel = Termin absagen
booked-cancel-note = Die Zeit wird dann für andere frei, deshalb lässt sich das nicht zurücknehmen.
booked-cancel-now = Jetzt absagen

mail-subject-booked = Termin: { $title }
mail-out-booked = Ihr Termin mit { $name } ist gebucht.
mail-out-booked-link = Auf dieser Seite, für die Sie kein Konto brauchen, können Sie den Termin ansehen und absagen:
mail-subject-new-booking = Neuer Termin: { $title }
mail-booked-text = { $name } hat auf deiner Buchungsseite einen Termin gebucht.
mail-booked-message = Nachricht:

settings-booking = Buchungsseiten
settings-privacy = Adresse der Datenschutzerklärung
settings-privacy-help = Mitglieder können eine Buchungsseite öffnen, auf der Leute von außen ihren Namen und ihre E-Mail-Adresse hinterlassen. Wenn du hier die Adresse eurer Datenschutzerklärung einträgst, verweist die Seite darauf.
settings-privacy-invalid = Die Adresse der Datenschutzerklärung muss mit https:// oder http:// beginnen und darf keine Leerzeichen enthalten.
