//! Sync engine tests through the HTTP API.

use serde_json::{Value, json};

use crate::app_tests::TestApp;

fn h(ms: u64, node: &str) -> String {
    format!("{ms:013}-0000-{node}")
}

async fn shared_work(app: &TestApp, id: &str, title: &str) {
    sqlx::query("INSERT INTO works (id, title, created_at, seq) VALUES (?, ?, 0, 0)")
        .bind(id)
        .bind(title)
        .execute(&app.state.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO work_people (work_id, position, name, role) VALUES (?, 0, 'Ursula K. Le Guin', 'author')")
        .bind(id)
        .execute(&app.state.db)
        .await
        .unwrap();
}

async fn sync(app: &TestApp, cookie: &str, since: i64, ops: Value) -> Value {
    let (status, body) = app
        .post(
            "/api/sync",
            json!({ "since": since, "ops": ops }),
            Some(cookie),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    body
}

fn op(id: &str, hlc: &str, op: Value) -> Value {
    json!({ "id": id, "hlc": hlc, "op": op })
}

/// A user with one book (`b1`) and a reading (`r1`, 100 pages) created at T0.
async fn setup() -> (TestApp, String) {
    let app = TestApp::new().await;
    shared_work(&app, "w1", "The Left Hand of Darkness").await;
    let (_, cookie) = app.user("rri", false).await;
    let t0 = h(1000, "aaa");
    let res = sync(
        &app,
        &cookie,
        0,
        json!([
            op("o1", &t0, json!({"type": "book.create", "id": "b1", "work_id": "w1", "rank": "V", "added_at": 1})),
            op("o2", &t0, json!({"type": "reading.create", "id": "r1", "book_id": "b1", "started_on": "2026-11-01", "total": 100})),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!([]));
    assert_eq!(
        res["changes"]["works"][0]["title"],
        "The Left Hand of Darkness"
    );
    (app, cookie)
}

fn tap(id: &str, hlc: &str, base: &str, from: i64, to: i64) -> Value {
    op(
        id,
        hlc,
        json!({"type": "progress", "event_id": format!("e-{id}"), "reading_id": "r1", "base": base, "from": from, "to": to, "local_date": "2026-11-01"}),
    )
}

async fn reading_state(app: &TestApp, cookie: &str) -> (i64, Vec<String>) {
    let res = sync(app, cookie, 0, json!([])).await;
    let pos = res["changes"]["readings"][0]["pos"].as_i64().unwrap();
    let mut live: Vec<String> = res["changes"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["deleted"] == false)
        .map(|e| e["id"].as_str().unwrap().to_string())
        .collect();
    live.sort();
    (pos, live)
}

#[tokio::test]
async fn later_offline_session_wins_and_the_other_stops_counting() {
    let (app, cookie) = setup().await;
    let t0 = h(1000, "aaa");
    let (a1, a2, b1, b2) = (
        h(2000, "aaa"),
        h(3000, "aaa"),
        h(2500, "bbb"),
        h(4000, "bbb"),
    );

    // Device A syncs two taps.
    sync(
        &app,
        &cookie,
        0,
        json!([tap("a1", &a1, &t0, 0, 1), tap("a2", &a2, &a1, 1, 2)]),
    )
    .await;
    // Device B was offline from T0 with three taps; its last tap is newest.
    let res = sync(
        &app,
        &cookie,
        0,
        json!([
            tap("b1", &b1, &t0, 0, 1),
            tap("b2", &b2, &b1, 1, 2),
            tap("b3", &h(4100, "bbb"), &b2, 2, 3)
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!([]));
    let (pos, live) = reading_state(&app, &cookie).await;
    assert_eq!(pos, 3);
    assert_eq!(live, vec!["e-b1", "e-b2", "e-b3"]);
}

#[tokio::test]
async fn older_offline_session_loses_entirely() {
    let (app, cookie) = setup().await;
    let t0 = h(1000, "aaa");
    sync(
        &app,
        &cookie,
        0,
        json!([tap("b1", &h(5000, "bbb"), &t0, 0, 5)]),
    )
    .await;
    let res = sync(
        &app,
        &cookie,
        0,
        json!([
            tap("a1", &h(2000, "aaa"), &t0, 0, 1),
            tap("a2", &h(3000, "aaa"), &h(2000, "aaa"), 1, 2)
        ]),
    )
    .await;
    assert_eq!(res["dropped"].as_array().unwrap().len(), 2);
    let (pos, live) = reading_state(&app, &cookie).await;
    assert_eq!(pos, 5);
    assert_eq!(live, vec!["e-b1"]);
}

#[tokio::test]
async fn undo_removes_the_event_and_restores_the_position() {
    let (app, cookie) = setup().await;
    let (t0, a1, a2) = (h(1000, "aaa"), h(2000, "aaa"), h(3000, "aaa"));
    sync(&app, &cookie, 0, json!([tap("a1", &a1, &t0, 0, 1)])).await;
    sync(
        &app,
        &cookie,
        0,
        json!([op("u1", &a2, json!({"type": "progress.undo", "reading_id": "r1", "event_id": "e-a1", "base": a1, "to": 0}))]),
    )
    .await;
    let (pos, live) = reading_state(&app, &cookie).await;
    assert_eq!(pos, 0);
    assert!(live.is_empty());
}

#[tokio::test]
async fn fields_are_last_writer_wins() {
    let (app, cookie) = setup().await;
    let set = |id: &str, hlc: &str, fields: Value| {
        op(
            id,
            hlc,
            json!({"type": "book.set", "id": "b1", "fields": fields}),
        )
    };
    sync(
        &app,
        &cookie,
        0,
        json!([set(
            "s1",
            &h(3000, "aaa"),
            json!({"rating": 4, "notes": "new"})
        )]),
    )
    .await;
    // An older change to rating loses; its change to rank (untouched since) wins.
    let res = sync(
        &app,
        &cookie,
        0,
        json!([set(
            "s2",
            &h(2000, "bbb"),
            json!({"rating": 2, "rank": "k"})
        )]),
    )
    .await;
    let book = &res["changes"]["books"][0];
    assert_eq!(book["rating"], 4);
    assert_eq!(book["notes"], "new");
    assert_eq!(book["rank"], "k");
}

#[tokio::test]
async fn deleting_a_book_tombstones_everything_and_later_ops_drop() {
    let (app, cookie) = setup().await;
    let since = sync(&app, &cookie, 0, json!([])).await["changes"]["seq"]
        .as_i64()
        .unwrap();
    let res = sync(
        &app,
        &cookie,
        since,
        json!([
            op(
                "t1",
                &h(2000, "aaa"),
                json!({"type": "tag.set", "book_id": "b1", "tag": "sci-fi", "present": true})
            ),
            op(
                "d1",
                &h(3000, "aaa"),
                json!({"type": "book.delete", "id": "b1"})
            ),
            op(
                "t2",
                &h(4000, "aaa"),
                json!({"type": "tag.set", "book_id": "b1", "tag": "late", "present": true})
            ),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!(["t2"]));
    let ch = &res["changes"];
    assert_eq!(ch["books"][0]["deleted"], true);
    assert_eq!(ch["readings"][0]["deleted"], true);
    assert_eq!(ch["tags"][0]["present"], false);
}

#[tokio::test]
async fn a_new_device_gets_live_rows_only() {
    let (app, cookie) = setup().await;
    sync(
        &app,
        &cookie,
        0,
        json!([op(
            "d1",
            &h(3000, "aaa"),
            json!({"type": "book.delete", "id": "b1"})
        )]),
    )
    .await;
    let fresh = sync(&app, &cookie, 0, json!([])).await;
    assert_eq!(fresh["changes"]["books"], json!([]));
    assert_eq!(fresh["changes"]["readings"], json!([]));
    assert_eq!(fresh["changes"]["works"], json!([]));
}

#[tokio::test]
async fn catalog_edits_reach_devices_that_have_the_book() {
    let (app, cookie) = setup().await;
    shared_work(&app, "w2", "Not on the list").await;
    let since = sync(&app, &cookie, 0, json!([])).await["changes"]["seq"]
        .as_i64()
        .unwrap();
    let edit = |sql: &'static str| {
        let db = app.state.db.clone();
        async move {
            sqlx::query(sql).execute(&db).await.unwrap();
        }
    };
    edit("UPDATE sync_seq SET n = n + 1").await;
    edit("UPDATE works SET title = 'Edited', seq = (SELECT n FROM sync_seq) WHERE id IN ('w1', 'w2')").await;
    let res = sync(&app, &cookie, since, json!([])).await;
    let works = res["changes"]["works"].as_array().unwrap();
    assert_eq!(works.len(), 1, "only the work on the list: {works:?}");
    assert_eq!(works[0]["title"], "Edited");

    // A new edition of it counts too.
    let since = res["changes"]["seq"].as_i64().unwrap();
    edit("UPDATE sync_seq SET n = n + 1").await;
    edit("INSERT INTO editions (id, work_id, source, seq) VALUES ('e1', 'w1', 'manual', (SELECT n FROM sync_seq))").await;
    let res = sync(&app, &cookie, since, json!([])).await;
    assert_eq!(res["changes"]["works"][0]["editions"][0]["id"], "e1");
}

#[tokio::test]
async fn pull_returns_only_newer_changes() {
    let (app, cookie) = setup().await;
    let first = sync(&app, &cookie, 0, json!([])).await;
    let since = first["changes"]["seq"].as_i64().unwrap();
    let again = sync(&app, &cookie, since, json!([])).await;
    assert_eq!(again["changes"]["books"], json!([]));
    let after = sync(
        &app,
        &cookie,
        since,
        json!([op(
            "s",
            &h(9000, "aaa"),
            json!({"type": "book.set", "id": "b1", "fields": {"active": true}})
        )]),
    )
    .await;
    assert_eq!(after["changes"]["books"][0]["active"], true);
    assert!(after["changes"]["readings"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn other_users_rows_are_untouchable_and_invalid_ops_are_rejected() {
    let (app, _) = setup().await;
    let (_, other) = app.user("mallory", false).await;
    let res = sync(
        &app,
        &other,
        0,
        json!([
            op(
                "x1",
                &h(9000, "mmm"),
                json!({"type": "book.set", "id": "b1", "fields": {"notes": "mine"}})
            ),
            op(
                "x2",
                &h(9000, "mmm"),
                json!({"type": "book.set", "id": "b1", "fields": {"rating": 9}})
            ),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!(["x1", "x2"]));
    assert!(res["changes"]["books"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn invalid_ops_are_rejected_without_partial_changes() {
    let (app, cookie) = setup().await;
    let res = sync(
        &app,
        &cookie,
        0,
        json!([op(
            "bad",
            &h(9000, "aaa"),
            json!({"type": "book.set", "id": "b1", "fields": {"notes": "kept?", "rating": 9}})
        )]),
    )
    .await;
    assert_eq!(res["rejected"][0]["id"], "bad");
    assert_eq!(res["changes"]["books"][0]["notes"], "");
}

#[tokio::test]
async fn private_manual_works_are_visible_only_to_their_owner() {
    let app = TestApp::new().await;
    let (_, cookie) = app.user("rri", false).await;
    let res = sync(
        &app,
        &cookie,
        0,
        json!([
            op("w", &h(1000, "aaa"), json!({"type": "work.create", "work": {"id": "pw", "title": "Zine Collection", "first_year": 2025, "people": [{"name": "Various", "role": "author"}], "edition": {"id": "pe", "publisher": "Self", "binding": "Paperback", "year": 2025, "isbn13": null, "pages": 40}}})),
            op("b", &h(1000, "aaa"), json!({"type": "book.create", "id": "pb", "work_id": "pw", "rank": "V", "added_at": 1})),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!([]), "{res}");
    assert_eq!(res["changes"]["works"][0]["private"], true);
    assert_eq!(res["changes"]["works"][0]["editions"][0]["pages"], 40);

    let (_, other) = app.user("juno", false).await;
    let res = sync(
        &app,
        &other,
        0,
        json!([op(
            "b2",
            &h(2000, "jjj"),
            json!({"type": "book.create", "id": "jb", "work_id": "pw", "rank": "V", "added_at": 1})
        )]),
    )
    .await;
    assert_eq!(res["dropped"], json!(["b2"]));
}

#[tokio::test]
async fn odd_ids_and_cover_names_are_rejected() {
    let (app, cookie) = setup().await;
    let t1 = h(2000, "aaa");
    let long = "x".repeat(65);
    let res = sync(
        &app,
        &cookie,
        0,
        json!([
            op("o3", &t1, json!({"type": "book.create", "id": "../b2", "work_id": "w1", "rank": "W", "added_at": 2})),
            op("o4", &t1, json!({"type": "book.create", "id": long, "work_id": "w1", "rank": "W", "added_at": 2})),
            op("o5", &t1, json!({"type": "book.set", "id": "b1", "fields": {"cover_override": "../../api/export.json?"}})),
            op("o6", &t1, json!({"type": "book.set", "id": "b1", "fields": {"cover_override": "0123456789abcdef0123456789abcdef"}})),
        ]),
    )
    .await;
    let rejected: Vec<&str> = res["rejected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(rejected, ["o3", "o4", "o5"], "{res}");
    let book = res["changes"]["books"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "b1")
        .unwrap();
    assert_eq!(book["cover_override"], "0123456789abcdef0123456789abcdef");
}

#[tokio::test]
async fn percent_readings_count_in_percent_and_ignore_page_moves() {
    let (app, cookie) = setup().await;
    let t = h(2000, "aaa");
    let res = sync(
        &app,
        &cookie,
        0,
        json!([
            op("p1", &t, json!({"type": "reading.create", "id": "r2", "book_id": "b1", "started_on": "2026-11-02", "total": 100, "unit": "percent", "pages": 304})),
            op("p2", &h(2100, "aaa"), json!({"type": "progress", "event_id": "e1", "reading_id": "r2", "base": t, "from": 0, "to": 3, "local_date": "2026-11-02", "unit": "percent"})),
            // Meant for pages (another device hadn't seen the switch): dropped.
            op("p3", &h(2200, "bbb"), json!({"type": "progress", "event_id": "e2", "reading_id": "r2", "base": h(2100, "aaa"), "from": 3, "to": 40, "local_date": "2026-11-02"})),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!(["p3"]));
    let r = res["changes"]["readings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "r2")
        .unwrap()
        .clone();
    assert_eq!(
        (r["unit"].clone(), r["pos"].clone(), r["pages"].clone()),
        (json!("percent"), json!(3), json!(304))
    );
    assert_eq!(res["changes"]["events"][0]["unit"], "percent");

    // A percent reading's total stays 100.
    let (status, _) = app
        .post(
            "/api/sync",
            json!({"since": 0, "ops": [op("p4", &h(2300, "aaa"), json!({"type": "reading.create", "id": "r3", "book_id": "b1", "started_on": "2026-11-02", "total": 250, "unit": "percent"}))]}),
            Some(&cookie),
        )
        .await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn switching_units_moves_the_position_and_keeps_the_page_count() {
    let (app, cookie) = setup().await;
    let reading = |res: &Value| res["changes"]["readings"][0].clone();
    // r1 is 100 pages at page 0; read to 40, then switch to percent.
    let res = sync(
        &app,
        &cookie,
        0,
        json!([
            tap("a", &h(2000, "aaa"), &h(1000, "aaa"), 0, 40),
            op("u1", &h(3000, "aaa"), json!({"type": "progress.unit", "reading_id": "r1", "base": h(2000, "aaa"), "unit": "percent", "total": 100, "to": 40})),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!([]));
    let r = reading(&res);
    assert_eq!(
        (
            r["unit"].clone(),
            r["total"].clone(),
            r["pos"].clone(),
            r["pages"].clone()
        ),
        (json!("percent"), json!(100), json!(40), json!(100))
    );
    // Only the page event counts as reading; the switch logs nothing.
    assert_eq!(res["changes"]["events"].as_array().unwrap().len(), 1);

    // A switch based on an old position loses, like any stale move.
    let res = sync(
        &app,
        &cookie,
        0,
        json!([op("u2", &h(2500, "bbb"), json!({"type": "progress.unit", "reading_id": "r1", "base": h(1000, "aaa"), "unit": "pages", "total": 300, "to": 0}))]),
    )
    .await;
    assert_eq!(res["dropped"], json!(["u2"]));

    // Back to pages: the total is what the reader entered; the page count goes.
    let res = sync(
        &app,
        &cookie,
        0,
        json!([op("u3", &h(4000, "aaa"), json!({"type": "progress.unit", "reading_id": "r1", "base": h(3000, "aaa"), "unit": "pages", "total": 320, "to": 128}))]),
    )
    .await;
    let r = reading(&res);
    assert_eq!(
        (
            r["unit"].clone(),
            r["total"].clone(),
            r["pos"].clone(),
            r["pages"].clone()
        ),
        (json!("pages"), json!(320), json!(128), Value::Null)
    );
}

#[tokio::test]
async fn a_new_device_downloads_its_library_in_pages_active_books_first() {
    let app = TestApp::new().await;
    let (_, cookie) = app.user("rri", false).await;
    let n = crate::library::DOWNLOAD_PAGE + 50;
    let mut ops = Vec::new();
    for i in 0..n {
        let w = format!("w{i:04}");
        shared_work(&app, &w, "A book").await;
        ops.push(op(&format!("c{i}"), &h(1000, "aaa"), json!({"type": "book.create", "id": format!("b{i:04}"), "work_id": w, "rank": "V", "added_at": 1})));
    }
    ops.push(op(
        "act",
        &h(1100, "aaa"),
        json!({"type": "book.set", "id": "b0200", "fields": {"active": true}}),
    ));
    for chunk in ops.chunks(400) {
        assert_eq!(
            sync(&app, &cookie, 0, json!(chunk)).await["dropped"],
            json!([])
        );
    }
    let mut cursor = Value::Null;
    let mut pages = Vec::new();
    loop {
        let (status, res) = app
            .post(
                "/api/sync/download",
                json!({ "cursor": cursor }),
                Some(&cookie),
            )
            .await;
        assert_eq!(status, 200, "{res}");
        assert_eq!(res["books_total"], n);
        let ids: Vec<String> = res["changes"]["books"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(res["changes"]["works"].as_array().unwrap().len(), ids.len());
        pages.push(ids);
        cursor = res["next"].clone();
        if cursor.is_null() {
            break;
        }
    }
    assert_eq!(pages[0], vec!["b0200"], "the active book comes first");
    assert_eq!(pages[1].len() as i64, crate::library::DOWNLOAD_PAGE);
    assert_eq!(pages.iter().skip(1).map(Vec::len).sum::<usize>() as i64, n);
}

// ---------------------------------------------------------------------------
// Catalog and libraries

/// The user's default library.
async fn default_library(app: &TestApp, username: &str) -> String {
    sqlx::query_scalar("SELECT default_library_id FROM users WHERE username = ?")
        .bind(username)
        .fetch_one(&app.state.db)
        .await
        .unwrap()
}

/// A library owned by these users (made by hand: there's no way to make
/// one yet).
async fn library_of(app: &TestApp, id: &str, owners: &[&str]) {
    sqlx::query("INSERT INTO libraries (id, name, created_at, seq) VALUES (?, ?, 0, 0)")
        .bind(id)
        .bind(format!("Library {id}"))
        .execute(&app.state.db)
        .await
        .unwrap();
    for o in owners {
        sqlx::query(
            "INSERT INTO library_owners (library_id, user_id, added_at)
             SELECT ?, id, 0 FROM users WHERE username = ?",
        )
        .bind(id)
        .bind(o)
        .execute(&app.state.db)
        .await
        .unwrap();
    }
}

fn book<'a>(res: &'a Value, work: &str) -> Vec<&'a Value> {
    res["changes"]["books"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["work_id"] == work && b["deleted"] == false)
        .collect()
}

/// A new reader's books go into their Personal Library, their default.
#[tokio::test]
async fn books_go_into_the_default_library() {
    let (app, cookie) = setup().await;
    let lib = default_library(&app, "rri").await;
    let name: String = sqlx::query_scalar("SELECT name FROM libraries WHERE id = ?")
        .bind(&lib)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(name, "Personal Library");
    let t = h(2000, "aaa");
    let res = sync(
        &app,
        &cookie,
        0,
        json!([op("k", &t, json!({"type": "copy.create", "id": "k1", "book_id": "b1", "format": "Paperback", "location": "Hall", "edition_id": null}))]),
    )
    .await;
    assert_eq!(res["changes"]["books"][0]["library_ids"], json!([lib]));
    assert_eq!(res["changes"]["copies"][0]["library_id"], lib.as_str());
    assert_eq!(res["changes"]["copies"][0]["book_id"], "b1");
}

/// One item, several libraries: adding a book to another library of the
/// reader's keeps one item that says where it is; copies belong to a
/// library; out of one library it stays, out of the last it goes.
#[tokio::test]
async fn one_item_in_several_libraries() {
    let (app, cookie) = setup().await;
    let home = default_library(&app, "rri").await;
    library_of(&app, "lb", &["rri"]).await;
    let t = h(2000, "aaa");
    let res = sync(
        &app,
        &cookie,
        0,
        json!([
            op("a1", &t, json!({"type": "library.add", "book_id": "b1", "library_id": "lb"})),
            op("a2", &t, json!({"type": "library.add", "book_id": "b1", "library_id": "lb"})),
            op("a3", &t, json!({"type": "copy.create", "id": "k1", "book_id": "b1", "library_id": "lb", "format": "Hardcover", "location": "Office", "edition_id": null})),
            op("a4", &t, json!({"type": "copy.create", "id": "k2", "book_id": "b1", "format": "Ebook", "location": "", "edition_id": null})),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!(["a2"]), "already there");
    let items = book(&res, "w1");
    assert_eq!(items.len(), 1, "one item");
    let mut libs = vec![home.clone(), "lb".to_string()];
    libs.sort();
    assert_eq!(items[0]["library_ids"], json!(libs));
    let copies: Vec<(String, String)> = res["changes"]["copies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["id"].as_str().unwrap().into(),
                c["library_id"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert!(copies.contains(&("k1".into(), "lb".into())));
    assert!(
        copies.contains(&("k2".into(), home.clone())),
        "the default library's"
    );
    // Out of the second library: still on the list, with the first's copy.
    let t2 = h(3000, "aaa");
    let res = sync(
        &app,
        &cookie,
        0,
        json!([op(
            "r1",
            &t2,
            json!({"type": "library.remove", "book_id": "b1", "library_id": "lb"})
        )]),
    )
    .await;
    assert_eq!(book(&res, "w1")[0]["library_ids"], json!([home]));
    let live: Vec<&str> = res["changes"]["copies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["deleted"] == false)
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(live, ["k2"]);
    // Out of the last: gone, with its history.
    let res = sync(
        &app,
        &cookie,
        0,
        json!([op(
            "r2",
            &t2,
            json!({"type": "library.remove", "book_id": "b1", "library_id": home})
        )]),
    )
    .await;
    assert!(book(&res, "w1").is_empty());
    assert!(res["changes"]["readings"].as_array().unwrap().is_empty());
    // Someone else's library: never.
    app.user("juno", false).await;
    let theirs = default_library(&app, "juno").await;
    let res = sync(
        &app,
        &cookie,
        0,
        json!([
            op("n1", &t2, json!({"type": "book.create", "id": "b9", "library_id": theirs, "work_id": "w1", "rank": "U", "added_at": 2})),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!(["n1"]));
}

/// A library two people own: a book added to it reaches both as an item of
/// their own (reading, rating, notes, tags each their own); copies in it
/// are shared; another library of one of them stays theirs. The same book
/// in both of Juno's libraries is still one item for Juno.
#[tokio::test]
async fn co_owners_share_a_library_not_their_reading() {
    let (app, rri) = setup().await;
    let (_, juno) = app.user("juno", false).await;
    let juno_home = default_library(&app, "juno").await;
    library_of(&app, "house", &["rri", "juno"]).await;
    shared_work(&app, "w2", "The Dispossessed").await;
    let t = h(2000, "aaa");
    let t1 = h(2001, "aaa");
    sync(
        &app,
        &rri,
        0,
        json!([
            op("c1", &t, json!({"type": "book.create", "id": "b2", "library_id": "house", "work_id": "w2", "rank": "U", "added_at": 2})),
            op("c2", &t1, json!({"type": "book.set", "id": "b2", "fields": {"rating": 5, "notes": "mine"}})),
            op("c3", &t1, json!({"type": "copy.create", "id": "k1", "book_id": "b2", "format": "Paperback", "location": "Hall", "edition_id": null})),
        ]),
    )
    .await;
    let seen = sync(&app, &juno, 0, json!([])).await;
    let items = book(&seen, "w2");
    assert_eq!(items.len(), 1);
    let item = items[0].clone();
    assert_ne!(item["id"], "b2", "Juno's own item");
    assert_eq!(item["library_ids"], json!(["house"]));
    assert_eq!(
        (
            item["rating"].clone(),
            item["notes"].clone(),
            item["active"].clone()
        ),
        (json!(0), json!(""), json!(false))
    );
    assert_eq!(seen["changes"]["copies"][0]["book_id"], item["id"]);
    assert_eq!(seen["changes"]["copies"][0]["location"], "Hall");
    // Juno puts it in her own library too, with a copy there: one item.
    let jid = item["id"].as_str().unwrap().to_string();
    let t2 = h(3000, "bbb");
    let seen = sync(
        &app,
        &juno,
        0,
        json!([
            op("j1", &t2, json!({"type": "library.add", "book_id": jid, "library_id": juno_home})),
            op("j2", &t2, json!({"type": "copy.create", "id": "k2", "book_id": jid, "library_id": juno_home, "format": "Ebook", "location": "", "edition_id": null})),
            op("j3", &t2, json!({"type": "book.set", "id": jid, "fields": {"rating": 2}})),
        ]),
    )
    .await;
    let items = book(&seen, "w2");
    assert_eq!(items.len(), 1);
    let mut both = vec!["house".to_string(), juno_home.clone()];
    both.sort();
    assert_eq!(items[0]["library_ids"], json!(both));
    // Rri sees the shared library's copy only, and their own rating.
    let mine = sync(&app, &rri, 0, json!([])).await;
    let b2 = book(&mine, "w2")[0].clone();
    assert_eq!(b2["library_ids"], json!(["house"]));
    assert_eq!(b2["rating"], 5);
    let copies: Vec<&str> = mine["changes"]["copies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(copies, ["k1"]);
    // Juno can't touch a library she doesn't own.
    let rri_home = default_library(&app, "rri").await;
    let res = sync(
        &app,
        &juno,
        0,
        json!([op(
            "j4",
            &t2,
            json!({"type": "library.add", "book_id": jid, "library_id": rri_home})
        )]),
    )
    .await;
    assert_eq!(res["dropped"], json!(["j4"]));
    // Rri removes it from the house: Juno keeps it in her own library.
    let t3 = h(4000, "aaa");
    sync(
        &app,
        &rri,
        0,
        json!([op(
            "r1",
            &t3,
            json!({"type": "library.remove", "book_id": "b2", "library_id": "house"})
        )]),
    )
    .await;
    let seen = sync(&app, &juno, 0, json!([])).await;
    let items = book(&seen, "w2");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["library_ids"], json!([juno_home]));
    assert_eq!(items[0]["rating"], 2);
    assert!(book(&sync(&app, &rri, 0, json!([])).await, "w2").is_empty());
}

/// A manual entry belongs to the library it was entered into: its owners
/// see it, and so does anyone whose library holds it; nobody else. It
/// outlives that library while another still holds it.
#[tokio::test]
async fn manual_entries_belong_to_libraries() {
    let app = TestApp::new().await;
    let (_, rri) = app.user("rri", false).await;
    let (_, juno) = app.user("juno", false).await;
    let (_, stranger) = app.user("stranger", false).await;
    library_of(&app, "house", &["rri", "juno"]).await;
    let t = h(1000, "aaa");
    let t1 = h(1001, "aaa");
    sync(
        &app,
        &rri,
        0,
        json!([
            op("w", &t, json!({"type": "work.create", "work": {"id": "mw", "library_id": "house", "title": "Family Recipes", "first_year": null, "people": [{"name": "Grandma", "role": "author"}], "edition": {"id": "me", "publisher": "Home", "binding": "Hardcover", "year": null, "isbn13": null, "pages": 90}}})),
            op("b", &t1, json!({"type": "book.create", "id": "b1", "library_id": "house", "work_id": "mw", "rank": "V", "added_at": 1})),
        ]),
    )
    .await;
    let (library, added_by): (String, String) = sqlx::query_as(
        "SELECT w.library_id, u.username FROM works w JOIN users u ON u.id = w.added_by WHERE w.id = 'mw'",
    )
    .fetch_one(&app.state.db)
    .await
    .unwrap();
    assert_eq!((library.as_str(), added_by.as_str()), ("house", "rri"));
    let seen = sync(&app, &juno, 0, json!([])).await;
    let work = seen["changes"]["works"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == "mw")
        .expect("Juno sees the entry")
        .clone();
    assert_eq!(work["title"], "Family Recipes");
    assert_eq!(work["private"], true);
    assert_eq!(work["editions"][0]["id"], "me");
    // A stranger can't add it, nor see it.
    let res = sync(
        &app,
        &stranger,
        0,
        json!([op(
            "s",
            &t1,
            json!({"type": "book.create", "id": "bs", "work_id": "mw", "rank": "V", "added_at": 1})
        )]),
    )
    .await;
    assert_eq!(res["dropped"], json!(["s"]));
    // Juno keeps it in her own library too; then the house goes (both
    // leave): the entry passes to Juno's library, edition and all.
    let jid = book(&seen, "mw")[0]["id"].as_str().unwrap().to_string();
    let juno_home = default_library(&app, "juno").await;
    sync(
        &app,
        &juno,
        0,
        json!([op(
            "j",
            &t1,
            json!({"type": "library.add", "book_id": jid, "library_id": juno_home})
        )]),
    )
    .await;
    sqlx::query("DELETE FROM library_owners WHERE library_id = 'house'")
        .execute(&app.state.db)
        .await
        .unwrap();
    let after: (String, String) = sqlx::query_as(
        "SELECT w.library_id, e.library_id FROM works w JOIN editions e ON e.work_id = w.id WHERE w.id = 'mw'",
    )
    .fetch_one(&app.state.db)
    .await
    .unwrap();
    assert_eq!(after, (juno_home.clone(), juno_home));
    let seen = sync(&app, &juno, 0, json!([])).await;
    assert_eq!(book(&seen, "mw").len(), 1);
    // The house itself is gone. (Taking its owners' items with it when they
    // leave is phase 3's: leaving goes through the server, not a raw delete.)
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM libraries WHERE id = 'house'")
            .fetch_one(&app.state.db)
            .await
            .unwrap(),
        0
    );
}

/// Two devices offline add the same book: the server keeps one item. The
/// second's ID is merged into the first, so the device drops it, and what
/// the device did to it (a reading, a rating, a tag, a copy) lands on the
/// one item, then and later.
#[tokio::test]
async fn one_item_per_book_even_from_two_offline_devices() {
    let (app, cookie) = setup().await;
    // The device has synced before: it asks for what changed since.
    let since = sync(&app, &cookie, 0, json!([])).await["changes"]["seq"]
        .as_i64()
        .unwrap();
    let t = h(5000, "dev2");
    let t1 = h(5001, "dev2");
    let res = sync(
        &app,
        &cookie,
        since,
        json!([
            op("d1", &t, json!({"type": "book.create", "id": "b9", "work_id": "w1", "rank": "U", "added_at": 5})),
            op("d2", &t1, json!({"type": "reading.create", "id": "r9", "book_id": "b9", "started_on": "2026-11-05", "total": 200})),
            op("d3", &t1, json!({"type": "book.set", "id": "b9", "fields": {"rating": 3}})),
            op("d4", &t1, json!({"type": "tag.set", "book_id": "b9", "tag": "sf", "present": true})),
            op("d5", &t1, json!({"type": "copy.create", "id": "k9", "book_id": "b9", "format": "Ebook", "location": "", "edition_id": null})),
        ]),
    )
    .await;
    assert_eq!(res["dropped"], json!([]), "{res}");
    let b9 = res["changes"]["books"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "b9")
        .expect("the device hears about its book")
        .clone();
    assert_eq!(b9["deleted"], true);
    let items = book(&res, "w1");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "b1");
    assert_eq!(items[0]["rating"], 3);
    let r9 = res["changes"]["readings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "r9")
        .unwrap()
        .clone();
    assert_eq!(r9["book_id"], "b1");
    assert_eq!(res["changes"]["tags"][0]["book_id"], "b1");
    assert_eq!(res["changes"]["copies"][0]["book_id"], "b1");
    // A later change the device makes to its old ID still lands.
    let res = sync(
        &app,
        &cookie,
        0,
        json!([op(
            "d6",
            &h(6000, "dev2"),
            json!({"type": "book.set", "id": "b9", "fields": {"notes": "from the other device"}})
        )]),
    )
    .await;
    assert_eq!(book(&res, "w1")[0]["notes"], "from the other device");
    // And the database holds one live item per book, whatever happens.
    let dup = sqlx::query(
        "INSERT INTO books (id, user_id, work_id, rank, added_at, seq) SELECT 'bx', user_id, 'w1', 'V', 0, 0 FROM books WHERE id = 'b1'",
    )
    .execute(&app.state.db)
    .await;
    assert!(
        dup.unwrap_err()
            .as_database_error()
            .unwrap()
            .is_unique_violation()
    );
}
