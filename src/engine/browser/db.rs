//! Browser database work.
//!
//! Implements the standard database procedure B-06, the read-only counting
//! of B-07, and the row-level rules B-21 (Chromium cookies), B-22 and B-23
//! (Chromium browsing and download history, in one transaction per B-24) and
//! B-41 (Firefox cookies), with the keep rule B-50.
//!
//! B-05: SQLite is the bundled, statically linked library. A database file
//! is never deleted, renamed or copied, and its companion files are never
//! touched by hand. B-06 step 7: no statement here changes `journal_mode`,
//! `user_version`, the schema, or a table the rule does not name.

use std::cell::Cell;
use std::path::Path;
use std::time::Duration;

use rusqlite::types::Value;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use serde::Serialize;

use super::keep::host_is_kept;

/// The result of a row-level rule (B-45).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum DbOutcome {
    /// `cleaned`
    Cleaned,
    /// `cleaned, not compacted`: the rows are gone but `VACUUM` failed.
    CleanedNotCompacted,
    /// `skipped: in use`
    SkippedInUse,
    /// `skipped: unknown format`
    SkippedUnknownFormat,
    /// `failed: check`
    FailedCheck,
    /// `failed: <error>`
    Failed(String),
}

impl std::fmt::Display for DbOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbOutcome::Cleaned => f.write_str("cleaned"),
            DbOutcome::CleanedNotCompacted => f.write_str("cleaned, not compacted"),
            DbOutcome::SkippedInUse => f.write_str("skipped: in use"),
            DbOutcome::SkippedUnknownFormat => f.write_str("skipped: unknown format"),
            DbOutcome::FailedCheck => f.write_str("failed: check"),
            DbOutcome::Failed(error) => write!(f, "failed: {error}"),
        }
    }
}

impl DbOutcome {
    /// True if rows were removed and committed.
    pub fn is_cleaned(&self) -> bool {
        matches!(self, DbOutcome::Cleaned | DbOutcome::CleanedNotCompacted)
    }
}

/// What a database run did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DbRun {
    /// The result.
    pub outcome: DbOutcome,
    /// Rows removed (0 unless cleaned).
    pub rows_removed: u64,
    /// The schema version the database states about itself, for the log.
    pub schema_version: Option<String>,
}

impl DbRun {
    fn stopped(outcome: DbOutcome) -> DbRun {
        DbRun {
            outcome,
            rows_removed: 0,
            schema_version: None,
        }
    }
}

/// What a read-only look at a database gave (B-07).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum DbCount {
    /// The rule applies; this many rows would be removed.
    Rows(u64),
    /// `SQLITE_BUSY`: the row shows "in use".
    InUse,
    /// The file is missing, is not a database or fails the structure check:
    /// the row is not offered (B-11).
    NotOffered,
}

fn is_busy(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

/// Runs one statement and reads its rows to the end without using them.
fn run(conn: &Connection, sql: &str) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(sql)?;
    let mut rows = statement.query([])?;
    while rows.next()?.is_some() {}
    Ok(())
}

fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Column names of a table through `PRAGMA table_info`; empty if there is no
/// such table.
fn columns(conn: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare(&format!("PRAGMA table_info({})", quote_identifier(table)))?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(names)
}

fn has_table(conn: &Connection, table: &str) -> rusqlite::Result<bool> {
    Ok(!columns(conn, table)?.is_empty())
}

fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    Ok(columns(conn, table)?
        .iter()
        .any(|c| c.eq_ignore_ascii_case(column)))
}

fn table_names(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(names)
}

fn count_rows(conn: &Connection, table: &str) -> rusqlite::Result<u64> {
    conn.query_row(
        &format!("SELECT COUNT(*) FROM {}", quote_identifier(table)),
        [],
        |row| row.get::<_, i64>(0),
    )
    .map(|n| u64::try_from(n).unwrap_or(0))
}

/// One rule for the standard procedure: its structure check and its
/// statements.
trait DbRule {
    /// B-06 step 2. `Ok(false)` means "unknown format".
    fn structure_ok(&self, conn: &Connection) -> rusqlite::Result<bool>;
    /// B-06 step 4, inside the transaction. Returns the rows removed.
    fn statements(&self, conn: &Connection) -> rusqlite::Result<u64>;
    /// Rows the statements would remove, for the scan (B-07).
    fn count(&self, conn: &Connection) -> rusqlite::Result<u64>;
    /// The schema version to log, if the rule knows where it is stored.
    fn schema_version(&self, _conn: &Connection) -> Option<String> {
        None
    }
}

