# tiny-wiki-Texte (Deutsch). Gemeinsame Texte stehen in suite.ftl von tiny-ui.

## Navigation
nav-pages = Seiten
nav-new-page = Neue Seite
crumbs-label = Pfad
crumbs-home = Wiki

## Start und Listen
home-heading = Wiki
home-recent = Zuletzt geändert
home-empty = Es gibt noch keine Seiten. Die erste schreibst du mit „Neue Seite“.
home-tree-empty = Hier stehen später alle Seiten mit ihren Unterseiten.
home-missing = Gewünschte Seiten
home-missing-hint = Seiten, auf die mit [[Titel]] verlinkt wird, die es aber noch nicht gibt.
linked-from-count = { $count ->
    [one] von einer Seite verlinkt
   *[other] von { $count } Seiten verlinkt
}
pages-all = Alle Seiten
table-updated = Geändert
table-when = Wann
table-author = Von
table-note = Notiz
table-expires = Gültig bis
table-deleted = Gelöscht
template-tag = Vorlage

## Seite
page-new = Neue Seite
page-edit-heading = „{ $title }“ bearbeiten
page-meta = Geändert von { $by } am { $at }
page-history = Verlauf
page-share = Teilen
page-shared-count = { $count ->
    [one] Geteilt (1 Link)
   *[other] Geteilt ({ $count } Links)
}
page-add-child = Unterseite
page-delete-confirm = Diese Seite in den Papierkorb legen? Admins können sie 30 Tage lang wiederherstellen. Ihre Freigabelinks funktionieren nicht mehr.
page-empty = Diese Seite hat noch keinen Text.
page-children = Unterseiten
page-backlinks = Verlinkt von
link-missing-hint = (neu)
link-internal = interner Link

## Editor
field-title = Titel
field-parent = Unter
parent-none = (oberste Ebene)
field-is-template = Als Vorlage anbieten
field-body = Text
field-note = Was hat sich geändert?
field-note-placeholder = Optional, erscheint im Verlauf
editor-write = Schreiben
editor-preview = Vorschau
editor-help = Markdown. Seiten verlinkst du mit [[Titel]], Datensätze mit [[crm:contact:12]], [[projects:task:7]] oder [[orders:order:3]]; eine Beschriftung mit [[crm:contact:12|Jana]].
editor-unsaved = Es gibt ungespeicherte Änderungen. Trotzdem verlassen?
preview-empty = Noch nichts für die Vorschau.
toolbar-heading = Überschrift
toolbar-bold = Fett
toolbar-list = Liste
toolbar-task = Checkbox
toolbar-page-link = Link auf eine Seite
toolbar-page-placeholder = Seitentitel
toolbar-suite-link = Link auf einen CRM-Kontakt
template-start-from = Beginnen mit
template-blank = Leere Seite
template-use = Übernehmen
starter-meeting-notes = Besprechungsprotokoll
starter-customer-onboarding = Kunden-Onboarding

## Konflikte
conflict-heading = Jemand anderes hat die Seite inzwischen gespeichert
conflict-explained = Die Seite wurde geändert, während du sie bearbeitet hast. Es ist nichts verloren: Dein Text steht noch unten im Editor.
conflict-how = Links steht die Fassung, die jetzt im Wiki ist; rechts, was dein Text daran ändert. Übernimm, was du brauchst, in den Editor und speichere erneut.
conflict-current = Fassung im Wiki
conflict-diff = Deine Änderungen daran

## Verlauf
history-heading = Verlauf von „{ $title }“
history-revisions = Versionen
revision-current = Aktuell
revision-show = Ansehen
revision-restore = Wiederherstellen
revision-restore-confirm = Diese Fassung wiederherstellen? Sie wird als neue Version gespeichert; nichts geht verloren.
revision-restored-note = Version { $id } wiederhergestellt
revision-changes = Änderungen in dieser Version
revision-first = Erste Fassung
revision-no-text-change = Der Text hat sich in dieser Version nicht geändert.
revision-text = Text dieser Version

## Freigabelinks
share-heading = „{ $title }“ teilen
share-explained = Wer einen Freigabelink hat, kann diese Seite ohne Anmeldung lesen: ihren aktuellen Text, sonst nichts. Links auf CRM, Projekte oder Bestellungen erscheinen nur mit ihrer Beschriftung, Links auf andere Wiki-Seiten sind nicht anklickbar.
share-created = Dein neuer Link. Kopiere ihn jetzt, er wird nicht noch einmal angezeigt.
share-links = Aktive Links
share-none = Keine aktiven Freigabelinks.
share-no-expiry = Ohne Enddatum
share-expires-on = Gültig bis (optional)
share-create = Freigabelink erstellen
share-revoke = Widerrufen
share-revoke-confirm = Diesen Link widerrufen? Wer ihn nutzt, hat sofort keinen Zugriff mehr.
public-updated = Zuletzt geändert am { $date }
public-footer = Geteilt aus Tiny Wiki. Diese Seite kann nur gelesen werden.

