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

# ---- Addresses (ADR 82) ----

nav-addresses = Addresses

home-own = Your email addresses
home-own-text = These addresses are yours. Open one to set its password and to find the settings for your phone or mail program.

provider-included = Included in this suite
provider-included-help = With “Included in this suite” you create your addresses right here and need no other mail provider.

domain-addresses-first = This domain is ready for your email addresses. Create all of them before you change the mail servers, because mail to an address that doesn't exist is refused.
domain-addresses-link = Go to the addresses
domain-service-waiting = The mail service is still setting up this domain. That usually takes a few minutes, and this page shows more records once it is done.
domain-service-by_hand = Someone at the mail service has to finish setting up this domain, which can take until the next working day. You don't need to do anything until then.
domain-service-provider_refused = The mail service could not set up this domain. Please contact the people who run your suite, because trying again won't help.
domain-service-domain_taken = This domain is already in use with the mail service by another organisation. If it belongs to you, please contact the people who run your suite.
domain-service-other = The mail service is not ready with this domain yet. Please look again later.

purpose-ownership = Proof that the domain is yours
check-ownership-ok = We found the record, so nobody else can use this domain here.
check-ownership-missing = Please add this record first. It shows that the domain belongs to you, and only then can the mail service set it up and name the other records.

addresses-intro = Each address goes either to one person, who sets the password themselves, or to the team, which then reads its mail together in the CRM.
addresses-all = All addresses
addresses-used = { $used ->
    [one] { $used } address
   *[other] { $used } addresses
}
addresses-used-of = { $used } of { $limit } in use
addresses-empty = There are no addresses yet. Before you create the first one, add the domain it belongs to and choose “Included in this suite” there.
addresses-none-included = Your suite doesn't include any email addresses at the moment.
addresses-full = All the addresses you have are in use. To create another one, delete an address you no longer need or get more of them.
addresses-more = Get more addresses
addresses-end = All addresses will be deleted together with their mail on { $time }. Until then everything works as usual, and mail you want to keep can be copied to another mailbox with a mail program.

field-address = Address
field-holder = Belongs to
holder-none = Nobody
holder-team = The team
holder-team-choice = The team (shared mailbox in the CRM)
holder-unknown = Someone who is no longer in the team

address-state-ready = Ready
address-state-pending = Being created
address-state-failed = Not created
address-state-deleting = Being deleted
address-state-blocked = Can't send
address-state-unassigned = Not given to anyone
address-state-unconnected = Not connected to the CRM
address-state-no-password = No password yet
address-state-unknown = Unknown

address-add = Create an address
address-create = Create address
address-name-help = Small letters, digits, dots, hyphens and underscores are possible. An address can't be renamed later.
address-holder-help = A person gets a mail and then sets the password themselves, so you never learn it. An address like info or support usually belongs to the team.
address-no-domain = To create an address you first need a domain that is set up for it. Add your domain, choose “Included in this suite” as the provider, and add the record that shows it is yours.
address-no-domain-link = Go to the domains

address-untold = We couldn't send a mail to the person this address belongs to. Please tell them that they can set the password here themselves, under “Your email addresses”.
address-blocked = This address can still receive mail, but the mail provider has stopped it from sending, usually because too much spam went out. Set a new password, check the devices that use the address, and then contact the people who run your suite.
address-deleting = This address and its mail are being deleted.
address-reason-waiting = The mail service is still creating this address, which usually takes a few minutes.
address-reason-provider_refused = The mail provider refused this address. Delete it here and choose another name.
address-reason-other = The mail service is not ready with this address yet. Please look again later.

password-heading = Password
password-first = This address has no password yet. We create a safe one for you and show it once, so have the device or mail program at hand where you want to use it.
password-again = If you have forgotten the password or someone else may know it, you can replace it with a new one. The old one stops working at once, and you have to enter the new one on all your devices.
password-again-confirm = Replace the password? The old one stops working at once on all your devices.
password-not-yet = You can create a password as soon as the address is ready.
password-create = Create password
password-replace = Replace password
password-new-heading = New password for { $address }
password-once = Nobody else knows this password, and we don't keep it. Save it in your password manager or enter it on your device now, because this page can't be shown again.
password-waiting = It can take a few minutes until it works.
password-login = User name
password-done = I have saved it
copy-login = Copy the user name
copy-password = Copy the password

