-- Bank CSV exports (plan bank-matching.md, M2): what a person said each
-- column is, by the file's header, for the next file that has it.
CREATE TABLE bank_csv_formats (
    signature  TEXT PRIMARY KEY,
    fields     TEXT NOT NULL,            -- JSON, one field key per column
    date_order TEXT NOT NULL DEFAULT '', -- 'day_first', 'month_first', or '' if the dates say it
    updated_by TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
