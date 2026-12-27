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

# ---- Adressen (ADR 82) ----

nav-addresses = Adressen

home-own = Deine E-Mail-Adressen
home-own-text = Diese Adressen gehören dir. Öffne eine davon, um ihr Passwort festzulegen und die Einstellungen für dein Handy oder Mailprogramm zu finden.

provider-included = In dieser Suite enthalten
provider-included-help = Mit „In dieser Suite enthalten“ legst du deine Adressen gleich hier an und brauchst keinen anderen Mailanbieter.

domain-addresses-first = Diese Domain ist bereit für eure E-Mail-Adressen. Lege sie alle an, bevor du die Mailserver änderst, denn Mails an eine Adresse, die es nicht gibt, werden abgewiesen.
domain-addresses-link = Zu den Adressen
domain-service-waiting = Der Maildienst richtet diese Domain noch ein. Das dauert meist ein paar Minuten, und danach zeigt diese Seite weitere Einträge.
domain-service-by_hand = Beim Maildienst muss noch jemand die Einrichtung dieser Domain abschließen, was bis zum nächsten Werktag dauern kann. Bis dahin musst du nichts tun.
domain-service-provider_refused = Der Maildienst konnte diese Domain nicht einrichten. Bitte wende dich an die Betreiber deiner Suite, denn ein neuer Versuch hilft hier nicht.
domain-service-domain_taken = Diese Domain wird beim Maildienst schon von einer anderen Organisation genutzt. Wenn sie euch gehört, wende dich bitte an die Betreiber deiner Suite.
domain-service-other = Der Maildienst ist mit dieser Domain noch nicht fertig. Bitte schau später noch einmal nach.

purpose-ownership = Nachweis, dass die Domain euch gehört
check-ownership-ok = Wir haben den Eintrag gefunden, und damit kann niemand anderes diese Domain hier nutzen.
check-ownership-missing = Bitte lege diesen Eintrag zuerst an. Er zeigt, dass die Domain euch gehört, und erst danach kann der Maildienst sie einrichten und die übrigen Einträge nennen.

addresses-intro = Jede Adresse gehört entweder einer Person, die ihr Passwort selbst festlegt, oder dem Team, das die Mails dann gemeinsam im CRM liest.
addresses-all = Alle Adressen
addresses-used = { $used ->
    [one] { $used } Adresse
   *[other] { $used } Adressen
}
addresses-used-of = { $used } von { $limit } belegt
addresses-empty = Es gibt noch keine Adressen. Bevor du die erste anlegst, füge die Domain hinzu, zu der sie gehört, und wähle dort „In dieser Suite enthalten“.
addresses-none-included = In deiner Suite sind zurzeit keine E-Mail-Adressen enthalten.
addresses-full = Alle eure Adressen sind belegt. Um eine weitere anzulegen, lösche eine, die ihr nicht mehr braucht, oder bestelle mehr davon.
addresses-more = Mehr Adressen bestellen
addresses-end = Alle Adressen werden am { $time } zusammen mit ihren Mails gelöscht. Bis dahin funktioniert alles wie gewohnt, und Mails, die ihr behalten wollt, lassen sich mit einem Mailprogramm in ein anderes Postfach kopieren.

field-address = Adresse
field-holder = Gehört
holder-none = Niemandem
holder-team = Dem Team
holder-team-choice = Dem Team (gemeinsames Postfach im CRM)
holder-unknown = Jemandem, der nicht mehr im Team ist

address-state-ready = Bereit
address-state-pending = Wird angelegt
address-state-failed = Nicht angelegt
address-state-deleting = Wird gelöscht
address-state-blocked = Kann nicht senden
address-state-unassigned = Niemandem zugeordnet
address-state-unconnected = Nicht mit dem CRM verbunden
address-state-no-password = Noch ohne Passwort
address-state-unknown = Unbekannt

address-add = Adresse anlegen
address-create = Adresse anlegen
address-name-help = Möglich sind Kleinbuchstaben, Ziffern, Punkte, Binde- und Unterstriche. Später lässt sich eine Adresse nicht mehr umbenennen.
address-holder-help = Eine Person bekommt eine Mail und legt das Passwort dann selbst fest, sodass du es nie erfährst. Eine Adresse wie info oder support gehört meist dem Team.
address-no-domain = Um eine Adresse anzulegen, brauchst du zuerst eine Domain, die dafür eingerichtet ist. Füge deine Domain hinzu, wähle als Anbieter „In dieser Suite enthalten“ und lege den Eintrag an, der zeigt, dass sie euch gehört.
address-no-domain-link = Zu den Domains

