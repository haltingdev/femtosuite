-- Where this instance keeps its blobs in the store (ADR 67). Every
-- instance has a prefix of its own, so two of them can share a bucket
-- without removing each other's contents. An instance that already has
-- files keeps the keys without a prefix it has used so far.
CREATE TABLE blob_store (
    id     INTEGER PRIMARY KEY CHECK (id = 1),
    prefix TEXT NOT NULL
);

INSERT INTO blob_store (id, prefix)
SELECT 1, CASE WHEN EXISTS (SELECT 1 FROM file_versions) THEN '' ELSE 'i/' || lower(hex(randomblob(16))) END;
