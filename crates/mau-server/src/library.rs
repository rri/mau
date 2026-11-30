//! A user's library and its sync protocol.
//!
//! Devices send operations (`Op`) and pull changed rows. Each operation is
//! applied with field-level last-writer-wins: a field changes only if the
//! operation's HLC is newer than the field's clock. Progress uses a
//! fork-aware rule so that the later of two concurrent offline sessions wins
//! and the other's page events stop counting. See docs/DECISIONS.md.

use std::collections::{BTreeMap, HashMap, HashSet};

use axum::Json;
use axum::extract::State;
use mau_core::hlc::Hlc;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, SqliteConnection};
use ts_rs::TS;

use crate::app::AppState;
use crate::auth::session::Authed;
use crate::error::{ApiError, ApiResult};

pub type Clock = BTreeMap<String, String>;

// ---------------------------------------------------------------------------
// Rows sent to devices

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Person {
    pub name: String,
    /// author, translator, editor, or illustrator
    pub role: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct EditionRow {
    pub id: String,
    pub work_id: String,
    pub publisher: Option<String>,
    pub binding: Option<String>,
    #[ts(type = "number | null")]
    pub year: Option<i64>,
    pub isbn13: Option<String>,
    #[ts(type = "number | null")]
    pub pages: Option<i64>,
    pub cover: Option<String>,
    pub private: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct WorkRow {
    pub id: String,
    pub title: String,
    #[ts(type = "number | null")]
    pub first_year: Option<i64>,
    pub cover: Option<String>,
    /// A manual entry visible only to its creator.
    pub private: bool,
    pub suggested: bool,
    pub people: Vec<Person>,
    pub editions: Vec<EditionRow>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct BookRow {
    pub id: String,
    /// The reader's libraries holding it (at least one while it's live).
    pub library_ids: Vec<String>,
    pub work_id: String,
    pub rank: String,
    pub active: bool,
    #[ts(type = "number")]
    pub rating: i64,
    pub notes: String,
    pub title_override: Option<String>,
    pub authors_override: Option<Vec<String>>,
    pub cover_override: Option<String>,
    #[ts(type = "number")]
    pub added_at: i64,
    pub deleted: bool,
    pub clock: Clock,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct TagRow {
    pub book_id: String,
    pub tag: String,
    pub present: bool,
    pub clock: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CopyRow {
    pub id: String,
    pub book_id: String,
    /// The library the copy belongs to: one of those holding the book.
    pub library_id: String,
    pub format: String,
    pub location: String,
    pub edition_id: Option<String>,
    pub deleted: bool,
    pub clock: Clock,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ReadingRow {
    pub id: String,
    pub book_id: String,
    pub started_on: String,
    pub finished_on: Option<String>,
    /// What `pos` and `total` count: pages, or percent (`total` is then 100).
    pub unit: Unit,
    #[ts(type = "number")]
    pub total: i64,
    #[ts(type = "number")]
    pub pos: i64,
    /// The copy's page count, kept while tracking by percent (if entered).
    #[ts(type = "number | null")]
    pub pages: Option<i64>,
    pub pos_clock: String,
    pub deleted: bool,
    pub clock: Clock,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct EventRow {
    pub id: String,
    pub reading_id: String,
    pub hlc: String,
    pub local_date: String,
    #[ts(type = "number")]
    pub from_page: i64,
    #[ts(type = "number")]
    pub to_page: i64,
    /// The unit of `from_page` and `to_page`.
    pub unit: Unit,
    pub deleted: bool,
}

/// What a reading's position counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Unit {
    #[default]
    Pages,
    Percent,
}

impl Unit {
    pub fn as_str(self) -> &'static str {
        match self {
            Unit::Pages => "pages",
            Unit::Percent => "percent",
        }
    }

    pub fn parse(s: &str) -> Unit {
        if s == "percent" {
            Unit::Percent
        } else {
            Unit::Pages
        }
    }
}

// ---------------------------------------------------------------------------
// Operations sent by devices

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct Op {
    pub id: String,
    pub hlc: String,
    pub op: OpKind,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct BookFields {
    #[ts(optional)]
    pub rank: Option<String>,
    #[ts(optional)]
    pub active: Option<bool>,
    #[ts(as = "Option<i32>", optional)]
    pub rating: Option<i64>,
    #[ts(optional)]
    pub notes: Option<String>,
    /// `""` clears the override.
    #[ts(optional)]
    pub title_override: Option<String>,
    /// An empty list clears the override.
    #[ts(optional)]
    pub authors_override: Option<Vec<String>>,
    /// `""` clears the override.
    #[ts(optional)]
    pub cover_override: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct CopyFields {
    #[ts(optional)]
    pub format: Option<String>,
    #[ts(optional)]
    pub location: Option<String>,
    /// `""` means unknown edition.
    #[ts(optional)]
    pub edition_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct ReadingFields {
    /// Pages readings only (a percent reading's total is always 100).
    #[ts(as = "Option<i32>", optional)]
    pub total: Option<i64>,
    /// Percent readings only: the copy's page count; 0 means unknown.
    #[ts(as = "Option<i32>", optional)]
    pub pages: Option<i64>,
    /// `""` means not finished.
    #[ts(optional)]
    pub finished_on: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct NewEdition {
    pub id: String,
    pub publisher: Option<String>,
    pub binding: Option<String>,
    #[ts(type = "number | null")]
    pub year: Option<i64>,
    pub isbn13: Option<String>,
    #[ts(type = "number | null")]
    pub pages: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
pub struct NewWork {
    pub id: String,
    /// The library the entry belongs to: one of the reader's; their default
    /// when left out.
    #[serde(default)]
    #[ts(optional)]
    pub library_id: Option<String>,
    pub title: String,
    #[ts(type = "number | null")]
    pub first_year: Option<i64>,
    pub people: Vec<Person>,
    pub edition: Option<NewEdition>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(tag = "type")]
#[ts(export)]
pub enum OpKind {
    /// A new item in the reader's catalog, held by `library_id` (one of
    /// theirs; their default when left out).
    #[serde(rename = "book.create")]
    BookCreate {
        id: String,
        #[serde(default)]
        #[ts(optional)]
        library_id: Option<String>,
        work_id: String,
        rank: String,
        #[ts(type = "number")]
        added_at: i64,
    },
    #[serde(rename = "book.set")]
    BookSet { id: String, fields: BookFields },
    /// Removes the book from every library of the reader's that holds it.
    #[serde(rename = "book.delete")]
    BookDelete { id: String },
    /// Puts the book in another of the reader's libraries as well.
    #[serde(rename = "library.add")]
    LibraryAdd { book_id: String, library_id: String },
    /// Takes the book out of one library; out of the last one, it leaves the
    /// catalog.
    #[serde(rename = "library.remove")]
    LibraryRemove { book_id: String, library_id: String },
    #[serde(rename = "tag.set")]
    TagSet {
        book_id: String,
        tag: String,
        present: bool,
    },
    #[serde(rename = "copy.create")]
    /// A copy in one of the libraries holding the book: `library_id`, or
    /// the reader's default if it holds the book, or the first that does.
    CopyCreate {
        id: String,
        book_id: String,
        #[serde(default)]
        #[ts(optional)]
        library_id: Option<String>,
        format: String,
        location: String,
        edition_id: Option<String>,
    },
    #[serde(rename = "copy.set")]
    CopySet { id: String, fields: CopyFields },
    #[serde(rename = "copy.delete")]
    CopyDelete { id: String },
    #[serde(rename = "reading.create")]
    ReadingCreate {
        id: String,
        book_id: String,
        started_on: String,
        /// 100 for a percent reading.
        #[ts(type = "number")]
        total: i64,
        #[serde(default)]
        #[ts(as = "Option<Unit>", optional)]
        unit: Unit,
        /// Percent readings: the copy's page count, if known.
        #[serde(default)]
        #[ts(as = "Option<i32>", optional)]
        pages: Option<i64>,
    },
    #[serde(rename = "reading.set")]
    ReadingSet { id: String, fields: ReadingFields },
    /// Removes a reading and its events (undoing "start reading").
    #[serde(rename = "reading.delete")]
    ReadingDelete { id: String },
    /// Moves the position. `base` is the position clock the device saw.
    #[serde(rename = "progress")]
    Progress {
        event_id: String,
        reading_id: String,
        base: String,
        #[ts(type = "number")]
        from: i64,
        #[ts(type = "number")]
        to: i64,
        local_date: String,
        /// The unit the device saw; a move in another unit is dropped.
        #[serde(default)]
        #[ts(as = "Option<Unit>", optional)]
        unit: Unit,
    },
    /// Takes back a progress event (the undo toast).
    #[serde(rename = "progress.undo")]
    ProgressUndo {
        reading_id: String,
        event_id: String,
        base: String,
        #[ts(type = "number")]
        to: i64,
        #[serde(default)]
        #[ts(as = "Option<Unit>", optional)]
        unit: Unit,
    },
    /// Switches a reading between pages and percent, moving the position to
    /// `to` in the new unit (`total` is 100 for percent). It's a position
    /// change like `progress` (same conflict rule) but logs no reading.
    #[serde(rename = "progress.unit")]
    ProgressUnit {
        reading_id: String,
        base: String,
        unit: Unit,
        #[ts(type = "number")]
        total: i64,
        #[ts(type = "number")]
        to: i64,
    },
    /// A manual catalog entry, private to its creator.
    #[serde(rename = "work.create")]
    WorkCreate { work: NewWork },
}

// ---------------------------------------------------------------------------
// Validation

const MAX_PAGES: i64 = 100_000;

pub const FORMATS: &[&str] = &["Hardcover", "Paperback", "Ebook", "Audiobook"];

fn bad(msg: impl Into<String>) -> ApiError {
    ApiError::bad_request("bad_op", msg)
}

fn check_date(d: &str) -> ApiResult<()> {
    let ok = d.len() == 10
        && d.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if ok {
        Ok(())
    } else {
        Err(bad(format!("bad date {d:?}")))
    }
}

fn check_pages(p: i64) -> ApiResult<()> {
    if (0..=MAX_PAGES).contains(&p) {
        Ok(())
    } else {
        Err(bad("page out of range"))
    }
}

/// IDs of new records come from clients (UUIDs today); keep them short and plain.
fn check_id(id: &str) -> ApiResult<()> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(bad("bad id"));
    }
    Ok(())
}

/// The IDs an operation would create.
fn new_ids(op: &OpKind) -> Vec<&str> {
    use OpKind::*;
    match op {
        BookCreate { id, .. } | CopyCreate { id, .. } | ReadingCreate { id, .. } => vec![id],
        Progress { event_id, .. } => vec![event_id],
        WorkCreate { work } => std::iter::once(work.id.as_str())
            .chain(work.edition.as_ref().map(|e| e.id.as_str()))
            .collect(),
        _ => vec![],
    }
}

/// Stored covers are named by a 32-character hex hash (see `covers::store`).
pub fn is_cover_hash(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn check_hlc(h: &str) -> ApiResult<()> {
    h.parse::<Hlc>()
        .map(|_| ())
        .map_err(|_| bad(format!("bad clock {h:?}")))
}

fn clean_tag(t: &str) -> ApiResult<String> {
    let t = t.trim();
    if t.is_empty() || t.chars().count() > 60 {
        return Err(bad("Tags are 1–60 characters."));
    }
    Ok(t.to_string())
}

fn clean_text(s: &str, max: usize, what: &str) -> ApiResult<String> {
    let s = s.trim();
    if s.chars().count() > max {
        return Err(bad(format!("{what} is too long")));
    }
    Ok(s.to_string())
}

// ---------------------------------------------------------------------------
// Applying operations

/// Allocates the change number for this transaction. Called first so the
/// transaction takes SQLite's write lock before reading anything.
pub async fn next_seq(conn: &mut SqliteConnection) -> sqlx::Result<i64> {
    sqlx::query_scalar("UPDATE sync_seq SET n = n + 1 WHERE id = 1 RETURNING n")
        .fetch_one(conn)
        .await
}

async fn current_seq(conn: &mut SqliteConnection) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT n FROM sync_seq WHERE id = 1")
        .fetch_one(conn)
        .await
}

fn parse_clock(s: &str) -> Clock {
    serde_json::from_str(s).unwrap_or_default()
}

/// True if `hlc` beats the field's clock, and records it.
fn claim(clock: &mut Clock, field: &str, hlc: &str) -> bool {
    match clock.get(field) {
        Some(c) if c.as_str() >= hlc => false,
        _ => {
            clock.insert(field.to_string(), hlc.to_string());
            true
        }
    }
}

fn full_clock(fields: &[&str], hlc: &str) -> String {
    let c: Clock = fields
        .iter()
        .map(|f| (f.to_string(), hlc.to_string()))
        .collect();
    serde_json::to_string(&c).unwrap()
}

/// What happened to an operation.
#[derive(Debug, PartialEq, Eq)]
pub enum Applied {
    Yes,
    /// Ignored: stale, about a deleted or unknown row, or a duplicate.
    Dropped,
}

/// SQL: the libraries the reader in parameter `p` (e.g. `?1`) owns.
pub fn owned(p: &str) -> String {
    format!("(SELECT library_id FROM library_owners WHERE user_id = {p})")
}

/// SQL: whether work `w` (an alias) is visible to the reader in parameter
/// `p`: shared, or a manual entry of one of their libraries, or held by one.
pub fn work_visible_sql(w: &str, p: &str) -> String {
    let owned = owned(p);
    format!(
        "({w}.library_id IS NULL OR {w}.library_id IN {owned}
          OR EXISTS (SELECT 1 FROM holdings vh WHERE vh.work_id = {w}.id AND vh.deleted = 0 AND vh.library_id IN {owned}))"
    )
}

/// SQL: whether edition `e` is visible to the reader in `p`: shared, or
/// entered in one of their libraries, or part of a manual entry they can
/// see, or the edition of a copy in one of their libraries.
pub fn edition_visible_sql(e: &str, p: &str) -> String {
    let owned = owned(p);
    let work = work_visible_sql("vw", p);
    format!(
        "({e}.library_id IS NULL OR {e}.library_id IN {owned}
          OR EXISTS (SELECT 1 FROM works vw WHERE vw.id = {e}.work_id AND vw.library_id = {e}.library_id AND {work})
          OR EXISTS (SELECT 1 FROM copies vc JOIN holdings vch ON vch.id = vc.holding_id
                     WHERE vc.edition_id = {e}.id AND vc.deleted = 0 AND vch.library_id IN {owned}))"
    )
}

/// Whether a work is visible to the user.
async fn work_visible(
    conn: &mut SqliteConnection,
    user_id: &str,
    work_id: &str,
) -> sqlx::Result<bool> {
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT EXISTS(SELECT 1 FROM works w WHERE w.id = ?2 AND {})",
        work_visible_sql("w", "?1")
    )))
    .bind(user_id)
    .bind(work_id)
    .fetch_one(conn)
    .await
}

/// `edition_id` if it's an edition of the holding's work that the user can
/// see; otherwise none, as for an unknown edition. A copy can't point at
/// another work's edition or at a private one the reader can't see.
pub async fn holding_edition(
    conn: &mut SqliteConnection,
    user_id: &str,
    holding_id: &str,
    edition_id: &str,
) -> sqlx::Result<Option<String>> {
    if edition_id.is_empty() {
        return Ok(None);
    }
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT e.id FROM editions e JOIN holdings h ON h.work_id = e.work_id
         WHERE e.id = ?2 AND h.id = ?3 AND {}",
        edition_visible_sql("e", "?1")
    )))
    .bind(user_id)
    .bind(edition_id)
    .bind(holding_id)
    .fetch_optional(conn)
    .await
}

