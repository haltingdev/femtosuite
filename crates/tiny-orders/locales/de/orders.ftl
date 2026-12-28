# tiny-orders Texte — siehe en/orders.ftl für Konventionen.
# Gemeinsamer Rahmen (Skip-Link, Picker, Sprachumschalter, Buttons,
# Enum-Labels) kommt aus tiny-uis suite.ftl.

# Navigationsleiste
nav-orders = Bestellungen
nav-invoices = Rechnungen
nav-sources = Quellen

# Gemeinsame Tabellenköpfe
table-ordered = Bestellt
table-customer = Kunde
table-total = Gesamt
table-invoice = Rechnung
table-number = Nummer
table-order = Bestellung
table-amount = Betrag
table-sku = SKU
table-item = Artikel
table-qty = Anzahl
table-unit-price = Einzelpreis

# Gemeinsame Feld-Labels
field-name = Name
field-mode = Modus
field-base-url = Basis-URL
field-fetch-token = Bearer-Token für Abruf
field-enabled = Aktiviert
field-due-date = Fälligkeitsdatum

# Gemeinsame Links / Button-Beschriftungen
invoice-edit-action = Rechnung bearbeiten
invoice-create-action = Rechnung erstellen
invoice-button-label = Rechnung
source-add = Quelle hinzufügen
source-edit-action = Quelle bearbeiten
source-delete-action = Quelle löschen
order-view-action = Bestellung ansehen

# Dashboard
dashboard-title = Dashboard
dashboard-stat-orders = Bestellungen
dashboard-stat-revenue = Umsatz (abgeschlossen)
dashboard-stat-open-invoices = Offene Rechnungen
dashboard-stat-outstanding = Ausstehend
dashboard-recent-orders = Letzte Bestellungen
dashboard-recent-invoices = Letzte Rechnungen

# Bestellungsseite
orders-title = Bestellungen
orders-intro = Bestellungen kommen aus deinem Shop oder einem anderen System. Du kannst sie hier ansehen, aber nicht ändern, weil der nächste Abgleich die Kopie in dieser App überschreibt.
orders-intro-link = Bestellquellen verwalten
orders-all = Alle Bestellungen
orders-sync-all = Quellen synchronisieren
orders-sync-title = Ruft {$url} von jeder aktivierten Abruf-Quelle ab
orders-empty = Es gibt noch keine Bestellungen. Sie erscheinen hier, sobald eine deiner Bestellquellen welche liefert.
orders-empty-link = Bestellquellen einrichten

# Bestelldetail
order-heading = Bestellung {$id}
order-back = alle Bestellungen
order-meta-ordered = bestellt am
order-meta-total = Gesamt
order-line-items = Positionen
order-no-lines = Keine Positionen von der externen API gemeldet.
order-invoice-heading = Rechnung
order-invoice-due = fällig am
order-all-invoices = alle Rechnungen
order-no-invoice = Noch keine Rechnung für diese Bestellung.
order-create-invoice = Rechnung erstellen

# Rechnungsseite
invoices-title = Rechnungen
invoices-empty = Es gibt noch keine Rechnungen.
invoices-empty-new = Es gibt noch keine Rechnungen. Du schreibst eine mit „Neue Rechnung“, und sie bleibt ein Entwurf, bis du sie stellst.
invoices-empty-orders = Es gibt noch keine Rechnungen. Du startest eine aus ihrer Bestellung oder mit „Neue Rechnung“, wenn sie zu keiner Bestellung gehört.
invoices-empty-orders-link = Zu den Bestellungen

# Rechnungsbearbeitung
invoice-delete-confirm = Diesen Rechnungsentwurf löschen?
invoice-delete-draft = Rechnungsentwurf löschen

# Quellen-Seite
sources-heading = Bestellquellen
sources-intro = Eine Bestellquelle ist ein Shop oder ein anderes System, aus dem deine Bestellungen kommen. Entweder ruft diese App sie dort beim Synchronisieren ab, oder das andere System schickt sie selbst hierher. Kommt eine Bestellung zweimal an, wird sie aktualisiert und nicht doppelt angelegt, und Kunden werden über ihre E-Mail-Adresse den Kontakten im CRM zugeordnet.
sources-all = Alle Quellen
sources-empty = Es gibt noch keine Quellen. Füge eine hinzu, um Bestellungen aus einem anderen System abzurufen oder um eine Adresse zu bekommen, an die das andere System seine Bestellungen schicken kann.
source-enabled = aktiviert
source-disabled = deaktiviert
source-sync-now = Jetzt synchronisieren
source-sync-now-title = Ruft Bestellungen jetzt von dieser Quelle ab
source-delete-confirm = Quelle „{$name}“ löschen? Bereits synchronisierte Bestellungen bleiben erhalten.
source-fetch-label = Abruf:
source-token-set = Bearer-Token gesetzt
source-push-help = Push — das externe System POSTet Bestellungen (einzelnes Objekt oder JSON-Array) an:
source-token-rotate = Neues Token
source-token-rotate-confirm = Dieses Ingest-Token ersetzen? Das externe System kann erst mit dem neuen wieder Bestellungen senden.
source-token-rotated-notice = Quelle „{$name}“ hat ein neues Ingest-Token. Das alte funktioniert nicht mehr.
source-token-label = Ingest-Token
source-token-shown-once = Kopiere das Token jetzt: Es wird nur dieses eine Mal angezeigt. Gespeichert wird nur sein Hash.
source-token-hidden-hint = Das Ingest-Token wurde einmal angezeigt, als es erzeugt wurde. Ist es verloren, erzeuge ein neues.
source-token-placeholder = <Ingest-Token>
source-token-copied = Ich habe es kopiert
source-added-notice = Quelle „{$name}“ hinzugefügt.
source-deleted-notice = Quelle „{$name}“ gelöscht.

