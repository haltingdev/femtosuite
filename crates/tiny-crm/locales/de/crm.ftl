# tiny-crm Texte — siehe en/crm.ftl für Konventionen. Gemeinsamer
# Rahmen (Skip-Link, Picker, Buttons, Enum-Labels) kommt aus tiny-uis
# suite.ftl; rohe Enum-Werte bleiben Englisch (CSS-Klassen,
# Formularwerte, API, Datenbank) — nur angezeigte Labels werden
# übersetzt (via tr.t_enum).

# Navigationsleiste
nav-contacts = Kontakte
nav-companies = Firmen
nav-deals = Deals
nav-tickets = Tickets

# Gemeinsame Feld-Labels und Tabellenspalten
field-name = Name
field-company = Firma
field-email = E-Mail
field-phone = Telefon
field-contact = Kontakt
field-status = Status
field-subject = Betreff
field-title = Titel
field-value = Wert
field-currency = Währung
field-stage = Phase
field-notes = Notizen
field-priority = Priorität
field-project = Projekt
field-task = Aufgabe
field-ordered = Bestellt
field-total = Gesamt
field-invoice = Rechnung
field-amount = Betrag
field-due = Fällig

# Allgemeiner Rahmen

# Dashboard
dashboard-title = Dashboard
dashboard-heading = Dashboard
dashboard-stat-contacts = Kontakte
dashboard-stat-companies = Firmen
dashboard-stat-deals = Deals
dashboard-stat-open-pipeline = Offene Pipeline
dashboard-stat-open-tickets = Offene Tickets
dashboard-stat-pending-tickets = Ausstehende Tickets
dashboard-recent-tickets = Letzte Tickets
dashboard-create-first = Leg das erste an

# Kontakte-Seite
contacts-title = Kontakte
contacts-heading = Kontakte
contacts-all = Alle Kontakte
contacts-empty = Noch keine Kontakte.
contact-add = Kontakt hinzufügen

# Kontakt-Detail
contact-back-all = alle Kontakte
contact-since = seit {$date}
contact-no-tickets = Keine Tickets für diesen Kontakt.
contact-linked-tasks = Verknüpfte Aufgaben
contact-source-projects = von tiny-projects
contact-no-linked = Keine verknüpften Aufgaben.
contact-buying-history = Kaufhistorie
contact-source-orders = von tiny-orders
contact-no-history = Noch keine Bestellungen oder Rechnungen.
contact-no-invoices = Noch keine Rechnungen.
contact-delete-confirm = Diesen Kontakt löschen?

# Firmen-Seite
companies-title = Firmen
companies-heading = Firmen
companies-all = Alle Firmen
companies-none-match = Keine Firma passt zu diesem Filter.
companies-empty = Noch keine Firmen.
company-add = Firma hinzufügen
company-delete-confirm = Diese Firma löschen?
company-back-all = alle Firmen
company-no-contacts = Noch keine Kontakte bei dieser Firma.
company-no-tickets = Keine Tickets von Kontakten dieser Firma.
company-no-deals = Keine Deals mit Kontakten dieser Firma.

# Deals-Seite
deals-title = Deals
deals-heading = Deals
deals-all = Alle Deals
deals-empty = Noch keine Deals.
deals-none-match = Kein Deal passt zu diesem Filter.
deal-add = Deal hinzufügen
deal-delete-confirm = Diesen Deal löschen?

# Tickets-Seite
tickets-title = Tickets
tickets-heading = Support-Tickets
tickets-all = Alle Tickets
tickets-empty = Noch keine Tickets.
tickets-none-match = Kein Ticket passt zu diesem Filter.
ticket-open = Ticket öffnen

# Ticket-Detail
ticket-back-all = alle Tickets
ticket-heading = Ticket #{$id}
ticket-opened = eröffnet {$date}
ticket-delete-confirm = Dieses Ticket löschen?
# $status ist der Statuswert (open, pending, closed), nicht die
# Beschriftung, damit der ganze Satz richtig geschrieben ist.
ticket-mark-status = { $status ->
    [open] Als offen markieren
    [pending] Als ausstehend markieren
   *[closed] Als geschlossen markieren
}
ticket-conversation = Verlauf
ticket-jump-reply = Antworten
ticket-jump-note = Notiz schreiben
ticket-reply-placeholder = Antwort an den Kunden schreiben
ticket-note-placeholder = Interne Notiz schreiben
ticket-send-reply = Antwort senden
message-delete-confirm = Diese Nachricht löschen?

# Formular-Überschriften und Auswahl-Optionen (in Rust mit tr gebaut)
contact-new-heading = Neuer Kontakt
contact-edit-heading = Kontakt #{$id} bearbeiten
company-new-heading = Neue Firma
company-edit-heading = Firma #{$id} bearbeiten
deal-new-heading = Neuer Deal
deal-edit-heading = Deal #{$id} bearbeiten
ticket-new-heading = Neues Ticket
ticket-edit-heading = Ticket #{$id} bearbeiten
option-no-contact = kein Kontakt
option-no-company = keine Firma

# Richtungs-Labels der Nachrichten (MessageView)
direction-customer = Kunde
direction-you = Du

# Validierungs-Fehlercodes (i18n-Plan Schritt 5; ftl-Schlüssel == Fehlercode).
# Gemeinsame Codes (name-required, title-required, email-invalid,
# status-invalid, amount-invalid) liegen in tiny-uis suite.ftl.
subject-required = Betreff darf nicht leer sein
body-required = Nachricht darf nicht leer sein
stage-invalid = Phase muss einer der folgenden Werte sein: { $allowed }
currency-invalid = Währung muss ein 3-buchstabiger ISO-4217-Code sein, z. B. EUR oder USD (erhalten: { $value })
ids-invalid = IDs müssen eine kommagetrennte Liste von Ganzzahlen sein, z. B. ?ids=1,2,3
emails-limit = Höchstens { $max } E-Mails pro Abfrage
linked-task-exactly-one = Genau eines von contact_id oder deal_id angeben
linked-task-required = contact_id oder deal_id angeben
direction-invalid = Richtung muss einer der folgenden Werte sein: { $allowed }