/// The standard database procedure B-06.
fn standard_procedure(path: &Path, rule: &dyn DbRule) -> DbRun {
    let busy_or = |error: &rusqlite::Error, otherwise: DbOutcome| {
        if is_busy(error) {
            DbOutcome::SkippedInUse
        } else {
            otherwise
        }
    };
    // Step 1: read-write, never create, busy timeout 0.
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = match Connection::open_with_flags(path, flags) {
        Ok(conn) => conn,
        Err(e) => return DbRun::stopped(busy_or(&e, DbOutcome::Failed(e.to_string()))),
    };
    if let Err(e) = conn.busy_timeout(Duration::ZERO) {
        return DbRun::stopped(busy_or(&e, DbOutcome::Failed(e.to_string())));
    }
    // Step 2: the structure check. A file that is not a database fails here.
    match rule.structure_ok(&conn) {
        Ok(true) => {}
        Ok(false) => return DbRun::stopped(DbOutcome::SkippedUnknownFormat),
        Err(e) => return DbRun::stopped(busy_or(&e, DbOutcome::SkippedUnknownFormat)),
    }
    let schema_version = rule.schema_version(&conn);
    let stopped = |outcome: DbOutcome| DbRun {
        outcome,
        rows_removed: 0,
        schema_version: schema_version.clone(),
    };
    // Step 3.
    if let Err(e) = run(&conn, "PRAGMA secure_delete = ON") {
        return stopped(busy_or(&e, DbOutcome::Failed(e.to_string())));
    }
    // Step 4.
    if let Err(e) = run(&conn, "BEGIN IMMEDIATE") {
        return stopped(busy_or(&e, DbOutcome::Failed(e.to_string())));
    }
    let rollback = |conn: &Connection| {
        // If the rollback itself fails, closing the connection discards the
        // open transaction.
        let _ = run(conn, "ROLLBACK");
    };
    let rows_removed = match rule.statements(&conn) {
        Ok(rows) => rows,
        Err(e) => {
            rollback(&conn);
            return stopped(busy_or(&e, DbOutcome::SkippedUnknownFormat));
        }
    };
    // Step 5: anything other than a single row "ok" is a failure.
    let check: rusqlite::Result<Vec<String>> =
        conn.prepare("PRAGMA quick_check")
            .and_then(|mut statement| {
                statement
                    .query_map([], |row| row.get::<_, String>(0))?
                    .collect()
            });
    match check {
        Ok(lines) if lines.len() == 1 && lines.first().is_some_and(|l| l == "ok") => {}
        Ok(_) => {
            rollback(&conn);
            return stopped(DbOutcome::FailedCheck);
        }
        Err(e) => {
            rollback(&conn);
            return stopped(busy_or(&e, DbOutcome::FailedCheck));
        }
    }
    // Step 6.
    if let Err(e) = run(&conn, "COMMIT") {
        rollback(&conn);
        return stopped(busy_or(&e, DbOutcome::Failed(e.to_string())));
    }
    let checkpointed = run(&conn, "PRAGMA wal_checkpoint(TRUNCATE)").is_ok();
    let vacuumed = run(&conn, "VACUUM").is_ok();
    let compacted = checkpointed && vacuumed;
    DbRun {
        outcome: if compacted {
            DbOutcome::Cleaned
        } else {
            DbOutcome::CleanedNotCompacted
        },
        rows_removed,
        schema_version,
    }
}

/// B-07: opens the database read-only and counts what the rule would
/// remove.
fn count_read_only(path: &Path, rule: &dyn DbRule) -> DbCount {
    if !path.is_file() {
        return DbCount::NotOffered;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let judge = |error: &rusqlite::Error| {
        if is_busy(error) {
            DbCount::InUse
        } else {
            DbCount::NotOffered
        }
    };
    let conn = match Connection::open_with_flags(path, flags) {
        Ok(conn) => conn,
        Err(e) => return judge(&e),
    };
    if let Err(e) = conn.busy_timeout(Duration::ZERO) {
        return judge(&e);
    }
    match rule.structure_ok(&conn) {
        Ok(true) => {}
        Ok(false) => return DbCount::NotOffered,
        Err(e) => return judge(&e),
    }
    match rule.count(&conn) {
        Ok(rows) => DbCount::Rows(rows),
        Err(e) => judge(&e),
    }
}

/// A cookie table: B-21 (`cookies.host_key`, plus the `meta` table) or B-41
/// (`moz_cookies.host`).
struct CookieRule<'a> {
    table: &'static str,
    host_column: &'static str,
    needs_meta: bool,
    keep: &'a [String],
}

