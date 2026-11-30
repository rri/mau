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

fn live<'a>(res: &'a Value, key: &str) -> Vec<&'a Value> {
    res["changes"][key]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["deleted"] == false)
        .collect()
}

async fn sql(app: &TestApp, q: &str) {
    sqlx::query(sqlx::AssertSqlSafe(q.to_owned()))
        .execute(&app.state.db)
        .await
        .unwrap();
}

/// rri's "Household": w1 (with a copy) and a manual entry of its own, w2.
async fn household() -> (TestApp, String, String) {
    let app = TestApp::new().await;
    let (_, me) = app.user("rri", false).await;
    let (_, house) = app
        .post("/api/libraries", json!({"name": "Household"}), Some(&me))
        .await;
    let house = house["id"].as_str().unwrap().to_owned();
    sql(
        &app,
        "INSERT INTO works (id, title, created_at, seq) VALUES ('w1', 'Shared Book', 0, 0)",
    )
    .await;
    sql(&app, &format!("INSERT INTO works (id, title, library_id, created_at, seq) VALUES ('w2', 'Zine', '{house}', 0, 0)")).await;
    let res = sync(
        &app,
        &me,
        json!([
            op("a", 1000, json!({"type": "book.create", "id": "b1", "work_id": "w1", "rank": "V", "added_at": 1, "library_id": house})),
            op("b", 1000, json!({"type": "book.create", "id": "b2", "work_id": "w2", "rank": "U", "added_at": 1, "library_id": house})),
            op("c", 1001, json!({"type": "copy.create", "id": "k1", "book_id": "b1", "library_id": house, "format": "Hardcover", "location": "Hall", "edition_id": null})),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!([]), "{res}");
    (app, me, house)
}

async fn invite(app: &TestApp, cookie: &str, house: &str, note: &str) -> (u16, Value) {
    let (status, body) = app
        .post(
            &format!("/api/libraries/{house}/invites"),
            json!({ "note": note }),
            Some(cookie),
        )
        .await;
    (status.as_u16(), body)
}

/// LIB-08: links, each with a note; listed with their state; revoked.
#[tokio::test]
async fn making_listing_and_revoking_links() {
    let (app, me, house) = household().await;
    let (status, body) = invite(&app, &me, &house, "  ").await;
    assert_eq!((status, body["error"].as_str()), (400, Some("note")));
    let (status, priya) = invite(&app, &me, &house, " Priya ").await;
    assert_eq!(status, 200, "{priya}");
    assert_eq!(priya["note"], "Priya");
    assert_eq!(priya["state"], "pending");
    assert_eq!(priya["created_by"], "rri");
    assert_eq!(priya["token"].as_str().unwrap().len(), 22);
    let week = priya["expires_at"].as_i64().unwrap() - priya["created_at"].as_i64().unwrap();
    assert_eq!(week, 7 * 24 * 60 * 60 * 1000);
    let (status, _) = invite(&app, &me, &house, "priya").await;
    assert_eq!(status, 409, "the same note twice");
    let (_, mum) = invite(&app, &me, &house, "Mum").await;

    // Someone else can't see or make the library's invites.
    let (_, juno) = app.user("juno", false).await;
    let (status, _) = app
        .get(&format!("/api/libraries/{house}/invites"), Some(&juno))
        .await;
    assert_eq!(status, 404);
    assert_eq!(invite(&app, &juno, &house, "Me").await.0, 404);

    let id = mum["id"].as_str().unwrap();
    let (status, _) = app
        .post(
            &format!("/api/libraries/{house}/invites/{id}/revoke"),
            json!({}),
            Some(&me),
        )
        .await;
    assert_eq!(status, 200);
    let (_, list) = app
        .get(&format!("/api/libraries/{house}/invites"), Some(&me))
        .await;
    let states: Vec<(&str, &str)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["note"].as_str().unwrap(), i["state"].as_str().unwrap()))
        .collect();
    assert_eq!(states, [("Mum", "revoked"), ("Priya", "pending")]);
    // A revoked link: no way in, and the same note can be used again.
    let token = mum["token"].as_str().unwrap();
    let (status, body) = app
        .post(
            &format!("/api/joins/{token}/accept"),
            json!({}),
            Some(&juno),
        )
        .await;
    assert_eq!(
        (status.as_u16(), body["message"].as_str()),
        (409, Some("This invite was revoked."))
    );
    assert_eq!(invite(&app, &me, &house, "Mum").await.0, 200);
}