# Mail-Tickets (Plan email-tickets)
field-requester = Von
field-mailbox = Postfach
ticket-no-subject = (kein Betreff)
message-show-quoted = Zitierten Text anzeigen
message-download-raw = Original-Mail (.eml)
message-attachments-not-imported = { $count ->
    [one] 1 Anhang (noch nicht importiert)
   *[other] { $count } Anhänge (noch nicht importiert)
}
message-retry = Erneut senden
delivery-queued = In Warteschlange
delivery-sent = Gesendet
delivery-failed = Fehlgeschlagen
dev-mail-title = Eingehende Mail simulieren
dev-mail-into = In { $mailbox }
dev-mail-hint = Nur im Dev-Modus: Die Mail durchläuft dieselbe Verarbeitung wie abgerufene Mail (Filter, Zuordnung, Kontakte).
dev-mail-reply-to = Antwort auf
dev-mail-new-ticket = neue Mail (kein Ticket)
dev-mail-body = Text
dev-mail-submit = Mail zustellen

# Postfächer (Admin, Plan email-tickets Schritt 3)
nav-mailboxes = Postfächer
mailboxes-heading = Postfächer
mailboxes-intro = Mails an diese Adressen werden zu Tickets; Antworten aus einem Ticket gehen über dasselbe Postfach hinaus. Passwörter und Tokens werden verschlüsselt gespeichert und nie wieder angezeigt.
mailboxes-no-key = TINY_CRM_SECRET_KEY ist nicht gesetzt: Postfach-Passwörter und Tokens lassen sich erst speichern, wenn er gesetzt ist.
mailboxes-all = Alle Postfächer
mailboxes-intro-sending = Aus diesen Postfächern verschicken die Apps der Suite ihre Mails, zum Beispiel Rechnungen und Einladungen. Abgeholt wird aus ihnen nichts, solange deine Organisation keine Tickets benutzt. Passwörter und Tokens werden verschlüsselt gespeichert und nie wieder angezeigt.
mailboxes-empty-sending = Noch keine Postfächer. Lege eines an, damit die Apps der Suite daraus Mails verschicken können.
mailboxes-empty = Noch keine Postfächer. Lege eines an, damit eingehende Mails zu Tickets werden.
mailboxes-redirect-uri = OAuth-Weiterleitungs-URI für deine Google- oder Microsoft-App:
mailbox-add = Postfach hinzufügen
mailbox-edit-heading = { $name } bearbeiten
mailbox-edit-action = Postfach bearbeiten
mailbox-delete-action = Postfach löschen
mailbox-delete-confirm = Postfach { $name } löschen? Seine Tickets bleiben erhalten.
mailbox-enabled = aktiv
mailbox-disabled = inaktiv
mailbox-needs-reconnect = Anmeldung fehlgeschlagen
mailbox-daily-limit = Tageslimit erreicht
mailbox-daily-limit-reached = Dieses Postfach hat sein Tageslimit für eingehende Mails erreicht. Bis morgen (UTC) wird nichts mehr abgerufen; die Mails bleiben auf dem Server und kommen dann nach.
mailbox-connect = Verbinden
mailbox-reconnect = Neu verbinden
mailbox-test = Verbindung testen
mailbox-test-ok = OK
mailbox-test-messages = { $count ->
    [one] 1 Nachricht im Ordner
   *[other] { $count } Nachrichten im Ordner
}
mailbox-fetch-now = Jetzt abrufen
mailbox-no-server = Noch kein Server eingetragen
mailbox-oauth-account = angemeldet als { $account }
mailbox-oauth-not-connected = nicht verbunden
mailbox-last-polled = zuletzt abgerufen { $time }
mailbox-last-error = Letzter Fehler:
mailbox-saved = Postfach gespeichert.
mailbox-deleted = Postfach gelöscht.
mailbox-connected = Postfach verbunden.
mailbox-fetched = Abgerufen: { $created } neue Tickets, { $appended } Antworten, { $queued } warten im Eingang, { $dropped } übersprungen.
mailbox-name-placeholder = Support
field-mailbox-address = Adresse
field-mailbox-auth = Anmeldung
mailbox-auth-help = Bei Google oder Microsoft die Serverfelder leer lassen, dann gelten die Server des Anbieters.
mailbox-auth-password = Passwort (IMAP/SMTP)
mailbox-auth-oauth_google = Google (OAuth2)
mailbox-auth-oauth_microsoft = Microsoft 365 (OAuth2)
mailbox-oauth-legend = OAuth-App (nur Google oder Microsoft)
mailbox-oauth-help = Lege die App in deinem eigenen Google-Cloud- oder Entra-Mandanten an (siehe Einrichtungsanleitung) und trage diese Weiterleitungs-URI ein:
field-oauth-client-id = Client-ID
field-oauth-client-secret = Client-Secret
field-oauth-tenant = Mandant (Microsoft)
mailbox-imap-legend = Eingehend (IMAP)
mailbox-smtp-legend = Ausgehend (SMTP)
mailbox-step-basics = Postfach
mailbox-step-oauth = OAuth-App
mailbox-step-imap = Eingehend
mailbox-step-smtp = Ausgehend
mailbox-step-access = Zugriff
mailbox-step-access-sending = Benutzung
mailbox-hosts-oauth-help = Bei Google oder Microsoft kannst du diese Felder leer lassen, dann gelten die Server des Anbieters.
mailbox-hosts-help = Unverschlüsselt („keine“) ist nur für Server innerhalb des Stacks erlaubt (localhost, Compose-Dienstnamen), und diese brauchen den Schalter des Betreibers für interne Adressen (TINY_ALLOW_INTERNAL_HOSTS=1).
field-host = Server
field-port = Port
field-tls = Verschlüsselung
field-username = Benutzername
field-password = Passwort
field-folder = Ordner
field-after-import = Nach dem Import
field-move-folder = In Ordner verschieben
mailbox-tls-tls = TLS
mailbox-tls-starttls = STARTTLS
mailbox-tls-none = Keine (nur lokal)
mailbox-after-track = Liegen lassen
mailbox-after-move = In Ordner verschieben
mailbox-after-flag = Als gelesen markieren
mailbox-secret-keep = gespeichert (leer lassen zum Behalten)
mailbox-secret-none = nicht gesetzt
mailbox-smtp-same = wie bei IMAP
mailbox-smtp-clear = Wieder das IMAP-Passwort verwenden
mailbox-field-enabled = Mails aus diesem Postfach abrufen
mailbox-field-enabled-sending = Dieses Postfach benutzen
mailbox-field-auto-create = Kontakte für unbekannte Absender anlegen
mailbox-tickets-off = Der Bereich „Tickets“ ist ausgeschaltet. Bis ein Admin ihn wieder einschaltet, bleiben neue Mails beim Anbieter liegen.
mailbox-fetch-busy = Für dieses Postfach läuft bereits ein Abruf.
mailbox-fetch-failed = Abruf fehlgeschlagen; der Fehler steht beim Postfach.
mailbox-oauth-denied = Die Anmeldung wurde abgebrochen oder abgelehnt.
tickets-mailbox-filter = Postfach
tickets-mailbox-all = Alle
tickets-mailbox-none = Ohne Postfach
# Validierungscodes für Postfächer
mailbox-auth-invalid = Anmeldung muss eines davon sein: { $allowed }
mailbox-tls-invalid = Verschlüsselung muss eines davon sein: { $allowed }
mailbox-after-import-invalid = „Nach dem Import“ muss eines davon sein: { $allowed }
mailbox-port-invalid = Port muss eine Zahl von 1 bis 65535 sein (war { $value })
mailbox-folder-required = Ordner darf nicht leer sein
mailbox-move-folder-required = Gib den Ordner an, in den importierte Mails verschoben werden
mailbox-imap-host-required = Gib den IMAP-Server an
mailbox-smtp-host-required = Gib den SMTP-Server an
mailbox-user-required = Gib den Benutzernamen an
mailbox-host-invalid = Kein gültiger Servername: { $value }
mailbox-oauth-client-required = Trage zuerst Client-ID und Client-Secret ein
mailbox-plaintext-remote = Unverschlüsselt ist nur für lokale Server erlaubt, nicht für { $host }; wähle TLS oder STARTTLS
mailbox-host-internal = { $host } ist eine Adresse im eigenen Netz des Servers, und ein Postfach darf keine solche nutzen. Wer diese Installation betreibt, kann das erlauben (TINY_ALLOW_INTERNAL_HOSTS=1).
mailbox-filter-invalid = Der Postfach-Filter muss „none“ oder eine Postfach-ID sein (war { $value })
mailbox-secret-key-missing = TINY_CRM_SECRET_KEY ist nicht gesetzt, daher lassen sich Passwörter und Tokens nicht speichern
mailbox-address-taken = Ein anderes Postfach nutzt diese Adresse bereits
mailbox-not-oauth = Dieses Postfach nutzt kein OAuth2
mailbox-oauth-state-invalid = Der Anmeldelink ist abgelaufen oder wurde schon benutzt; starte neu
mailbox-oauth-failed = Der Anbieter hat die Anmeldung abgelehnt; prüfe Client-ID, Secret und Weiterleitungs-URI
# Antworten per E-Mail (Plan email-tickets Schritt 4)
ticket-add-note = Notiz hinzufügen
ticket-reply-sends = Sendet eine E-Mail an { $email } über { $mailbox }.
ticket-reply-no-recipient = Für dieses Ticket gibt es keine E-Mail-Adresse: Die Antwort wird als Notiz gespeichert.
ticket-reply-note = Dieses Ticket hat kein Postfach: Die Antwort wird als Notiz gespeichert, es wird keine E-Mail gesendet.
mailbox-field-append-sent = Gesendete Antworten in den Ordner „Gesendet“ kopieren
field-sent-folder = Ordner für Gesendetes
delivery-error-interrupted = Das Senden wurde unterbrochen, und die Mail ist vielleicht trotzdem rausgegangen. Frag beim Empfänger nach, bevor du sie noch einmal sendest.
delivery-error-mailbox-deleted = Das Postfach wurde gelöscht.
delivery-error-no-smtp = Für dieses Postfach ist kein SMTP-Server eingetragen.
message-delivery-attempts = { $count ->
    [one] 1 Versuch
   *[other] { $count } Versuche
}
# Postfach-Zugriff (Plan email-tickets Schritt 5)
mailbox-access-legend = Wer die Tickets sieht
field-mailbox-visibility = Sichtbar für
mailbox-visibility-everyone = Alle
mailbox-visibility-members = Nur ausgewählte Gruppen
mailbox-visibility-help = Admins sehen immer alle Tickets. Mit „Nur ausgewählte Gruppen“ sehen nur Mitglieder der unten angehakten Gruppen die Tickets dieses Postfachs.
field-mailbox-groups = Gruppen
mailbox-groups-none = Es gibt noch keine Gruppen. Admins legen sie in der Benutzerverwaltung an.
mailbox-groups-no-directory = Die Gruppenliste von tiny-auth ist nicht verfügbar (Anmeldung aus oder nicht erreichbar), deshalb lassen sich gerade keine Gruppen wählen.
mailbox-legacy-members = Nutzt noch die alte Mitgliederliste: { $names }. Wandle sie in der Postfachliste in eine Gruppe um.
mailbox-legacy-notice = { $count ->
    [one] Ein Postfach nutzt noch die alte Mitgliederliste pro Person. Beim Umwandeln wird daraus eine Gruppe mit denselben Personen.
   *[other] { $count } Postfächer nutzen noch die alte Mitgliederliste pro Person. Beim Umwandeln wird aus jeder Liste eine Gruppe mit denselben Personen.
}
mailbox-convert = In Gruppen umwandeln
mailbox-convert-admins-only = Ein Admin kann sie umwandeln.
mailbox-converted = { $count ->
    [one] Ein Postfach in eine Gruppe umgewandelt.
   *[other] { $count } Postfächer in Gruppen umgewandelt.
}
mailbox-convert-not-admin = Nur Admins können Gruppen anlegen, deshalb wurden die Mitgliederlisten nicht umgewandelt.
mailbox-convert-failed = Umwandeln fehlgeschlagen: tiny-auth ist nicht erreichbar. Für die übrigen Postfächer hat sich nichts geändert; versuch es noch einmal.
mailbox-visibility-invalid = „Sichtbar für“ muss eines davon sein: { $allowed }
mailbox-delete-restricted = Dieses Postfach ist auf Mitglieder beschränkt und hat noch Tickets. Beim Löschen würden sie für alle sichtbar: Stelle es zuerst auf „Alle“ oder deaktiviere es stattdessen.
mailbox-members-only = nur Gruppen

