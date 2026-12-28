# tiny-books (ADR 85), Deutsch.

nav-receipts = Belege
nav-settings = Einstellungen

save = Speichern
delete = Löschen

command-go-categories = Belegkategorien

upload-heading = Belege einreichen
upload-help = Wähle Fotos oder PDFs von Belegen und Rechnungen aus, oder die XML-Dateien von E-Rechnungen. Aus jeder Datei wird ein eigener Beleg, und jede darf bis zu { $max } MB groß sein.
upload-choose = Dateien
upload-submit = Hochladen
upload-camera = Foto aufnehmen
upload-busy = Wird hochgeladen …
upload-some-refused = Diese Dateien konnten nicht angenommen werden:
upload-no-file = Wähle mindestens eine Datei aus.
upload-broken = Die Übertragung ist abgebrochen, bevor sie vollständig war, deshalb kann ein Teil fehlen. Bitte sieh nach, welche Belege angekommen sind, und lade die übrigen noch einmal hoch.
upload-failed = Diese Datei konnte nicht gespeichert werden, weil bei uns etwas schiefgegangen ist. Bitte versuche es noch einmal.
too-many-files = Auf einmal lassen sich höchstens { $max } Dateien hochladen. Die Dateien vor dieser sind angekommen, bitte lade den Rest getrennt hoch.
file-empty = Diese Datei ist leer.
file-too-large = Diese Datei ist zu groß.
file-type = Diesen Dateityp können wir nicht als Beleg aufbewahren. Bitte nimm ein PDF, ein Foto als JPEG oder PNG oder die XML-Datei einer E-Rechnung.
files-full = Der Speicher für Dateien ist voll. Jemand muss in der Dateien-App Platz schaffen, bevor neue Belege gespeichert werden können.
files-unavailable = Die Originale liegen in der Dateien-App, und die antwortet gerade nicht. Es wurde nichts gespeichert oder geändert, bitte versuche es gleich noch einmal.
file-missing = Das Original dieses Belegs ist in der Dateien-App nicht mehr vorhanden, auch für uns nicht. Solange es fehlt, kann der Beleg nicht geprüft werden.
file-locked = Das Original dieses Belegs ist gesperrt, weil der Beleg geprüft wurde.
file-changed = Jemand hat das Original in der Dateien-App ersetzt, seit diese Seite geladen wurde. Du siehst jetzt das neue, bitte vergleiche es mit den Angaben, bevor du den Beleg prüfst.

tabs-label = Belege nach Stand
state-inbox = Eingang
state-checked = Geprüft
state-set_aside = Aussortiert
status-ready = Bereit zum Prüfen
status-incomplete = Unvollständig
payment-open = Zu zahlen
payment-partly = Teilweise bezahlt
payment-paid = Bezahlt
duplicate-tag = Vielleicht doppelt
column-by = Eingereicht von
column-status = Stand
column-total = Summe
filter-label = Belege filtern
filter-words = Lieferant, Nummer oder Notiz
filter-month = Monat
filter-month-all = Alle Monate
filter-category-all = Alle Kategorien
filter-apply = Filtern
filter-clear = Filter aufheben
empty-inbox = Hier wartet kein Beleg. Sobald du ein Foto oder ein PDF einreichst, steht es in dieser Liste, bis es jemand geprüft hat.
empty-checked = Es wurde noch kein Beleg geprüft. Wenn ein Beleg im Eingang vollständig ist und zu seinem Original passt, kann er geprüft werden und erscheint dann hier.
empty-set_aside = Es wurde nichts aussortiert. Hier landen doppelte Belege und Dateien, die gar keine Belege sind.
empty-filtered = Kein Beleg passt zu diesem Filter.
pages-label = Seiten
page-previous = Vorige Seite
page-next = Nächste Seite
page-total = { $count ->
    [one] { $count } Beleg
   *[other] { $count } Belege
}

notice-added = { $count ->
    [one] Ein Beleg ist angekommen und wartet im Eingang.
   *[other] { $count } Belege sind angekommen und warten im Eingang.
}
notice-photo = Das Foto liegt im Eingang, und du kannst gleich das nächste aufnehmen.
notice-photo-open = Diesen Beleg öffnen
notice-saved = Gespeichert.
notice-checked-next = Der Beleg ist geprüft, und das hier ist der nächste aus dem Eingang.
notice-checked-last = Der Beleg ist geprüft, und im Eingang wartet kein weiterer.
notice-set-aside = Der Beleg wurde aussortiert.
notice-deleted = Der Beleg wurde gelöscht. Sein Original liegt noch eine Weile im Papierkorb der Dateien-App.
notice-reopened = Der Beleg ist wieder im Eingang und kann dort korrigiert werden. Sein Original bleibt gesperrt.

set-aside = Aussortieren
reopen = Wieder öffnen
delete-confirm = Diesen Beleg löschen? Alles, was hier eingetragen wurde, geht verloren, und das Original kommt in den Papierkorb der Dateien-App.
handed-in-by = Eingereicht von { $by } am { $at }.
checked-by = Geprüft von { $by } am { $at }.
receipt-unnamed = Beleg { $id }

original-heading = Original
original-open = In neuem Tab öffnen
original-download = Herunterladen
original-alt = Original { $name }
original-storing = Das Original wird noch gespeichert.
original-no-preview = Das ist eine E-Rechnung in XML, die wir nicht lesbar anzeigen können. Du kannst sie herunterladen und in einem anderen Programm öffnen.
original-locked = Das Original ist gesperrt, weil dieser Beleg geprüft wurde. Es kann nicht mehr geändert oder gelöscht werden.

