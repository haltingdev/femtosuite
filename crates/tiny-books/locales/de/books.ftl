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