# Rechnungsdaten (ADR 40)
billing-heading = Rechnungsdaten
billing-intro = Was Rechnungen aus tiny-orders über diesen Kunden brauchen.
billing-name = Name auf Rechnungen
billing-street = Straße und Hausnummer
billing-postcode = PLZ
billing-city = Ort
billing-country = Land (z. B. DE)
billing-vat-id = USt-IdNr.
billing-email = E-Mail für Rechnungen
billing-terms = Zahlungsziel (Tage)
billing-reference = Käuferreferenz
billing-reference-help = Bei öffentlichen Auftraggebern die Leitweg-ID, sonst deren Bestell- oder Kostenstellenreferenz.
billing-field-too-long = Ein Feld der Rechnungsdaten darf höchstens { $max } Zeichen haben.
country-invalid = Das Land muss ein Code aus zwei Buchstaben sein, z. B. DE.
vat-id-invalid = Die USt-IdNr. beginnt mit dem Ländercode, z. B. DE123456789.
invoice-email-invalid = Die E-Mail für Rechnungen ist keine gültige Adresse.
payment-terms-invalid = Das Zahlungsziel ist eine Zahl von 0 bis { $max } Tagen.

# Mail für andere Apps (ADR 43)
send-recipient-required = Eine Mail braucht mindestens einen Empfänger.
send-too-many-recipients = Eine Mail kann an höchstens { $max } Adressen gehen.
send-subject-invalid = Der Betreff darf nicht leer sein und höchstens { $max } Zeichen haben.
send-body-too-long = Der Text darf höchstens { $max } Zeichen haben.
send-attachments-too-large = Zu viele oder zu große Anhänge.
send-attachment-name-invalid = Ein Anhang braucht einen einfachen Dateinamen.

