# Gemeinsame Suite-Texte — siehe en/suite.ftl für Konventionen.

# Base-Template
skip-link = Zum Inhalt springen
app-picker-title = Tiny-Suite-App wechseln
nav-menu = Menü
nav-main-label = Hauptnavigation
toast-dismiss = Schließen

# Sprachumschalter
lang-picker-title = Sprache
lang-picker-label = Sprache ändern
lang-picker-settings = Alle Einstellungen…

# Gemeinsame Buttons
button-save = Speichern
button-cancel = Abbrechen
button-delete = Löschen
button-edit = Bearbeiten
button-add = Hinzufügen
# Reine Symbol-Buttons nennen ihren Datensatz („Acme bearbeiten“).
button-edit-named = { $name } bearbeiten
button-delete-named = { $name } löschen
button-close = Schließen
link-back = Zurück

# Gemeinsame Tabellenköpfe
table-actions = Aktionen
table-name = Name
table-title = Titel
table-status = Status
table-created = Erstellt
table-due = Fällig

# Mehrstufige Formulare (Wizard, ADR 33)
wizard-next = Weiter
wizard-back = Zurück
wizard-steps-label = Schritte

# Eingeklappter Teil eines Formulars (ADR 107)
form-more = Weitere Optionen

# Enum-Labels — Rohwerte bleiben Englisch (CSS-Klassen, Formularwerte,
# API, Datenbank); nur das angezeigte Label wird übersetzt.
status-open = Offen
status-pending = Ausstehend
status-closed = Geschlossen
status-todo = Zu erledigen
status-doing = In Arbeit
status-done = Erledigt
status-lead = Lead
status-qualified = Qualifiziert
status-proposal = Angebot
status-won = Gewonnen
status-lost = Verloren
status-active = Aktiv
status-archived = Archiviert
status-completed = Abgeschlossen
status-refunded = Erstattet
status-cancelled = Storniert
status-draft = Entwurf
status-sent = Versendet
status-paid = Bezahlt
priority-low = Niedrig
priority-normal = Normal
priority-high = Hoch
priority-urgent = Dringend
role-admin = Admin
role-member = Mitglied
role-guest = Gast
cap-crm-mailboxes-manage = Postfächer einrichten und ändern
cap-crm-settings-manage = Ticket-Kategorien und Schlagwörter verwalten
cap-orders-sources-manage = Bestellquellen einrichten und ändern
cap-orders-invoices-issue = Rechnungen erstellen, ändern und löschen
cap-orders-quotes-manage = Angebote erstellen, ändern, fertigstellen und löschen
cap-orders-payments-record = Zahlungen und Erstattungen zu Rechnungen erfassen und löschen
cap-orders-rates-manage = Leistungsarten, Preise und das Runden von Stunden ändern
cap-orders-settings-manage = Rechnungssteller und Rechnungsversand ändern
cap-wiki-pages-delete = Wiki-Seiten löschen und aus dem Papierkorb holen
cap-files-delete = Dateien endgültig löschen (Papierkorb leeren)
cap-time-entries-approve = Alle Zeiten sehen und Wochen freigeben
cap-time-pay-read = Bezahlung, Abwesenheiten und Monatsabrechnungen aller sehen
cap-time-roster-manage = Den Dienstplan planen und veröffentlichen
cap-time-settings-manage = Wochenfreigabe und Rundung ändern und festlegen, wer den ganzen Dienstplan sieht
cap-mail-domains-manage = Mail-Domains einrichten und ihre DNS-Einträge prüfen
cap-mail-addresses-manage = E-Mail-Adressen anlegen, an Personen oder das Team geben, ihre Passwörter zurücksetzen und sie löschen
cap-books-receipts-manage = Alle Belege sehen und prüfen und die Kategorien ändern

