# tiny-auth Texte — siehe en/auth.ftl. Gemeinsamer Rahmen (Skip-Link,
# Picker, Sprachumschalter, Buttons, Enum-Labels) kommt aus tiny-uis
# suite.ftl.

# Gemeinsame Feld-Labels
field-email = E-Mail
field-name = Name

# Login-Seite
login-title = Anmelden
login-heading = Anmelden
login-submit = Anmeldelink per E-Mail senden
login-sent-notice = Wenn diese E-Mail ein Konto hat, ist ein Link zum Anmelden unterwegs.
login-code-intro = Der Link in der E-Mail an { $email } meldet dich an. Oder gib den Code daraus hier ein.
login-other-email = Andere Adresse verwenden
login-code-label = 6-stelliger Code
login-code-hint = Unter macOS und iOS kann dieser Code automatisch aus der E-Mail übernommen werden.
login-code-submit = Mit Code anmelden

# Dev-Modus-Mailanzeige (Login + Admin)
dev-notice = Dev-Modus — kein SMTP konfiguriert, E-Mail wird hier angezeigt:
dev-code-label = Code:

# Redeem-Seite (Magic-Link-Landingpage)
redeem-continue = Weiter zur Anmeldung in deinem Workspace.
redeem-submit = Anmelden

# Admin-Seite
admin-title = Admin
admin-users = Benutzer
admin-sign-out = Abmelden
admin-signed-in-as = Angemeldet als {$email}
admin-invite-teammate = Teammitglied einladen
admin-invite-heading = Teammitglied einladen
admin-invite-hint = Sie erhalten eine E-Mail mit Link und Code, um ihr Konto zu erstellen. Konten gibt es nur auf Einladung.
admin-optional = (optional)
admin-invite-submit = Einladung senden
admin-invite-role = Rolle
admin-invite-role-hint = Ein Gast sieht nur, was für seine Gruppen freigegeben ist.
admin-table-role = Rolle
admin-sign-out-everywhere = Überall abmelden
admin-sign-out-everywhere-confirm = { $email } überall abmelden? Alle Sitzungen enden, und die verbundenen Geräte müssen danach neu eingerichtet werden.
admin-sign-out-everywhere-title = Alle Sitzungen dieses Benutzers beenden und seine Geräte entfernen
admin-remove-user = Benutzer entfernen
admin-remove-user-aria = {$email} entfernen
admin-remove-confirm = {$email} entfernen? Der Zugriff auf alle Apps geht verloren.
admin-invite-sent = Einladung an {$email} gesendet.
admin-invite-dev-notice = Einladung für {$email} erstellt (Dev-Modus — E-Mail wird unten angezeigt).
admin-done-role-updated = Rolle aktualisiert.
admin-done-signed-out = Überall abgemeldet.
admin-done-removed = Benutzer entfernt.

# Einstellungen-Seite (i18n Schritt 3)
settings-title = Einstellungen
settings-section-personal = Persönlich
settings-language = Sprache
settings-language-default = Browser- / Server-Standard
settings-timezone = Zeitzone
settings-timezone-hint = IANA-Name, z. B. Europe/Berlin. Leer lassen für den Server-Standard.
settings-save = Speichern
settings-saved = Gespeichert. Die Apps übernehmen die Änderung innerhalb einer Minute.

## Validierungs-Fehlercodes (i18n-Plan Schritt 5; ftl-Schlüssel == Fehlercode)
redeem-input-required = Entweder ein Token oder E-Mail + Code angeben
role-invalid = Rolle muss einer der folgenden Werte sein: { $allowed }

## Mail-Texte (i18n-Plan Schritt 6; in der Sprache der empfangenden Person)
mail-signin-subject = Dein Anmeldelink
mail-invite-subject = Du bist ins Team eingeladen
# $name ist leer oder ein Leerzeichen + Name der empfangenden Person
mail-greeting = Hallo{ $name },
mail-signin-intro = Melde dich in deinem Workspace an:
mail-code-line = Oder gib diesen 6-stelligen Code ein: { $code }
mail-expiry-line = Link und Code sind { $expiry } gültig und können nur einmal verwendet werden.
mail-expiry-minutes = { $count ->
    [one] { $count } Minute
   *[other] { $count } Minuten
}
mail-expiry-hours = { $count ->
    [one] { $count } Stunde
   *[other] { $count } Stunden
}

