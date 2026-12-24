-- Quotes, step 3 (plan quotes.md, ADR 64): the deal a quote belongs to,
-- the project made from it, and the suite-wide search.

-- Loose references (ADR 5), no part of the document, so not locked. All
-- versions of a quote share the project: whichever row has it counts.
ALTER TABLE quotes ADD COLUMN crm_deal_id INTEGER;                   -- tiny-crm
ALTER TABLE quotes ADD COLUMN project_id INTEGER;                    -- tiny-projects
CREATE INDEX idx_quotes_deal ON quotes(crm_deal_id);

-- Search (migration 0007): found by number and title. A draft without a
-- number is '#id', as for invoices.
CREATE TRIGGER quotes_search_insert AFTER INSERT ON quotes BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    VALUES ('quote', NEW.id, NEW.id,
            COALESCE(NEW.number || CASE WHEN NEW.version > 1 THEN '-' || NEW.version ELSE '' END, '#' || NEW.id)
            || CASE WHEN NEW.title != '' THEN ' · ' || NEW.title ELSE '' END, '');
END;
CREATE TRIGGER quotes_search_update AFTER UPDATE OF number, version, title ON quotes BEGIN
    UPDATE search_index
    SET title = COALESCE(NEW.number || CASE WHEN NEW.version > 1 THEN '-' || NEW.version ELSE '' END, '#' || NEW.id)
                || CASE WHEN NEW.title != '' THEN ' · ' || NEW.title ELSE '' END
    WHERE kind = 'quote' AND source_id = OLD.id;
END;
CREATE TRIGGER quotes_search_delete AFTER DELETE ON quotes BEGIN
    DELETE FROM search_index WHERE kind = 'quote' AND source_id = OLD.id;
END;

INSERT INTO search_index (kind, record_id, source_id, title, body)
SELECT 'quote', id, id,
       COALESCE(number || CASE WHEN version > 1 THEN '-' || version ELSE '' END, '#' || id)
       || CASE WHEN title != '' THEN ' · ' || title ELSE '' END, ''
FROM quotes;