/// LIB-09: opening a link (signed in) says what it's for; accepting makes
/// the reader an owner: the library's books (manual entries too) and its
/// copies reach them; the link is used up.
#[tokio::test]
async fn accepting_a_link() {
    let (app, me, house) = household().await;
    let (_, inv) = invite(&app, &me, &house, "Juno").await;
    let token = inv["token"].as_str().unwrap();
    let (status, _) = app.get(&format!("/api/joins/{token}"), None).await;
    assert_eq!(status, 401, "signed in only");
    let (status, _) = app.get("/api/joins/nope", Some(&me)).await;
    assert_eq!(status, 404);

    let (juno_id, juno) = app.user("juno", false).await;
    // Juno already has the shared book, with a rating: it stays one item.
    let res = sync(&app, &juno, json!([
        op("j1", 1000, json!({"type": "book.create", "id": "jb1", "work_id": "w1", "rank": "V", "added_at": 1})),
        op("j2", 1001, json!({"type": "book.set", "id": "jb1", "fields": {"rating": 4}})),
    ])).await;
    assert_eq!(res["dropped"], json!([]), "{res}");
    let before = sync(&app, &juno, json!([])).await;
    let since = before["changes"]["seq"].as_i64().unwrap();
    assert!(
        live(&before, "works").iter().all(|w| w["id"] != "w2"),
        "not Juno's to see yet"
    );

    let (status, info) = app.get(&format!("/api/joins/{token}"), Some(&juno)).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["library_name"], "Household");
    assert_eq!(info["invited_by"]["username"], "rri");
    assert_eq!(info["books"], 2);
    assert_eq!(info["state"], "pending");
    assert_eq!(info["already_owner"], false);
    assert_eq!(info["owners"].as_array().unwrap().len(), 1);

    let (status, body) = app
        .post(
            &format!("/api/joins/{token}/accept"),
            json!({}),
            Some(&juno),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["library_id"], house.as_str());

    // Juno's next sync (not a new download) brings it all.
    let (status, res) = app
        .post(
            "/api/sync",
            json!({ "since": since, "ops": [] }),
            Some(&juno),
        )
        .await;
    assert_eq!(status, 200);
    let books = live(&res, "books");
    assert_eq!(books.len(), 2, "{res}");
    let jb1 = books.iter().find(|b| b["id"] == "jb1").unwrap();
    assert_eq!(jb1["rating"], 4);
    assert!(
        jb1["library_ids"]
            .as_array()
            .unwrap()
            .contains(&json!(house))
    );
    assert_eq!(live(&res, "copies").len(), 1);
    assert_eq!(live(&res, "copies")[0]["book_id"], "jb1");
    let works: Vec<&str> = res["changes"]["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_str().unwrap())
        .collect();
    assert!(
        works.contains(&"w2"),
        "the manual entry, now Juno's to see: {works:?}"
    );
    let shared = res["changes"]["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == house.as_str())
        .unwrap()
        .clone();
    assert_eq!(shared["owners"].as_array().unwrap().len(), 2);
    assert_eq!(shared["default"], false);
    // rri sees Juno among the owners; the link is used, named.
    let mine = sync(&app, &me, json!([])).await;
    let shared = mine["changes"]["libraries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == house.as_str())
        .unwrap()
        .clone();
    assert_eq!(shared["owners"][1]["username"], "juno");
    let (_, list) = app
        .get(&format!("/api/libraries/{house}/invites"), Some(&me))
        .await;
    assert_eq!(list[0]["state"], "accepted");
    assert_eq!(list[0]["answered_by"], "juno");
    // Once only; and owners can't accept.
    let (status, body) = app
        .post(
            &format!("/api/joins/{token}/accept"),
            json!({}),
            Some(&juno),
        )
        .await;
    assert_eq!(
        (status.as_u16(), body["error"].as_str()),
        (409, Some("gone"))
    );
    let (_, again) = invite(&app, &me, &house, "Juno again").await;
    let t2 = again["token"].as_str().unwrap();
    let (status, body) = app
        .post(&format!("/api/joins/{t2}/accept"), json!({}), Some(&juno))
        .await;
    assert_eq!(
        (status.as_u16(), body["error"].as_str()),
        (409, Some("already"))
    );
    let (_, info) = app.get(&format!("/api/joins/{t2}"), Some(&me)).await;
    assert_eq!(info["already_owner"], true);
    assert_eq!(info["invited_by"]["me"], true);
    let _ = juno_id;
}

/// LIB-09: declining ends the link; so does time.
#[tokio::test]
async fn declining_and_expiry() {
    let (app, me, house) = household().await;
    let (_, juno) = app.user("juno", false).await;
    let (_, inv) = invite(&app, &me, &house, "Juno").await;
    let token = inv["token"].as_str().unwrap();
    let (status, _) = app
        .post(
            &format!("/api/joins/{token}/decline"),
            json!({}),
            Some(&juno),
        )
        .await;
    assert_eq!(status, 200);
    let (status, body) = app
        .post(
            &format!("/api/joins/{token}/accept"),
            json!({}),
            Some(&juno),
        )
        .await;
    assert_eq!(
        (status.as_u16(), body["message"].as_str()),
        (409, Some("This invite was declined."))
    );
    let (_, list) = app
        .get(&format!("/api/libraries/{house}/invites"), Some(&me))
        .await;
    assert_eq!(list[0]["state"], "declined");

    let (_, old) = invite(&app, &me, &house, "Old").await;
    sql(
        &app,
        &format!(
            "UPDATE library_invites SET expires_at = 1 WHERE id = '{}'",
            old["id"].as_str().unwrap()
        ),
    )
    .await;
    let t = old["token"].as_str().unwrap();
    let (_, info) = app.get(&format!("/api/joins/{t}"), Some(&juno)).await;
    assert_eq!(info["state"], "expired");
    let (status, body) = app
        .post(&format!("/api/joins/{t}/accept"), json!({}), Some(&juno))
        .await;
    assert_eq!(
        (status.as_u16(), body["message"].as_str()),
        (409, Some("This invite has expired. Ask for a new one."))
    );
    // An expired link frees its note.
    assert_eq!(invite(&app, &me, &house, "Old").await.0, 200);
}

/// LIB-10: a book taken out of a shared library by one owner: a co-owner
/// with their own data on it keeps it (in their default library); one
/// without loses it; the one removing it, as ever, too.
#[tokio::test]
async fn removing_keeps_a_co_owners_history() {
    let (app, me, house) = household().await;
    let (_, juno) = app.user("juno", false).await;
    let (_, inv) = invite(&app, &me, &house, "Juno").await;
    let token = inv["token"].as_str().unwrap();
    app.post(
        &format!("/api/joins/{token}/accept"),
        json!({}),
        Some(&juno),
    )
    .await;
    let res = sync(&app, &juno, json!([])).await;
    let id_of = |res: &Value, work: &str| {
        live(res, "books")
            .iter()
            .find(|b| b["work_id"] == work)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let jb1 = id_of(&res, "w1");
    sync(
        &app,
        &juno,
        json!([op(
            "n",
            2000,
            json!({"type": "book.set", "id": jb1, "fields": {"notes": "Mine."}})
        )]),
    )
    .await;
    // rri takes both books out of Household (their only library).
    sync(
        &app,
        &me,
        json!([
            op(
                "r1",
                3000,
                json!({"type": "library.remove", "book_id": "b1", "library_id": house})
            ),
            op(
                "r2",
                3000,
                json!({"type": "library.remove", "book_id": "b2", "library_id": house})
            ),
        ]),
    )
    .await;
    let mine = sync(&app, &me, json!([])).await;
    assert!(live(&mine, "books").is_empty(), "rri's are gone");
    let theirs = sync(&app, &juno, json!([])).await;
    let books = live(&theirs, "books");
    assert_eq!(books.len(), 1, "the untouched one went: {theirs}");
    assert_eq!(books[0]["notes"], "Mine.");
    let personal: String =
        sqlx::query_scalar("SELECT default_library_id FROM users WHERE username = 'juno'")
            .fetch_one(&app.state.db)
            .await
            .unwrap();
    assert_eq!(books[0]["library_ids"], json!([personal]));
}

/// LIB-05: an owner leaving takes their invites still out with them.
#[tokio::test]
async fn leaving_withdraws_ones_invites() {
    let (app, me, house) = household().await;
    let (_, juno) = app.user("juno", false).await;
    let (_, inv) = invite(&app, &me, &house, "Juno").await;
    app.post(
        &format!("/api/joins/{}/accept", inv["token"].as_str().unwrap()),
        json!({}),
        Some(&juno),
    )
    .await;
    let (_, out) = invite(&app, &me, &house, "Priya").await;
    let (status, _) = app
        .post(
            &format!("/api/libraries/{house}/leave"),
            json!({"books": "none"}),
            Some(&me),
        )
        .await;
    assert_eq!(status, 200);
    let (_, list) = app
        .get(&format!("/api/libraries/{house}/invites"), Some(&juno))
        .await;
    let priya = list
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == out["id"])
        .unwrap();
    assert_eq!(priya["state"], "revoked");
}

/// LIB-08: ended invites go 30 days after they ended (expired ones 30 days
/// after expiring); pending ones and newer ones stay.
#[tokio::test]
async fn ended_invites_go_after_30_days() {
    let (app, me, house) = household().await;
    let day = 24 * 60 * 60 * 1000_i64;
    let now = crate::util::now_ms();
    for note in [
        "Out",
        "Old answer",
        "New answer",
        "Long expired",
        "Just expired",
    ] {
        invite(&app, &me, &house, note).await;
    }
    let set = |note: &str, q: String| {
        let q = q.replace("?N", &format!("'{note}'"));
        async move { q }
    };
    for q in [
        set(
            "Old answer",
            format!(
                "UPDATE library_invites SET state = 'accepted', answered_at = {} WHERE note = ?N",
                now - 31 * day
            ),
        )
        .await,
        set(
            "New answer",
            format!(
                "UPDATE library_invites SET state = 'declined', answered_at = {} WHERE note = ?N",
                now - 29 * day
            ),
        )
        .await,
        set(
            "Long expired",
            format!(
                "UPDATE library_invites SET expires_at = {} WHERE note = ?N",
                now - 31 * day
            ),
        )
        .await,
        set(
            "Just expired",
            format!(
                "UPDATE library_invites SET expires_at = {} WHERE note = ?N",
                now - day
            ),
        )
        .await,
    ] {
        sql(&app, &q).await;
    }
    let (_, list) = app
        .get(&format!("/api/libraries/{house}/invites"), Some(&me))
        .await;
    let mut notes: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["note"].as_str().unwrap())
        .collect();
    notes.sort();
    assert_eq!(notes, ["Just expired", "New answer", "Out"]);
    // The hourly job does the same.
    assert_eq!(
        super::prune(&app.state.db, now + 30 * day).await.unwrap(),
        2,
        "the two ended ones"
    );
}
