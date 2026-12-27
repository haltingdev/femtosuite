## tiny-files (ADR 36)

nav-files = Dateien
crumbs-label = Ordner

upload-choose = Dateien hochladen
upload-submit = Hochladen
upload-progress = Wird hochgeladen…
upload-hint = Dateien hierher ziehen oder mit „Dateien hochladen“ auswählen. Bis { $max } pro Datei.
folder-new = Neuer Ordner
folder-new-label = Name des neuen Ordners
folder-new-placeholder = Ordnername
folder-empty = Dieser Ordner ist leer.
folder-delete = Ordner löschen
folder-delete-confirm = Diesen leeren Ordner löschen?
folder-not-empty = Nur ein leerer Ordner kann gelöscht werden. Verschiebe oder lösche zuerst, was darin liegt (Dateien im Papierkorb zählen mit, bis sie endgültig gelöscht sind).
folder-not-found = Diesen Ordner gibt es nicht (mehr).
file-delete = „{ $name }“ in den Papierkorb legen
file-delete-confirm = Diese Datei in den Papierkorb legen? Von dort lässt sie sich eine Zeit lang wiederherstellen.

col-size = Größe
col-uploaded = Hochgeladen

usage-used = { $used } belegt
usage-of-quota = { $used } von { $quota } belegt

## Fehler (feste Codes)
name-required = Bitte gib einen Namen an.
name-too-long = Der Name darf höchstens { $max } Zeichen lang sein.
name-invalid = Ein Name darf kein / oder \ enthalten und nicht „.“ oder „..“ sein.
upload-too-large = Die Datei ist zu groß. Erlaubt sind { $max } pro Datei.
upload-over-quota = Für diesen Upload ist nicht mehr genug Speicher frei: Für alle Dateien zusammen gilt ein Limit von { $quota }. Lösche Dateien, die du nicht mehr brauchst, oder bitte einen Admin, das Limit zu erhöhen (Einstellung TINY_FILES_QUOTA_GB).
upload-not-for-guests = Gäste können hier keine Dateien hochladen. Bitte jemanden aus dem Team, die Datei für dich hochzuladen.
upload-no-file = Bitte wähle eine Datei zum Hochladen.
upload-broken = Der Upload ist abgebrochen. Bitte versuche es noch einmal.
upload-failed = Die Datei konnte nicht gespeichert werden. Bitte versuche es gleich noch einmal.

## Zugriff (Plan permissions.md, ADR 37)
shared-with-you = Mit dir geteilt
shared-nothing = Mit dir wurde noch nichts geteilt.
access-button = Zugriff
access-title = Wer sieht diesen Ordner?
access-hint = Nichts angehakt: alle, die den Ordner darüber sehen. Angehakt: nur diese Gruppen (und Admins), auch für alles darin.
access-save = Zugriff speichern
access-restricted = Eingeschränkt
access-only = Nur für: { $groups }
access-inherited = Eingeschränkt durch Ordner „{ $folder }“: { $groups }
access-no-groups = Es gibt noch keine Gruppen. Admins legen sie in der Benutzerverwaltung an.
access-no-directory = Die Gruppenliste lässt sich gerade nicht laden (tiny-auth nicht erreichbar oder Anmeldung aus).
access-keep-own-group = Lass mindestens eine deiner eigenen Gruppen angehakt, sonst sperrst du dich selbst aus.
access-group-unknown = Gruppe { $id } gibt es nicht.