details-heading = Angaben
booked-label = Bezahlter Betrag in { $currency }
booked-help = Trage ein, was tatsächlich von eurem Konto abgegangen ist. Das steht auf dem Kontoauszug oder der Kartenabrechnung.
taxes-help = Trage einen Steuersatz und einen Betrag ein, dann ergeben sich die anderen daraus. Wenn auf dem Beleg andere Cent-Beträge stehen, trage die gedruckten ein.
rate = Satz in %
gross = Brutto
tax = Steuer
net = Netto
rate-add = Weiterer Satz
category-none = Noch nicht gewählt
project-none = Kein Projekt
project-unnamed = Projekt { $id }
more-fields = Zeitraum, USt-IdNr. und Notiz
on-the-spot = Das wurde sofort bezahlt, zum Beispiel bar oder mit Karte
save-and-check = Speichern und prüfen
check-help = Mit dem Prüfen bestätigst du, dass diese Angaben mit dem Original übereinstimmen. Danach kann niemand mehr das Original ändern oder löschen, auch wenn der Beleg später wieder geöffnet wird.
problems-heading = Das ist noch offen, bevor der Beleg geprüft werden kann:
rounding-note = Bei { $rate } % stehen auf dem Beleg { $printed } Steuer, wir kommen auf { $expected }. So ein kleiner Unterschied entsteht beim Runden, deshalb gilt der gedruckte Betrag.
in-correction = Dieser Beleg war schon geprüft und wird gerade korrigiert. Das können nur Personen, die Belege verwalten.
duplicate-text = Dieser Beleg ist vielleicht doppelt. Bitte vergleiche ihn mit den folgenden und sortiere einen davon aus, wenn es derselbe Einkauf ist.
duplicate-same-file = dieselbe Datei

payments-heading = Zahlungen
payment-date = Bezahlt am
payment-amount = Betrag
payment-add = Zahlung eintragen
payment-remove = Zahlung über { $amount } vom { $date } entfernen
payment-remove-confirm = Diese Zahlung entfernen? Im Verlauf bleibt sie vermerkt.

history-heading = Verlauf
history-set = { $field } ist jetzt „{ $to }“.
history-cleared = { $field } war „{ $from }“ und ist jetzt leer.
history-changed = { $field } war „{ $from }“ und ist jetzt „{ $to }“.
event-handed_in = Eingereicht
event-changed = Geändert
event-checked = Geprüft
event-reopened = Wieder geöffnet
event-set_aside = Aussortiert
event-payment_added = Zahlung eingetragen
event-payment_removed = Zahlung entfernt
event-file_replaced = Original in der Dateien-App ersetzt

change-supplier = Lieferant
change-vat-id = USt-IdNr. des Lieferanten
change-number = Beleg- oder Rechnungsnummer
change-date = Datum
change-service-from = Zeitraum von
change-service-to = Zeitraum bis
change-currency = Währung
change-total = Zu zahlender Betrag
change-booked = Bezahlter Betrag
change-tax-case = Steuerliche Behandlung
change-category = Kategorie
change-project = Projekt
change-taxes = Steuer nach Sätzen
change-note = Notiz
change-payment = Zahlung

tax-case-standard = Steuer auf dem Beleg ausgewiesen
tax-case-small_business = Lieferant ist Kleinunternehmer und berechnet keine Steuer
tax-case-exempt = Steuerfrei
tax-case-reverse_charge = Wir schulden die Steuer (Reverse Charge)
tax-case-intra_community = Ware aus einem anderen EU-Land
tax-case-import = Einfuhr von außerhalb der EU
tax-case-no_deduction = Steuer ausgewiesen, aber nicht abziehbar

category-goods = Waren und Material
category-services = Fremdleistungen
category-software = Software und Hosting
category-office = Bürobedarf
category-equipment = Geräte und Ausstattung
category-telecom = Telefon und Internet
category-rent = Miete und Nebenkosten
category-travel = Reisen
category-vehicle = Fahrzeuge
category-meals = Bewirtung
category-advertising = Werbung
category-insurance = Versicherungen
category-fees = Gebühren und Beiträge
category-training = Fortbildung und Bücher
category-other = Sonstiges

categories-help = Zu jedem Beleg wird eine dieser Kategorien gewählt. Du kannst ihnen andere Namen geben, und wenn du das Feld leerst, gilt wieder der ursprüngliche Name. Eine Kategorie, die nicht mehr angeboten wird, bleibt an den Belegen, die sie schon haben.
category-name-of = Name der Kategorie { $name }
category-archived = Nicht mehr anbieten
category-save = Kategorie { $name } speichern
category-new = Neue Kategorie
category-add = Kategorie hinzufügen
category-name-required = Gib der Kategorie einen Namen.
category-unknown = Diese Kategorie gibt es nicht.

receipt-changed = Jemand anderes hat diesen Beleg inzwischen geändert. Bitte sieh dir die aktuellen Angaben an, bevor du weitermachst, denn deine wurden nicht gespeichert.
receipt-closed = In seinem jetzigen Stand kann dieser Beleg nicht geändert werden. Wenn etwas zu korrigieren ist, kann ihn jemand wieder öffnen, der Belege verwaltet.
receipt-stays = Dieser Beleg wurde schon einmal geprüft und kann deshalb nicht mehr gelöscht werden. Er lässt sich stattdessen aussortieren.
supplier-required = Der Lieferant fehlt.
date-required = Das Datum des Belegs fehlt.
total-required = Der Gesamtbetrag fehlt.
taxes-required = Der Steuersatz fehlt. Wenn auf dem Beleg keine Steuer steht, trage 0 als Satz ein.
total-mismatch = Die Beträge nach Steuersätzen ergeben zusammen { $sum }, der Gesamtbetrag ist aber { $total }.
tax-mismatch = Bei { $rate } % müsste die Steuer { $expected } sein, eingetragen sind { $printed }.
tax-case-without-tax = Bei dieser steuerlichen Behandlung berechnet der Lieferant keine Steuer, es ist aber ein Steuerbetrag eingetragen.
rate-required = Bei einem Betrag fehlt der Steuersatz. Trage den passenden Satz ein, oder 0, wenn keine Steuer berechnet wurde.
rate-invalid = { $value } % ist kein möglicher Steuersatz.
line-incomplete = Bei { $rate } % fehlt der Brutto- oder Nettobetrag, denn aus der Steuer allein lässt er sich nicht genau ausrechnen.
line-sum-wrong = Bei { $rate } % ergeben Netto und Steuer zusammen { $sum }, als Brutto sind aber { $gross } eingetragen.
amount-too-large = Dieser Betrag ist zu groß.
too-many-rates = Ein Beleg kann höchstens { $max } Steuersätze haben.
text-too-long = Einer der Texte ist zu lang. Es passen höchstens { $max } Zeichen hinein.
date-invalid = „{ $value }“ ist kein Datum.
service-period-reversed = Der Zeitraum endet, bevor er beginnt.
currency-invalid = Trage die Währung mit ihren drei Buchstaben ein, zum Beispiel EUR oder USD.
tax-case-invalid = Diese steuerliche Behandlung gibt es nicht.
payment-zero = Trage einen anderen Betrag als null ein.