# Slash-Befehle in der Suchleiste (ADR 48)
command-contact-new = Neuer Kontakt
command-contact-new-keywords = Kontakt, Kontakt anlegen, Person
command-company-new = Neue Firma
command-company-new-keywords = Firma, Firma anlegen, Organisation, Unternehmen
command-deal-new = Neuer Deal
command-deal-new-keywords = Deal, Deal anlegen, Verkaufschance
command-ticket-new = Neues Ticket
command-ticket-new-keywords = Ticket, Ticket anlegen, Anfrage

# Felder zum Sortieren und Entscheiden (Plan crm-fields.md)
field-category = Kategorie
field-tags = Schlagwörter
field-primary-contact = Hauptkontakt
option-no-category = Keine Kategorie
option-no-primary-contact = Kein Hauptkontakt
primary-contact-none-yet = Lege zuerst Kontakte für diese Firma an.
tags-help = Schlagwörter mit Kommas trennen.
tags-in-use = Schon vergeben: { $tags }
tag-filtered = Nur Einträge mit dem Schlagwort „{ $tag }“
button-filter = Filtern
button-clear-filter = Alle zeigen
tickets-filter = Tickets filtern
tickets-category-any = Jede Kategorie
tickets-tag-any = Jedes Schlagwort
tickets-priority-any = Jede Priorität
tickets-sort = Reihenfolge
tickets-sort-newest = Neueste zuerst
tickets-sort-priority = Nach Priorität, dringend zuerst
sort-invalid = Sortierung muss einer der folgenden Werte sein: { $allowed }
ticket-history = Änderungen
ticket-event-someone = Jemand
ticket-event-from-inbox = aus dem Eingang
ticket-event-by-mail = per E-Mail
table-when = Wann
table-who = Wer
table-field = Feld
table-change = Änderung
table-tickets = Tickets
table-uses = Verwendet
nav-settings = Einstellungen
settings-title = Einstellungen
settings-heading = Einstellungen
settings-more = Weitere Einstellungen
settings-mailboxes-help-sending = Das sind die E-Mail-Konten, aus denen die Apps der Suite ihre Mails verschicken.
settings-mailboxes-help = Das sind die E-Mail-Konten, über die Tickets eingehen und Antworten hinausgehen.
settings-read-only = Du kannst diese Listen ansehen; ändern darf sie, wer Kategorien und Schlagwörter verwalten darf.
settings-categories = Ticket-Kategorien
settings-categories-help = Ein Ticket hat höchstens eine Kategorie. Die Reihenfolge hier ist die Reihenfolge in der Auswahl.
settings-categories-empty = Es gibt noch keine Kategorien.
settings-company-tags = Schlagwörter für Firmen
settings-contact-tags = Schlagwörter für Kontakte
settings-ticket-tags = Schlagwörter für Tickets
settings-deal-tags = Schlagwörter für Deals
settings-tags-empty = Noch keine Schlagwörter. Sie entstehen, wenn jemand einen Eintrag verschlagwortet.
category-add = Kategorie hinzufügen
category-new-heading = Neue Kategorie
category-edit-heading = Kategorie „{ $name }“ bearbeiten
category-name-taken = Eine Kategorie mit diesem Namen gibt es schon.
category-archived = archiviert
category-archive = Archiviert
category-archive-help = Archivierte Kategorien lassen sich nicht mehr auswählen; Tickets behalten sie.
category-move-up = „{ $name }“ nach oben
category-move-down = „{ $name }“ nach unten
tag-edit-heading = Schlagwort „{ $name }“ bearbeiten
tag-rename = Umbenennen
tag-name-taken = Ein Schlagwort mit diesem Namen gibt es schon. Führe die beiden stattdessen zusammen.
tag-merge-into = Zusammenführen mit
tag-merge = Zusammenführen
tag-merge-help = Jeder Eintrag mit diesem Schlagwort bekommt das andere; dieses wird danach gelöscht.
tag-merge-confirm = Die beiden Schlagwörter zusammenführen? Das lässt sich nicht rückgängig machen.
tag-merge-none = Es gibt kein anderes Schlagwort zum Zusammenführen.
tag-merge-invalid = Schlagwörter lassen sich nur mit einem anderen derselben Art zusammenführen.
tag-delete-confirm = { $uses ->
    [one] Dieses Schlagwort löschen? Es wird von { $uses } Eintrag entfernt.
   *[other] Dieses Schlagwort löschen? Es wird von { $uses } Einträgen entfernt.
}