## Dateien: Details, Versionen, Papierkorb (Plan files.md Schritt 3, ADR 45)
nav-trash = Papierkorb
file-details = Details zu „{ $name }“
file-open = Öffnen
file-to-trash = In den Papierkorb
file-type = Typ
file-kind-pdf = PDF-Dokument
file-kind-image = { $format }-Bild
file-kind-text = Textdatei
file-kind-csv = CSV-Tabelle
file-kind-html = HTML-Seite
file-kind-markdown = Markdown-Text
file-kind-json = JSON-Datei
file-kind-xml = XML-Datei
file-kind-zip = ZIP-Archiv
file-kind-word = Word-Dokument
file-kind-excel = Excel-Tabelle
file-kind-powerpoint = PowerPoint-Präsentation
file-kind-odt = OpenDocument-Text
file-kind-ods = OpenDocument-Tabelle
file-kind-audio = Audiodatei
file-kind-video = Video
file-kind-ext = { $format }-Datei
file-kind-other = Datei
file-version = Version
versions-heading = Versionen
version-choose = Neue Version hochladen
version-submit = Version hochladen
version-hint = Eine neue Version behält den Namen; ältere Versionen bleiben abrufbar. Bis { $max }.
version-label = v{ $number }
version-current = aktuell
attached-heading = Angehängt an
attached-none = Diese Datei hängt an keinem Datensatz.
attached-only-note = An einen Datensatz hochgeladen: Sie erscheint nicht in den Ordnern und kommt in den Papierkorb, wenn sie vom letzten Datensatz entfernt wird.
trash-hint = Gelöschte Dateien bleiben { $days } Tage hier, danach werden sie endgültig entfernt.
trash-empty = Der Papierkorb ist leer.
trash-restore = „{ $name }“ wiederherstellen
trash-purge = „{ $name }“ endgültig löschen
trash-purge-confirm = Diese Datei mit allen Versionen endgültig löschen? Das lässt sich nicht rückgängig machen.
col-deleted = Gelöscht
col-purge-on = Entfernt am

## Fehler (feste Codes), Schritte 2 und 3
target-invalid = „{ $target }“ ist kein Datensatz, an den Dateien angehängt werden können.
record-not-found = Diesen Datensatz gibt es nicht (mehr).
record-unavailable = Die App, zu der dieser Datensatz gehört, antwortet gerade nicht. Bitte versuche es gleich noch einmal.
file-not-found = Diese Datei gibt es nicht (mehr).
version-unchanged = Das ist derselbe Inhalt wie die aktuelle Version.
file-locked = Diese Datei ist gesperrt, weil ein geprüfter Eintrag auf ihr beruht. Sie lässt sich deshalb nicht mehr ändern, verschieben oder löschen.
file-locked-note = Diese Datei ist das Original zu einem geprüften Eintrag und deshalb gesperrt. Sie lässt sich weiterhin öffnen, aber nicht mehr ändern, verschieben oder löschen.
file-changed = Die Datei wurde ersetzt, seit du sie zuletzt angesehen hast. Bitte sieh sie dir noch einmal an, bevor du weitermachst.

## Versionen: wiederherstellen; Auswahl „Aus Dokumenten“ (ADR 45)
version-restore = v{ $number } wieder aktuell machen
version-restore-confirm = Diese Version wieder aktuell machen? Sie wird zur neuesten Version; nichts geht verloren.
pick-heading = Dokument anhängen an
pick-back = Zurück zum Datensatz
pick-search = Suchen
pick-search-label = Dokumente nach Namen suchen
pick-search-placeholder = Dateiname
pick-hint-recent = Die neuesten Dokumente, die du sehen kannst. Andere findest du über die Suche nach dem Namen.
pick-hint-search = Dokumente, deren Name passt.
pick-none = Keine Dokumente gefunden.
pick-attach = Anhängen
pick-attach-name = „{ $name }“ anhängen
pick-attached = angehängt

## Dateien verschieben (ADR 45)
move-label = Ordner
move-submit = Verschieben
move-choose = Ordner wählen
move-top-level = Oberste Ebene
move-hint = Verschieben ändert, wer die Datei sieht: Sie folgt dem Zugriff ihres neuen Ordners.
move-hint-attachment = An einen Datensatz hochgeladen: Verschiebe sie in einen Ordner, damit sie auch bei den Dokumenten liegt.
