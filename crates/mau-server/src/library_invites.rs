//! Invites to co-own a library. Any owner makes a link (with a note saying
//! who it's for) and sends it however they like; nobody needs to know
//! anyone's username. A link works once, for 7 days, and stays on the
//! library's page meanwhile so it can be copied again. An owner can revoke
//! it; whoever opens it signs in, sees which account they're using, and
//! accepts or declines (which ends it too).
//!
//! Accepting makes the reader an owner, equal to the others: the library's
//! books join their catalog (one item per book, as always: a book they had
//! already gains the library), and everything in it reaches their devices
//! with their next sync.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use ts_rs::TS;

use crate::app::AppState;
use crate::auth::session::Authed;
use crate::error::{ApiError, ApiResult};
use crate::libraries::{LibraryOwner, MAX_LIBRARIES};
use crate::library::{self, library_for, top_of_inactive};
use crate::util::{new_id, now_ms, random_token};

/// How long a link works.
pub const INVITE_DAYS: i64 = 7;
const INVITE_MS: i64 = INVITE_DAYS * 24 * 60 * 60 * 1000;
/// How long an ended invite (accepted, declined, revoked, expired) stays
/// listed for the owners before it's deleted, its link with it.
pub const KEEP_ENDED_DAYS: i64 = 30;
const KEEP_ENDED_MS: i64 = KEEP_ENDED_DAYS * 24 * 60 * 60 * 1000;
/// Links out at once, per library.
const MAX_PENDING: i64 = 100;
const MAX_NOTE: usize = 80;

/// Where an invite stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LibraryInviteState {
    Pending,
    Expired,
    Accepted,
    Declined,
    Revoked,
}

fn state_of(stored: &str, expires_at: i64, now: i64) -> LibraryInviteState {
    match stored {
        "accepted" => LibraryInviteState::Accepted,
        "declined" => LibraryInviteState::Declined,
        "revoked" => LibraryInviteState::Revoked,
        _ if expires_at <= now => LibraryInviteState::Expired,
        _ => LibraryInviteState::Pending,
    }
}

/// An invite, as the library's owners see it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LibraryInvite {
    pub id: String,
    pub note: String,
    /// The link is /join/<token>.
    pub token: String,
    pub state: LibraryInviteState,
    /// The owner who made it (none once their account is gone).
    pub created_by: Option<String>,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub expires_at: i64,
    /// Who accepted or declined it.
    pub answered_by: Option<String>,
    #[ts(type = "number | null")]
    pub answered_at: Option<i64>,
}

type InviteTuple = (
    String,
    String,
    String,
    String,
    Option<String>,
    i64,
    i64,
    Option<String>,
    Option<i64>,
);

const INVITE_SELECT: &str = "SELECT i.id, i.note, i.token, i.state,
        (SELECT display_name FROM users WHERE id = i.created_by), i.created_at, i.expires_at,
        (SELECT display_name FROM users WHERE id = i.answered_by), i.answered_at
     FROM library_invites i";

fn row(t: InviteTuple, now: i64) -> LibraryInvite {
    LibraryInvite {
        state: state_of(&t.3, t.6, now),
        id: t.0,
        note: t.1,
        token: t.2,
        created_by: t.4,
        created_at: t.5,
        expires_at: t.6,
        answered_by: t.7,
        answered_at: t.8,
    }
}

/// Deletes invites that ended more than `KEEP_ENDED_DAYS` ago: answered or
/// revoked then, or expired then. Their links are unknown from then on.
pub async fn prune<'c>(db: impl sqlx::SqliteExecutor<'c>, now: i64) -> sqlx::Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM library_invites
         WHERE (state != 'pending' AND COALESCE(answered_at, expires_at) <= ?1)
            OR expires_at <= ?1",
    )
    .bind(now - KEEP_ENDED_MS)
    .execute(db)
    .await?
    .rows_affected())
}

/// Prunes ended invites every hour.
pub fn schedule_cleanup(db: sqlx::SqlitePool) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            tick.tick().await;
            if let Err(e) = prune(&db, now_ms()).await {
                tracing::warn!("clearing old library invites: {e}");
            }
        }
    });
}

async fn owns(conn: &mut SqliteConnection, user_id: &str, id: &str) -> ApiResult<()> {
    library_for(conn, user_id, Some(id))
        .await?
        .map(|_| ())
        .ok_or_else(|| ApiError::not_found("No such library."))
}

/// `GET /api/libraries/<id>/invites`: the library's invites, newest first.
pub async fn list(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<LibraryInvite>>> {
    let mut conn = state.db.acquire().await?;
    owns(&mut conn, &s.user.id, &id).await?;
    let now = now_ms();
    // What the hourly job hasn't got to yet, gone already.
    prune(&mut *conn, now).await?;
    let rows: Vec<InviteTuple> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{INVITE_SELECT} WHERE i.library_id = ? ORDER BY i.created_at DESC, i.id"
    )))
    .bind(&id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(rows.into_iter().map(|t| row(t, now)).collect()))
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct NewLibraryInvite {
    /// Who it's for, to tell the links apart ("Priya", "Mum's phone").
    pub note: String,
}