# E-Rechnungen (ADR 87)
event-einvoice_read = Angaben aus der E-Rechnung übernommen
einvoice-read = Diese Angaben wurden aus der E-Rechnung gelesen. Bitte vergleiche sie mit ihr, bevor du den Beleg prüfst, und wähle noch eine Kategorie.
einvoice-read-embedded = Diese Angaben stammen aus den Daten, die in diesem PDF stecken. Bitte vergleiche sie mit der sichtbaren Seite, denn beides kann voneinander abweichen, wenn das Programm des Lieferanten einen Fehler gemacht hat.
einvoice-unreadable = Diese Datei gibt sich als E-Rechnung aus, wir konnten sie aber nicht lesen. Bitte trage die Angaben selbst ein, und bitte den Lieferanten um eine korrigierte Datei, falls du eine brauchst.
einvoice-differs = Diese Angaben stimmen nicht mehr mit der E-Rechnung überein, bitte sieh sie dir noch einmal an:
einvoice-view-help = Das steht in der E-Rechnung, hier zum Lesen aufbereitet. Das Original ist die Datei selbst, und du kannst sie herunterladen.
einvoice-credit-note = Gutschrift
einvoice-buyer = Kunde
einvoice-due = Fällig am
einvoice-iban = Konto (IBAN)
einvoice-prepaid = Schon bezahlt
einvoice-left = Noch zu zahlen
einvoice-line = Position
einvoice-quantity = Menge
einvoice-more-lines = { $count ->
    [one] Eine weitere Position steht nur in der Datei.
   *[other] { $count } weitere Positionen stehen nur in der Datei.
}

# Übergabe (ADR 88)
nav-handovers = Übergabe
command-go-handover = Monat an die Steuerberatung übergeben
handovers-heading = Übergabe an die Steuerberatung
months-heading = Monate
months-help = Für jeden Monat kannst du eine ZIP-Datei erstellen, in der die Originale aller geprüften Belege und eine Liste dazu liegen. Sie enthält auch Belege aus früheren Monaten, die erst später dazugekommen sind, und solche, die sich seit der letzten Übergabe geändert haben.
months-undated = { $count ->
    [one] Ein Beleg im Eingang hat noch kein Datum und taucht deshalb in keinem Monat auf.
   *[other] { $count } Belege im Eingang haben noch kein Datum und tauchen deshalb in keinem Monat auf.
}
months-empty = Es gibt noch keinen Beleg mit einem Datum. Sobald du eines einträgst, erscheint sein Monat hier.
month-open = Noch im Eingang
month-handed-over = Übergeben
month-not-yet = Noch nicht
month-news = { $count ->
    [one] { $count } neu oder geändert
   *[other] { $count } neu oder geändert
}
zip-make = ZIP erstellen
zip-make-for = ZIP für { $month } erstellen
zip-download = ZIP herunterladen
zip-download-of = ZIP für { $month } herunterladen
zip-files-unavailable = Die Originale liegen in der Dateien-App, und die antwortet gerade nicht. Bitte versuche das Herunterladen gleich noch einmal.
handover-made = Die ZIP-Datei für diesen Monat ist fertig. Du kannst sie an deine Steuerberatung schicken, und weiter unten auf dieser Seite bleibt sie abrufbar.
handover-empty = Zu diesem Monat gehört kein geprüfter Beleg, deshalb gibt es nichts zu übergeben.
handovers-done = Bisher übergeben
handovers-empty = Es wurde noch kein Monat übergeben.
handovers-empty-adviser = Es wurde noch kein Monat übergeben. Sobald das geschehen ist, kannst du ihn hier herunterladen.
handover-created = Erstellt
handover-supplements = Aus anderen Monaten
handed-over-on = Am { $date } an die Steuerberatung übergeben.
handed-over-changed = Am { $date } an die Steuerberatung übergeben und seitdem geändert, deshalb ist er bei der nächsten Übergabe noch einmal dabei.
changed-tag = Seit Übergabe geändert
month-invalid = Das ist kein Monat.
empty-adviser = Es wurde noch kein Beleg geprüft. Geprüfte Belege erscheinen hier.

zip-name = Belege
zip-folder-receipts = Belege
zip-folder-supplements = Nachträge
zip-list-receipts = Belege
zip-list-supplements = Nachträge
zip-list-open = Noch offen
csv-id = Beleg-ID
csv-date = Datum
csv-supplier = Lieferant
csv-vat-id = USt-IdNr.
csv-number = Nummer
csv-service-from = Zeitraum von
csv-service-to = Zeitraum bis
csv-category = Kategorie
csv-tax-case = Steuerliche Behandlung
csv-rate = Steuersatz in %
csv-net = Netto
csv-tax = Steuer
csv-gross = Brutto
csv-currency = Währung
csv-booked = Bezahlt in eigener Währung
csv-paid = Zahlungsstand
csv-payments = Zahlungen
csv-file = Datei
csv-reason = Hinweis
reason-late = Erst nach der Übergabe seines Monats dazugekommen
reason-changed = Seit der Übergabe am { $date } geändert
reason-withdrawn = Am { $date } übergeben und seitdem zurückgezogen, bitte nicht buchen

