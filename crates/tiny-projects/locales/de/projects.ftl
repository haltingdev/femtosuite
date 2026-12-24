# tiny-projects Texte — siehe en/projects.ftl für Konventionen.
# Gemeinsamer Rahmen (Skip-Link, Picker, Sprachumschalter, Buttons,
# Enum-Labels) kommt aus tiny-uis suite.ftl.

# Navigationsleiste
nav-projects = Projekte
nav-tasks = Aufgaben

# Gemeinsame Tabellenköpfe (Dashboard, Projekte, Aufgaben, Projektdetail)
table-project = Projekt
table-priority = Priorität
table-tasks = Aufgaben
table-crm-contact = CRM-Kontakt
table-crm-deal = CRM-Deal

# Dashboard
dashboard-title = Dashboard
dashboard-stat-active-projects = Aktive Projekte
dashboard-stat-overdue = Überfällig
dashboard-overdue-heading = Überfällige Aufgaben
dashboard-no-overdue = Nichts überfällig.

# Projekte-Seite
projects-all = Alle Projekte
projects-empty = Noch keine Projekte.
project-add = Projekt hinzufügen

# Projekt-Detailseite
project-delete-confirm = Projekt löschen? Die Aufgaben bleiben erhalten, die Verknüpfung wird entfernt.

# Aufgaben-Seite
tasks-filter-aria = Nach Status filtern
tasks-filter-all = Alle
tasks-empty = Hier gibt es keine Aufgaben.
task-add = Aufgabe hinzufügen
task-delete-confirm = Aufgabe löschen?

# Projekt-Formular (Seite + Modal)
project-new-heading = Neues Projekt
project-edit-heading = Projekt #{$id} bearbeiten
project-field-name = Name
project-field-description = Beschreibung
project-field-status = Status
project-field-customer = Kunde
project-customer-none = Kein Kunde
project-field-budget = Stundenbudget
project-budget-help = Stunden für das ganze Projekt, etwa 120 oder 80:30. Tiny Time warnt bei 80 % und 100 %. Leer: kein Budget.
budget-invalid = Das Budget ist eine Stundenzahl, etwa 120, 120,5 oder 80:30.

# Aufgaben-Formular (Seite + Modal)
task-new-heading = Neue Aufgabe
task-edit-heading = Aufgabe #{$id} bearbeiten
task-field-title = Titel
task-field-project = Projekt
task-field-status = Status
task-status-of = Status von { $title }
task-field-priority = Priorität
task-field-due = Fälligkeitsdatum
task-field-notes = Notizen
task-field-crm-contact = CRM-Kontakt
task-field-crm-deal = CRM-Deal
task-form-no-project = kein Projekt
task-form-no-crm-contact = kein CRM-Kontakt
task-form-no-crm-deal = kein CRM-Deal

# Modal-Rahmen + Rück-Links

## Validierungs-Fehlercodes (i18n-Plan Schritt 5; ftl-Schlüssel == Fehlercode)
## Gemeinsame Codes (name-required, title-required, status-invalid,
## due-date-invalid) liegen in tiny-uis suite.ftl.
priority-invalid = Priorität muss einer der folgenden Werte sein: { $allowed }

## Zugriff (Plan permissions.md, ADR 37)
access-button = Zugriff
access-title = Wer sieht dieses Projekt?
access-hint = Nichts angehakt: alle Mitglieder. Angehakt: nur diese Gruppen (und Admins), mit allen Aufgaben des Projekts. Gäste in diesen Gruppen sehen das Projekt auch.
access-save = Zugriff speichern
access-only = Nur für: { $groups }
access-restricted = Auf Gruppen beschränkt
access-no-groups = Es gibt noch keine Gruppen. Admins legen sie in der Benutzerverwaltung an.
access-no-directory = Die Gruppenliste lässt sich gerade nicht laden (tiny-auth nicht erreichbar oder Anmeldung aus).
access-keep-own-group = Lass mindestens eine deiner eigenen Gruppen angehakt, sonst sperrst du dich selbst aus.
access-group-unknown = Gruppe { $id } gibt es nicht.
project-delete-confirm-restricted = Projekt mit allen Aufgaben löschen? Weil das Projekt beschränkt ist, werden seine Aufgaben mitgelöscht.
task-project-required = Wähle eines der Projekte, die mit dir geteilt sind.
task-project-not-found = Dieses Projekt gibt es nicht.

# Slash-Befehle in der Suchleiste (ADR 48)
command-task-new = Neue Aufgabe
command-task-new-keywords = Aufgabe, Aufgabe anlegen, Todo
command-project-new = Neues Projekt
command-project-new-keywords = Projekt, Projekt anlegen
