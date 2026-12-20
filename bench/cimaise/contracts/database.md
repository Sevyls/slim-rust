# Database contracts: characterization in progress

Reference revision: `bd52e76ec3a7ecdc6b0194bceb4f4969bc07a7fd`.
This is partial evidence for Phase 0, not a complete schema or migration
compatibility assessment.

## Schema sources and observed differences

The reference has separate
[SQLite](../php/database/schema.sqlite.sql) and
[MySQL](../php/database/schema.mysql.sql) installation schemas, plus nine
version pairs under [migrations](../php/database/migrations/). Table names
match across the two static schema inventories, but equality of definitions,
installed databases and upgrade histories is not established.

Executing the SQLite installation schema against a disposable in-memory PDO
database created 50 non-internal tables, 107 non-internal named indexes and
two triggers. No existing site database or files were used. The MySQL schema
has not yet been executed against a server for comparison.

Differences that a shared Rust storage layer must not erase include:

- SQLite `users.email` is `TEXT` with a unique constraint, while MySQL uses
  `VARCHAR(255)` with a unique key and `utf8mb4_unicode_ci` collation.
  Their length and comparison semantics require backend-specific tests.
- SQLite `users.updated_at` is plain `TEXT` with no users update trigger in
  the installation schema; MySQL declares `DATETIME NULL ON UPDATE
  CURRENT_TIMESTAMP`. A port must not assume identical automatic updates.
- SQLite `categories.parent_id` has a self-referencing foreign key with
  `ON DELETE SET NULL`; the MySQL categories `CREATE TABLE` definition has an
  index on that field but no foreign key there. Verify the complete installed
  MySQL schema and migrations before drawing a runtime conclusion.
- SQLite stores template `settings` and `libs` as `TEXT`; MySQL declares
  `JSON`. Test invalid JSON, nulls and round trips on each engine rather than
  presuming identical acceptance.
- Both definitions link `custom_templates.plugin_slug` to `plugin_status`
  with `ON DELETE SET NULL`, but SQLite declares it in the table definition
  and MySQL adds it later. The SQLite schema also has an update trigger for
  custom templates; MySQL uses `ON UPDATE CURRENT_TIMESTAMP`.

These are examples discovered from the schema, not a complete difference
list. In particular, do not infer equal collations, keys, defaults, checks,
foreign keys, timestamp behavior or transaction semantics from matching
table names.

## Connection behavior

[Database.php](../php/app/Support/Database.php) enables SQLite foreign keys,
sets a 30-second busy timeout and selects WAL mode with retry. Both PDO
backends disable emulated prepares. MySQL establishes the configured charset
and collation and may connect to a validated pinned address; installer and
runtime host validation must be traced together before porting. Direct PDO
transactions are not necessarily covered by the same retry wrapper as
`Database::query` and `Database::execute`.

## Remaining work

Compare every column, index, unique constraint, foreign key, trigger and
default against actual isolated installations on both supported backends.
Replay all migrations in their actual updater order, including interrupted and
failed updates. Characterize every cross-file/database transaction, rollback,
lock and retry before approving G0; do not treat the preliminary observations
above as a complete storage design.