## Einladungsformular + Locale-Validierung (Schritt 6)
admin-invite-locale = Sprache der Einladungs-E-Mail
locale-invalid = { $value } ist keine unterstützte Sprache

## Gruppen und Berechtigungen (Plan permissions.md)
admin-tabs-label = Verwaltung
admin-role-of = Rolle von { $email }
admin-role-save = Speichern
groups-title = Gruppen
groups-intro = Gruppen fassen Personen zusammen. Gib einer Gruppe Berechtigungen (zum Beispiel Dateien löschen) und beschränke Ordner, Seiten oder Postfächer auf Gruppen. Gäste sehen nur, was mit ihren Gruppen geteilt ist.
groups-empty = Noch keine Gruppen.
groups-members = Mitglieder
groups-capabilities = Berechtigungen
groups-capabilities-hint = Admins haben alle. Ohne Freigabe dürfen das nur Admins.
groups-new = Neue Gruppe
groups-new-placeholder = z. B. Buchhaltung
groups-create = Gruppe anlegen
groups-back = Alle Gruppen
groups-rename = Umbenennen
groups-delete = Gruppe löschen
groups-delete-confirm = Die Gruppe „{ $name }“ löschen? Die Mitglieder behalten ihr Konto; was nur mit dieser Gruppe geteilt war, sehen danach nur noch Admins.
groups-save = Mitglieder und Berechtigungen speichern
groups-done-created = Gruppe angelegt. Füge unten Mitglieder und Berechtigungen hinzu.
groups-done-saved = Gespeichert. Es gilt innerhalb einer Minute in allen Apps.
groups-done-renamed = Gruppe umbenannt.
groups-done-deleted = Gruppe gelöscht.
group-name-required = Bitte gib der Gruppe einen Namen.
group-name-too-long = Der Name darf höchstens { $max } Zeichen lang sein.
group-name-taken = Es gibt schon eine Gruppe „{ $name }“.
group-member-unknown = Benutzer { $id } gibt es nicht.
capability-unknown = Unbekannte Berechtigung: { $key }
settings-no-access = Als Gast siehst du nur, was mit deinen Gruppen geteilt wurde. In dieser App ist noch nichts für dich dabei.
settings-your-role = Dein Zugang:
settings-your-groups = Gruppen:

## Service-Fehler auf Seiten (Codes, ADR 30)
error-unknown = Etwas ist schiefgegangen. Versuch es noch einmal oder frag einen Admin.
redirect-invalid = Diese Rücksprungadresse gehört nicht zu diesem Workspace.
code-attempts-exceeded = Zu viele falsche Codes. Nutz den Link aus der Mail oder versuch es später noch einmal.
link-invalid = Dieser Link oder Code ist ungültig oder abgelaufen. Fordere einen neuen an.
account-missing = Für diese E-Mail-Adresse gibt es kein Konto.
time-zone-invalid = { $value } ist keine bekannte Zeitzone. Nutz einen Namen wie Europe/Berlin.
last-admin = Der Workspace braucht mindestens einen Admin. Mach zuerst jemand anderen zum Admin.
invite-email-invalid = Das ist keine gültige E-Mail-Adresse.
invite-user-exists = Es gibt schon ein Konto mit dieser E-Mail-Adresse.
link-requests-throttled = Aus deinem Netz wurden zu viele Anmeldelinks angefordert. Warte ein paar Minuten und versuch es noch einmal.

# Slash-Befehle in der Suchleiste (ADR 48)
command-settings = Deine Einstellungen
command-settings-keywords = Einstellungen, Konto, Profil, Sprache, Zeitzone
command-admin-users = Benutzer und Einladungen
command-admin-users-keywords = Benutzer, einladen, Admin, Personen
command-admin-groups = Gruppen und Berechtigungen
command-admin-groups-keywords = Gruppen, Berechtigungen, Rechte