address-untold = Wir konnten der Person, der diese Adresse gehört, keine Mail schicken. Bitte sag ihr, dass sie das Passwort hier unter „Deine E-Mail-Adressen“ selbst festlegen kann.
address-blocked = Diese Adresse empfängt weiterhin Mails, aber der Mailanbieter lässt sie nicht mehr senden, meist weil zu viel Spam verschickt wurde. Lege ein neues Passwort fest, prüfe die Geräte, die die Adresse nutzen, und wende dich dann an die Betreiber deiner Suite.
address-deleting = Diese Adresse und ihre Mails werden gerade gelöscht.
address-reason-waiting = Der Maildienst legt diese Adresse noch an, was meist ein paar Minuten dauert.
address-reason-provider_refused = Der Mailanbieter hat diese Adresse abgelehnt. Lösche sie hier und wähle einen anderen Namen.
address-reason-other = Der Maildienst ist mit dieser Adresse noch nicht fertig. Bitte schau später noch einmal nach.

password-heading = Passwort
password-first = Diese Adresse hat noch kein Passwort. Wir erzeugen ein sicheres für dich und zeigen es einmal an, also halte am besten das Gerät oder Mailprogramm bereit, mit dem du sie nutzen willst.
password-again = Wenn du das Passwort vergessen hast oder jemand anderes es kennen könnte, kannst du es durch ein neues ersetzen. Das alte gilt dann sofort nicht mehr, und du musst das neue auf allen deinen Geräten eintragen.
password-again-confirm = Passwort ersetzen? Das alte gilt dann auf allen deinen Geräten sofort nicht mehr.
password-not-yet = Sobald die Adresse bereit ist, kannst du ein Passwort erzeugen.
password-create = Passwort erzeugen
password-replace = Passwort ersetzen
password-new-heading = Neues Passwort für { $address }
password-once = Niemand sonst kennt dieses Passwort, und wir bewahren es nicht auf. Speichere es in deinem Passwortmanager oder trage es gleich auf deinem Gerät ein, denn diese Seite lässt sich nicht noch einmal anzeigen.
password-waiting = Es kann ein paar Minuten dauern, bis es gilt.
password-login = Benutzername
password-done = Ich habe es gespeichert
copy-login = Benutzernamen kopieren
copy-password = Passwort kopieren

servers-own-text = Trage diese Server auf deinem Handy oder in deinem Mailprogramm ein. Der Benutzername ist bei beiden { $login }.
webmail-link = Mails im Browser lesen

mailbox-heading = Gemeinsames Postfach im CRM
mailbox-none = Diese Adresse ist noch nicht mit dem CRM verbunden. Wenn du sie verbindest, werden neue Mails zu Tickets, die alle sehen, die mit dem CRM arbeiten. In den Einstellungen des Postfachs im CRM kannst du das auf einzelne Gruppen beschränken.
mailbox-none-sending = Diese Adresse ist noch nicht mit dem CRM verbunden. Wenn du sie verbindest, können die Apps der Suite aus ihr Mails verschicken, zum Beispiel Rechnungen und Einladungen. Neue Mails holt das CRM nicht ab, solange deine Organisation keine Tickets benutzt.
mailbox-waiting = Das Postfach ist da, aber noch ausgeschaltet, weil der Mailanbieter das neue Passwort noch nicht übernommen hatte. Versuche es in ein paar Minuten noch einmal, um es einzuschalten.
mailbox-connected = Diese Adresse ist mit dem CRM verbunden. Falls das CRM meldet, dass es sich nicht am Postfach anmelden kann, verbinde sie hier neu, und sie bekommt ein neues Passwort.
mailbox-connect = Mit dem CRM verbinden
mailbox-reconnect = Neu verbinden

manage-heading = Verwalten
give-heading = Jemand anderem geben
give-confirm = Adresse übergeben? Das bisherige Passwort gilt sofort nicht mehr.
give-text = Die Adresse behält ihre Mails, sodass die neue Person auch lesen kann, was schon da ist. Das bisherige Passwort gilt sofort nicht mehr.
give-button = Übergeben
reset-heading = Passwort zurücksetzen
reset-confirm = Passwort zurücksetzen? Das bisherige gilt auf allen Geräten der Person sofort nicht mehr.
reset-text = Das bisherige Passwort gilt sofort nicht mehr. Die Person bekommt eine Mail und legt ein neues fest, das du nicht erfährst.
reset-button = Passwort zurücksetzen
delete-heading = Löschen
delete-text = Die Adresse wird mit allen ihren Mails gelöscht, und beides lässt sich nicht wiederherstellen. Wenn du sicher bist, tippe hier { $address } ein.
delete-button = Adresse und Mails löschen