impl CookieRule<'_> {
    /// `(host, cookies)` per distinct host. Hosts that are not text are left
    /// out: they cannot be compared with the keep list, so they stay.
    fn hosts(&self, conn: &Connection) -> rusqlite::Result<Vec<(String, u64)>> {
        let sql = format!(
            "SELECT {host}, COUNT(*) FROM {table} GROUP BY {host}",
            host = quote_identifier(self.host_column),
            table = quote_identifier(self.table),
        );
        let mut statement = conn.prepare(&sql)?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, Value>(0)?, row.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<(Value, i64)>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(host, count)| match host {
                Value::Text(host) => Some((host, u64::try_from(count).unwrap_or(0))),
                _ => None,
            })
            .collect())
    }
}

impl DbRule for CookieRule<'_> {
    fn structure_ok(&self, conn: &Connection) -> rusqlite::Result<bool> {
        Ok(has_column(conn, self.table, self.host_column)?
            && (!self.needs_meta || has_table(conn, "meta")?))
    }

    fn statements(&self, conn: &Connection) -> rusqlite::Result<u64> {
        let sql = format!(
            "DELETE FROM {} WHERE {} = ?1",
            quote_identifier(self.table),
            quote_identifier(self.host_column)
        );
        let mut delete = conn.prepare(&sql)?;
        let mut removed = 0u64;
        for (host, _) in self.hosts(conn)? {
            if !host_is_kept(&host, self.keep) {
                removed += delete.execute([&host])? as u64;
            }
        }
        Ok(removed)
    }

    fn count(&self, conn: &Connection) -> rusqlite::Result<u64> {
        Ok(self
            .hosts(conn)?
            .iter()
            .filter(|(host, _)| !host_is_kept(host, self.keep))
            .map(|(_, count)| count)
            .sum())
    }

    fn schema_version(&self, conn: &Connection) -> Option<String> {
        if self.needs_meta {
            chromium_meta_version(conn)
        } else {
            None
        }
    }
}

fn chromium_cookie_rule(keep: &[String]) -> CookieRule<'_> {
    CookieRule {
        table: "cookies",
        host_column: "host_key",
        needs_meta: true,
        keep,
    }
}

fn firefox_cookie_rule(keep: &[String]) -> CookieRule<'_> {
    CookieRule {
        table: "moz_cookies",
        host_column: "host",
        needs_meta: false,
        keep,
    }
}

/// The value of key `version` in Chromium's `meta` table, for the log.
fn chromium_meta_version(conn: &Connection) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = 'version'", [], |row| {
        row.get::<_, Value>(0)
    })
    .ok()
    .and_then(|value| match value {
        Value::Text(text) => Some(text),
        Value::Integer(number) => Some(number.to_string()),
        _ => None,
    })
}

fn is_download_table(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "downloads" || lower.starts_with("downloads_")
}

fn is_history_table(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !lower.starts_with("sqlite_") && lower != "meta" && !is_download_table(name)
}

/// B-22 and B-23 on Chromium's `History` file; both in one transaction when
/// both are asked for (B-24).
struct ChromiumHistoryRule {
    history: bool,
    downloads: bool,
    history_rows: Cell<u64>,
    download_rows: Cell<u64>,
}

impl ChromiumHistoryRule {
    fn new(history: bool, downloads: bool) -> ChromiumHistoryRule {
        ChromiumHistoryRule {
            history,
            downloads,
            history_rows: Cell::new(0),
            download_rows: Cell::new(0),
        }
    }
}

impl ChromiumHistoryRule {
    fn tables(&self, conn: &Connection) -> rusqlite::Result<Vec<String>> {
        Ok(table_names(conn)?
            .into_iter()
            .filter(|name| {
                (self.history && is_history_table(name))
                    || (self.downloads && is_download_table(name))
            })
            .collect())
    }
}

impl DbRule for ChromiumHistoryRule {
    fn structure_ok(&self, conn: &Connection) -> rusqlite::Result<bool> {
        if self.history {
            for table in ["urls", "visits", "meta"] {
                if !has_table(conn, table)? {
                    return Ok(false);
                }
            }
            // No virtual tables: their shadow tables must not be emptied
            // behind the back of the module that owns them.
            let mut statement =
                conn.prepare("SELECT sql FROM sqlite_master WHERE type = 'table'")?;
            let definitions = statement
                .query_map([], |row| row.get::<_, Option<String>>(0))?
                .collect::<rusqlite::Result<Vec<Option<String>>>>()?;
            let is_virtual = |sql: &str| {
                let words: Vec<String> = sql
                    .split_whitespace()
                    .take(3)
                    .map(str::to_ascii_uppercase)
                    .collect();
                words == ["CREATE", "VIRTUAL", "TABLE"]
            };
            if definitions.iter().flatten().any(|sql| is_virtual(sql)) {
                return Ok(false);
            }
        }
        if self.downloads && !has_table(conn, "downloads")? {
            return Ok(false);
        }
        Ok(self.history || self.downloads)
    }