settings-categories = Kategorien
settings-adviser = Steuerberatung
adviser-help = Wenn deine Steuerberatung Belege online ansehen soll, lade sie in der Konto-App als Gast ein und nimm sie in eine eigene Gruppe auf. Gäste in der Gruppe, die du hier auswählst, sehen alle geprüften Belege mit ihren Originalen und Notizen und können übergebene Monate herunterladen. Ändern können sie nichts, und den Eingang sehen sie nicht.
adviser-group = Gruppe mit Lesezugang
adviser-nobody = Niemand
adviser-group-gone = Gruppe { $id }, die es nicht mehr gibt
adviser-group-unknown = Diese Gruppe gibt es nicht.
adviser-groups-unavailable = Die Gruppen kommen aus der Konto-App, und die antwortet gerade nicht. Bitte versuche es gleich noch einmal.

# Bank (ADR 98)
nav-bank = Bank
bank-heading = Zahlungen und ihre Belege
bank-import-link = Kontoauszug einlesen
bank-views-label = Zahlungen nach Stand
bank-view-open = Zu erledigen
bank-view-matched = Zugeordnet
bank-view-set_aside = Braucht keinen Beleg
bank-view-unknown = Diese Ansicht gibt es nicht.
bank-payee-unknown = Empfänger nicht angegeben
bank-payment-name = { $amount } am { $date } an { $payee }
bank-rest = Davon noch ohne Beleg: { $amount }
bank-more = Angezeigt werden nur die neuesten { $count } Zahlungen.
bank-sure = Passt sicher
bank-sure-help = Bei diesen Zahlungen steht die Nummer des Belegs im Verwendungszweck, und auch der Betrag stimmt. Du kannst sie zusammen bestätigen, und wenn dir eine davon falsch vorkommt, nimmst du vorher ihren Haken heraus.
bank-confirm-ticked = Ausgewählte bestätigen
bank-likely = Passt wahrscheinlich
bank-likely-help = Hier spricht einiges für diesen Beleg, aber nicht alles. Bitte vergleiche beide Seiten, bevor du eine Zahlung bestätigst.
bank-confirm = Bestätigen
bank-choose-other = Anderer Beleg
bank-missing = Bezahlt, aber kein Beleg
bank-missing-help = Zu diesen Zahlungen haben wir keinen Beleg gefunden. Meistens muss er noch eingereicht werden, und dann erscheint er hier als Vorschlag. Gehälter, Steuern und private Ausgaben brauchen keinen Beleg, du kannst sie auswählen und aus dieser Liste nehmen.
bank-choose = Beleg auswählen
bank-set-aside = Braucht keinen Beleg
bank-set-aside-ticked = Ausgewählte brauchen keinen Beleg
bank-set-aside-confirm = Aus der Liste nehmen? Empfänger und Verwendungszweck werden dabei gelöscht, nur Tag und Betrag bleiben stehen.
bank-take-back = Zurückholen
bank-undo = Zuordnung lösen
bank-undo-confirm = Zuordnung lösen? Zahlungen, die dabei am Beleg eingetragen wurden, werden wieder entfernt. Was vorher schon von Hand eingetragen war, bleibt stehen.
bank-empty-first = Hier stehen später alle Zahlungen, zu denen noch ein Beleg fehlt. Lies dafür in Tiny Orders einen Kontoauszug ein, denn die Ausgaben daraus werden hierher weitergegeben, wenn du Belege verwaltest.
bank-empty-no-import = Hier stehen später alle Zahlungen, zu denen noch ein Beleg fehlt. Sie kommen aus Kontoauszügen, die in Tiny Orders eingelesen werden, und deine Organisation hat diesen Bereich zurzeit ausgeschaltet.
bank-empty-open = Zu jeder Zahlung, die bisher eingelesen wurde, gibt es einen Beleg, oder sie braucht keinen.
bank-empty-matched = Es wurde noch keine Zahlung einem Beleg zugeordnet.
bank-empty-set_aside = Bisher wurde keine Zahlung aus der Liste genommen.
bank-help-matched = Diese Zahlungen gehören zu einem Beleg und stehen dort als bezahlt. Wenn etwas nicht stimmt, kannst du die Zuordnung wieder lösen.
bank-help-set_aside = Von diesen Zahlungen sind nur Tag und Betrag geblieben. Wenn du eine zurückholst, kommen Empfänger und Verwendungszweck wieder, sobald du denselben Kontoauszug noch einmal einliest.
bank-reason-number-and-amount = Nennt die Nummer des Belegs, und der Betrag stimmt.
bank-reason-number-only = Nennt die Nummer des Belegs, zu zahlen sind dort aber { $open }.
bank-reason-one-of-several = Die Angaben auf der Zahlung passen zu mehreren Belegen, aber nur bei diesem stimmt auch der Betrag.
bank-reason-amount-and-supplier = Betrag und Lieferant stimmen.
bank-reason-other-currency = Der Lieferant passt, der Betrag lässt sich wegen der anderen Währung nicht vergleichen.
bank-reason-by-hand = Am Beleg ist diese Zahlung schon von Hand eingetragen, mit Datum { $date }. Beim Bestätigen wird sie nur verknüpft.
bank-hint-amount = { $count ->
    [one] Bei einem Beleg ist genau dieser Betrag offen, der Lieferant passt aber nicht erkennbar.
   *[other] Bei { $count } Belegen ist genau dieser Betrag offen, der Lieferant passt aber nicht erkennbar.
}
bank-notice-confirmed = { $count ->
    [0] Es war keine Zahlung ausgewählt.
    [one] Eine Zahlung wurde bestätigt.
   *[other] { $count } Zahlungen wurden bestätigt.
}
bank-notice-set-aside = { $count ->
    [0] Es war keine Zahlung ausgewählt.
    [one] Eine Zahlung wurde aus der Liste genommen.
   *[other] { $count } Zahlungen wurden aus der Liste genommen.
}
bank-notice-matched = Die Zahlung wurde zugeordnet.
bank-notice-undone = Die Zuordnung wurde gelöst.
bank-notice-taken-back = Die Zahlung steht wieder in der Liste.
bank-some-refused = Diese Zahlungen konnten nicht bestätigt werden:
bank-match-heading = Beleg zu einer Zahlung
bank-choices = Belege
bank-choices-help = Wähle einen oder mehrere Belege aus, die mit dieser Zahlung bezahlt wurden. Den Betrag musst du nur eintragen, wenn die Zahlung anders aufgeteilt werden soll als nach dem, was bei jedem Beleg offen ist.
bank-choices-empty = Hier passt kein Beleg. Aussortierte und schon vollständig zugeordnete Belege werden nicht angezeigt.
bank-amount-fits = Betrag passt
bank-receipt-open = noch offen { $amount }
bank-receipt-by-hand = schon von Hand als bezahlt eingetragen
bank-receipt-view = Ansehen
bank-amount-for = Betrag für { $supplier }
bank-match-submit = Zuordnen
bank-too-many = Dieser Kontoauszug hat zu viele Zahlungen. Es passen höchstens { $max } hinein.
bank-not-outgoing = Hier werden nur Ausgaben angenommen, in diesem Kontoauszug steht aber etwas anderes.
bank-already-matched = Diese Zahlung ist schon vollständig zugeordnet.
bank-set-aside-done = Diese Zahlung wurde schon aus der Liste genommen, weil sie keinen Beleg braucht.
bank-not-matched = Diese Zahlung ist keinem Beleg zugeordnet.
bank-match-stale = An diesem Beleg hat sich inzwischen etwas geändert, deshalb wurde nichts zugeordnet. Bitte sieh dir den Vorschlag noch einmal an.
bank-match-empty = Wähle mindestens einen Beleg aus.
bank-receipt-twice = Derselbe Beleg wurde zweimal ausgewählt.
bank-amount-invalid = Trage einen Betrag über null ein.
bank-too-much = Die Beträge sind zusammen höher als das, was von dieser Zahlung noch übrig ist.
bank-nothing-left = Für „{ $value }“ bleibt von dieser Zahlung nichts übrig. Nimm diesen Beleg heraus oder trage die Beträge selbst ein.
bank-receipt-settled = Bei „{ $value }“ ist weniger zu zahlen, als hier eingetragen würde.
bank-total-missing = Bei „{ $value }“ fehlt noch der Gesamtbetrag. Trage ihn zuerst am Beleg ein, weil er in einer anderen Währung ist.