/// `edition_id` if it's an edition of the book's work that its reader can
/// see (the API checks this before adding a copy).
pub async fn book_edition(
    conn: &mut SqliteConnection,
    user_id: &str,
    book_id: &str,
    edition_id: &str,
) -> sqlx::Result<Option<String>> {
    if edition_id.is_empty() {
        return Ok(None);
    }
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT e.id FROM editions e JOIN books b ON b.work_id = e.work_id
         WHERE e.id = ?2 AND b.id = ?3 AND {}",
        edition_visible_sql("e", "?1")
    )))
    .bind(user_id)
    .bind(edition_id)
    .bind(book_id)
    .fetch_optional(conn)
    .await
}

/// The library a new book or entry goes into: `asked` if the user owns it,
/// their default when none was asked for, none when they don't own the one
/// asked for (an operation from before they left it, say).
pub async fn library_for(
    conn: &mut SqliteConnection,
    user_id: &str,
    asked: Option<&str>,
) -> sqlx::Result<Option<String>> {
    match asked {
        Some(id) => {
            sqlx::query_scalar(
                "SELECT library_id FROM library_owners WHERE library_id = ? AND user_id = ?",
            )
            .bind(id)
            .bind(user_id)
            .fetch_optional(conn)
            .await
        }
        None => {
            sqlx::query_scalar("SELECT default_library_id FROM users WHERE id = ?")
                .bind(user_id)
                .fetch_one(conn)
                .await
        }
    }
}

/// SQL: whether book `b`'s latest reading is finished.
pub const FINISHED: &str =
    "EXISTS (SELECT 1 FROM readings r WHERE r.book_id = b.id AND r.deleted = 0
    AND r.finished_on IS NOT NULL
    AND r.id = (SELECT MAX(x.id) FROM readings x WHERE x.book_id = b.id AND x.deleted = 0))";

/// Rank before the reader's first shelved book (unfinished, not being
/// read), leaving out book `except`: where a new or paused book goes.
pub async fn top_of_inactive(
    conn: &mut SqliteConnection,
    user_id: &str,
    except: &str,
) -> sqlx::Result<String> {
    let first: Option<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT MIN(b.rank) FROM books b WHERE b.user_id = ? AND b.deleted = 0 AND b.active = 0 AND b.id != ? AND NOT {FINISHED}"
    )))
    .bind(user_id)
    .bind(except)
    .fetch_one(conn)
    .await?;
    Ok(mau_core::rank::between(None, first.as_deref()))
}

/// Rank after the reader's last book being read, leaving out `except`:
/// where a started or resumed book goes.
pub async fn end_of_active(
    conn: &mut SqliteConnection,
    user_id: &str,
    except: &str,
) -> sqlx::Result<String> {
    let last: Option<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT MAX(b.rank) FROM books b WHERE b.user_id = ? AND b.deleted = 0 AND b.active = 1 AND b.id != ? AND NOT {FINISHED}"
    )))
    .bind(user_id)
    .bind(except)
    .fetch_one(conn)
    .await?;
    Ok(mau_core::rank::between(last.as_deref(), None))
}