    fn statements(&self, conn: &Connection) -> rusqlite::Result<u64> {
        let (mut history, mut downloads) = (0u64, 0u64);
        for table in self.tables(conn)? {
            let rows =
                conn.execute(&format!("DELETE FROM {}", quote_identifier(&table)), [])? as u64;
            if is_download_table(&table) {
                downloads += rows;
            } else {
                history += rows;
            }
        }
        self.history_rows.set(history);
        self.download_rows.set(downloads);
        Ok(history + downloads)
    }

    fn count(&self, conn: &Connection) -> rusqlite::Result<u64> {
        let mut rows = 0u64;
        for table in self.tables(conn)? {
            rows += count_rows(conn, &table)?;
        }
        Ok(rows)
    }

    fn schema_version(&self, conn: &Connection) -> Option<String> {
        chromium_meta_version(conn)
    }
}

/// B-21: removes the cookies of every host that the keep list does not keep.
pub fn clean_chromium_cookies(path: &Path, keep: &[String]) -> DbRun {
    standard_procedure(path, &chromium_cookie_rule(keep))
}

/// B-21 under B-07: the number of cookies that would be removed.
pub fn count_chromium_cookies(path: &Path, keep: &[String]) -> DbCount {
    count_read_only(path, &chromium_cookie_rule(keep))
}

/// B-41: removes the cookies of every host that the keep list does not keep.
pub fn clean_firefox_cookies(path: &Path, keep: &[String]) -> DbRun {
    standard_procedure(path, &firefox_cookie_rule(keep))
}

/// B-41 under B-07: the number of cookies that would be removed.
pub fn count_firefox_cookies(path: &Path, keep: &[String]) -> DbCount {
    count_read_only(path, &firefox_cookie_rule(keep))
}

/// B-22 (`history`) and B-23 (`downloads`) on a Chromium `History` file, in
/// one transaction (B-24).
pub fn clean_chromium_history(path: &Path, history: bool, downloads: bool) -> HistoryRun {
    if !history && !downloads {
        return HistoryRun {
            run: DbRun::stopped(DbOutcome::Failed(String::from("nothing was selected"))),
            history_rows: 0,
            download_rows: 0,
        };
    }
    let rule = ChromiumHistoryRule::new(history, downloads);
    let run = standard_procedure(path, &rule);
    let cleaned = run.outcome.is_cleaned();
    HistoryRun {
        history_rows: if cleaned { rule.history_rows.get() } else { 0 },
        download_rows: if cleaned { rule.download_rows.get() } else { 0 },
        run,
    }
}

/// What a run on a Chromium `History` file did, split by rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryRun {
    /// The result of the one transaction.
    pub run: DbRun,
    /// Rows removed by B-22.
    pub history_rows: u64,
    /// Rows removed by B-23.
    pub download_rows: u64,
}

/// B-22 or B-23 under B-07: the number of rows that would be removed.
pub fn count_chromium_history(path: &Path, history: bool, downloads: bool) -> DbCount {
    count_read_only(path, &ChromiumHistoryRule::new(history, downloads))
}

/// Which browser family a cookie database belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CookieStore {
    /// B-21
    Chromium,
    /// B-41
    Firefox,
}

