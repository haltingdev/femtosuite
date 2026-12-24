-- User display preferences (i18n plan step 3): the settings page stores
-- the preferred locale and time zone on the user; the session response
-- carries them, and every app's auth middleware applies them ahead of
-- the language-switch cookie and Accept-Language. NULL = no preference.

ALTER TABLE users ADD COLUMN locale TEXT;
ALTER TABLE users ADD COLUMN time_zone TEXT;