/// `POST /api/libraries/<id>/invites`: a new link.
pub async fn create(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path(id): Path<String>,
    Json(req): Json<NewLibraryInvite>,
) -> ApiResult<Json<LibraryInvite>> {
    let note = req.note.split_whitespace().collect::<Vec<_>>().join(" ");
    if note.is_empty() {
        return Err(ApiError::bad_request(
            "note",
            "Add a note saying who the invite is for.",
        ));
    }
    if note.chars().count() > MAX_NOTE {
        return Err(ApiError::bad_request(
            "note",
            format!("Keep the note to {MAX_NOTE} characters."),
        ));
    }
    let now = now_ms();
    let mut tx = state.db.begin().await?;
    owns(&mut tx, &s.user.id, &id).await?;
    let (pending, same): (i64, bool) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(MAX(lower(note) = lower(?3)), 0) FROM library_invites
         WHERE library_id = ?1 AND state = 'pending' AND expires_at > ?2",
    )
    .bind(&id)
    .bind(now)
    .bind(&note)
    .fetch_one(&mut *tx)
    .await?;
    if same {
        return Err(ApiError::conflict(
            "exists",
            format!(
                "An invite for \u{201c}{note}\u{201d} is already out. Give this one another note."
            ),
        ));
    }
    if pending >= MAX_PENDING {
        return Err(ApiError::conflict(
            "limit",
            format!("A library can have up to {MAX_PENDING} invites out at once."),
        ));
    }
    let invite = new_id();
    // 128 bits, like a published item's link.
    let token = random_token()[..22].to_string();
    sqlx::query(
        "INSERT INTO library_invites (id, library_id, token, note, created_by, created_at, expires_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&invite)
    .bind(&id)
    .bind(&token)
    .bind(&note)
    .bind(&s.user.id)
    .bind(now)
    .bind(now + INVITE_MS)
    .execute(&mut *tx)
    .await?;
    let t: InviteTuple = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{INVITE_SELECT} WHERE i.id = ?"
    )))
    .bind(&invite)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(row(t, now)))
}

/// `POST /api/libraries/<id>/invites/<invite>/revoke`: the link stops
/// working (already answered or expired: nothing to do).
pub async fn revoke(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path((id, invite)): Path<(String, String)>,
) -> ApiResult<Json<serde_json::Value>> {
    let mut tx = state.db.begin().await?;
    owns(&mut tx, &s.user.id, &id).await?;
    let n = sqlx::query(
        "UPDATE library_invites SET state = 'revoked', answered_at = ?3
         WHERE id = ?1 AND library_id = ?2 AND state = 'pending'",
    )
    .bind(&invite)
    .bind(&id)
    .bind(now_ms())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    if n == 0 {
        return Err(ApiError::not_found("No such invite."));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// An invite, as the reader who opened its link sees it.
#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct LibraryInviteInfo {
    pub library_id: String,
    pub library_name: String,
    /// Who made the link.
    pub invited_by: Option<LibraryOwner>,
    /// The library's owners now.
    pub owners: Vec<LibraryOwner>,
    #[ts(type = "number")]
    pub books: i64,
    pub state: LibraryInviteState,
    #[ts(type = "number")]
    pub expires_at: i64,
    /// The reader already owns the library (they made the link, or joined).
    pub already_owner: bool,
}

/// The invite behind a link, with its stored state; unknown links are
/// "not found", never telling one library from another.
async fn by_token(
    conn: &mut SqliteConnection,
    token: &str,
) -> ApiResult<(String, String, String, Option<String>, i64)> {
    sqlx::query_as(
        "SELECT id, library_id, state, created_by, expires_at FROM library_invites WHERE token = ?",
    )
    .bind(token)
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| ApiError::not_found("This invite link doesn't work. Ask for a new one."))
}

/// `GET /api/joins/<token>`: what the link invites the reader to.
pub async fn info(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path(token): Path<String>,
) -> ApiResult<Json<LibraryInviteInfo>> {
    let mut conn = state.db.acquire().await?;
    let (_, library_id, stored, created_by, expires_at) = by_token(&mut conn, &token).await?;
    let library_name: String = sqlx::query_scalar("SELECT name FROM libraries WHERE id = ?")
        .bind(&library_id)
        .fetch_one(&mut *conn)
        .await?;
    let owners: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT u.id, u.username, u.display_name FROM library_owners o JOIN users u ON u.id = o.user_id
         WHERE o.library_id = ? ORDER BY o.added_at, u.username",
    )
    .bind(&library_id)
    .fetch_all(&mut *conn)
    .await?;
    let invited_by: Option<LibraryOwner> = match &created_by {
        Some(c) => sqlx::query_as::<_, (String, String)>(
            "SELECT username, display_name FROM users WHERE id = ?",
        )
        .bind(c)
        .fetch_optional(&mut *conn)
        .await?
        .map(|(username, display_name)| LibraryOwner {
            me: c == &s.user.id,
            username,
            display_name,
        }),
        None => None,
    };
    let books: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM holdings WHERE library_id = ? AND deleted = 0")
            .bind(&library_id)
            .fetch_one(&mut *conn)
            .await?;
    Ok(Json(LibraryInviteInfo {
        already_owner: owners.iter().any(|o| o.0 == s.user.id),
        owners: owners
            .into_iter()
            .map(|(id, username, display_name)| LibraryOwner {
                me: id == s.user.id,
                username,
                display_name,
            })
            .collect(),
        library_id,
        library_name,
        invited_by,
        books,
        state: state_of(&stored, expires_at, now_ms()),
        expires_at,
    }))
}

