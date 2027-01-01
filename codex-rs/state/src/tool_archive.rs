//! Local tool output, isolated by thread even after a resume or a history fork.

use crate::SqliteConfig;
use crate::sqlite::SqliteWriteQueryExt;
use codex_protocol::ThreadId;
use serde::Serialize;
use sqlx::SqlitePool;
use uuid::Uuid;

pub struct ToolArchive(SqlitePool);

#[derive(Debug, Serialize, sqlx_macros::FromRow)]
pub struct SearchHit {
    pub id: String,
    pub tool: String,
    pub offset: i64,
    pub snippet: String,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub text: String,
    pub next_offset: Option<i64>,
}

impl ToolArchive {
    pub async fn open(sqlite: &SqliteConfig, thread: ThreadId) -> anyhow::Result<Self> {
        let dir = sqlite.home().join("tool-archives");
        let mut builder = tokio::fs::DirBuilder::new();
        #[cfg(unix)]
        builder.mode(0o700);
        builder.recursive(true).create(&dir).await?;
        let pool = sqlite
            .open_read_write_pool(&dir.join(format!("{thread}.sqlite3")))
            .await?;
        sqlx::query(
            "CREATE VIRTUAL TABLE IF NOT EXISTS outputs USING fts5(
                id UNINDEXED, tool UNINDEXED, body, tokenize='trigram', detail=none
            )",
        )
        .execute_with_busy_retry(&pool)
        .await?;
        Ok(Self(pool))
    }

    pub async fn save(&self, tool: &str, text: &str) -> anyhow::Result<String> {
        // SQLite's text length and substring functions stop at an embedded NUL.
        anyhow::ensure!(!text.contains('\0'), "cannot archive binary output");
        let id = Uuid::new_v4().simple().to_string();
        sqlx::query("INSERT INTO outputs(id, tool, body) VALUES (?, ?, ?)")
            .bind(&id)
            .bind(tool)
            .bind(text)
            .execute_with_busy_retry(&self.0)
            .await?;
        Ok(id)
    }

    pub async fn search(&self, query: &str) -> anyhow::Result<Vec<SearchHit>> {
        anyhow::ensure!(
            query.chars().count() <= 128 && !query.contains('\0'),
            "invalid search text"
        );
        // FTS5 accelerates LIKE, including Chinese and paths. instr checks literal % and _.
        let hits = sqlx::query_as(
            "SELECT id, tool, start AS offset, substr(body, start + 1, 240) AS snippet
             FROM (
                SELECT id, tool, body, max(0, instr(lower(body), lower(?1)) - 61) AS start
                FROM outputs
                WHERE body LIKE ?2 AND instr(lower(body), lower(?1)) > 0
                ORDER BY rowid DESC LIMIT 5
             )",
        )
        .bind(query)
        .bind(format!("%{query}%"))
        .fetch_all(&self.0)
        .await?;
        Ok(hits)
    }

    pub async fn read(&self, id: &str, offset: u32, limit: u32) -> anyhow::Result<Option<Page>> {
        anyhow::ensure!((1..=4096).contains(&limit), "invalid read limit");
        let row: Option<(String, i64)> = sqlx::query_as(
            "SELECT substr(body, ?2 + 1, ?3), length(body) FROM outputs
             WHERE id = ?1 AND ?2 < length(body) LIMIT 1",
        )
        .bind(id)
        .bind(i64::from(offset))
        .bind(i64::from(limit))
        .fetch_optional(&self.0)
        .await?;
        Ok(row.map(|(text, length)| {
            let end = i64::from(offset) + i64::from(limit);
            Page {
                text,
                next_offset: (end < length).then_some(end),
            }
        }))
    }
}

#[cfg(test)]
#[path = "tool_archive_tests.rs"]
mod tests;
