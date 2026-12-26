# tiny-mail (ADR 77), Deutsch.

nav-domains = Domains

cancel = Abbrechen
copy = Kopieren
copied = Kopiert
copy-name = Den Namen { $name } kopieren
copy-value = Den Wert für { $name } kopieren

home-heading = Mail
home-nothing = Hier gibt es für dich noch nichts zu tun. An dieser Stelle werden die Mail-Domains der Organisation eingerichtet, und das übernehmen Admins oder Personen, denen sie das Recht dazu gegeben haben.

domains-intro = Damit Mails an deiner eigenen Domain ankommen und andere deinen Mails vertrauen, braucht die Domain einige DNS-Einträge. Diese Seite sagt dir, welche das sind, prüft sie jeden Tag und schreibt den Admins, wenn einer davon verschwindet.
domains-all = Deine Domains
domains-empty = Es ist noch keine Domain eingetragen. Füge die hinzu, auf der deine E-Mail-Adressen liegen, dann siehst du, was schon eingerichtet ist und was noch fehlt. Das Nachsehen ändert nichts an deinen Mails.
domain-add = Domain hinzufügen
domain-edit-heading = Mail-Anbieter für { $domain }
domain-name-help = Der Teil deiner E-Mail-Adressen nach dem @-Zeichen, zum Beispiel example.com. Die Domain bleibt bei der Firma, bei der du sie registriert hast.

field-domain = Domain
field-provider = Mail-Anbieter
field-status = Status
field-checked = Zuletzt geprüft
field-mx = Mailserver (MX)
field-spf = Erlaubte Absender (SPF)
field-dkim = Signaturschlüssel (DKIM)

provider-choose = Bitte auswählen
provider-other = Anderer Anbieter
provider-help = Die Firma, bei der deine Postfächer liegen. Wenn deine nicht in der Liste steht, wähle „Anderer Anbieter“ und übernimm die Einträge aus deren Hilfeseiten.
mx-help = Dein Anbieter nennt einen oder mehrere Server, die deine Mails annehmen. Trage einen pro Zeile ein und stelle die Priorität voran, wenn der Anbieter eine angibt.
spf-help = Du kannst den ganzen Eintrag einfügen, den dein Anbieter anzeigt. Absender, die du schon erlaubt hast, bleiben erlaubt, denn wir führen beides zu einem Eintrag zusammen.
dkim-help = Trage einen Schlüssel pro Zeile ein, zuerst den Namen und dann den Wert. Manche Anbieter erzeugen die Schlüssel erst, wenn die Domain dort hinzugefügt ist. Dann kannst du das Feld leer lassen und sie später ergänzen.

add-and-check = Hinzufügen und prüfen
save-and-check = Speichern und prüfen
check-now = Noch einmal prüfen
change-provider = Anbieter oder Einträge ändern
domain-delete = Entfernen
domain-delete-confirm = { $domain } aus dieser Liste entfernen? Die DNS-Einträge und die Mails bleiben, wie sie sind, aber niemand erfährt mehr davon, wenn ein Eintrag verschwindet.
checked-at = Zuletzt geprüft { $time }

domain-status-setup = Wird eingerichtet
domain-status-connected = Verbunden
domain-status-broken = Braucht Aufmerksamkeit
domain-summary-setup = Einige Einträge fehlen noch oder müssen geändert werden. Wir sehen jede halbe Stunde wieder nach, und es kann bis zu zwei Tage dauern, bis eine Änderung überall sichtbar ist.
domain-summary-connected = Mails an diese Domain kommen bei deinem Anbieter an, und andere Server können erkennen, dass Mails von ihr wirklich von euch stammen. Wir prüfen die Einträge einmal am Tag und schreiben den Admins, wenn einer davon verschwindet.
domain-summary-broken = Ein Eintrag, der schon einmal gestimmt hat, fehlt jetzt oder wurde geändert. Bis er wiederhergestellt ist, können Mails verloren gehen oder im Spam landen.

elsewhere-heading = Diese Domain empfängt ihre Mails bisher woanders
elsewhere-text = Sobald du die Mailserver änderst, gehen neue Mails nur noch an den neuen Anbieter. Lege dort zuerst alle bestehenden Adressen an, ziehe alte Mails um, die du behalten möchtest, und ändere die Mailserver zuletzt.
dkim-open = Die Signaturschlüssel für diese Domain sind noch nicht eingetragen. Ohne sie landen deine Mails eher im Spam. Du findest sie in den Einstellungen deines Anbieters, meist dort, wo die Domain hinzugefügt wurde.
dkim-open-link = Schlüssel eintragen

records-heading = DNS-Einträge
records-how = Diese Einträge änderst du dort, wo das DNS deiner Domain verwaltet wird, also meist bei der Firma, bei der du sie registriert hast. Die meisten erwarten nur den Teil des Namens vor deiner Domain, und das @-Zeichen steht für die Domain selbst.
records-set = Das kommt hinzu
records-remove = Das muss vorher weg
record-type = Typ
record-name = Name
record-priority = Priorität
record-value = Wert

record-state-ok = Stimmt
record-state-missing = Fehlt
record-state-wrong = Muss geändert werden
record-state-unknown = Nicht geprüft

purpose-receiving = Mails empfangen (MX)
purpose-spf = Erlaubte Absender (SPF)
purpose-dkim = Signatur (DKIM)
purpose-dmarc = Regel für gefälschte Mails (DMARC)