## Eingang zur Vorsortierung (Plan mail-triage.md)
nav-inbox = Eingang
inbox-nav-count = { $count ->
    [one] { $count } Mail wartet
   *[other] { $count } Mails warten
}
inbox-title = Eingang
inbox-heading = Eingang
inbox-intro = Neue Mail aus geteilten Postfächern wartet hier, bis jemand entscheidet, ob sie ein Ticket ist und ob der Absender ein Kontakt wird. Antworten auf Tickets gehen direkt in ihr Ticket.
inbox-waiting = Wartend
inbox-decided = Entschieden
inbox-view-filter = Anzeigen
inbox-no-mailboxes = Kein Postfach, das du sehen kannst, sortiert neue Mails hier vor. Schalte die Vorsortierung in den Einstellungen eines Postfachs ein.
inbox-empty = Nichts wartet. Neue Mail erscheint hier.
inbox-decided-empty = Noch nichts entschieden.
inbox-from = Von
inbox-received = Eingegangen
inbox-decision = Entscheidung
inbox-known-contact = Kontakt
inbox-known-contact-named = Kontakt: { $name }
inbox-follow-ups = { $count ->
    [one] +{ $count } Mail
   *[other] +{ $count } Mails
}
inbox-decide = Entscheiden
inbox-reason-for = Grund für „{ $subject }“
inbox-dismiss = Kein Ticket
inbox-dismiss-named = „{ $subject }“ ist kein Ticket
inbox-undo = Rückgängig
inbox-undo-named = „{ $subject }“ zurück in den Eingang legen
inbox-to = An
inbox-cc = Cc
inbox-attachments = { $count ->
    [one] { $count } Anhang
   *[other] { $count } Anhänge
}
inbox-accept-heading = Das ist ein Ticket
inbox-target = Ticket
inbox-target-new = Neues Ticket eröffnen
inbox-target-existing = Zu einem bestehenden Ticket hinzufügen
inbox-ticket-number = Ticketnummer
inbox-ticket-number-help = Nur beim Hinzufügen zu einem bestehenden Ticket. Ein geschlossenes Ticket wird wieder geöffnet.
inbox-contact = Absender
inbox-contact-known = Mit { $name } verknüpfen
inbox-contact-create = Kontakt anlegen
inbox-contact-link = Mit diesem Kontakt verknüpfen:
inbox-contact-none = Kein Kontakt
inbox-contact-pick = Zu verknüpfender Kontakt
inbox-pick-contact = — auswählen —
inbox-accept = Als Ticket übernehmen
inbox-dismiss-heading = Kein Ticket
inbox-reason = Grund
inbox-reason-marketing = Werbung
inbox-reason-newsletter = Newsletter
inbox-reason-spam = Spam
inbox-reason-other = Sonstiges
inbox-dismiss-keep-contact = Absender trotzdem als Kontakt behalten
inbox-dismiss-help = Aussortierte Mail lässt sich 90 Tage lang zurückholen. Danach wird ihr Text entfernt; die Entscheidung bleibt.
inbox-decision-ticket = Ticket #{ $id } eröffnet
inbox-decision-joined = Zu Ticket #{ $id } hinzugefügt
inbox-decision-dismissed = Kein Ticket: { $reason }
inbox-contact-created = Kontakt #{ $id } wurde angelegt.
inbox-contact-linked = Mit Kontakt #{ $id } verknüpft.
inbox-stripped = Der Text wurde nach 90 Tagen entfernt.
inbox-already-decided = Über diese Mail hat bereits jemand entschieden.
inbox-decided-by-rule = Beim Eingang aussortiert: Absender ist blockiert
inbox-block = { $email } blockieren
inbox-block-help = Künftige Mail von dieser Adresse an dieses Postfach wird beim Eingang aussortiert. Antworten auf Tickets kommen weiter an. Die Blockierung lässt sich jederzeit aufheben.
inbox-blocked = Blockierte Absender
inbox-blocked-help = Mail von diesen Adressen wird beim Eingang im Postfach aussortiert. Sie steht unter „Entschieden“ und lässt sich 90 Tage lang zurückholen.
inbox-blocked-empty = Kein Absender ist blockiert. Blockieren geht beim Entscheiden, dass eine Mail kein Ticket ist.
inbox-blocked-address = Adresse
inbox-blocked-by = Blockiert von
inbox-sender-blocked = Blockierter Absender
inbox-sender-blocked-note = Mail von { $email } an dieses Postfach wird beim Eingang aussortiert.
inbox-unblock = Blockierung aufheben
inbox-unblock-named = Blockierung von { $email } aufheben
inbox-bulk = Über mehrere Mails entscheiden
inbox-bulk-all = Alle auswählen
inbox-bulk-ticked = Ausgewählte Mails:
inbox-bulk-pick = „{ $subject }“ auswählen
inbox-bulk-accept = Als Tickets übernehmen
inbox-bulk-dismiss = Keine Tickets
inbox-bulk-block = Absender blockieren
inbox-bulk-none = Zuerst mindestens eine Mail auswählen.
inbox-bulk-accepted = { $count ->
    [one] { $count } Ticket eröffnet.
   *[other] { $count } Tickets eröffnet.
}
inbox-bulk-dismissed = { $count ->
    [one] { $count } Mail aussortiert.
   *[other] { $count } Mails aussortiert.
}
inbox-bulk-skipped = { $count ->
    [one] { $count } wurde übersprungen, weil sie schon entschieden war.
   *[other] { $count } wurden übersprungen, weil sie schon entschieden waren.
}
mailbox-field-triage = Neue Mail zuerst vorsortieren
mailbox-triage-help = Neue Mail, die kein Ticket beantwortet, kann im Eingang warten, bis jemand entscheidet, ob sie ein Ticket ist.
mailbox-triage-off = Aus: jede neue Mail eröffnet ein Ticket
mailbox-triage-unknown_senders = Unbekannte Absender: Mail von Personen, die kein Kontakt sind, wartet im Eingang
mailbox-triage-all = Alle: jede neue Mail wartet im Eingang