/// Makes `library` hold `work`. Returns the holding and whether it's new.
pub async fn hold(
    conn: &mut SqliteConnection,
    library_id: &str,
    work_id: &str,
    added_at: i64,
    seq: i64,
) -> sqlx::Result<(String, bool)> {
    let held: Option<String> = sqlx::query_scalar(
        "SELECT id FROM holdings WHERE library_id = ? AND work_id = ? AND deleted = 0",
    )
    .bind(library_id)
    .bind(work_id)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = held {
        return Ok((id, false));
    }
    let id = crate::util::new_id();
    sqlx::query(
        "INSERT INTO holdings (id, library_id, work_id, added_at, seq) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(library_id)
    .bind(work_id)
    .bind(added_at)
    .bind(seq)
    .execute(&mut *conn)
    .await?;
    Ok((id, true))
}

/// After `library` came to hold `work`: every owner of the library has an
/// item for it (a new one, inactive at the top of their inactive books, for
/// those who had none), and every owner's item is sent again, since the
/// libraries it's in changed.
pub async fn items_for_owners(
    conn: &mut SqliteConnection,
    library_id: &str,
    work_id: &str,
    added_at: i64,
    seq: i64,
) -> sqlx::Result<()> {
    let owners: Vec<String> =
        sqlx::query_scalar("SELECT user_id FROM library_owners WHERE library_id = ?")
            .bind(library_id)
            .fetch_all(&mut *conn)
            .await?;
    for owner in owners {
        let n = sqlx::query(
            "UPDATE books SET seq = ? WHERE user_id = ? AND work_id = ? AND deleted = 0",
        )
        .bind(seq)
        .bind(&owner)
        .bind(work_id)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if n == 0 {
            let rank = top_of_inactive(conn, &owner, "").await?;
            sqlx::query(
                "INSERT INTO books (id, user_id, work_id, rank, added_at, clock, seq) VALUES (?, ?, ?, ?, ?, '{}', ?)",
            )
            .bind(crate::util::new_id())
            .bind(&owner)
            .bind(work_id)
            .bind(rank)
            .bind(added_at)
            .bind(seq)
            .execute(&mut *conn)
            .await?;
            // Its copies now reach this reader under the new item.
            sqlx::query(
                "UPDATE copies SET seq = ? WHERE holding_id IN
                 (SELECT id FROM holdings WHERE library_id = ? AND work_id = ? AND deleted = 0)",
            )
            .bind(seq)
            .bind(library_id)
            .bind(work_id)
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(())
}

/// Takes `work` out of `library`, with its copies, for the reader `by`.
/// Each owner whose item is then in none of their libraries loses it (as
/// `remove_item`), except a co-owner with their own data on it (readings,
/// a rating, notes, tags, or reading it now): their book goes into another
/// of their libraries (their default, if it can), so nobody loses their
/// history to someone else's change. The others' items are sent again.
pub async fn unhold(
    conn: &mut SqliteConnection,
    library_id: &str,
    work_id: &str,
    seq: i64,
    by: &str,
) -> sqlx::Result<bool> {
    let holding: Option<String> = sqlx::query_scalar(
        "UPDATE holdings SET deleted = 1, seq = ? WHERE library_id = ? AND work_id = ? AND deleted = 0 RETURNING id",
    )
    .bind(seq)
    .bind(library_id)
    .bind(work_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(holding) = holding else {
        return Ok(false);
    };
    sqlx::query("UPDATE copies SET deleted = 1, seq = ? WHERE holding_id = ? AND deleted = 0")
        .bind(seq)
        .bind(&holding)
        .execute(&mut *conn)
        .await?;
    let items: Vec<(String, String, bool, bool)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT b.id, b.user_id,
                EXISTS (SELECT 1 FROM holdings h WHERE h.work_id = b.work_id AND h.deleted = 0
                        AND h.library_id IN {}),
                {}
         FROM books b JOIN library_owners o ON o.user_id = b.user_id AND o.library_id = ?1
         WHERE b.work_id = ?2 AND b.deleted = 0",
        owned("b.user_id"),
        has_data_sql("b")
    )))
    .bind(library_id)
    .bind(work_id)
    .fetch_all(&mut *conn)
    .await?;
    for (book, owner, held_elsewhere, has_data) in items {
        if held_elsewhere {
            sqlx::query("UPDATE books SET seq = ? WHERE id = ?")
                .bind(seq)
                .bind(&book)
                .execute(&mut *conn)
                .await?;
            continue;
        }
        if owner != by && has_data {
            // Their default library, or (it's this one) another of theirs.
            let keep: Option<String> = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT l.id FROM libraries l JOIN users u ON u.id = ?1
                 WHERE l.id IN {} AND l.id != ?2
                 ORDER BY l.id = u.default_library_id DESC, l.created_at LIMIT 1",
                owned("?1")
            )))
            .bind(&owner)
            .bind(library_id)
            .fetch_optional(&mut *conn)
            .await?;
            if let Some(keep) = keep {
                let now = crate::util::now_ms();
                hold(conn, &keep, work_id, now, seq).await?;
                items_for_owners(conn, &keep, work_id, now, seq).await?;
                continue;
            }
        }
        remove_item(conn, &book, seq).await?;
    }
    Ok(true)
}

/// SQL: whether the reader has their own data on item `b` (an alias):
/// reading it now, a rating, notes, tags, or any reading.
pub fn has_data_sql(b: &str) -> String {
    format!(
        "({b}.active = 1 OR {b}.rating > 0 OR {b}.notes != ''
          OR EXISTS (SELECT 1 FROM readings xr WHERE xr.book_id = {b}.id AND xr.deleted = 0)
          OR EXISTS (SELECT 1 FROM book_tags xt WHERE xt.book_id = {b}.id AND xt.present = 1))"
    )
}

/// Takes an item out of its reader's catalog with all of its history.
pub async fn remove_item(conn: &mut SqliteConnection, book_id: &str, seq: i64) -> sqlx::Result<()> {
    for sql in [
        "UPDATE readings SET deleted = 1, seq = ?1 WHERE book_id = ?2",
        "UPDATE book_tags SET present = 0, seq = ?1 WHERE book_id = ?2",
        "UPDATE progress_events SET deleted = 1, seq = ?1 WHERE reading_id IN (SELECT id FROM readings WHERE book_id = ?2)",
        "UPDATE books SET deleted = 1, notes = '', rating = 0, seq = ?1 WHERE id = ?2",
    ] {
        sqlx::query(sql)
            .bind(seq)
            .bind(book_id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// The holding a new copy of the user's book goes into: in `asked` if that
/// library is theirs and holds the book; otherwise their default library's,
/// if it holds it; otherwise the first of their libraries to hold it.
async fn copy_holding(
    conn: &mut SqliteConnection,
    user_id: &str,
    book_id: &str,
    asked: Option<&str>,
) -> sqlx::Result<Option<String>> {
    let Some(work) = item_work(conn, user_id, book_id).await? else {
        return Ok(None);
    };
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT h.id FROM holdings h
         WHERE h.work_id = ?2 AND h.deleted = 0 AND h.library_id IN {}
           AND (?3 IS NULL OR h.library_id = ?3)
         ORDER BY h.library_id = (SELECT default_library_id FROM users WHERE id = ?1) DESC, h.added_at
         LIMIT 1",
        owned("?1")
    )))
    .bind(user_id)
    .bind(&work)
    .bind(asked)
    .fetch_optional(conn)
    .await
}

/// The item a book ID stands for: itself, or the item it was merged into.
async fn resolve_book(conn: &mut SqliteConnection, id: &str) -> sqlx::Result<String> {
    let mut id = id.to_owned();
    // Merges point at live items, so one step is the rule; a few allow for
    // an item merged again later.
    for _ in 0..8 {
        let into: Option<Option<String>> =
            sqlx::query_scalar("SELECT merged_into FROM books WHERE id = ?")
                .bind(&id)
                .fetch_optional(&mut *conn)
                .await?;
        match into {
            Some(Some(k)) => id = k,
            _ => break,
        }
    }
    Ok(id)
}

/// The operation with its book IDs resolved (see `resolve_book`).
async fn resolved(conn: &mut SqliteConnection, op: &OpKind) -> sqlx::Result<OpKind> {
    use OpKind::*;
    let mut op = op.clone();
    match &mut op {
        BookSet { id, .. } | BookDelete { id } => *id = resolve_book(conn, id).await?,
        LibraryAdd { book_id, .. }
        | LibraryRemove { book_id, .. }
        | TagSet { book_id, .. }
        | CopyCreate { book_id, .. }
        | ReadingCreate { book_id, .. } => *book_id = resolve_book(conn, book_id).await?,
        _ => {}
    }
    Ok(op)
}