# Organisation (Plan settings.md, Schritt 2)
admin-organization = Organisation
org-intro = Name, Sprache, Zeitzone und Währung gelten für die ganze Organisation. Sprache und Zeitzone kann trotzdem jede Person in ihren Einstellungen selbst wählen.
org-from-env = Hier ist noch nichts gespeichert: Die Werte stammen aus der Konfiguration des Servers.
org-display-name = Name
org-display-name-help = Steht neben dem Namen jeder App und auf der Anmeldeseite, etwa „Beispielverein e.V.“.
org-default-locale = Sprache
org-default-locale-help = Für alle, die keine gewählt haben und deren Browser keine nennt.
org-time-zone = Zeitzone
org-time-zone-help = Für Daten von Personen ohne eigene Zeitzone sowie für Rechnungen und Abrechnungen.
org-currency = Währung
org-currency-help = Für neue Rechnungen und andere Beträge, als drei Buchstaben (EUR, CHF).
org-save = Speichern
org-saved = Einstellungen der Organisation gespeichert.
org-logo = Logo
org-logo-none = Noch kein Logo.
org-logo-current = Aktuelles Logo
org-logo-file = Bilddatei
org-logo-help = PNG oder SVG, höchstens 256 KB. Es steht klein in der Leiste jeder App, ein schlichtes, quadratisches Zeichen wirkt am besten.
org-logo-upload = Logo hochladen
org-logo-remove = Logo entfernen
org-logo-saved = Logo gespeichert.
org-logo-removed = Logo entfernt.
org-name-too-long = Der Name darf höchstens { $max } Zeichen lang sein.
org-time-zone-required = Gib eine Zeitzone an, etwa Europe/Berlin.
org-currency-invalid = { $value } ist kein Währungscode. Nimm drei Buchstaben, etwa EUR.
logo-empty = Wähle eine Bilddatei.
logo-type = Das Logo muss eine PNG- oder SVG-Datei sein.
logo-too-large = Das Logo darf höchstens { $max } KB groß sein.
logo-svg-unsafe = Dieses SVG enthält Skripte oder Verweise auf andere Dateien. Exportiere es erneut als einfaches SVG oder nimm ein PNG.

# Einstellungen im Überblick (Plan settings.md, Schritt 5)
settings-section-organisation = Organisation
settings-section-apps = Einstellungen der Apps
settings-org-unnamed = Noch kein Name
settings-org-change = Ändern
settings-app-read-only = nur ansehen

# Integrationen (Plan integrations.md)
integrations-title = Integrationen
integrations-intro = Verbindungen zu anderen Werkzeugen. Jede ist freiwillig und zunächst aus. Andere Apps übernehmen eine Änderung innerhalb einer Minute.
integrations-column-name = Integration
integrations-column-status = Status
integrations-column-action = Aktion
integrations-on = an
integrations-off = aus
integrations-switch-on = Einschalten
integrations-switch-off = Ausschalten
integrations-switch-on-named = { $name } einschalten
integrations-switch-off-named = { $name } ausschalten
integrations-switched-on = Integration eingeschaltet.
integrations-switched-off = Integration ausgeschaltet. Bereits eingetragene Angaben bleiben gespeichert.
integrations-attention = braucht Aufmerksamkeit
integrations-setup-open = Einrichtung offen
integrations-set-up = Einrichten
integrations-set-up-named = { $name } einrichten
integration-name-brevo = Brevo (Newsletter)
integration-about-brevo = Kontakte, die Werbung zugestimmt haben, kommen auf eine Liste in deinem Brevo-Konto. Abmeldungen kommen ins CRM zurück. Eingerichtet wird es im CRM.
integration-name-meeting_links = Meeting-Links (Zoom, Teams, Google Meet)
integration-about-meeting_links = Jede Person trägt in ihren Einstellungen ihren eigenen Link ein. An Kontakten im CRM öffnet ein Knopf den Link oder schickt ihn per E-Mail.
integration-name-google_calendar = Google Kalender
integration-about-google_calendar = Wer möchte, verbindet seinen Kalender bei Google. Der Kalender der Suite zeigt dann, wann die Person dort belegt ist, aber nicht womit. Eingerichtet wird es im Kalender.
integration-name-microsoft_calendar = Microsoft 365 Kalender
integration-about-microsoft_calendar = Wer möchte, verbindet seinen Kalender bei Microsoft. Der Kalender der Suite zeigt dann, wann die Person dort belegt ist, aber nicht womit. Eingerichtet wird es im Kalender.
integration-name-receipt_reading = Belege automatisch lesen
integration-about-receipt_reading = Ein Anbieter wie Mistral liest fotografierte Belege und PDF-Rechnungen und schlägt in der Buchhaltung die Angaben vor. Dafür gehen Bilder der Belege an den Anbieter, und zwar mit eurem eigenen Schlüssel und in den Grenzen, die ihr festlegt. Eingerichtet wird es in der Buchhaltung.
settings-meeting-url = Dein Meeting-Link
settings-meeting-url-hint = Dein fester Link bei Zoom, Teams oder Google Meet. Das CRM öffnet ihn beim Anrufen und schickt ihn auf Wunsch an Kontakte. Leer lassen für keinen.
meeting-url-invalid = Das ist kein vollständiger Link. Er muss mit https:// beginnen, etwa https://zoom.us/j/123456789.
meeting-url-too-long = Der Link darf höchstens { $max } Zeichen lang sein.