/// Refuses a link that can't be answered any more.
fn usable(stored: &str, expires_at: i64, now: i64) -> ApiResult<()> {
    let message = match state_of(stored, expires_at, now) {
        LibraryInviteState::Pending => return Ok(()),
        LibraryInviteState::Expired => "This invite has expired. Ask for a new one.",
        LibraryInviteState::Accepted => "This invite has already been used.",
        LibraryInviteState::Declined => "This invite was declined.",
        LibraryInviteState::Revoked => "This invite was revoked.",
    };
    Err(ApiError::conflict("gone", message))
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct JoinedLibrary {
    pub library_id: String,
}

/// `POST /api/joins/<token>/accept`: the reader becomes an owner.
pub async fn accept(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path(token): Path<String>,
) -> ApiResult<Json<JoinedLibrary>> {
    let user_id = s.user.id.as_str();
    let now = now_ms();
    let mut tx = state.db.begin().await?;
    let (invite, library_id, stored, _, expires_at) = by_token(&mut tx, &token).await?;
    usable(&stored, expires_at, now)?;
    if library_for(&mut tx, user_id, Some(&library_id))
        .await?
        .is_some()
    {
        return Err(ApiError::conflict(
            "already",
            "You already own this library.",
        ));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM library_owners WHERE user_id = ?")
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;
    if count >= MAX_LIBRARIES {
        return Err(ApiError::conflict(
            "limit",
            format!("You can have up to {MAX_LIBRARIES} libraries. Leave one before accepting."),
        ));
    }
    sqlx::query("INSERT INTO library_owners (library_id, user_id, added_at) VALUES (?, ?, ?)")
        .bind(&library_id)
        .bind(user_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    join(&mut tx, &library_id, user_id, now).await?;
    sqlx::query(
        "UPDATE library_invites SET state = 'accepted', answered_by = ?, answered_at = ? WHERE id = ?",
    )
    .bind(user_id)
    .bind(now)
    .bind(&invite)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(JoinedLibrary { library_id }))
}

/// A new owner's catalog takes in the library: an item for each of its
/// books (a book they had gains the library; a new one goes to the top of
/// their shelved books), sent with their next sync along with the library's
/// copies (sent again to everyone, harmlessly) and the works and editions
/// of its manual entries, which they can see now.
async fn join(
    conn: &mut SqliteConnection,
    library_id: &str,
    user_id: &str,
    now: i64,
) -> sqlx::Result<()> {
    let seq = library::next_seq(conn).await?;
    let works: Vec<String> = sqlx::query_scalar(
        "SELECT work_id FROM holdings WHERE library_id = ? AND deleted = 0 ORDER BY added_at",
    )
    .bind(library_id)
    .fetch_all(&mut *conn)
    .await?;
    for work in works {
        let n = sqlx::query(
            "UPDATE books SET seq = ? WHERE user_id = ? AND work_id = ? AND deleted = 0",
        )
        .bind(seq)
        .bind(user_id)
        .bind(&work)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if n == 0 {
            let rank = top_of_inactive(conn, user_id).await?;
            sqlx::query(
                "INSERT INTO books (id, user_id, work_id, rank, added_at, clock, seq) VALUES (?, ?, ?, ?, ?, '{}', ?)",
            )
            .bind(new_id())
            .bind(user_id)
            .bind(&work)
            .bind(rank)
            .bind(now)
            .bind(seq)
            .execute(&mut *conn)
            .await?;
        }
    }
    sqlx::query(
        "UPDATE copies SET seq = ? WHERE deleted = 0
         AND holding_id IN (SELECT id FROM holdings WHERE library_id = ? AND deleted = 0)",
    )
    .bind(seq)
    .bind(library_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// `POST /api/joins/<token>/decline`: no thanks; the link ends.
pub async fn decline(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path(token): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let now = now_ms();
    let mut tx = state.db.begin().await?;
    let (invite, library_id, stored, _, expires_at) = by_token(&mut tx, &token).await?;
    usable(&stored, expires_at, now)?;
    if library_for(&mut tx, &s.user.id, Some(&library_id))
        .await?
        .is_some()
    {
        return Err(ApiError::conflict(
            "already",
            "You already own this library.",
        ));
    }
    sqlx::query(
        "UPDATE library_invites SET state = 'declined', answered_by = ?, answered_at = ? WHERE id = ?",
    )
    .bind(&s.user.id)
    .bind(now)
    .bind(&invite)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[cfg(test)]
mod tests;