# Quellen-Formular
source-edit-heading = Quelle {$name} bearbeiten
source-name-placeholder = z. B. Webshop
source-base-url-hint = (Abruf-Modi; von diesem Server abgerufen — in Docker Compose Service-Namen wie http://mock-external:9000 verwenden)
source-fetch-token-hint = (optional; wird beim Abruf als Authorization: Bearer mitgesendet)
source-token-keep = leer lassen, um das gespeicherte Token zu behalten
source-token-none = kein Token gespeichert
source-optional = optional
source-clear-token = Gespeichertes Abruf-Token löschen
source-ingest-endpoint = Push-Ingest-Endpunkt
source-ingest-help = Externe Systeme POSTen Bestellungen hierher, mit dem Ingest-Token als Bearer-Token:

# Enum-Labels für den Quellen-Modus (Rohwerte fetch/push/both bleiben
# Englisch in Formularwerten, API und DB; nur das Label wird übersetzt)
mode-fetch = Abruf (Pull)
mode-push = Push
mode-both = Abruf + Push

# Flash-Nachrichten
sync-failed = Die Synchronisierung hat nicht geklappt. Versuche es in ein paar Minuten noch einmal.
sync-complete = Sync abgeschlossen: {$created} neu, {$updated} aktualisiert, {$failed} fehlgeschlagen

# Rechnungsseite (ADR 39)
invoice-heading = Rechnung {$number}
invoice-back = alle Rechnungen
invoice-meta-issued = gestellt am
invoice-meta-due = fällig
invoice-meta-order = Bestellung
invoice-meta-service = Leistungszeitraum
invoice-recipient-heading = Empfänger und Daten
invoice-recipient-none = — keiner —
invoice-crm-down = tiny-crm ist gerade nicht erreichbar: Die Listen der Firmen und Kontakte fehlen. Der bisherige Empfänger bleibt erhalten.
field-company = Firma
field-contact = Kontakt
field-service-from = Leistung von
field-service-to = Leistung bis
field-currency = Währung
field-tax-case = Steuerfall
field-note = Hinweis
field-exemption-reason = Befreiungsgrund
invoice-lines-heading = Positionen
table-description = Beschreibung
table-unit = Einheit
table-tax = Steuer
table-net = Netto
table-remove = Entfernen
table-pos = Pos.
invoice-reason-placeholder = Befreiungsgrund, bei steuerfreien Positionen
invoice-line-remove = entfernen
invoice-more-lines = Mehr Zeilen
invoice-service = Leistungsart
invoice-service-none = keine Leistungsart
invoice-service-help = Wähl eine Leistungsart und lass den Preis leer: Er kommt aus dem Preis für diesen Kunden.
invoice-note-help = Steht unter den Positionen, z. B. Zahlungsbedingungen.
invoice-save-draft = Entwurf speichern
invoice-issue = Rechnung stellen
invoice-issue-help = Beim Stellen wird zuerst gespeichert, dann bekommt die Rechnung ihre Nummer und ist gesperrt.
invoice-no-lines = Diese Rechnung hat keine Positionen.
invoice-mark-paid = Als bezahlt markieren
invoice-cancel = Rechnung stornieren
invoice-cancel-confirm = Diese Rechnung stornieren? Sie behält ihre Nummer und lässt sich nicht mehr bearbeiten.
invoice-total-net = Netto
invoice-total-tax = USt. {$rate}
invoice-total-on = auf {$net}
invoice-total-gross = Gesamt
invoice-new-action = Neue Rechnung
invoice-new-heading = Neue Rechnung
invoice-new-intro = Wähl aus, an wen die Rechnung geht. Die Positionen trägst du auf der nächsten Seite ein. Rechnungen zu einer Bestellung startest du in der Bestellung.
invoice-new-intro-plain = Wähl aus, an wen die Rechnung geht. Die Positionen trägst du auf der nächsten Seite ein.
invoice-new-create = Entwurf anlegen
order-open-invoice = Rechnung öffnen
invoice-edit-not-draft = Diese Rechnung ist kein Entwurf mehr, weil sie inzwischen ausgestellt wurde. Deine Änderungen wurden nicht gespeichert.
invoice-notice-saved = Entwurf gespeichert.
invoice-notice-issued = Rechnung gestellt.
invoice-notice-paid = Als bezahlt markiert.
invoice-notice-cancelled = Rechnung storniert.
credit-heading = Rechnungskorrektur {$number}
credit-kind = Korrektur
credit-status-issued = Gestellt
credit-meta-corrects = korrigiert Rechnung
credit-draft-heading = Korrektur
credit-draft-help = Senke oder entferne die Positionen unten auf das, was du zurücknimmst. Je Steuersatz kann eine Korrektur höchstens zurücknehmen, was die Rechnung berechnet hat, abzüglich früherer Korrekturen. Der Empfänger bleibt der der Rechnung.
credit-issue = Korrektur stellen
credit-issue-help = Bekommt die nächste Korrekturnummer und ist danach gesperrt.
credits-heading = Rechnungskorrekturen
credits-help = Eine Rechnungskorrektur korrigiert eine gestellte Rechnung; die Rechnung selbst bleibt, wie sie ist.
credits-help-full = „Mit Korrektur stornieren“ storniert die Rechnung sofort.
credit-full = Mit Korrektur stornieren
credit-full-confirm = Eine Korrektur über die ganze Rechnung stellen? Das storniert sie und lässt sich nicht rückgängig machen.
credit-partial = Teilkorrektur
payments-heading = Zahlungen
payments-gross = Rechnungsbetrag
payments-credited = Korrekturen
payments-paid = Bezahlt
payments-open = Offen
payments-owed-back = Zu erstatten
payments-none = Noch keine Zahlungen erfasst.
payments-date = Datum
payments-by = Erfasst von
payments-refund = Erstattung
payments-record = Zahlung erfassen
payments-record-refund = Erstattung erfassen
payments-help = Trag ein, was eingegangen ist; die Rechnung ist bezahlt, wenn nichts mehr offen ist.
payments-refund-help = Der Kunde hat mehr bezahlt, als die Rechnung jetzt verlangt. Erfasse die Erstattung, sobald du sie überwiesen hast.
payments-delete = Zahlung löschen
payments-delete-confirm = Diese Zahlung löschen? Nur für versehentlich erfasste Zahlungen.
invoice-notice-payment = Zahlung erfasst.
invoice-notice-payment_deleted = Zahlung gelöscht.
invoice-notice-credited = Korrektur gestellt; die Rechnung ist storniert.
invoice-notice-credit_draft = Korrekturentwurf aus den Positionen der Rechnung angelegt.
invoice-notice-credit_issued = Korrektur gestellt.

# Steuerfälle (Plan customer-billing.md, „Tax cases“)
tax-case-standard = Regelbesteuerung (19 % / 7 %)
tax-case-zero_rated = Nullsatz
tax-case-exempt = Steuerfrei
tax-case-small_business = Kleinunternehmer (§ 19 UStG)
tax-case-reverse_charge = Reverse Charge (§ 13b UStG)
tax-case-intra_community = Innergemeinschaftliche Lieferung
tax-case-export = Ausfuhr ins Drittland
tax-case-not_taxable = Nicht im Inland steuerbar
tax-case-legacy = Vor den Positionen
tax-case-note-standard = Jede Position hat ihren Satz: 19 %, 7 %, null oder steuerfrei.
tax-case-note-zero_rated = Alle Positionen mit 0 %, z. B. Photovoltaik nach § 12 Abs. 3 UStG.
tax-case-note-exempt = Alle Positionen steuerfrei; jede braucht den Grund (Paragraf).
tax-case-note-small_business = Es wird keine Umsatzsteuer berechnet; die Rechnung nennt § 19 UStG.
tax-case-note-reverse_charge = Der Empfänger schuldet die Steuer; beide USt-IdNr. sind nötig.
tax-case-note-intra_community = Steuerfreie Lieferung an ein Unternehmen im EU-Ausland; beide USt-IdNr. sind nötig.
tax-case-note-export = Steuerfreie Ausfuhr von Waren aus der EU.
tax-case-note-not_taxable = Die Leistung ist im Ausland steuerbar, z. B. B2B-Leistungen an Unternehmen außerhalb der EU.
tax-case-note-legacy = Gestellt, bevor Rechnungen Positionen und Steuer hatten.
tax-category-S = Regelsatz
tax-category-Z = Nullsatz
tax-category-E = steuerfrei
tax-category-AE = Reverse Charge
tax-category-K = innergemeinschaftlich
tax-category-G = Ausfuhr
tax-category-O = nicht steuerbar
unit-h = Stunden
unit-pcs = Stück
unit-day = Tage
unit-flat = pauschal
unit-short-h = Std.
unit-short-pcs = Stk.
unit-short-day = Tg.
unit-short-flat = pausch.
line-tax-19 = 19 %
line-tax-7 = 7 %
line-tax-zero = 0 %
line-tax-exempt = steuerfrei

# Rechnungssteller (ADR 40)
nav-settings = Einstellungen
seller-intro = Diese Angaben stehen auf jeder Rechnung. Bevor du eine stellen kannst, müssen Name, Anschrift, USt-IdNr. oder Steuernummer, E-Mail, Telefon und IBAN ausgefüllt sein.
seller-company-heading = Firma und Anschrift
seller-tax-heading = Steuer
seller-bank-heading = Bank und Zahlung
seller-name = Firmenname
seller-email = E-Mail für Rechnungen
seller-email-help = Steht auf den Rechnungen und ist in E-Rechnungen die elektronische Adresse des Verkäufers.
seller-tax-number = Steuernummer
seller-small-business-label = Kleinunternehmer (§ 19 UStG)
field-iban = IBAN
field-bic = BIC
seller-small-business-help = Rechnungen weisen dann keine Umsatzsteuer aus und nennen § 19 UStG; neue Entwürfe starten mit diesem Steuerfall.
seller-account-holder = Kontoinhaber
seller-terms-help = Tage bis zur Fälligkeit, wenn der Kunde keine eigenen hat. Leer heißt 30.
seller-footer = Fußzeile
seller-footer-help = Steht unten auf jeder Rechnung, z. B. Geschäftsführung und Registergericht.
field-street = Straße und Hausnummer
field-postcode = PLZ
field-city = Ort
field-country = Land
field-country-help = Zwei Buchstaben, z. B. DE.
field-phone = Telefon
field-vat-id = USt-IdNr.
field-payment-terms = Zahlungsziel (Tage)
billing-reference = Käuferreferenz
invoice-parties-heading = Parteien
invoice-party-seller = Von
invoice-party-buyer = An
invoice-attention = z. Hd. {$name}

## Validierungs-Fehlercodes (i18n-Plan Schritt 5; ftl-Schlüssel == Fehlercode)
external-id-required = external_id darf nicht leer sein
total-cents-negative = total_cents darf nicht negativ sein
ordered-at-required = ordered_at darf nicht leer sein
line-name-required = Positionsname darf nicht leer sein
line-quantity-positive = Positionsmenge muss positiv sein
line-price-negative = Positions-Einzelpreis (unit_price_cents) darf nicht negativ sein
amount-cents-negative = amount_cents darf nicht negativ sein
invoice-start-status = Eine neue Rechnung startet mit Status „draft“ oder „sent“
mode-invalid = Modus muss einer der folgenden Werte sein: { $allowed }
base-url-required = base_url ist für den Abruf-Modus erforderlich
base-url-internal = { $host } ist eine Adresse im eigenen Netz des Servers, und eine Quelle darf nicht dorthin zeigen. Wer diese Installation betreibt, kann das erlauben (TINY_ALLOW_INTERNAL_HOSTS=1).
fetch-token-other-server = Die Adresse zeigt auf einen anderen Server, und das gespeicherte Abruf-Token wird dorthin nicht gesendet: Token neu eingeben oder löschen
base-url-invalid = base_url muss mit http:// oder https:// beginnen
invoice-delete-not-draft = Rechnung { $number } hat den Status „{ $status }“ — nur Entwürfe (draft) können gelöscht werden; setze die Rechnung stattdessen auf „cancelled“
invoice-transition-invalid = Eine Rechnung kann nicht von „{ $from }“ nach „{ $to }“ wechseln
invoice-issued-locked = Rechnung { $number } ist gestellt – Positionen, Empfänger und Daten lassen sich nicht mehr ändern
credit-note-status-fixed = Der Status einer Rechnungskorrektur ändert sich nicht: Sie ist ein Entwurf, bis sie gestellt ist.
payment-date-invalid = Das Zahlungsdatum muss ein Datum sein (JJJJ-MM-TT).
payment-amount-invalid = Der Betrag darf nicht null und nicht außerhalb des Bereichs sein.
payment-note-too-long = Die Notiz zur Zahlung kann höchstens { $max } Zeichen haben.
payment-on-credit-note = Zahlungen werden bei der Rechnung erfasst, nicht bei ihrer Korrektur.
payment-not-issued = Ein Entwurf kann nicht bezahlt werden: Stelle ihn zuerst.
payment-refund-too-high = Eine Erstattung kann höchstens so hoch sein wie das, was der Kunde zurückbekommt.
credit-of-credit-note = Eine Rechnungskorrektur lässt sich nicht durch eine weitere korrigieren.
credit-not-issued = Ein Entwurf braucht keine Korrektur: Ändere oder lösche ihn.
credit-legacy = Diese Rechnung stammt aus der Zeit vor den Rechnungspositionen und lässt sich hier nicht korrigieren.
credit-fully-credited = Diese Rechnung ist schon vollständig korrigiert.
credit-full-after-partial = Diese Rechnung hat schon eine Korrektur: Lege für den Rest eine Teilkorrektur an.
credit-exceeds-invoice = Eine Korrektur kann je Steuersatz höchstens zurücknehmen, was die Rechnung berechnet hat, abzüglich früherer Korrekturen.
credit-amount-invalid = Eine Korrektur muss etwas zurücknehmen.
line-text-required = Position { $line }: Gib eine Beschreibung an.
line-text-too-long = Position { $line }: Die Beschreibung darf höchstens { $max } Zeichen haben.
line-quantity-invalid = Position { $line }: Die Menge muss größer als null sein, mit höchstens drei Nachkommastellen.
line-unit-invalid = Position { $line }: Die Einheit muss Stunden, Stück, Tage oder pauschal sein.
line-price-invalid = Position { $line }: Der Einzelpreis liegt außerhalb des Bereichs.
line-tax-invalid = Position { $line }: Die Steuer muss 19, 7, null oder steuerfrei sein.
line-source-invalid = Position { $line }: unbekannte Herkunft.
line-exemption-reason-required = Position { $line } ist steuerfrei: Gib den Grund (den Paragrafen) an.
currency-invalid = Die Währung muss ein ISO-Code aus drei Buchstaben sein, z. B. EUR.
tax-case-invalid = Der Steuerfall muss einer der folgenden sein: { $allowed }
service-period-invalid = Der Leistungszeitraum braucht zwei Daten, der Beginn nicht nach dem Ende.
note-too-long = Der Hinweis darf höchstens { $max } Zeichen haben.
lines-too-many = Eine Rechnung kann höchstens { $max } Positionen haben.
invoice-recipient-required = Wähl eine Firma oder einen Kontakt, an die die Rechnung geht.
invoice-lines-required = Eine Rechnung braucht mindestens eine Position, bevor du sie stellst.
invoice-service-period-required = Gib den Leistungszeitraum an, bevor du die Rechnung stellst.
invoice-issue-required = Ein Entwurf wird verschickt, indem du ihn stellst.
invoice-recipient-unresolved = Der Empfänger ist in tiny-crm gerade nicht zu finden, deshalb lässt sich die Rechnung nicht stellen. Versuch es wieder, wenn tiny-crm erreichbar ist.
order-has-invoice = Diese Bestellung hat bereits eine Rechnung.
field-too-long = Ein Feld darf höchstens { $max } Zeichen haben.
footer-too-long = Die Fußzeile darf höchstens { $max } Zeichen haben.
country-invalid = Das Land muss ein Code aus zwei Buchstaben sein, z. B. DE.
vat-id-invalid = Die USt-IdNr. beginnt mit dem Ländercode, z. B. DE123456789.
iban-invalid = Die IBAN ist ungültig; prüf die Ziffern.
bic-invalid = Die BIC hat 8 oder 11 Buchstaben und Ziffern.
payment-terms-invalid = Das Zahlungsziel ist eine Zahl von 0 bis { $max } Tagen.
seller-name-missing = Beim Rechnungssteller fehlt noch der Firmenname; trag ihn unter Einstellungen ein.
seller-address-missing = Beim Rechnungssteller fehlt die vollständige Anschrift (Straße, PLZ, Ort, Land).
seller-tax-id-missing = Beim Rechnungssteller fehlt die USt-IdNr. oder die Steuernummer.
seller-email-missing = Beim Rechnungssteller fehlt die E-Mail für Rechnungen.
seller-bank-missing = Beim Rechnungssteller fehlt eine gültige IBAN.
seller-phone-missing = Beim Rechnungssteller fehlt eine Telefonnummer (die XRechnung verlangt einen Kontakt).
seller-vat-id-missing = Steuerfreie Lieferungen ins Ausland brauchen die USt-IdNr. des Rechnungsstellers.
invoice-send-not-issued = Nur gestellte Rechnungen lassen sich senden.
invoice-send-no-mailbox = Beim Rechnungssteller ist kein Postfach zum Senden gewählt.
invoice-send-no-einvoice = Diese Rechnung wurde gestellt, bevor Rechnungssteller und Empfänger festgehalten wurden; es gibt kein PDF zum Senden.
invoice-send-failed = Die Rechnung wurde nicht gesendet: { $value }
seller-small-business = Der Rechnungssteller ist Kleinunternehmer (§ 19 UStG): Nimm den Steuerfall „Kleinunternehmer“.
seller-not-small-business = Der Steuerfall „Kleinunternehmer“ geht nur, wenn der Rechnungssteller als Kleinunternehmer eingetragen ist.
buyer-address-missing = Beim Empfänger fehlt in tiny-crm die vollständige Rechnungsanschrift (Name, Straße, PLZ, Ort, Land).
buyer-email-missing = Beim Empfänger fehlt in tiny-crm die E-Mail für Rechnungen.
buyer-vat-id-missing = Für diesen Steuerfall braucht es die USt-IdNr. des Empfängers in tiny-crm.

# E-Rechnung (ADR 41): Hinweise und Gründe im Dokument
einvoice-reason-small_business = Gemäß § 19 UStG wird keine Umsatzsteuer berechnet.
einvoice-reason-zero_rated = Nullsteuersatz nach § 12 Abs. 3 UStG.
einvoice-reason-exempt = Steuerfreie Leistung.
einvoice-reason-reverse_charge = Steuerschuldnerschaft des Leistungsempfängers.
einvoice-reason-intra_community = Steuerfreie innergemeinschaftliche Lieferung (§ 4 Nr. 1b, § 6a UStG).
einvoice-reason-export = Steuerfreie Ausfuhrlieferung (§ 4 Nr. 1a, § 6 UStG).
einvoice-reason-not_taxable = In Deutschland nicht steuerbar.
einvoice-payment-terms = Zahlbar ohne Abzug bis { $date }.
einvoice-credit-terms = Wird mit Rechnung { $number } verrechnet oder erstattet.
invoice-download-xrechnung = XRechnung (XML)
invoice-download-xrechnung-help = Die E-Rechnung nach EN 16931, z. B. für Portale öffentlicher Auftraggeber.

# Rechnungs-PDF (ADR 42)
pdf-title = Rechnung { $number }
pdf-number = Rechnungsnummer
pdf-date = Rechnungsdatum
pdf-service-period = Leistungszeitraum
pdf-buyer-vat-id = Ihre USt-IdNr.
pdf-col-pos = Pos.
pdf-col-text = Beschreibung
pdf-col-qty = Menge
pdf-col-unit = Einheit
pdf-col-price = Einzelpreis
pdf-col-tax = USt
pdf-col-net = Betrag
pdf-col-page = Seite
pdf-col-of = von
pdf-net = Summe netto
pdf-tax-line = zzgl. USt { $rate } auf { $base }
pdf-gross = Rechnungsbetrag
pdf-payment = Bitte überweisen Sie { $amount } bis zum { $date } unter Angabe der Rechnungsnummer { $number }.
pdf-credit-title = Rechnungskorrektur { $number }
pdf-credit-number = Korrekturnummer
pdf-credit-date = Korrekturdatum
pdf-credit-corrects = Korrigiert Rechnung
pdf-credit-corrects-value = { $number } vom { $date }
pdf-credit-gross = Korrekturbetrag
pdf-credit-payment = Den Betrag von { $amount } verrechnen wir mit der Rechnung { $invoice }; ist sie schon bezahlt, erstatten wir ihn Ihnen.
pdf-quote-title = Angebot { $number }
pdf-quote-number = Angebotsnummer
pdf-quote-date = Angebotsdatum
pdf-quote-valid-until = Gültig bis
pdf-quote-gross = Angebotssumme
pdf-quote-closing = Dieses Angebot gilt bis zum { $date }.
invoice-download-pdf = Rechnung als PDF (ZUGFeRD)
invoice-download-pdf-help = Das PDF mit der E-Rechnung darin: das, was der Kunde bekommt.

# Rechnungen per E-Mail (ADR 43)
seller-send-heading = Rechnungen versenden
seller-send-mailbox = Senden über Postfach
seller-send-none = Keins (herunterladen und selbst verschicken)
seller-send-help = Ein Postfach aus tiny-crm; dessen Login, Gesendet-Ordner und Adresse werden genutzt. Postfächer richtest du in tiny-crm ein.
seller-send-crm-down = tiny-crm ist gerade nicht erreichbar, daher lassen sich die Postfächer nicht anzeigen.
seller-send-not-ready = nicht bereit
invoice-send-heading = E-Mail
invoice-send-to = An
invoice-send-xml = XRechnung-XML zusätzlich anhängen
invoice-send-help = Das PDF geht immer mit; es enthält die E-Rechnung. Öffentliche Auftraggeber wollen meist auch das XML.
invoice-send-button = Per E-Mail senden
invoice-send-again = Erneut senden
invoice-send-no-mailbox-hint = Von hier lassen sich noch keine Mails senden, weil dafür kein Postfach gewählt ist.
invoice-send-settings-link = Postfach in den Einstellungen wählen
invoice-send-when = Wann
invoice-send-result = Ergebnis
invoice-send-ok = gesendet
invoice-send-failed-label = fehlgeschlagen
invoice-sent-pdf = PDF
invoice-sent-with-xml = PDF und XML
invoice-notice-mailed = Die Rechnung wurde gesendet.
invoice-mail-subject = Rechnung { $number } von { $seller }
invoice-mail-greeting = Guten Tag,
invoice-mail-text = anbei erhalten Sie unsere Rechnung { $number } über { $amount }, zahlbar bis zum { $date }.
invoice-mail-einvoice = Das PDF enthält die E-Rechnung (ZUGFeRD/XRechnung).
invoice-mail-closing = Mit freundlichen Grüßen
credit-mail-subject = Rechnungskorrektur { $number } von { $seller }
credit-mail-text = anbei erhalten Sie unsere Rechnungskorrektur { $number } über { $amount } zur Rechnung { $invoice }.

# Slash-Befehle in der Suchleiste (ADR 48)
command-invoice-new = Neue Rechnung
command-invoice-new-keywords = Rechnung, Rechnung schreiben, Rechnung anlegen

# Leistungsarten, Preise, Rundung (Kundenabrechnung Schritt 5)
rates-title = Preise
rates-nav = Leistungsarten und Preise
rates-nav-seller = Absender und Versand
rates-intro = Hier legst du fest, was Kunden pro Stunde oder Einheit zahlen, je nach Art der Arbeit. Es gilt immer der genaueste Preis, also zuerst der für Kunde und Projekt, dann der für den Kunden, dann der für die Leistungsart und zuletzt der allgemeine Preis. Ein neuer Preis ist ein neuer Eintrag ab einem späteren Datum, deshalb behalten Rechnungen ihren Preis.
rates-save = Speichern
services-heading = Leistungsarten
services-none = Noch keine Leistungsarten. Leg die Arten von Arbeit an, die du unterschiedlich berechnest, etwa Beratung oder Fahrzeit.
services-name = Name
services-archived = archiviert
services-new = Neue Leistungsart
services-placeholder = z. B. Beratung
services-add = Hinzufügen
services-help = In tiny-time wählt man für Stunden eine Leistungsart, ebenso für Rechnungspositionen. Archivierte werden nicht mehr angeboten, bleiben aber, wo sie verwendet wurden.
rates-heading = Preise
rates-none = Noch keine Preise. Fang mit einem allgemeinen Preis für alle Kunden an.
rates-customer = Kunde
rates-project = Projekt
rates-service = Leistungsart
rates-price = Preis
rates-valid-from = Gültig ab
rates-used = verwendet
rates-used-help = Eine Rechnungsposition hat diesen Preis verwendet, deshalb bleibt er. Für einen neuen Preis leg einen ab einem späteren Datum an.
rates-delete-confirm = Diesen Preis löschen? Neue Rechnungen rechnen dann mit dem nächsten Preis, der passt.
rates-delete = Preis löschen
rates-all-customers = Alle Kunden
rates-no-project = Kein Projekt
rates-all-services = Alle Leistungsarten
rates-crm-down = tiny-crm ist gerade nicht erreichbar, daher lassen sich keine Kunden wählen; sie erscheinen mit Nummer.
rates-projects-down = tiny-projects ist gerade nicht erreichbar, daher lassen sich keine Projekte wählen.
rates-add = Preis hinzufügen
rates-help = Ein Projektpreis gilt für den Kunden des Projekts. Preise gelten je Währung; eine Rechnung nutzt die Preise in ihrer Währung.
rounding-heading = Runden von Stunden
rounding-default = Standard
rounding-step-label = Schritt
rounding-step = { $minutes } Min.
rounding-rule = Rundung
rounding-remove = Standard verwenden
rounding-company = Kunde
rounding-mode-label = Rundung
rounding-add = Für Kunden festlegen
rounding-help = Stunden werden auf den Schritt aufgerundet, wenn Abrechnungsläufe sie zu Rechnungspositionen machen: jeder Eintrag für sich oder die Summe je Position.
rounding-mode-entry = je Eintrag
rounding-mode-line = je Position, nach dem Summieren
service-name-required = Die Leistungsart braucht einen Namen.
service-unit-invalid = Die Einheit muss Stunden, Stück, Tage oder pauschal sein.
service-name-taken = Es gibt schon eine Leistungsart mit diesem Namen.
service-type-unknown = Unbekannte Leistungsart.
rate-project-needs-company = Ein Projektpreis braucht den Kunden des Projekts; wähl den Kunden mit aus.
rate-amount-invalid = Der Preis muss null oder mehr sein und im Bereich liegen.
rate-valid-from-invalid = „Gültig ab“ muss ein Datum sein.
rate-in-use = Eine Rechnungsposition hat diesen Preis verwendet, deshalb bleibt er; leg stattdessen einen neuen ab einem späteren Datum an.
rate-duplicate = Für diesen Kunden, dieses Projekt und diese Leistungsart gibt es ab diesem Datum schon einen Preis.
rounding-mode-invalid = Gerundet wird je Eintrag oder je Position.
rounding-step-invalid = Der Schritt ist 1, 6, 15 oder 30 Minuten.
company-invalid = Unbekannter Kunde.
rate-missing = Position { $line }: Für { $service } gilt am { $day } kein Preis; gib einen Preis ein.



# Abrechnungsläufe (Kundenabrechnung Schritt 6)
billing-title = Stunden abrechnen
billing-action = Stunden abrechnen
billing-intro = Freigegebene, abrechenbare Stunden aus tiny-time werden zu einem Rechnungsentwurf für einen Kunden. Sie werden nach den Preisen berechnet und gerundet; tiny-time vermerkt sie als abgerechnet. Wird der Entwurf gelöscht oder eine Position entfernt, gehen die Stunden zurück.
billing-what = Kunde und Zeitraum
billing-pick-customer = Kunde wählen
billing-all-projects = Alle Projekte
billing-from = Von
billing-to = Bis
billing-group-label = Eine Position je
billing-group-service = Leistungsart
billing-group-task = Aufgabe
billing-group-employee = Person
billing-group-project = Projekt
billing-group-entry = Eintrag
billing-preview = Vorschau
billing-preview-heading = Vorschau
billing-none = Für diesen Kunden gibt es im Zeitraum keine freigegebenen, offenen Stunden.
billing-period = Zeitraum
billing-recorded = Erfasst (h)
billing-billed = Berechnet (h)
billing-total = Summe
billing-entries = { $count ->
    [one] 1 Eintrag
   *[other] { $count } Einträge
    }
billing-rounding = Stunden aufgerundet: { $rule }
billing-create = Rechnungsentwurf anlegen
billing-create-help = Den Entwurf prüfst du und stellst ihn dort aus.
billing-unpriced-block = { $count ->
    [one] 1 Eintrag hat noch keinen Preis.
   *[other] { $count } Einträge haben noch keinen Preis.
    }
billing-unpriced-heading = Stunden ohne Preis
billing-unpriced-help = Für diese Stunden gilt an ihrem Tag kein Preis, daher kann der Lauf sie noch nicht abrechnen.
billing-to-rates = Preis anlegen
billing-date = Datum
billing-hours = Stunden
billing-who = Wer
billing-work-col = Tätigkeit
billing-work = Arbeitszeit
billing-no-project = Ohne Projekt
invoice-notice-billed = Entwurf aus den Stunden angelegt. tiny-time hat sie darauf als abgerechnet vermerkt.
billing-company-required = Wähl einen Kunden.
billing-period-invalid = Der Zeitraum braucht Anfang und Ende, den Anfang zuerst.
billing-group-invalid = Positionen gibt es je Leistungsart, Aufgabe, Person, Projekt oder Eintrag.
billing-unpriced = { $count ->
    [one] Für 1 Eintrag gilt kein Preis; leg zuerst einen an.
   *[other] Für { $count } Einträge gilt kein Preis; leg zuerst einen an.
    }
billing-nothing = Im Zeitraum gibt es keine freigegebenen, offenen Stunden zum Abrechnen.
billing-conflict = Einige dieser Stunden wurden inzwischen abgerechnet; sieh dir die Vorschau noch einmal an.
billing-time-down = tiny-time oder eine App, die es dafür braucht (etwa tiny-projects), ist gerade nicht erreichbar, daher lassen sich Stunden weder abrechnen noch zurückgeben; versuch es später noch einmal.
billing-time-off = tiny-time ist ausgeschaltet, daher lassen sich Stunden weder abrechnen noch zurückgeben. Ein Admin kann die App wieder einschalten.
billing-project-hidden = Dieses Projekt gibt es nicht, oder du darfst es nicht sehen.
billing-entries-fixed = Positionen können keine anderen Zeiteinträge aufnehmen; rechne sie in einem neuen Lauf ab.

# Receipts billed on (ADR 102)
receipt-already-billed = Dieser Beleg ist schon auf der Rechnung { $number } abgerechnet.
receipt-other-currency = Diese Rechnung ist in { $currency }, der Beleg braucht aber einen Entwurf in seiner eigenen Währung.
receipt-line-invalid = Ein Beleg braucht einen Betrag ungleich null und eine Rechnung, keine Gutschrift.
receipt-line-text = Der Text der Position fehlt oder ist länger als { $max } Zeichen.
receipt-lines-fixed = Positionen können keine anderen Belege aufnehmen. Berechne sie in Tiny Books weiter.
line-receipt-view = Beleg ansehen

# Zahlungserinnerungen und Mahnungen (Plan reminders-recurring.md, R1, R2)
reminders-title = Mahnungen
reminders-action = Mahnungen
reminders-intro = Hier stehen die gestellten Rechnungen, deren Fälligkeit vorbei ist und auf denen noch ein Betrag offen ist. Jede Stufe sendest du selbst, zuerst die Zahlungserinnerung und danach die 1. und die 2. Mahnung. Jede Mail nennt den offenen Betrag und eine neue Frist von 7 Tagen, und die Rechnung hängt als PDF an.
reminders-empty = Keine überfälligen Rechnungen.
reminders-open = Offen
reminders-last-heading = Zuletzt gesendet
reminders-none-yet = noch nichts
reminders-last = { $level } am { $date }
reminders-days-overdue = { $days ->
    [one] 1 Tag überfällig
   *[other] { $days } Tage überfällig
}
reminders-send = { $level } senden
reminders-sent = { $level } wurde gesendet.
reminders-all-sent = alle Stufen gesendet
reminders-wait = nächste Stufe nach dem { $date }
reminder-level-1 = Zahlungserinnerung
reminder-level-2 = 1. Mahnung
reminder-level-3 = 2. Mahnung
reminder-not-overdue = Diese Rechnung ist nicht überfällig oder schon bezahlt.
reminder-all-sent = Für diese Rechnung sind alle Mahnstufen gesendet.
reminder-level-changed = Diese Mahnstufe wurde schon gesendet. Es wurde nichts erneut gesendet; die Liste zeigt, was als Nächstes kommt.
reminder-too-early = Die letzte Mahnung hat eine Zahlungsfrist bis { $date } gesetzt. Die nächste Stufe kann danach gesendet werden.
reminder-in-progress = Diese Mahnung wird gerade gesendet. Es wurde nichts doppelt gesendet.
reminder-mail-subject-1 = Zahlungserinnerung zur Rechnung { $number } von { $seller }
reminder-mail-subject-2 = 1. Mahnung zur Rechnung { $number } von { $seller }
reminder-mail-subject-3 = 2. Mahnung zur Rechnung { $number } von { $seller }
reminder-mail-text-1 = sicher ist es Ihnen im Alltag durchgerutscht: Unsere Rechnung { $number } war am { $due } fällig, offen sind noch { $amount }. Bitte überweisen Sie den Betrag bis zum { $deadline }. Die Rechnung hängt noch einmal an.
reminder-mail-text-2 = zu unserer Rechnung { $number }, fällig am { $due }, haben wir trotz Zahlungserinnerung noch keinen Zahlungseingang. Offen sind { $amount }. Bitte überweisen Sie den Betrag bis zum { $deadline }.
reminder-mail-text-3 = unsere Rechnung { $number }, fällig am { $due }, ist trotz Erinnerung und Mahnung weiter offen: { $amount }. Bitte überweisen Sie den Betrag spätestens bis zum { $deadline }. Danach müssen wir weitere Schritte einleiten.
reminder-mail-settled = Falls Sie inzwischen gezahlt haben, betrachten Sie diese Nachricht bitte als gegenstandslos.

# Serienrechnungen (Plan reminders-recurring.md, R3–R5)
recurring-title = Serienrechnungen
recurring-action = Serienrechnungen
recurring-intro = Eine Serie wiederholt eine Rechnung jeden Monat, jedes Quartal oder jedes Jahr. Am Stichtag legt tiny-orders den Entwurf von selbst an; du prüfst ihn und stellst ihn aus. Eine Serie entsteht auf der Seite einer Rechnung mit „Als Serie wiederholen“.
recurring-empty = Es gibt noch keine Serien. Die erste legst du auf der Seite einer Rechnung an.
recurring-run = Fällige Entwürfe jetzt anlegen
recurring-drafted = { $count ->
    [0] Nichts fällig, kein Entwurf angelegt.
    [one] 1 Entwurf angelegt.
   *[other] { $count } Entwürfe angelegt.
}
recurring-notice-saved = Die Serie wurde gespeichert.
recurring-notice-deleted = Die Serie wurde gelöscht; ihre Rechnungen bleiben.
recurring-schedule = Rhythmus
recurring-next-heading = Nächster Entwurf
recurring-next = Zeitraum { $period }, Entwurf am { $date }
recurring-paused = pausiert
recurring-interval = Intervall
recurring-interval-month = monatlich
recurring-interval-quarter = vierteljährlich
recurring-interval-year = jährlich
recurring-timing = Abrechnung
recurring-timing-advance = im Voraus (am ersten Tag des Zeitraums)
recurring-timing-arrears = nachträglich (am Tag nach dem Zeitraum)
recurring-start = Erster Zeitraum beginnt am
recurring-new-heading = Neue Serienrechnung
recurring-name-placeholder = z. B. Wartungsvertrag Acme
recurring-template-heading = Vorlage
recurring-template-help = Empfänger, Währung, Steuerfall, Notiz und Positionen kommen aus einer Rechnung. Zum Ändern bearbeite einen Entwurf der Serie und wähle dort „Für die Serie übernehmen“.
recurring-form-help = Jeder Entwurf bekommt seinen Leistungszeitraum und ein Fälligkeitsdatum nach den Zahlungszielen des Kunden. Nichts wird ohne dich ausgestellt oder verschickt.
recurring-locked-help = Intervall und Beginn stehen fest, seit der erste Entwurf angelegt ist.
recurring-pause = Pausiert (keine neuen Entwürfe)
recurring-save = Speichern
recurring-create = Serie anlegen
recurring-delete = Serie löschen
recurring-delete-confirm = Diese Serie löschen? Ihre Entwürfe und Rechnungen bleiben.
recurring-invoices-heading = Rechnungen dieser Serie
recurring-draft-label = Entwurf
recurring-panel-heading = Serie
recurring-from-series = Angelegt von der Serie
recurring-take-template = Für die Serie übernehmen
recurring-take-template-help = Die nächsten Entwürfe der Serie bekommen Empfänger, Positionen und Notiz dieser Rechnung.
recurring-repeat = Als Serie wiederholen
recurring-repeat-help = Legt diese Rechnung jeden Monat, jedes Quartal oder jedes Jahr als Entwurf neu an.
invoice-notice-template_taken = Die Serie nimmt diese Rechnung als Vorlage.
recurring-interval-invalid = Intervall muss eines von { $allowed } sein.
recurring-timing-invalid = Abrechnung muss eine von { $allowed } sein.
recurring-from-credit-note = Eine Rechnungskorrektur kann keine Serie werden.
recurring-schedule-locked = Intervall und Beginn lassen sich nach dem ersten Entwurf nicht mehr ändern.

# Bankabgleich (Plan bank-matching.md)
bank-title = Bankabgleich
bank-action = Bank
bank-through = Bankdaten bis { $date }
bank-import-heading = Kontoauszug einlesen
bank-file = Auszugsdateien
bank-file-help = Aus deinem Online-Banking: CAMT-Dateien (.xml), je bis { $max } MB, oder eine CSV-Datei. Nimm CAMT, wenn deine Bank es anbietet. Gespeichert werden hier nur Zahlungseingänge und Erstattungen, die du noch schuldest. Die Datei selbst wird nicht aufbewahrt. Dieselben Tage zweimal einzulesen fügt nichts hinzu.
bank-file-books-help = Andere Ausgaben werden an Tiny Books weitergegeben, damit sich dort die Belege dazu finden lassen, vorausgesetzt, du verwaltest dort Belege.
bank-import = Einlesen
bank-imported = { $count ->
    [0] Nichts Neues in diesem Auszug.
    [one] 1 Zahlungseingang hinzugefügt.
   *[other] { $count } Zahlungseingänge hinzugefügt.
}
bank-imported-known = { $count ->
    [one] 1 war schon da.
   *[other] { $count } waren schon da.
}
bank-imported-outgoing = { $count ->
    [one] 1 Ausgang wurde nicht gespeichert.
   *[other] { $count } Ausgänge wurden nicht gespeichert.
}
bank-imported-pending = { $count ->
    [one] 1 Umsatz ist bei der Bank noch vorgemerkt und wurde ausgelassen. Er kommt mit einem späteren Auszug.
   *[other] { $count } Umsätze sind bei der Bank noch vorgemerkt und wurden ausgelassen. Sie kommen mit einem späteren Auszug.
}
bank-other-account = Dieser Auszug gehört zu einem anderen Konto als dem in den Einstellungen. Falls das ein Versehen war, leg seine Zahlungen beiseite.
bank-view-open = Zu erledigen
bank-view-matched = Zugeordnet
bank-view-set-aside = Beiseitegelegt
bank-more = Je Abschnitt werden nur { $count } Zahlungen gezeigt. Die übrigen folgen, sobald diese erledigt sind.
bank-empty-first = Es wurde noch kein Kontoauszug eingelesen. Sobald du einen einliest, siehst du hier, welche Rechnungen bezahlt sind.
bank-empty-open = Alle Zahlungen sind zugeordnet, hier ist also nichts mehr zu tun.
bank-empty-view = In dieser Ansicht gibt es keine Zahlungen.
bank-sure = Eindeutige Treffer
bank-sure-help = Rechnungsnummer und Betrag passen
bank-likely = Bitte prüfen
bank-likely-help = Einzeln bestätigen
bank-unclear = Keine passende Rechnung
bank-unclear-help = Selbst zuordnen oder beiseitelegen
bank-confirm = Bestätigen
bank-confirm-ticked = Ausgewählte Zahlungen bestätigen
bank-confirm-named = { $amount } für { $numbers } bestätigen
bank-confirmed = { $count ->
    [one] 1 Zahlung zugeordnet.
   *[other] { $count } Zahlungen zugeordnet.
}
bank-rest = { $amount } davon noch nicht zugeordnet
bank-reason-number-amount = Nummer und Betrag passen
bank-reason-number = Nennt die Rechnung, offen sind aber { $open }
bank-reason-payer = Betrag und Zahler passen
bank-reason-payer-several = Betrag und Zahler passen zu mehreren Rechnungen; diese ist zuerst fällig
bank-reason-by-hand = Schon von Hand erfasst am { $date }; wird nur verknüpft, nicht noch einmal erfasst
bank-hint-settled = Nennt { $numbers }, dort ist nichts offen
bank-hint-same-amount = Gleicher Betrag offen bei { $numbers }
bank-other = Etwas anderes
bank-assign = Zuordnen
bank-assign-number = Rechnungsnummer
bank-set-aside = Keine Rechnung
bank-set-aside-confirm = Diese Zahlung beiseitelegen? Zahler und Verwendungszweck werden hier gelöscht.
bank-set-aside-help = Zahler und Verwendungszweck dieser Zahlungen sind gelöscht. Holst du eine zurück, bringt das nächste Einlesen ihres Auszugs beides wieder.
bank-take-back = Zurückholen
bank-undo-help = Rückgängig machen löscht die hier erfassten Zahlungen von ihren Rechnungen. Vorher von Hand eingetragene bleiben dort.
bank-from-bank = Bank
bank-file-missing = Wähle zuerst eine Datei.
bank-file-too-large = Die Datei ist zu groß. Höchstens { $max } MB je Datei.
bank-file-zip = Das ist eine ZIP-Datei. Entpacke sie und lies die .xml-Dateien daraus ein.
bank-file-not-camt = Diese XML-Datei ist kein CAMT-Kontoauszug. Such beim Download deiner Bank nach „CAMT.053“ oder „CAMT.052“.
bank-file-invalid = Dieser Auszug hat einen Umsatz ohne lesbares Datum oder lesbaren Betrag. Es wurde nichts eingelesen.
bank-file-too-many = Diese Datei hat mehr als { $max } Umsätze. Exportiere einen kürzeren Zeitraum.
bank-set-aside-done = Diese Zahlung wurde beiseitegelegt.
bank-already-assigned = Diese Zahlung ist schon zugeordnet, oder es ist weniger davon übrig als angezeigt.
bank-match-stale = Dieser Vorschlag gilt nicht mehr. Die Liste zeigt den aktuellen Stand.
bank-currency-differs = Rechnung { $number } hat eine andere Währung.
bank-invoice-settled = Auf Rechnung { $number } ist weniger offen, als diese Zahlung erfassen würde. Dafür wurde nichts erfasst.
bank-invoice-unknown = Es gibt keine Rechnung „{ $value }“.
bank-file-excel = Das ist eine Excel-Datei. Speichere sie als CSV, oder exportiere CAMT oder CSV aus deinem Online-Banking.
bank-file-pdf = Das ist ein PDF. Exportiere den Auszug als CAMT oder CSV aus deinem Online-Banking.
bank-imported-similar = { $count ->
    [one] 1 Zahlung wurde ausgelassen: Eine mit gleichem Tag und Betrag ist schon aus einer anderen Datei da, nur anders formuliert.
   *[other] { $count } Zahlungen wurden ausgelassen: Solche mit gleichem Tag und Betrag sind schon aus einer anderen Datei da, nur anders formuliert.
}
bank-take-similar = Auch Zahlungen einlesen, die schon da zu sein scheinen
bank-csv-title = CSV-Datei prüfen
bank-csv-preview = So wurde die Datei gelesen
bank-csv-preview-help = Noch ist nichts gespeichert
bank-csv-new = { $count ->
    [0] Keine neuen Zahlungseingänge.
    [one] 1 neuer Zahlungseingang.
   *[other] { $count } neue Zahlungseingänge.
}
bank-csv-outgoing = { $count ->
    [one] 1 Ausgang wird nicht gespeichert.
   *[other] { $count } Ausgänge werden nicht gespeichert.
}
bank-csv-outgoing-books = { $count ->
    [one] 1 Ausgang wird an Tiny Books weitergegeben, wo du ihm seinen Beleg zuordnen kannst.
   *[other] { $count } Ausgänge werden an Tiny Books weitergegeben, wo du ihnen ihre Belege zuordnen kannst.
}
bank-imported-books = { $count ->
    [one] 1 Ausgang wurde an Tiny Books weitergegeben und wartet dort auf seinen Beleg.
   *[other] { $count } Ausgänge wurden an Tiny Books weitergegeben und warten dort auf ihre Belege.
}
bank-imported-books-known = { $count ->
    [one] 1 Ausgang war in Tiny Books schon da.
   *[other] { $count } Ausgänge waren in Tiny Books schon da.
}
bank-imported-books-similar = { $count ->
    [one] Tiny Books hat 1 Ausgang ausgelassen, weil einer mit gleichem Tag und Betrag schon aus einer anderen Datei da ist, nur anders formuliert.
   *[other] Tiny Books hat { $count } Ausgänge ausgelassen, weil solche mit gleichem Tag und Betrag schon aus einer anderen Datei da sind, nur anders formuliert.
}
bank-imported-books-failed = Die Ausgänge konnten nicht alle an Tiny Books weitergegeben werden, weil es gerade nicht antwortet. Wenn du es verwendest, lies denselben Auszug später noch einmal ein, dann wird das Fehlende ergänzt.
bank-csv-unreadable = Diese Zeilen sind nicht lesbar und werden ausgelassen: { $rows }. Prüf unten die Spalten.
bank-csv-known = schon da
bank-csv-more = { $count ->
    [one] 1 weitere dieser Art.
   *[other] { $count } weitere dieser Art.
}
bank-csv-other-account = Diese Datei gehört zu einem anderen Konto als dem in den Einstellungen.
bank-csv-similar = Wahrscheinlich schon da
bank-csv-similar-help = Zahlungen mit diesem Tag und Betrag sind schon aus einer anderen Datei da, nur anders formuliert. Wähle nur aus, was wirklich eine zweite Zahlung ist.
bank-csv-columns = Spalten
bank-csv-columns-help = Leg fest, was jede Spalte ist, und aktualisiere die Vorschau. Die App merkt es sich für die nächste Datei mit diesen Spalten.
bank-csv-remembered = So hast du die Spalten beim letzten Einlesen einer solchen Datei festgelegt.
bank-csv-column = Spalte
bank-csv-column-unnamed = Spalte { $n }
bank-csv-sample = Beispiel
bank-csv-meaning = Bedeutung
bank-csv-update = Vorschau aktualisieren
bank-csv-delimiter = Trennzeichen
bank-csv-delimiter-comma = Komma
bank-csv-delimiter-semicolon = Semikolon
bank-csv-delimiter-tab = Tabulator
bank-csv-order = Datumsangaben wie 03/04/2027
bank-csv-order-choose = Bitte wählen
bank-csv-order-day-first = 3. April (Tag zuerst)
bank-csv-order-month-first = 4. März (Monat zuerst)
bank-csv-date-order = Die Datumsangaben in dieser Datei lassen sich auf zwei Arten lesen. Wähle unten, ob Tag oder Monat zuerst kommt.
bank-csv-one-file = Lies CSV-Dateien einzeln ein.
bank-csv-no-date = Noch ist keine Spalte das Buchungsdatum. Wähle sie unten.
bank-csv-no-amount = Noch ist keine Spalte der Betrag. Wähle sie unten.
bank-csv-two-amounts = Wähle entweder eine Betragsspalte oder Eingang und Ausgang, nicht beides.
bank-csv-field-twice = „{ $field }“ ist für zwei Spalten gewählt. Nur der Verwendungszweck darf mehrere haben.
bank-csv-no-rows = Mit diesen Spalten wurden keine Zahlungen gefunden. Prüf unten Datum und Betrag.
bank-field-ignore = Ignorieren
bank-field-date = Buchungsdatum
bank-field-amount = Betrag
bank-field-direction = Plus oder Minus (Soll/Haben)
bank-field-credit = Eingang
bank-field-debit = Ausgang
bank-field-currency = Währung
bank-field-name = Zahler
bank-field-iban = IBAN des Zahlers
bank-field-purpose = Verwendungszweck
bank-field-account = Eigenes Konto
bank-field-status = Status (gebucht oder vorgemerkt)
bank-imported-refunds = { $count ->
    [one] 1 offene Erstattung hinzugefügt.
   *[other] { $count } offene Erstattungen hinzugefügt.
}
bank-csv-refunds = { $count ->
    [one] 1 neue offene Erstattung.
   *[other] { $count } neue offene Erstattungen.
}
bank-refund = Erstattung
bank-reason-number-refund = Nennt die Rechnung, zu erstatten sind aber { $open }
bank-refund-settled = Bei Rechnung { $number } ist weniger zu erstatten, als hier erfasst würde. Dafür wurde nichts erfasst.
bank-split = Mehrere Rechnungen
bank-split-title = Mehreren Rechnungen zuordnen
bank-split-left = { $amount } zuzuordnen
bank-split-number = Rechnungsnummer, Zeile { $n }
bank-split-amount = Betrag, Zeile { $n }
bank-split-help = Ohne Betrag nimmt die App, was auf der Rechnung offen ist. Was von der Zahlung übrig bleibt, bleibt in der Liste.
bank-split-more = Weitere Zeile
bank-split-overpayment = Mehr auf einer Rechnung erfassen, als offen ist. Die Differenz schuldest du dann dem Kunden.
bank-split-twice = Jede Rechnung darf nur einmal vorkommen.
bank-split-too-much = Das ist mehr, als von dieser Zahlung übrig ist.
bank-split-nothing-left = Die anderen Beträge verbrauchen die Zahlung. Für Rechnung { $number } bleibt nichts übrig.
bank-match-empty = Gib mindestens eine Rechnung an.
bank-undo = Rückgängig
bank-undo-confirm = Diese Zuordnung rückgängig machen? Die damit erfassten Zahlungen werden von ihren Rechnungen gelöscht.
bank-not-assigned = Von dieser Zahlung ist nichts zugeordnet.
bank-csv-unknown = Die Spalten dieser CSV-Datei sind noch nicht bekannt. Lies zuerst eine solche Datei auf der Bankseite ein.
bank-csv-row-unreadable = Zeile { $row } ist nicht lesbar. Lies diese Datei auf der Bankseite ein, um zu sehen, warum.
bank-view-unknown = Es gibt keine Ansicht „{ $value }“.
bank-field-payee = Empfänger (bei Erstattungen)

# Angebote (ADR 64)
nav-quotes = Angebote
quotes-empty = Es gibt noch keine Angebote. Ein Angebot schreibst du mit denselben Positionen wie eine Rechnung, und wenn der Kunde zusagt, wird daraus der Rechnungsentwurf.
quotes-empty-reader = Es gibt noch keine Angebote.
quotes-empty-view = In dieser Ansicht gibt es keine Angebote.
quotes-open-sum = Offen, noch gültig:
quotes-view-current = Aktuelle
quotes-view-draft = Entwürfe
quotes-view-open = Offen
quotes-view-expired = Abgelaufen
quotes-view-replaced = Ersetzt
quote-status-draft = Entwurf
quote-status-open = Offen
quote-status-expired = Abgelaufen
quote-status-accepted = Angenommen
quote-status-declined = Abgelehnt
quote-status-replaced = Ersetzt
quote-heading = Angebot { $number }
quote-back = alle Angebote
quote-new-action = Neues Angebot
quote-new-intro = Wähl aus, an wen das Angebot geht. Die Positionen trägst du auf der nächsten Seite ein.
quote-title = Worum es geht
quote-title-help = Steht als Überschrift im Angebot, z. B. „Relaunch der Website“.
quote-valid-until = Gültig bis
quote-valid-until-help = { $days ->
    [one] Leer heißt: einen Tag ab dem Fertigstellen.
   *[other] Leer heißt: { $days } Tage ab dem Fertigstellen.
}
quote-text-before = Text vor den Positionen
quote-text-after = Text nach den Positionen
quote-finalise = Fertigstellen
quote-finalise-help = Dabei wird zuerst gespeichert, dann bekommt das Angebot seine Nummer und ist gesperrt. Verschickt wird nichts.
quote-delete-draft = Angebotsentwurf löschen
quote-delete-confirm = Diesen Angebotsentwurf löschen?
quote-no-lines = Dieses Angebot hat noch keine Positionen.
quote-download-pdf = Angebot als PDF
quote-new-version = Neue Version
quote-new-version-help = Ein fertiges Angebot ändert sich nicht mehr. Eine neue Version startet als Entwurf mit demselben Inhalt; bis sie fertig ist, gilt diese hier.
quote-versions = Versionen
quote-finalised-on = Fertiggestellt
quote-meta-finalised = vom
quote-meta-valid-until = gültig bis
quote-replaces-hint = Das ist eine neue Version. Sobald sie fertiggestellt ist, ersetzt sie { $number }.
quote-replaces-blocked = Dieser Entwurf kann { $number } nicht mehr ersetzen: Das Angebot ist inzwischen angenommen. Nimm dort die Antwort zurück oder lösch diesen Entwurf.
quote-next-draft = Eine neue Version ist in Arbeit:
quote-next-final = Ersetzt durch:
quote-notice-saved = Entwurf gespeichert.
quote-notice-finalised = Angebot fertiggestellt.
quote-notice-version = Neue Version als Entwurf angelegt.
quote-locked = Angebot { $number } ist fertiggestellt und lässt sich nicht mehr ändern. Leg dafür eine neue Version an.
quote-no-new-version = Zu Angebot { $number } gibt es keine neue Version: Das geht nur bei offenen und abgelehnten Angeboten.
quote-text-too-long = Ein Text im Angebot hat höchstens { $max } Zeichen.
quote-valid-until-invalid = „Gültig bis“ ist kein Datum.
quote-valid-until-past = „Gültig bis“ liegt in der Vergangenheit. Wähl ein späteres Datum oder lass das Feld leer.
quote-valid-days-invalid = Die Gültigkeit ist eine Zahl von 1 bis { $max } Tagen.
quote-recipient-required = Wähl eine Firma oder einen Kontakt, an die das Angebot geht.
quote-recipient-unresolved = Der Empfänger ist in tiny-crm gerade nicht zu finden, deshalb lässt sich das Angebot nicht fertigstellen. Der Entwurf ist gespeichert; versuch es wieder, wenn tiny-crm erreichbar ist.
quote-lines-required = Ein Angebot braucht mindestens eine Position, bevor du es fertigstellst.
quote-changed = Der Empfänger wurde gerade von jemand anderem geändert. Sieh dir den Entwurf an und stell ihn dann fertig.
quote-replaces-accepted = Die Version, die dieser Entwurf ersetzen soll, ist inzwischen angenommen oder ersetzt.
seller-quote-days = Gültig für (Tage)
seller-quote-days-help = Ab dem Tag, an dem du das Angebot fertigstellst. Leer heißt 30.
seller-quote-texts = Texte vor und nach den Positionen
seller-quote-texts-help = Damit beginnt jedes neue Angebot; im Entwurf kannst du die Texte ändern.

# Angebote: senden, Antwort, Rechnung
quotes-view-accepted = Angenommen
quotes-view-declined = Abgelehnt
quote-notice-mailed = Angebot gesendet.
quote-notice-accepted = Als angenommen festgehalten.
quote-notice-declined = Als abgelehnt festgehalten.
quote-notice-undone = Antwort zurückgenommen. Das Angebot ist wieder offen.
quote-send-help = Das PDF geht als Anhang mit.
quote-send-expired = Angebot { $number } ist abgelaufen. Leg eine neue Version mit neuem Datum an und sende die.
quote-send-status = Angebot { $number } lässt sich nicht senden: Das geht nur bei offenen und angenommenen Angeboten.
quote-send-failed = Das Angebot wurde nicht gesendet: { $value }
quote-answer-heading = Antwort des Kunden
quote-answer-date = Geantwortet am
quote-answer-note = Notiz
quote-answer-note-help = Zum Beispiel „am Telefon“ oder „per E-Mail von Frau Kern“. Nur intern sichtbar.
quote-accept = Zusage festhalten
quote-decline = Absage festhalten
quote-expired-hint = Das Angebot galt bis { $date }.
quote-accept-expired-label = Auch nach Ablauf annehmen
quote-answer-accepted = Angenommen
quote-answer-declined = Abgelehnt
quote-answer-line = { $answer } am { $date }.
quote-answer-line-by = { $answer } am { $date }, festgehalten von { $by }.
quote-answer-undo = Antwort zurücknehmen
quote-not-open = Angebot { $number } ist nicht offen. Eine Antwort lässt sich nur zu einem offenen Angebot festhalten.
quote-answer-date-invalid = „Geantwortet am“ ist kein Datum.
quote-answer-date-range = Die Antwort liegt zwischen dem Datum des Angebots und heute.
quote-accept-expired = An diesem Tag war das Angebot schon abgelaufen. Setz den Haken, wenn du es trotzdem gelten lässt.
quote-not-answered = Zu Angebot { $number } ist keine Antwort festgehalten.
quote-not-accepted = Aus Angebot { $number } lässt sich keine Rechnung machen: Es ist nicht angenommen.
quote-has-invoice = Zu diesem Angebot gibt es schon Rechnung { $invoice }.
quote-invoice-heading = Rechnung
quote-invoice-create = Rechnungsentwurf anlegen
quote-invoice-help = Der Entwurf übernimmt Empfänger, Positionen und Preise. Den Leistungszeitraum trägst du dort ein.
quote-invoice-none = Noch keine Rechnung.
quote-invoice-note = Gemäß Angebot { $number } vom { $date }.
quote-mail-subject = Angebot { $number } von { $seller }
quote-mail-text = anbei erhalten Sie unser Angebot { $number } über { $amount }. Es gilt bis zum { $date }.
quote-mail-questions = Bei Fragen antworten Sie einfach auf diese E-Mail.
invoice-meta-quote = Angebot
invoice-notice-from-quote = Rechnungsentwurf aus dem Angebot angelegt. Es fehlt noch der Leistungszeitraum.

# Quotes, step 3: deal, project, command bar (ADR 64)
command-quote-new = Neues Angebot
command-quote-new-keywords = Angebot, Angebot anlegen, Offerte, Kostenvoranschlag
quote-deal = Deal
quote-deal-to-proposal = Deal auf „Angebot“ setzen
quote-deal-to-won = Bei einer Zusage den Deal auf „Gewonnen“ setzen
quote-deal-proposal = Der Deal steht jetzt auf „Angebot“.
quote-deal-won = Der Deal steht jetzt auf „Gewonnen“.
quote-deal-failed = Der Deal wurde nicht geändert: tiny-crm hat die neue Phase nicht übernommen. Setz sie dort selbst.
quote-notice-project = Projekt angelegt.
quote-project-heading = Projekt
quote-project-create = Projekt anlegen
quote-project-help = Wird in tiny-projects mit Titel und Kunde des Angebots angelegt.
quote-project-budget = Stundenbudget aus den Stunden-Positionen: { $hours } h.
quote-project-not-accepted = Aus Angebot { $number } lässt sich kein Projekt machen: Es ist nicht angenommen.
quote-has-project = Zu diesem Angebot gibt es schon ein Projekt.
quote-project-forbidden = Es wurde kein Projekt angelegt: Du darfst in tiny-projects keine Projekte anlegen.
quote-project-failed = Es wurde kein Projekt angelegt: tiny-projects ist nicht erreichbar oder hat es abgelehnt. Versuch es später noch einmal.
quote-billed-twice = Auf das Projekt dieses Angebots sind { $hours } abrechenbare Stunden gebucht. Wenn du sie über einen Abrechnungslauf abrechnest, mach aus dem Angebot nicht auch noch eine Rechnung.
quote-billed-twice-unknown = tiny-time ist nicht erreichbar. Prüf selbst, ob Stunden auf dem Projekt dieses Angebots über einen Abrechnungslauf abgerechnet werden, damit nichts doppelt berechnet wird.
