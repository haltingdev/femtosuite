-- Events from before the search was built (0004) are found by their title
-- only. The app writes the rest from their source once, at its next start,
-- and takes them off this list.
CREATE TABLE search_to_fill (
    event_id INTEGER PRIMARY KEY REFERENCES events(id) ON DELETE CASCADE
);
INSERT INTO search_to_fill (event_id) SELECT id FROM events WHERE search_text = '';