# Validierungs-Fehlercodes (i18n Schritt 5) — der Schlüssel IST der
# stabile Code, den die API zurückgibt; { } markiert Argumente.
name-required = Name darf nicht leer sein
title-required = Titel darf nicht leer sein
email-invalid = { $value } ist keine gültige E-Mail-Adresse
status-invalid = Status muss einer der folgenden Werte sein: { $allowed }
priority-invalid = Priorität muss einer der folgenden Werte sein: { $allowed }
tag-too-long = Ein Schlagwort darf höchstens { $max } Zeichen haben
tag-comma = Ein Schlagwort darf kein Komma enthalten: { $value }
tags-too-many = Höchstens { $max } Schlagwörter pro Eintrag
tag-scope-invalid = Der Bereich muss einer der folgenden Werte sein: { $allowed }
category-too-long = Ein Kategoriename darf höchstens { $max } Zeichen haben
category-invalid = Diese Kategorie gibt es nicht oder sie ist archiviert
mailbox-triage-invalid = Vorsortierung muss einer der folgenden Werte sein: { $allowed }
inbox-status-invalid = Status muss einer der folgenden Werte sein: { $allowed }
inbox-contact-invalid = Kontakt-Auswahl muss einer der folgenden Werte sein: { $allowed }
inbox-contact-required = Wähle den Kontakt, der verknüpft werden soll
inbox-reason-invalid = Grund muss einer der folgenden Werte sein: { $allowed }
inbox-ticket-invalid = Es gibt kein Ticket mit dieser Nummer, das du sehen kannst
inbox-block-no-address = Diese Mail hat keine Absenderadresse, die sich blockieren lässt
inbox-bulk-size = Zwischen 1 und { $max } Mails auswählen
primary-contact-invalid = Der Hauptkontakt muss ein Kontakt dieser Firma sein
due-date-invalid = Das Fälligkeitsdatum muss im Format JJJJ-MM-TT sein
amount-invalid = { $value } ist kein gültiger Betrag — z. B. 1.200,50 oder 1200,50

## Suchen in allen Apps (Plan search.md)
search-label = In allen Apps suchen
search-placeholder = Suchen oder / für Befehle
search-button = Suchen
search-heading = Suche
search-results-label = Suchergebnisse
search-no-results = Nichts gefunden für „{ $q }“.
search-not-reached = Nicht durchsucht, gerade nicht erreichbar: { $apps }
search-show-all = Alle Ergebnisse anzeigen
search-too-short = Bitte mindestens zwei Buchstaben oder Ziffern eingeben.
search-summary = { $count ->
    [0] Keine Ergebnisse.
    [one] Ein Ergebnis.
   *[other] { $count } Ergebnisse.
}
search-kind-contact = Kontakt
search-kind-company = Firma
search-kind-deal = Deal
search-kind-ticket = Ticket
search-kind-inbox = Eingang
search-kind-project = Projekt
search-kind-task = Aufgabe
search-kind-order = Bestellung
search-kind-invoice = Rechnung
search-kind-quote = Angebot
search-kind-page = Wiki-Seite
search-kind-file = Datei
search-kind-folder = Ordner
search-kind-event = Termin
linked-events-heading = Termine
linked-events-add = Neuer Termin
linked-events-empty = In deinen Kalendern gibt es dazu noch keinen Termin.
linked-events-repeats = Wiederholt sich
search-kind-receipt = Beleg
wiki-mentions-heading = Im Wiki

# Panel „Stunden“ aus Tiny Time (Projekte, CRM)
time-hours-heading = Stunden
time-hours-heading-customer = Stunden für { $name }
time-hours-no-task = Ohne Aufgabe
time-hours-no-project = Ohne Projekt
time-hours-source = aus Tiny Time
time-hours-report = Bericht
time-hours-total = Gesamt
time-hours-month = Dieser Monat
time-hours-billable = Abrechenbar
time-hours-budget-of = { $used } von { $budget } Budgetstunden ({ $percent } %)
time-hours-near = 80 % erreicht
time-hours-over = Budget aufgebraucht
time-hours-more = { $count ->
    [one] und 1 weiterer
   *[other] und { $count } weitere
}