# Geräte (ADR 83)
settings-section-devices = Geräte
devices-intro = Diese Programme auf deinen Geräten dürfen mit deinem Konto arbeiten, ohne dass du dich jedes Mal anmeldest. Jedes hat ein eigenes Passwort, sodass du ein Gerät entfernen kannst, das du nicht mehr benutzt oder verloren hast, während die anderen weiter funktionieren.
devices-none = Noch ist kein Gerät verbunden. Ein Abgleichprogramm wie DriveCraft erscheint hier, sobald du ihm die Verbindung erlaubt hast, und ein Handy, sobald du es in tiny calendar unter „Alle Kalender“ verbindest.
devices-column-name = Gerät
devices-column-purpose = Zugriff auf
devices-column-added = Hinzugefügt
devices-column-used = Zuletzt benutzt
devices-column-action = Aktion
device-purpose-files = Dateien
device-purpose-calendar = Kalender
device-never-used = noch nicht
device-remove = Entfernen
device-remove-named = { $name } entfernen
device-remove-confirm-files = { $name } entfernen? Das Gerät gleicht innerhalb einer Minute nichts mehr ab und muss neu verbunden werden, bevor es weitermachen kann. Die bereits kopierten Dateien bleiben auf dem Computer.
device-remove-confirm-calendar = { $name } entfernen? Das Passwort funktioniert dann spätestens nach einer Minute nicht mehr, und das Programm bekommt keine Termine mehr. Im Kalender selbst bleibt alles, wie es ist.
device-removed = Das Gerät wurde entfernt und verliert seinen Zugriff innerhalb einer Minute.
device-not-found = Dieses Gerät steht nicht mehr in deiner Liste, deshalb gab es nichts zu entfernen.
device-title = Gerät verbinden
device-heading = Darf sich { $name } verbinden?
device-allows-files = Das Programm kann danach alle Dateien und Ordner lesen, ändern und löschen, die du in tiny files siehst. Auf die anderen Apps bekommt es keinen Zugriff.
device-account = Es handelt dabei in deinem Namen, als { $email }.
device-warning = Erlaube das nur, wenn du die Verbindung gerade eben selbst in einem Programm auf deinem eigenen Computer gestartet hast. Wenn dir jemand einen Link zu dieser Seite geschickt hat, lehne ab, weil diese Person sonst deine Dateien lesen könnte.
device-name = Name des Geräts
device-name-hint = Unter diesem Namen findest du das Gerät in deinen Einstellungen, deshalb hilft es, auch den Computer zu nennen.
device-name-required = Das Gerät braucht einen Namen, damit du es später in deiner Liste wiedererkennst.
devices-too-many = Mehr als { $max } Geräte lassen sich nicht verbinden. Entferne zuerst eines, das du nicht mehr benutzt.
device-allow = Erlauben
device-deny = Ablehnen
device-request-gone = Diese Anfrage ist abgelaufen oder wurde schon beantwortet. Bitte starte die Verbindung in dem Programm auf deinem Computer noch einmal.
device-not-for-guests = Mit einem Gastkonto lässt sich kein Programm verbinden. Bitte wende dich an einen Admin, wenn du das brauchst.
device-approved-title = Das Gerät ist verbunden
device-approved = Das Programm macht jetzt von selbst weiter, sodass du dieses Fenster schließen und dorthin zurückkehren kannst. In deinen Einstellungen kannst du ihm den Zugriff jederzeit wieder nehmen.
device-to-list = Meine Geräte zeigen
device-throttled = Von dieser Adresse kamen zu viele Versuche. Bitte warte ein paar Minuten und versuche es dann noch einmal.