# Billing on (ADR 102)
billing-heading = An Kunden weiterberechnen
billing-help = Wenn du das für einen Kunden gekauft hast, kannst du es auf dessen Rechnung setzen. Daraus wird eine Position in einem Entwurf, den du in Tiny Orders noch ändern kannst, bevor du ihn ausstellst.
billing-start = Weiterberechnen
billing-open = In Tiny Orders öffnen
billing-on-draft = Dieser Beleg steht mit { $amount } in einem Rechnungsentwurf.
billing-on-invoice = Dieser Beleg ist mit { $amount } auf der Rechnung { $number } abgerechnet.
billing-release-help = Wenn die Position aus einem Entwurf entfernt oder die Rechnung storniert wird, lässt er sich wieder weiterberechnen.
billing-unknown = Tiny Orders antwortet gerade nicht, deshalb lässt sich nicht sagen, ob dieser Beleg schon weiterberechnet wurde. Bitte sieh gleich noch einmal nach.
billing-no-answer = Tiny Orders hat nicht rechtzeitig geantwortet. Bitte sieh unten nach, ob der Beleg schon auf einer Rechnung steht, bevor du es noch einmal versuchst. Doppelt abgerechnet werden kann er nicht.
billing-unavailable = Tiny Orders antwortet gerade nicht, deshalb kann nichts weiterberechnet werden. Bitte versuche es gleich noch einmal.
billing-line-heading = Position auf der Rechnung
billing-basis-net = Dem Kunden wird der Nettobetrag des Belegs berechnet, weil du die Steuer darauf als Vorsteuer abziehen kannst und die Rechnung ihre eigene dazurechnet.
billing-basis-gross = Dem Kunden wird der Bruttobetrag des Belegs berechnet, weil du die Steuer darauf nicht abziehen kannst und sie damit zu deinen Kosten gehört.
billing-basis-small = Dem Kunden wird der Bruttobetrag des Belegs berechnet, weil du als Kleinunternehmer die Steuer darauf nicht abziehen kannst.
billing-tax-help = Die Position bekommt die Steuer der Rechnung und nicht die, die auf dem Beleg steht. Betrag und Steuer kannst du im Entwurf noch ändern, und welche Steuer für weiterberechnete Kosten gilt, kann dir deine Steuerberatung sagen.
billing-target = Rechnung
billing-target-choose = Bitte auswählen
billing-drafts = Offene Entwürfe
billing-companies = Firmen
billing-contacts = Kontakte
billing-new-draft = Neuer Entwurf für { $name }
billing-target-help = Du kannst den Beleg zu einem noch offenen Entwurf hinzufügen oder für einen Kunden einen neuen anlegen. Angezeigt werden nur Entwürfe in derselben Währung.
billing-crm-down = Die Kunden kommen aus Tiny CRM, und das antwortet gerade nicht. Deshalb kannst du nur einen Entwurf auswählen, der noch offen ist.
billing-draft = Entwurf { $id } für { $name }
billing-draft-unnamed = Entwurf { $id }
billing-text = Text auf der Rechnung
billing-text-help = Das liest dein Kunde. Wenn du das Feld leer lässt, stehen dort der Lieferant, die Nummer und das Datum des Belegs.
billing-line = { $supplier }, Beleg vom { $date }
billing-line-number = { $supplier }, Beleg { $number } vom { $date }
billing-submit = Auf die Rechnung setzen
billing-back = Zurück zum Beleg
billing-target-required = Bitte wähle den Entwurf oder den Kunden aus, dem dieser Beleg berechnet werden soll.
billing-already = Dieser Beleg steht schon auf einer Rechnung und kann deshalb nicht noch einmal berechnet werden.
billing-other-currency = Dieser Entwurf hat eine andere Währung als der Betrag des Belegs. Bitte wähle einen anderen aus.
billing-draft-full = Dieser Entwurf hat schon so viele Positionen, wie auf eine Rechnung passen. Bitte wähle einen anderen aus.
billing-draft-gone = Dieser Entwurf wurde inzwischen ausgestellt oder gelöscht. Bitte wähle einen anderen aus.
billing-not-checked = Nur ein geprüfter Beleg lässt sich weiterberechnen. Bitte prüfe ihn zuerst.
billing-nothing = Dieser Beleg ergibt null, deshalb gibt es nichts weiterzuberechnen.
notice-billed = Der Beleg steht jetzt im Rechnungsentwurf. Bitte sieh dir den Entwurf in Tiny Orders an, bevor du ihn ausstellst.

