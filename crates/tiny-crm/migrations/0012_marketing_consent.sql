-- Marketing consent (plan integrations.md, step 2): the current status
-- on the contact, and every change with its proof.

ALTER TABLE contacts ADD COLUMN marketing_consent TEXT NOT NULL DEFAULT 'unknown'
    CHECK (marketing_consent IN ('unknown', 'agreed', 'unsubscribed'));
CREATE INDEX idx_contacts_marketing_consent ON contacts(marketing_consent);

-- Append-only: a correction is a new row. Rows go with the contact.
CREATE TABLE contact_consent_events (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    contact_id    INTEGER NOT NULL REFERENCES contacts(id) ON DELETE CASCADE,
    status        TEXT NOT NULL CHECK (status IN ('unknown', 'agreed', 'unsubscribed')),
    -- The day the person agreed or unsubscribed (YYYY-MM-DD); NULL = not
    -- known. `created_at` is when it was entered here.
    happened_on   TEXT,
    -- Where the consent comes from, in words ("trade fair form 2026").
    source        TEXT NOT NULL DEFAULT '',
    -- The contact's address at that time: consent is for an address.
    email         TEXT NOT NULL DEFAULT '',
    actor_user_id INTEGER,
    actor_label   TEXT NOT NULL DEFAULT '',
    -- 'manual' (web, REST), 'import' or 'address' (taken over from another
    -- contact with the same address); no CHECK, more ways will come.
    origin        TEXT NOT NULL DEFAULT 'manual',
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX idx_contact_consent_events_contact ON contact_consent_events(contact_id, id);

CREATE TRIGGER contact_consent_events_append_only BEFORE UPDATE ON contact_consent_events BEGIN
    SELECT RAISE(ABORT, 'consent events are append-only');
END;

-- Contacts are matched by address for consent, import and mail.
CREATE INDEX idx_contacts_email_key ON contacts(lower(trim(email)));

-- Consent is for an address: a contact that gets an address another
-- contact already has (typed in, imported, created from a mail) takes
-- over what is recorded there, an unsubscribe before anything else. As
-- triggers, so that no way of creating a contact can miss it.
CREATE TRIGGER contacts_consent_insert AFTER INSERT ON contacts
WHEN trim(NEW.email) <> '' AND EXISTS (
    SELECT 1 FROM contacts c WHERE lower(trim(c.email)) = lower(trim(NEW.email)) AND c.id <> NEW.id
    AND (c.marketing_consent = 'unsubscribed' AND NEW.marketing_consent <> 'unsubscribed'
         OR c.marketing_consent = 'agreed' AND NEW.marketing_consent = 'unknown'))
BEGIN
    INSERT INTO contact_consent_events (contact_id, status, happened_on, source, email, actor_user_id, actor_label, origin)
    SELECT NEW.id, e.status, e.happened_on, e.source, trim(NEW.email), e.actor_user_id, e.actor_label, 'address'
    FROM contacts c JOIN contact_consent_events e ON e.contact_id = c.id AND e.status = c.marketing_consent
    WHERE lower(trim(c.email)) = lower(trim(NEW.email)) AND c.id <> NEW.id AND c.marketing_consent <> 'unknown'
    ORDER BY c.marketing_consent = 'unsubscribed' DESC, e.id DESC LIMIT 1;
    UPDATE contacts SET marketing_consent = COALESCE(
        (SELECT status FROM contact_consent_events WHERE contact_id = NEW.id ORDER BY id DESC LIMIT 1), 'unknown')
    WHERE id = NEW.id;
END;
CREATE TRIGGER contacts_consent_email AFTER UPDATE OF email ON contacts
WHEN trim(NEW.email) <> '' AND lower(trim(NEW.email)) <> lower(trim(OLD.email)) AND EXISTS (
    SELECT 1 FROM contacts c WHERE lower(trim(c.email)) = lower(trim(NEW.email)) AND c.id <> NEW.id
    AND (c.marketing_consent = 'unsubscribed' AND NEW.marketing_consent <> 'unsubscribed'
         OR c.marketing_consent = 'agreed' AND NEW.marketing_consent = 'unknown'))
BEGIN
    INSERT INTO contact_consent_events (contact_id, status, happened_on, source, email, actor_user_id, actor_label, origin)
    SELECT NEW.id, e.status, e.happened_on, e.source, trim(NEW.email), e.actor_user_id, e.actor_label, 'address'
    FROM contacts c JOIN contact_consent_events e ON e.contact_id = c.id AND e.status = c.marketing_consent
    WHERE lower(trim(c.email)) = lower(trim(NEW.email)) AND c.id <> NEW.id AND c.marketing_consent <> 'unknown'
    ORDER BY c.marketing_consent = 'unsubscribed' DESC, e.id DESC LIMIT 1;
    UPDATE contacts SET marketing_consent = COALESCE(
        (SELECT status FROM contact_consent_events WHERE contact_id = NEW.id ORDER BY id DESC LIMIT 1), 'unknown')
    WHERE id = NEW.id;
END;