address-new-subject = { $address } gehört jetzt dir
address-new-body = Du hast die E-Mail-Adresse { $address } bekommen. Öffne die folgende Seite, um ihr Passwort zu erzeugen und die Einstellungen für dein Handy oder Mailprogramm zu finden. Niemand sonst erfährt das Passwort.
address-reset-subject = Das Passwort von { $address } wurde zurückgesetzt
address-reset-body = Jemand, der die Adressen eurer Organisation verwaltet, hat das Passwort von { $address } zurückgesetzt, sodass sich Mailprogramme mit dem alten nicht mehr anmelden können. Erzeuge auf der folgenden Seite ein neues Passwort. Wenn du nicht weißt, warum das passiert ist, frag eure Admins.
address-moved-subject = { $address } gehört nicht mehr dir
address-moved-body = Die E-Mail-Adresse { $address } wurde jemand anderem in eurer Organisation gegeben. Dein Passwort dafür gilt nicht mehr, und die Mails darin bleiben bei der Adresse.
ends-subject = Eure E-Mail-Adressen enden bald
ends-admins-body = Alle E-Mail-Adressen, die in eurer Suite angelegt wurden, werden am { $time } zusammen mit ihren Mails gelöscht. Bis dahin funktioniert alles wie gewohnt. Mails, die ihr behalten wollt, lassen sich mit einem Mailprogramm in ein anderes Postfach kopieren.
ends-person-body = Die E-Mail-Adresse { $address } wird am { $time } zusammen mit ihren Mails gelöscht. Bis dahin funktioniert sie wie gewohnt. Wenn du deine Mails behalten willst, kopiere sie mit einem Mailprogramm in ein anderes Postfach. Die Einstellungen dafür stehen auf der folgenden Seite.

command-address-new = E-Mail-Adresse anlegen
command-address-new-keywords = email, adresse, postfach, neu

service-unavailable = Der Maildienst ist gerade nicht erreichbar. Mails lesen und schreiben kannst du wie gewohnt, nur Änderungen an Adressen müssen einen Moment warten.
not-offered = In deiner Suite lassen sich zurzeit keine E-Mail-Adressen anlegen.
people-unknown = Wir konnten die Liste der Personen gerade nicht laden. Bitte versuche es gleich noch einmal.
holder-required = Wähle aus, für wen die Adresse ist.
reset-needs-person = Nur bei einer Adresse, die einer Person gehört, lässt sich das Passwort zurücksetzen.
connect-needs-team = Nur eine Adresse, die dem Team gehört, lässt sich mit dem CRM verbinden.
address-domain-required = Wähle eine Domain für die Adresse.
address-name-required = Gib den Teil vor dem @-Zeichen ein.
address-name-invalid = „{ $value }“ geht in einer Adresse nicht. Nimm Kleinbuchstaben ohne Umlaute, Ziffern, Punkte, Binde- und Unterstriche, und beginne und ende mit einem Buchstaben oder einer Ziffer.
address-exists = { $value } gibt es schon. Falls sie niemandem zugeordnet ist, kannst du das auf ihrer Seite nachholen.
address-limit = Alle eure Adressen sind belegt, deshalb wurde { $value } nicht angelegt.
address-withheld = { $value } wurde vor Kurzem gelöscht und lässt sich noch nicht wieder anlegen.
address-gone = { $value } gibt es beim Maildienst nicht mehr.
address-not-ready = { $value } ist noch nicht bereit. Bitte versuche es in ein paar Minuten noch einmal.
address-confirm = Es wurde nichts gelöscht, weil deine Eingabe nicht { $value } ist.
domain-taken = { $value } wird beim Maildienst schon von einer anderen Organisation genutzt. Wenn die Domain euch gehört, wende dich bitte an die Betreiber deiner Suite.
domain-not-ready = Die Domain ist noch nicht bereit. Auf ihrer Seite siehst du, was noch fehlt.
domain-has-addresses = Auf { $value } gibt es noch Adressen. Lösche sie zuerst, wenn du die Domain hier wirklich aufgeben willst.
service-refused = Der Maildienst hat { $value } abgelehnt. Wenn das wieder passiert, wende dich bitte an die Betreiber deiner Suite.
crm-forbidden = Dafür brauchst du im CRM das Recht, Postfächer einzurichten. Ein Admin kann es dir geben oder die Adresse selbst verbinden.
crm-refused = Das CRM hat das Postfach nicht angenommen. Sieh dort in der Liste der Postfächer nach und versuche es dann noch einmal.
crm-unavailable = Das CRM ist gerade nicht erreichbar. Bitte versuche es gleich noch einmal.