/// Merges a reader's item `dup` into `keep` (the same book, twice): its
/// readings and tags move over; of its fields, what was set on it (a rating,
/// notes, active, edited details) comes along where it's the later change;
/// `keep` keeps its place in Reading. `dup` is removed, pointing at `keep`.
pub async fn merge_items(
    conn: &mut SqliteConnection,
    keep: &str,
    dup: &str,
    seq: i64,
) -> sqlx::Result<()> {
    type Fields = (
        bool,
        i64,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    );
    let load = |id: &str| {
        sqlx::query_as::<_, Fields>(
            "SELECT active, rating, notes, title_override, authors_override, cover_override, clock FROM books WHERE id = ?",
        )
        .bind(id.to_owned())
    };
    let k: Fields = load(keep).fetch_one(&mut *conn).await?;
    let d: Fields = load(dup).fetch_one(&mut *conn).await?;
    let (kc, dc) = (parse_clock(&k.6), parse_clock(&d.6));
    let mut clock = kc.clone();
    // Whether the duplicate's value for `f` (set, not a default) wins.
    let mut take = |f: &str, set_on_dup: bool, set_on_keep: bool| {
        let later = dc.get(f).map(String::as_str).unwrap_or("")
            > kc.get(f).map(String::as_str).unwrap_or("");
        let wins = set_on_dup && (!set_on_keep || later);
        if wins && let Some(c) = dc.get(f) {
            clock.insert(f.to_owned(), c.clone());
        }
        wins
    };
    let active = if take("active", d.0, k.0) { d.0 } else { k.0 };
    let rating = if take("rating", d.1 > 0, k.1 > 0) {
        d.1
    } else {
        k.1
    };
    let notes = if take("notes", !d.2.is_empty(), !k.2.is_empty()) {
        d.2
    } else {
        k.2
    };
    let title = if take("title_override", d.3.is_some(), k.3.is_some()) {
        d.3
    } else {
        k.3
    };
    let authors = if take("authors_override", d.4.is_some(), k.4.is_some()) {
        d.4
    } else {
        k.4
    };
    let cover = if take("cover_override", d.5.is_some(), k.5.is_some()) {
        d.5
    } else {
        k.5
    };
    sqlx::query(
        "UPDATE books SET active = ?, rating = ?, notes = ?, title_override = ?, authors_override = ?,
         cover_override = ?, clock = ?, seq = ? WHERE id = ?",
    )
    .bind(active)
    .bind(rating)
    .bind(notes)
    .bind(title)
    .bind(authors)
    .bind(cover)
    .bind(serde_json::to_string(&clock).unwrap())
    .bind(seq)
    .bind(keep)
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE readings SET book_id = ?, seq = ? WHERE book_id = ?")
        .bind(keep)
        .bind(seq)
        .bind(dup)
        .execute(&mut *conn)
        .await?;
    // Tags: the later of the two for each tag; the duplicate's are cleared.
    sqlx::query(
        "INSERT INTO book_tags (book_id, user_id, tag, present, clock, seq)
         SELECT ?1, user_id, tag, present, clock, ?3 FROM book_tags WHERE book_id = ?2 AND true
         ON CONFLICT(book_id, tag) DO UPDATE SET present = excluded.present, clock = excluded.clock, seq = excluded.seq
         WHERE excluded.clock > book_tags.clock",
    )
    .bind(keep)
    .bind(dup)
    .bind(seq)
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE book_tags SET present = 0, seq = ? WHERE book_id = ?")
        .bind(seq)
        .bind(dup)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE books SET deleted = 1, notes = '', rating = 0, merged_into = ?, seq = ? WHERE id = ?",
    )
    .bind(keep)
    .bind(seq)
    .bind(dup)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The work of a live item of the user's, if it is one.
async fn item_work(
    conn: &mut SqliteConnection,
    user_id: &str,
    book_id: &str,
) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT work_id FROM books WHERE id = ? AND user_id = ? AND deleted = 0")
        .bind(book_id)
        .bind(user_id)
        .fetch_optional(conn)
        .await
}

/// The book's owner and deleted flag, if it exists.
async fn book_owner(
    conn: &mut SqliteConnection,
    book_id: &str,
) -> sqlx::Result<Option<(String, bool)>> {
    sqlx::query_as("SELECT user_id, deleted FROM books WHERE id = ?")
        .bind(book_id)
        .fetch_optional(conn)
        .await
}

async fn live_book(
    conn: &mut SqliteConnection,
    user_id: &str,
    book_id: &str,
) -> sqlx::Result<bool> {
    Ok(matches!(book_owner(conn, book_id).await?, Some((u, false)) if u == user_id))
}

/// Progress chain context for one operation (see `mau_core::progress`).
pub struct ChainCtx<'a> {
    pub info: &'a mau_core::progress::ChainInfo,
    /// Outcome per chain in this batch: `None` until its first change is judged.
    pub outcomes: &'a mut Vec<Option<bool>>,
}