# Kontakt-Import aus CSV
import-button = Importieren
import-title = Kontakte importieren
import-heading = Kontakte und Firmen importieren
import-intro = Lade eine CSV-Datei hoch, zum Beispiel aus Excel, Outlook oder Google Kontakte gespeichert. Danach wählst du, was jede Spalte wird, und siehst eine Vorschau; gespeichert wird erst, wenn du bestätigst.
import-formats = Getrennt durch Komma, Semikolon oder Tab; UTF-8, UTF-16 oder Windows-Kodierung. Höchstens { $max } MB. Eine Zeile mit Firma, aber ohne Person legt nur die Firma an.
import-file = CSV-Datei
import-read = Datei lesen
import-no-file = Wähle zuerst eine Datei.
import-too-large = Die Datei ist größer als { $max } MB.
import-no-rows = Die Datei hat unter der Kopfzeile keine Zeilen.
import-too-many-rows = Die Datei hat mehr als { $max } Zeilen. Teile sie und importiere die Teile nacheinander.
import-file-note = Gelesen als { $encoding }, getrennt durch { $delimiter }: { $rows } Zeilen.
import-other-file = andere Datei wählen
import-map-heading = Spalten
import-map-hint = Prüfe, was jede Spalte wird. Spalten auf „ignorieren“ werden nicht importiert. Dubletten werden an der E-Mail erkannt.
import-delimiter = Trennzeichen
import-delimiter-comma = Komma
import-delimiter-semicolon = Semikolon
import-delimiter-tab = Tab
import-column = Spalte
import-column-unnamed = Spalte { $n }
import-sample = Erster Wert
import-becomes = Wird zu
import-field-ignore = ignorieren
import-field-name = Name
import-field-first-name = Vorname
import-field-last-name = Nachname
import-field-email = E-Mail
import-field-phone = Telefon
import-field-company = Firma
import-field-notes = Notizen
import-field-tags = Schlagwörter
import-field-twice = Zwei Spalten stehen auf „{ $field }“. Wähle eine.
import-name-unmapped = Stelle eine Spalte auf Name (oder Vorname, Nachname oder Firma).
import-update-preview = Vorschau aktualisieren
import-preview-heading = Vorschau
import-counts = Neue Kontakte: { $contacts } · neue Firmen: { $companies } · übersprungene Zeilen: { $skipped }
import-preview-more = { $count ->
    [one] und 1 weitere Zeile
   *[other] und { $count } weitere Zeilen
}
import-skipped-heading = Übersprungene Zeilen
import-skipped-more = { $count ->
    [one] und 1 weitere übersprungene Zeile
   *[other] und { $count } weitere übersprungene Zeilen
}
import-run = { $count ->
    [one] 1 Kontakt importieren
   *[other] { $count } Kontakte importieren
}
import-row = Zeile
import-result = Ergebnis
import-open-contact = öffnen
import-status-new = neu
import-status-company-only = nur Firma
import-skip-no-name = kein Name
import-skip-exists = { $email } ist schon im CRM ({ $name })
import-skip-repeated = { $email } steht schon in Zeile { $row }
import-done-heading = Import fertig
import-done-counts = Hinzugefügte Kontakte: { $contacts } · hinzugefügte Firmen: { $companies } · übersprungene Zeilen: { $skipped }
import-to-contacts = Zu den Kontakten
import-to-companies = Zu den Firmen

# Meeting-Links (Plan integrations.md)
meeting-call = Anrufen
meeting-call-hint = Öffnet deinen Meeting-Link in einem neuen Tab
meeting-set-up = Meeting-Link einrichten
meeting-send = Meeting-Link senden
meeting-send-now = Senden
meeting-sent = Der Meeting-Link ist verschickt.
meeting-to = An
meeting-from = Von
meeting-text = Text
meeting-no-email = Dieser Kontakt hat keine E-Mail-Adresse.
meeting-no-mailbox = Es gibt kein Postfach, über das du senden kannst. Eine Person mit dem Recht, Postfächer zu verwalten, kann eines einrichten.
meeting-mailbox-gone = Über dieses Postfach kannst du gerade nicht senden. Wähle ein anderes.
meeting-send-failed = Die Mail ging nicht raus: { $error }
meeting-mail-subject = Link für unser Gespräch
meeting-mail-greeting = Hallo { $name },
meeting-mail-text = über diesen Link erreichst du mich zu unserem Gespräch:
meeting-mail-closing = Viele Grüße

# Marketing consent (plan integrations.md, step 2)
consent-heading = Werbe-Einwilligung
consent-unknown = unbekannt
consent-agreed = zugestimmt
consent-unsubscribed = abgemeldet
consent-none = Nichts erfasst. Dieser Kontakt bekommt keine Werbung.
consent-change = Ändern
consent-applies-to = Gilt für alle Kontakte mit der Adresse { $email }.
consent-was-unsubscribed = Diese Person hat sich abgemeldet. Setze „zugestimmt“ nur, wenn sie erneut zugestimmt hat, und gib an, wo.
consent-source = Herkunft
consent-source-hint = Womit du die Einwilligung zeigen kannst, zum Beispiel „Messeformular, Mai 2026“. Pflicht bei „zugestimmt“.
consent-date = Zugestimmt oder abgemeldet am
consent-date-hint = Leer lassen, wenn du den Tag nicht kennst.
consent-entered = Erfasst
consent-save = Speichern
consent-saved = Die Werbe-Einwilligung ist gespeichert.
consent-via-import = per Import
consent-via-address = gleiche Adresse
consent-filter-all = Werbe-Einwilligung: alle
contacts-filter = Kontakte filtern
contacts-none-match = Kein Kontakt passt zu diesem Filter.
consent-status-invalid = Die Werbe-Einwilligung muss einer der folgenden Werte sein: { $allowed }
consent-source-required = „Zugestimmt“ braucht eine Herkunft: Wo hat die Person zugestimmt?
consent-source-too-long = Die Herkunft darf höchstens { $max } Zeichen haben.
consent-date-invalid = „{ $value }“ ist kein Datum (JJJJ-MM-TT).
consent-date-future = Das Datum darf nicht in der Zukunft liegen.
consent-email-required = Dieser Kontakt hat keine E-Mail-Adresse. Dafür kann es noch keine Einwilligung geben.
consent-unsubscribe-stays = Diese Person hat sich abgemeldet. Das lässt sich nicht auf „unbekannt“ zurücksetzen.
consent-person-required = Diese Person hat sich abgemeldet. Eine neue Einwilligung kann nur eine angemeldete Person erfassen.
import-field-consent = Werbe-Einwilligung
import-consent-intro = Kein Kontakt gilt als zugestimmt, wenn du es hier nicht angibst: Stelle eine Spalte auf „Werbe-Einwilligung“, oder setze den Haken, wenn alle in der Datei zugestimmt haben. Wer schon im CRM ist, wird nur geändert, wenn die Person laut Datei abgemeldet ist.
import-consent-all = Alle in dieser Datei haben Werbung zugestimmt
import-consent-source-hint = Wo diese Personen zugestimmt haben. Pflicht, sobald jemand als zugestimmt gilt.
import-consent-both = Stelle entweder eine Spalte auf „Werbe-Einwilligung“ oder setze den Haken „Alle in dieser Datei haben Werbung zugestimmt“, nicht beides.
import-consent-counts = Werbe-Einwilligung: { $agreed } zugestimmt · { $unsubscribed } abgemeldet · { $existing } vorhandene Kontakte werden abgemeldet
import-consent-done = Werbe-Einwilligung: { $agreed } zugestimmt · { $unsubscribed } abgemeldet · { $existing } vorhandene Kontakte abgemeldet
import-consent-unread = Nicht verstanden, deshalb unbekannt: { $values }
import-consent-date = Zugestimmt am
import-run-other = Importieren

