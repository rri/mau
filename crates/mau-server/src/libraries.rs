//! A reader's libraries: making one, renaming it, choosing the default,
//! and leaving one. Nobody deletes a library: a library nobody owns any
//! more goes behind the scenes (a trigger, see migration 13). Books move in
//! and out of libraries through sync (`library.add`, `library.remove`).

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, SqliteConnection};
use ts_rs::TS;

use crate::app::AppState;
use crate::auth::session::Authed;
use crate::error::{ApiError, ApiResult};
use crate::library::{self, hold, items_for_owners, owned};
use crate::util::{new_id, now_ms};

/// Libraries one reader may own.
pub(crate) const MAX_LIBRARIES: i64 = 20;
const MAX_NAME: usize = 60;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LibraryOwner {
    pub username: String,
    pub display_name: String,
    /// The reader asking.
    pub me: bool,
}

/// One of the reader's libraries, as devices see it.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct LibraryRow {
    pub id: String,
    pub name: String,
    /// The reader's default: where new books go.
    pub default: bool,
    pub owners: Vec<LibraryOwner>,
    #[ts(type = "number")]
    pub created_at: i64,
}

/// The reader's libraries, oldest first.
pub async fn list_for(conn: &mut SqliteConnection, user_id: &str) -> sqlx::Result<Vec<LibraryRow>> {
    let libs: Vec<(String, String, i64, bool)> = sqlx::query_as(
        "SELECT l.id, l.name, l.created_at, l.id = u.default_library_id
         FROM libraries l JOIN library_owners o ON o.library_id = l.id AND o.user_id = ?1
         JOIN users u ON u.id = ?1
         ORDER BY l.created_at, l.id",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    let owners: Vec<(String, String, String, String)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT o.library_id, u.id, u.username, u.display_name FROM library_owners o
         JOIN users u ON u.id = o.user_id
         WHERE o.library_id IN {} ORDER BY o.added_at, u.username",
        owned("?1")
    )))
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(libs
        .into_iter()
        .map(|(id, name, created_at, default)| LibraryRow {
            owners: owners
                .iter()
                .filter(|o| o.0 == id)
                .map(|o| LibraryOwner {
                    username: o.2.clone(),
                    display_name: o.3.clone(),
                    me: o.1 == user_id,
                })
                .collect(),
            id,
            name,
            default,
            created_at,
        })
        .collect())
}

fn clean_name(name: &str) -> ApiResult<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(ApiError::bad_request("name", "Give the library a name."));
    }
    if name.chars().count() > MAX_NAME {
        return Err(ApiError::bad_request(
            "name",
            format!("Keep the name to {MAX_NAME} characters."),
        ));
    }
    Ok(name)
}

/// Refuses a name another of the reader's libraries has (ignoring case).
async fn name_free(
    conn: &mut SqliteConnection,
    user_id: &str,
    name: &str,
    except: &str,
) -> ApiResult<()> {
    let taken: bool = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT EXISTS(SELECT 1 FROM libraries WHERE id IN {} AND id != ?2 AND lower(name) = lower(?3))",
        owned("?1")
    )))
    .bind(user_id)
    .bind(except)
    .bind(name)
    .fetch_one(conn)
    .await?;
    if taken {
        return Err(ApiError::conflict(
            "exists",
            format!("You already have a library called \u{201c}{name}\u{201d}."),
        ));
    }
    Ok(())
}