check-unknown = Auf die Anfrage kam gerade keine Antwort, deshalb können wir nicht sagen, ob es diesen Eintrag gibt. Bitte ändere deswegen nichts, wir versuchen es von selbst noch einmal.
check-receiving-ok = Mails an diese Domain gehen an deinen Anbieter.
check-receiving-missing = Diese Domain empfängt noch keine Mails. Lege zuerst deine Adressen beim Anbieter an, denn Mails an eine Adresse, die es nicht gibt, werden abgewiesen.
check-receiving-wrong = Für diese Domain sind nicht oder nicht nur die Mailserver deines Anbieters eingetragen. Solange andere Server dabeistehen, kann ein Teil deiner Mails dort ankommen.
check-spf-ok = Dein Anbieter darf Mails für diese Domain verschicken.
check-spf-missing = Bisher steht nirgends, welche Server Mails für diese Domain verschicken dürfen, deshalb können andere Server deine Mails nicht von gefälschten unterscheiden.
check-spf-wrong = Der Eintrag muss ersetzt werden, weil dein Anbieter darin noch nicht erlaubt ist oder weil es mehrere gibt. Der neue behält alle Absender, die du bisher erlaubt hast. Eine Domain darf nur einen solchen Eintrag haben, bei zweien gilt keiner von beiden.
check-dkim-ok = Dein Anbieter kann Mails von dieser Domain signieren.
check-dkim-missing = Mit diesen Schlüsseln können andere Server prüfen, dass eine Mail von deinem Anbieter signiert und unterwegs nicht verändert wurde.
check-dkim-wrong = Unter diesem Namen gibt es schon einen Eintrag, aber darin steht ein anderer Schlüssel als der, den dein Anbieter verwendet.
check-dmarc-ok = Es gibt eine Regel für Mails, die bei den anderen Prüfungen durchfallen. Deine eigene Regel lassen wir, wie sie ist.
check-dmarc-missing = Dieser Eintrag sagt anderen Servern, was sie mit Mails tun sollen, die nur vorgeben, von dir zu kommen. Unser Vorschlag ändert nichts an der Zustellung, und du kannst ihn verschärfen, sobald alles andere funktioniert.
check-dmarc-wrong = Es gibt mehr als einen solchen Eintrag, und andere Server beachten dann keinen davon. Behalte den mit der Regel, die du möchtest, und entferne die übrigen.

servers-heading = Einstellungen für Mailprogramme
servers-text = Wenn du diese Mails auf dem Handy oder in einem Mailprogramm lesen möchtest, sind das die Server, die dein Anbieter dafür nennt. Der Benutzername ist meist die ganze E-Mail-Adresse.
server-for = Wofür
server-host = Server
server-port = Port
server-security = Verschlüsselung
server-imap = Empfangen (IMAP)
server-smtp = Senden (SMTP)
security-tls = SSL/TLS
security-starttls = STARTTLS

notice-subject = Die DNS-Einträge von { $domain } brauchen Aufmerksamkeit
notice-intro = Wir prüfen die DNS-Einträge von { $domain } jeden Tag, und etwas, das schon einmal gestimmt hat, fehlt jetzt oder wurde geändert.
notice-receiving = Die Mailserver (MX) sind nicht mehr die deines Anbieters, deshalb können Mails an diese Domain verloren gehen oder woanders ankommen.
notice-spf = In der Liste der erlaubten Absender (SPF) steht dein Anbieter nicht mehr, deshalb können Mails von dieser Domain im Spam landen.
notice-dkim = Der Signaturschlüssel { $name } ist nicht mehr so zu finden, wie dein Anbieter ihn braucht, deshalb können Mails von dieser Domain im Spam landen.
notice-dmarc = Die Regel für gefälschte Mails (DMARC) fehlt oder es gibt mehrere davon, deshalb können andere sich leichter als diese Domain ausgeben.
notice-what-to-do = Wenn du das absichtlich geändert hast, trage auf der folgenden Seite den neuen Anbieter ein. Sonst zeigt sie dir, welche Einträge du wiederherstellen musst. Zu denselben Einträgen bekommst du keine weitere Mail.

command-domain-new = Mail-Domain hinzufügen
command-domain-new-keywords = domain, dns, mx, e-mail-adresse

domain-required = Gib eine Domain ein.
domain-invalid = „{ $value }“ ist keine Domain, die Mails empfangen kann. Gib nur den Teil nach dem @-Zeichen ein, zum Beispiel example.com.
domain-exists = { $value } ist schon eingetragen.
provider-required = Wähle deinen Mail-Anbieter aus.
provider-unknown = Einen Anbieter „{ $value }“ gibt es nicht.
mx-required = Trage mindestens einen Mailserver ein.
mx-invalid = „{ $value }“ ist kein Mailserver. Trage einen pro Zeile ein, zum Beispiel 10 mx1.example.com.
spf-required = Trage den SPF-Eintrag ein, den dein Anbieter anzeigt, zum Beispiel v=spf1 include:spf.example.com ~all.
spf-invalid = „{ $value }“ kann nicht Teil eines SPF-Eintrags sein.
dkim-invalid = Der Signaturschlüssel „{ $value }“ ist nicht vollständig. Trage einen pro Zeile ein, zuerst den Namen und dann den Wert.
too-many-records = Es sind höchstens { $max } { $kind }-Einträge möglich.