pub async fn apply(
    conn: &mut SqliteConnection,
    user_id: &str,
    seq: i64,
    op: &Op,
    chain: Option<ChainCtx<'_>>,
) -> ApiResult<Applied> {
    check_hlc(&op.hlc)?;
    for id in new_ids(&op.op) {
        check_id(id)?;
    }
    let hlc = op.hlc.as_str();
    // A book merged into another (a duplicate) stands for that one.
    let kind = resolved(conn, &op.op).await?;
    use OpKind::*;
    match &kind {
        BookCreate {
            id,
            library_id,
            work_id,
            rank,
            added_at,
        } => {
            if !mau_core::rank::is_valid(rank) {
                return Err(bad("bad rank"));
            }
            if let Some(l) = library_id {
                check_id(l)?;
            }
            if !work_visible(conn, user_id, work_id).await? {
                return Ok(Applied::Dropped);
            }
            let Some(library) = library_for(conn, user_id, library_id.as_deref()).await? else {
                return Ok(Applied::Dropped);
            };
            // One item per book: a second (two devices offline) isn't made.
            // Its ID is recorded as merged into the existing item, so the
            // device drops it and its later changes reach the existing one.
            let existing: Option<String> = sqlx::query_scalar(
                "SELECT id FROM books WHERE user_id = ? AND work_id = ? AND deleted = 0 AND id != ?",
            )
            .bind(user_id)
            .bind(work_id)
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
            if let Some(keep) = existing {
                let n = sqlx::query(
                    "INSERT INTO books (id, user_id, work_id, rank, added_at, deleted, merged_into, clock, seq)
                     VALUES (?, ?, ?, ?, ?, 1, ?, '{}', ?) ON CONFLICT(id) DO NOTHING",
                )
                .bind(id)
                .bind(user_id)
                .bind(work_id)
                .bind(rank)
                .bind(added_at)
                .bind(&keep)
                .bind(seq)
                .execute(&mut *conn)
                .await?
                .rows_affected();
                if n == 0 {
                    return Ok(Applied::Dropped);
                }
                // It was added to this library: the item is in it now too.
                let (_, new) = hold(conn, &library, work_id, *added_at, seq).await?;
                if new {
                    items_for_owners(conn, &library, work_id, *added_at, seq).await?;
                }
                return Ok(Applied::Yes);
            }
            let fields = [
                "rank",
                "active",
                "rating",
                "notes",
                "title_override",
                "authors_override",
                "cover_override",
            ];
            let n = sqlx::query(
                "INSERT INTO books (id, user_id, work_id, rank, added_at, clock, seq) VALUES (?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(id) DO NOTHING",
            )
            .bind(id)
            .bind(user_id)
            .bind(work_id)
            .bind(rank)
            .bind(added_at)
            .bind(full_clock(&fields, hlc))
            .bind(seq)
            .execute(&mut *conn)
            .await?
            .rows_affected();
            if n == 0 {
                return Ok(Applied::Dropped);
            }
            // The library holds it now; its other owners get an item too.
            hold(conn, &library, work_id, *added_at, seq).await?;
            items_for_owners(conn, &library, work_id, *added_at, seq).await?;
            Ok(Applied::Yes)
        }
        BookSet { id, fields } => {
            let row: Option<(String, bool, String, bool, i64, String, Option<String>, Option<String>, Option<String>, String)> =
                sqlx::query_as(
                    "SELECT user_id, deleted, rank, active, rating, notes, title_override, authors_override, cover_override, clock
                     FROM books WHERE id = ?",
                )
                .bind(id)
                .fetch_optional(&mut *conn)
                .await?;
            let Some((
                owner,
                deleted,
                mut rank,
                mut active,
                mut rating,
                mut notes,
                mut title_o,
                mut authors_o,
                mut cover_o,
                clock,
            )) = row
            else {
                return Ok(Applied::Dropped);
            };
            if owner != user_id || deleted {
                return Ok(Applied::Dropped);
            }
            let mut clock = parse_clock(&clock);
            let mut changed = false;
            if let Some(v) = &fields.rank {
                if !mau_core::rank::is_valid(v) {
                    return Err(bad("bad rank"));
                }
                if claim(&mut clock, "rank", hlc) {
                    rank = v.clone();
                    changed = true;
                }
            }
            if let Some(v) = fields.active
                && claim(&mut clock, "active", hlc)
            {
                active = v;
                changed = true;
            }
            if let Some(v) = fields.rating {
                if !(0..=5).contains(&v) {
                    return Err(bad("rating must be 0–5"));
                }
                if claim(&mut clock, "rating", hlc) {
                    rating = v;
                    changed = true;
                }
            }
            if let Some(v) = &fields.notes {
                let v = clean_text(v, 20_000, "notes")?;
                if claim(&mut clock, "notes", hlc) {
                    notes = v;
                    changed = true;
                }
            }
            if let Some(v) = &fields.title_override {
                let v = clean_text(v, 300, "title")?;
                if claim(&mut clock, "title_override", hlc) {
                    title_o = (!v.is_empty()).then_some(v);
                    changed = true;
                }
            }
            if let Some(v) = &fields.authors_override {
                let names: Vec<String> = v
                    .iter()
                    .map(|n| n.trim().to_string())
                    .filter(|n| !n.is_empty())
                    .collect();
                if names.len() > 20 || names.iter().any(|n| n.chars().count() > 200) {
                    return Err(bad("too many or too long author names"));
                }
                if claim(&mut clock, "authors_override", hlc) {
                    authors_o = (!names.is_empty()).then(|| serde_json::to_string(&names).unwrap());
                    changed = true;
                }
            }
            if let Some(v) = &fields.cover_override
                && !v.is_empty()
                && !is_cover_hash(v)
            {
                return Err(bad("bad cover"));
            }
            if let Some(v) = &fields.cover_override
                && claim(&mut clock, "cover_override", hlc)
            {
                cover_o = (!v.is_empty()).then(|| v.clone());
                changed = true;
            }
            if !changed {
                return Ok(Applied::Dropped);
            }
            sqlx::query(
                "UPDATE books SET rank = ?, active = ?, rating = ?, notes = ?, title_override = ?, authors_override = ?,
                 cover_override = ?, clock = ?, seq = ? WHERE id = ?",
            )
            .bind(rank)
            .bind(active)
            .bind(rating)
            .bind(notes)
            .bind(title_o)
            .bind(authors_o)
            .bind(cover_o)
            .bind(serde_json::to_string(&clock).unwrap())
            .bind(seq)
            .bind(id)
            .execute(&mut *conn)
            .await?;
            Ok(Applied::Yes)
        }
        BookDelete { id } => {
            let Some(work) = item_work(conn, user_id, id).await? else {
                return Ok(Applied::Dropped);
            };
            // Out of every library of the reader's that holds it; that takes
            // the item (and anyone's whose item was only there) with it.
            let libraries: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT library_id FROM holdings WHERE work_id = ?2 AND deleted = 0 AND library_id IN {}",
                owned("?1")
            )))
            .bind(user_id)
            .bind(&work)
            .fetch_all(&mut *conn)
            .await?;
            for l in libraries {
                unhold(conn, &l, &work, seq, user_id).await?;
            }
            // Held nowhere (or a second item for the same work): just go.
            if item_work(conn, user_id, id).await?.is_some() {
                remove_item(conn, id, seq).await?;
            }
            Ok(Applied::Yes)
        }
        LibraryAdd {
            book_id,
            library_id,
        } => {
            let Some(work) = item_work(conn, user_id, book_id).await? else {
                return Ok(Applied::Dropped);
            };
            let Some(library) = library_for(conn, user_id, Some(library_id)).await? else {
                return Ok(Applied::Dropped);
            };
            let (_, new) = hold(conn, &library, &work, crate::util::now_ms(), seq).await?;
            if !new {
                return Ok(Applied::Dropped);
            }
            items_for_owners(conn, &library, &work, crate::util::now_ms(), seq).await?;
            Ok(Applied::Yes)
        }
        LibraryRemove {
            book_id,
            library_id,
        } => {
            let Some(work) = item_work(conn, user_id, book_id).await? else {
                return Ok(Applied::Dropped);
            };
            if library_for(conn, user_id, Some(library_id))
                .await?
                .is_none()
            {
                return Ok(Applied::Dropped);
            }
            Ok(if unhold(conn, library_id, &work, seq, user_id).await? {
                Applied::Yes
            } else {
                Applied::Dropped
            })
        }
        TagSet {
            book_id,
            tag,
            present,
        } => {
            let tag = clean_tag(tag)?;
            if !live_book(conn, user_id, book_id).await? {
                return Ok(Applied::Dropped);
            }
            let n = sqlx::query(
                "INSERT INTO book_tags (book_id, user_id, tag, present, clock, seq) VALUES (?, ?, ?, ?, ?, ?)
                 ON CONFLICT(book_id, tag) DO UPDATE SET present = excluded.present, clock = excluded.clock, seq = excluded.seq
                 WHERE excluded.clock > book_tags.clock",
            )
            .bind(book_id)
            .bind(user_id)
            .bind(&tag)
            .bind(present)
            .bind(hlc)
            .bind(seq)
            .execute(&mut *conn)
            .await?
            .rows_affected();
            Ok(if n == 1 {
                Applied::Yes
            } else {
                Applied::Dropped
            })
        }
        CopyCreate {
            id,
            book_id,
            library_id,
            format,
            location,
            edition_id,
        } => {
            if !FORMATS.contains(&format.as_str()) {
                return Err(bad("unknown format"));
            }
            let location = clean_text(location, 200, "location")?;
            let Some(holding) = copy_holding(conn, user_id, book_id, library_id.as_deref()).await?
            else {
                return Ok(Applied::Dropped);
            };
            let n = sqlx::query(
                "INSERT INTO copies (id, holding_id, format, location, edition_id, clock, seq)
                 VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO NOTHING",
            )
            .bind(id)
            .bind(&holding)
            .bind(format)
            .bind(location)
            .bind(
                holding_edition(conn, user_id, &holding, edition_id.as_deref().unwrap_or(""))
                    .await?,
            )
            .bind(full_clock(&["format", "location", "edition_id"], hlc))
            .bind(seq)
            .execute(&mut *conn)
            .await?
            .rows_affected();
            Ok(if n == 1 {
                Applied::Yes
            } else {
                Applied::Dropped
            })
        }
        CopySet { id, fields } => {
            let row: Option<(String, String, String, Option<String>, String)> =
                sqlx::query_as(AssertSqlSafe(format!(
                    "SELECT c.holding_id, c.format, c.location, c.edition_id, c.clock
                     FROM copies c JOIN holdings h ON h.id = c.holding_id
                     WHERE c.id = ?2 AND c.deleted = 0 AND h.library_id IN {}",
                    owned("?1")
                )))
                .bind(user_id)
                .bind(id)
                .fetch_optional(&mut *conn)
                .await?;
            let Some((holding, mut format, mut location, mut edition, clock)) = row else {
                return Ok(Applied::Dropped);
            };
            let mut clock = parse_clock(&clock);
            let mut changed = false;
            if let Some(v) = &fields.format {
                if !FORMATS.contains(&v.as_str()) {
                    return Err(bad("unknown format"));
                }
                if claim(&mut clock, "format", hlc) {
                    format = v.clone();
                    changed = true;
                }
            }
            if let Some(v) = &fields.location {
                let v = clean_text(v, 200, "location")?;
                if claim(&mut clock, "location", hlc) {
                    location = v;
                    changed = true;
                }
            }
            if let Some(v) = &fields.edition_id
                && claim(&mut clock, "edition_id", hlc)
            {
                edition = holding_edition(conn, user_id, &holding, v).await?;
                changed = true;
            }
            if !changed {
                return Ok(Applied::Dropped);
            }
            sqlx::query("UPDATE copies SET format = ?, location = ?, edition_id = ?, clock = ?, seq = ? WHERE id = ?")
                .bind(format)
                .bind(location)
                .bind(edition)
                .bind(serde_json::to_string(&clock).unwrap())
                .bind(seq)
                .bind(id)
                .execute(&mut *conn)
                .await?;
            Ok(Applied::Yes)
        }
        CopyDelete { id } => {
            let n = sqlx::query(AssertSqlSafe(format!(
                "UPDATE copies SET deleted = 1, seq = ?1 WHERE id = ?2 AND deleted = 0
                 AND holding_id IN (SELECT id FROM holdings WHERE library_id IN {})",
                owned("?3")
            )))
            .bind(seq)
            .bind(id)
            .bind(user_id)
            .execute(&mut *conn)
            .await?
            .rows_affected();
            Ok(if n == 1 {
                Applied::Yes
            } else {
                Applied::Dropped
            })
        }
        ReadingCreate {
            id,
            book_id,
            started_on,
            total,
            unit,
            pages,
        } => {
            check_date(started_on)?;
            if *total < 1 || *total > MAX_PAGES {
                return Err(bad("total pages out of range"));
            }
            if *unit == Unit::Percent && *total != 100 {
                return Err(bad("a percent reading's total is 100"));
            }
            if let Some(p) = pages
                && !(1..=MAX_PAGES).contains(p)
            {
                return Err(bad("pages out of range"));
            }
            let pages = pages.filter(|_| *unit == Unit::Percent);
            if !live_book(conn, user_id, book_id).await? {
                return Ok(Applied::Dropped);
            }
            let n = sqlx::query(
                "INSERT INTO readings (id, book_id, user_id, started_on, total, unit, pages, pos_clock, clock, seq)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO NOTHING",
            )
            .bind(id)
            .bind(book_id)
            .bind(user_id)
            .bind(started_on)
            .bind(total)
            .bind(unit.as_str())
            .bind(pages)
            .bind(hlc)
            .bind(full_clock(&["total", "finished_on", "pages"], hlc))
            .bind(seq)
            .execute(&mut *conn)
            .await?
            .rows_affected();
            Ok(if n == 1 {
                Applied::Yes
            } else {
                Applied::Dropped
            })
        }
        ReadingSet { id, fields } => {
            type Row = (
                String,
                bool,
                i64,
                Option<String>,
                String,
                String,
                Option<i64>,
            );
            let row: Option<Row> = sqlx::query_as(
                "SELECT user_id, deleted, total, finished_on, clock, unit, pages FROM readings WHERE id = ?",
            )
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
            let Some((owner, deleted, mut total, mut finished, clock, unit, mut pages)) = row
            else {
                return Ok(Applied::Dropped);
            };
            if owner != user_id || deleted {
                return Ok(Applied::Dropped);
            }
            let unit = Unit::parse(&unit);
            let mut clock = parse_clock(&clock);
            let mut changed = false;
            // A total for a percent reading, or a page count for a pages
            // reading, was meant for the other unit (another device switched
            // meanwhile): it's ignored.
            if let Some(t) = fields.total {
                if !(1..=MAX_PAGES).contains(&t) {
                    return Err(bad("total pages out of range"));
                }
                if unit == Unit::Pages && claim(&mut clock, "total", hlc) {
                    total = t;
                    changed = true;
                }
            }
            if let Some(p) = fields.pages {
                if !(0..=MAX_PAGES).contains(&p) {
                    return Err(bad("pages out of range"));
                }
                if unit == Unit::Percent && claim(&mut clock, "pages", hlc) {
                    pages = (p > 0).then_some(p);
                    changed = true;
                }
            }
            if let Some(f) = &fields.finished_on {
                if !f.is_empty() {
                    check_date(f)?;
                }
                if claim(&mut clock, "finished_on", hlc) {
                    finished = (!f.is_empty()).then(|| f.clone());
                    changed = true;
                }
            }
            if !changed {
                return Ok(Applied::Dropped);
            }
            sqlx::query(
                "UPDATE readings SET total = ?, finished_on = ?, pages = ?, clock = ?, seq = ? WHERE id = ?",
            )
            .bind(total)
            .bind(finished)
            .bind(pages)
            .bind(serde_json::to_string(&clock).unwrap())
            .bind(seq)
            .bind(id)
            .execute(&mut *conn)
            .await?;
            Ok(Applied::Yes)
        }
        ReadingDelete { id } => {
            let n = sqlx::query("UPDATE readings SET deleted = 1, seq = ? WHERE id = ? AND user_id = ? AND deleted = 0")
                .bind(seq)
                .bind(id)
                .bind(user_id)
                .execute(&mut *conn)
                .await?
                .rows_affected();
            if n == 0 {
                return Ok(Applied::Dropped);
            }
            sqlx::query("UPDATE progress_events SET deleted = 1, seq = ? WHERE reading_id = ?")
                .bind(seq)
                .bind(id)
                .execute(&mut *conn)
                .await?;
            Ok(Applied::Yes)
        }
        Progress {
            event_id,
            reading_id,
            base,
            from,
            to,
            local_date,
            unit,
        } => {
            check_date(local_date)?;
            check_pages(*from)?;
            check_pages(*to)?;
            let _ = base;
            if !move_position(
                conn,
                user_id,
                reading_id,
                chain,
                hlc,
                Move {
                    to: *to,
                    unit: Some(*unit),
                },
                seq,
            )
            .await?
            {
                return Ok(Applied::Dropped);
            }
            sqlx::query(
                "INSERT INTO progress_events (id, reading_id, user_id, hlc, local_date, from_page, to_page, unit, seq)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id) DO NOTHING",
            )
            .bind(event_id)
            .bind(reading_id)
            .bind(user_id)
            .bind(hlc)
            .bind(local_date)
            .bind(from)
            .bind(to)
            .bind(unit.as_str())
            .bind(seq)
            .execute(&mut *conn)
            .await?;
            Ok(Applied::Yes)
        }
        ProgressUndo {
            reading_id,
            event_id,
            base,
            to,
            unit,
        } => {
            check_pages(*to)?;
            let _ = base;
            if !move_position(
                conn,
                user_id,
                reading_id,
                chain,
                hlc,
                Move {
                    to: *to,
                    unit: Some(*unit),
                },
                seq,
            )
            .await?
            {
                return Ok(Applied::Dropped);
            }
            sqlx::query(
                "UPDATE progress_events SET deleted = 1, seq = ? WHERE id = ? AND reading_id = ?",
            )
            .bind(seq)
            .bind(event_id)
            .bind(reading_id)
            .execute(&mut *conn)
            .await?;
            Ok(Applied::Yes)
        }
        ProgressUnit {
            reading_id,
            base,
            unit,
            total,
            to,
        } => {
            let _ = base;
            match unit {
                Unit::Percent if *total != 100 => {
                    return Err(bad("a percent reading's total is 100"));
                }
                _ if !(1..=MAX_PAGES).contains(total) => {
                    return Err(bad("total pages out of range"));
                }
                _ => {}
            }
            if !(0..=*total).contains(to) {
                return Err(bad("position out of range"));
            }
            let row: Option<(String, i64, String)> =
                sqlx::query_as("SELECT unit, total, clock FROM readings WHERE id = ?")
                    .bind(reading_id)
                    .fetch_optional(&mut *conn)
                    .await?;
            let Some((old_unit, old_total, clock)) = row else {
                return Ok(Applied::Dropped);
            };
            if !move_position(
                conn,
                user_id,
                reading_id,
                chain,
                hlc,
                Move {
                    to: *to,
                    unit: None,
                },
                seq,
            )
            .await?
            {
                return Ok(Applied::Dropped);
            }
            // Going to percent keeps a known page count; going to pages
            // makes it the total. Older total and page-count edits lose.
            let mut clock = parse_clock(&clock);
            for f in ["total", "pages"] {
                clock.insert(f.to_owned(), hlc.to_owned());
            }
            let pages = (*unit == Unit::Percent && Unit::parse(&old_unit) == Unit::Pages)
                .then_some(old_total);
            sqlx::query(
                "UPDATE readings SET unit = ?, total = ?,
                     pages = CASE WHEN ? = 'pages' THEN NULL ELSE COALESCE(?, pages) END,
                     clock = ? WHERE id = ?",
            )
            .bind(unit.as_str())
            .bind(total)
            .bind(unit.as_str())
            .bind(pages)
            .bind(serde_json::to_string(&clock).unwrap())
            .bind(reading_id)
            .execute(&mut *conn)
            .await?;
            Ok(Applied::Yes)
        }
        WorkCreate { work } => create_private_work(conn, user_id, seq, work).await,
    }
}