async fn owns(conn: &mut SqliteConnection, user_id: &str, id: &str) -> ApiResult<()> {
    library::library_for(conn, user_id, Some(id))
        .await?
        .map(|_| ())
        .ok_or_else(|| ApiError::not_found("No such library."))
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct NewLibrary {
    pub name: String,
}

/// `POST /api/libraries`: a new library, the reader its only owner.
pub async fn create(
    State(state): State<AppState>,
    Authed(s): Authed,
    Json(req): Json<NewLibrary>,
) -> ApiResult<Json<LibraryRow>> {
    let name = clean_name(&req.name)?;
    let mut tx = state.db.begin().await?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM library_owners WHERE user_id = ?")
        .bind(&s.user.id)
        .fetch_one(&mut *tx)
        .await?;
    if count >= MAX_LIBRARIES {
        return Err(ApiError::conflict(
            "limit",
            format!("You can have up to {MAX_LIBRARIES} libraries."),
        ));
    }
    name_free(&mut tx, &s.user.id, &name, "").await?;
    let seq = library::next_seq(&mut tx).await?;
    let id = new_id();
    let now = now_ms();
    sqlx::query("INSERT INTO libraries (id, name, created_at, seq) VALUES (?, ?, ?, ?)")
        .bind(&id)
        .bind(&name)
        .bind(now)
        .bind(seq)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO library_owners (library_id, user_id, added_at) VALUES (?, ?, ?)")
        .bind(&id)
        .bind(&s.user.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    let row = list_for(&mut tx, &s.user.id)
        .await?
        .into_iter()
        .find(|l| l.id == id)
        .expect("just made");
    tx.commit().await?;
    Ok(Json(row))
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct LibraryUpdate {
    #[ts(optional)]
    pub name: Option<String>,
    /// Make it the reader's default library.
    #[ts(optional)]
    pub default: Option<bool>,
}

/// `PATCH /api/libraries/<id>`: rename it (for every owner), or make it the
/// reader's default.
pub async fn update(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path(id): Path<String>,
    Json(req): Json<LibraryUpdate>,
) -> ApiResult<Json<LibraryRow>> {
    let mut tx = state.db.begin().await?;
    owns(&mut tx, &s.user.id, &id).await?;
    if let Some(name) = &req.name {
        let name = clean_name(name)?;
        name_free(&mut tx, &s.user.id, &name, &id).await?;
        let seq = library::next_seq(&mut tx).await?;
        sqlx::query("UPDATE libraries SET name = ?, seq = ? WHERE id = ?")
            .bind(&name)
            .bind(seq)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    }
    if req.default == Some(true) {
        sqlx::query("UPDATE users SET default_library_id = ? WHERE id = ?")
            .bind(&id)
            .bind(&s.user.id)
            .execute(&mut *tx)
            .await?;
    }
    let row = list_for(&mut tx, &s.user.id)
        .await?
        .into_iter()
        .find(|l| l.id == id)
        .expect("owned");
    tx.commit().await?;
    Ok(Json(row))
}

/// What leaving does with the library's books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LeaveBooks {
    /// All of them, with their copies (they leave the library with you).
    WithCopies,
    /// All of them, without copies.
    All,
    /// Only those with the reader's data on them (started, finished,
    /// active, rated, with notes); the rest leave their catalog.
    Mine,
    /// None: books in no other library of the reader's leave their catalog.
    None,
}

#[derive(Deserialize, TS)]
#[ts(export)]
pub struct LeaveRequest {
    /// Another of the reader's libraries, where the books go; moving none,
    /// it may be left out.
    #[serde(default)]
    #[ts(optional)]
    pub into: Option<String>,
    pub books: LeaveBooks,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct LeaveResult {
    /// Books moved into `into` (already there or not).
    #[ts(type = "number")]
    pub moved: i64,
    /// Books that left the reader's catalog.
    #[ts(type = "number")]
    pub removed: i64,
}

/// `POST /api/libraries/<id>/leave`: the reader stops owning the library
/// (never their default). Its books go into another of theirs as asked;
/// whatever is then in none of their libraries leaves their catalog. The
/// other owners keep the library (less any copies taken along); with none
/// left, it goes.
pub async fn leave(
    State(state): State<AppState>,
    Authed(s): Authed,
    Path(id): Path<String>,
    Json(req): Json<LeaveRequest>,
) -> ApiResult<Json<LeaveResult>> {
    let user_id = s.user.id.as_str();
    let mut tx = state.db.begin().await?;
    owns(&mut tx, user_id, &id).await?;
    // The default library can't be left (it's where new books go); that
    // leaves the reader at least one library, always.
    let default: Option<String> =
        sqlx::query_scalar("SELECT default_library_id FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
    if default.as_deref() == Some(id.as_str()) {
        return Err(ApiError::bad_request(
            "default",
            "You cannot leave your default library. Make a different library your default first.",
        ));
    }
    // Where the books go: the library named, or (moving none) the default.
    let into = match (&req.into, req.books) {
        (Some(into), _) => into.clone(),
        (None, LeaveBooks::None) => default.unwrap_or_default(),
        (None, _) => {
            return Err(ApiError::bad_request(
                "into",
                "Choose a library for the books.",
            ));
        }
    };
    if into == id {
        return Err(ApiError::bad_request(
            "into",
            "Choose another library for the books.",
        ));
    }
    owns(&mut tx, user_id, &into).await.map_err(|_| {
        ApiError::bad_request("into", "Choose one of your other libraries for the books.")
    })?;
    let seq = library::next_seq(&mut tx).await?;
    let now = now_ms();

    // The library's books, each with whether the reader has data on it.
    let held: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT h.id, h.work_id, EXISTS (
             SELECT 1 FROM books b WHERE b.user_id = ?2 AND b.work_id = h.work_id AND b.deleted = 0
             AND (b.active = 1 OR b.rating > 0 OR b.notes != ''
                  OR EXISTS (SELECT 1 FROM readings r WHERE r.book_id = b.id AND r.deleted = 0)))
         FROM holdings h WHERE h.library_id = ?1 AND h.deleted = 0",
    )
    .bind(&id)
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut moved = 0;
    for (holding, work, mine) in &held {
        if req.books == LeaveBooks::None || (req.books == LeaveBooks::Mine && !mine) {
            continue;
        }
        let (target, _) = hold(&mut tx, &into, work, now, seq).await?;
        items_for_owners(&mut tx, &into, work, now, seq).await?;
        if req.books == LeaveBooks::WithCopies {
            // Each copy goes along: made anew in the other library (it
            // joins any copies already there), gone from this one, so the
            // other owners see it go.
            sqlx::query(
                "INSERT INTO copies (id, holding_id, format, location, edition_id, clock, seq)
                 SELECT lower(hex(randomblob(16))), ?1, format, location, edition_id, clock, ?3
                 FROM copies WHERE holding_id = ?2 AND deleted = 0",
            )
            .bind(&target)
            .bind(holding)
            .bind(seq)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE copies SET deleted = 1, seq = ? WHERE holding_id = ? AND deleted = 0",
            )
            .bind(seq)
            .bind(holding)
            .execute(&mut *tx)
            .await?;
        }
        moved += 1;
    }
    // Not theirs to publish any more.
    sqlx::query("DELETE FROM publications WHERE user_id = ? AND library_id = ?")
        .bind(user_id)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    // Their invites still out go with them: an invite is from an owner.
    sqlx::query(
        "UPDATE library_invites SET state = 'revoked', answered_at = ?3
         WHERE library_id = ?1 AND created_by = ?2 AND state = 'pending'",
    )
    .bind(&id)
    .bind(user_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM library_owners WHERE library_id = ? AND user_id = ?")
        .bind(&id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    // The reader's items: in another of their libraries, sent again (their
    // libraries changed); in none, out of the catalog.
    let mut removed = 0;
    for (_, work, _) in &held {
        let book: Option<(String, bool)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT b.id, EXISTS (SELECT 1 FROM holdings h WHERE h.work_id = b.work_id AND h.deleted = 0
                                  AND h.library_id IN {})
             FROM books b WHERE b.user_id = ?1 AND b.work_id = ?2 AND b.deleted = 0",
            owned("?1")
        )))
        .bind(user_id)
        .bind(work)
        .fetch_optional(&mut *tx)
        .await?;
        match book {
            Some((b, true)) => {
                sqlx::query("UPDATE books SET seq = ? WHERE id = ?")
                    .bind(seq)
                    .bind(&b)
                    .execute(&mut *tx)
                    .await?;
            }
            Some((b, false)) => {
                library::remove_item(&mut tx, &b, seq).await?;
                removed += 1;
            }
            None => {}
        }
    }
    tx.commit().await?;
    Ok(Json(LeaveResult { moved, removed }))
}

#[cfg(test)]
mod tests {
    use crate::app_tests::TestApp;
    use serde_json::{Value, json};

    async fn sync(app: &TestApp, cookie: &str, ops: Value) -> Value {
        let (status, body) = app
            .post("/api/sync", json!({ "since": 0, "ops": ops }), Some(cookie))
            .await;
        assert_eq!(status, 200, "{body}");
        body
    }

    fn op(id: &str, ms: u64, op: Value) -> Value {
        json!({ "id": id, "hlc": format!("{ms:013}-0000-aaa"), "op": op })
    }

    async fn work(app: &TestApp, id: &str) {
        sqlx::query("INSERT INTO works (id, title, created_at, seq) VALUES (?, ?, 0, 0)")
            .bind(id)
            .bind(format!("Book {id}"))
            .execute(&app.state.db)
            .await
            .unwrap();
    }

    fn libs(res: &Value) -> Vec<(String, bool)> {
        res["changes"]["libraries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| (l["name"].as_str().unwrap().to_owned(), l["default"] == true))
            .collect()
    }

    fn live<'a>(res: &'a Value, key: &str) -> Vec<&'a Value> {
        res["changes"][key]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["deleted"] == false)
            .collect()
    }

    /// LIB-01: devices get every library of the reader's with each sync;
    /// a new one has a name, unique among theirs; renaming and the default.
    #[tokio::test]
    async fn making_renaming_and_the_default() {
        let app = TestApp::new().await;
        let (_, me) = app.user("rri", false).await;
        let res = sync(&app, &me, json!([])).await;
        assert_eq!(libs(&res), [("Personal Library".to_string(), true)]);
        assert_eq!(res["changes"]["libraries"][0]["owners"][0]["me"], true);

        let (status, body) = app
            .post("/api/libraries", json!({"name": "  "}), Some(&me))
            .await;
        assert_eq!(
            (status.as_u16(), body["message"].as_str().unwrap()),
            (400, "Give the library a name.")
        );
        let (status, house) = app
            .post(
                "/api/libraries",
                json!({"name": "  The   House "}),
                Some(&me),
            )
            .await;
        assert_eq!(status, 200, "{house}");
        assert_eq!(house["name"], "The House");
        assert_eq!(house["default"], false);
        let (status, _) = app
            .post("/api/libraries", json!({"name": "the house"}), Some(&me))
            .await;
        assert_eq!(status, 409, "a name the reader already has");
        let id = house["id"].as_str().unwrap();
        let (status, renamed, _) = app
            .request(
                "PATCH",
                &format!("/api/libraries/{id}"),
                Some(json!({"name": "Household", "default": true})),
                Some(&me),
            )
            .await;
        assert_eq!(status, 200, "{renamed}");
        let res = sync(&app, &me, json!([])).await;
        assert_eq!(
            libs(&res),
            [
                ("Personal Library".to_string(), false),
                ("Household".to_string(), true)
            ]
        );
        // New books go to the default now.
        work(&app, "w1").await;
        let res = sync(&app, &me, json!([op("a", 1000, json!({"type": "book.create", "id": "b1", "work_id": "w1", "rank": "V", "added_at": 1}))])).await;
        assert_eq!(live(&res, "books")[0]["library_ids"], json!([id]));
        // Someone else's library: not found.
        let (_, other) = app.user("juno", false).await;
        let (status, _, _) = app
            .request(
                "PATCH",
                &format!("/api/libraries/{id}"),
                Some(json!({"name": "Mine"})),
                Some(&other),
            )
            .await;
        assert_eq!(status, 404);
    }

    /// The reader's libraries: Personal Library holding b1 (a copy, started)
    /// and b2 (untouched, a copy), and "Office" (the default) holding b2.
    async fn two_libraries() -> (TestApp, String, String, String) {
        let app = TestApp::new().await;
        let (_, me) = app.user("rri", false).await;
        let (_, office) = app
            .post("/api/libraries", json!({"name": "Office"}), Some(&me))
            .await;
        let office = office["id"].as_str().unwrap().to_owned();
        let home: String =
            sqlx::query_scalar("SELECT default_library_id FROM users WHERE username = 'rri'")
                .fetch_one(&app.state.db)
                .await
                .unwrap();
        for w in ["w1", "w2"] {
            work(&app, w).await;
        }
        let res = sync(
            &app,
            &me,
            json!([
                op("a", 1000, json!({"type": "book.create", "id": "b1", "work_id": "w1", "rank": "V", "added_at": 1})),
                op("b", 1000, json!({"type": "book.create", "id": "b2", "work_id": "w2", "rank": "U", "added_at": 1})),
                op("c", 1001, json!({"type": "library.add", "book_id": "b2", "library_id": office})),
                op("d", 1001, json!({"type": "copy.create", "id": "k1", "book_id": "b1", "format": "Hardcover", "location": "Hall", "edition_id": null})),
                op("e", 1001, json!({"type": "copy.create", "id": "k2", "book_id": "b2", "library_id": home, "format": "Paperback", "location": "Hall", "edition_id": null})),
                op("f", 1001, json!({"type": "reading.create", "id": "r1", "book_id": "b1", "started_on": "2026-11-01", "total": 100})),
            ]),
        )
        .await;
        assert_eq!(res["dropped"], json!([]), "{res}");
        let (status, _, _) = app
            .request(
                "PATCH",
                &format!("/api/libraries/{office}"),
                Some(json!({"default": true})),
                Some(&me),
            )
            .await;
        assert_eq!(status, 200);
        (app, me, home, office)
    }

    async fn leave(app: &TestApp, me: &str, id: &str, into: &str, books: &str) -> (u16, Value) {
        let (status, body) = app
            .post(
                &format!("/api/libraries/{id}/leave"),
                json!({"into": into, "books": books}),
                Some(me),
            )
            .await;
        (status.as_u16(), body)
    }

    /// LIB-05: leaving, the books go into another library of the reader's
    /// with their copies (a book already there stays one item, its copies
    /// joining); the library, nobody's now, goes; so does the default.
    #[tokio::test]
    async fn leaving_with_copies() {
        let (app, me, home, office) = two_libraries().await;
        assert_eq!(
            leave(&app, &me, &home, &home, "all").await.0,
            400,
            "into itself"
        );
        assert_eq!(leave(&app, &me, &home, "nope", "all").await.0, 400);
        let (status, res) = leave(&app, &me, &home, &office, "with_copies").await;
        assert_eq!(
            (status, res.clone()),
            (200, json!({"moved": 2, "removed": 0}))
        );
        let res = sync(&app, &me, json!([])).await;
        assert_eq!(libs(&res), [("Office".to_string(), true)]);
        let books = live(&res, "books");
        assert_eq!(books.len(), 2);
        assert!(books.iter().all(|b| b["library_ids"] == json!([office])));
        let copies = live(&res, "copies");
        assert_eq!(copies.len(), 2);
        assert!(
            copies
                .iter()
                .all(|c| c["library_id"] == office && c["location"] == "Hall")
        );
        assert_eq!(live(&res, "readings").len(), 1, "the reading stays");
        let gone: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM libraries WHERE id = ?")
            .bind(&home)
            .fetch_one(&app.state.db)
            .await
            .unwrap();
        assert_eq!(gone, 0, "nobody's library goes");
        // The default can't be left (so there's always one library).
        let (status, res) = leave(&app, &me, &office, &home, "all").await;
        assert_eq!(status, 400);
        assert_eq!(
            res["message"],
            "You cannot leave your default library. Make a different library your default first."
        );
    }

    /// LIB-05: without copies, all of them, or only those with the reader's
    /// data; the others leave the catalog.
    #[tokio::test]
    async fn leaving_without_copies() {
        let (app, me, home, office) = two_libraries().await;
        work(&app, "w3").await;
        sync(&app, &me, json!([op("g", 1002, json!({"type": "book.create", "id": "b3", "library_id": home, "work_id": "w3", "rank": "T", "added_at": 1}))])).await;
        let (status, res) = leave(&app, &me, &home, &office, "mine").await;
        // b1 (started) moves; b2 is in Office already; b3, untouched, goes.
        assert_eq!((status, res), (200, json!({"moved": 1, "removed": 1})));
        let res = sync(&app, &me, json!([])).await;
        let ids: Vec<&str> = live(&res, "books")
            .iter()
            .map(|b| b["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"b1") && ids.contains(&"b2"));
        assert!(
            live(&res, "copies").is_empty(),
            "copies stayed with the library"
        );

        let (app, me, home, office) = two_libraries().await;
        let (_, res) = leave(&app, &me, &home, &office, "all").await;
        assert_eq!(res, json!({"moved": 2, "removed": 0}));

        // Moving none (no library named): b2 stays, in Office; b1 goes,
        // reading and all.
        let (app, me, home, _) = two_libraries().await;
        let (status, res) = app
            .post(
                &format!("/api/libraries/{home}/leave"),
                json!({"books": "none"}),
                Some(&me),
            )
            .await;
        assert_eq!(
            (status.as_u16(), res),
            (200, json!({"moved": 0, "removed": 1}))
        );
        let res = sync(&app, &me, json!([])).await;
        let ids: Vec<&str> = live(&res, "books")
            .iter()
            .map(|b| b["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["b2"]);
        assert!(live(&res, "readings").is_empty());
        assert_eq!(libs(&res), [("Office".to_string(), true)]);
        // Moving some needs a library to move them into.
        let (app, me, home, _) = two_libraries().await;
        let (status, _) = app
            .post(
                &format!("/api/libraries/{home}/leave"),
                json!({"books": "mine"}),
                Some(&me),
            )
            .await;
        assert_eq!(status, 400);
    }

    /// LIB-06: a co-owner leaving: the library stays the others'; copies
    /// taken along leave it (they see them go); copies left stay; the
    /// leaver's item for a book they don't keep goes, the others' stay.
    #[tokio::test]
    async fn a_co_owner_leaving() {
        let (app, me, home, office) = two_libraries().await;
        let (juno_id, juno) = app.user("juno", false).await;
        sqlx::query("INSERT INTO library_owners (library_id, user_id, added_at) VALUES (?, ?, 0)")
            .bind(&home)
            .bind(&juno_id)
            .execute(&app.state.db)
            .await
            .unwrap();
        // Juno gets items for the library's books (as joining will do).
        for w in ["w1", "w2"] {
            let mut conn = app.state.db.acquire().await.unwrap();
            crate::library::items_for_owners(&mut conn, &home, w, 0, 1)
                .await
                .unwrap();
        }
        let (status, _) = leave(&app, &me, &home, &office, "with_copies").await;
        assert_eq!(status, 200);
        let theirs = sync(&app, &juno, json!([])).await;
        let shared: Vec<&Value> = theirs["changes"]["libraries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["id"] == home.as_str())
            .collect();
        assert_eq!(shared.len(), 1, "the library is Juno's still");
        assert_eq!(shared[0]["owners"].as_array().unwrap().len(), 1);
        assert_eq!(live(&theirs, "books").len(), 2);
        assert!(
            live(&theirs, "copies").is_empty(),
            "the copies went with rri"
        );
        let mine = sync(&app, &me, json!([])).await;
        assert_eq!(live(&mine, "copies").len(), 2);
    }
}
