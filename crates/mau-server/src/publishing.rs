//! Publishing parts of a library: each published item is public (anyone
//! with the link, no sign-in) and listed on the owner's profile. See
//! `public.rs` for the pages.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::app::AppState;
use crate::auth::handlers::{Ok_, ok};
use crate::auth::session::Authed;
use crate::error::{ApiError, ApiResult};
use crate::util::{new_id, now_ms, random_token};

#[derive(Debug, Clone, Serialize, Deserialize, TS, sqlx::FromRow)]
#[ts(export)]
pub struct Publication {
    pub id: String,
    /// active (currently reading), shelved, finished (read), catalog,
    /// library, or tag
    pub kind: String,
    pub tag: Option<String>,
    /// A library of the reader's (kind library).
    pub library_id: Option<String>,
    pub include_ratings: bool,
    pub include_notes: bool,
    /// The publication's own link is /s/<token>.
    pub token: String,
}

pub async fn list(
    State(state): State<AppState>,
    Authed(s): Authed,
) -> ApiResult<Json<Vec<Publication>>> {
    let rows = sqlx::query_as("SELECT id, kind, tag, library_id, include_ratings, include_notes, token FROM publications WHERE user_id = ? ORDER BY created_at")
        .bind(&s.user.id)
        .fetch_all(&state.db)
        .await?;
    Ok(Json(rows))
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct NewPublication {
    pub kind: String,
    pub tag: Option<String>,
    /// For kind library: one of the reader's.
    #[serde(default)]
    #[ts(optional)]
    pub library_id: Option<String>,
    pub include_ratings: bool,
    pub include_notes: bool,
}

/// Link tokens are shorter than session tokens but still unguessable (128 bits).
fn link_token() -> String {
    random_token()[..22].to_string()
}

pub async fn create(
    State(state): State<AppState>,
    Authed(s): Authed,
    Json(req): Json<NewPublication>,
) -> ApiResult<Json<Publication>> {
    if !["active", "shelved", "finished", "catalog", "library", "tag"].contains(&req.kind.as_str())
    {
        return Err(ApiError::bad_request(
            "kind",
            "Unknown kind of item to publish.",
        ));
    }
    let tag = match req.kind.as_str() {
        "tag" => Some(
            req.tag
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or_else(|| ApiError::bad_request("tag", "Choose a tag to publish."))?
                .to_string(),
        ),
        _ => None,
    };
    let library_id = match req.kind.as_str() {
        "library" => {
            let mut conn = state.db.acquire().await?;
            let asked = req.library_id.as_deref().unwrap_or("");
            Some(
                crate::library::library_for(&mut conn, &s.user.id, Some(asked))
                    .await?
                    .ok_or_else(|| {
                        ApiError::bad_request(
                            "library_id",
                            "Choose one of your libraries to publish.",
                        )
                    })?,
            )
        }
        _ => None,
    };
    let publication = Publication {
        id: new_id(),
        kind: req.kind,
        tag,
        library_id,
        include_ratings: req.include_ratings,
        include_notes: req.include_notes,
        token: link_token(),
    };
    sqlx::query("INSERT INTO publications (id, user_id, kind, tag, library_id, include_ratings, include_notes, token, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&publication.id)
        .bind(&s.user.id)
        .bind(&publication.kind)
        .bind(&publication.tag)
        .bind(&publication.library_id)
        .bind(publication.include_ratings)
        .bind(publication.include_notes)
        .bind(&publication.token)
        .bind(now_ms())
        .execute(&state.db)
        .await
        .map_err(|e| match e.as_database_error() {
            // The unique index: one of each kind (tag, library) per person.
            Some(d) if d.is_unique_violation() => {
                ApiError::conflict("exists", "That's already published.")
            }
            _ => e.into(),
        })?;
    Ok(Json(publication))
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct PublicationUpdate {
    pub include_ratings: Option<bool>,
    pub include_notes: Option<bool>,
    /// Replace the link; the old one stops working.
    pub new_link: Option<bool>,
}

pub async fn update(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path(id): Path<String>,
    Json(req): Json<PublicationUpdate>,
) -> ApiResult<Json<Publication>> {
    let mut publication: Publication = sqlx::query_as(
        "SELECT id, kind, tag, library_id, include_ratings, include_notes, token FROM publications WHERE id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(&s.user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::not_found("No such published item."))?;
    if let Some(r) = req.include_ratings {
        publication.include_ratings = r;
    }
    if let Some(n) = req.include_notes {
        publication.include_notes = n;
    }
    if req.new_link == Some(true) {
        publication.token = link_token();
    }
    sqlx::query(
        "UPDATE publications SET include_ratings = ?, include_notes = ?, token = ? WHERE id = ?",
    )
    .bind(publication.include_ratings)
    .bind(publication.include_notes)
    .bind(&publication.token)
    .bind(&id)
    .execute(&state.db)
    .await?;
    Ok(Json(publication))
}

pub async fn delete(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path(id): Path<String>,
) -> ApiResult<Json<Ok_>> {
    sqlx::query("DELETE FROM publications WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(&s.user.id)
        .execute(&state.db)
        .await?;
    Ok(ok())
}
