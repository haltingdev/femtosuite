-- Tiny Orders: initial schema
--
-- Orders are synced from an external orders API (ADR 13); the external
-- system is the source of truth and `external_id` is the upsert key.
-- crm_contact_id is a *loose* reference to a contact in tiny-crm
-- (separate app/database), matched by email at sync time and resolved
-- at read time via tiny-crm's REST API (see src/crm.rs). Invoices are
-- managed locally, one per order.

CREATE TABLE orders (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    external_id    TEXT NOT NULL UNIQUE,
    customer_email TEXT NOT NULL,
    crm_contact_id INTEGER, -- loose reference to tiny-crm, no FK
    status         TEXT NOT NULL DEFAULT 'pending'
                   CHECK (status IN ('pending', 'completed', 'refunded', 'cancelled')),
    total_cents    INTEGER NOT NULL DEFAULT 0,
    currency       TEXT NOT NULL DEFAULT 'USD',
    ordered_at     TEXT NOT NULL,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE order_lines (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    order_id         INTEGER NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    sku              TEXT NOT NULL DEFAULT '',
    name             TEXT NOT NULL,
    quantity         INTEGER NOT NULL,
    unit_price_cents INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE invoices (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    order_id     INTEGER NOT NULL UNIQUE REFERENCES orders(id) ON DELETE CASCADE,
    number       TEXT NOT NULL UNIQUE,
    status       TEXT NOT NULL DEFAULT 'draft'
                 CHECK (status IN ('draft', 'sent', 'paid', 'cancelled')),
    amount_cents INTEGER NOT NULL DEFAULT 0,
    issued_at    TEXT NOT NULL, -- YYYY-MM-DD
    due_date     TEXT NOT NULL, -- YYYY-MM-DD
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_orders_contact ON orders(crm_contact_id);
CREATE INDEX idx_orders_status ON orders(status);
CREATE INDEX idx_orders_ordered_at ON orders(ordered_at);
CREATE INDEX idx_lines_order ON order_lines(order_id);
CREATE INDEX idx_invoices_status ON invoices(status);