# Reading receipts with a model (ADR 103)
reading-heading = Belege lesen lassen
reading-intro = Statt einen Beleg abzutippen, kannst du ihn von einem Dienst im Internet lesen lassen, und zwar Fotos ebenso wie gewöhnliche PDF-Rechnungen. Lieferant, Datum, Beträge und Steuern stehen dann als Vorschläge im Formular, und gespeichert wird erst, wenn ein Mensch sie mit dem Beleg verglichen hat. E-Rechnungen liest die App immer selbst, ohne dass etwas verschickt wird.
reading-back = Einstellungen
reading-to-setup = Lesen einrichten
reading-to-integrations = Zu den Integrationen
reading-hint-off = Dieser Beleg könnte automatisch gelesen werden, sodass du die Angaben nur noch vergleichst, statt sie abzutippen. Zurzeit ist das ausgeschaltet, weil der Beleg dafür an einen fremden Anbieter geht und jede Seite ein wenig Geld kostet. Einschalten kann es die Administration bei den Integrationen, und zwar mit einem eigenen Zugang der Organisation bei einem Anbieter.
reading-hint-setup = Die Administration hat das Lesen von Belegen eingeschaltet, aber noch hat niemand den Zugang zu einem Anbieter eingetragen. Sobald das erledigt ist, kannst du diesen Beleg hier lesen lassen.
reading-hint-hide = Nicht mehr anzeigen
reading-paused = Zurzeit lassen sich keine Belege lesen, weil der Anbieter unseren Zugang nicht mehr annimmt. Bis sich jemand aus der Belegverwaltung darum gekümmert hat, tippe die Angaben bitte selbst ein.
reading-first = Dieser Beleg kann für dich gelesen werden. Dafür schicken wir seine Seiten als Bilder an { $host }, und zwar ohne Aufnahmeort, Dateinamen und deinen Namen, und bekommen Lieferant, Datum, Beträge und Steuern als Vorschläge zurück.
reading-first-choice = Bitte stimme nur zu, wenn auf dem Beleg nichts steht, was im Haus bleiben soll. Gefragt wirst du erst wieder, wenn der Anbieter wechselt, und über jeden Beleg entscheidest du einzeln. Du kannst die Angaben stattdessen immer auch selbst eintippen.
reading-agree = Zustimmen und lesen lassen
reading-ready = Wenn du möchtest, liest { $host } diesen Beleg, und du vergleichst danach nur noch die Angaben.
reading-read = Beleg lesen lassen
reading-reading = Beleg wird gelesen…
reading-filled = Die Felder mit gestricheltem Rahmen hat { $host } vom Beleg gelesen, und sie sind noch nicht gespeichert. Bitte vergleiche sie mit dem Original, denn ein Modell kann sich bei einer Ziffer verlesen, ohne es zu merken. Die Belegnummer trägst du selbst ein, weil auf vielen Belegen mehrere Nummern stehen, die sich leicht verwechseln lassen.
reading-filled-part = Von den { $total } Seiten dieses PDFs wurden nur { $read } gelesen, nämlich die ersten und die letzte, sodass Beträge auf den übrigen Seiten fehlen können.
event-read_by_model = Automatisch gelesen
change-read-by = Gelesen von
reading-only = Gelesen werden können Fotos im Format JPEG oder PNG und PDFs.
reading-off = Das Lesen von Belegen ist nicht eingeschaltet oder noch nicht eingerichtet.
reading-agree-first = Bitte stimme zuerst zu, dass der Beleg an den Anbieter geht.
reading-not-opened = Diese Datei lässt sich nicht öffnen, ist mit einem Passwort geschützt oder zu groß, um gelesen zu werden. Bitte tippe die Angaben selbst ein.
reading-running = Dieser Beleg wird gerade gelesen. Bitte lade die Seite gleich noch einmal.
reading-tried = Dieser Beleg ließ sich auch nach mehreren Versuchen nicht lesen und wird deshalb nicht noch einmal verschickt. Bitte tippe die Angaben selbst ein.
reading-month-limit = Die Organisation lässt höchstens { $max } Seiten im Monat lesen, und mit diesem Beleg wären es mehr. Bitte tippe die Angaben selbst ein, oder bitte jemanden aus der Belegverwaltung, die Grenze anzuheben.
reading-day-limit = Für eine Person sind höchstens { $max } Seiten am Tag vorgesehen, und mit diesem Beleg wären es heute mehr. Morgen geht es weiter, und bis dahin kannst du die Angaben selbst eintippen.
reading-problem-key = Der Anbieter nimmt den Schlüssel nicht an. Vielleicht ist er abgelaufen, wurde zurückgezogen oder gilt nicht für diesen Dienst.
reading-problem-payment = Der Anbieter möchte erst eine Zahlung, bevor er weitere Belege liest. Bitte prüfe dort dein Guthaben und deine Zahlungsdaten.
reading-problem-address = Der Anbieter kennt diese Adresse oder dieses Modell nicht. Bitte vergleiche beides mit seiner Dokumentation.
reading-problem-busy = Gerade werden zu viele Belege gelesen. Bitte versuche es in ein paar Minuten noch einmal.
reading-problem-unreachable = Der Anbieter ist zurzeit nicht erreichbar. Bitte versuche es später noch einmal, oder tippe die Angaben selbst ein.
reading-problem-refused = Der Anbieter hat den Beleg nicht angenommen. Bitte tippe die Angaben selbst ein.
reading-problem-unreadable = Aus diesem Beleg ließ sich nichts Brauchbares lesen. Bei einem Foto hilft vielleicht ein schärferes Bild bei besserem Licht, sonst tippe die Angaben bitte selbst ein.
reading-problem-then = Bis du die Einrichtung neu gespeichert hast, werden keine Belege verschickt.
reading-off-heading = Das Lesen von Belegen ist ausgeschaltet
reading-off-text = Einschalten kann es die Administration bei den Integrationen. Wenn das gerade erst geschehen ist, dauert es bis zu einer Minute, bis diese Seite davon weiß.
reading-setup-heading = Zugang zu einem Anbieter
reading-usage = Belege liest { $host }. In diesem Monat wurden { $used } von höchstens { $max } Seiten verschickt, und dabei zählen auch die, die sich nicht lesen ließen.
reading-what-is-sent = Verschickt werden nur Bilder der Seiten, und zwar verkleinert und ohne die Daten, die ein Telefon hinzufügt, etwa den Aufnahmeort. Ein Beleg geht nur dann hinaus, wenn jemand bei ihm auf den Knopf drückt, und beim ersten Mal muss jede Person zustimmen. Auf einem Beleg kann trotzdem Privates stehen, zum Beispiel, was jemand in der Apotheke gekauft hat.
reading-contract = Der Anbieter verarbeitet für dich personenbezogene Daten. Bitte schließe mit ihm einen Vertrag zur Auftragsverarbeitung, bevor du das Lesen einschaltest, und prüfe, wo er die Belege speichert, wie lange er sie behält und ob er seine Modelle damit trainiert.
reading-no-secret = Ein Schlüssel lässt sich erst speichern, wenn der Server etwas hat, womit er ihn verschlüsseln kann. Das richtet ein, wer den Server betreibt, und zwar mit der Einstellung TINY_BOOKS_SECRET_KEY.
reading-provider = Anbieter
reading-provider-mistral = Mistral (mit Kassenbons getestet)
reading-provider-chat = Ein anderer Anbieter mit einer Schnittstelle wie bei OpenAI
reading-url = Adresse der Schnittstelle
reading-url-help = Gemeint ist die Adresse, die der Anbieter als Basis-URL nennt, zum Beispiel https://api.example.com/v1. Sie muss mit https beginnen.
reading-model = Modell
reading-model-help = Bei Mistral kannst du das Feld leer lassen, dann wird { $model } verwendet. Bei einem anderen Anbieter muss es ein Modell sein, das Bilder sehen und in einer vorgegebenen Form antworten kann.
reading-key = API-Schlüssel
reading-key-help = Den Schlüssel legst du in deinem eigenen Konto beim Anbieter an, von dem du auch die Rechnung bekommst. Er wird verschlüsselt gespeichert und nie wieder angezeigt.
reading-key-stored = Ein Schlüssel ist gespeichert. Lass das Feld leer, um ihn zu behalten, oder trage einen neuen ein, um ihn zu ersetzen. Wenn du den Anbieter oder seine Adresse änderst, muss der Schlüssel neu eingetragen werden.
reading-month-label = Seiten im Monat für alle zusammen
reading-day-label = Seiten am Tag je Person
reading-pages-label = Seiten je PDF
reading-pages-help = Hat ein PDF mehr Seiten, werden die ersten und die letzte gelesen, und am Beleg steht ein Hinweis darauf.
reading-limits-help = Ein Foto zählt als eine Seite. Ist eine Grenze erreicht, wird nichts mehr verschickt, und die Angaben werden von Hand eingetippt. Jede verschickte Seite zählt, auch wenn sich nichts lesen ließ. In unserem Test Ende 2026 kosteten hundert Kassenbons bei Mistral etwa 0,50 US-Dollar. Bitte setze zur Sicherheit auch beim Anbieter selbst eine Ausgabengrenze.
reading-save = Prüfen und speichern
reading-setup-saved = Der Anbieter nimmt den Schlüssel an, und ab jetzt können Belege gelesen werden.
reading-key-removed = Der Schlüssel ist gelöscht, und es werden keine Belege mehr verschickt.
reading-remove = Zugang entfernen
reading-remove-help = Der gespeicherte Schlüssel wird gelöscht, und es werden keine Belege mehr gelesen. Die Belege und ihre Angaben bleiben, wie sie sind. Bitte ziehe den Schlüssel auch beim Anbieter zurück, wenn du ihn nicht mehr brauchst.
reading-remove-confirm = Den gespeicherten Schlüssel löschen?
reading-limit-invalid = Bitte gib eine ganze Zahl zwischen 1 und { $max } ein.
reading-url-invalid = Diese Adresse lässt sich nicht verwenden. Sie muss mit https beginnen und darf weder einen Benutzernamen noch etwas hinter einem Fragezeichen enthalten.
reading-url-internal = Diese Adresse liegt im eigenen Netz des Servers und lässt sich nicht verwenden. Wer den Server betreibt, kann solche Adressen erlauben.
reading-model-required = Bitte gib den Namen des Modells ein.
reading-key-invalid = Der Schlüssel oder der Name des Modells enthält Zeichen, die dort nicht hingehören, oder ist zu lang.
reading-key-required = Bitte gib den Schlüssel dieses Anbieters ein.