servers-own-text = Enter these servers on your phone or in your mail program. The user name for both is { $login }.
webmail-link = Read mail in the browser

mailbox-heading = Shared mailbox in the CRM
mailbox-none = This address isn't connected to the CRM yet. When you connect it, new mail becomes tickets that everyone who works with the CRM can see. You can limit that to some groups in the CRM, in the settings of the mailbox.
mailbox-none-sending = This address isn't connected to the CRM yet. When you connect it, the apps of the suite can send mail from it, for example invoices and invitations. The CRM doesn't fetch new mail while your organisation doesn't use tickets.
mailbox-waiting = The mailbox is there but still switched off, because the mail provider hadn't accepted the new password yet. Try again in a few minutes to switch it on.
mailbox-connected = This address is connected to the CRM. If the CRM reports that it can't sign in to the mailbox, connect it again here and it gets a new password.
mailbox-connect = Connect to the CRM
mailbox-reconnect = Connect again

manage-heading = Manage
give-heading = Give to someone else
give-confirm = Hand over the address? The current password stops working at once.
give-text = The address keeps its mail, so whoever gets it can read what is already there. The current password stops working at once.
give-button = Give
reset-heading = Reset the password
reset-confirm = Reset the password? The current one stops working on all of the person’s devices at once.
reset-text = The current password stops working at once. The person gets a mail and sets a new one, which you won't learn.
reset-button = Reset password
delete-heading = Delete
delete-text = The address is deleted together with all its mail, and neither can be restored. If you are sure, type { $address } here.
delete-button = Delete address and mail

address-new-subject = { $address } is now yours
address-new-body = You have been given the email address { $address }. Open the following page to create its password and to find the settings for your phone or mail program. Nobody else learns the password.
address-reset-subject = The password of { $address } was reset
address-reset-body = Someone who manages your organisation's addresses has reset the password of { $address }, so mail programs can no longer sign in with the old one. Create a new password on the following page. If you don't know why this happened, ask your admins.
address-moved-subject = { $address } no longer belongs to you
address-moved-body = The email address { $address } has been given to someone else in your organisation. Your password for it no longer works, and the mail in it stays with the address.
ends-subject = Your email addresses are going to end
ends-admins-body = All email addresses that were created in your suite will be deleted together with their mail on { $time }. Until then everything works as usual. Mail that you want to keep can be copied to another mailbox with a mail program.
ends-person-body = The email address { $address } will be deleted together with its mail on { $time }. Until then it works as usual. If you want to keep your mail, copy it to another mailbox with a mail program. The settings for that are on the following page.

command-address-new = Create an email address
command-address-new-keywords = email, address, mailbox, new

service-unavailable = The mail service can't be reached right now. You can still read and send mail as usual, only changes to addresses have to wait a little.
not-offered = Your suite can't create email addresses at the moment.
people-unknown = We couldn't read the list of people just now. Please try again in a moment.
holder-required = Choose who the address is for.
reset-needs-person = Only an address that belongs to a person has a password to reset.
connect-needs-team = Only an address that belongs to the team can be connected to the CRM.
address-domain-required = Choose a domain for the address.
address-name-required = Enter the part before the @ sign.
address-name-invalid = “{ $value }” can't be used in an address. Use small letters without accents, digits, dots, hyphens and underscores, and begin and end with a letter or digit.
address-exists = { $value } exists already. If it isn't given to anyone, you can do that on its page.
address-limit = All the addresses you have are in use, so { $value } wasn't created.
address-withheld = { $value } was deleted not long ago and can't be created again yet.
address-gone = { $value } no longer exists with the mail service.
address-not-ready = { $value } isn't ready yet. Please try again in a few minutes.
address-confirm = Nothing was deleted, because what you typed isn't { $value }.
domain-taken = { $value } is already in use with the mail service by another organisation. If it belongs to you, please contact the people who run your suite.
domain-not-ready = The domain isn't ready yet. Open its page to see what is still missing.
domain-has-addresses = There are still addresses on { $value }. Delete them first if you really want to give up the domain here.
service-refused = The mail service refused { $value }. If this happens again, please contact the people who run your suite.
crm-forbidden = You need the right to set up mailboxes in the CRM for this. An admin can give it to you or connect the address.
crm-refused = The CRM didn't accept the mailbox. Look at its list of mailboxes there, and then try again.
crm-unavailable = The CRM can't be reached right now. Please try again in a moment.