/// B-51: the hosts that have cookies and their cookie counts, read under
/// B-07. `None` if the database is in use, missing or of unknown format.
pub fn cookie_hosts(path: &Path, store: CookieStore) -> Option<Vec<(String, u64)>> {
    if !path.is_file() {
        return None;
    }
    let rule = match store {
        CookieStore::Chromium => chromium_cookie_rule(&[]),
        CookieStore::Firefox => firefox_cookie_rule(&[]),
    };
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).ok()?;
    conn.busy_timeout(Duration::ZERO).ok()?;
    if !rule.structure_ok(&conn).ok()? {
        return None;
    }
    rule.hosts(&conn).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::testutil::{TempDir, write_file};

    pub fn create(path: &Path, sql: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("dirs");
        }
        let conn = Connection::open(path).expect("create database");
        conn.execute_batch(sql).expect("build database");
    }

    pub const CHROMIUM_COOKIES: &str = "
        CREATE TABLE meta(key LONGVARCHAR NOT NULL UNIQUE PRIMARY KEY, value LONGVARCHAR);
        INSERT INTO meta VALUES ('version', '24');
        CREATE TABLE cookies(creation_utc INTEGER NOT NULL, host_key TEXT NOT NULL,
            name TEXT NOT NULL, encrypted_value BLOB NOT NULL);
        INSERT INTO cookies VALUES (1, '.example.com', 'a', x'00');
        INSERT INTO cookies VALUES (2, 'www.example.com', 'b', x'00');
        INSERT INTO cookies VALUES (3, 'example.com', 'c', x'00');
        INSERT INTO cookies VALUES (4, 'notexample.com', 'd', x'00');
        INSERT INTO cookies VALUES (5, '.tracker.test', 'e', x'00');
        INSERT INTO cookies VALUES (6, '.tracker.test', 'f', x'00');
        INSERT INTO cookies VALUES (7, 'Shop.Example.ORG', 'g', x'00');
    ";

    pub const FIREFOX_COOKIES: &str = "
        CREATE TABLE moz_cookies(id INTEGER PRIMARY KEY, name TEXT, value TEXT, host TEXT, path TEXT);
        INSERT INTO moz_cookies VALUES (1, 'a', 'v', '.example.com', '/');
        INSERT INTO moz_cookies VALUES (2, 'b', 'v', 'login.example.com', '/');
        INSERT INTO moz_cookies VALUES (3, 'c', 'v', '.tracker.test', '/');
        INSERT INTO moz_cookies VALUES (4, 'd', 'v', 'other.test', '/');
    ";

    pub const CHROMIUM_HISTORY: &str = "
        CREATE TABLE meta(key LONGVARCHAR NOT NULL UNIQUE PRIMARY KEY, value LONGVARCHAR);
        INSERT INTO meta VALUES ('version', '70');
        INSERT INTO meta VALUES ('last_compatible_version', '16');
        CREATE TABLE urls(id INTEGER PRIMARY KEY AUTOINCREMENT, url LONGVARCHAR, title LONGVARCHAR);
        CREATE TABLE visits(id INTEGER PRIMARY KEY AUTOINCREMENT, url INTEGER NOT NULL, visit_time INTEGER NOT NULL);
        CREATE TABLE keyword_search_terms(keyword_id INTEGER NOT NULL, url_id INTEGER NOT NULL, term LONGVARCHAR NOT NULL);
        CREATE TABLE some_future_table(x INTEGER);
        CREATE TABLE downloads(id INTEGER PRIMARY KEY, target_path LONGVARCHAR NOT NULL);
        CREATE TABLE downloads_url_chains(id INTEGER NOT NULL, chain_index INTEGER NOT NULL, url LONGVARCHAR NOT NULL);
        CREATE TABLE downloads_slices(download_id INTEGER NOT NULL, offset INTEGER NOT NULL);
        CREATE INDEX urls_url_index ON urls (url);
        INSERT INTO urls(url, title) VALUES ('https://example.com/', 'Example');
        INSERT INTO urls(url, title) VALUES ('https://example.org/', 'Other');
        INSERT INTO visits(url, visit_time) VALUES (1, 100), (1, 200), (2, 300);
        INSERT INTO keyword_search_terms VALUES (1, 1, 'example');
        INSERT INTO some_future_table VALUES (1);
        INSERT INTO downloads VALUES (1, 'C:\\Downloads\\file.zip');
        INSERT INTO downloads_url_chains VALUES (1, 0, 'https://example.com/file.zip');
        INSERT INTO downloads_slices VALUES (1, 0);
    ";

    fn rows(path: &Path, table: &str) -> u64 {
        let conn = Connection::open(path).expect("open");
        count_rows(&conn, table).expect("count")
    }

    fn hosts(path: &Path, table: &str, column: &str) -> Vec<String> {
        let conn = Connection::open(path).expect("open");
        let mut statement = conn
            .prepare(&format!("SELECT {column} FROM {table} ORDER BY 1"))
            .expect("prepare");
        statement
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query")
            .collect::<rusqlite::Result<Vec<String>>>()
            .expect("rows")
    }

    fn keep(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn b21_chromium_cookies_respect_the_keep_list() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("Cookies");
        create(&path, CHROMIUM_COOKIES);
        let keep = keep(&["example.com", "example.org"]);
        // B-07: the count is what would be removed.
        assert_eq!(count_chromium_cookies(&path, &keep), DbCount::Rows(3));
        assert_eq!(count_chromium_cookies(&path, &[]), DbCount::Rows(7));
        assert_eq!(rows(&path, "cookies"), 7, "counting changes nothing");

        let run = clean_chromium_cookies(&path, &keep);
        assert_eq!(run.outcome, DbOutcome::Cleaned);
        assert_eq!(run.rows_removed, 3);
        assert_eq!(run.schema_version.as_deref(), Some("24"));
        // Kept: the host itself, its sub-domains, one leading dot removed,
        // case ignored. Not kept: a host that merely ends with the text.
        assert_eq!(
            hosts(&path, "cookies", "host_key"),
            [
                ".example.com",
                "Shop.Example.ORG",
                "example.com",
                "www.example.com"
            ]
        );
        // Tables the rule does not name are untouched.
        assert_eq!(rows(&path, "meta"), 1);
        assert_eq!(count_chromium_cookies(&path, &keep), DbCount::Rows(0));

        // An empty keep list removes every cookie.
        let run = clean_chromium_cookies(&path, &[]);
        assert_eq!((run.outcome, run.rows_removed), (DbOutcome::Cleaned, 4));
        assert_eq!(rows(&path, "cookies"), 0);
    }

    #[test]
    fn b41_firefox_cookies_respect_the_keep_list() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("cookies.sqlite");
        create(&path, FIREFOX_COOKIES);
        let keep = keep(&["example.com"]);
        assert_eq!(count_firefox_cookies(&path, &keep), DbCount::Rows(2));
        let run = clean_firefox_cookies(&path, &keep);
        assert_eq!((run.outcome, run.rows_removed), (DbOutcome::Cleaned, 2));
        assert_eq!(
            hosts(&path, "moz_cookies", "host"),
            [".example.com", "login.example.com"]
        );
        assert_eq!(run.schema_version, None);
    }

    #[test]
    fn cookie_structure_checks_refuse_other_layouts() {
        let tmp = TempDir::new("db");
        // No host_key column.
        let renamed = tmp.path().join("renamed");
        create(
            &renamed,
            "CREATE TABLE meta(key TEXT, value TEXT);
             CREATE TABLE cookies(host TEXT, name TEXT); INSERT INTO cookies VALUES ('a.test', 'n');",
        );
        // No meta table.
        let no_meta = tmp.path().join("no_meta");
        create(
            &no_meta,
            "CREATE TABLE cookies(host_key TEXT); INSERT INTO cookies VALUES ('a.test');",
        );
        // Not a database at all.
        let garbage = tmp.path().join("garbage");
        write_file(&garbage, &[0x5a; 4096]);
        for path in [&renamed, &no_meta, &garbage] {
            let before = std::fs::read(path).expect("read");
            assert_eq!(count_chromium_cookies(path, &[]), DbCount::NotOffered);
            let run = clean_chromium_cookies(path, &[]);
            assert_eq!(run.outcome, DbOutcome::SkippedUnknownFormat);
            assert_eq!(run.rows_removed, 0);
            assert_eq!(
                std::fs::read(path).expect("read"),
                before,
                "nothing changed"
            );
        }
        // The Chromium layout is not the Firefox layout and vice versa.
        let chromium = tmp.path().join("Cookies");
        create(&chromium, CHROMIUM_COOKIES);
        assert_eq!(
            clean_firefox_cookies(&chromium, &[]).outcome,
            DbOutcome::SkippedUnknownFormat
        );
        assert_eq!(rows(&chromium, "cookies"), 7);
        // A missing file is never created.
        let missing = tmp.path().join("missing");
        assert_eq!(count_chromium_cookies(&missing, &[]), DbCount::NotOffered);
        assert!(matches!(
            clean_chromium_cookies(&missing, &[]).outcome,
            DbOutcome::Failed(_)
        ));
        assert!(!missing.exists());
    }

    #[test]
    fn b22_history_clears_every_table_except_meta_and_downloads() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("History");
        create(&path, CHROMIUM_HISTORY);
        assert_eq!(count_chromium_history(&path, true, false), DbCount::Rows(7));
        assert_eq!(count_chromium_history(&path, false, true), DbCount::Rows(3));
        let both = clean_chromium_history(&path, true, false);
        assert_eq!((both.history_rows, both.download_rows), (7, 0));
        let run = both.run;
        assert_eq!(run.outcome, DbOutcome::Cleaned);
        assert_eq!(run.rows_removed, 7);
        assert_eq!(run.schema_version.as_deref(), Some("70"));
        for table in [
            "urls",
            "visits",
            "keyword_search_terms",
            "some_future_table",
        ] {
            assert_eq!(rows(&path, table), 0, "{table}");
        }
        assert_eq!(rows(&path, "meta"), 2);
        for table in ["downloads", "downloads_url_chains", "downloads_slices"] {
            assert_eq!(rows(&path, table), 1, "{table}");
        }
        // The schema is unchanged: every table and the index still exist.
        let conn = Connection::open(&path).expect("open");
        let objects: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type IN ('table', 'index')",
                [],
                |r| r.get(0),
            )
            .expect("count");
        assert!(objects >= 9);
    }

    #[test]
    fn b23_downloads_only_touches_the_download_tables() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("History");
        create(&path, CHROMIUM_HISTORY);
        let run = clean_chromium_history(&path, false, true).run;
        assert_eq!((run.outcome, run.rows_removed), (DbOutcome::Cleaned, 3));
        for table in ["downloads", "downloads_url_chains", "downloads_slices"] {
            assert_eq!(rows(&path, table), 0, "{table}");
        }
        assert_eq!(rows(&path, "urls"), 2);
        assert_eq!(rows(&path, "visits"), 3);
    }

    #[test]
    fn b24_both_rules_run_in_one_go() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("History");
        create(&path, CHROMIUM_HISTORY);
        let both = clean_chromium_history(&path, true, true);
        assert_eq!((both.history_rows, both.download_rows), (7, 3));
        assert_eq!(
            (both.run.outcome, both.run.rows_removed),
            (DbOutcome::Cleaned, 10)
        );
        assert_eq!(rows(&path, "meta"), 2);
        assert!(
            !clean_chromium_history(&path, false, false)
                .run
                .outcome
                .is_cleaned()
        );
    }

    #[test]
    fn history_structure_checks_refuse_other_layouts() {
        let tmp = TempDir::new("db");
        // A table is missing.
        let no_visits = tmp.path().join("no_visits");
        create(
            &no_visits,
            "CREATE TABLE meta(key TEXT, value TEXT); CREATE TABLE urls(id INTEGER);
             INSERT INTO urls VALUES (1); CREATE TABLE downloads(id INTEGER); INSERT INTO downloads VALUES (1);",
        );
        assert_eq!(
            count_chromium_history(&no_visits, true, false),
            DbCount::NotOffered
        );
        assert_eq!(
            clean_chromium_history(&no_visits, true, false).run.outcome,
            DbOutcome::SkippedUnknownFormat
        );
        // Both ticked: one failing check stops both.
        assert_eq!(
            clean_chromium_history(&no_visits, true, true).run.outcome,
            DbOutcome::SkippedUnknownFormat
        );
        assert_eq!(rows(&no_visits, "urls"), 1);
        assert_eq!(rows(&no_visits, "downloads"), 1);
        // The download rule alone only needs its own table.
        assert_eq!(
            clean_chromium_history(&no_visits, false, true).run.outcome,
            DbOutcome::Cleaned
        );
        assert_eq!(rows(&no_visits, "urls"), 1);

        // No downloads table: B-23 is not offered.
        let no_downloads = tmp.path().join("no_downloads");
        create(
            &no_downloads,
            "CREATE TABLE meta(key TEXT, value TEXT); CREATE TABLE urls(id INTEGER); CREATE TABLE visits(id INTEGER);",
        );
        assert_eq!(
            count_chromium_history(&no_downloads, false, true),
            DbCount::NotOffered
        );
        assert_eq!(
            count_chromium_history(&no_downloads, true, false),
            DbCount::Rows(0)
        );

        // A virtual table.
        let with_virtual = tmp.path().join("virtual");
        create(&with_virtual, CHROMIUM_HISTORY);
        Connection::open(&with_virtual)
            .expect("open")
            .execute_batch("CREATE VIRTUAL TABLE page_text USING fts5(body); INSERT INTO page_text VALUES ('words');")
            .expect("virtual table");
        assert_eq!(
            count_chromium_history(&with_virtual, true, false),
            DbCount::NotOffered
        );
        assert_eq!(
            clean_chromium_history(&with_virtual, true, false)
                .run
                .outcome,
            DbOutcome::SkippedUnknownFormat
        );
        assert_eq!(rows(&with_virtual, "urls"), 2);
    }

    #[test]
    fn b06_an_sql_error_inside_the_transaction_rolls_everything_back() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("History");
        create(&path, CHROMIUM_HISTORY);
        // A stored trigger that uses a function only the browser defines.
        Connection::open(&path)
            .expect("open")
            .execute_batch(
                "CREATE TRIGGER visits_gone AFTER DELETE ON visits BEGIN SELECT browser_only_function(old.id); END;",
            )
            .expect("trigger");
        let both = clean_chromium_history(&path, true, true);
        assert_eq!((both.history_rows, both.download_rows), (0, 0));
        let run = both.run;
        assert_eq!(run.outcome, DbOutcome::SkippedUnknownFormat);
        assert_eq!(run.rows_removed, 0);
        // Tables emptied before the failing statement are back.
        assert_eq!(rows(&path, "urls"), 2);
        assert_eq!(rows(&path, "visits"), 3);
        assert_eq!(rows(&path, "downloads"), 1);
    }

    #[test]
    fn b06_a_locked_database_is_skipped_as_in_use() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("Cookies");
        create(&path, CHROMIUM_COOKIES);
        let other = Connection::open(&path).expect("open");
        other.execute_batch("BEGIN EXCLUSIVE").expect("lock");
        assert_eq!(
            clean_chromium_cookies(&path, &[]).outcome,
            DbOutcome::SkippedInUse
        );
        assert_eq!(count_chromium_cookies(&path, &[]), DbCount::InUse);
        assert_eq!(cookie_hosts(&path, CookieStore::Chromium), None);
        other.execute_batch("ROLLBACK").expect("unlock");
        drop(other);
        assert_eq!(rows(&path, "cookies"), 7);
        assert_eq!(
            clean_chromium_cookies(&path, &[]).outcome,
            DbOutcome::Cleaned
        );
    }

    #[test]
    fn b06_removed_content_is_overwritten_and_the_file_compacted() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("Cookies");
        create(&path, CHROMIUM_COOKIES);
        let marker = "very-secret-session-token-0123456789";
        {
            let conn = Connection::open(&path).expect("open");
            conn.execute_batch("BEGIN").expect("begin");
            for i in 0..500 {
                conn.execute(
                    "INSERT INTO cookies VALUES (?1, '.bulk.test', ?2, x'00')",
                    rusqlite::params![i, format!("{marker}-{i}")],
                )
                .expect("insert");
            }
            conn.execute_batch("COMMIT").expect("commit");
        }
        let contains = |needle: &str| {
            let bytes = std::fs::read(&path).expect("read");
            bytes.windows(needle.len()).any(|w| w == needle.as_bytes())
        };
        assert!(contains(marker));
        let before = std::fs::metadata(&path).expect("meta").len();
        let journal_mode = |path: &Path| -> String {
            Connection::open(path)
                .expect("open")
                .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                .expect("mode")
        };
        let mode_before = journal_mode(&path);
        let run = clean_chromium_cookies(&path, &keep(&["example.com"]));
        assert_eq!(run.outcome, DbOutcome::Cleaned);
        // The 500 bulk cookies and the four hosts the keep list does not keep.
        assert_eq!(run.rows_removed, 504);
        assert!(
            !contains(marker),
            "removed rows must not stay readable in the file"
        );
        assert!(std::fs::metadata(&path).expect("meta").len() < before);
        assert_eq!(
            journal_mode(&path),
            mode_before,
            "journal_mode is never changed"
        );
    }

    #[test]
    fn b06_works_on_a_database_in_wal_mode() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("cookies.sqlite");
        create(
            &path,
            &format!("PRAGMA journal_mode = WAL; {FIREFOX_COOKIES}"),
        );
        let run = clean_firefox_cookies(&path, &keep(&["example.com"]));
        assert_eq!((run.outcome, run.rows_removed), (DbOutcome::Cleaned, 2));
        let conn = Connection::open(&path).expect("open");
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .expect("mode");
        assert_eq!(mode.to_lowercase(), "wal");
        assert_eq!(count_rows(&conn, "moz_cookies").expect("count"), 2);
    }

    #[test]
    fn b51_cookie_hosts_with_counts() {
        let tmp = TempDir::new("db");
        let path = tmp.path().join("Cookies");
        create(&path, CHROMIUM_COOKIES);
        let mut found = cookie_hosts(&path, CookieStore::Chromium).expect("hosts");
        found.sort();
        assert_eq!(found.len(), 6);
        assert!(found.contains(&(String::from(".tracker.test"), 2)));
        assert_eq!(cookie_hosts(&path, CookieStore::Firefox), None);
        assert_eq!(
            cookie_hosts(&tmp.path().join("none"), CookieStore::Chromium),
            None
        );
    }

    #[test]
    fn outcome_texts_follow_b45() {
        assert_eq!(DbOutcome::Cleaned.to_string(), "cleaned");
        assert_eq!(
            DbOutcome::CleanedNotCompacted.to_string(),
            "cleaned, not compacted"
        );
        assert_eq!(DbOutcome::SkippedInUse.to_string(), "skipped: in use");
        assert_eq!(
            DbOutcome::SkippedUnknownFormat.to_string(),
            "skipped: unknown format"
        );
        assert_eq!(DbOutcome::FailedCheck.to_string(), "failed: check");
        assert_eq!(
            DbOutcome::Failed(String::from("x")).to_string(),
            "failed: x"
        );
    }
}