## Papierkorb
trash-heading = Papierkorb
trash-pages = Gelöschte Seiten
trash-explained = Gelöschte Seiten bleiben { $days } Tage hier, danach werden sie endgültig entfernt.
trash-empty = Der Papierkorb ist leer.
trash-restore = Wiederherstellen
trash-subpage-access = Eine Unterseite hat eine eigene Beschränkung, die keine Gruppe mit der dieser Seite teilt. Ändere zuerst den Zugriff der Unterseite oder verschiebe sie.
trash-subpage-access-pages = Unterseiten im Weg: { $pages }.
trash-blocked-title = Diese Seite wurde nicht in den Papierkorb verschoben.
trash-blocked-visible = Diese Unterseiten haben eine eigene Beschränkung, die keine Gruppe mit der dieser Seite teilt. Ohne diese Seite könnten sie nicht beide behalten:
trash-blocked-in-trash = im Papierkorb
trash-blocked-todo = Verschiebe jede von ihnen an eine andere Stelle oder ändere ihren Zugriff so, dass sie eine Gruppe mit dieser Seite teilt. Lösche diese Seite danach erneut.
trash-blocked-todo-trashed = Stelle eine Unterseite, die im Papierkorb liegt, zuerst wieder her; verschiebe sie dann oder ändere ihren Zugriff.
trash-blocked-hidden = Eine Unterseite, auf die du keinen Zugriff hast, hat eine eigene Beschränkung, die keine Gruppe mit der dieser Seite teilt. Ein Admin kann helfen.
trash-blocked-hidden-too = Außerdem ist eine Unterseite im Weg, auf die du keinen Zugriff hast. Ein Admin kann helfen.

## Prüfungen
title-too-long = Der Titel darf höchstens { $max } Zeichen lang sein.
body-too-long = Der Text ist zu lang (höchstens { $max } Bytes).
note-too-long = Die Notiz darf höchstens { $max } Zeichen lang sein.
text-required = Text ist erforderlich.
expires-invalid = Bitte ein Datum wie 2027-01-31 angeben.
parent-cycle = Eine Seite kann nicht unter sich selbst oder eine ihrer Unterseiten gelegt werden.
target-invalid = Das Ziel muss wie crm:contact:12 aussehen.

## Editor (Milkdown, ADR 34)
rich-confirm = Übernehmen
rich-placeholder = Schreiben, oder / für Blöcke und Links
rich-bold = Fett
rich-italic = Kursiv
rich-strikethrough = Durchgestrichen
rich-inline-code = Code im Text
rich-link = Link
rich-paragraph = Absatz
rich-heading1 = Überschrift 1
rich-heading2 = Überschrift 2
rich-heading3 = Überschrift 3
rich-heading4 = Überschrift 4
rich-heading5 = Überschrift 5
rich-heading6 = Überschrift 6
rich-quote = Zitat
rich-divider = Trennlinie
rich-bullet-list = Aufzählung
rich-ordered-list = Nummerierte Liste
rich-task-list = Aufgabenliste
rich-table = Tabelle
rich-code-block = Codeblock
rich-group-text = Text
rich-group-list = Listen
rich-group-advanced = Mehr
rich-group-components = Bausteine
rich-text = Text
rich-add-block = Block hinzufügen
rich-link-placeholder = Link einfügen
rich-link-copy = Link kopieren
rich-link-edit = Link bearbeiten
rich-link-remove = Link entfernen
rich-code-plain = Text
rich-table-add-row = Zeile hinzufügen
rich-table-add-column = Spalte hinzufügen
rich-table-delete-row = Zeile löschen
rich-table-delete-column = Spalte löschen
rich-table-align-left = Linksbündig
rich-table-align-center = Zentriert
rich-table-align-right = Rechtsbündig
rich-group-suite = Links
rich-link-to = Mit Datensatz oder Seite verknüpfen
rich-picker-label = Verknüpfen mit
rich-picker-placeholder = In der Suite suchen…
rich-picker-hint = ↑↓ wählen · Enter verknüpfen · Esc abbrechen
rich-picker-page-by-title = Wiki-Seite mit diesem Titel
rich-switch-plain = Als Markdown bearbeiten
rich-switch-rich = Zurück zum Editor

## Seitenbaum und Bearbeiten auf der Seite
sidebar-label = Seitenbaum
sidebar-empty = Noch keine Seiten.
sidebar-toggle = Seiten unter „{ $title }“ ein- oder ausblenden
sidebar-add-child = Neue Seite unter „{ $title }“
inline-saving = Speichert …
inline-saved = Gespeichert
inline-unsaved = Noch nicht gespeichert
inline-save-failed = Speichern ging nicht. Dein Text bleibt erhalten; es wird erneut versucht.
inline-conflict = Jemand anderes hat die Seite geändert, während du geschrieben hast. Dein Text bleibt erhalten; öffne den vollen Editor, um zu vergleichen und zu speichern.
inline-open-full = Vergleichen und speichern
inline-done = Fertig
sidebar-menu = Mehr zu „{ $title }“
sidebar-menu-label = Seitenoptionen
sidebar-move-to = Verschieben unter
sidebar-move = Verschieben
sidebar-drop-top = Seite hierher ziehen, um sie auf die oberste Ebene zu legen

## Zugriff (Plan permissions.md, ADR 37)
access-button = Zugriff
access-title = Wer sieht diese Seite?
access-hint = Nichts angehakt: alle, die die Seite darüber sehen. Angehakt: nur diese Gruppen (und Admins), auch für die Seiten darunter. Freigabelinks funktionieren weiter.
access-save = Zugriff speichern
access-only = Nur für: { $groups }
access-inherited = Eingeschränkt durch Seite „{ $page }“: { $groups }
access-no-groups = Es gibt noch keine Gruppen. Admins legen sie in der Benutzerverwaltung an.
access-no-directory = Die Gruppenliste lässt sich gerade nicht laden (tiny-auth nicht erreichbar oder Anmeldung aus).
access-keep-own-group = Lass mindestens eine deiner eigenen Gruppen angehakt, sonst sperrst du dich selbst aus.
access-group-unknown = Gruppe { $id } gibt es nicht.
page-parent-required = Wähle die Seite, unter der diese Seite steht.

# Slash-Befehle in der Suchleiste (ADR 48)
command-page-new = Neue Wiki-Seite
command-page-new-keywords = Seite, Wiki-Seite, neue Seite, schreiben
