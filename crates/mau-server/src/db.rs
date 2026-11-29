//! SQLite connection pool and migrations.

use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, Result};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

/// Opens (creating if needed) the database at `path` and runs migrations.
pub async fn open(path: &Path) -> Result<SqlitePool> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await
        .with_context(|| format!("opening database {}", path.display()))?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("running database migrations")?;
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use sqlx::sqlite::SqlitePoolOptions;

    /// Migration 12 renames `shares:*` to `publishing:*` in permissions
    /// already given, so connected apps and tokens keep what they had, and
    /// allows one published item of each kind (and tag) per person.
    #[tokio::test]
    async fn publishing_migration_renames_stored_scopes() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let migrator = sqlx::migrate!("./migrations");
        migrator.run_to(11, &pool).await.unwrap();
        for q in [
            "INSERT INTO users (id, username, display_name, time_zone, created_at) VALUES ('u', 'rri', 'R', 'UTC', 0)",
            "INSERT INTO oauth_clients (id, origin, first_seen) VALUES ('https://app.example', 'https://app.example', 0)",
            "INSERT INTO oauth_grants (id, user_id, client_id, scopes, created_at) VALUES ('g', 'u', 'https://app.example', 'books:read shares:read shares:write', 0)",
            "INSERT INTO api_tokens (id, user_id, kind, token_hash, hint, scopes, created_at) VALUES ('t', 'u', 'personal', 'h', 'mau_pat_x', 'shares:read notes:read', 0)",
            "INSERT INTO shares (id, user_id, kind, include_ratings, token, created_at) VALUES ('s', 'u', 'finished', 1, 'tok', 0)",
            // A duplicate the old check-then-insert could let through.
            "INSERT INTO shares (id, user_id, kind, include_ratings, token, created_at) VALUES ('s2', 'u', 'finished', 0, 'tok2', 1)",
            "INSERT INTO shares (id, user_id, kind, tag, include_ratings, token, created_at) VALUES ('s3', 'u', 'tag', 'sf', 0, 'tok3', 2)",
        ] {
            sqlx::query(q).execute(&pool).await.unwrap();
        }
        migrator.run(&pool).await.unwrap();
        let grant: String = sqlx::query_scalar("SELECT scopes FROM oauth_grants")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(grant, "books:read publishing:read publishing:write");
        let token: String = sqlx::query_scalar("SELECT scopes FROM api_tokens")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(token, "publishing:read notes:read");
        let rows: Vec<(String, bool, bool)> = sqlx::query_as(
            "SELECT token, include_ratings, include_notes FROM publications ORDER BY created_at",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            rows,
            [("tok".into(), true, false), ("tok3".into(), false, false)],
            "the first of a duplicate pair is kept"
        );
        // And no second one can be made.
        let dup = sqlx::query("INSERT INTO publications (id, user_id, kind, tag, include_ratings, token, created_at) VALUES ('s4', 'u', 'tag', 'sf', 0, 'tok4', 3)")
            .execute(&pool)
            .await;
        assert!(
            dup.unwrap_err()
                .as_database_error()
                .unwrap()
                .is_unique_violation()
        );
    }
}