# Receipts by mail (ADR 104)
upload-by-mail = Rechnungen, die du per Mail bekommst, kannst du auch einfach an { $address } weiterleiten.
handed-in-mail = Per Mail gekommen von { $by } am { $at }, wobei niemand geprüft hat, ob der Absender stimmt.
handed-in-subject = Der Betreff war „{ $subject }“.
mail-heading = Belege per Mail
mail-intro = Viele Rechnungen kommen ohnehin per Mail. Wenn du hier ein Postfach einträgst, wird aus jedem PDF, jedem Foto und jeder E-Rechnung, die dort ankommt, ein Beleg im Eingang, und niemand muss sie mehr herunterladen und einreichen.
mail-to-setup = Postfach einrichten
mail-latest = Zuletzt angekommen
mail-fetch = Jetzt abrufen
mail-switch-off = Abrufen ausschalten
mail-switch-on = Abrufen einschalten
mail-status-off = Das Postfach wird zurzeit nicht abgerufen. Was inzwischen ankommt, bleibt dort liegen und wird geholt, sobald du das Abrufen wieder einschaltest.
mail-status-waiting = Das Postfach wird in der nächsten Minute zum ersten Mal abgerufen.
mail-status-on = Das Postfach wird regelmäßig abgerufen, zuletzt am { $at }. Die Mails bleiben dort liegen und werden als gelesen markiert.
mail-none-yet = Noch ist keine Mail angekommen, seit das Postfach eingerichtet ist.
mail-col-mail = Mail
mail-col-outcome = Ergebnis
mail-no-subject = Ohne Betreff
mail-outcome-taken = { $count ->
    [0] Der Beleg daraus wurde gelöscht
    [one] Ein Beleg
   *[other] { $count } Belege
}
mail-outcome-empty = Kein Beleg im Anhang
mail-outcome-failed = Nicht alles ließ sich übernehmen
mail-outcome-open = Wird noch übernommen
mail-setup = Zugang zum Postfach
mail-own-box = Am besten legst du dafür eine eigene Adresse an, etwa belege@ mit deiner Domain, und leitest Rechnungen dorthin weiter oder gibst sie gleich deinen Lieferanten. Aus einem Postfach, das du auch für anderes nutzt, würde jeder PDF-Anhang zu einem Beleg. Übernommen wird nur, was ab der Einrichtung ankommt.
mail-what-happens = An diese Adresse kann jeder schreiben, deshalb prüft weiterhin ein Mensch jeden Beleg, und mehr als 200 am Tag werden nicht übernommen. Sehen können die Belege aus dem Postfach nur Personen, die Belege verwalten dürfen. Steht eine Rechnung nur im Text der Mail oder hinter einem Link, musst du sie weiterhin selbst als PDF einreichen.
mail-no-secret = Ein Passwort lässt sich erst speichern, wenn der Server etwas hat, womit er es verschlüsseln kann. Das richtet ein, wer den Server betreibt, und zwar mit der Einstellung TINY_BOOKS_SECRET_KEY.
mail-address = Mailadresse
mail-host = IMAP-Server
mail-tls = Verschlüsselung
mail-tls-tls = TLS von Anfang an (üblich)
mail-tls-starttls = STARTTLS
mail-tls-none = Keine, nur im eigenen Netz
mail-username = Benutzername
mail-username-help = Lass das Feld leer, wenn du dich mit der Mailadresse anmeldest.
mail-password = Passwort
mail-password-help = Es wird verschlüsselt gespeichert und nie wieder angezeigt. Manche Anbieter verlangen hier ein eigenes App-Passwort. Mit Microsoft 365 klappt die Anmeldung nicht, weil Microsoft dafür keine Passwörter mehr annimmt.
mail-password-stored = Ein Passwort ist gespeichert. Lass das Feld leer, um es zu behalten. Wenn du Server, Port, Verschlüsselung oder Benutzernamen änderst, muss es neu eingetragen werden.
mail-port = Port
mail-port-help = Lass das Feld leer, um den üblichen zu verwenden.
mail-folder = Ordner
mail-saved = Die Anmeldung hat geklappt, und ab jetzt werden neue Mails abgerufen.
mail-removed = Das Postfach und sein Passwort sind aus der App gelöscht.
mail-fetched = { $count ->
    [0] Es war kein neuer Beleg dabei.
    [one] Ein neuer Beleg liegt im Eingang.
   *[other] { $count } neue Belege liegen im Eingang.
}
mail-remove = Postfach entfernen
mail-remove-help = Die App vergisst das Postfach und sein Passwort. Die Mails bleiben beim Anbieter, und die Belege, die daraus entstanden sind, bleiben hier.
mail-remove-confirm = Das Postfach aus der App entfernen?
mail-off = Es ist kein Postfach eingerichtet, oder das Abrufen ist ausgeschaltet.
mail-busy = Das Postfach wird gerade abgerufen. Bitte versuche es gleich noch einmal.
mail-limit = Heute sind schon so viele Mails oder Belege angekommen, wie an einem Tag vorgesehen sind. Der Rest wartet im Postfach und wird morgen geholt. Bitte sieh nach, ob jemand die Adresse missbraucht.
mail-problem-login = Der Mailserver nimmt Benutzername oder Passwort nicht an. Es wird nichts mehr abgerufen, bis du den Zugang neu gespeichert hast.
mail-problem-connection = Der Mailserver ist nicht erreichbar oder antwortet nicht wie erwartet. Sobald es wieder klappt, wird alles nachgeholt.
mail-problem-folder = Die Anmeldung hat geklappt, aber der Ordner ließ sich nicht öffnen. Bitte prüfe, wie er beim Anbieter heißt.
mail-problem-files = Die Dateiablage ist zurzeit nicht erreichbar, deshalb warten neue Mails im Postfach. Sobald es wieder klappt, werden sie nachgeholt.
mail-problem-full = Die Dateiablage ist voll, deshalb warten neue Mails im Postfach, bis dort wieder Platz ist.
mail-problem-mail = Eine Mail ließ sich nicht übernehmen. Es wird noch einige Male versucht, danach wird sie übersprungen und steht hier in der Liste.
mail-address-invalid = Bitte gib eine gültige Mailadresse ein.
mail-field-invalid = Eines der Felder ist leer, zu lang oder enthält Zeichen, die dort nicht hingehören.
mail-port-invalid = Bitte gib als Port eine Zahl zwischen 1 und 65535 ein.
mail-host-internal = Dieser Server liegt im eigenen Netz oder ist unter diesem Namen nicht zu finden.
mail-password-required = Bitte gib das Passwort für dieses Postfach ein.