# Which apps the org uses (ADR 97)
apps-title = Apps
apps-intro = Hier legst du fest, welche Apps deine Organisation benutzt. Eine ausgeschaltete App verschwindet für alle aus der App-Auswahl, der Suche und den anderen Apps, behält aber ihre Daten. Manche Apps haben Bereiche, die sich auch einzeln ausschalten lassen; sie stehen eingerückt unter ihrer App. Es kann eine Minute dauern, bis eine Änderung überall angekommen ist.
apps-column-name = App
apps-not-running = antwortet nicht
apps-cancel = Abbrechen
apps-switched-on = Die App ist eingeschaltet, und alles darin ist wieder da. Es kann eine Minute dauern, bis sie überall erscheint.
apps-switched-off = Die App ist ausgeschaltet, ihre Daten bleiben erhalten. Es kann eine Minute dauern, bis sie überall verschwunden ist.
apps-area-switched-on = Der Bereich ist eingeschaltet, und alles darin ist wieder da. Es kann eine Minute dauern, bis er überall erscheint.
apps-area-switched-off = Der Bereich ist ausgeschaltet, seine Daten bleiben erhalten. Es kann eine Minute dauern, bis er überall verschwunden ist.
apps-off-heading = { $name } ausschalten?
apps-on-heading = { $name } einschalten?
apps-off-along = Zusammen mit { $name } wird auch ausgeschaltet, was ohne diese App nicht funktioniert: { $apps }.
apps-on-along = Zusammen mit { $name } wird auch eingeschaltet, was diese App zum Arbeiten braucht: { $apps }.
apps-off-stays = Gelöscht wird dabei nichts, und du kannst die App jederzeit wieder einschalten. Papierkörbe und Aufbewahrungsfristen laufen allerdings weiter, auch solange niemand hineinsehen kann.
apps-area-off-stays = Gelöscht wird dabei nichts, und du kannst den Bereich jederzeit wieder einschalten.
apps-switch-off-together = Zusammen ausschalten
apps-switch-on-together = Zusammen einschalten
app-needs-others = Diese App funktioniert nur zusammen mit anderen, die gerade ausgeschaltet sind: { $apps }.
app-needed-by-others = Andere Apps funktionieren nicht ohne diese und müssten mit ausgeschaltet werden: { $apps }.
app-about-crm = Kontakte, Firmen, Deals und Tickets, dazu die Postfächer, aus denen auch andere Apps ihre Mails verschicken.
app-about-crm-deals = Verkaufschancen mit ihrem Wert und dem Stand, bis zu dem sie gekommen sind.
app-about-crm-tickets = Anfragen von Kunden, dazu der Eingang, in dem neue Mails warten, und die Kategorien.
app-about-projects = Projekte und Aufgaben des Teams.
app-about-orders = Angebote, Rechnungen, Zahlungen und Bestellungen aus Shops.
app-about-orders-sources = Bestellungen aus Shops und anderen Quellen, aus denen sich Rechnungen machen lassen.
app-about-orders-quotes = Angebote schreiben, verschicken und nach der Zusage in eine Rechnung verwandeln.
app-about-orders-recurring = Rechnungen, die sich in festen Abständen wiederholen und als Entwurf vorbereitet werden.
app-about-orders-bank = Kontoauszüge einlesen und Zahlungen den offenen Rechnungen zuordnen.
app-about-wiki = Gemeinsames Wissen auf Seiten, die aufeinander und auf andere Einträge der Suite verweisen.
app-about-files = Dokumente in Ordnern und die Anhänge an Kontakten, Aufgaben, Rechnungen und anderen Einträgen.
app-about-time = Arbeitszeiten, Abwesenheiten und Monatsabrechnungen.
app-about-time-pay = Gehälter und Stundensätze, Überstunden und der Abschluss jedes Monats.
app-about-time-roster = Schichten planen und veröffentlichen, für Teams, die nach Dienstplan arbeiten.
app-about-mail = Mail-Domains prüfen und E-Mail-Adressen für das Team verwalten.
app-about-calendar = Termine, Einladungen und Seiten, auf denen andere einen Termin buchen.
app-about-calendar-booking = Seiten, auf denen andere ohne Konto einen freien Termin buchen.
app-about-books = Belege sammeln, prüfen und an die Steuerberatung übergeben.
app-about-books-bank = Ausgaben aus eingelesenen Kontoauszügen ihren Belegen zuordnen.
app-about-books-billing = Belege auf die Rechnungen der Kunden setzen, für die eingekauft wurde.
app-loss-crm = Das CRM verschwindet für alle, und solange es aus ist, werden keine Mails aus den Postfächern abgeholt. Sie bleiben beim Anbieter liegen und kommen nach dem Einschalten auf einmal an. Antworten, die schon geschrieben sind, gehen noch hinaus. Der Kalender kann ohne das CRM keine Einladungen und keine Terminbestätigungen nach außen verschicken.
app-loss-crm-deals = Deals verschwinden für alle aus dem CRM und der Suche. Angebote, Aufgaben und Termine behalten im Hintergrund, zu welchem Deal sie gehören, zeigen ihn aber nicht mehr an, und ein angenommenes Angebot setzt seinen Deal nicht mehr auf „Gewonnen“.
app-loss-crm-tickets = Tickets und der Eingang verschwinden für alle, und solange der Bereich aus ist, werden keine Mails aus den Postfächern abgeholt. Sie bleiben beim Anbieter liegen und kommen nach dem Einschalten auf einmal an. Rechnungen und Einladungen gehen weiter aus den Postfächern hinaus, und auch Antworten, die schon geschrieben sind, werden noch verschickt. Antworten auf Einladungen, die per Mail statt über den Link in der Einladung kommen, erscheinen in dieser Zeit nicht beim Termin.
app-loss-projects = Projekte und Aufgaben verschwinden für alle, auch die fälligen Aufgaben im Kalender. Neue Stunden lassen sich nur noch ohne Projekt buchen, und Stunden, die schon auf Projekten stehen, lassen sich erst wieder abrechnen, wenn die App eingeschaltet ist.
app-loss-orders = Angebote, Rechnungen und Bestellungen verschwinden für alle. Wiederkehrende Rechnungen werden in dieser Zeit nicht vorbereitet und nach dem Einschalten als Entwürfe nachgeholt. Shops können keine Bestellungen abliefern.
app-loss-orders-sources = Bestellungen und ihre Quellen verschwinden für alle, und Shops können in dieser Zeit keine Bestellungen abliefern. Rechnungen, die aus einer Bestellung entstanden sind, bleiben wie sie sind und zeigen nur nicht mehr, aus welcher.
app-loss-orders-quotes = Angebote verschwinden für alle, auch von den Deals im CRM. Rechnungen, die aus einem Angebot entstanden sind, bleiben wie sie sind.
app-loss-orders-recurring = In dieser Zeit werden keine Serienrechnungen vorbereitet. Nach dem Einschalten entstehen für die ausgelassenen Zeiträume Entwürfe, die du vor dem Verschicken prüfen kannst.
app-loss-orders-bank = Kontoauszüge lassen sich nicht mehr einlesen. Zahlungen kannst du weiterhin von Hand an der Rechnung eintragen, und was schon zugeordnet ist, bleibt gebucht.
app-loss-wiki = Das Wiki verschwindet für alle, und auch Seiten, die ihr über einen Link nach außen geteilt habt, sind nicht mehr erreichbar.
app-loss-files = Alle Dateien verschwinden aus der Suite, auch die Anhänge an Kontakten, Aufgaben und Rechnungen. Computer, die einen Ordner abgleichen, behalten ihre Dateien und machen weiter, sobald die App wieder eingeschaltet ist.
app-loss-time = Die Zeiterfassung verschwindet für alle. Es lassen sich keine Stunden in Rechnung stellen, der Kalender zeigt weder Abwesenheiten noch Feiertage, und Buchungsseiten wissen nicht mehr, wer Urlaub hat.
app-loss-time-pay = Gehälter, Überstunden und Monatsabrechnungen verschwinden für alle, auch für die Lohnabrechnung. Arbeitszeiten und Abwesenheiten bleiben, und die Arbeitstage und das Bundesland, die bei einer Person hinterlegt sind, gelten für Urlaub und Feiertage weiter. Abgeschlossene Monate bleiben gesperrt und lassen sich erst nach dem Einschalten wieder öffnen.
app-loss-time-roster = Der Dienstplan verschwindet für alle, und es gehen keine E-Mails über neue oder geänderte Schichten mehr hinaus. Arbeitszeiten und Abwesenheiten bleiben, wie sie sind.
app-loss-mail = Die Seiten für Domains und Adressen verschwinden, und die Domains werden nicht mehr geprüft. Die Adressen selbst arbeiten weiter wie bisher.
app-loss-calendar = Der Kalender verschwindet für alle, und Buchungsseiten, Einladungsseiten und abonnierte Kalender sind nicht mehr erreichbar. Erinnerungen werden nicht verschickt. Handys und Computer behalten die Termine, die sie schon haben.
app-loss-calendar-booking = Die Buchungsseiten sind für niemanden mehr erreichbar, auch nicht über Links, die ihr schon weitergegeben habt. Gebuchte Termine bleiben im Kalender, und wer gebucht hat, erreicht seinen Termin weiter über den Link in der Bestätigung.
app-loss-books = Die Belege verschwinden für alle, auch für die Steuerberatung.
app-loss-books-bank = Ausgaben aus Kontoauszügen werden nicht mehr aus Tiny Orders übernommen, und die Liste der Zahlungen ohne Beleg ist nicht mehr zu sehen. Zahlungen kannst du weiterhin von Hand am Beleg eintragen, und was schon zugeordnet ist, bleibt gebucht.
app-loss-books-billing = Belege lassen sich nicht mehr auf die Rechnung eines Kunden setzen, und an ihnen steht nicht mehr, ob sie schon weiterberechnet sind. Was bereits auf einer Rechnung oder in einem Entwurf steht, bleibt dort.
command-admin-apps = Apps ein- und ausschalten
command-admin-apps-keywords = Apps, Module, Bereiche, einschalten, ausschalten, ausblenden

# Apps on the home screen (ADR 105)
settings-section-phone = Auf dem Handy
phone-intro = Jede App kann ein eigenes Symbol auf dem Startbildschirm deines Handys bekommen und öffnet sich dann ohne die Leisten des Browsers. Öffne dafür auf dem Handy zuerst die App, die du dort haben möchtest, denn das Symbol gehört immer zu der Seite, die gerade offen ist. Beim ersten Öffnen über das Symbol kann es sein, dass du dich noch einmal anmelden musst.
phone-iphone = iPhone und iPad
phone-iphone-text = Öffne die App in Safari, tippe auf „Teilen“ und wähle in der Liste „Zum Home-Bildschirm“. In neueren Versionen findest du „Teilen“ hinter den drei Punkten neben der Adresse. Falls dein iPhone dabei fragt, ob es die Seite als Web-App öffnen soll, lass das eingeschaltet, sonst öffnet das Symbol nur Safari.
phone-android = Android
phone-android-text = Öffne die App in Chrome, tippe oben rechts auf die drei Punkte und wähle „Zum Startbildschirm hinzufügen“ oder „App installieren“, je nachdem, was dein Handy anbietet. Andere Browser haben meist einen ähnlichen Eintrag in ihrem Menü.
