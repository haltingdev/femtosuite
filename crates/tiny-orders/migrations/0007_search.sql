-- Suite-wide search (plan docs/plans/search.md, tiny_core::search).
-- Order lines are indexed as 'order_line' with record_id = their order.
-- An invoice is titled by its number (drafts have none yet: '#id').

CREATE VIRTUAL TABLE search_index USING fts5(
    kind UNINDEXED,
    record_id UNINDEXED,
    source_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER orders_search_insert AFTER INSERT ON orders BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body) VALUES ('order', NEW.id, NEW.id, NEW.external_id, NEW.customer_email);
END;
CREATE TRIGGER orders_search_update AFTER UPDATE OF external_id, customer_email ON orders BEGIN
    DELETE FROM search_index WHERE kind = 'order' AND source_id = OLD.id;
    INSERT INTO search_index (kind, record_id, source_id, title, body) VALUES ('order', NEW.id, NEW.id, NEW.external_id, NEW.customer_email);
    UPDATE search_index SET title = NEW.external_id WHERE kind = 'order_line' AND record_id = NEW.id;
END;
CREATE TRIGGER orders_search_delete AFTER DELETE ON orders BEGIN
    DELETE FROM search_index WHERE kind IN ('order', 'order_line') AND record_id = OLD.id;
END;

CREATE TRIGGER order_lines_search_insert AFTER INSERT ON order_lines BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'order_line', NEW.order_id, NEW.id, o.external_id, NEW.name || ' ' || NEW.sku FROM orders o WHERE o.id = NEW.order_id;
END;
CREATE TRIGGER order_lines_search_delete AFTER DELETE ON order_lines BEGIN
    DELETE FROM search_index WHERE kind = 'order_line' AND source_id = OLD.id;
END;

CREATE TRIGGER invoices_search_insert AFTER INSERT ON invoices BEGIN
    INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'invoice', NEW.id, NEW.id, COALESCE(NEW.number, '#' || NEW.id), o.customer_email || ' ' || o.external_id
    FROM orders o WHERE o.id = NEW.order_id;
END;
CREATE TRIGGER invoices_search_update AFTER UPDATE OF number ON invoices BEGIN
    UPDATE search_index SET title = COALESCE(NEW.number, '#' || NEW.id) WHERE kind = 'invoice' AND source_id = OLD.id;
END;
CREATE TRIGGER invoices_search_delete AFTER DELETE ON invoices BEGIN
    DELETE FROM search_index WHERE kind = 'invoice' AND source_id = OLD.id;
END;

INSERT INTO search_index (kind, record_id, source_id, title, body) SELECT 'order', id, id, external_id, customer_email FROM orders;
INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'order_line', l.order_id, l.id, o.external_id, l.name || ' ' || l.sku FROM order_lines l JOIN orders o ON o.id = l.order_id;
INSERT INTO search_index (kind, record_id, source_id, title, body)
    SELECT 'invoice', i.id, i.id, COALESCE(i.number, '#' || i.id), o.customer_email || ' ' || o.external_id FROM invoices i JOIN orders o ON o.id = i.order_id;