/// Where a position change goes: `to`, in the unit the device saw (`None`
/// for a unit switch, which applies whatever the unit).
struct Move {
    to: i64,
    unit: Option<Unit>,
}

/// The fork-aware position rule. Returns false if the move loses.
async fn move_position(
    conn: &mut SqliteConnection,
    user_id: &str,
    reading_id: &str,
    chain: Option<ChainCtx<'_>>,
    hlc: &str,
    Move { to, unit }: Move,
    seq: i64,
) -> ApiResult<bool> {
    let Some(ChainCtx { info, outcomes }) = chain else {
        return Err(ApiError::internal(
            "progress operation without chain context",
        ));
    };
    let row: Option<(String, bool, String, String)> =
        sqlx::query_as("SELECT user_id, deleted, pos_clock, unit FROM readings WHERE id = ?")
            .bind(reading_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some((owner, deleted, current, current_unit)) = row else {
        return Ok(false);
    };
    if owner != user_id || deleted {
        return Ok(false);
    }
    // A move in the other unit (another device switched meanwhile) loses,
    // and the rest of its chain with it.
    if unit.is_some_and(|u| u != Unit::parse(&current_unit)) {
        if info.first {
            outcomes[info.chain] = Some(false);
        }
        return Ok(false);
    }
    if !info.first {
        // Later links follow the chain's verdict.
        if outcomes[info.chain] != Some(true) {
            return Ok(false);
        }
    } else {
        let decision = mau_core::progress::decide(&current, &info.root, &info.tip);
        outcomes[info.chain] = Some(decision != mau_core::progress::Decision::Lose);
        match decision {
            mau_core::progress::Decision::Lose => return Ok(false),
            mau_core::progress::Decision::Append => {}
            mau_core::progress::Decision::ReplaceAfter(fork) => {
                // Another device moved on from `fork` and lost: its events stop counting.
                sqlx::query("UPDATE progress_events SET deleted = 1, seq = ? WHERE reading_id = ? AND hlc > ? AND deleted = 0")
                .bind(seq)
                .bind(reading_id)
                .bind(fork)
                .execute(&mut *conn)
                .await?;
            }
        }
    }
    sqlx::query("UPDATE readings SET pos = ?, pos_clock = ?, seq = ? WHERE id = ?")
        .bind(to)
        .bind(hlc)
        .bind(seq)
        .bind(reading_id)
        .execute(&mut *conn)
        .await?;
    Ok(true)
}

pub fn clean_people(people: &[Person]) -> ApiResult<Vec<Person>> {
    let out: Vec<Person> = people
        .iter()
        .map(|p| Person {
            name: p.name.trim().to_string(),
            role: p.role.clone(),
        })
        .filter(|p| !p.name.is_empty())
        .collect();
    if out.len() > 30 {
        return Err(bad("too many people"));
    }
    for p in &out {
        if !["author", "translator", "editor", "illustrator"].contains(&p.role.as_str())
            || p.name.chars().count() > 200
        {
            return Err(bad("bad person"));
        }
    }
    Ok(out)
}

async fn create_private_work(
    conn: &mut SqliteConnection,
    user_id: &str,
    seq: i64,
    work: &NewWork,
) -> ApiResult<Applied> {
    let title = clean_text(&work.title, 300, "title")?;
    if title.is_empty() {
        return Err(bad("A title is required."));
    }
    let people = clean_people(&work.people)?;
    if !people.iter().any(|p| p.role == "author") {
        return Err(bad("At least one author is required."));
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM works WHERE id = ?)")
        .bind(&work.id)
        .fetch_one(&mut *conn)
        .await?;
    if exists {
        return Ok(Applied::Dropped);
    }
    if let Some(l) = &work.library_id {
        check_id(l)?;
    }
    // The entry belongs to a library of the reader's.
    let Some(library) = library_for(conn, user_id, work.library_id.as_deref()).await? else {
        return Ok(Applied::Dropped);
    };
    sqlx::query("INSERT INTO works (id, title, first_year, library_id, added_by, source, created_at, seq) VALUES (?, ?, ?, ?, ?, 'manual', ?, ?)")
        .bind(&work.id)
        .bind(&title)
        .bind(work.first_year)
        .bind(&library)
        .bind(user_id)
        .bind(crate::util::now_ms())
        .bind(seq)
        .execute(&mut *conn)
        .await?;
    insert_people(conn, &work.id, &people).await?;
    if let Some(e) = &work.edition {
        insert_edition(conn, &work.id, Some(&library), e, seq).await?;
    }
    Ok(Applied::Yes)
}

pub async fn insert_people(
    conn: &mut SqliteConnection,
    work_id: &str,
    people: &[Person],
) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM work_people WHERE work_id = ?")
        .bind(work_id)
        .execute(&mut *conn)
        .await?;
    for (i, p) in people.iter().enumerate() {
        sqlx::query("INSERT INTO work_people (work_id, position, name, role) VALUES (?, ?, ?, ?)")
            .bind(work_id)
            .bind(i as i64)
            .bind(&p.name)
            .bind(&p.role)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// `library`: the library a private edition belongs to; none for the
/// shared catalog.
pub async fn insert_edition(
    conn: &mut SqliteConnection,
    work_id: &str,
    library: Option<&str>,
    e: &NewEdition,
    seq: i64,
) -> ApiResult<()> {
    let isbn = match e.isbn13.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(
            mau_core::isbn::normalize(raw).ok_or_else(|| bad("That ISBN doesn't look right."))?,
        ),
        None => None,
    };
    let binding = e.binding.as_deref().filter(|b| FORMATS.contains(b));
    sqlx::query(
        "INSERT INTO editions (id, work_id, publisher, binding, year, isbn13, pages, library_id, source, seq)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'manual', ?) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&e.id)
    .bind(work_id)
    .bind(e.publisher.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(binding)
    .bind(e.year)
    .bind(isbn)
    .bind(e.pages.filter(|p| (1..=MAX_PAGES).contains(p)))
    .bind(library)
    .bind(seq)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Pulling changes

#[derive(Debug, Default, Serialize, TS)]
#[ts(export)]
pub struct Changes {
    /// The change number to send as `since` next time.
    #[ts(type = "number")]
    pub seq: i64,
    pub books: Vec<BookRow>,
    pub tags: Vec<TagRow>,
    pub copies: Vec<CopyRow>,
    pub readings: Vec<ReadingRow>,
    pub events: Vec<EventRow>,
    pub works: Vec<WorkRow>,
    /// The reader's libraries, all of them every time (there are few):
    /// whatever names a library missing here is no longer theirs.
    pub libraries: Vec<crate::libraries::LibraryRow>,
}

type BookTuple = (
    String,
    Option<String>,
    String,
    String,
    bool,
    i64,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    i64,
    bool,
    String,
);

fn book_from(t: BookTuple) -> BookRow {
    let mut library_ids: Vec<String> =
        t.1.and_then(|l| serde_json::from_str(&l).ok())
            .unwrap_or_default();
    library_ids.sort();
    BookRow {
        id: t.0,
        library_ids,
        work_id: t.2,
        rank: t.3,
        active: t.4,
        rating: t.5,
        notes: t.6,
        title_override: t.7,
        authors_override: t.8.and_then(|a| serde_json::from_str(&a).ok()),
        cover_override: t.9,
        added_at: t.10,
        deleted: t.11,
        clock: parse_clock(&t.12),
    }
}

pub async fn pull(conn: &mut SqliteConnection, user_id: &str, since: i64) -> ApiResult<Changes> {
    let seq = current_seq(conn).await?;
    let mut changes = rows(conn, user_id, Scope::Since(since)).await?;
    changes.seq = seq;

    // Works: those of changed books, plus catalog edits to works on the list
    // (found from the edits, by index, not by reading the whole list). A new
    // device gets every book, so their works are all there already.
    let mut work_ids: HashSet<String> = changes.books.iter().map(|b| b.work_id.clone()).collect();
    if since > 0 {
        let edited: Vec<String> = sqlx::query_scalar(
            "SELECT c.id FROM (
                 SELECT id FROM works WHERE seq > ?2
                 UNION ALL SELECT work_id FROM editions WHERE seq > ?2
             ) c WHERE EXISTS(SELECT 1 FROM books b WHERE b.work_id = c.id AND b.user_id = ?1 AND b.deleted = 0)",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(&mut *conn)
        .await?;
        work_ids.extend(edited);
    }
    let work_ids: Vec<String> = work_ids.into_iter().collect();
    changes.works = load_works(conn, &work_ids, Viewer::Reader(user_id)).await?;
    changes.libraries = crate::libraries::list_for(conn, user_id).await?;
    Ok(changes)
}

/// Which of a user's rows to read.
enum Scope<'a> {
    /// Changed after this change number; with 0 (a new device, which has
    /// nothing to delete) live rows only.
    Since(i64),
    /// The live rows of these books (a page of a new device's download).
    Books(&'a [String]),
}

/// A user's rows (all but works) in `scope`.
async fn rows(conn: &mut SqliteConnection, user_id: &str, scope: Scope<'_>) -> ApiResult<Changes> {
    // ?1 user, ?2 since, ?3 book IDs (JSON); each condition uses one of them.
    let (since, ids, by_book) = match scope {
        Scope::Since(n) => (n, "[]".to_owned(), false),
        Scope::Books(ids) => (
            0,
            serde_json::to_string(ids).expect("strings serialize"),
            true,
        ),
    };
    // The SQL is put together from the constant pieces below only.
    // `member`: how a row belongs to one of the books.
    let cond = |member: &str, live: &str| {
        if by_book {
            format!("user_id = ?1 AND {member} AND {live}")
        } else {
            format!("user_id = ?1 AND seq > ?2 AND (?2 > 0 OR {live})")
        }
    };
    let of_books = "book_id IN (SELECT value FROM json_each(?3))";

    let books: Vec<BookTuple> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT id,
                (SELECT json_group_array(h.library_id) FROM holdings h
                 JOIN library_owners o ON o.library_id = h.library_id AND o.user_id = books.user_id
                 WHERE h.work_id = books.work_id AND h.deleted = 0),
                work_id, rank, active, rating, notes, title_override, authors_override, cover_override, added_at, deleted, clock
         FROM books WHERE {}",
        cond("id IN (SELECT value FROM json_each(?3))", "deleted = 0")
    )))
    .bind(user_id)
    .bind(since)
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    let tags: Vec<(String, String, bool, String)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT book_id, tag, present, clock FROM book_tags WHERE {}",
        cond(of_books, "present = 1")
    )))
    .bind(user_id)
    .bind(since)
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    // Copies belong to the libraries' holdings: each reaches the reader under
    // their item for the work (the first, should there be two).
    type CopyTuple = (
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        bool,
        String,
    );
    let copies: Vec<CopyTuple> =
        sqlx::query_as(AssertSqlSafe(format!(
            "SELECT c.id, b.id, h.library_id, c.format, c.location, c.edition_id, c.deleted, c.clock
             FROM copies c JOIN holdings h ON h.id = c.holding_id
             JOIN library_owners o ON o.library_id = h.library_id AND o.user_id = ?1
             JOIN books b ON b.id = (SELECT MIN(x.id) FROM books x
                                     WHERE x.user_id = ?1 AND x.work_id = h.work_id AND x.deleted = 0)
             WHERE {}",
            if by_book {
                "b.id IN (SELECT value FROM json_each(?3)) AND c.deleted = 0"
            } else {
                "c.seq > ?2 AND (?2 > 0 OR c.deleted = 0)"
            }
        )))
        .bind(user_id)
        .bind(since)
        .bind(&ids)
        .fetch_all(&mut *conn)
        .await?;
    type ReadingTuple = (
        String,
        String,
        String,
        Option<String>,
        String,
        i64,
        i64,
        Option<i64>,
        String,
        bool,
        String,
    );
    let readings: Vec<ReadingTuple> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT id, book_id, started_on, finished_on, unit, total, pos, pages, pos_clock, deleted, clock
         FROM readings WHERE {}",
        cond(of_books, "deleted = 0")
    )))
    .bind(user_id)
    .bind(since)
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    let events: Vec<(String, String, String, String, i64, i64, String, bool)> =
        sqlx::query_as(AssertSqlSafe(format!(
            "SELECT id, reading_id, hlc, local_date, from_page, to_page, unit, deleted FROM progress_events WHERE {}",
            cond(
                &format!("reading_id IN (SELECT id FROM readings WHERE {of_books})"),
                "deleted = 0"
            )
        )))
        .bind(user_id)
        .bind(since)
        .bind(&ids)
        .fetch_all(&mut *conn)
        .await?;

    Ok(Changes {
        seq: 0,
        books: books.into_iter().map(book_from).collect(),
        tags: tags
            .into_iter()
            .map(|(book_id, tag, present, clock)| TagRow {
                book_id,
                tag,
                present,
                clock,
            })
            .collect(),
        copies: copies
            .into_iter()
            .map(
                |(id, book_id, library_id, format, location, edition_id, deleted, clock)| CopyRow {
                    id,
                    book_id,
                    library_id,
                    format,
                    location,
                    edition_id,
                    deleted,
                    clock: parse_clock(&clock),
                },
            )
            .collect(),
        readings: readings
            .into_iter()
            .map(
                |(
                    id,
                    book_id,
                    started_on,
                    finished_on,
                    unit,
                    total,
                    pos,
                    pages,
                    pos_clock,
                    deleted,
                    clock,
                )| {
                    ReadingRow {
                        id,
                        book_id,
                        started_on,
                        finished_on,
                        unit: Unit::parse(&unit),
                        total,
                        pos,
                        pages,
                        pos_clock,
                        deleted,
                        clock: parse_clock(&clock),
                    }
                },
            )
            .collect(),
        events: events
            .into_iter()
            .map(
                |(id, reading_id, hlc, local_date, from_page, to_page, unit, deleted)| EventRow {
                    id,
                    reading_id,
                    hlc,
                    local_date,
                    from_page,
                    to_page,
                    unit: Unit::parse(&unit),
                    deleted,
                },
            )
            .collect(),
        works: Vec::new(),
        libraries: Vec::new(),
    })
}