## Anhänge-Panel (tiny-files, Plan files.md Schritt 2, ADR 45)
attachments-heading = Anhänge
attachments-source = aus Tiny Files
attachments-choose = Dateien anhängen
attachments-upload = Hochladen
attachments-empty = Noch keine Dateien angehängt.
attachments-details = Details zu „{ $name }“
attachments-remove-confirm = „{ $name }“ hier entfernen? Eine Datei, die nur an diesem Datensatz hängt, kommt in den Papierkorb.
attachments-remove = „{ $name }“ von diesem Datensatz entfernen
attachments-error-upload-too-large = Die Datei ist zu groß. Erlaubt sind { $max } pro Datei.
attachments-error-upload-over-quota = Für diesen Upload ist nicht mehr genug Speicher frei: Für alle Dateien zusammen gilt ein Limit von { $quota }. Ein Admin kann es erhöhen (Einstellung TINY_FILES_QUOTA_GB).
attachments-error-upload-no-file = Bitte wähle eine Datei zum Hochladen.
attachments-error-upload-broken = Der Upload ist abgebrochen. Bitte versuche es noch einmal.
attachments-error-target-invalid = An diesen Datensatz lassen sich keine Dateien anhängen.
attachments-error-record-not-found = Diesen Datensatz gibt es nicht (mehr).
attachments-error-record-unavailable = Die App, zu der dieser Datensatz gehört, antwortet gerade nicht. Bitte versuche es gleich noch einmal.
attachments-error-file-locked = Diese Datei ist gesperrt, weil ein geprüfter Eintrag auf ihr beruht. Sie bleibt deshalb angehängt.
attachments-error-upload-failed = Die Datei konnte nicht gespeichert werden. Bitte versuche es gleich noch einmal.
attachments-pick = Aus Dokumenten

# Slash-Befehle in der Suchleiste (ADR 48)
command-list-label = Befehle
command-go = { $page } anzeigen
command-open-app = { $app } öffnen
command-settings-app = Einstellungen: { $app }
command-settings-overview = Übersicht
command-none = Kein Befehl beginnt mit „/{ $q }“.
command-tab-hint = Tab: Eintrag wählen
command-pick = Eintrag wählen
command-pick-project = Projekt wählen
command-pick-contact = Kontakt wählen
command-pick-company = Firma wählen
command-pick-type = zum Suchen tippen
command-pick-skip = Weiter ohne Auswahl
command-chip-remove = Befehl entfernen

# Einstellungsseiten (tiny_ui::settings_head, Plan settings.md)
suite-settings-heading = Einstellungen
suite-settings-sections = Abschnitte
suite-settings-saved = Gespeichert.
suite-settings-read-only = Du kannst diese Einstellungen sehen, aber nicht ändern.

# Link to the source of the running version, at the foot of every page (ADR 52)
source-link = Quellcode
source-licence = freie Software unter der AGPL-3.0
source-licences = Lizenzen der verwendeten Bibliotheken

# An app the org has switched off (ADR 97)
switched-off-heading = { $app } ist ausgeschaltet
switched-off-text = Deine Organisation benutzt diese App zurzeit nicht, deshalb ist hier nichts zu sehen. Es wurde nichts gelöscht, und ein Admin kann die App jederzeit wieder einschalten.
switched-off-area-heading = Der Bereich „{ $area }“ ist ausgeschaltet
switched-off-area-text = Deine Organisation benutzt diesen Bereich der App { $app } zurzeit nicht, deshalb ist hier nichts zu sehen. Es wurde nichts gelöscht, und ein Admin kann den Bereich jederzeit wieder einschalten.
area-crm-deals = Deals
area-crm-tickets = Tickets
area-orders-sources = Bestellungen
area-orders-quotes = Angebote
area-orders-recurring = Serienrechnungen
area-orders-bank = Bankabgleich
area-time-pay = Gehalt und Monatsabrechnung
area-time-roster = Dienstplan
area-calendar-booking = Buchungsseiten
area-books-bank = Bankabgleich
area-books-billing = Belege weiterberechnen
switched-off-apps = Zur Liste der Apps (für Admins)

# An app installed on an iPhone, without a browser around it (ADR 106)
phone-back = Zurück
phone-reload = Seite neu laden
phone-file-loading = Die Datei wird geladen.
phone-file-ready = Du kannst die Datei an eine andere App weitergeben oder auf dem Handy sichern und dort ansehen.
phone-file-failed = Die Datei ließ sich nicht laden. Prüfe die Verbindung und versuche es noch einmal.
phone-file-refused = Dein Handy kann diese Art von Datei hier nicht weitergeben. Im Browser oder am Computer lässt sie sich herunterladen.
phone-file-share = Teilen oder sichern
