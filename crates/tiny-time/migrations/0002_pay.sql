-- tiny-time step 2 (ADR 38 amendment): pay models, absences, overtime
-- bookings and closed months with their statements.

-- What an employee is paid, from a date on. The model valid on a day
-- is the one with the latest valid_from on or before it.
CREATE TABLE pay_models (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id              INTEGER NOT NULL,
    valid_from           TEXT NOT NULL,                 -- YYYY-MM-DD
    kind                 TEXT NOT NULL CHECK (kind IN ('hourly', 'fixed')),
    currency             TEXT NOT NULL DEFAULT 'EUR',
    hourly_rate_cents    INTEGER,                       -- hourly
    monthly_salary_cents INTEGER,                       -- fixed
    weekly_minutes       INTEGER,                       -- fixed: contracted hours
    working_days         TEXT NOT NULL DEFAULT '12345', -- ISO weekdays, 1 = Monday
    state                TEXT NOT NULL DEFAULT '',      -- German state for holidays ('' = nationwide only)
    overtime_cap_minutes INTEGER,                       -- per month; NULL = no cap
    created_at           TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (user_id, valid_from)
);

-- Whole or half days away. Vacation and sick days lower the target
-- hours; overtime off doesn't (it uses up the balance).
CREATE TABLE absences (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL,
    date       TEXT NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('vacation', 'sick', 'overtime_off', 'other')),
    half_day   INTEGER NOT NULL DEFAULT 0,
    note       TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (user_id, date)
);

-- Overtime paid out (lowers the balance) in a month.
CREATE TABLE overtime_bookings (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL,
    month      TEXT NOT NULL,                           -- YYYY-MM
    minutes    INTEGER NOT NULL CHECK (minutes > 0),
    note       TEXT NOT NULL DEFAULT '',
    created_by TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_overtime_user_month ON overtime_bookings(user_id, month);

-- A closed month: entries, absences and bookings in it are locked, and
-- the statement is kept as it was at closing (JSON, tiny_time_api::Statement).
CREATE TABLE closed_months (
    user_id   INTEGER NOT NULL,
    month     TEXT NOT NULL,
    statement TEXT NOT NULL,
    closed_by TEXT NOT NULL DEFAULT '',
    closed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (user_id, month)
);