/// Loads a work with its people and editions. Private works and editions
/// are only returned to their owner (`viewer`).
/// Who is looking at works: which manual entries they may see.
#[derive(Debug, Clone, Copy)]
pub enum Viewer<'a> {
    /// The shared catalog only.
    Shared,
    /// A reader: the shared catalog and the entries their libraries have.
    Reader(&'a str),
    /// Everything (an admin reviewing suggestions).
    All,
}

pub async fn load_work(
    conn: &mut SqliteConnection,
    id: &str,
    viewer: Viewer<'_>,
) -> sqlx::Result<Option<WorkRow>> {
    Ok(load_works(conn, &[id.to_owned()], viewer).await?.pop())
}

type EditionTuple = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
);

/// Loads works like `load_work`, in three queries however many there are
/// (a new device's first sync asks for its whole library). Works it can't
/// see are left out; the order is the database's.
pub async fn load_works(
    conn: &mut SqliteConnection,
    ids: &[String],
    viewer: Viewer<'_>,
) -> sqlx::Result<Vec<WorkRow>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids = serde_json::to_string(ids).expect("strings serialize");
    // ?2: the reader; with none, the shared catalog only, unless ?3 (all).
    let (reader, all) = match viewer {
        Viewer::Shared => ("", false),
        Viewer::Reader(u) => (u, false),
        Viewer::All => ("", true),
    };
    let works: Vec<(
        String,
        String,
        Option<i64>,
        Option<String>,
        Option<String>,
        bool,
    )> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT w.id, w.title, w.first_year, w.cover, w.library_id, w.suggested FROM works w
             WHERE w.id IN (SELECT value FROM json_each(?1)) AND (?3 OR {})",
        work_visible_sql("w", "?2")
    )))
    .bind(&ids)
    .bind(reader)
    .bind(all)
    .fetch_all(&mut *conn)
    .await?;
    let people: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT work_id, name, role FROM work_people
         WHERE work_id IN (SELECT value FROM json_each(?)) ORDER BY work_id, position",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    let editions: Vec<EditionTuple> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT e.work_id, e.id, e.publisher, e.binding, e.year, e.isbn13, e.pages, e.cover, e.library_id FROM editions e
         WHERE e.work_id IN (SELECT value FROM json_each(?1)) AND (?3 OR {})
         ORDER BY e.work_id, e.year IS NULL, e.year, e.id",
        edition_visible_sql("e", "?2")
    )))
    .bind(&ids)
    .bind(reader)
    .bind(all)
    .fetch_all(&mut *conn)
    .await?;

    let mut people_of: HashMap<String, Vec<Person>> = HashMap::new();
    for (work_id, name, role) in people {
        people_of
            .entry(work_id)
            .or_default()
            .push(Person { name, role });
    }
    let mut editions_of: HashMap<String, Vec<EditionRow>> = HashMap::new();
    for (work_id, id, publisher, binding, year, isbn13, pages, cover, owner) in editions {
        editions_of
            .entry(work_id.clone())
            .or_default()
            .push(EditionRow {
                id,
                work_id,
                publisher,
                binding,
                year,
                isbn13,
                pages,
                cover,
                private: owner.is_some(),
            });
    }
    Ok(works
        .into_iter()
        .map(|(id, title, first_year, cover, owner, suggested)| WorkRow {
            title,
            first_year,
            cover,
            private: owner.is_some(),
            suggested,
            people: people_of.remove(&id).unwrap_or_default(),
            editions: editions_of.remove(&id).unwrap_or_default(),
            id,
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Endpoint

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct SyncRequest {
    #[ts(type = "number")]
    pub since: i64,
    pub ops: Vec<Op>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct SyncResponse {
    /// IDs of operations that were ignored (stale or about deleted rows).
    pub dropped: Vec<String>,
    /// Operations rejected as invalid, with the reason. Devices discard them.
    pub rejected: Vec<Rejected>,
    pub changes: Changes,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Rejected {
    pub id: String,
    pub message: String,
}

const MAX_OPS: usize = 500;

/// Chain information for each progress operation in a batch (others: `None`),
/// and a fresh outcome table.
pub fn progress_chains(
    ops: &[Op],
) -> (
    Vec<Option<mau_core::progress::ChainInfo>>,
    Vec<Option<bool>>,
) {
    let changes: Vec<mau_core::progress::Change> = ops
        .iter()
        .filter_map(|op| match &op.op {
            OpKind::Progress {
                reading_id, base, ..
            }
            | OpKind::ProgressUndo {
                reading_id, base, ..
            }
            | OpKind::ProgressUnit {
                reading_id, base, ..
            } => Some(mau_core::progress::Change {
                reading: reading_id,
                base,
                hlc: &op.hlc,
            }),
            _ => None,
        })
        .collect();
    let infos = mau_core::progress::chains(&changes);
    let n = infos.iter().map(|c| c.chain + 1).max().unwrap_or(0);
    let mut infos = infos.into_iter();
    let per_op = ops
        .iter()
        .map(|op| match op.op {
            OpKind::Progress { .. } | OpKind::ProgressUndo { .. } | OpKind::ProgressUnit { .. } => {
                infos.next()
            }
            _ => None,
        })
        .collect();
    (per_op, vec![None; n])
}

pub async fn sync(
    State(state): State<AppState>,
    Authed(s): Authed,
    Json(req): Json<SyncRequest>,
) -> ApiResult<Json<SyncResponse>> {
    if req.ops.len() > MAX_OPS {
        return Err(ApiError::bad_request(
            "too_many_ops",
            format!("Send at most {MAX_OPS} operations at a time."),
        ));
    }
    let mut tx = state.db.begin().await?;
    let mut dropped = Vec::new();
    let mut rejected = Vec::new();
    if !req.ops.is_empty() {
        let seq = next_seq(&mut tx).await?;
        let (chain_infos, mut outcomes) = progress_chains(&req.ops);
        for (i, op) in req.ops.iter().enumerate() {
            let ctx = chain_infos[i].as_ref().map(|info| ChainCtx {
                info,
                outcomes: &mut outcomes,
            });
            // Each operation runs in a savepoint so one bad operation can't
            // leave half its changes behind.
            sqlx::query("SAVEPOINT op").execute(&mut *tx).await?;
            match apply(&mut tx, &s.user.id, seq, op, ctx).await {
                Ok(Applied::Yes) => {}
                Ok(Applied::Dropped) => dropped.push(op.id.clone()),
                Err(e) if e.status.is_client_error() => {
                    sqlx::query("ROLLBACK TO op").execute(&mut *tx).await?;
                    rejected.push(Rejected {
                        id: op.id.clone(),
                        message: e.message,
                    });
                }
                Err(e) => return Err(e),
            }
            sqlx::query("RELEASE op").execute(&mut *tx).await?;
        }
    }
    let changes = pull(&mut tx, &s.user.id, req.since).await?;
    tx.commit().await?;
    Ok(Json(SyncResponse {
        dropped,
        rejected,
        changes,
    }))
}

// ---------------------------------------------------------------------------
// A new device's download

/// Where a download stands. The first request sends none.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct DownloadCursor {
    /// The change number when the download started: afterwards the device
    /// syncs from here, which brings whatever changed meanwhile.
    #[ts(type = "number")]
    pub upto: i64,
    /// Active books come first (what Home and Reading show at the top), then
    /// every book (active ones again, harmlessly).
    pub active_only: bool,
    /// The last book ID sent in this pass.
    pub after: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(export)]
pub struct DownloadRequest {
    pub cursor: Option<DownloadCursor>,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct DownloadResponse {
    /// Up to `DOWNLOAD_PAGE` books with their tags, copies, readings, events,
    /// and works (live rows only). `seq` is the download's `upto`.
    pub changes: Changes,
    /// What to send next; none once the library is all there.
    pub next: Option<DownloadCursor>,
    /// Books in the library, for "Downloading… 400 of 1,028".
    #[ts(type = "number")]
    pub books_total: i64,
}

pub const DOWNLOAD_PAGE: i64 = 200;

/// Sends a new device its library a page at a time, so it can show books
/// while the rest arrive. Pages go by book ID, which never changes, so no
/// book is missed; anything changed during the download has a change number
/// after `upto` and comes with the next sync.
pub async fn download(
    State(state): State<AppState>,
    Authed(s): Authed,
    Json(req): Json<DownloadRequest>,
) -> ApiResult<Json<DownloadResponse>> {
    let mut tx = state.db.begin().await?;
    let user_id = &s.user.id;
    let cursor = match req.cursor {
        Some(c) => c,
        None => DownloadCursor {
            upto: current_seq(&mut tx).await?,
            active_only: true,
            after: String::new(),
        },
    };
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM books WHERE user_id = ? AND deleted = 0 AND (? = 0 OR active = 1) AND id > ?
         ORDER BY id LIMIT ?",
    )
    .bind(user_id)
    .bind(cursor.active_only)
    .bind(&cursor.after)
    .bind(DOWNLOAD_PAGE)
    .fetch_all(&mut *tx)
    .await?;
    let mut changes = rows(&mut tx, user_id, Scope::Books(&ids)).await?;
    changes.seq = cursor.upto;
    let work_ids: Vec<String> = changes
        .books
        .iter()
        .map(|b| b.work_id.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    changes.works = load_works(&mut tx, &work_ids, Viewer::Reader(user_id)).await?;
    changes.libraries = crate::libraries::list_for(&mut tx, user_id).await?;
    let books_total: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM books WHERE user_id = ? AND deleted = 0")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;

    let next = match ids.last() {
        Some(last) if ids.len() as i64 == DOWNLOAD_PAGE => Some(DownloadCursor {
            after: last.clone(),
            ..cursor
        }),
        // This pass is done: after the active books, every book.
        _ if cursor.active_only => Some(DownloadCursor {
            upto: cursor.upto,
            active_only: false,
            after: String::new(),
        }),
        _ => None,
    };
    Ok(Json(DownloadResponse {
        changes,
        next,
        books_total,
    }))
}

#[cfg(test)]
mod tests;
