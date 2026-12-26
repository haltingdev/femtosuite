# tiny-mail (ADR 77), English.

nav-domains = Domains

cancel = Cancel
copy = Copy
copied = Copied
copy-name = Copy the name { $name }
copy-value = Copy the value for { $name }

home-heading = Mail
home-nothing = There is nothing here for you yet. This is where the organisation's mail domains are set up, which admins do, and people they gave the right to.

domains-intro = For mail to arrive at your own domain, and for others to trust what you send from it, your domain needs a few DNS records. This page tells you which ones, checks them every day, and writes to the admins when one of them disappears.
domains-all = Your domains
domains-empty = No domain has been added yet. Add the one your email addresses are on, and you will see what is set up already and what is still missing. Looking changes nothing about your mail.
domain-add = Add a domain
domain-edit-heading = Mail provider for { $domain }
domain-name-help = The part of your email addresses after the @ sign, for example example.com. The domain stays with the company where you registered it.

field-domain = Domain
field-provider = Mail provider
field-status = Status
field-checked = Last checked
field-mx = Mail servers (MX)
field-spf = Permitted senders (SPF)
field-dkim = Signing keys (DKIM)

provider-choose = Please choose
provider-other = Another provider
provider-help = The company that keeps your mailboxes. If yours is not in the list, choose “Another provider” and copy the records from its help pages.
mx-help = Your provider names one or more servers that receive your mail. Enter one per line, with the priority in front if the provider gives one.
spf-help = You can paste the whole record your provider shows. Senders you have already permitted stay permitted, because we merge the two into one record.
dkim-help = Enter one key per line, first its name and then its value. Some providers create the keys only after the domain has been added there, in which case you can leave this empty and add them later.

add-and-check = Add and check
save-and-check = Save and check
check-now = Check again
change-provider = Change provider or records
domain-delete = Remove
domain-delete-confirm = Remove { $domain } from this list? Its DNS records and its mail stay as they are, but nobody will be told any more when a record disappears.
checked-at = Last checked { $time }

domain-status-setup = Being set up
domain-status-connected = Connected
domain-status-broken = Needs attention
domain-summary-setup = Some records are still missing or have to change. We look again every half hour, and it can take up to two days until a change is visible everywhere.
domain-summary-connected = Mail for this domain arrives at your provider, and other servers can tell that mail from it is really yours. We check the records once a day and write to the admins if one of them disappears.
domain-summary-broken = A record that was right before is now missing or has changed. Mail may get lost or end up in spam until it is restored.

elsewhere-heading = This domain already receives mail somewhere else
elsewhere-text = As soon as you change the mail servers, new mail goes to the new provider only. Create every existing address there first, move old mail that you want to keep, and change the mail servers last.
dkim-open = The signing keys for this domain have not been entered yet. Without them, more of your mail may end up in spam. You find them in your provider's settings, usually where the domain was added.
dkim-open-link = Enter the keys

records-heading = DNS records
records-how = You change these records where your domain's DNS is managed, which is usually the company you registered it with. Most of them want only the part of the name before your domain, and the @ sign stands for the domain itself.
records-set = Add this
records-remove = Remove this first
record-type = Type
record-name = Name
record-priority = Priority
record-value = Value

record-state-ok = Right
record-state-missing = Missing
record-state-wrong = Has to change
record-state-unknown = Not checked

purpose-receiving = Receiving mail (MX)
purpose-spf = Permitted senders (SPF)
purpose-dkim = Signature (DKIM)
purpose-dmarc = Rule for forged mail (DMARC)

check-unknown = The lookup got no answer just now, so we can't say whether this record is there. Please don't change anything because of this; we will try again by ourselves.
check-receiving-ok = Mail to this domain goes to your provider.
check-receiving-missing = This domain doesn't receive mail yet. Create your addresses at the provider first, because mail to an address that doesn't exist is refused.
check-receiving-wrong = The mail servers entered for this domain are not, or not only, those of your provider. As long as other servers are listed, some of your mail may arrive there.
check-spf-ok = Your provider is permitted to send mail for this domain.
check-spf-missing = Nothing says yet which servers may send mail for this domain, so other servers can't tell your mail from forged mail.
check-spf-wrong = The record has to be replaced, because your provider is not permitted yet or there is more than one. The new one keeps every sender you have permitted so far. A domain may have only one such record, and with two of them neither counts.
check-dkim-ok = Your provider can sign mail from this domain.
check-dkim-missing = With these keys, other servers can verify that a mail was signed by your provider and not changed on its way.
check-dkim-wrong = There is already a record under this name, but it holds a different key from the one your provider uses.
check-dmarc-ok = There is a rule for mail that fails the other checks. We leave your own rule as it is.
check-dmarc-missing = This record tells other servers what to do with mail that only pretends to come from you. The one we suggest changes nothing about delivery, and you can make it stricter once everything else works.
check-dmarc-wrong = There is more than one such record, and other servers then ignore all of them. Keep the one with the rule you want and remove the rest.

servers-heading = Settings for mail programs
servers-text = If you want to read this mail on a phone or in a mail program, these are the servers your provider names. The user name is usually the whole email address.
server-for = Used for
server-host = Server
server-port = Port
server-security = Encryption
server-imap = Receiving (IMAP)
server-smtp = Sending (SMTP)
security-tls = SSL/TLS
security-starttls = STARTTLS

notice-subject = The DNS records of { $domain } need attention
notice-intro = We check the DNS records of { $domain } every day, and something that was right before is now missing or has changed.
notice-receiving = The mail servers (MX) are no longer those of your provider, so mail to this domain may be lost or arrive somewhere else.
notice-spf = The list of permitted senders (SPF) no longer names your provider, so mail from this domain may end up in spam.
notice-dkim = The signing key { $name } can no longer be found as your provider needs it, so mail from this domain may end up in spam.
notice-dmarc = The rule for forged mail (DMARC) is missing or there is more than one, so others can pretend more easily to write from this domain.
notice-what-to-do = If you changed this on purpose, enter the new provider on the following page. Otherwise it shows you which records to restore, and you won't get another mail about the same records.

command-domain-new = Add a mail domain
command-domain-new-keywords = domain, dns, mx, email address

domain-required = Enter a domain.
domain-invalid = “{ $value }” is not a domain that can receive mail. Enter only the part after the @ sign, like example.com.
domain-exists = { $value } has already been added.
provider-required = Choose your mail provider.
provider-unknown = There is no provider “{ $value }”.
mx-required = Enter at least one mail server.
mx-invalid = “{ $value }” is not a mail server. Enter one per line, for example 10 mx1.example.com.
spf-required = Enter the SPF record your provider shows, for example v=spf1 include:spf.example.com ~all.
spf-invalid = “{ $value }” can't be part of an SPF record.
dkim-invalid = The signing key “{ $value }” is not complete. Enter one per line, first its name and then its value.
too-many-records = There can be at most { $max } { $kind } records.
