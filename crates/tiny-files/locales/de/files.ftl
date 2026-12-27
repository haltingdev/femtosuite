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
folder-delete-confirm = Diesen Ordner mit allem, was darin liegt, in den Papierkorb legen? Von dort lässt er sich eine Zeit lang wiederherstellen.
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
trash-hint = Gelöschte Dateien und Ordner bleiben { $days } Tage hier, danach werden sie endgültig entfernt.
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

## Eindeutige Namen, umbenennen, Ordner verschieben (ADR 80)
quoted-name = „{ $name }“
name-taken = Der Name „{ $name }“ ist in dem Ordner schon vergeben. Dort braucht jede Datei und jeder Ordner einen eigenen Namen, wobei Groß- und Kleinschreibung keinen Unterschied macht. Bitte nimm einen anderen Namen.
folder-into-itself = Ein Ordner lässt sich nicht in sich selbst oder in einen Ordner verschieben, der in ihm liegt.
upload-numbered = { $count ->
    [one] In diesem Ordner war der Name deiner Datei schon vergeben, deshalb wurde sie als { $names } gespeichert und nichts wurde ersetzt.
   *[other] In diesem Ordner waren die Namen von { $count } deiner Dateien schon vergeben, deshalb wurden sie als { $names }{ $more ->
        [0] {""}
       *[other] {" "}und { $more } weitere
    } gespeichert und nichts wurde ersetzt.
} Wenn du eine Datei ersetzen wolltest, öffne ihre Details und lade dort eine neue Version hoch.
restore-numbered = Der alte Name wurde inzwischen von einer anderen Datei oder einem anderen Ordner belegt, deshalb wurde diese Datei als „{ $name }“ wiederhergestellt.
place-button = Umbenennen oder verschieben
rename-label = Name
rename-submit = Umbenennen
move-folder-label = Liegt im Ordner
move-folder-hint = Alles, was im Ordner liegt, wird mit verschoben. Wer ihn sieht, hängt auch von den Ordnern darüber ab und kann sich mit dem neuen Platz ändern.

## Ordner im Papierkorb, Änderungszeit (ADR 81)
folder-delete-name = Ordner „{ $name }“ in den Papierkorb legen
folder-holds-hidden = In diesem Ordner liegt ein anderer, den du nicht sehen darfst, deshalb kannst du ihn nicht löschen. Das kann ein Admin oder jemand, der Zugriff auf alles darin hat.
restore-folder-first = Der Ordner, in den das gehört, liegt selbst im Papierkorb. Bitte stelle zuerst diesen Ordner wieder her.
restore-folder-numbered = Der alte Name wurde inzwischen von einer anderen Datei oder einem anderen Ordner belegt, deshalb wurde dieser Ordner als „{ $name }“ wiederhergestellt.
trash-folder-files = { $count ->
    [0] ohne Dateien
    [one] mit { $count } Datei
   *[other] mit { $count } Dateien
}
trash-purge-folder-confirm = Diesen Ordner mit allen Dateien und Unterordnern darin endgültig löschen? Das lässt sich nicht rückgängig machen.
file-modified = Zuletzt geändert
modified-invalid = Der Zeitpunkt der letzten Änderung, den der Upload nennt, ist nicht lesbar.

## Page "Sync with your computer" (ADR 84). Names in quotes are DriveCraft's own.
sync-title = Mit deinem Computer abgleichen
sync-intro = Du kannst auf deinem Computer einen Ordner haben, der deine Dateien aus tiny files enthält. Was du dort änderst, wird hierher übertragen und umgekehrt, und du kannst auch arbeiten, während du offline bist.
sync-app = Den Abgleich übernimmt DriveCraft, eine kostenlose Open-Source-App, die unabhängig von tiny files entwickelt wird. Du installierst sie einmal auf jedem Computer, der den Ordner haben soll.
sync-untested = Bisher haben wir DriveCraft mit tiny files nur auf einem Mac ausprobiert, unter Windows und Linux hat es noch niemand getestet. Wenn du eines davon benutzt, beginne bitte mit einem Ordner, dessen Dateien du auch noch an einem anderen Ort hast.
sync-install-title = DriveCraft installieren
sync-install = Auf der Downloadseite des Projekts stehen unter „Assets“ die Dateien für alle Systeme. Auf dem Mac brauchst du die Datei mit der Endung .dmg, für Apple-Chips die mit „aarch64“ im Namen und für Intel die mit „x86_64“. Unter Windows ist es die Datei, die auf setup.exe endet, bei den meisten Computern die mit „x64“.
sync-download = Downloadseite öffnen
sync-windows-warning = Die Windows-Version ist noch nicht signiert, deshalb kann Windows beim ersten Start eine Warnung zeigen. Wenn du die Datei von der hier verlinkten Seite heruntergeladen hast, kommst du mit „Weitere Informationen“ und „Trotzdem ausführen“ weiter. Auf einem Computer, den deine Organisation verwaltet, fragst du besser zuerst die zuständige Person.
sync-account-title = Konto hinzufügen
sync-account = Starte DriveCraft, klicke auf „Konto hinzufügen“ und wähle in der Liste „Nextcloud“. tiny files ist zwar kein Nextcloud-Server, versteht aber dieselben Anfragen, und deshalb kann sich DriveCraft auf diesem Weg verbinden.
sync-address-title = Adresse eintragen
sync-address = DriveCraft fragt nach der Serveradresse. Kopiere die folgende Adresse in das Feld und klicke auf „Anmelden“.
sync-copy = Kopieren
sync-copy-label = Die Serveradresse kopieren
sync-copied = Kopiert
sync-allow-title = Verbindung erlauben
sync-allow = Dein Browser öffnet eine Seite, die fragt, ob sich DriveCraft verbinden darf. Gib dem Gerät einen Namen, den du später wiedererkennst, und erlaube die Verbindung, danach macht DriveCraft von selbst weiter. Es bekommt ein eigenes Passwort, das nur für deine Dateien gilt und nicht für die anderen Apps.
sync-folders-title = Ordner auswählen
sync-folders = DriveCraft zeigt dann die Ordner, die du in tiny files siehst. Schalte die aus, die du auf diesem Computer nicht brauchst, und klicke auf „Synchronisierung starten“, denn vorher wird nichts heruntergeladen.
sync-later-title = Wenn der Abgleich läuft
sync-later-changes = Wenn du eine Datei auf deinem Computer speicherst, behält tiny files den bisherigen Inhalt als ältere Version. Dateien, die du dort löschst, kommen hier in den Papierkorb und lassen sich { $days } Tage lang wiederherstellen, während Dateien, die hier gelöscht werden, auch aus dem Ordner auf deinem Computer verschwinden.
sync-later-conflict = Wurde eine Datei gleichzeitig auf deinem Computer und in tiny files geändert, behält DriveCraft beide Fassungen und lässt dich entscheiden, welche bleibt.
sync-later-stopped = Wenn DriveCraft nur meldet, dass die Synchronisierung abgebrochen wurde, ist ihm vielleicht der Zugriff genommen worden. Klicke in DriveCraft auf „Erneut anmelden“ und erlaube die Verbindung noch einmal, dann kommen auch deine Änderungen aus der Zwischenzeit nach.
sync-later-devices = Jeder verbundene Computer steht in deinen Einstellungen. Dort kannst du ihm den Zugriff nehmen, wenn du ihn nicht mehr benutzt oder verloren hast. Die bereits kopierten Dateien bleiben auf dem Computer.
sync-devices = Meine Geräte zeigen