# Brevo-Einrichtung (Plan integrations.md, Schritt 3)
settings-brevo-help = Hier wählst du, welche Kontakte für deinen Newsletter an Brevo übertragen werden.
brevo-title = Brevo
brevo-intro = Kontakte, die Werbung zugestimmt haben, kommen auf eine Liste in deinem Brevo-Konto. Du wählst Liste und Felder und siehst vor dem Bestätigen, wer übertragen würde.
brevo-off = Brevo ist für das CRM nicht eingeschaltet. Wenn es gerade erst eingeschaltet wurde, dauert es bis zu einer Minute, bis es hier ankommt.
brevo-step-key = Schritt 1 von 3: Konto verbinden
brevo-step-list = Schritt 2 von 3: Liste und Felder
brevo-step-preview = Schritt 3 von 3: Vorschau
brevo-key = API-Schlüssel
brevo-key-new = Neuer Schlüssel
brevo-key-open = „SMTP & API“ in Brevo öffnen
brevo-key-generate = Erzeuge unter „API keys“ einen neuen Schlüssel, zum Beispiel mit dem Namen „Tiny CRM“. Brevo zeigt ihn nur einmal.
brevo-key-paste = Füge ihn hier ein.
brevo-key-hint = Wird verschlüsselt gespeichert und nie wieder angezeigt. Wenn dein Brevo-Konto unbekannte IP-Adressen sperrt, gib dort zuerst die Adresse dieses Servers frei (in Brevo unter deinem Namen, „Security“, „Authorized IPs“).
brevo-key-check = Prüfen und speichern
brevo-key-saved = Der neue Schlüssel funktioniert und ist gespeichert.
brevo-key-change = Schlüssel ändern
brevo-key-change-hint = Verbunden mit { $account }. Mit einem Schlüssel für dasselbe Konto bleiben Liste und Felder. Bei einem anderen Konto wählst du sie neu.
brevo-connected-to = Verbunden mit { $account }
brevo-setup = Einrichtung
brevo-state-confirmed = bestätigt
brevo-state-open = nicht abgeschlossen
brevo-open-list = Der Schlüssel funktioniert. Wähle als Nächstes die Liste und die Felder.
brevo-open-preview = Prüfe die Vorschau und bestätige sie. Vorher wird nichts übertragen.
brevo-confirmed-note = Bestätigt am { $at } von { $by }.
brevo-confirmed-notice = Die Einrichtung ist bestätigt. Der Abgleich beginnt.
brevo-account = Konto
brevo-list = Liste
brevo-list-label = Kontakte kommen auf diese Liste
brevo-list-choose = Liste wählen
brevo-list-hint = Listen legst du in Brevo an. Eine eigene Liste für Kontakte aus dem CRM hält sie von anderen getrennt. Wählst du später eine andere Liste, zieht das CRM seine Kontakte dorthin um.
brevo-list-change = Liste und Felder ändern
brevo-no-lists = Dieses Brevo-Konto hat noch keine Liste. Lege in Brevo eine an und lade diese Seite dann neu.
brevo-fields = Felder
brevo-fields-hint = Die E-Mail-Adresse geht immer mit. Wähle, was Brevo sonst bekommt; Notizen, Tickets und Deals verlassen das CRM nie. Zur Wahl stehen nur Text-Attribute aus deinem Brevo-Konto.
brevo-field-first_name = Vorname (erstes Wort des Namens)
brevo-field-last_name = Nachname (Rest des Namens)
brevo-field-name = Ganzer Name
brevo-field-company = Firma
brevo-field-phone = Telefon
brevo-field-not-sent = nicht übertragen
brevo-column-field = Im CRM
brevo-column-attribute = Attribut in Brevo
brevo-to-preview = Speichern und Vorschau
brevo-continue = Liste und Felder wählen
brevo-retry = Erneut versuchen
brevo-preview-show = Vorschau zeigen
brevo-preview-sent = Würden auf „{ $list }“ kommen
brevo-preview-none = Noch niemand: Kein Kontakt mit E-Mail-Adresse hat Werbung zugestimmt. Du kannst die Einrichtung trotzdem bestätigen.
brevo-preview-skipped = Nicht übertragen
brevo-preview-changed = Die Einrichtung wurde inzwischen geändert. Bitte prüfe die Vorschau noch einmal.
brevo-more = und { $count } weitere
brevo-column-reason = Grund
brevo-column-count = Kontakte
brevo-column-contacts = Wer
brevo-skip-no-consent = Keine Werbe-Einwilligung erfasst
brevo-skip-unsubscribed = Abgemeldet
brevo-skip-no-email = Keine E-Mail-Adresse
brevo-skip-invalid-email = E-Mail-Adresse ist ungültig
brevo-skip-same-address = Gleiche Adresse wie ein älterer Kontakt, geht nur einmal raus
brevo-confirm-heading = Bestätigen
brevo-confirm-hint = Du bestätigst Liste, Felder und Regel: nur Kontakte, die Werbung zugestimmt haben. Das gilt auch für Kontakte, die später zustimmen. Wer sich in Brevo abgemeldet hat, bleibt abgemeldet; das ist hier nicht mitgezählt.
brevo-confirm = Bestätigen und Abgleich starten
brevo-already-confirmed = Diese Einrichtung ist bestätigt. Wenn du Liste oder Felder änderst, bestätigst du sie neu.
brevo-disconnect = Verbindung trennen
brevo-disconnect-hint = Entfernt Schlüssel und Einrichtung aus dem CRM und beendet den Abgleich. Kontakte, die schon in Brevo sind, bleiben dort, und Abmeldungen kommen nicht mehr im CRM an. Lösche den Schlüssel auch in Brevo.
brevo-disconnect-confirm = Verbindung zu Brevo trennen und den Schlüssel vergessen?
brevo-error-key-empty = Gib den API-Schlüssel ein.
brevo-error-key-smtp = Das ist ein SMTP-Schlüssel. Das CRM braucht einen aus dem Tab „API keys“.
brevo-error-key = Brevo akzeptiert diesen Schlüssel nicht. Prüfe, ob er vollständig ist und noch existiert und ob dein Brevo-Konto unbekannte IP-Adressen sperrt.
brevo-error-ip = Dein Brevo-Konto sperrt die Adresse { $ip }. Gib sie in Brevo unter deinem Namen, „Security“, „Authorized IPs“ frei und versuche es dann erneut.
brevo-error-ip-unnamed = Dein Brevo-Konto sperrt die Adresse dieses Servers. Gib sie in Brevo unter deinem Namen, „Security“, „Authorized IPs“ frei und versuche es dann erneut.
brevo-error-permission = Dieser Schlüssel darf das in Brevo nicht.
brevo-error-activation = Dein Brevo-Konto ist noch nicht freigeschaltet oder hat kein Guthaben. Prüfe das in Brevo.
brevo-error-rate = Brevo hat gerade zu viele Anfragen bekommen. Versuche es später erneut.
brevo-error-unreachable = Brevo ist gerade nicht erreichbar. Versuche es später erneut.
brevo-error-unexpected = Brevo hat unerwartet geantwortet (Status { $status }). Versuche es später erneut.
brevo-error-secret-key = TINY_CRM_SECRET_KEY ist auf dem Server nicht gesetzt, daher lässt sich der Schlüssel nicht speichern.
brevo-error-undecryptable = Der gespeicherte Schlüssel ist nicht mehr lesbar. Gib ihn neu ein.
brevo-error-list = Wähle eine Liste.
brevo-error-attribute-twice = Zwei Felder gehen in { $attribute }. Wähle für eines ein anderes Attribut.
brevo-error-attribute-gone = Das Attribut { $attribute } gibt es in Brevo nicht mehr. Wähle ein anderes.
brevo-error-changed = Jemand hat die Einrichtung inzwischen geändert. Prüfe deine Auswahl und speichere noch einmal.
brevo-skip-blocked-in-brevo = Im CRM zugestimmt, aber in Brevo abgemeldet oder gesperrt
brevo-sync = Abgleich
brevo-sync-about = Läuft alle 10 Minuten: Zuerst übernimmt er Abmeldungen aus Brevo, dann überträgt er Änderungen. Wer sich abmeldet, gelöscht wird oder nicht mehr zustimmt, kommt von der Liste; der Kontakt selbst bleibt in Brevo.
brevo-sync-attention = braucht Aufmerksamkeit
brevo-sync-running = läuft
brevo-sync-paused = Der Abgleich ist angehalten. Behebe das Problem und wähle dann „Jetzt abgleichen“.
brevo-sync-on-list = Übertragen
brevo-sync-on-list-count = { $done } von { $total }
brevo-sync-last = Letzter vollständiger Lauf
brevo-sync-never = noch keiner
brevo-sync-next = Nächster Lauf
brevo-sync-blocked = In Brevo gesperrt
brevo-sync-blocked-hint = haben im CRM erneut zugestimmt, sind in Brevo aber noch gesperrt. Das CRM hebt das nie auf; wenn die Person wirklich wieder Post möchte, ändere es in Brevo.
brevo-sync-refused = Von Brevo abgelehnt
brevo-sync-refused-hint = Neuer Versuch, sobald sich der Kontakt ändert, sonst nach einem Tag.
brevo-sync-now = Jetzt abgleichen
brevo-sync-requested = Der Abgleich beginnt gleich.
brevo-problem-rate = Brevo hat zu viele Anfragen bekommen. Der Abgleich macht später von selbst weiter.
brevo-problem-unreachable = Brevo war beim letzten Lauf nicht erreichbar. Der Abgleich versucht es von selbst erneut.
brevo-problem-unexpected = Brevo hat unerwartet geantwortet (Status { $status }). Der Abgleich versucht es von selbst erneut.
brevo-problem-secret-key = TINY_CRM_SECRET_KEY ist auf dem Server nicht gesetzt, daher lässt sich der gespeicherte Schlüssel nicht lesen.
brevo-problem-list-gone = Die Liste gibt es in Brevo nicht mehr. Wähle eine andere.
brevo-problem-attribute-gone = Das Attribut { $attribute } gibt es in Brevo nicht mehr. Wähle die Felder neu.
brevo-problem-refusals = Brevo hat mehrere Kontakte nacheinander abgelehnt, zuletzt mit: { $message }. Der Abgleich versucht es von selbst erneut.
brevo-problem-other = Der letzte Lauf ist fehlgeschlagen. Der Abgleich versucht es von selbst erneut.
consent-via-brevo = aus Brevo

# A deal's quotes (tiny-orders, ADR 64)
deal-quotes = Angebote
deal-quotes-empty = Zu diesem Deal gibt es noch kein Angebot.
deal-quote = Angebot
deal-quote-new = Neues Angebot
deal-quote-amount = Betrag
quote-status-draft = Entwurf
quote-status-open = Offen
quote-status-expired = Abgelaufen
quote-status-accepted = Angenommen
quote-status-declined = Abgelehnt
